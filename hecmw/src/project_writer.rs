//! FrontISTR project export orchestration.
//!
//! This module owns the cross-file concerns of an export: writing
//! `hecmw_ctrl.dat`, flattening a multi-part model into one mesh, and
//! remapping analysis targets into the flattened ID space. Keeping this out
//! of the UI makes export behaviour testable without Bevy systems.

use std::{collections::{BTreeSet, HashMap}, fmt, io, ops::Range, path::Path};

use fem_core::{
    AnalysisSetup, AnalysisType, BoundaryCondition, ContactSlaveRef, DistributedLoad,
    DistributedLoadKind, DistributedLoadTarget, ElementType, FemModel, NodalLoad, OutputSettings,
    OutputTarget, RotationCenter, SectionKind,
};

use crate::msh_writer::{element_type_code, part_group_prefixes, validate_single_mesh_all_groups};
use crate::{
    HecmwCtrlParams, assembly_id_offsets, remap_element, remap_node, write_cnt_file_with_contacts,
    ctrl_writer::write_hecmw_ctrl_with_settings, write_msh_assembly_with_setup, write_msh_file_with_setup,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrontistrExportSummary {
    pub node_count: usize,
    pub element_count: usize,
    pub part_count: usize,
    pub boundary_condition_count: usize,
    pub load_count: usize,
    pub material_count: usize,
    pub section_count: usize,
    pub contact_count: usize,
    pub mpc_equation_count: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrontistrValidationSeverity {
    Error,
    Warning,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FrontistrValidationIssue {
    pub severity: FrontistrValidationSeverity,
    pub location: String,
    pub message: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FrontistrValidationReport {
    pub issues: Vec<FrontistrValidationIssue>,
}

impl FrontistrValidationReport {
    pub fn error_count(&self) -> usize {
        self.issues
            .iter()
            .filter(|issue| issue.severity == FrontistrValidationSeverity::Error)
            .count()
    }

    pub fn warning_count(&self) -> usize {
        self.issues
            .iter()
            .filter(|issue| issue.severity == FrontistrValidationSeverity::Warning)
            .count()
    }

    pub fn has_errors(&self) -> bool {
        self.error_count() > 0
    }

    pub fn summary(&self, max_issues: usize) -> String {
        let mut lines = vec![format!(
            "Preflight: {} error(s), {} warning(s)",
            self.error_count(),
            self.warning_count()
        )];
        for issue in self.issues.iter().take(max_issues) {
            let severity = match issue.severity {
                FrontistrValidationSeverity::Error => "ERROR",
                FrontistrValidationSeverity::Warning => "WARN",
            };
            lines.push(format!("{severity} {}: {}", issue.location, issue.message));
        }
        if self.issues.len() > max_issues {
            lines.push(format!(
                "... and {} more issue(s)",
                self.issues.len() - max_issues
            ));
        }
        lines.join("\n")
    }

    fn push(
        &mut self,
        severity: FrontistrValidationSeverity,
        location: impl Into<String>,
        message: impl Into<String>,
    ) {
        self.issues.push(FrontistrValidationIssue {
            severity,
            location: location.into(),
            message: message.into(),
        });
    }

    fn error(&mut self, location: impl Into<String>, message: impl Into<String>) {
        self.push(FrontistrValidationSeverity::Error, location, message);
    }

    fn warning(&mut self, location: impl Into<String>, message: impl Into<String>) {
        self.push(FrontistrValidationSeverity::Warning, location, message);
    }
}

#[derive(Debug)]
pub struct FrontistrExportError {
    artifact: String,
    source: Option<io::Error>,

    detail: Option<String>,
}

impl FrontistrExportError {
    fn new(artifact: impl Into<String>, source: io::Error) -> Self {
        Self {
            artifact: artifact.into(),
            source: Some(source),
            detail: None,
        }
    }

    fn validation(report: &FrontistrValidationReport) -> Self {
        Self {
            artifact: "project preflight".to_string(),
            source: None,
            detail: Some(report.summary(12)),
        }
    }
}

impl fmt::Display for FrontistrExportError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(source) = &self.source {
            write!(formatter, "{}: {source}", self.artifact)
        } else if let Some(detail) = &self.detail {
            write!(formatter, "{}: {detail}", self.artifact)
        } else {
            formatter.write_str(&self.artifact)
        }
    }
}

impl std::error::Error for FrontistrExportError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        self.source
            .as_ref()
            .map(|source| source as &(dyn std::error::Error + 'static))
    }
}

/// Checks solver-facing references and numeric values before any project
/// files are written. Warnings describe incomplete but still exportable
/// setups; errors identify data that would be invalid or silently omitted.
pub fn validate_frontistr_project(
    model: &FemModel,
    setup: &AnalysisSetup,
) -> FrontistrValidationReport {
    validate_project_and_output_groups(model, setup).0
}

fn validate_project_and_output_groups(
    model: &FemModel,
    setup: &AnalysisSetup,
) -> (FrontistrValidationReport, Vec<OutputGroupRewrite>) {
    let mut report = FrontistrValidationReport::default();

    if model.meshes.is_empty() {
        report.error("Model", "no meshes are loaded");
        return (report, Vec::new());
    }

    for (mesh_index, mesh) in model.meshes.iter().enumerate() {
        let location = format!("Mesh[{}]", mesh_index + 1);
        if model.meshes.len() == 1
            && let Err(error) = validate_single_mesh_all_groups(mesh)
        {
            report.error(&location, error.to_string());
        }
        if mesh.nodes.is_empty() {
            report.error(&location, "contains no nodes");
        }
        if mesh.elements.is_empty() {
            report.warning(&location, "contains no elements");
        }

        let mut node_ids = BTreeSet::new();
        for node in &mesh.nodes {
            if !node_ids.insert(node.id) {
                report.error(&location, format!("duplicate node ID {}", node.id.0));
            }
            if !node.position.is_finite() {
                report.error(
                    &location,
                    format!("node {} has a non-finite coordinate", node.id.0),
                );
            }
        }

        let mut element_ids = BTreeSet::new();
        for element in &mesh.elements {
            let element_location = format!("{location}/Element {}", element.id.0);
            if !element_ids.insert(element.id) {
                report.error(&location, format!("duplicate element ID {}", element.id.0));
            }
            if element_type_code(&element.element_type).is_none() {
                report.error(
                    &element_location,
                    format!(
                        "element type {:?} cannot be written as a FrontISTR element",
                        element.element_type
                    ),
                );
            }
            if element.nodes.is_empty() {
                report.error(&element_location, "has empty connectivity");
            }
            if let Some(expected) = element.element_type.node_count() {
                if element.nodes.len() != expected {
                    report.error(
                        &element_location,
                        format!(
                            "requires {expected} connectivity nodes, but has {}",
                            element.nodes.len()
                        ),
                    );
                }
            }
            for node in &element.nodes {
                if !node_ids.contains(node) {
                    report.error(
                        &element_location,
                        format!("references missing node {}", node.0),
                    );
                }
            }
        }

        for set in &mesh.node_sets {
            let set_location = format!("{location}/NGRP {}", set.name);
            for node in &set.nodes {
                if !node_ids.contains(node) {
                    report.error(&set_location, format!("contains missing node {}", node.0));
                }
            }
        }
        for set in &mesh.element_sets {
            let set_location = format!("{location}/EGRP {}", set.name);
            for element in &set.elements {
                if !element_ids.contains(element) {
                    report.error(
                        &set_location,
                        format!("contains missing element {}", element.0),
                    );
                }
            }
        }
        for set in &mesh.surface_sets {
            let set_location = format!("{location}/SGRP {}", set.name);
            for surface in &set.surfaces {
                let Some(element) = mesh
                    .elements
                    .iter()
                    .find(|element| element.id == surface.element)
                else {
                    report.error(
                        &set_location,
                        format!("contains missing element {}", surface.element.0),
                    );
                    continue;
                };
                let face_count = element.face_node_ids().len() as u32;
                if surface.local_face.0 == 0 || surface.local_face.0 > face_count {
                    report.error(
                        &set_location,
                        format!(
                            "element {} has no local face {}",
                            surface.element.0, surface.local_face.0
                        ),
                    );
                }
            }
        }
    }

    validate_analysis_setup(model, setup, &mut report);
    let output_group_rewrites = validate_output_groups(model, &setup.output, &mut report);
    validate_dynamic_mesh(model, setup, &mut report);
    validate_contacts(model, setup, &mut report);
    for blocker in crate::cnt_writer::step_contact_blockers(setup, &model.contacts) {
        report.error("Step groups", blocker);
    }
    if setup.solver.analysis_type == AnalysisType::NlStatic
        && !setup.solver.nonlinear_steps.is_empty()
    {
        for pair in model.contacts.iter().filter(|pair| pair.group_id.is_none()) {
            report.warning(
                "Step groups",
                format!(
                    "New contact pair {} is inactive in the imported STEP sequence",
                    pair.name
                ),
            );
        }
    }
    (report, output_group_rewrites)
}

struct OutputGroupRewrite {
    target: OutputTarget,
    card_index: usize,
    header: String,
}

/// Finds the byte range of the group name so a rewrite preserves the rest of
/// the imported card, including unfamiliar parameters, whitespace, and comments.
fn output_group_range(header: &str) -> Result<Option<Range<usize>>, &'static str> {
    let body = header.split_once('#').map_or(header, |(body, _)| body);
    let Some((keyword, parameters)) = body.split_once(',') else {
        return Ok(None);
    };
    let mut offset = keyword.len() + 1;
    let mut group = None;
    for parameter in parameters.split(',') {
        let (key, value) = parameter.split_once('=').unwrap_or((parameter, ""));
        if key.trim().eq_ignore_ascii_case("GROUP") {
            if group.is_some() {
                return Err("GROUP is specified more than once. Keep one GROUP reference in this CNT card.");
            }
            let name = value.trim();
            if name.is_empty() {
                return Err("GROUP has no value. Use a node group name or GROUP=ALL in this CNT card.");
            }
            let start = offset + key.len() + 1 + value.len() - value.trim_start().len();
            group = Some(start..start + name.len());
        }
        offset += parameter.len() + 1;
    }
    Ok(group)
}

fn validate_output_groups(
    model: &FemModel,
    output: &OutputSettings,
    report: &mut FrontistrValidationReport,
) -> Vec<OutputGroupRewrite> {
    let prefixes = (model.meshes.len() > 1).then(|| part_group_prefixes(model));
    let mut rewrites = Vec::new();

    for target in [OutputTarget::Res, OutputTarget::Vis] {
        for (card_index, card) in output.get(target).cards.iter().enumerate() {
            let location = || format!("{} card {}", target.keyword(), card_index + 1);
            let range = match output_group_range(&card.header) {
                Ok(Some(range)) => range,
                Ok(None) => continue,
                Err(error) => {
                    report.error(location(), error);
                    continue;
                }
            };
            let name = &card.header[range.clone()];
            if name.eq_ignore_ascii_case("ALL") {
                continue;
            }
            let matches: Vec<_> = model
                .meshes
                .iter()
                .enumerate()
                .flat_map(|(mesh_index, mesh)| {
                    mesh.node_sets
                        .iter()
                        .filter(|set| set.name.eq_ignore_ascii_case(name))
                        .map(move |set| (mesh_index, set))
                })
                .collect();
            match matches.as_slice() {
                [] => report.error(
                    location(),
                    format!("Output GROUP '{name}' is missing. Use an existing node group name in this CNT card."),
                ),
                [(mesh_index, set)] => {
                    if let Some(prefixes) = &prefixes {
                        let mut header = card.header.clone();
                        header.replace_range(range, &format!("{}_{}", prefixes[*mesh_index], set.name));
                        rewrites.push(OutputGroupRewrite { target, card_index, header });
                    }
                }
                _ => {
                    let parts = matches
                        .iter()
                        .map(|(mesh_index, _)| {
                            let index = mesh_index + 1;
                            model.parts.iter()
                                .find(|part| part.mesh_index == *mesh_index)
                                .map_or_else(|| format!("part {index}"), |part| format!("{} (part {index})", part.name))
                        })
                        .collect::<Vec<_>>()
                        .join(", ");
                    report.error(
                        location(),
                        format!("Output GROUP '{name}' matches multiple node groups in {parts}. Give the intended node group a unique name and update GROUP in this CNT card."),
                    );
                }
            }
        }
    }
    rewrites
}

fn validate_dynamic_mesh(
    model: &FemModel,
    setup: &AnalysisSetup,
    report: &mut FrontistrValidationReport,
) {
    let has_fluid_elements = model.meshes.iter().any(|mesh| {
        mesh.elements
            .iter()
            .any(|element| element.element_type == ElementType::FluidTet4)
    });
    if !setup.amplitudes.is_empty() && model.meshes.len() != 1 {
        report.error("AMPLITUDE", "Named amplitudes require a single mesh");
    }
    if setup.solver.analysis_type != AnalysisType::Dynamic {
        if has_fluid_elements {
            report.error(
                "Flow mesh",
                "Flow setup for element type 3414 requires Dynamic analysis",
            );
        }
        return;
    }

    let [mesh] = model.meshes.as_slice() else {
        report.error("Dynamic mesh", "Dynamic analysis requires a single mesh");
        return;
    };
    if !has_fluid_elements && !setup.materials.iter().any(|m| m.mesh_fluid_placeholder) {
        if let Some(v) = &setup.solver.initial_velocity {
            let mut targets = mesh
                .node_sets
                .iter()
                .filter(|s| s.name.eq_ignore_ascii_case(&v.node_group));
            if targets.next().is_none_or(|s| {
                s.nodes.is_empty() || s.nodes.iter().any(|&id| mesh.node_position(id).is_none())
            }) || targets.next().is_some()
            {
                report.error(
                    "VELOCITY",
                    format!("Missing, ambiguous or invalid node group {}", v.node_group),
                );
            }
        }
        if let Some(d) = &setup.solver.dynamic {
            let target = &d.monitor_node_or_group;
            let found = match target.parse::<u32>() {
                Ok(id) => mesh.node_position(fem_core::NodeId(id)).is_some(),
                Err(_) => {
                    target.eq_ignore_ascii_case("ALL")
                        || mesh.node_sets.iter().any(|set| {
                            set.name.eq_ignore_ascii_case(target) && !set.nodes.is_empty()
                        })
                }
            };
            if !found {
                report.error("DYNAMIC", format!("Missing monitor node or group {target}"));
            }
        }
        return;
    }
    if !has_fluid_elements
        || mesh
            .elements
            .iter()
            .any(|element| element.element_type != ElementType::FluidTet4)
    {
        report.error(
            "Flow mesh",
            "Dynamic flow requires a mesh made entirely of element type 3414",
        );
        return;
    }
    if !model.contacts.is_empty() || !setup.mpc_equations.is_empty() {
        report.error(
            "Flow mesh",
            "This flow setup does not support contact pairs or MPC equations",
        );
    }
    let mut assigned = BTreeSet::new();
    for section in setup
        .sections
        .iter()
        .filter(|section| section.mesh_index == 0)
    {
        if section.kind != SectionKind::Solid
            || !setup
                .material_by_name(&section.material_name)
                .is_some_and(|material| material.mesh_fluid_placeholder)
        {
            report.error(
                &section.name,
                "Flow elements need a SOLID section with a mesh-side fluid material",
            );
            continue;
        }
        let element_ids: Box<dyn Iterator<Item = _>> = match &section.element_set_name {
            None => Box::new(mesh.elements.iter().map(|element| element.id)),
            Some(group) => {
                let Some(set) = mesh.element_sets.iter().find(|set| &set.name == group) else {
                    continue; // Reported by generic section validation.
                };
                Box::new(set.elements.iter().copied())
            }
        };
        let overlapping = element_ids.fold(false, |overlap, id| !assigned.insert(id) || overlap);
        if overlapping {
            report.error(&section.name, "Flow SOLID section assignments overlap");
        }
    }
    if mesh
        .elements
        .iter()
        .any(|element| !assigned.contains(&element.id))
    {
        report.error(
            "Flow mesh",
            "Every fluid element needs a SOLID section with a mesh-side fluid material",
        );
    }
}

fn validate_analysis_setup(
    model: &FemModel,
    setup: &AnalysisSetup,
    report: &mut FrontistrValidationReport,
) {
    for blocker in crate::cnt_writer::export_blockers(setup) {
        report.error("Setup compatibility", blocker);
    }
    if let Some(freq) = &setup.solver.frequency {
        if let [mesh] = model.meshes.as_slice() {
            if mesh.node_position(fem_core::NodeId(freq.monitor)).is_none() {
                report.error("DYNAMIC", "Missing frequency monitor node");
            }
            for l in &freq.loads {
                let mut groups = mesh
                    .node_sets
                    .iter()
                    .filter(|g| g.name.eq_ignore_ascii_case(&l.group));
                if groups.next().is_none_or(|g| {
                    g.nodes.is_empty() || g.nodes.iter().any(|&id| mesh.node_position(id).is_none())
                }) || groups.next().is_some()
                {
                    report.error("FLOAD", format!("Invalid node group {}", l.group));
                }
            }
        } else {
            report.error("Frequency", "Expected one shared mesh");
        }
        let ctrl = &setup.frontistr_control;
        if ctrl.binary_result == Some(true)
            || ctrl.subdirectories.is_some()
            || ctrl.visualizer_mesh_input
            || ctrl.visualizer_result_input
            || ctrl
                .result_header
                .as_ref()
                .is_some_and(|h| !h.ends_with(".res") || h.contains(['/', '\\']))
            || ctrl
                .visual_header
                .as_ref()
                .is_some_and(|h| h.contains(['/', '\\']))
        {
            report.error(
                "Frequency",
                "Expected local ASCII RES and local visual output",
            );
        }
    }
    let from_result = setup.solver.temperature_result.is_some();
    let control = &setup.frontistr_control;
    if from_result != control.temperature_file.is_some() {
        report.error("TEMPERATURE", "READRESULT=1 requires a matching fstrTEMP input. Select a heat RES or clear the reference.");
    }
    if from_result && control.subdirectory_limit().is_some() {
        report.error("TEMPERATURE", "READRESULT=1 requires flat result files (SUBDIR off)");
    }
    if setup.solver.analysis_type == AnalysisType::Static
        && (from_result || !setup.solver.applied_temperatures.is_empty() || !setup.solver.initial_temperatures.is_empty())
    {
        if (from_result || !setup.solver.applied_temperatures.is_empty())
            && !setup.materials.iter().any(|m| m.expansion.is_some_and(|v| v != 0.0))
        {
            report.warning("TEMPERATURE", "No nonzero thermal expansion coefficient is defined");
        }
        if let [mesh] = model.meshes.as_slice() {
            validate_heat_targets(report, mesh, &setup.solver);
        } else {
            report.error("TEMPERATURE", "Structural temperatures require a single mesh");
        }
    }
    if setup.solver.analysis_type == AnalysisType::Heat {
        if let [mesh] = model.meshes.as_slice() {
            validate_heat_targets(report, mesh, &setup.solver);
        } else {
            report.error("HEAT", "Heat conduction requires a single mesh");
        }
        if setup.sections.is_empty() {
            report.error("HEAT", "Missing thermal section");
        }
    }
    for (index, condition) in setup.boundary_conditions.iter().enumerate() {
        let location = format!("BC[{}] {}", index + 1, condition.name);
        let Some(mesh) = model.meshes.get(condition.mesh_index) else {
            report.error(
                &location,
                format!("missing mesh {}", condition.mesh_index + 1),
            );
            continue;
        };
        validate_node_target(
            report,
            &location,
            mesh,
            &condition.nodes,
            condition.ngrp_name.as_deref(),
        );
        let max_dof = if condition.rotation_center.is_some() {
            3
        } else {
            6
        };
        if condition.dof_start == 0
            || condition.dof_start > condition.dof_end
            || condition.dof_end > max_dof
        {
            report.error(
                &location,
                format!(
                    "invalid DOF range {}..={} (allowed 1..={max_dof})",
                    condition.dof_start, condition.dof_end
                ),
            );
        }
        if !condition.value.is_finite() {
            report.error(&location, "prescribed value is not finite");
        }
        if let Some(center) = &condition.rotation_center {
            validate_rotation_center(report, &location, model, center);
        }
    }

    let mut group_counts = HashMap::new();
    for (index, load) in setup.nodal_loads.iter().enumerate() {
        let location = format!("CLOAD[{}] {}", index + 1, load.name);
        let Some(mesh) = model.meshes.get(load.mesh_index) else {
            report.error(&location, format!("missing mesh {}", load.mesh_index + 1));
            continue;
        };
        validate_node_target(
            report,
            &location,
            mesh,
            &[load.node],
            load.ngrp_name.as_deref(),
        );
        let max_dof = if load.rotation_center.is_some() { 3 } else { 6 };
        if load.dof == 0 || load.dof > max_dof {
            report.error(
                &location,
                format!("invalid DOF {} (allowed 1..={max_dof})", load.dof),
            );
        }
        if !load.value.is_finite() {
            report.error(&location, "load value is not finite");
        }
        if let Some(center) = &load.rotation_center {
            validate_rotation_center(report, &location, model, center);
        }
        if let Some(group) = crate::cnt_writer::grouped_load_key(load) {
            let counts: &mut HashMap<_, usize> = group_counts.entry(group).or_default();
            *counts.entry(load.node).or_default() += 1;
        }
    }

    for (key, counts) in group_counts {
        let Some(group) = model.meshes[key.mesh_index]
            .node_sets.iter().find(|set| set.name == key.group)
        else {
            continue; // A missing group was reported above.
        };
        let occurrences = counts.values().next().copied();
        if counts.len() != group.nodes.len()
            || !group.nodes.iter().all(|node| counts.get(node).copied() == occurrences)
        {
            report.error(
                format!("CLOAD group {}", key.group),
                "group membership or repeated loads differ between nodes; a group row would change which loads FrontISTR applies",
            );
        }
    }

    for (index, load) in setup.distributed_loads.iter().enumerate() {
        let location = format!("DLOAD[{}] {}", index + 1, load.name);
        let Some(mesh) = model.meshes.get(load.mesh_index) else {
            report.error(&location, format!("missing mesh {}", load.mesh_index + 1));
            continue;
        };
        if load.target.is_empty() {
            report.error(&location, "has no target elements or faces");
        }
        if !load.value.is_finite() {
            report.error(&location, "load value is not finite");
        }
        if load.kind == DistributedLoadKind::Gravity {
            if let Some(direction) = load.direction {
                if !direction.is_finite() || direction.length_squared() <= f32::EPSILON {
                    report.error(&location, "gravity direction must be finite and non-zero");
                }
            }
        }
        for element_id in load.target.element_ids() {
            if !mesh.elements.iter().any(|element| element.id == element_id) {
                report.error(
                    &location,
                    format!("references missing element {}", element_id.0),
                );
            }
        }
        if let DistributedLoadTarget::SurfaceGroup { name, faces } = &load.target {
            let mut groups = mesh
                .surface_sets
                .iter()
                .filter(|set| set.name.eq_ignore_ascii_case(name));
            if groups.next().is_none_or(|set| set.surfaces != *faces) || groups.next().is_some() {
                report.error(
                    &location,
                    format!("surface group {name} is missing, ambiguous or changed"),
                );
            }
            // Every MSH surface is already checked by mesh validation.
        }
        if let DistributedLoadTarget::Faces(faces) = &load.target {
            for face in faces {
                if let Some(element) = mesh.elements.iter().find(|item| item.id == face.element) {
                    let face_count = element.face_node_ids().len() as u32;
                    if face.local_face.0 == 0 || face.local_face.0 > face_count {
                        report.error(
                            &location,
                            format!(
                                "element {} has no local face P{}",
                                face.element.0, face.local_face.0
                            ),
                        );
                    }
                }
            }
        }
    }

    let mut material_names = BTreeSet::new();
    for (index, material) in setup.materials.iter().enumerate() {
        let location = format!("Material[{}] {}", index + 1, material.name);
        if material.name.trim().is_empty() {
            report.error(&location, "name is empty");
        } else if !material_names.insert(material.name.as_str()) {
            report.error(&location, "material name is duplicated");
        }
        if material.thermal.is_some() || material.is_fluid() {
            // Fluid properties and the analysis type are checked by CNT export validation.
            continue;
        }
        if material.hyperelastic.is_none() {
            match material.young_modulus {
                Some(value) if value.is_finite() && value > 0.0 => {}
                Some(_) => report.error(&location, "Young's modulus must be finite and positive"),
                None => report.error(&location, "Young's modulus is not defined"),
            }
            match material.poisson_ratio {
                Some(value) if value.is_finite() && value > -1.0 && value < 0.5 => {}
                Some(_) => report.error(
                    &location,
                    "Poisson ratio must be finite and between -1 and 0.5",
                ),
                None => report.warning(&location, "Poisson ratio is not defined; export uses 0"),
            }
        }
        if let Some(density) = material.density {
            if !density.is_finite() || density <= 0.0 {
                report.error(&location, "density must be finite and positive");
            }
        }
    }

    for (index, section) in setup.sections.iter().enumerate() {
        let location = format!("Section[{}] {}", index + 1, section.name);
        let Some(mesh) = model.meshes.get(section.mesh_index) else {
            report.error(
                &location,
                format!("missing mesh {}", section.mesh_index + 1),
            );
            continue;
        };
        if !setup
            .materials
            .iter()
            .any(|material| material.name == section.material_name)
        {
            report.error(
                &location,
                format!("references missing material {}", section.material_name),
            );
        }
        if let Some(group) = section.element_set_name.as_deref() {
            if !mesh.element_sets.iter().any(|set| set.name == group) {
                report.error(
                    &location,
                    format!("references missing element group {group}"),
                );
            }
        }
        match section.kind {
            SectionKind::Solid => {}
            SectionKind::Shell { thickness }
            | SectionKind::ShellWithIntegration { thickness, .. } => {
                if !thickness.is_finite() || thickness <= 0.0 {
                    report.error(&location, "shell thickness must be finite and positive");
                }
                if let SectionKind::ShellWithIntegration { integration_points, .. } = section.kind {
                    if !(1..=i32::MAX as u32).contains(&integration_points) {
                        report.error(&location, "shell integration point count must be positive");
                    }
                }
            }
            SectionKind::Beam { area } | SectionKind::BeamWithProperties { area, .. } => {
                if !area.is_finite() || area <= 0.0 {
                    report.error(&location, "beam area must be finite and positive");
                }
                if let SectionKind::BeamWithProperties { axis, iyy, izz, torsion, .. } = section.kind {
                    if !axis.into_iter().all(f32::is_finite) || axis == [0.0; 3] {
                        report.error(&location, "beam reference axis must be finite and nonzero");
                    }
                    if ![iyy, izz, torsion].into_iter().all(|value| value.is_finite() && value > 0.0) {
                        report.error(&location, "beam inertias and torsion must be finite and positive");
                    }
                }
            }
        }
    }

    for (index, equation) in setup.mpc_equations.iter().enumerate() {
        let location = format!("MPC[{}] {}", index + 1, equation.name);
        if !equation.is_valid() {
            report.error(
                &location,
                "requires at least two finite terms, valid DOFs, and a finite constant",
            );
        }
        for (term_index, term) in equation.terms.iter().enumerate() {
            let exists = model
                .meshes
                .get(term.mesh_index)
                .is_some_and(|mesh| mesh.node_position(term.node).is_some());
            if !exists {
                report.error(
                    &location,
                    format!(
                        "term {} references missing part {} / node {}",
                        term_index + 1,
                        term.mesh_index + 1,
                        term.node.0
                    ),
                );
            }
        }
    }

    if setup.solver.substeps == 0 || setup.solver.substeps > i32::MAX as u32 {
        report.error("Solver", "substeps must be in 1..=2147483647");
    }

    if setup.solver.analysis_type == AnalysisType::NlStatic
        && setup.solver.nonlinear_steps.is_empty()
    {
        if setup.solver.nonlinear_max_iterations == 0
            || setup.solver.nonlinear_max_iterations > i32::MAX as u32
        {
            report.error(
                "Nonlinear step",
                "maximum iterations must be in 1..=2147483647",
            );
        }
        if !setup.solver.nonlinear_convergence_tol.is_finite()
            || setup.solver.nonlinear_convergence_tol <= 0.0
        {
            report.error(
                "Nonlinear step",
                "convergence tolerance must be finite and positive",
            );
        }
    }

    if setup.boundary_conditions.is_empty()
        && setup.solver.fixed_temperatures.is_empty()
        && setup.solver.heat_exchanges.is_empty()
        && setup.solver.heat.has_steady()
    {
        report.warning("Setup", "no boundary conditions are defined");
    }
    if setup.materials.is_empty() {
        report.warning("Setup", "no materials are defined");
    }
    if setup.sections.is_empty() {
        report.warning("Setup", "no sections are assigned");
    }
}

fn validate_heat_targets(
    report: &mut FrontistrValidationReport,
    mesh: &fem_core::FemMesh,
    s: &fem_core::SolverSettings,
) {
    use fem_core::{ElementType, HeatFluxKind};
    let node_ok = |name: &str| {
        if let Ok(id) = name.parse::<u32>() {
            return mesh.node_position(fem_core::NodeId(id)).is_some();
        }
        if name.eq_ignore_ascii_case("ALL") {
            return !mesh.nodes.is_empty();
        }
        let mut sets = mesh
            .node_sets
            .iter()
            .filter(|g| g.name.eq_ignore_ascii_case(name));
        sets.next().is_some_and(|set| {
            !set.nodes.is_empty() && set.nodes.iter().all(|&n| mesh.node_position(n).is_some())
        }) && sets.next().is_none()
    };
    for bc in &s.fixed_temperatures {
        if !node_ok(&bc.node_group) {
            report.error(
                "FIXTEMP",
                format!(
                    "Missing, ambiguous or invalid node group or ID {}",
                    bc.node_group
                ),
            );
        }
    }
    for row in &s.applied_temperatures {
        if !node_ok(&row.node_group) {
            report.error("TEMPERATURE", format!("Invalid node or group {}", row.node_group));
        }
    }
    for row in &s.initial_temperatures {
        if !node_ok(&row.node_group) {
            report.error(
                "INITIAL_CONDITION",
                format!("Invalid temperature group {}", row.node_group),
            );
        }
    }
    let elements = std::cell::OnceCell::new();
    let by_id = || {
        elements.get_or_init(|| {
            mesh.elements
                .iter()
                .map(|el| (el.id, el))
                .collect::<std::collections::HashMap<_, _>>()
        })
    };
    let valid_face = |el: &fem_core::FemElement, face: u32| {
        let faces = match el.element_type {
            ElementType::Tet4 | ElementType::Tet10 => 4,
            ElementType::Prism6 | ElementType::Prism15 => 5,
            ElementType::Hex8 | ElementType::Hex20 => 6,
            ElementType::Tri3 | ElementType::Tri6 => 3,
            ElementType::Quad4 | ElementType::Quad8 => 4,
            _ => return false,
        };
        face <= faces
    };
    let element_ok = |target: &str, face: u32| {
        let lookup = by_id();
        let valid = |el: &fem_core::FemElement| valid_face(el, face);
        if let Ok(id) = target.parse::<u32>() {
            lookup
                .get(&fem_core::ElementId(id))
                .copied()
                .is_some_and(valid)
        } else if target.eq_ignore_ascii_case("ALL") {
            !mesh.elements.is_empty() && mesh.elements.iter().all(valid)
        } else {
            let mut sets = mesh
                .element_sets
                .iter()
                .filter(|g| g.name.eq_ignore_ascii_case(target));
            sets.next().is_some_and(|set| {
                !set.elements.is_empty()
                    && set
                        .elements
                        .iter()
                        .all(|id| lookup.get(id).copied().is_some_and(valid))
            }) && sets.next().is_none()
        }
    };
    let surface_ok = |target: &str| {
        let mut sets = mesh
            .surface_sets
            .iter()
            .filter(|g| g.name.eq_ignore_ascii_case(target));
        sets.next().is_some_and(|set| {
            !set.surfaces.is_empty()
                && set.surfaces.iter().all(|r| {
                    r.local_face.0 > 0
                        && by_id()
                            .get(&r.element)
                            .is_some_and(|el| valid_face(el, r.local_face.0))
                })
        }) && sets.next().is_none()
    };
    for flux in &s.heat_fluxes {
        let target = &flux.target;
        if flux.kind == HeatFluxKind::Surface {
            if !surface_ok(target) {
                report.error("SFLUX", format!("Invalid surface group or local face in {target}"));
            }
        } else if flux.kind == HeatFluxKind::Node {
            if !node_ok(target) {
                report.error("CFLUX", format!("Invalid node or group {target}"));
            }
        } else {
            let face = match flux.kind {
                HeatFluxKind::Face(n) => n as u32,
                _ => 0,
            };
            if !element_ok(target, face) {
                report.error(
                    "DFLUX",
                    format!(
                        "Invalid element, group or face for {target} ({:?})",
                        flux.kind
                    ),
                );
            }
        }
    }
    for exchange in &s.heat_exchanges {
        let target = &exchange.target;
        if let Some(n) = exchange.face {
            if !element_ok(target, n as u32) {
                report.error(
                    exchange.keyword(),
                    format!("Invalid element or group {target} for {}{n}", exchange.kind.prefix()),
                );
            }
        } else if !surface_ok(target) {
            report.error(
                exchange.keyword(),
                format!("Invalid surface group or local face in {target}"),
            );
        }
    }
}

fn validate_node_target(
    report: &mut FrontistrValidationReport,
    location: &str,
    mesh: &fem_core::FemMesh,
    nodes: &[fem_core::NodeId],
    group: Option<&str>,
) {
    if let Some(group) = group {
        if group.trim().is_empty() {
            report.error(location, "node group name is empty");
        } else if !mesh.node_sets.iter().any(|set| set.name == group) {
            report.error(location, format!("references missing node group {group}"));
        }
        return;
    }
    if nodes.is_empty() {
        report.error(location, "has no target nodes");
    }
    for node in nodes {
        if mesh.node_position(*node).is_none() {
            report.error(location, format!("references missing node {}", node.0));
        }
    }
}

fn validate_rotation_center(
    report: &mut FrontistrValidationReport,
    location: &str,
    model: &FemModel,
    center: &RotationCenter,
) {
    let Some(mesh) = model.meshes.get(center.mesh_index) else {
        report.error(
            location,
            format!(
                "rotation center references missing mesh {}",
                center.mesh_index + 1
            ),
        );
        return;
    };
    if let Some(group) = center.ngrp_name.as_deref() {
        if group.trim().is_empty() || !mesh.node_sets.iter().any(|set| set.name == group) {
            report.error(
                location,
                format!("rotation center references missing node group {group}"),
            );
        }
    } else if let Some(node) = center.node {
        if mesh.node_position(node).is_none() {
            report.error(
                location,
                format!("rotation center references missing node {}", node.0),
            );
        }
    } else {
        report.error(location, "rotation center has no node or node group");
    }
}

fn validate_contacts(
    model: &FemModel,
    setup: &AnalysisSetup,
    report: &mut FrontistrValidationReport,
) {
    let mut names = BTreeSet::new();
    for (index, contact) in model.contacts.iter().enumerate() {
        let location = format!("Contact[{}] {}", index + 1, contact.name);
        if contact.name.trim().is_empty() {
            report.error(&location, "name is empty");
        } else if !names.insert(contact.name.to_ascii_uppercase()) {
            report.error(&location, "contact name is duplicated");
        }
        validate_surface_ref(report, &location, model, contact.master, "master");
        match contact.slave {
            ContactSlaveRef::Surface(reference) => {
                validate_surface_ref(report, &location, model, reference, "slave")
            }
            ContactSlaveRef::Nodes(reference) => {
                let valid = model
                    .meshes
                    .get(reference.mesh_index)
                    .and_then(|mesh| mesh.node_sets.get(reference.node_set_index));
                match valid {
                    Some(set) if !set.nodes.is_empty() => {}
                    Some(_) => report.error(&location, "slave node group is empty"),
                    None => report.error(&location, "slave node group does not exist"),
                }
            }
        }
        if !contact.friction_coefficient.is_finite() || contact.friction_coefficient < 0.0 {
            report.error(
                &location,
                "friction coefficient must be finite and non-negative",
            );
        }
        if let Some(penalty) = contact.penalty_factor {
            if !penalty.is_finite() || penalty <= 0.0 {
                report.error(&location, "penalty factor must be finite and positive");
            }
        }
    }
    if !model.contacts.is_empty()
        && setup.solver.analysis_type != AnalysisType::NlStatic
        && !setup.solver.nonlinear_newmark()
    {
        report.error(
            "Solver",
            "contact definitions require Nonlinear static analysis or nonlinear Newmark dynamics",
        );
    }
}

fn validate_surface_ref(
    report: &mut FrontistrValidationReport,
    location: &str,
    model: &FemModel,
    reference: fem_core::SurfaceSetRef,
    side: &str,
) {
    let valid = model
        .meshes
        .get(reference.mesh_index)
        .and_then(|mesh| mesh.surface_sets.get(reference.surface_set_index));
    match valid {
        Some(set) if !set.surfaces.is_empty() => {}
        Some(_) => report.error(location, format!("{side} surface group is empty")),
        None => report.error(location, format!("{side} surface group does not exist")),
    }
}

/// Writes a complete FrontISTR input set into `dir`.
///
/// Multi-part models are flattened into one HEC-MW mesh. Analysis targets
/// are remapped using the same offsets as the mesh writer, so this function
/// is the single boundary where assembly numbering is coordinated.
pub fn write_frontistr_project(
    dir: impl AsRef<Path>,
    stem: &str,
    model: &FemModel,
    setup: &AnalysisSetup,
) -> Result<FrontistrExportSummary, FrontistrExportError> {
    write_project_inputs(dir.as_ref(), stem, model, setup, None)
}

/// Writes and publishes the entire MPI input set before partitioning starts.
pub fn write_parallel_frontistr_project(
    dir: impl AsRef<Path>,
    stem: &str,
    model: &FemModel,
    setup: &AnalysisSetup,
    partition_prefix: &str,
    ranks: u16,
) -> Result<FrontistrExportSummary, FrontistrExportError> {
    if let Some(partition) = &setup.frontistr_partition {
        crate::partition_control::validate(partition, ranks, !model.contacts.is_empty())
            .map_err(|error| FrontistrExportError::new("hecmw_part_ctrl.dat", error))?;
    }
    write_project_inputs(dir.as_ref(), stem, model, setup, Some((partition_prefix, ranks)))
}

/// Stage the chosen snapshot under a local, immutable name. Never overwrite an
/// unrelated file or use the structural result header as the temperature source.
fn stage_temperature(
    destination: &Path,
    stage: &Path,
    stem: &str,
    mesh: &fem_core::FemMesh,
    settings: &mut fem_core::FrontistrControlSettings,
) -> io::Result<Option<String>> {
    let Some(source) = settings.temperature_file.as_ref() else { return Ok(None) };
    let input = std::fs::canonicalize(source)?;
    if !input.is_file() {
        return Err(io::Error::other("Select a regular temperature RES file"));
    }
    let output = settings.result_header(stem).into_owned();
    let output_path = destination.join(format!("{output}.0.1"));
    if output_path.canonicalize().is_ok_and(|path| path == input) {
        return Err(io::Error::other("Choose another output folder: fstrRES would overwrite the selected heat RES"));
    }
    let text = std::fs::read_to_string(input)?;
    crate::native_result::validate_temperature_frame(&text, mesh).map_err(io::Error::other)?;
    for n in 1..=10000 {
        let header = format!("bevyistr_temperature_{n}.res");
        if output.eq_ignore_ascii_case(&header) || settings.visual_header.as_ref()
            .is_some_and(|v| v.eq_ignore_ascii_case(&header)) {
            continue;
        }
        let name = format!("{header}.0.1");
        let target = destination.join(&name);
        match std::fs::symlink_metadata(&target) {
            Ok(meta) => {
                if !meta.is_file() || meta.len() != text.len() as u64
                    || std::fs::read(&target)? != text.as_bytes() {
                    continue;
                }
                settings.temperature_file = Some(name.into());
                return Ok(None);
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                std::fs::write(stage.join(&name), text.as_bytes())?;
                settings.temperature_file = Some((&name).into());
                return Ok(Some(name));
            }
            Err(e) => return Err(e),
        }
    }
    Err(io::Error::other("No free temperature input name"))
}

fn write_project_inputs(
    destination: &Path,
    stem: &str,
    model: &FemModel,
    setup: &AnalysisSetup,
    parallel: Option<(&str, u16)>,
) -> Result<FrontistrExportSummary, FrontistrExportError> {
    let (validation, output_group_rewrites) = validate_project_and_output_groups(model, setup);
    if validation.has_errors() {
        return Err(FrontistrExportError::validation(&validation));
    }

    if !crate::staged_inputs::is_project_name(stem) {
        return Err(FrontistrExportError::new(
            "project file name",
            io::Error::new(io::ErrorKind::InvalidInput, "Expected a simple file stem"),
        ));
    }
    let staged = crate::staged_inputs::StagedInputs::new(destination)
        .map_err(|error| FrontistrExportError::new("staging project input", error))?;
    let dir = staged.path();

    let frequency = setup.solver.frequency.is_some();
    if frequency && parallel.is_some() {
        return Err(FrontistrExportError::new(
            "Frequency",
            io::Error::other("Choose Direct for the two-stage frequency workflow"),
        ));
    }
    if parallel.is_some() && setup.solver.temperature_result.is_some() {
        return Err(FrontistrExportError::new("fstrTEMP",
            io::Error::other("Choose Direct for single-frame READRESULT=1")));
    }
    let mut control = setup.frontistr_control.clone();
    let temperature = if control.temperature_file.is_some() {
        stage_temperature(destination, dir, stem, &model.meshes[0], &mut control)
            .map_err(|e| FrontistrExportError::new("fstrTEMP", e))?
    } else {
        None
    };
    let freq_stem = format!("{stem}_freq");
    let ctrl = HecmwCtrlParams {
        mesh_name: stem,
        cnt_name: if frequency { &freq_stem } else { stem },
        result_name: stem,
    };
    if let Some((prefix, ranks)) = parallel {
        crate::ctrl_writer::write_parallel_hecmw_ctrl_with_settings(
            dir,
            &ctrl,
            prefix,
            ranks,
            &setup.frontistr_control,
            setup.frontistr_partition.as_ref(),
        )
        .map_err(|error| FrontistrExportError::new("parallel control files", error))?;
    } else {
        write_hecmw_ctrl_with_settings(dir, &ctrl, &control)
            .map_err(|error| FrontistrExportError::new("hecmw_ctrl.dat", error))?;
    }

    let part_count = model.meshes.len();
    let mut remapped_setup;
    let setup = if part_count > 1 {
        remapped_setup = remap_setup_for_assembly(setup, &assembly_id_offsets(model));
        prefix_assembly_group_references(&mut remapped_setup, model);
        for rewrite in output_group_rewrites {
            remapped_setup.output.get_mut(rewrite.target).cards[rewrite.card_index].header =
                rewrite.header;
        }
        &remapped_setup
    } else {
        setup
    };

    let msh_name = format!("{stem}.msh");
    let msh_path = dir.join(&msh_name);
    let (node_count, element_count, part_count) = if part_count > 1 {
        write_msh_assembly_with_setup(&msh_path, model, setup)
            .map_err(|error| FrontistrExportError::new(&msh_name, error))?
    } else {
        let (nodes, elements) = write_msh_file_with_setup(&msh_path, model, 0, setup)
            .map_err(|error| FrontistrExportError::new(&msh_name, error))?;
        (nodes, elements, model.meshes.len())
    };

    let cnt_name = format!("{}.cnt", ctrl.cnt_name);
    let cnt_path = dir.join(&cnt_name);
    let (boundary_condition_count, load_count, material_count, section_count, contact_count) =
        write_cnt_file_with_contacts(&cnt_path, setup, &model.contacts)
            .map_err(|error| FrontistrExportError::new(&cnt_name, error))?;

    let mut files = vec![msh_name.as_str(), cnt_name.as_str()];
    let eigen_stem = format!("{stem}_eigen");
    let eigen_name = format!("{eigen_stem}.cnt");
    if frequency {
        let mut eigen = setup.clone();
        eigen.solver.analysis_type = AnalysisType::Eigen;
        eigen.solver.frequency = None;
        // Both stages use the single MSH material definition.
        eigen.materials.clear();
        write_cnt_file_with_contacts(dir.join(&eigen_name), &eigen, &[])
            .map_err(|e| FrontistrExportError::new(&eigen_name, e))?;
        let result = setup.frontistr_control.result_header(stem);
        let history = format!("{}_dyna.res", result.trim_end_matches(".res"));
        eigen.frontistr_control.result_header = Some(format!("eig_{result}"));
        let active = dir.join("hecmw_ctrl.dat");
        let controls = || -> io::Result<()> {
            let mut second = std::fs::read_to_string(&active)?;
            second.push_str(&format!("!RESULT, NAME=fstrDYNA, IO=OUT\n {history}\n!RESULT, NAME=result-in, IO=IN\n eig_{result}\n"));
            write_hecmw_ctrl_with_settings(
                dir,
                &HecmwCtrlParams {
                    cnt_name: &eigen_stem,
                    ..ctrl
                },
                &eigen.frontistr_control,
            )?;
            std::fs::rename(&active, dir.join("hecmw_ctrl_eigen.dat"))?;
            std::fs::write(dir.join("hecmw_ctrl_freq.dat"), &second)?;
            std::fs::write(&active, second)
        };
        controls().map_err(|e| FrontistrExportError::new("Frequency controls", e))?;
        files.extend([
            &eigen_name[..],
            "hecmw_ctrl_eigen.dat",
            "hecmw_ctrl_freq.dat",
        ]);
    }
    if parallel.is_some() {
        files.push("hecmw_part_ctrl.dat");
    }
    if let Some(name) = temperature.as_deref() {
        files.push(name);
    }
    files.push("hecmw_ctrl.dat");
    crate::ctrl_writer::prepare_output_directories(destination, &setup.frontistr_control)
        .map_err(|error| FrontistrExportError::new("result output directories", error))?;
    staged.publish(&files)
        .map_err(|error| FrontistrExportError::new("replacing project input", error))?;

    Ok(FrontistrExportSummary {
        node_count,
        element_count,
        part_count,
        boundary_condition_count,
        load_count,
        material_count,
        section_count,
        contact_count,
        mpc_equation_count: setup.mpc_equations.len(),
    })
}

/// Clones an analysis setup and remaps every mesh-scoped node/element target
/// into the flattened assembly ID space.
pub fn remap_setup_for_assembly(setup: &AnalysisSetup, offsets: &[(u32, u32)]) -> AnalysisSetup {
    let mut remapped = setup.clone();

    remapped.boundary_conditions = setup
        .boundary_conditions
        .iter()
        .map(|condition| BoundaryCondition {
            nodes: condition
                .nodes
                .iter()
                .map(|&node| remap_node(offsets, condition.mesh_index, node))
                .collect(),
            rotation_center: condition
                .rotation_center
                .as_ref()
                .map(|center| remap_rotation_center(center, offsets)),
            ..condition.clone()
        })
        .collect();

    remapped.nodal_loads = setup
        .nodal_loads
        .iter()
        .map(|load| NodalLoad {
            node: remap_node(offsets, load.mesh_index, load.node),
            rotation_center: load
                .rotation_center
                .as_ref()
                .map(|center| remap_rotation_center(center, offsets)),
            ..load.clone()
        })
        .collect();

    remapped.distributed_loads = setup
        .distributed_loads
        .iter()
        .map(|load| {
            let mut target = load.target.clone();
            match &mut target {
                DistributedLoadTarget::Elements(elements) => {
                    for id in elements {
                        *id = remap_element(offsets, load.mesh_index, *id);
                    }
                }
                DistributedLoadTarget::Faces(faces)
                | DistributedLoadTarget::SurfaceGroup { faces, .. } => {
                    for face in faces {
                        face.element = remap_element(offsets, load.mesh_index, face.element);
                    }
                }
            }

            DistributedLoad {
                target,
                ..load.clone()
            }
        })
        .collect();

    remapped
}

fn remap_rotation_center(center: &RotationCenter, offsets: &[(u32, u32)]) -> RotationCenter {
    RotationCenter {
        node: center
            .node
            .map(|node| remap_node(offsets, center.mesh_index, node)),
        ..center.clone()
    }
}

/// Keeps compact node-group references in `.cnt` aligned with the part
/// prefixes used by the flattened assembly's `.msh` groups.
fn prefix_assembly_group_references(setup: &mut AnalysisSetup, model: &FemModel) {
    let prefixes = part_group_prefixes(model);
    for condition in &mut setup.boundary_conditions {
        if let Some(group) = &mut condition.ngrp_name {
            *group = format!("{}_{}", prefixes[condition.mesh_index], group);
        }
        prefix_rotation_center_group(condition.rotation_center.as_mut(), &prefixes);
    }
    for load in &mut setup.nodal_loads {
        if let Some(group) = &mut load.ngrp_name {
            *group = format!("{}_{}", prefixes[load.mesh_index], group);
        }
        prefix_rotation_center_group(load.rotation_center.as_mut(), &prefixes);
    }
    for load in &mut setup.distributed_loads {
        if let DistributedLoadTarget::SurfaceGroup { name, .. } = &mut load.target {
            *name = format!("{}_{}", prefixes[load.mesh_index], name);
        }
    }
}

fn prefix_rotation_center_group(center: Option<&mut RotationCenter>, prefixes: &[String]) {
    let Some(center) = center else {
        return;
    };
    if let Some(group) = &mut center.ngrp_name {
        *group = format!("{}_{}", prefixes[center.mesh_index], group);
    }
}

#[cfg(test)]
mod tests {
    use fem_core::{
        BoundaryCondition, ContactPair, ContactType, DistributedLoad, DistributedLoadKind,
        DistributedLoadTarget, ElementFaceRef, ElementId, FemSurfaceSet, LocalFaceId, MpcEquation,
        MpcTerm, NodalLoad, NodeId, SectionKind, SurfaceSetRef,
    };

    use super::*;

    #[test]
    fn blocks_compact_load_when_its_node_coverage_changes() {
        let mut model = FemModel::demo_hex8();
        let nodes = model.meshes[0].nodes.iter().take(2).map(|node| node.id).collect::<Vec<_>>();
        model.meshes[0].node_sets.push(fem_core::FemNodeSet {
            name: "LOADED".into(),
            nodes: nodes.clone(),
        });
        let mut setup = AnalysisSetup::default();
        for node in nodes {
            setup.nodal_loads.push(NodalLoad {
                group_id: 1,
                name: "LOADED".into(),
                mesh_index: 0,
                node,
                ngrp_name: Some("LOADED".into()),
                amplitude: None,
                rotation_center: None,
                dof: 1,
                value: 3.0,
            });
        }
        assert!(!validate_frontistr_project(&model, &setup).has_errors());
        setup.nodal_loads.push(setup.nodal_loads[0].clone());
        let report = validate_frontistr_project(&model, &setup);
        assert!(report.has_errors());
        assert!(report.summary(10).contains("repeated loads differ between nodes"));
    }

    #[test]
    fn blocked_partition_path_does_not_replace_any_input_files() {
        let directory = tempfile::tempdir().unwrap();
        let dir = directory.path();
        for name in ["old.msh", "old.cnt", "hecmw_ctrl.dat"] {
            std::fs::write(dir.join(name), name).unwrap();
        }
        std::fs::create_dir(dir.join("hecmw_part_ctrl.dat")).unwrap();
        let model = FemModel::demo_hex8();
        let setup = AnalysisSetup::default();
        assert!(write_parallel_frontistr_project(dir, "old", &model, &setup, "ranks", 2).is_err());
        for name in ["old.msh", "old.cnt", "hecmw_ctrl.dat"] {
            assert_eq!(std::fs::read_to_string(dir.join(name)).unwrap(), name);
        }
    }

    #[test]
    fn blocked_mesh_path_does_not_replace_the_existing_control_file() {
        let directory = tempfile::tempdir().unwrap();
        let dir = directory.path();
        std::fs::write(dir.join("hecmw_ctrl.dat"), "existing control").unwrap();
        std::fs::create_dir(dir.join("collision.msh")).unwrap();

        let model = FemModel::demo_hex8();
        let setup = AnalysisSetup::default();
        assert!(!validate_frontistr_project(&model, &setup).has_errors());
        assert!(write_frontistr_project(dir, "collision", &model, &setup).is_err());
        assert_eq!(
            std::fs::read_to_string(dir.join("hecmw_ctrl.dat")).unwrap(),
            "existing control"
        );
        assert!(!dir.join("collision.cnt").exists());
    }

    #[test]
    fn named_output_groups_follow_unique_assembly_node_groups() {
        let mut model = FemModel::single_mesh("Housing", fem_core::FemMesh::demo_hex8());
        model.add_mesh("Cover plate", fem_core::FemMesh::demo_hex8());
        for (part, name, node) in [(0, "SUPPORT", NodeId(2)), (1, "FIX", NodeId(1))] {
            model.meshes[part].node_sets.push(fem_core::FemNodeSet {
                name: name.into(),
                nodes: vec![node],
            });
        }
        let mut setup = AnalysisSetup::default();
        let res = "!OUTPUT_RES, group = Fix  , ACTION=SUM # GROUP=ignored";
        let vis = "!OUTPUT_VIS, ACTION=FUTURE, GROUP=SUPPORT";
        let all = "!OUTPUT_VIS, GROUP=all";
        let lines = vec!["REACTION, ON".into(), "!! preserve this line".into()];
        for (target, header) in [
            (OutputTarget::Res, res),
            (OutputTarget::Vis, vis),
            (OutputTarget::Vis, all),
        ] {
            setup.output.get_mut(target).cards.push(fem_core::OutputCard {
                header: header.into(),
                lines: lines.clone(),
            });
        }

        let dir = tempfile::tempdir().unwrap();
        write_frontistr_project(dir.path(), "outputs", &model, &setup).unwrap();
        let mesh = crate::load_mesh_project(dir.path().join("outputs.msh")).unwrap().mesh;
        let control = crate::load_cnt_file(dir.path().join("outputs.cnt"), &mesh, 0).unwrap();
        assert!(control.import_issues.is_empty(), "{:?}", control.import_issues);

        for (target, index, expected_header) in [
            (OutputTarget::Res, 1, "!OUTPUT_RES, group = COVER_PLATE_FIX  , ACTION=SUM # GROUP=ignored"),
            (OutputTarget::Vis, 1, "!OUTPUT_VIS, ACTION=FUTURE, GROUP=HOUSING_SUPPORT"),
            (OutputTarget::Vis, 2, all),
        ] {
            let card = &control.output.get(target).cards[index];
            assert_eq!(card.header, expected_header);
            assert_eq!(card.lines, lines);
        }
        for (part, group, node) in [(0, "HOUSING_SUPPORT", NodeId(2)), (1, "COVER_PLATE_FIX", NodeId(1))] {
            let nodes = &mesh.node_sets.iter().find(|set| set.name == group).unwrap().nodes;
            assert_eq!(nodes, &[remap_node(&assembly_id_offsets(&model), part, node)]);
        }
        assert_eq!(setup.output.res.cards[1].header, res);
        assert_eq!(setup.output.vis.cards[1].header, vis);
    }

    #[test]
    fn unresolved_output_group_reports_the_card_without_staging_files() {
        let mut model = FemModel::single_mesh("Housing", fem_core::FemMesh::demo_hex8());
        model.add_mesh("Cover", fem_core::FemMesh::demo_hex8());
        for mesh in &mut model.meshes {
            mesh.node_sets.push(fem_core::FemNodeSet {
                name: "FIX".into(),
                nodes: vec![NodeId(1)],
            });
        }
        let mut setup = AnalysisSetup::default();
        let dir = tempfile::tempdir().unwrap();
        for (parameters, diagnostic) in [
            ("GROUP=FIX", "matches multiple node groups in Housing (part 1), Cover (part 2)"),
            ("GROUP=MISSING", "Output GROUP 'MISSING' is missing"),
            ("GROUP=FIX, GROUP=ALL", "GROUP is specified more than once"),
            ("GROUP", "GROUP has no value"),
        ] {
            setup.output.res.cards.truncate(1);
            setup.output.res.cards.push(fem_core::OutputCard {
                header: format!("!OUTPUT_RES, {parameters}"),
                lines: vec!["REACTION, ON".into()],
            });
            let error = write_frontistr_project(dir.path(), "blocked", &model, &setup)
                .unwrap_err()
                .to_string();
            assert!(error.contains("!OUTPUT_RES card 2"), "{error}");
            assert!(error.contains(diagnostic), "{error}");
            assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
        }
    }

    #[test]
    fn single_part_output_group_keeps_its_header() {
        let mut model = FemModel::demo_hex8();
        model.meshes[0].node_sets.push(fem_core::FemNodeSet {
            name: "FIX".into(),
            nodes: vec![NodeId(1)],
        });
        let mut setup = AnalysisSetup::default();
        let header = "!OUTPUT_RES, GROUP=FIX, ACTION=SUM";
        setup.output.res.cards.push(fem_core::OutputCard {
            header: header.into(),
            lines: vec!["REACTION, ON".into()],
        });

        let dir = tempfile::tempdir().unwrap();
        write_frontistr_project(dir.path(), "single", &model, &setup).unwrap();
        let cnt = std::fs::read_to_string(dir.path().join("single.cnt")).unwrap();
        assert!(cnt.lines().any(|line| line == header));
    }

    #[test]
    fn remaps_every_mesh_scoped_analysis_target() {
        let setup = AnalysisSetup {
            boundary_conditions: vec![BoundaryCondition {
                group_id: 1,
                name: "fixed".into(),
                mesh_index: 1,
                nodes: vec![NodeId(2)],
                ngrp_name: None,
                amplitude: None,
                rotation_center: Some(RotationCenter::from_node(1, NodeId(4))),
                dof_start: 1,
                dof_end: 3,
                value: 0.0,
            }],
            nodal_loads: vec![NodalLoad {
                group_id: 1,
                name: "force".into(),
                mesh_index: 1,
                node: NodeId(3),
                ngrp_name: None,
                amplitude: None,
                rotation_center: Some(RotationCenter::from_node(1, NodeId(5))),
                dof: 1,
                value: 10.0,
            }],
            distributed_loads: vec![DistributedLoad {
                group_id: 1,
                name: "pressure".into(),
                mesh_index: 1,
                target: DistributedLoadTarget::Faces(vec![ElementFaceRef::new(
                    ElementId(4),
                    LocalFaceId(2),
                )]),
                kind: DistributedLoadKind::Pressure,
                value: 2.0,
                direction: None,
            }],
            ..Default::default()
        };

        let remapped = remap_setup_for_assembly(&setup, &[(0, 0), (100, 200)]);

        assert_eq!(remapped.boundary_conditions[0].nodes, vec![NodeId(102)]);
        assert_eq!(remapped.nodal_loads[0].node, NodeId(103));
        assert_eq!(
            remapped.boundary_conditions[0]
                .rotation_center
                .as_ref()
                .and_then(|center| center.node),
            Some(NodeId(104))
        );
        assert_eq!(
            remapped.nodal_loads[0]
                .rotation_center
                .as_ref()
                .and_then(|center| center.node),
            Some(NodeId(105))
        );
        assert_eq!(
            remapped.distributed_loads[0].target,
            DistributedLoadTarget::Faces(vec![
                ElementFaceRef::new(ElementId(204), LocalFaceId(2),)
            ])
        );
    }

    #[test]
    fn prefixes_compact_group_references_for_assembly() {
        let mut model = FemModel::demo_hex8();
        let second_mesh = model.meshes[0].clone();
        model.add_mesh("SECOND", second_mesh);
        let mut setup = AnalysisSetup {
            boundary_conditions: vec![BoundaryCondition {
                group_id: 1,
                name: "fixed".into(),
                mesh_index: 1,
                nodes: vec![NodeId(0)],
                ngrp_name: Some("FIX".into()),
                amplitude: None,
                rotation_center: Some(RotationCenter::from_group(1, "CENTER", Some(NodeId(0)))),
                dof_start: 1,
                dof_end: 3,
                value: 0.0,
            }],
            nodal_loads: vec![NodalLoad {
                group_id: 1,
                name: "force".into(),
                mesh_index: 1,
                node: NodeId(0),
                ngrp_name: Some("LOAD".into()),
                amplitude: None,
                rotation_center: None,
                dof: 1,
                value: 1.0,
            }],
            ..Default::default()
        };

        prefix_assembly_group_references(&mut setup, &model);

        assert_eq!(
            setup.boundary_conditions[0].ngrp_name.as_deref(),
            Some("SECOND_FIX")
        );
        assert_eq!(
            setup.nodal_loads[0].ngrp_name.as_deref(),
            Some("SECOND_LOAD")
        );
        assert_eq!(
            setup.boundary_conditions[0]
                .rotation_center
                .as_ref()
                .and_then(|center| center.ngrp_name.as_deref()),
            Some("SECOND_CENTER")
        );
    }

    #[test]
    fn writes_coordinated_contact_definitions_to_mesh_and_control_files() {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "bevyistr_frontistr_export_{}_{}",
            std::process::id(),
            unique
        ));
        std::fs::create_dir(&dir).unwrap();

        let mut model = FemModel::demo_hex8();
        model.meshes[0].surface_sets = vec![
            FemSurfaceSet {
                name: "MASTER".into(),
                surfaces: vec![ElementFaceRef::new(ElementId(0), LocalFaceId(1))],
            },
            FemSurfaceSet {
                name: "SLAVE".into(),
                surfaces: vec![ElementFaceRef::new(ElementId(0), LocalFaceId(2))],
            },
        ];
        model.contacts.push(ContactPair::new(
            "CP1",
            SurfaceSetRef::new(0, 0),
            SurfaceSetRef::new(0, 1),
            ContactType::Tied,
        ));

        let mut setup = AnalysisSetup::default();
        setup.solver.analysis_type = AnalysisType::NlStatic;
        let summary = write_frontistr_project(&dir, "contact", &model, &setup).unwrap();
        let mesh_text = std::fs::read_to_string(dir.join("contact.msh")).unwrap();
        let control_text = std::fs::read_to_string(dir.join("contact.cnt")).unwrap();

        assert_eq!(summary.contact_count, 1);
        assert!(mesh_text.contains("!CONTACT PAIR, NAME=CP1, TYPE=SURF-SURF"));
        assert!(mesh_text.contains(" SLAVE,MASTER"));
        assert!(control_text.contains("!CONTACT, GRPID=1, INTERACTION=TIED"));
        assert!(control_text.contains(" CP1"));

        for file in ["hecmw_ctrl.dat", "contact.msh", "contact.cnt"] {
            std::fs::remove_file(dir.join(file)).unwrap();
        }
        std::fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn preflight_reports_invalid_solver_references_and_values() {
        let model = FemModel::demo_hex8();
        let mut setup = AnalysisSetup::default();
        setup.boundary_conditions.push(BoundaryCondition {
            group_id: 1,
            name: "BAD_BC".into(),
            mesh_index: 0,
            nodes: vec![NodeId(999)],
            ngrp_name: None,
            amplitude: None,
            rotation_center: None,
            dof_start: 0,
            dof_end: 7,
            value: f32::NAN,
        });
        setup.mpc_equations.push(MpcEquation::new(
            "BAD_MPC",
            0.0,
            vec![
                MpcTerm::new(0, NodeId(0), 1, 1.0),
                MpcTerm::new(1, NodeId(1), 1, -1.0),
            ],
        ));
        setup.solver.substeps = 0;

        let report = validate_frontistr_project(&model, &setup);

        assert!(report.has_errors());
        let summary = report.summary(20);
        assert!(summary.contains("BC[1] BAD_BC: references missing node 999"));
        assert!(summary.contains("invalid DOF range 0..=7"));
        assert!(summary.contains("MPC[1] BAD_MPC: term 2 references missing part 2"));
        assert!(summary.contains("Solver: substeps must be in 1..=2147483647"));
    }

    #[test]
    fn failed_preflight_does_not_write_partial_project_files() {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "bevyistr_frontistr_invalid_{}_{}",
            std::process::id(),
            unique
        ));
        std::fs::create_dir(&dir).unwrap();
        let model = FemModel::demo_hex8();
        let mut setup = AnalysisSetup::default();
        setup.mpc_equations.push(MpcEquation::new(
            "INVALID",
            0.0,
            vec![MpcTerm::new(0, NodeId(0), 1, 1.0)],
        ));

        let error = write_frontistr_project(&dir, "invalid", &model, &setup).unwrap_err();

        assert!(error.to_string().contains("project preflight"));
        assert!(!dir.join("hecmw_ctrl.dat").exists());
        assert!(!dir.join("invalid.msh").exists());
        assert!(!dir.join("invalid.cnt").exists());
        std::fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn mixed_assembly_round_trips_groups_sections_and_beam_pose() {
        use bevy::prelude::{Quat, Vec3};
        let directory = tempfile::tempdir().unwrap();
        let mut model = FemModel::default();
        let mut setup = AnalysisSetup::default();
        let common = "!MATERIAL,NAME=STEEL,ITEM=1\n!ITEM=1,SUBITEM=2\n210000,0.3\n";
        for (name, input) in [
            (
                "SOLID",
                concat!(
                    "!NODE\n1,0,0,0\n2,1,0,0\n3,0,1,0\n4,0,0,1\n",
                    "!ELEMENT,TYPE=341,EGRP=BODY\n1,1,2,3,4\n",
                    "!NGROUP,NGRP=FIX\n1\n!SGROUP,SGRP=SIDE\n1,1\n",
                    "!SECTION,TYPE=SOLID,EGRP=BODY,MATERIAL=STEEL\n"
                ),
            ),
            (
                "SHELL",
                concat!(
                    "!NODE\n1,0,0,0\n2,1,0,0\n3,0,1,0\n",
                    "!ELEMENT,TYPE=731,EGRP=BODY\n1,1,2,3\n",
                    "!NGROUP,NGRP=FIX\n1\n!SGROUP,SGRP=SIDE\n1,1\n",
                    "!SECTION,TYPE=SHELL,EGRP=BODY,MATERIAL=STEEL\n0.25,3\n"
                ),
            ),
            (
                "BEAM",
                concat!(
                    "!NODE\n1,0,0,0\n2,1,0,0\n!ELEMENT,TYPE=611\n1,1,2\n",
                    "!NGROUP,NGRP=FIX\n1\n",
                    "!SECTION,TYPE=BEAM,EGRP=ALL,MATERIAL=STEEL\n0,1,0,2,3,4,5\n"
                ),
            ),
        ] {
            let path = directory.path().join(format!("{name}.msh"));
            std::fs::write(&path, format!("{common}{input}!END\n")).unwrap();
            let input = crate::load_mesh_project(&path).unwrap();
            assert!(input.import_issues.is_empty(), "{:?}", input.import_issues);
            let index = model.add_mesh(name, input.mesh);
            if setup.materials.is_empty() {
                setup.materials = input.materials;
            }
            setup
                .sections
                .extend(input.sections.into_iter().map(|mut section| {
                    section.mesh_index = index;
                    section
                }));
        }

        assert!(model.translate_part(1, Vec3::Y * 3.0));
        assert!(model.translate_part(2, Vec3::X * 3.0));
        assert!(
            model.rotate_part_about_centroid(2, Quat::from_rotation_x(std::f32::consts::FRAC_PI_2))
        );
        assert!(
            model.rotate_part_about_centroid(2, Quat::from_rotation_y(std::f32::consts::FRAC_PI_2))
        );

        let summary =
            write_frontistr_project(directory.path(), "assembly", &model, &setup).unwrap();
        assert_eq!(
            (
                summary.part_count,
                summary.node_count,
                summary.element_count
            ),
            (3, 9, 3)
        );
        let project = crate::load_hecmw_ctrl(directory.path().join("hecmw_ctrl.dat")).unwrap();
        assert!(
            project.import_issues.is_empty(),
            "{:?}",
            project.import_issues
        );
        let mesh_path = directory.path().join(project.mesh_path.unwrap());
        let cnt_path = directory.path().join(project.cnt_path.unwrap());
        let exported = crate::load_mesh_project(&mesh_path).unwrap();
        assert!(
            exported.import_issues.is_empty(),
            "{:?}",
            exported.import_issues
        );
        let control = crate::load_cnt_file(&cnt_path, &exported.mesh, 0).unwrap();
        assert!(
            control.import_issues.is_empty(),
            "{:?}",
            control.import_issues
        );

        let offsets = assembly_id_offsets(&model);
        for (index, (prefix, group, element_type)) in [
            ("SOLID", "SOLID_BODY", ElementType::Tet4),
            ("SHELL", "SHELL_BODY", ElementType::ShellTri3),
            ("BEAM", "BEAM_ALL", ElementType::Beam611),
        ]
        .into_iter()
        .enumerate()
        {
            let element_id = remap_element(&offsets, index, ElementId(1));
            let node_id = remap_node(&offsets, index, NodeId(1));
            let original = &model.meshes[index];
            for node in &original.nodes {
                assert_eq!(
                    exported
                        .mesh
                        .node_position(remap_node(&offsets, index, node.id)),
                    Some(node.position),
                );
            }
            let element = exported
                .mesh
                .elements
                .iter()
                .find(|element| element.id == element_id)
                .unwrap();
            assert_eq!(element.element_type, element_type);
            assert_eq!(
                element.nodes,
                original.elements[0]
                    .nodes
                    .iter()
                    .map(|&id| remap_node(&offsets, index, id))
                    .collect::<Vec<_>>(),
            );
            assert!(
                exported
                    .mesh
                    .node_sets
                    .iter()
                    .any(|set| set.name == format!("{prefix}_FIX") && set.nodes == [node_id])
            );
            assert!(
                exported
                    .mesh
                    .element_sets
                    .iter()
                    .any(|set| set.name == group && set.elements == [element_id])
            );
            assert_eq!(
                exported.sections[index].element_set_name.as_deref(),
                Some(group)
            );
            if index < 2 {
                let surface = exported
                    .mesh
                    .surface_sets
                    .iter()
                    .find(|set| set.name == format!("{prefix}_SIDE"))
                    .unwrap();
                let expected = ElementFaceRef::new(element_id, LocalFaceId(1));
                assert_eq!(surface.surfaces, [expected]);
                let picked = exported.mesh.surface_set_targets(surface);
                assert_eq!(exported.mesh.surface_refs_from_targets(&picked), [expected]);
            }
        }
        assert!(
            exported
                .sections
                .iter()
                .all(|section| section.material_name == "STEEL")
        );
        assert_eq!(exported.sections[0].kind, SectionKind::Solid);
        assert_eq!(
            exported.sections[1].kind,
            SectionKind::ShellWithIntegration {
                thickness: 0.25,
                integration_points: 3
            }
        );

        let beam_axis = |kind| {
            let SectionKind::BeamWithProperties {
                axis,
                area,
                iyy,
                izz,
                torsion,
            } = kind
            else {
                panic!("expected a beam section");
            };
            assert_eq!([area, iyy, izz, torsion], [2.0, 3.0, 4.0, 5.0]);
            Vec3::from_array(axis)
        };
        assert!(beam_axis(exported.sections[2].kind).distance(Vec3::X) < 1.0e-6);

        let beam_path = directory.path().join("beam-only.msh");
        let save_beam = |model: &FemModel, mesh_index, setup: &AnalysisSetup| {
            write_msh_file_with_setup(&beam_path, model, mesh_index, setup).unwrap();
            crate::load_mesh_project(&beam_path).unwrap()
        };
        let beam = save_beam(&model, 2, &setup);
        assert!(beam_axis(beam.sections[0].kind).distance(Vec3::X) < 1.0e-6);
        let reopened = FemModel::single_mesh("Reopened beam", beam.mesh);
        let reopened_setup = AnalysisSetup {
            materials: beam.materials,
            sections: beam.sections,
            ..AnalysisSetup::default()
        };
        let saved_again = save_beam(&reopened, 0, &reopened_setup);
        assert!(beam_axis(saved_again.sections[0].kind).distance(Vec3::X) < 1.0e-6);

        assert!(model.reset_part_pose(2));
        let beam = save_beam(&model, 2, &setup);
        assert_eq!(beam_axis(beam.sections[0].kind), Vec3::Y);
    }

    #[test]
    fn assembly_export_round_trips_groups_contact_and_mpc() {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "bevyistr_frontistr_assembly_{}_{}",
            std::process::id(),
            unique
        ));
        std::fs::create_dir(&dir).unwrap();

        let mesh = crate::parse_mesh_str(concat!(
            "!NODE\n1,0,0,0\n2,1,0,0\n3,0,1,0\n4,0,0,1\n",
            "!ELEMENT,TYPE=341\n1,1,2,3,4\n",
            "!NGROUP,NGRP=FIX\n1\n!EGROUP,EGRP=BODY\n1\n!SGROUP,SGRP=SIDE\n1,1\n"
        ))
        .unwrap();
        let mut model = FemModel::single_mesh("FIRST", mesh.clone());
        model.add_mesh("SECOND", mesh);
        model.contacts.push(ContactPair::new(
            "PAIR",
            SurfaceSetRef::new(0, 0),
            SurfaceSetRef::new(1, 0),
            ContactType::Tied,
        ));
        let mut setup = AnalysisSetup::default();
        setup.solver.analysis_type = AnalysisType::NlStatic;
        setup.boundary_conditions.push(BoundaryCondition {
            group_id: 1,
            name: "fixed".into(),
            mesh_index: 1,
            nodes: vec![NodeId(1)],
            ngrp_name: Some("FIX".into()),
            amplitude: None,
            rotation_center: None,
            dof_start: 1,
            dof_end: 3,
            value: 0.0,
        });
        setup.mpc_equations.push(MpcEquation::new(
            "PART_LINK",
            0.0,
            vec![
                MpcTerm::new(0, NodeId(1), 1, 1.0),
                MpcTerm::new(1, NodeId(1), 1, -1.0),
            ],
        ));

        setup.distributed_loads.push(DistributedLoad {
            group_id: 1,
            name: "SIDE".into(),
            mesh_index: 1,
            target: DistributedLoadTarget::SurfaceGroup {
                name: "SIDE".into(),
                faces: model.meshes[1].surface_sets[0].surfaces.clone(),
            },
            kind: DistributedLoadKind::Pressure,
            value: 0.5,
            direction: None,
        });
        let summary = write_frontistr_project(&dir, "assembly", &model, &setup).unwrap();
        assert_eq!(summary.contact_count, 1);
        assert_eq!(summary.mpc_equation_count, 1);
        let (mesh, _, _, contacts, equations) =
            crate::load_mesh_file_with_setup_and_contacts(dir.join("assembly.msh")).unwrap();
        let control = crate::load_cnt_file(dir.join("assembly.cnt"), &mesh, 0).unwrap();

        assert_eq!((mesh.nodes.len(), mesh.elements.len()), (8, 2));
        for (index, prefix, node, element) in [
            (0, "FIRST", NodeId(1), ElementId(1)),
            (1, "SECOND", NodeId(6), ElementId(3)),
        ] {
            let nodes = &mesh.node_sets[index];
            assert_eq!(nodes.name, format!("{prefix}_FIX"));
            assert_eq!(nodes.nodes, [node]);
            let elements = &mesh.element_sets[index];
            assert_eq!(elements.name, format!("{prefix}_BODY"));
            assert_eq!(elements.elements, [element]);
            let faces = &mesh.surface_sets[index];
            assert_eq!(faces.name, format!("{prefix}_SIDE"));
            assert_eq!(
                faces.surfaces,
                [ElementFaceRef::new(element, LocalFaceId(1))]
            );
        }

        assert_eq!(control.boundary_conditions.len(), 1);
        let fixed = &control.boundary_conditions[0];
        assert_eq!(
            control.distributed_loads[0].target,
            DistributedLoadTarget::SurfaceGroup {
                name: "SECOND_SIDE".into(),
                faces: vec![ElementFaceRef::new(ElementId(3), LocalFaceId(1))],
            }
        );
        assert_eq!(fixed.ngrp_name.as_deref(), Some("SECOND_FIX"));
        assert_eq!(fixed.nodes, [NodeId(6)]);
        assert_eq!(contacts.len(), 1);
        assert_eq!(
            contacts[0].pair_type,
            crate::HecmwContactPairType::SurfaceSurface
        );
        assert_eq!(contacts[0].slave_group_name, "SECOND_SIDE");
        assert_eq!(contacts[0].master_surface_name, "FIRST_SIDE");
        assert_eq!(control.contact_settings.len(), 1);
        assert_eq!(control.contact_settings[0].pair_name, contacts[0].name);
        assert_eq!(control.contact_settings[0].contact_type, ContactType::Tied);
        assert_eq!(equations.len(), 1);
        assert_eq!(
            equations[0].terms,
            [
                MpcTerm::new(0, NodeId(1), 1, 1.0),
                MpcTerm::new(0, NodeId(6), 1, -1.0)
            ]
        );

        assert!(
            control.import_issues.is_empty(),
            "{:?}",
            control.import_issues
        );
        model.parts[1].name = model.parts[0].name.clone();
        write_frontistr_project(&dir, "assembly", &model, &setup).unwrap();
        let flattened = crate::load_mesh_project(dir.join("assembly.msh")).unwrap();
        assert!(
            flattened.import_issues.is_empty(),
            "{:?}",
            flattened.import_issues
        );
        assert_eq!(flattened.contacts[0].slave_group_name, "PART2_SIDE");
        assert_eq!(flattened.contacts[0].master_surface_name, "PART1_SIDE");
        let cnt_path = dir.join("assembly.cnt");
        let mut cnt = crate::load_cnt_file(&cnt_path, &flattened.mesh, 0).unwrap();
        let mut flattened_model = FemModel::single_mesh("flattened", flattened.mesh);
        flattened_model.contacts.push(ContactPair::new(
            "PAIR",
            SurfaceSetRef::new(0, 0),
            SurfaceSetRef::new(0, 1),
            ContactType::SmallSliding,
        ));
        cnt.check_contact_references(&flattened_model.contacts, &cnt_path, true);
        assert!(cnt.import_issues.is_empty(), "{:?}", cnt.import_issues);
        assert_eq!(
            cnt.boundary_conditions[0].ngrp_name.as_deref(),
            Some("PART2_FIX")
        );
        assert_eq!(cnt.apply_contact_settings(&mut flattened_model.contacts), 1);
        assert_eq!(flattened_model.contacts[0].contact_type, ContactType::Tied);
        let mut imported = AnalysisSetup {
            mpc_equations: flattened.equations,
            ..Default::default()
        };
        cnt.merge_into(&mut imported);
        write_frontistr_project(&dir, "assembly", &flattened_model, &imported).unwrap();

        // The saved pressure must not silently follow a repurposed SGROUP.
        model.meshes[1].surface_sets[0].surfaces[0].local_face = LocalFaceId(2);
        assert!(
            validate_frontistr_project(&model, &setup)
                .summary(20)
                .contains("surface group SIDE")
        );

        for file in ["hecmw_ctrl.dat", "assembly.msh", "assembly.cnt"] {
            std::fs::remove_file(dir.join(file)).unwrap();
        }
        std::fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn separates_mesh_assignments_from_analysis_control() {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "bevyistr_frontistr_sections_{}_{}",
            std::process::id(),
            unique
        ));
        std::fs::create_dir(&dir).unwrap();

        let model = FemModel::demo_hex8();
        let mut setup = AnalysisSetup::default();
        setup.add_material("STEEL", Some(210_000.0), Some(0.3), Some(7.85e-9));
        setup.add_section(0, "STEEL", None, SectionKind::Solid);

        write_frontistr_project(&dir, "solid", &model, &setup).unwrap();
        let mesh_text = std::fs::read_to_string(dir.join("solid.msh")).unwrap();
        let control_text = std::fs::read_to_string(dir.join("solid.cnt")).unwrap();

        assert!(!mesh_text.contains("!EGROUP,EGRP=ALL"));
        assert!(mesh_text.contains("!MATERIAL,NAME=STEEL,ITEM=2"));
        assert!(mesh_text.contains("!SECTION,TYPE=SOLID,EGRP=ALL,MATERIAL=STEEL"));
        assert!(control_text.contains("!MATERIAL, NAME=STEEL"));
        assert!(!control_text.contains("!SECTION"));
        assert!(control_text.contains("!output_type=VTK"));

        // Implicit ALL must survive the same import/export sequence used by Run.
        let (mesh, materials, sections) =
            crate::load_mesh_file_with_setup(dir.join("solid.msh")).unwrap();
        assert!(mesh.element_sets.is_empty());
        assert_eq!(sections[0].element_set_name, None);
        let mut reloaded = FemModel::single_mesh("solid", mesh);
        let imported = AnalysisSetup {
            materials,
            sections,
            ..Default::default()
        };
        assert!(!validate_frontistr_project(&reloaded, &imported).has_errors());
        reloaded.meshes[0]
            .element_sets
            .push(fem_core::FemElementSet {
                name: "all".into(),
                elements: vec![],
            });
        let report = validate_frontistr_project(&reloaded, &imported);
        assert!(report.has_errors());
        assert!(report.summary(10).contains("EGRP ALL is reserved"));

        for file in ["hecmw_ctrl.dat", "solid.msh", "solid.cnt"] {
            std::fs::remove_file(dir.join(file)).unwrap();
        }
        std::fs::remove_dir(dir).unwrap();
    }
}
