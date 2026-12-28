//! Parser for FrontISTR analysis control files (`.cnt`).
//!
//! `.cnt` files use a keyword syntax (`!KEYWORD, PARAM=value, ...` headers
//! followed by data lines, terminated by the next `!` line) covering
//! boundary conditions, loads, materials, and sections — see
//! `https://manual.frontistr.com/en/intro/00_cheat_sheet.html` for the full
//! reference. This parser handles the subset most relevant to a prepost
//! tool: `!BOUNDARY`, `!CLOAD`, `!DLOAD`, `!MATERIAL` (+ `!ITEM=n`
//! sub-blocks), and `!NGROUP`. A mesh-style `!SECTION,EGRP=...,MATERIAL=...`
//! found in `.cnt` is accepted for compatibility, while the documented CNT
//! `!SECTION` formulation card is not interpreted. Solver/step settings are
//! partially supported. `!OUTPUT_RES` / `!OUTPUT_VIS` cards are retained for
//! output-field editing and export, including unrecognized items and header
//! parameters. Unsupported settings are reported in `import_issues` and block
//! regeneration, without preventing mesh/result inspection. This is not a
//! lossless general CNT editor.
//!
//! # Node group resolution
//!
//! `!BOUNDARY`/`!CLOAD`/`!DLOAD` data lines reference nodes (or surfaces)
//! either directly by id or by a node-group (`NGRP`) / element-group
//! (`EGRP`) / surface-group (`SGRP`) name. Group names are resolved against
//! `!NGROUP` blocks defined in the `.cnt` file itself first, then against
//! the [`fem_core::FemMesh`]'s own `node_sets`/`element_sets`/`surface_sets`
//! (most FrontISTR models define groups in the `.msh` file and merely
//! reference them from `.cnt`).

use std::collections::HashMap;
use std::io;
use std::path::Path;

use bevy::prelude::Vec3;
#[path = "cnt_compatibility.rs"]
mod compatibility;
#[path = "dynamic_settings.rs"]
mod dynamic_settings;
#[path = "dynamic_step.rs"]
mod dynamic_step;
#[path = "eigen_settings.rs"]
mod eigen_settings;
#[path = "frequency.rs"]
mod frequency;
#[path = "heat.rs"]
mod heat;
pub use heat::{parse_heat_interval, parse_heat_times};
#[cfg(test)]
#[path = "solver_settings_tests.rs"]
mod solver_settings_tests;
#[path = "write_settings.rs"]
mod write_settings;
#[path = "solver_rows.rs"]
mod solver_rows;
#[path = "cnt_visual.rs"]
mod visual;
use fem_core::{
    AnalysisSetup, AnalysisType, BoundaryCondition, ContactAlgorithm, ContactPair, ContactType,
    DistributedLoad, DistributedLoadKind, ElementId, FemMaterial, FemMesh, LinearSolverMethod,
    MatrixDumpFormat, NodalLoad, NodeId, PlasticHardeningPoint, Plasticity, RotationCenter,
    Section, SectionKind, SolverSettings, SolverTimeLog,
};

// ─── public API ──────────────────────────────────────────────────────────────

#[derive(Debug)]
pub enum CntError {
    Io(io::Error),
}

impl std::fmt::Display for CntError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(e) => write!(f, "IO: {e}"),
        }
    }
}

impl std::error::Error for CntError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        let Self::Io(e) = self;

        Some(e)
    }
}

impl From<io::Error> for CntError {
    fn from(e: io::Error) -> Self {
        Self::Io(e)
    }
}

/// Parsed contents of a `.cnt` file: everything [`load_cnt_file`] could
/// extract, ready to be merged into an [`fem_core::AnalysisSetup`] by the
/// caller (which assigns `mesh_index`).
#[derive(Debug, Clone)]
pub struct CntData {
    pub amplitudes: Vec<fem_core::Amplitude>,
    pub boundary_conditions: Vec<BoundaryCondition>,
    pub nodal_loads: Vec<NodalLoad>,
    pub distributed_loads: Vec<DistributedLoad>,
    pub materials: Vec<FemMaterial>,
    pub sections: Vec<Section>,

    pub contact_settings: Vec<CntContactSettings>,

    pub solver: Option<SolverSettings>,
    pub output: fem_core::OutputSettings,
    pub import_issues: Vec<fem_core::SetupImportIssue>,
}

fn parse_material_real(text: &str) -> Option<f32> {
    let text = text.trim();
    if text.contains(['d', 'D']) {
        text.replace(['d', 'D'], "e").parse().ok()
    } else {
        text.parse().ok()
    }
}

/// Reject underflow as well as non-finite magnitudes before binding a load.
fn parse_surface_pressure(token: &str) -> Option<f32> {
    let value = parse_material_real(token)?;
    let underflow = value == 0.0
        && token
            .split(['e', 'E', 'd', 'D'])
            .next()
            .unwrap_or_default()
            .bytes()
            .any(|b| matches!(b, b'1'..=b'9'));
    (value.is_finite() && !underflow).then_some(value)
}

fn material_double(token: &str) -> Result<f64, &'static str> {
    let token = token.trim().replace(['d', 'D'], "e");
    let value = token
        .parse::<f64>()
        .map_err(|_| "Expected a material coefficient")?;
    if !value.is_finite()
        || (value == 0.0
            && token
                .split(['e', 'E'])
                .next()
                .unwrap_or_default()
                .bytes()
                .any(|digit| matches!(digit, b'1'..=b'9')))
    {
        return Err("Material coefficient outside double precision range");
    }
    Ok(value)
}

fn parse_time_law(
    header: &KeywordHeader,
    rows: &[&str],
) -> Result<fem_core::TimeDependentLaw, &'static str> {
    use fem_core::{RelaxationTerm, TimeDependentLaw};
    if header
        .params
        .get("DEPENDENCIES")
        .is_some_and(|v| v.parse::<u32>() != Ok(0))
    {
        return Err("Temperature-dependent material tables cannot be preserved");
    }
    let law = match header.name.as_str() {
        "VISCOELASTIC" => {
            let terms = rows
                .iter()
                .map(|row| {
                    let (mu, lambda) = row
                        .split_once(',')
                        .ok_or("VISCOELASTIC requires mu, lambda on each row")?;
                    Ok(RelaxationTerm {
                        fraction: material_double(mu)?,
                        relaxation_time: material_double(lambda)?,
                    })
                })
                .collect::<Result<Vec<_>, &'static str>>()?;
            TimeDependentLaw::Viscoelastic(terms)
        }
        "CREEP" => {
            if header
                .params
                .get("TYPE")
                .is_some_and(|kind| !kind.eq_ignore_ascii_case("NORTON"))
            {
                return Err("Only TYPE=NORTON creep is supported");
            }
            let [row] = rows else {
                return Err("Norton creep requires one A, n, m row");
            };
            let mut fields = row.splitn(3, ',');
            let mut next = || material_double(fields.next().unwrap_or_default());
            TimeDependentLaw::Norton {
                a: next()?,
                n: next()?,
                m: next()?,
            }
        }
        _ => return Err("Unknown time-dependent material law"),
    };
    law.validate()?;
    Ok(law)
}

fn parse_hyperelastic(
    header: &KeywordHeader,
    rows: &[&str],
) -> Result<fem_core::Hyperelastic, &'static str> {
    use fem_core::Hyperelastic;
    let kind = header.params.get("TYPE").map(|s| s.to_ascii_uppercase());
    if kind.as_deref() == Some("NEOHOOKE") {
        let [row] = rows else {
            return Err("NEOHOOKE requires one data row");
        };
        let (c10, d) = row.split_once(',').ok_or("Expected NEOHOOKE C10, D")?;
        let law = Hyperelastic::NeoHooke {
            c10: material_double(c10)?,
            d: material_double(d)?,
        };
        law.validate()?;
        return Ok(law);
    }
    let make_law: fn(f64, f64, f64) -> Hyperelastic = match kind.as_deref() {
        Some("MOONEY-RIVLIN") => |c10, c01, d| Hyperelastic::MooneyRivlin { c10, c01, d },
        Some("ARRUDA-BOYCE") => |mu, lambda_m, d| Hyperelastic::ArrudaBoyce { mu, lambda_m, d },
        _ => {
            return Err(
                "Unsupported HYPERELASTIC type (expected MOONEY-RIVLIN, ARRUDA-BOYCE or NEOHOOKE)",
            );
        }
    };
    let [row] = rows else {
        return Err("HYPERELASTIC requires exactly one data row");
    };
    let mut fields = row.split(',');
    let mut next = || material_double(fields.next().unwrap_or_default());
    let (a, b, d) = (next()?, next()?, next()?);
    if fields.next().is_some() {
        return Err("Expected exactly three hyperelastic coefficients");
    }
    let law = make_law(a, b, d);
    law.validate()?;
    Ok(law)
}

fn parse_plastic(header: &KeywordHeader, rows: &[&str]) -> Result<Plasticity, &'static str> {
    if header
        .params
        .get("DEPENDENCIES")
        .is_some_and(|v| v.parse::<u32>() != Ok(0))
    {
        return Err("Temperature-dependent PLASTIC is not supported");
    }
    let yield_type = header.params.get("YIELD").map_or("MISES", String::as_str);
    if yield_type.eq_ignore_ascii_case("DRUCKER-PRAGER") {
        if header
            .params
            .get("HARDEN")
            .is_some_and(|v| !v.eq_ignore_ascii_case("BILINEAR"))
        {
            return Err("Drucker-Prager supports only BILINEAR hardening");
        }
        let [row] = rows else {
            return Err("Drucker-Prager requires one c, phi, H, psi row");
        };
        let mut fields = row.split(',').map(str::trim);
        let law = Plasticity::DruckerPrager {
            cohesion: material_double(fields.next().unwrap_or_default())?,
            friction_deg: material_double(fields.next().unwrap_or_default())?,
            hardening_modulus: fields
                .next()
                .filter(|v| !v.is_empty())
                .map(material_double)
                .transpose()?,
            dilation_deg: fields
                .next()
                .filter(|v| !v.is_empty())
                .map(material_double)
                .transpose()?,
        };
        if fields.next().is_some() {
            return Err("Drucker-Prager requires at most four coefficients");
        }
        law.validate()?;
        return Ok(law);
    }
    if !yield_type.eq_ignore_ascii_case("MISES") {
        return Err("Unsupported PLASTIC yield criterion");
    }

    fn read_pair(row: &str) -> Result<(f64, f64), &'static str> {
        let number = |text: &str| text.trim().replace(['d', 'D'], "e").parse::<f64>().ok();
        row.split_once(',')
            .and_then(|(first, second)| Some((number(first)?, number(second)?)))
            .ok_or("PLASTIC requires exactly two numbers per data row")
    }

    let hardening = header
        .params
        .get("HARDEN")
        .map(|value| value.to_ascii_uppercase());
    let plasticity = match hardening.as_deref().unwrap_or("BILINEAR") {
        "BILINEAR" => {
            let [row] = rows else {
                return Err("bilinear PLASTIC requires one YIELD0, H row");
            };
            let (initial_yield_stress, hardening_modulus) = read_pair(row)?;
            Plasticity::Bilinear {
                initial_yield_stress,
                hardening_modulus,
            }
        }
        "MULTILINEAR" => Plasticity::Multilinear(
            rows.iter()
                .map(|row| {
                    let (yield_stress, plastic_strain) = read_pair(row)?;
                    Ok(PlasticHardeningPoint {
                        yield_stress,
                        plastic_strain,
                    })
                })
                .collect::<Result<_, &'static str>>()?,
        ),
        _ => return Err("PLASTIC supports only bilinear or multilinear isotropic hardening"),
    };
    plasticity.validate()?;
    Ok(plasticity)
}

impl Default for CntData {
    fn default() -> Self {
        Self {
            amplitudes: vec![],
            boundary_conditions: vec![],
            nodal_loads: vec![],
            distributed_loads: vec![],
            materials: vec![],
            sections: vec![],
            contact_settings: vec![],
            solver: None,
            output: fem_core::OutputSettings::inherited(),
            import_issues: vec![],
        }
    }
}

/// Solver-side settings attached to a mesh `!CONTACT PAIR` by name.
#[derive(Debug, Clone, PartialEq)]
pub struct CntContactSettings {
    line: usize,
    pub pair_name: String,
    pub group_id: u32,

    pub contact_type: ContactType,

    pub friction_coefficient: f32,

    pub penalty_factor: Option<f32>,
}

impl CntData {
    /// Merges analysis-control data into an existing setup. Material
    /// definitions in `.cnt` take precedence over same-named definitions
    /// loaded from `.msh`, as specified by FrontISTR.
    pub fn merge_into(self, setup: &mut AnalysisSetup) {
        setup.amplitudes.extend(self.amplitudes);
        setup.boundary_conditions.extend(self.boundary_conditions);
        setup.nodal_loads.extend(self.nodal_loads);
        setup.distributed_loads.extend(self.distributed_loads);

        for mut material in self.materials {
            if let Some(existing) = setup
                .materials
                .iter_mut()
                .find(|existing| existing.name == material.name)
            {
                material.mesh_fluid_placeholder = existing.mesh_fluid_placeholder;
                // Dynamic CNT plasticity augments MSH elasticity. The mass can
                // be specified only in MSH ITEM=2 (tutorial 14).
                if self
                    .solver
                    .as_ref()
                    .is_some_and(SolverSettings::nonlinear_newmark)
                    && material.plasticity.is_some()
                    && material.density.is_none()
                {
                    material.density = existing.density;
                }
                if material.hyperelastic.is_some() {
                    material.mesh_elastic = existing.mesh_elastic.or_else(|| {
                        let young = existing.young_modulus?;
                        (young > 0.0).then_some((young, existing.poisson_ratio?, existing.density))
                    });
                }
                if existing.expansion_in_mesh {
                    if material.expansion.is_some() {
                        setup.import_issues.push(fem_core::SetupImportIssue {
                            source: "CNT".into(), line: 0, keyword: "!EXPANSION_COEF".into(),
                            message: format!("Duplicate MSH and CNT expansion on {}", material.name),
                        });
                    }
                    material.expansion = existing.expansion;
                    material.expansion_in_mesh = true;
                    material.density = material.density.or(existing.density);
                }
                *existing = material;
            } else {
                setup.materials.push(material);
            }
        }

        // `!SECTION,EGRP=...,MATERIAL=...` is a mesh-data card. Retain
        // support for old project files that placed that form in `.cnt`,
        // replacing an identical assignment instead of duplicating it.
        for section in self.sections {
            if let Some(existing) = setup.sections.iter_mut().find(|existing| {
                existing.mesh_index == section.mesh_index
                    && existing.element_set_name == section.element_set_name
            }) {
                *existing = section;
            } else {
                setup.sections.push(section);
            }
        }

        if let Some(solver) = self.solver {
            setup.solver = solver;
        }
        setup.output = self.output;
        // Open Setup is additive: loading another CNT must not acknowledge or
        // erase blockers belonging to settings already merged into this model.
        for issue in self.import_issues {
            if !setup.import_issues.contains(&issue) {
                setup.import_issues.push(issue);
            }
        }
    }

    /// Checks that imported CNT interactions and the mesh contact definitions agree.
    /// A complete project must activate every imported mesh pair. Open Setup may
    /// update only the interactions present in the selected file.
    pub fn check_contact_references(
        &mut self,
        contacts: &[ContactPair],
        source: &Path,
        require_all: bool,
    ) {
        let source = source.display().to_string();
        for settings in &self.contact_settings {
            if !contacts
                .iter()
                .any(|contact| contact.name.eq_ignore_ascii_case(&settings.pair_name))
            {
                self.import_issues.push(fem_core::SetupImportIssue {
                    source: source.clone(),
                    line: settings.line,
                    keyword: "!CONTACT".into(),
                    message: format!("Unknown mesh contact pair {}", settings.pair_name),
                });
            }
        }
        if require_all {
            for contact in contacts {
                if !self
                    .contact_settings
                    .iter()
                    .any(|settings| contact.name.eq_ignore_ascii_case(&settings.pair_name))
                {
                    self.import_issues.push(fem_core::SetupImportIssue {
                        source: source.clone(),
                        line: 1,
                        keyword: "!CONTACT (missing)".into(),
                        message: format!(
                            "Mesh contact pair {} has no interaction definition",
                            contact.name
                        ),
                    });
                }
            }
        }
    }

    /// Applies `.cnt` interaction types and coefficients to contact pairs
    /// that were read from the associated `.msh` file.
    pub fn apply_contact_settings(&self, contacts: &mut [ContactPair]) -> usize {
        let mut applied = 0usize;
        for settings in &self.contact_settings {
            let Some(contact) = contacts
                .iter_mut()
                .find(|contact| contact.name.eq_ignore_ascii_case(&settings.pair_name))
            else {
                continue;
            };
            contact.group_id = Some(settings.group_id);
            contact.contact_type = settings.contact_type;
            contact.friction_coefficient = settings.friction_coefficient;
            contact.penalty_factor = settings.penalty_factor;
            applied += 1;
        }
        applied
    }
}

/// Loads a FrontISTR `.cnt` file and resolves its node/element/surface
/// group references against `mesh`.
///
/// `mesh_index` is stamped onto every produced
/// [`BoundaryCondition`]/[`NodalLoad`]/[`DistributedLoad`]/[`Section`] so
/// the caller can merge the result into a multi-part
/// [`fem_core::AnalysisSetup`].
pub fn load_cnt_file(
    path: impl AsRef<Path>,
    mesh: &FemMesh,
    mesh_index: usize,
) -> Result<CntData, CntError> {
    load_cnt_file_cancellable(path, mesh, mesh_index, &|| false)
}

pub fn load_cnt_file_cancellable(
    path: impl AsRef<Path>,
    mesh: &FemMesh,
    mesh_index: usize,
    cancelled: &dyn Fn() -> bool,
) -> Result<CntData, CntError> {
    let text = std::fs::read_to_string(path.as_ref())?;

    let mut data = parse_cnt_inner(&text, mesh, mesh_index, cancelled);
    if cancelled() {
        return Err(std::io::Error::from(std::io::ErrorKind::Interrupted).into());
    }
    if data.solver.as_ref().is_some_and(|s| s.frequency.is_some()) {
        if let Err(reason) = frequency::attach_eigen(path.as_ref(), mesh, mesh_index, &mut data) {
            data.import_issues.push(fem_core::SetupImportIssue {
                source: String::new(),
                line: 1,
                keyword: "!EIGENREAD".into(),
                message: reason,
            });
        }
    }
    for issue in &mut data.import_issues {
        issue.source = path.as_ref().display().to_string();
    }
    Ok(data)
}

// Writing a `.cnt` file back out is handled by [`crate::cnt_writer::write_cnt_file`],
// which (unlike an earlier version of this module) covers solver settings
// (`!SOLUTION`/`!STEP`/`!SOLVER`) and `!DLOAD` as well as boundary
// conditions, loads, and material models. Mesh section assignments are
// written by `msh_writer`. This module only reads.

// ─── parser ──────────────────────────────────────────────────────────────────

/// One `!KEYWORD, PARAM=value, ...` header line, split into the keyword
/// name and a map of its parameters.
struct KeywordHeader {
    name: String,
    params: HashMap<String, String>,
}

fn solid_integration(h: &KeywordHeader) -> Result<(u32, u16, bool), &'static str> {
    let section = h
        .params
        .get("SECNUM")
        .and_then(|s| s.parse::<u32>().ok())
        .filter(|n| *n > 0)
        .ok_or("Expected a positive SECNUM")?;
    let (code, form) = match (h.params.get("FORM361"), h.params.get("FORM362")) {
        (Some(v), None) => (361, v),
        (None, Some(v)) => (362, v),
        _ => return Err("Expected one FORM361 or FORM362"),
    };
    let reduced = match form.to_ascii_uppercase().as_str() {
        "FI" => false,
        "RI" => true,
        _ => return Err("Only FI and RI integration are supported"),
    };
    Ok((section, code, reduced))
}

fn parse_restart(h: &KeywordHeader) -> Result<fem_core::RestartControl, &'static str> {
    let number = |key| h.params.get(key).map(|v| v.parse::<i32>())
        .transpose().map_err(|_| "RESTART expects integer FREQUENCY and VERSION");
    let restart = fem_core::RestartControl {
        frequency: number("FREQUENCY")?,
        version: number("VERSION")?,
    };
    restart.valid().then_some(restart).ok_or("Invalid RESTART frequency or version")
}

fn parse_keyword_header(line: &str) -> KeywordHeader {
    let body = strip_comment(line).trim_start_matches('!');
    let mut parts = body.split(',');

    let mut name = parts.next().unwrap_or("").trim().to_uppercase();
    if name == "TIMEPOINTS" {
        name = "TIME_POINTS".into();
    }
    let mut params = HashMap::new();

    for part in parts {
        let part = part.trim();

        if let Some(eq) = part.find('=') {
            let key = part[..eq].trim().to_uppercase();
            let value = part[eq + 1..].trim().to_string();

            params.insert(key, value);
        } else if !part.is_empty() {
            // Flags such as NONLINEAR have no '=' but still carry meaning.
            params.insert(part.to_uppercase(), String::new());
        }
    }

    KeywordHeader { name, params }
}

/// Strips a trailing `# comment` from a `.cnt` data line, if present.
fn strip_comment(line: &str) -> &str {
    if line.trim_start().starts_with("!!") {
        return "";
    }
    line.find('#').map(|i| &line[..i]).unwrap_or(line).trim()
}

fn is_keyword(line: &str) -> bool {
    strip_comment(line).starts_with('!')
}

fn skip_comment_lines(lines: &[&str], i: &mut usize) {
    while *i < lines.len() && strip_comment(lines[*i]).is_empty() {
        *i += 1;
    }
}

/// FrontISTR group IDs use positive kint values.
fn parse_contact_algorithm(
    header: &KeywordHeader,
) -> Result<(ContactAlgorithm, Option<u32>), &'static str> {
    let algorithm = match header.params.get("TYPE") {
        Some(value) => ContactAlgorithm::from_frontistr(value)
            .ok_or("CONTACT_ALGO TYPE must be ALAGRANGE or SLAGRANGE")?,
        None => ContactAlgorithm::default(),
    };
    let iterations = match header.params.get("AUGITER") {
        Some(_) if algorithm != ContactAlgorithm::AugmentedLagrange => {
            return Err("AUGITER applies only to ALAGRANGE");
        }
        Some(value) => Some(positive_group_id(value).ok_or("AUGITER must be in 1..=2147483647")?),
        None => None,
    };
    Ok((algorithm, iterations))
}

fn positive_group_id(text: &str) -> Option<u32> {
    text.parse::<i32>()
        .ok()
        .filter(|&id| id > 0)
        .map(|id| id as u32)
}

fn condition_group_id(header: &KeywordHeader) -> u32 {
    // Invalid explicit IDs are reported by the compatibility audit.
    header
        .params
        .get("GRPID")
        .and_then(|id| positive_group_id(id))
        .unwrap_or(1)
}

fn fixed_temperatures(
    header: &KeywordHeader,
    rows: &[&str],
) -> Option<Vec<fem_core::FixedTemperature>> {
    if rows.is_empty() {
        return None;
    }
    rows.iter().enumerate().map(|(i, line)| {
        let (name, value) = line.split_once(',')?;
        let row = fem_core::FixedTemperature {
            node_group: name.trim().to_owned(),
            temperature: value.trim().replace(['D', 'd'], "e").parse().ok()?,
            amplitude: header.params.get("AMP").cloned(),
            starts_card: i == 0,
        };
        row.valid().then_some(row)
    }).collect()
}

fn card_rows<'a>(lines: &[&'a str]) -> Vec<&'a str> {
    lines
        .iter()
        .take_while(|line| !is_keyword(line))
        .map(|line| strip_comment(line))
        .filter(|line| !line.is_empty())
        .collect()
}

fn parse_initial_velocity(
    header: &KeywordHeader,
    rows: &[&str],
    mesh: &FemMesh,
    inline: &HashMap<String, Vec<NodeId>>,
) -> Option<fem_core::InitialVelocity> {
    let [row] = rows else { return None };
    let fields: Vec<_> = row.split(',').map(str::trim).collect();
    let [name, first, last, value] = fields.as_slice() else {
        return None;
    };
    if first != last || inline.keys().any(|n| n.eq_ignore_ascii_case(name)) {
        return None;
    }
    let velocity = fem_core::InitialVelocity {
        node_group: name.to_string(),
        group_id: positive_group_id(header.params.get("GRPID")?)?,
        dof: first.parse().ok()?,
        value: value.replace(['d', 'D'], "e").parse().ok()?,
    };
    (velocity.valid()
        && mesh
            .node_sets
            .iter()
            .any(|set| set.name.eq_ignore_ascii_case(name) && !set.nodes.is_empty()))
    .then_some(velocity)
}

fn parse_cnt(text: &str, mesh: &FemMesh, mesh_index: usize) -> CntData {
    parse_cnt_inner(text, mesh, mesh_index, &|| false)
}

fn parse_cnt_inner(
    text: &str,
    mesh: &FemMesh,
    mesh_index: usize,
    cancelled: &dyn Fn() -> bool,
) -> CntData {
    let mut ngroups: HashMap<String, Vec<NodeId>> = HashMap::new();
    let mut data = CntData::default();
    let mut nonlinear_steps = Vec::new();

    let lines: Vec<&str> = text.lines().collect();
    let mut i = 0;

    // First pass: collect any !NGROUP blocks defined inline in the .cnt
    // file, so later passes can resolve names defined either here or in
    // the mesh file.
    while i < lines.len() {
        if cancelled() {
            return data;
        }
        let trimmed = lines[i].trim();

        if trimmed.to_ascii_uppercase().starts_with("!NGROUP")
            || trimmed.to_ascii_uppercase().starts_with("!NGRP")
        {
            let header = parse_keyword_header(trimmed);
            let name = header.params.get("NGRP").cloned().unwrap_or_default();
            i += 1;

            let mut nodes = Vec::new();

            while i < lines.len() && !is_keyword(lines[i]) {
                if cancelled() {
                    return data;
                }
                let line = strip_comment(lines[i]);

                nodes.extend(
                    line.split(',')
                        .filter_map(|t| t.trim().parse::<u32>().ok())
                        .map(NodeId),
                );

                i += 1;
            }

            if !name.is_empty() {
                ngroups.insert(name, nodes);
            }
        } else {
            i += 1;
        }
    }

    // Second pass: process the keywords we care about.
    let mut i = 0;

    while i < lines.len() {
        if cancelled() {
            return data;
        }
        let trimmed = lines[i].trim();

        if !trimmed.starts_with('!') {
            i += 1;
            continue;
        }

        let header = parse_keyword_header(trimmed);

        match header.name.as_str() {
            "RESTART" => {
                data.solver.get_or_insert_with(SolverSettings::default).restart = parse_restart(&header).ok();
                i += 1;
            }
            "WRITE" => {
                if let Ok(write_settings::WriteFlags {
                    res,
                    vis,
                    log,
                    utable,
                    frequency,
                }) = write_settings::parse(&header)
                {
                    if utable {
                        data.output.utable_frequency = Some(frequency);
                    }
                    if log {
                        data.output.log_frequency = Some(frequency);
                    }
                    for (present, target) in [
                        (res, fem_core::OutputTarget::Res),
                        (vis, fem_core::OutputTarget::Vis),
                    ] {
                        if present {
                            *data.output.write_mut(target) = fem_core::WriteControl {
                                enabled: true,
                                frequency,
                            };
                        }
                    }
                }
                i += 1;
            }
            "OUTPUT_RES" | "OUTPUT_VIS" => {
                let target = if header.name == "OUTPUT_RES" {
                    fem_core::OutputTarget::Res
                } else {
                    fem_core::OutputTarget::Vis
                };
                let mut card = fem_core::OutputCard {
                    header: trimmed.to_string(),
                    lines: vec![],
                };
                i += 1;
                while i < lines.len() {
                    if cancelled() {
                        return data;
                    }
                    let line = lines[i].trim();
                    if line.starts_with('!') && !line.starts_with("!!") {
                        break;
                    }
                    card.lines.push(lines[i].to_string());
                    i += 1;
                }
                data.output.get_mut(target).cards.push(card);
            }
            "SOLUTION" => {
                let solver = data.solver.get_or_insert_with(SolverSettings::default);
                if let Some(solution_type) = header.params.get("TYPE") {
                    solver.analysis_type = match solution_type.to_ascii_uppercase().as_str() {
                        "STATIC" if header.params.contains_key("NONLINEAR") => {
                            AnalysisType::NlStatic
                        }
                        "NLSTATIC" => AnalysisType::NlStatic,
                        "HEAT" => AnalysisType::Heat,
                        "DYNAMIC" => AnalysisType::Dynamic,
                        "EIGEN" | "EIGENVALUE" => AnalysisType::Eigen,
                        _ => AnalysisType::Static,
                    };
                }
                i += 1;
            }

            "TEMPERATURE" | "REFTEMP" => {
                let rows = card_rows(&lines[i + 1..]);
                let solver = data.solver.get_or_insert_with(SolverSettings::default);
                if header.name == "REFTEMP" {
                    solver.reference_temperature = heat::scalar(&rows).ok();
                } else if !header.params.is_empty() {
                    solver.temperature_result = heat::temperature_result(&header, &rows).ok();
                } else if let Ok(entries) = heat::temperatures(&rows, true) {
                    solver.applied_temperatures.extend(entries);
                }
                i += 1;
            }
            "INITIAL_CONDITION" | "FILM" | "SFILM" | "RADIATE" | "SRADIATE" => {
                let rows = card_rows(&lines[i + 1..]);
                let solver = data.solver.get_or_insert_with(SolverSettings::default);
                if header.name == "INITIAL_CONDITION" {
                    if let Ok(entries) = heat::initial(&header, &rows) {
                        solver.initial_temperatures.extend(entries);
                    }
                } else if let Ok(entries) = heat::exchanges(&header, &rows) {
                    solver.heat_exchanges.extend(entries);
                }
                i += 1;
            }
            "TIME_POINTS" => {
                if let Ok(table) = heat::time_points(&header, &card_rows(&lines[i + 1..])) {
                    data.solver
                        .get_or_insert_with(SolverSettings::default)
                        .heat_timepoints
                        .push(table);
                }
                i += 1;
            }
            "HEAT" | "CFLUX" | "DFLUX" | "SFLUX" => {
                let rows = card_rows(&lines[i + 1..]);
                let solver = data.solver.get_or_insert_with(SolverSettings::default);
                if header.name == "HEAT" {
                    if let Ok(control) = heat::control(&header, &rows) {
                        solver.heat = control;
                    }
                } else if let Ok(fluxes) = heat::fluxes(&header, &rows) {
                    solver.heat_fluxes.extend(fluxes);
                }
                i += 1;
            }
            "FIXTEMP" => {
                if let Some(groups) = fixed_temperatures(&header, &card_rows(&lines[i + 1..])) {
                    data.solver
                        .get_or_insert_with(SolverSettings::default)
                        .fixed_temperatures.extend(groups);
                }
                i += 1;
            }
            "EIGEN" => {
                let rows: Vec<_> = lines[i + 1..]
                    .iter()
                    .take_while(|line| !is_keyword(line))
                    .map(|line| strip_comment(line))
                    .filter(|line| !line.is_empty())
                    .collect();
                if let Ok(eigen) = eigen_settings::parse_rows(&rows) {
                    data.solver
                        .get_or_insert_with(SolverSettings::default)
                        .eigen = eigen;
                }
                // Compatibility audit reports malformed/unsupported cards.
                i += 1;
            }
            "DYNAMIC" => {
                let rows = card_rows(&lines[i + 1..]);
                if let Ok(settings) = dynamic_settings::parse(&header, &rows) {
                    data.solver.get_or_insert_with(SolverSettings::default).dynamic = Some(settings);
                }
                i += 1;
            }

            "VELOCITY" => {
                let rows = card_rows(&lines[i + 1..]);
                if let Some(velocity) = parse_initial_velocity(&header, &rows, mesh, &ngroups) {
                    data.solver
                        .get_or_insert_with(SolverSettings::default)
                        .initial_velocity = Some(velocity);
                }
                i += 1;
            }
            "CONTACT_ALGO" => {
                if let Ok((algorithm, iterations)) = parse_contact_algorithm(&header) {
                    let solver = data.solver.get_or_insert_with(SolverSettings::default);
                    solver.contact_algorithm = algorithm;
                    solver.contact_augmentation_iterations = iterations;
                }
                i += 1;
            }
            "STEP" => {
                let solver = data.solver.get_or_insert_with(SolverSettings::default);
                let rows = card_rows(&lines[i + 1..]);
                solver.dynamic_step = dynamic_step::parse(&header, &rows).ok();
                if let Ok(step) = dynamic_step::parse_nonlinear(&header, &rows) {
                    nonlinear_steps.push(step);
                }
                if let Some(value) = header
                    .params
                    .get("SUBSTEPS")
                    .and_then(|value| value.parse::<u32>().ok())
                {
                    solver.substeps = value;
                }
                if let Some(value) = header
                    .params
                    .get("MAXITER")
                    .or_else(|| header.params.get("ITMAX"))
                    .and_then(|value| value.parse::<u32>().ok())
                {
                    solver.nonlinear_max_iterations = value;
                }
                if let Some(value) = header
                    .params
                    .get("CONVERG")
                    .and_then(|value| value.parse::<f32>().ok())
                {
                    solver.nonlinear_convergence_tol = value;
                }
                i += 1;
            }

            "SOLVER" => {
                let solver = data.solver.get_or_insert_with(SolverSettings::default);
                if let Some(method) = header.params.get("METHOD") {
                    solver.solver_method =
                        LinearSolverMethod::from_frontistr(method).unwrap_or(LinearSolverMethod::Cg);
                }
                solver.matrix_dump_format = header
                    .params
                    .get("DUMPTYPE")
                    .and_then(|value| MatrixDumpFormat::from_frontistr(value))
                    .unwrap_or(MatrixDumpFormat::None);
                solver.exit_after_matrix_dump = header
                    .params
                    .get("DUMPEXIT")
                    .is_some_and(|value| value.eq_ignore_ascii_case("YES"));
                let read_toggle = |key| {
                    match header.params.get(key)?.to_ascii_uppercase().as_str() {
                        "YES" => Some(true),
                        "NO" => Some(false),
                        _ => None,
                    }
                };
                solver.iteration_log = read_toggle("ITERLOG");
                solver.matrix_scaling = read_toggle("SCALING");
                solver.time_log = header.params.get("TIMELOG")
                    .and_then(|value| SolverTimeLog::from_frontistr(value));
                if let Some(value) = header.params.get("PRECOND").and_then(|v| v.parse().ok()) {
                    solver.preconditioner = value;
                }
                let rows: Vec<_> = lines[i + 1..]
                    .iter()
                    .take_while(|line| !is_keyword(line))
                    .map(|line| strip_comment(line))
                    .filter(|line| !line.is_empty())
                    .collect();
                // Compatibility auditing reports malformed or unsupported controls.
                let _ = solver_rows::read_advanced_header(&header, solver);
                if solver.solver_method.is_iterative()
                    || solver.solver_method == LinearSolverMethod::DirectMf
                    || !rows.is_empty()
                {
                    let _ = solver_rows::read(&rows, solver);
                }
                i += 1;
            }

            "CONTACT" => {
                let contact_type = match header
                    .params
                    .get("INTERACTION")
                    .map(|value| value.to_ascii_uppercase())
                    .as_deref()
                {
                    Some("TIED") => ContactType::Tied,
                    Some("FSLID") | Some("GLUED") => ContactType::FiniteSliding,
                    _ => ContactType::SmallSliding,
                };
                i += 1;
                let group_id = header
                    .params
                    .get("GRPID")
                    .and_then(|value| value.parse().ok())
                    .unwrap_or(1);

                while i < lines.len() && !is_keyword(lines[i]) {
                    if cancelled() {
                        return data;
                    }
                    let line = strip_comment(lines[i]);
                    i += 1;
                    if line.is_empty() {
                        continue;
                    }

                    let parts: Vec<&str> = line.split(',').map(str::trim).collect();
                    let Some(pair_name) = parts.first().filter(|name| !name.is_empty()) else {
                        continue;
                    };
                    data.contact_settings.push(CntContactSettings {
                        line: i,
                        pair_name: (*pair_name).to_string(),
                        group_id,
                        contact_type,
                        friction_coefficient: parts
                            .get(1)
                            .and_then(|value| value.parse::<f32>().ok())
                            .unwrap_or(0.0),
                        penalty_factor: parts.get(2).and_then(|value| value.parse::<f32>().ok()),
                    });
                }
            }

            "BOUNDARY" => {
                let group_id = condition_group_id(&header);
                let rotation_center = header
                    .params
                    .get("ROT_CENTER")
                    .map(|token| parse_rotation_center(token, &ngroups, mesh, mesh_index));
                i += 1;

                while i < lines.len() && !is_keyword(lines[i]) {
                    if cancelled() {
                        return data;
                    }
                    let line = strip_comment(lines[i]);
                    i += 1;

                    if line.is_empty() {
                        continue;
                    }

                    let mut parts: Vec<&str> = line.split(',').map(str::trim).collect();

                    if parts.len() == 3 {
                        parts.push("0");
                    }
                    if parts.len() < 4 {
                        continue;
                    }

                    let ngrp = if parts[0].parse::<u32>().is_err()
                        && (!parts[0].eq_ignore_ascii_case("ALL")
                            || mesh
                                .node_sets
                                .iter()
                                .any(|set| set.name.eq_ignore_ascii_case("ALL")))
                    {
                        Some(parts[0].to_string())
                    } else {
                        None
                    };
                    let nodes = resolve_node_group(parts[0], &ngroups, mesh);
                    let dof_start: u8 = parts[1].parse().unwrap_or(1);
                    let dof_end: u8 = parts[2].parse().unwrap_or(dof_start);
                    let value: f32 = parts[3].parse().unwrap_or(0.0);

                    if nodes.is_empty() {
                        continue;
                    }

                    data.boundary_conditions.push(BoundaryCondition {
                        group_id,
                        name: parts[0].to_string(),
                        mesh_index,
                        nodes,
                        ngrp_name: ngrp,
                        amplitude: header.params.get("AMP").cloned(),
                        rotation_center: rotation_center.clone(),
                        dof_start,
                        dof_end,
                        value,
                    });
                }
            }

            "CLOAD" => {
                let group_id = condition_group_id(&header);
                let rotation_center = header
                    .params
                    .get("ROT_CENTER")
                    .map(|token| parse_rotation_center(token, &ngroups, mesh, mesh_index));
                i += 1;

                while i < lines.len() && !is_keyword(lines[i]) {
                    if cancelled() {
                        return data;
                    }
                    let line = strip_comment(lines[i]);
                    i += 1;

                    if line.is_empty() {
                        continue;
                    }

                    let parts: Vec<&str> = line.split(',').map(str::trim).collect();

                    if parts.len() < 3 {
                        continue;
                    }

                    let ngrp = if parts[0].parse::<u32>().is_err()
                        && (!parts[0].eq_ignore_ascii_case("ALL")
                            || mesh
                                .node_sets
                                .iter()
                                .any(|set| set.name.eq_ignore_ascii_case("ALL")))
                    {
                        Some(parts[0].to_string())
                    } else {
                        None
                    };
                    let nodes = resolve_node_group(parts[0], &ngroups, mesh);
                    let dof: u8 = parts[1].parse().unwrap_or(1);
                    let value: f32 = parts[2].parse().unwrap_or(0.0);

                    for node in nodes {
                        data.nodal_loads.push(NodalLoad {
                            group_id,
                            name: parts[0].to_string(),
                            mesh_index,
                            node,
                            ngrp_name: ngrp.clone(),
                            amplitude: header.params.get("AMP").cloned(),
                            rotation_center: rotation_center.clone(),
                            dof,
                            value,
                        });
                    }
                }
            }

            "DLOAD" => {
                let group_id = condition_group_id(&header);
                i += 1;

                while i < lines.len() && !is_keyword(lines[i]) {
                    if cancelled() {
                        return data;
                    }
                    let line = strip_comment(lines[i]);
                    i += 1;

                    if line.is_empty() {
                        continue;
                    }

                    let parts: Vec<&str> = line.split(',').map(str::trim).collect();

                    if parts.len() < 3 {
                        continue;
                    }

                    let load_type = parts[1].to_uppercase();
                    if load_type == "S" {
                        let Some(value) = parse_surface_pressure(parts[2]) else {
                            continue;
                        };
                        let mut sets = mesh
                            .surface_sets
                            .iter()
                            .filter(|set| set.name.eq_ignore_ascii_case(parts[0]));
                        if let Some(set) = sets.next()
                            && sets.next().is_none()
                            && !set.surfaces.is_empty()
                        {
                            data.distributed_loads.push(DistributedLoad {
                                group_id,
                                name: parts[0].to_string(),
                                mesh_index,
                                target: fem_core::DistributedLoadTarget::SurfaceGroup {
                                    name: set.name.clone(),
                                    faces: set.surfaces.clone(),
                                },
                                kind: DistributedLoadKind::Pressure,
                                value,
                                direction: None,
                            });
                        }
                        continue;
                    }
                    let value: f32 = parts[2].parse().unwrap_or(0.0);
                    let elements = resolve_element_group(parts[0], mesh);

                    // "P<n>" (P1..P6) names a specific local face — the same
                    // face index applies to every element this line/group
                    // resolves to, matching FrontISTR's convention of one
                    // !DLOAD data line per (group, face) combination.
                    // Anything else (GRAV, BX/BY/BZ, CENT, ...) is a
                    // whole-element body force.
                    if let Some(face) = load_type
                        .strip_prefix('P')
                        .and_then(|digits| digits.parse::<u32>().ok())
                    {
                        let faces: Vec<fem_core::ElementFaceRef> = elements
                            .iter()
                            .map(|&element| {
                                fem_core::ElementFaceRef::new(element, fem_core::LocalFaceId(face))
                            })
                            .collect();

                        if !faces.is_empty() {
                            data.distributed_loads.push(DistributedLoad {
                                group_id,
                                name: parts[0].to_string(),
                                mesh_index,
                                target: fem_core::DistributedLoadTarget::Faces(faces),
                                kind: DistributedLoadKind::Pressure,
                                value,
                                direction: None,
                            });
                        }
                    } else if !elements.is_empty() {
                        let direction = match load_type.as_str() {
                            "GRAV" => {
                                let components = parts
                                    .get(3..6)
                                    .map(|values| {
                                        values
                                            .iter()
                                            .filter_map(|value| value.parse::<f32>().ok())
                                            .collect::<Vec<_>>()
                                    })
                                    .unwrap_or_default();
                                if components.len() == 3 {
                                    Some(Vec3::new(components[0], components[1], components[2]))
                                } else {
                                    Some(Vec3::NEG_Y)
                                }
                            }
                            "BX" => Some(Vec3::X),
                            "BY" => Some(Vec3::Y),
                            "BZ" => Some(Vec3::Z),
                            _ => Some(Vec3::NEG_Y),
                        };
                        data.distributed_loads.push(DistributedLoad {
                            group_id,
                            name: parts[0].to_string(),
                            mesh_index,
                            target: fem_core::DistributedLoadTarget::Elements(elements),
                            kind: DistributedLoadKind::Gravity,
                            value,
                            direction,
                        });
                    }
                }
            }

            "MATERIAL" => {
                let name = header
                    .params
                    .get("NAME")
                    .cloned()
                    .unwrap_or_else(|| "MATERIAL".to_string());
                let mut material = FemMaterial::new(name);
                i += 1;

                // Sub-blocks: !ITEM=1 (Young's modulus, Poisson ratio),
                // !ITEM=2 (density), !ITEM=3 (thermal expansion — ignored).
                while i < lines.len() {
                    if cancelled() {
                        return data;
                    }
                    let sub_line = lines[i].trim().to_ascii_uppercase();
                    let sub_trimmed = sub_line.as_str();

                    if sub_trimmed.starts_with("!!")
                        || sub_trimmed.starts_with('#')
                        || sub_trimmed.is_empty()
                    {
                        i += 1;
                    } else if sub_trimmed.starts_with("!ITEM") {
                        let sub_header = parse_keyword_header(sub_trimmed);
                        let item_num = sub_header
                            .params
                            .get("ITEM")
                            .and_then(|v| v.parse::<u32>().ok())
                            .or_else(|| {
                                // Some files write `!ITEM=1` as the keyword
                                // name itself rather than a parameter.
                                sub_trimmed
                                    .trim_start_matches('!')
                                    .split('=')
                                    .nth(1)
                                    .and_then(|v| v.split(',').next())
                                    .and_then(|v| v.trim().parse::<u32>().ok())
                            })
                            .unwrap_or(0);

                        i += 1;

                        skip_comment_lines(&lines, &mut i);
                        let Some(data_line) = lines.get(i).map(|l| strip_comment(l)) else {
                            break;
                        };
                        let values: Vec<f32> = data_line
                            .split(',')
                            .filter_map(|t| t.trim().parse::<f32>().ok())
                            .collect();

                        match item_num {
                            1 => {
                                if let Some(&young) = values.first() {
                                    material.young_modulus = Some(young);
                                }
                                if let Some(&poisson) = values.get(1) {
                                    material.poisson_ratio = Some(poisson);
                                }
                            }
                            2 => {
                                if let Some(&density) = values.first() {
                                    material.density = Some(density);
                                }
                            }
                            _ => {}
                        }

                        i += 1;
                    } else if sub_trimmed.split(',').next().map(str::trim) == Some("!FLUID") {
                        let fluid = parse_keyword_header(sub_trimmed);
                        i += 1;
                        skip_comment_lines(&lines, &mut i);
                        if let Some(row) = lines.get(i).map(|line| strip_comment(line)) {
                            if !is_keyword(row) {
                                if fluid.params.get("TYPE").is_none_or(|kind| kind == "INCOMP_NEWTONIAN") {
                                    material.dynamic_viscosity =
                                        parse_material_real(row);
                                }
                                i += 1;
                            }
                        }
                    } else if sub_trimmed.split(',').next().map(str::trim) == Some("!HYPERELASTIC")
                    {
                        let hyper = parse_keyword_header(sub_trimmed);
                        let rows = card_rows(&lines[i + 1..]);
                        material.hyperelastic = parse_hyperelastic(&hyper, &rows).ok();
                        i += 1;
                    } else if matches!(
                        sub_trimmed.split(',').next().map(str::trim),
                        Some("!VISCOELASTIC" | "!CREEP")
                    ) {
                        let header = parse_keyword_header(sub_trimmed);
                        let rows = card_rows(&lines[i + 1..]);
                        material.time_dependent = parse_time_law(&header, &rows).ok();
                        i += 1;
                    } else if sub_trimmed.split(',').next().map(str::trim) == Some("!PLASTIC") {
                        let plastic = parse_keyword_header(sub_trimmed);
                        let rows = card_rows(&lines[i + 1..]);
                        material.plasticity = parse_plastic(&plastic, &rows).ok();
                        i += 1;
                    } else if matches!(sub_trimmed.split(',').next().map(str::trim),
                        Some("!EXPANSION_COEF" | "!EXPANSION_COEFF" | "!EXPANSION")) {
                        material.expansion = heat::scalar(&card_rows(&lines[i + 1..])).ok();
                        i += 1;
                    } else if sub_trimmed.starts_with("!DENSITY") {
                        // Older/simpler files use a standalone !DENSITY
                        // block instead of !MATERIAL's !ITEM=2.
                        i += 1;
                        skip_comment_lines(&lines, &mut i);
                        if let Some(&density) = lines
                            .get(i)
                            .map(|l| strip_comment(l))
                            .and_then(|l| l.split(',').next())
                            .and_then(parse_material_real)
                            .as_ref()
                        {
                            material.density = Some(density);
                        }
                        i += 1;
                    } else if sub_trimmed.starts_with("!ELASTIC") {
                        material.cauchy = parse_keyword_header(sub_trimmed)
                            .params
                            .contains_key("CAUCHY");
                        i += 1;
                        skip_comment_lines(&lines, &mut i);
                        if let Some(line) = lines.get(i).map(|l| strip_comment(l)) {
                            let values: Vec<f32> = line
                                .split(',')
                                .filter_map(|t| t.trim().parse::<f32>().ok())
                                .collect();
                            if let Some(&young) = values.first() {
                                material.young_modulus = Some(young);
                            }
                            if let Some(&poisson) = values.get(1) {
                                material.poisson_ratio = Some(poisson);
                            }
                        }
                        i += 1;
                    } else if sub_trimmed.starts_with('!') {
                        // Next top-level keyword — material block is done.
                        break;
                    } else {
                        // Stray data line outside a recognized sub-block.
                        i += 1;
                    }
                }

                data.materials.push(material);
            }

            "SECTION" => {
                // The analysis-control `!SECTION` card configures element
                // formulation/orientation and does not assign EGRP or
                // MATERIAL. Keep it separate from legacy mesh-style assignments.
                if !header.params.contains_key("EGRP") && !header.params.contains_key("MATERIAL") {
                    if let Ok(form) = solid_integration(&header) {
                        data.solver
                            .get_or_insert_with(SolverSettings::default)
                            .solid_integration
                            .push(form);
                    }
                    i += 1;
                    continue;
                }
                let section_type = header
                    .params
                    .get("TYPE")
                    .cloned()
                    .unwrap_or_default()
                    .to_uppercase();
                let egrp = header.params.get("EGRP").cloned();
                let material_name = header.params.get("MATERIAL").cloned().unwrap_or_default();
                let thickness = header
                    .params
                    .get("THICKNESS")
                    .and_then(|v| v.parse::<f32>().ok());

                let kind = match section_type.as_str() {
                    "SHELL" => SectionKind::Shell {
                        thickness: thickness.unwrap_or(1.0),
                    },
                    "BEAM" => SectionKind::Beam {
                        area: thickness.unwrap_or(1.0),
                    },
                    _ => SectionKind::Solid,
                };

                data.sections.push(Section {
                    name: egrp.clone().unwrap_or_else(|| "SECTION".to_string()),
                    mesh_index,
                    material_name,
                    element_set_name: egrp,
                    kind,
                });

                i += 1;
            }

            _ => {
                // Unrecognized / out-of-scope keyword — skip its header
                // line only; we don't know its data-line shape so we let
                // the outer loop re-scan from the next line and treat any
                // non-`!` lines as already-consumed data for *something*.
                i += 1;
            }
        }
    }

    if let Some(solver) = &mut data.solver
        && solver.analysis_type == AnalysisType::NlStatic
    {
        if let Some(first) = nonlinear_steps.first() {
            let defaults = SolverSettings::default();
            solver.substeps = first.substeps.unwrap_or(defaults.substeps);
            solver.nonlinear_max_iterations = first
                .max_iterations
                .unwrap_or(defaults.nonlinear_max_iterations);
            solver.nonlinear_convergence_tol = first
                .convergence
                .map_or(defaults.nonlinear_convergence_tol, |value| value as f32);
        }
        solver.nonlinear_steps = nonlinear_steps;
    }
    if let Some(solver) = data.solver.as_mut()
        && solver.analysis_type == AnalysisType::Dynamic
        && let Some(freq) = frequency::parse(&lines)
    {
        solver.analysis_type = AnalysisType::Frequency;
        solver.frequency = Some(freq);
    }
    (data.import_issues, data.output.visual) = compatibility::audit(text, &mut data);
    if let Some(solver) = &mut data.solver {
        let unsupported_step = data
            .import_issues
            .iter()
            .any(|issue| parse_keyword_header(&issue.keyword).name == "STEP");
        if solver.analysis_type != AnalysisType::Dynamic || unsupported_step {
            solver.dynamic_step = None;
        }
        if unsupported_step {
            solver.nonlinear_steps.clear();
        }
    }
    data
}

// ─── group resolution ──────────────────────────────────────────────────────

/// Resolves a `.cnt` data-line token to a node list: a bare integer is a
/// direct node id; otherwise it's looked up first against `ngroups`
/// (groups defined inline in the `.cnt` file), then against the mesh's own
/// `node_sets` (groups defined in the `.msh` file).
fn resolve_node_group(
    token: &str,
    ngroups: &HashMap<String, Vec<NodeId>>,
    mesh: &FemMesh,
) -> Vec<NodeId> {
    if let Ok(id) = token.parse::<u32>() {
        return vec![NodeId(id)];
    }

    if let Some(nodes) = ngroups.get(token) {
        return nodes.clone();
    }

    if let Some(set) = mesh
        .node_sets
        .iter()
        .find(|s| s.name.eq_ignore_ascii_case(token))
    {
        return set.nodes.clone();
    }

    if token.eq_ignore_ascii_case("ALL") {
        return mesh.nodes.iter().map(|node| node.id).collect();
    }

    Vec::new()
}

fn parse_rotation_center(
    token: &str,
    ngroups: &HashMap<String, Vec<NodeId>>,
    mesh: &FemMesh,
    mesh_index: usize,
) -> RotationCenter {
    if let Ok(id) = token.parse::<u32>() {
        RotationCenter::from_node(mesh_index, NodeId(id))
    } else {
        let resolved_node = resolve_node_group(token, ngroups, mesh).into_iter().next();
        RotationCenter::from_group(mesh_index, token, resolved_node)
    }
}

/// Resolves a `.cnt` data-line token to an element list, analogous to
/// [`resolve_node_group`] but against the mesh's `element_sets`.
fn resolve_element_group(token: &str, mesh: &FemMesh) -> Vec<ElementId> {
    if let Ok(id) = token.parse::<u32>() {
        return vec![ElementId(id)];
    }

    if let Some(set) = mesh
        .element_sets
        .iter()
        .find(|s| s.name.eq_ignore_ascii_case(token))
    {
        return set.elements.clone();
    }

    if token.eq_ignore_ascii_case("ALL") {
        return mesh.elements.iter().map(|element| element.id).collect();
    }

    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_the_eigen_spring_mumps_card() {
        let mesh = FemMesh::default();
        let input = "!SOLUTION, TYPE=EIGEN\n!EIGEN\n5,1e-8,60\n!SOLVER,METHOD=MUMPS\n";
        let mut setup = AnalysisSetup::default();
        parse_cnt(input, &mesh, 0).merge_into(&mut setup);
        assert!(setup.import_issues.is_empty(), "{:?}", setup.import_issues);

        let output = crate::cnt_writer::build_cnt(&setup, &[]);
        assert!(output.contains("!SOLVER, METHOD=MUMPS\n\n"));
        let reloaded = parse_cnt(&output, &mesh, 0);
        assert!(reloaded.import_issues.is_empty(), "{:?}", reloaded.import_issues);
        assert_eq!(reloaded.solver, Some(setup.solver));
    }

    #[test]
    fn preserves_repeated_concentrated_group_loads() {
        let mesh = crate::parse_mesh_str(
            "!NODE\n1,0,0,0\n2,1,0,0\n!NGROUP, NGRP=FIX\n1,2\n",
        )
        .unwrap();
        let input = "!CLOAD, GRPID=1\nFIX,1,3.0\nFIX,1,3.0\n";
        let mut setup = AnalysisSetup::default();
        parse_cnt(input, &mesh, 0).merge_into(&mut setup);

        let output = crate::cnt_writer::build_cnt(&setup, &[]);
        assert_eq!(output.matches("FIX,1,3e0").count(), 2);
        assert_eq!(parse_cnt(&output, &mesh, 0).nodal_loads, setup.nodal_loads);
    }

    #[test]
    fn output_controls_round_trip_independently_without_changing_defaults() {
        use fem_core::OutputTarget;
        let model = fem_core::FemModel::demo_hex8();
        let input = "!OUTPUT_RES\nDISP, OFF\nNSTRESS, ON\nFUTURE_FIELD, ON\n!OUTPUT_VIS\nNSTRESS, OFF\nEMISES, ON\n!END\n";
        let mut setup = AnalysisSetup::default();
        parse_cnt(input, &model.meshes[0], 0).merge_into(&mut setup);
        assert_eq!(setup.output.res.value("DISP"), Some(false));
        assert_eq!(setup.output.vis.value("DISP"), None);
        assert!(
            setup
                .output
                .res
                .set(OutputTarget::Res, "REACTION", Some(true))
        );
        let written = crate::cnt_writer::build_cnt(&setup, &[]);
        assert!(written.contains("FUTURE_FIELD, ON"));
        let reloaded = parse_cnt(&written, &model.meshes[0], 0);
        assert_eq!(reloaded.output, setup.output);
        assert_eq!(reloaded.output.vis.value("REACTION"), None);
        assert_eq!(reloaded.output.vis.value("NSTRESS"), Some(false));
        parse_cnt("!END\n", &model.meshes[0], 0).merge_into(&mut setup);
        assert_eq!(setup.output, fem_core::OutputSettings::inherited());
        assert!(!crate::cnt_writer::build_cnt(&setup, &[]).contains("!OUTPUT_"));
    }

    #[test]
    fn advanced_output_headers_and_repeated_cards_are_preserved() {
        let model = fem_core::FemModel::demo_hex8();
        let input = "!OUTPUT_RES, GROUP=FIX, ACTION=SUM\nREACTION, ON\n!! keep this note\n!OUTPUT_RES\nNSTRESS, OFF\n!OUTPUT_VIS, EXTRA=FUTURE\nCUSTOM, ON, VECTOR\n!END\n";
        let mut setup = AnalysisSetup::default();
        parse_cnt(input, &model.meshes[0], 0).merge_into(&mut setup);
        let written = crate::cnt_writer::build_cnt(&setup, &[]);
        assert!(written.contains(input.trim_end_matches("!END\n")));
        assert_eq!(
            parse_cnt(&written, &model.meshes[0], 0).output,
            setup.output
        );
        assert!(!setup.output.res.editable(fem_core::OutputTarget::Res));
    }

    #[test]
    fn preserves_gravity_direction_cosines() {
        let model = fem_core::FemModel::demo_hex8();
        let data = parse_cnt(
            "!DLOAD\n 0,GRAV,9.81,0.0,0.0,-1.0\n!END\n",
            &model.meshes[0],
            0,
        );

        assert_eq!(data.distributed_loads.len(), 1);
        assert_eq!(data.distributed_loads[0].direction, Some(Vec3::NEG_Z));
    }

    #[test]
    fn ignores_analysis_control_section_formulation_card() {
        let model = fem_core::FemModel::demo_hex8();
        let data = parse_cnt(
            "!SECTION,SECNUM=1,FORM361=FBAR\n!END\n",
            &model.meshes[0],
            0,
        );

        assert!(data.sections.is_empty());
        assert!(!data.import_issues.is_empty());
    }

    #[test]
    fn parses_rot_center_for_boundary_and_cload() {
        let model = fem_core::FemModel::demo_hex8();
        let data = parse_cnt(
            "!NGROUP, NGRP=CENTER\n 0\n\
             !BOUNDARY, ROT_CENTER=CENTER\n 1,1,3,0.25\n\
             !CLOAD, ROT_CENTER=0\n 2,2,-4.0\n\
             !END\n",
            &model.meshes[0],
            0,
        );

        assert_eq!(
            data.boundary_conditions[0].rotation_center,
            Some(RotationCenter::from_group(0, "CENTER", Some(NodeId(0))))
        );
        assert_eq!(
            data.nodal_loads[0].rotation_center,
            Some(RotationCenter::from_node(0, NodeId(0)))
        );
    }

    #[test]
    fn cnt_material_overrides_same_named_mesh_material() {
        let mut setup = AnalysisSetup::default();
        setup.materials.push(FemMaterial {
            name: "STEEL".into(),
            young_modulus: Some(1.0),
            poisson_ratio: Some(0.1),
            density: None,
            ..Default::default()
        });
        CntData {
            materials: vec![FemMaterial {
                name: "STEEL".into(),
                young_modulus: Some(210_000.0),
                poisson_ratio: Some(0.3),
                density: Some(7.85e-9),
                ..Default::default()
            }],
            ..Default::default()
        }
        .merge_into(&mut setup);

        assert_eq!(setup.materials.len(), 1);
        assert_eq!(setup.materials[0].young_modulus, Some(210_000.0));
    }

    #[test]
    fn nonlinear_solution_flags_survive_export_and_reload() {
        let mesh = fem_core::FemMesh::demo_hex8();
        for (header, expected) in [
            ("!SOLUTION, TYPE=STATIC, NONLINEAR", AnalysisType::NlStatic),
            ("!solution, nonlinear, type=static", AnalysisType::NlStatic),
            ("!SOLUTION, TYPE=NLSTATIC", AnalysisType::NlStatic),
            ("!SOLUTION, TYPE=STATIC", AnalysisType::Static),
            ("!SOLUTION, TYPE=EIGEN", AnalysisType::Eigen),
            ("!SOLUTION, TYPE=DYNAMIC", AnalysisType::Dynamic),
        ] {
            let mut setup = AnalysisSetup::default();
            parse_cnt(header, &mesh, 0).merge_into(&mut setup);
            assert_eq!(setup.solver.analysis_type, expected, "{header}");
            let exported = crate::cnt_writer::build_cnt(&setup, &[]);
            let loaded = parse_cnt(&exported, &mesh, 0);
            assert_eq!(loaded.solver.unwrap().analysis_type, expected, "{header}");
        }
    }

    #[test]
    fn boundary_and_load_values_round_trip_at_stored_precision() {
        let mesh = fem_core::FemMesh::demo_hex8();
        for value in [
            0.0_f32,
            5.0e-8,
            -1.2345679e-28,
            123456.79,
            f32::MIN_POSITIVE,
            f32::from_bits(1),
            f32::MAX,
        ] {
            // Both compact node groups and individual node IDs; rotation,
            // moment, face pressure and body force use the same stored precision.
            let input = format!(
                "!NGROUP, NGRP=TEST\n1\n\
                 !BOUNDARY\n1,1,1,{value:.8e}\nTEST,4,4,{value:.8e}\n\
                 !CLOAD\n1,1,{value:.8e}\nTEST,6,{value:.8e}\n\
                 !DLOAD\n1,P1,{value:.8e}\n1,GRAV,{value:.8e},1.0e-8,1.0,0.0\n"
            );
            let mut setup = AnalysisSetup::default();
            parse_cnt(&input, &mesh, 0).merge_into(&mut setup);
            let exported = crate::cnt_writer::build_cnt(&setup, &[]);
            // Inline groups are input metadata, so supply the same group on reload.
            let loaded = parse_cnt(&format!("!NGROUP, NGRP=TEST\n1\n{exported}"), &mesh, 0);
            assert_eq!(loaded.boundary_conditions.len(), 2);
            assert_eq!(loaded.nodal_loads.len(), 2);
            assert_eq!(loaded.distributed_loads.len(), 2);
            for bc in &loaded.boundary_conditions {
                assert_eq!(bc.value.to_bits(), value.to_bits());
            }
            for load in &loaded.nodal_loads {
                assert_eq!(load.value.to_bits(), value.to_bits());
            }
            for load in &loaded.distributed_loads {
                assert_eq!(load.value.to_bits(), value.to_bits());
            }
            assert_eq!(
                loaded.boundary_conditions[1].ngrp_name.as_deref(),
                Some("TEST")
            );
            assert_eq!(loaded.nodal_loads[1].ngrp_name.as_deref(), Some("TEST"));
            let direction = loaded.distributed_loads[1].direction.unwrap();
            assert_eq!(direction.x, 1.0e-8);
            assert_eq!(direction.y, 1.0);
        }
    }

    #[test]
    fn parses_contact_tutorial_solver_and_finite_sliding_settings() {
        let model = fem_core::FemModel::demo_hex8();
        let data = parse_cnt(
            "!SOLUTION, TYPE=NLSTATIC\n\
             !CONTACT_ALGO, TYPE=SLAGRANGE\n\
             !CONTACT, GRPID=1, INTERACTION=FSLID\n\
              CP1, 0.1, 1.0e+5\n\
             !STEP, SUBSTEPS=100, CONVERG=1.0e-4, MAXITER=1000\n\
              CONTACT, 1\n\
             !SOLVER, METHOD=MUMPS\n\
             !END\n",
            &model.meshes[0],
            0,
        );

        assert_eq!(data.contact_settings.len(), 1);
        assert_eq!(data.contact_settings[0].pair_name, "CP1");
        assert_eq!(
            data.contact_settings[0].contact_type,
            ContactType::FiniteSliding
        );
        assert_eq!(data.contact_settings[0].friction_coefficient, 0.1);
        assert_eq!(data.contact_settings[0].penalty_factor, Some(1.0e5));

        let solver = data.solver.as_ref().expect("solver settings");
        assert_eq!(solver.analysis_type, AnalysisType::NlStatic);
        assert_eq!(solver.substeps, 100);
        assert_eq!(solver.nonlinear_max_iterations, 1000);
        assert_eq!(solver.nonlinear_convergence_tol, 1.0e-4);
        assert_eq!(solver.max_iterations, Some(100));
        assert_eq!(solver.convergence_tol, Some(1.0e-6));
        assert_eq!(solver.solver_method, LinearSolverMethod::Mumps);

        let mut contacts = vec![ContactPair::new(
            "cp1",
            fem_core::SurfaceSetRef::new(0, 0),
            fem_core::SurfaceSetRef::new(0, 1),
            ContactType::SmallSliding,
        )];
        assert_eq!(data.apply_contact_settings(&mut contacts), 1);
        assert_eq!(contacts[0].contact_type, ContactType::FiniteSliding);
        assert_eq!(contacts[0].friction_coefficient, 0.1);
        assert_eq!(contacts[0].penalty_factor, Some(1.0e5));
    }
}
