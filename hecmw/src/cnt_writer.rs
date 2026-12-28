//! Writer for FrontISTR analysis control files (`.cnt`).
//! Uses !ELASTIC / !DENSITY as confirmed from tutorial files.
use fem_core::{
    AnalysisSetup, AnalysisType, BoundaryCondition, ContactPair, ContactType, DistributedLoad,
    DistributedLoadKind, DistributedLoadTarget, DynamicStep, FemMaterial, NodalLoad, NonlinearStep,
    Plasticity, RotationCenter, StepGroup,
};
use std::{
    collections::{HashMap, HashSet},
    fmt::Write as FmtWrite,
    io,
    path::Path,
};

pub fn write_cnt_file(
    path: impl AsRef<Path>,
    setup: &AnalysisSetup,
) -> io::Result<(usize, usize, usize, usize)> {
    let (boundary_conditions, loads, materials, sections, _) =
        write_cnt_file_with_contacts(path, setup, &[])?;

    Ok((boundary_conditions, loads, materials, sections))
}

/// Writes a FrontISTR analysis control file including accepted contact
/// interactions. Contact geometry itself is emitted by the mesh writer as
/// `!CONTACT PAIR`; this writer references those pair names from `!CONTACT`.
pub fn write_cnt_file_with_contacts(
    path: impl AsRef<Path>,
    setup: &AnalysisSetup,
    contacts: &[ContactPair],
) -> io::Result<(usize, usize, usize, usize, usize)> {
    let mut blockers = export_blockers(setup);
    if setup.solver.analysis_type == AnalysisType::Heat && !contacts.is_empty() {
        blockers.push("HEAT cannot include structural contacts".into());
    }
    blockers.extend(step_contact_blockers(setup, contacts));
    if !blockers.is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            blockers.join("\n"),
        ));
    }
    std::fs::write(path, build_cnt(setup, contacts).as_bytes())?;
    let loads = setup.nodal_loads.len() + setup.distributed_loads.len();
    Ok((
        setup.boundary_conditions.len() + setup.solver.fixed_temperatures.len(),
        loads,
        setup.materials.len(),
        setup.sections.len(),
        contacts.len(),
    ))
}

pub(crate) fn export_blockers(setup: &AnalysisSetup) -> Vec<String> {
    let mut blockers: Vec<_> = setup
        .import_issues
        .iter()
        .map(ToString::to_string)
        .collect();
    if let Err(reason) = crate::restart::validate(setup) {
        blockers.push(reason.into());
    }
    let fixed = &setup.solver.fixed_temperatures;
    if setup.solver.analysis_type == AnalysisType::Heat {
        let mut names = std::collections::HashSet::new();
        let heat = &setup.solver.heat;
        if let Err(reason) = heat.validate_tables(&setup.solver.heat_timepoints) {
            blockers.push(reason.into());
        }
        if !heat.valid() {
            blockers.push("Invalid HEAT increment, duration, limits or BETA".into());
        }
        for flux in &setup.solver.heat_fluxes {
            if !flux.valid()
                || flux.amplitude.as_ref().is_some_and(|a| {
                    !setup
                        .amplitudes
                        .iter()
                        .any(|t| t.name.eq_ignore_ascii_case(a))
                })
            {
                blockers.push(format!(
                    "Invalid heat flux or unknown AMP on {}",
                    flux.target
                ));
            }
        }
        if setup.solver.initial_temperatures.iter().any(|v| !v.valid()) {
            blockers.push(
                "INITIAL_CONDITION requires named node groups and finite temperatures".into(),
            );
        }
        for exchange in &setup.solver.heat_exchanges {
            if !exchange.valid()
                || [&exchange.coefficient_amp, &exchange.ambient_amp]
                    .into_iter()
                    .flatten()
                    .any(|amp| {
                        !setup
                            .amplitudes
                            .iter()
                            .any(|t| t.name.eq_ignore_ascii_case(amp))
                    })
            {
                blockers.push(format!(
                    "Invalid {} condition or unknown AMP1/AMP2 on {}",
                    exchange.keyword(), exchange.target
                ));
            }
        }
        if (fixed.is_empty()
            && heat.has_steady()
            && !setup
                .solver
                .heat_exchanges
                .iter()
                .any(|f| f.coefficient > 0.))
            || fixed.iter().any(|bc| {
                !bc.valid()
                    || !names.insert(bc.node_group.to_ascii_uppercase())
            })
        {
            blockers.push("FIXTEMP needs distinct nodes or groups and finite temperatures".into());
        }
        for bc in fixed {
            if let Some(amp) = &bc.amplitude
                && !setup.amplitudes.iter().any(|table| table.name.eq_ignore_ascii_case(amp))
            {
                blockers.push(format!("FIXTEMP on {} references unknown AMP={amp}", bc.node_group));
            }
        }
        if !setup.boundary_conditions.is_empty()
            || !setup.nodal_loads.is_empty()
            || !setup.distributed_loads.is_empty()
            || !setup.mpc_equations.is_empty()
        {
            blockers.push("Structural conditions cannot be exported with HEAT".into());
        }
        if setup.materials.is_empty()
            || setup.materials.iter().any(|m| {
                m.thermal.as_ref().is_none_or(|p| !p.valid())
                    || m.young_modulus.is_some()
                    || m.poisson_ratio.is_some()
                    || m.density.is_some()
                    || m.is_fluid()
                    || m.hyperelastic.is_some()
                    || m.plasticity.is_some()
                    || m.time_dependent.is_some()
            })
        {
            blockers.push("HEAT requires only thermal MSH materials with positive density, specific heat and conductivity and increasing temperatures".into());
        }
    } else if !fixed.is_empty()
        || !setup.solver.heat_fluxes.is_empty()
        || !setup.solver.heat_exchanges.is_empty()
        || (!setup.solver.initial_temperatures.is_empty() && !matches!(setup.solver.analysis_type, AnalysisType::Static | AnalysisType::NlStatic))
        || !setup.solver.heat_timepoints.is_empty()
        || setup.solver.heat != Default::default()
        || setup.materials.iter().any(|m| m.thermal.is_some())
    {
        blockers
            .push("Thermal properties and thermal conditions require SOLUTION TYPE=HEAT".into());
    }
    let s = &setup.solver;
    if s.temperature_result.is_some_and(|input| !input.valid()) {
        blockers.push("Invalid READRESULT, SSTEP or INTERVAL".into());
    }
    if s.temperature_result.is_some() && !s.applied_temperatures.is_empty() {
        blockers.push("Choose direct temperatures or READRESULT, not both".into());
    }
    if s.temperature_result.is_some() || s.reference_temperature.is_some() || !s.applied_temperatures.is_empty()
        || setup.materials.iter().any(|m| m.expansion.is_some() || m.expansion_in_mesh)
    {
        if !matches!(s.analysis_type, AnalysisType::Static | AnalysisType::NlStatic) {
            blockers.push("Thermal stress requires STATIC or NLSTATIC".into());
        }
        if s.reference_temperature.is_some_and(|v| !v.is_finite())
            || s.applied_temperatures.iter().any(|row| !row.valid_applied())
        {
            blockers.push("Invalid structural temperature".into());
        }
        for m in &setup.materials {
            if (m.expansion_in_mesh && (m.density.is_none() || m.expansion.is_none()))
                || m.expansion.is_some_and(|v| !v.is_finite() || m.is_fluid()
                    || m.young_modulus.is_none() || m.hyperelastic.is_some())
            {
                blockers.push(format!("Invalid thermal expansion for {}", m.name));
            }
        }
    }
    if matches!(s.analysis_type, AnalysisType::Static | AnalysisType::NlStatic) && s.initial_temperatures.iter().any(|row| !row.valid()) {
        blockers.push("Invalid structural initial temperature".into());
    }
    if let Err(reason) = crate::msh_writer::validate_amplitudes(setup) {
        blockers.push(reason);
    }
    if setup
        .output
        .log_frequency
        .is_some_and(|n| !(1..=i32::MAX as u32).contains(&n))
    {
        blockers.push("WRITE LOG requires a positive FrontISTR frequency".into());
    }
    if setup
        .output
        .utable_frequency
        .is_some_and(|n| !(1..=i32::MAX as u32).contains(&n))
    {
        blockers.push("WRITE UTABLE requires a positive FrontISTR frequency".into());
    }
    if let Some(v) = &setup.solver.initial_velocity {
        if !setup.solver.nonlinear_newmark()
            || !v.valid()
            || setup
                .materials
                .iter()
                .any(|m| m.is_fluid() || m.mesh_fluid_placeholder)
            || setup
                .solver
                .dynamic_step
                .as_ref()
                .is_none_or(|step| !step.groups.contains(&StepGroup::Boundary(v.group_id)))
        {
            blockers.push("Initial VELOCITY requires nonlinear Newmark structural dynamics, one finite translational component and an active BOUNDARY group".into());
        }
    }
    for material in &setup.materials {
        if let Some(law) = material.hyperelastic {
            let name = &material.name;
            if let Err(reason) = law.validate() {
                blockers.push(format!("Material {name}: {reason}"));
            }
            if material.is_fluid()
                || material.plasticity.is_some()
                || material.young_modulus.is_some()
                || material.poisson_ratio.is_some()
            {
                blockers.push(format!(
                    "Material {name}: conflicting hyperelastic and other material properties"
                ));
            }
            if setup.solver.analysis_type != AnalysisType::NlStatic
                && !setup.solver.nonlinear_newmark()
            {
                blockers.push(format!(
                    "Material {name}: hyperelastic export requires nonlinear static analysis or nonlinear Newmark dynamics"
                ));
            }
        }
        if material.plasticity.is_some() || material.time_dependent.is_some() {
            let name = &material.name;
            let (kind, validation) = match (&material.plasticity, &material.time_dependent) {
                (Some(law), None) => ("plasticity", law.validate()),
                (None, Some(law)) if material.hyperelastic.is_none() => {
                    ("time-dependent behavior", law.validate())
                }
                _ => ("material law", Err("conflicting constitutive laws")),
            };
            if let Err(reason) = validation {
                blockers.push(format!("Material {name}: {reason}"));
            }
            if material.is_fluid()
                || material
                    .young_modulus
                    .is_none_or(|young| !young.is_finite() || young <= 0.0)
                || material
                    .poisson_ratio
                    .is_none_or(|nu| !nu.is_finite() || nu <= -1.0 || nu >= 0.5)
            {
                blockers.push(format!(
                    "Material {name}: {kind} requires valid isotropic elastic properties"
                ));
            }
            let dynamic_plastic = setup.solver.nonlinear_newmark()
                && matches!(material.plasticity, Some(Plasticity::Bilinear { .. }));
            if setup.solver.analysis_type != AnalysisType::NlStatic && !dynamic_plastic {
                blockers.push(format!(
                    "Material {name}: {kind} requires nonlinear static analysis or supported nonlinear dynamics"
                ));
            }
        }
        if !material.is_fluid() {
            continue;
        }
        if material.dynamic_viscosity.is_none_or(|mu| !mu.is_finite() || mu <= 0.0) {
            blockers.push(format!("Material {}: fluid viscosity must be finite and positive", material.name));
        }
        if material.density.is_none_or(|rho| !rho.is_finite() || rho <= 0.0) {
            blockers.push(format!("Material {}: fluid density must be finite and positive", material.name));
        }
        if material.young_modulus.is_some() || material.poisson_ratio.is_some() {
            blockers.push(format!("Material {}: mixed fluid and elastic properties cannot be exported", material.name));
        }
        if setup.solver.analysis_type != AnalysisType::Dynamic {
            blockers.push(format!("Material {}: fluid materials require a flow analysis setup", material.name));
        }
    }
    if setup.solver.analysis_type == AnalysisType::Dynamic {
        if let Err(details) = validate_dynamic_controls(setup) {
            blockers.push(format!("Dynamic setup is incomplete: {details}"));
        }
    } else {
        let explicit_steps = setup.solver.analysis_type == AnalysisType::NlStatic
            && !setup.solver.nonlinear_steps.is_empty();
        if condition_groups(setup).any(|group| {
            let id = group_id(group);
            if explicit_steps {
                !(1..=i32::MAX as u32).contains(&id)
            } else {
                id != 1
            }
        }) {
            blockers.push(if explicit_steps {
                "Boundary and load GRPID values must be positive FrontISTR integers".into()
            } else {
                "Boundary/load groups above 1 require a supported explicit STEP".into()
            });
        }
    }
    if setup.solver.analysis_type == AnalysisType::NlStatic
        && let Err(reason) = setup.solver.validate_contact_algorithm()
    {
        blockers.push(format!("Contact algorithm: {reason}"));
    }
    if setup.solver.analysis_type == AnalysisType::Frequency {
        if setup.materials.iter().any(|m| {
            m.plasticity.is_some()
                || m.hyperelastic.is_some()
                || m.time_dependent.is_some()
                || m.is_fluid()
        }) || !setup.amplitudes.is_empty()
            || !setup.output.res.cards.is_empty()
            || !setup.output.vis.cards.is_empty()
        {
            blockers.push("Frequency response requires linear elastic mesh materials and the default output fields".into());
        }
        if setup
            .solver
            .frequency
            .as_ref()
            .is_none_or(|f| !f.valid(setup.solver.eigen.mode_count))
            || !setup.output.write_res.enabled
            || setup.output.write_res.frequency != 1
            || setup.solver.exit_after_matrix_dump
            || !setup.nodal_loads.is_empty()
            || !setup.distributed_loads.is_empty()
            || setup.materials.is_empty()
            || setup
                .materials
                .iter()
                .any(|m| m.density.is_none_or(|rho| rho <= 0. || !rho.is_finite()))
        {
            blockers.push("Frequency response requires valid sweep, modes, FLOAD, mass density and RES every step".into());
        }
    } else if setup.solver.frequency.is_some() {
        blockers.push("FLOAD and EIGENREAD require frequency response".into());
    }
    if matches!(
        setup.solver.analysis_type,
        AnalysisType::Eigen | AnalysisType::Frequency
    ) {
        if let Err(reason) = setup.solver.eigen.validate() {
            blockers.push(reason.into());
        }
    }
    if (setup.solver.solver_method.is_iterative()
        || setup.solver.solver_method == fem_core::LinearSolverMethod::DirectMf)
        && let Err(reason) = setup.solver.validate_linear_options()
    {
        blockers.push(format!("Linear solver: {reason}"));
    }
    for load in &setup.distributed_loads {
        if let DistributedLoadTarget::SurfaceGroup { name, faces } = &load.target
            && (load.kind != DistributedLoadKind::Pressure
                || faces.is_empty()
                || !load.value.is_finite()
                || name.trim().is_empty()
                || name.contains([',', '\r', '\n', '!', '#']))
        {
            blockers.push(format!(
                "DLOAD {}: invalid surface group pressure",
                load.name
            ));
        }
        if load.kind == DistributedLoadKind::Pressure
            && matches!(load.target, DistributedLoadTarget::Elements(_))
        {
            blockers.push(format!("DLOAD {}: pressure requires a local face for each element", load.name));
        }
    }
    for target in [fem_core::OutputTarget::Res, fem_core::OutputTarget::Vis] {
        if let Err(reason) = setup.output.write(target).validate() {
            blockers.push(format!("{}: {reason}", target.label()));
        }
    }
    blockers
}

fn condition_groups(setup: &AnalysisSetup) -> impl Iterator<Item = StepGroup> + '_ {
    setup
        .boundary_conditions
        .iter()
        .map(|bc| StepGroup::Boundary(bc.group_id))
        .chain(
            setup
                .solver
                .initial_velocity
                .iter()
                .map(|v| StepGroup::Boundary(v.group_id)),
        )
        .chain(
            setup
                .nodal_loads
                .iter()
                .map(|load| StepGroup::Load(load.group_id)),
        )
        .chain(
            setup
                .distributed_loads
                .iter()
                .map(|load| StepGroup::Load(load.group_id)),
        )
}

fn group_id(group: StepGroup) -> u32 {
    match group {
        StepGroup::Boundary(id) | StepGroup::Load(id) | StepGroup::Contact(id) => id,
    }
}

fn contact_group_ids(setup: &AnalysisSetup, contacts: &[ContactPair]) -> Vec<u32> {
    // An automatically assigned new pair must not take over a reference to a deleted group.
    let mut taken: HashSet<_> = contacts
        .iter()
        .filter_map(|pair| pair.group_id)
        .chain(
            setup
                .solver
                .nonlinear_steps
                .iter()
                .flat_map(|step| &step.groups)
                .filter_map(|group| {
                    if let StepGroup::Contact(id) = *group {
                        Some(id)
                    } else {
                        None
                    }
                }),
        )
        .collect();
    let mut next = 1;
    contacts
        .iter()
        .map(|pair| {
            pair.group_id.unwrap_or_else(|| {
                while !taken.insert(next) {
                    next += 1;
                }
                next
            })
        })
        .collect()
}

pub(crate) fn step_contact_blockers(
    setup: &AnalysisSetup,
    contacts: &[ContactPair],
) -> Vec<String> {
    let mut blockers = Vec::new();
    if contacts.iter().any(|pair| {
        pair.group_id
            .is_some_and(|id| !(1..=i32::MAX as u32).contains(&id))
    }) {
        blockers.push("Contact GRPID must be a positive FrontISTR integer".into());
    }
    if setup.solver.analysis_type == AnalysisType::Dynamic {
        let active: HashSet<_> = setup
            .solver
            .dynamic_step
            .iter()
            .flat_map(|step| &step.groups)
            .filter_map(|group| match group {
                StepGroup::Contact(id) => Some(*id),
                _ => None,
            })
            .collect();
        let defined: HashSet<_> = contacts.iter().filter_map(|pair| pair.group_id).collect();
        if active != defined || contacts.iter().any(|pair| pair.group_id.is_none()) {
            blockers
                .push("Dynamic STEP CONTACT groups must match the defined contact pairs".into());
        }
        if !contacts.is_empty()
            && (!setup.solver.nonlinear_newmark()
                || setup.solver.contact_algorithm
                    != fem_core::ContactAlgorithm::LagrangeMultipliers
                || setup.solver.contact_augmentation_iterations.is_some()
                || setup
                    .materials
                    .iter()
                    .any(|m| m.is_fluid() || m.mesh_fluid_placeholder)
                || contacts.iter().any(|pair| {
                    pair.contact_type != ContactType::FiniteSliding
                        || !pair.friction_coefficient.is_finite()
                        || pair.friction_coefficient < 0.0
                        || pair
                            .penalty_factor
                            .is_some_and(|p| !p.is_finite() || p <= 0.0)
                }))
        {
            blockers.push("Dynamic contact requires nonlinear Newmark structural analysis, SLAGRANGE and valid FSLID pairs".into());
        }
    }
    if setup.solver.analysis_type == AnalysisType::NlStatic
        && !setup.solver.nonlinear_steps.is_empty()
    {
        let available: HashSet<_> = condition_groups(setup)
            .chain(
                contacts
                    .iter()
                    .filter_map(|pair| pair.group_id.map(StepGroup::Contact)),
            )
            .collect();
        for (index, step) in setup.solver.nonlinear_steps.iter().enumerate() {
            let mut seen = HashSet::new();
            for &group in &step.groups {
                let (kind, id) = step_group_fields(group);
                if !seen.insert(group) {
                    blockers.push(format!("STEP {} repeats {kind} group {id}", index + 1));
                } else if !available.contains(&group) {
                    blockers.push(format!(
                        "STEP {} refers to undefined {kind} group {id}",
                        index + 1
                    ));
                }
            }
            if step.visco && step.time.is_none() && step.substeps.is_none() {
                blockers.push(format!(
                    "STEP {}: VISCO needs SUBSTEPS or DTIME and ETIME",
                    index + 1
                ));
            }
            if step
                .substeps
                .into_iter()
                .chain(step.max_iterations)
                .any(|n| !(1..=i32::MAX as u32).contains(&n))
                || step.convergence.is_some_and(|v| !v.is_finite() || v <= 0.)
                || step.time.is_some_and(|time| {
                    [time.increment, time.duration]
                        .into_iter()
                        .any(|v| !v.is_finite() || v <= 0.)
                })
            {
                blockers.push(format!(
                    "STEP {} requires finite positive time and iteration settings",
                    index + 1
                ));
            }
        }
    }
    blockers
}

fn validate_dynamic_controls(setup: &AnalysisSetup) -> Result<(), &'static str> {
    let dynamic = setup
        .solver
        .dynamic
        .as_ref()
        .ok_or("A supported DYNAMIC time-history card is required.")?;
    let step = setup
        .solver
        .dynamic_step
        .as_ref()
        .ok_or("A supported explicit fixed-increment STEP is required.")?;
    if !setup
        .materials
        .iter()
        .any(|material| material.mesh_fluid_placeholder)
    {
        if setup.materials.is_empty()
            || setup.materials.iter().any(|m| {
                m.is_fluid()
                    || m.density.is_none_or(|v| !v.is_finite() || v <= 0.0)
                    || (m.hyperelastic.is_none()
                        && m.young_modulus.is_none_or(|v| !v.is_finite() || v <= 0.0))
            })
        {
            return Err("Structural dynamics requires structural materials with positive density.");
        }
        if !setup.mpc_equations.is_empty() {
            return Err("Structural dynamics with MPC is not supported.");
        }
        if dynamic.integration == fem_core::TimeIntegration::CentralDifference
            && (dynamic.mass_matrix != 1 || dynamic.nonlinear)
        {
            return Err("Central difference requires a linear model and lumped mass.");
        }
        if step
            .max_iterations
            .into_iter()
            .chain(step.substeps)
            .any(|n| !(1..=i32::MAX as u32).contains(&n))
            || step.convergence.is_some_and(|v| !v.is_finite() || v <= 0.0)
        {
            return Err(
                "Dynamic STEP requires positive iteration counts and convergence tolerance.",
            );
        }
        if [
            step.increment,
            step.duration,
            dynamic.fallback_increment,
            dynamic.end_time - dynamic.start_time,
            dynamic.beta,
        ]
        .iter()
        .any(|v| !v.is_finite() || *v <= 0.0)
            || dynamic.fallback_substeps == 0
            || dynamic.monitor_interval == 0
        {
            return Err("Dynamic increments, durations, counts and beta must be positive.");
        }
        let groups: HashSet<_> = condition_groups(setup).collect();
        let mut seen = HashSet::new();
        if groups
            .iter()
            .any(|g| !(1..=i32::MAX as u32).contains(&group_id(*g)))
            || step.groups.iter().any(|g| {
                (!matches!(g, StepGroup::Contact(_)) && !groups.contains(g)) || !seen.insert(*g)
            })
        {
            return Err("Dynamic STEP requires distinct, defined boundary and load groups.");
        }
        return Ok(());
    }
    if !dynamic.nonlinear || dynamic.integration != fem_core::TimeIntegration::Newmark {
        return Err("Flow requires nonlinear implicit Newmark time integration.");
    }
    // FrontISTR versions differ on which card supplies the fixed increment.
    // Require agreement so the result does not depend on that precedence.
    let same_time = |a: f64, b: f64| {
        a.is_finite()
            && b.is_finite()
            && (a - b).abs() <= 16.0 * f64::EPSILON * a.abs().max(b.abs())
    };
    if !(step.increment > 0.0 && same_time(step.increment, dynamic.fallback_increment)) {
        return Err("Fixed flow requires STEP DTIME to match DYNAMIC t_delta.");
    }
    if !(step.duration > 0.0 && same_time(step.duration, dynamic.end_time - dynamic.start_time)) {
        return Err("Fixed flow requires STEP ETIME to match the DYNAMIC time span.");
    }
    if !setup.nodal_loads.is_empty() || !setup.distributed_loads.is_empty() {
        return Err(
            "Flow output supports prescribed velocity groups; CLOAD and DLOAD are not supported.",
        );
    }
    if setup.boundary_conditions.iter().any(|bc| {
        !(1..=i32::MAX as u32).contains(&bc.group_id)
            || bc.rotation_center.is_some()
            || bc.dof_start == 0
            || bc.dof_start > bc.dof_end
            || bc.dof_end > 3
            || !bc.value.is_finite()
    }) {
        return Err(
            "Flow BOUNDARY requires finite velocity components 1 to 3 and a positive GRPID.",
        );
    }
    let mut seen_groups = std::collections::HashSet::new();
    if step.groups.is_empty()
        || step.groups.iter().any(|group| {
            let StepGroup::Boundary(id) = *group else {
                return true;
            };
            !seen_groups.insert(id) || !setup.boundary_conditions.iter().any(|bc| bc.group_id == id)
        })
    {
        return Err("Flow STEP requires distinct BOUNDARY groups defined in the project.");
    }
    Ok(())
}

fn write_initial_temperatures(o: &mut String, solver: &fem_core::SolverSettings) {
    if !solver.initial_temperatures.is_empty() {
        writeln!(o, "!INITIAL_CONDITION, TYPE=TEMPERATURE").unwrap();
        for row in &solver.initial_temperatures {
            writeln!(o, " {}, {:e}", row.node_group, row.temperature).unwrap();
        }
    }
}

fn write_heat(o: &mut String, solver: &fem_core::SolverSettings) {
    use fem_core::HeatFluxKind;
    let h = &solver.heat;
    for table in &solver.heat_timepoints {
        write!(o, "!TIME_POINTS, NAME={}", table.name).unwrap();
        if let Some(basis) = table.basis {
            write!(
                o,
                ", TIME={}",
                match basis {
                    fem_core::TimeBasis::Step => "STEP",
                    fem_core::TimeBasis::Total => "TOTAL",
                }
            )
            .unwrap();
        }
        match &table.schedule {
            fem_core::TimeSchedule::Explicit(times) => {
                writeln!(o).unwrap();
                for t in times {
                    writeln!(o, " {t:e}").unwrap();
                }
            }
            fem_core::TimeSchedule::Generate {
                start,
                end,
                interval,
            } => {
                writeln!(o, ", GENERATE\n {start:e}, {end:e}, {interval:e}").unwrap();
            }
        }
    }
    write!(o, "!HEAT").unwrap();
    if let Some(name) = &h.timepoints {
        write!(o, ", TIMEPOINTS={name}").unwrap();
    }
    if let Some(beta) = h.beta {
        write!(o, ", BETA={beta:e}").unwrap();
    }
    writeln!(o).unwrap();
    for h in &h.rows {
        let fields = [
            Some(if h.increment == 0. {
                "0.0".into()
            } else {
                format!("{:e}", h.increment)
            }),
            h.duration.map(|n| format!("{n:e}")),
            h.minimum_increment.map(|n| format!("{n:e}")),
            h.max_temperature_change.map(|n| format!("{n:e}")),
            h.iterations.map(|n| n.to_string()),
            h.tolerance.map(|n| format!("{n:e}")),
        ];
        let row = fields.map(Option::unwrap_or_default).join(",");
        writeln!(o, " {}", row.trim_end_matches(',')).unwrap();
    }
    write_initial_temperatures(o, solver);
    let mut prev = None;
    for row in &solver.heat_exchanges {
        let card = row.keyword();
        let key = (card, &row.coefficient_amp, &row.ambient_amp);
        if prev != Some(key) {
            write!(o, "!{card}").unwrap();
            if let Some(a) = key.1 {
                write!(o, ", AMP1={a}").unwrap();
            }
            if let Some(a) = key.2 {
                write!(o, ", AMP2={a}").unwrap();
            }
            writeln!(o).unwrap();
            prev = Some(key);
        }
        write!(o, " {}, ", row.target).unwrap();
        if let Some(n) = row.face {
            write!(o, "{}{n}, ", row.kind.prefix()).unwrap();
        }
        writeln!(o, "{:e}, {:e}", row.coefficient, row.ambient).unwrap();
    }
    let mut previous_amp = None;
    for bc in &solver.fixed_temperatures {
        let amp = bc.amplitude.as_deref();
        if bc.starts_card || previous_amp != Some(amp) {
            write!(o, "!FIXTEMP").unwrap();
            if let Some(name) = amp {
                write!(o, ", AMP={name}").unwrap();
            }
            writeln!(o).unwrap();
            previous_amp = Some(amp);
        }
        writeln!(o, " {}, {:e}", bc.node_group, bc.temperature).unwrap();
    }
    let mut previous = None;
    for flux in &solver.heat_fluxes {
        let card = match flux.kind {
            HeatFluxKind::Node => "CFLUX",
            HeatFluxKind::Surface => "SFLUX",
            HeatFluxKind::Body | HeatFluxKind::Face(_) => "DFLUX",
        };
        let key = (card, flux.amplitude.as_deref());
        if previous != Some(key) {
            write!(o, "!{card}").unwrap();
            if let Some(name) = key.1 {
                write!(o, ", AMP={name}").unwrap();
            }
            writeln!(o).unwrap();
            previous = Some(key);
        }
        write!(o, " {}, ", flux.target).unwrap();
        match flux.kind {
            HeatFluxKind::Node | HeatFluxKind::Surface => {}
            HeatFluxKind::Body => write!(o, "BF, ").unwrap(),
            HeatFluxKind::Face(id) => write!(o, "S{id}, ").unwrap(),
        }
        writeln!(o, "{:e}", flux.value).unwrap();
    }
}

pub(crate) fn build_cnt(setup: &AnalysisSetup, contacts: &[ContactPair]) -> String {
    let mut o = String::with_capacity(4096);
    writeln!(
        o,
        "!!\n!! FrontISTR Analysis Control File\n!! Generated by bevyistr\n!!"
    )
    .unwrap();
    writeln!(o, "!VERSION\n 3").unwrap();

    // ── SOLUTION TYPE ──
    let s = &setup.solver;
    if s.analysis_type == AnalysisType::NlStatic {
        writeln!(o, "!SOLUTION, TYPE=STATIC, NONLINEAR").unwrap();
    } else {
        writeln!(o, "!SOLUTION, TYPE={}", s.analysis_type.frontistr_type()).unwrap();
    }

    for (number, code, reduced) in &s.solid_integration {
        writeln!(
            o,
            "!SECTION, SECNUM={number}, FORM{code}={}",
            if *reduced { "RI" } else { "FI" }
        )
        .unwrap();
    }
    if let Some(restart) = s.restart {
        write!(o, "!RESTART").unwrap();
        if let Some(n) = restart.frequency {
            write!(o, ", FREQUENCY={n}").unwrap();
        }
        if let Some(v) = restart.version {
            write!(o, ", VERSION={v}").unwrap();
        }
        writeln!(o).unwrap();
    }
    crate::msh_writer::write_amplitudes(&mut o, setup, fem_core::AmplitudeSource::Cnt);

    // ── STEP ──
    let contact_group_ids = contact_group_ids(setup, contacts);
    if s.analysis_type == AnalysisType::NlStatic && !s.nonlinear_steps.is_empty() {
        for step in &s.nonlinear_steps {
            write_nonlinear_step(&mut o, step);
        }
    } else if s.analysis_type == AnalysisType::NlStatic {
        writeln!(
            o,
            "!STEP, {}SUBSTEPS={}, MAXITER={}, CONVERG={:.8e}",
            if s.generated_step_visco {
                "TYPE=VISCO, "
            } else {
                ""
            },
            s.substeps,
            s.nonlinear_max_iterations,
            s.nonlinear_convergence_tol
        )
        .unwrap();
        if !setup.boundary_conditions.is_empty() {
            writeln!(o, "BOUNDARY, 1").unwrap();
        }
        if !setup.nodal_loads.is_empty() || !setup.distributed_loads.is_empty() {
            writeln!(o, "LOAD, 1").unwrap();
        }
        let mut seen = HashSet::new();
        for group_id in &contact_group_ids {
            if seen.insert(group_id) {
                writeln!(o, "CONTACT, {group_id}").unwrap();
            }
        }
    }

    if matches!(s.analysis_type, AnalysisType::Static | AnalysisType::NlStatic) {
        if let Some(reference) = s.reference_temperature {
            writeln!(o, "!REFTEMP\n {reference:e}").unwrap();
        }
        write_initial_temperatures(&mut o, s);
        if let Some(input) = s.temperature_result {
            write!(o, "!TEMPERATURE, READRESULT={}", input.last).unwrap();
            if let Some(start) = input.start {
                write!(o, ", SSTEP={start}").unwrap();
            }
            if let Some(interval) = input.interval {
                write!(o, ", INTERVAL={interval}").unwrap();
            }
            if let Some(mode) = input.mode {
                write!(o, ", READTYPE={}", mode.keyword()).unwrap();
            }
            if input.explicit_group {
                write!(o, ", GRPID=1").unwrap();
            }
            writeln!(o).unwrap();
        } else if !s.applied_temperatures.is_empty() {
            writeln!(o, "!TEMPERATURE").unwrap();
            for row in &s.applied_temperatures {
                writeln!(o, " {}, {:e}", row.node_group, row.temperature).unwrap();
            }
        }
    }
    // ── STATIC / NLSTATIC ──
    match s.analysis_type {
        AnalysisType::Heat => write_heat(&mut o, s),
        AnalysisType::Static | AnalysisType::NlStatic => {
            writeln!(o, "!STATIC").unwrap();
            writeln!(o, "1, 1").unwrap();
        }
        AnalysisType::Frequency => {
            let f = s.frequency.as_ref().expect("validated frequency setup");
            writeln!(o,"!DYNAMIC\n 11, 2\n {}, {}, {}, {}\n {}, {}\n 1, 1, {}, {}\n {}, 2, {}\n 1, 1, 1, 1, 1, 1",f.start_hz,f.end_hz,f.samples,f.excitation_hz,f.start_time,f.end_time,f.alpha,f.beta,f.history_samples,f.monitor).unwrap();
            writeln!(
                o,
                "!EIGENREAD\n eigen_0.log\n {}, {}",
                f.first_mode, f.last_mode
            )
            .unwrap();
            for l in &f.loads {
                writeln!(
                    o,
                    "!FLOAD, LOAD CASE={}\n {}, {}, {}",
                    l.case, l.group, l.dof, l.amplitude
                )
                .unwrap();
            }
        }
        AnalysisType::Eigen => {
            writeln!(o, "!EIGEN").unwrap();
            let e = &s.eigen;
            writeln!(
                o,
                "{}, {:.16e}, {}, {:.16e}",
                e.mode_count, e.tolerance, e.max_iterations, e.shift
            )
            .unwrap();
        }
        AnalysisType::Dynamic => {
            if let Some(dynamic) = &s.dynamic {
                write_dynamic(&mut o, dynamic);
            }
            if let Some(v) = &s.initial_velocity {
                writeln!(
                    o,
                    "!VELOCITY, TYPE=INITIAL, GRPID={}\n {}, {}, {}, {:e}",
                    v.group_id, v.node_group, v.dof, v.dof, v.value
                )
                .unwrap();
            }
            if let Some(step) = &s.dynamic_step {
                write_dynamic_step(&mut o, step);
            }
        }
    }

    writeln!(o).unwrap();

    for mat in &setup.materials {
        if mat.thermal.is_none() && s.frequency.is_none() {
            write_material(&mut o, mat);
        }
    }

    // BOUNDARY — retain each condition's analysis group and rotation center.
    let mut last = None;
    for bc in &setup.boundary_conditions {
        let key = (
            bc.name.as_str(),
            bc.group_id,
            bc.rotation_center.as_ref(),
            bc.amplitude.as_deref(),
        );
        if last != Some(key) {
            if last.is_some() {
                writeln!(o).unwrap();
            }
            write_condition_header(
                &mut o,
                "BOUNDARY",
                bc.group_id,
                bc.rotation_center.as_ref(),
                bc.amplitude.as_deref(),
            );
            last = Some(key);
        }
        write_bc(&mut o, bc);
    }
    if !setup.boundary_conditions.is_empty() {
        writeln!(o).unwrap();
    }

    // CLOAD — retain each load's analysis group and rotation center.
    let mut last = None;
    let mut compact_loads = HashMap::new();
    for load in &setup.nodal_loads {
        if let Some(compact_key) = grouped_load_key(load) {
            // A source row is expanded once per member. Preserve the number
            // of occurrences per node, including identical additive rows.
            let (written, occurrences): &mut (usize, HashMap<_, usize>) =
                compact_loads.entry(compact_key).or_default();
            let count = occurrences.entry(load.node).or_default();
            *count += 1;
            if *count <= *written {
                continue;
            }
            *written = *count;
        }
        let key = (
            load.name.as_str(),
            load.group_id,
            load.rotation_center.as_ref(),
            load.amplitude.as_deref(),
        );
        if last != Some(key) {
            if last.is_some() {
                writeln!(o).unwrap();
            }
            write_condition_header(
                &mut o,
                "CLOAD",
                load.group_id,
                load.rotation_center.as_ref(),
                load.amplitude.as_deref(),
            );
            last = Some(key);
        }
        write_cload(&mut o, load);
    }
    if !setup.nodal_loads.is_empty() {
        writeln!(o).unwrap();
    }

    // DLOAD
    let mut last = None;
    for dl in &setup.distributed_loads {
        let key = (dl.name.as_str(), dl.group_id);
        if last != Some(key) {
            if last.is_some() {
                writeln!(o).unwrap();
            }
            write_condition_header(&mut o, "DLOAD", dl.group_id, None, None);
            last = Some(key);
        }
        write_dload(&mut o, dl);
    }
    if !setup.distributed_loads.is_empty() {
        writeln!(o).unwrap();
    }

    // CONTACT — one boundary-condition group per accepted pair. Keeping
    // pairs separate allows interaction parameters to diverge later without
    // changing the file layout or the step activation model.
    if !contacts.is_empty() {
        write!(o, "!CONTACT_ALGO, TYPE={}", s.contact_algorithm.frontistr_value()).unwrap();
        if let Some(iterations) = s.contact_augmentation_iterations {
            write!(o, ", AUGITER={iterations}").unwrap();
        }
        writeln!(o).unwrap();
    }
    for (contact, group_id) in contacts.iter().zip(contact_group_ids) {
        write_contact(&mut o, contact, group_id);
    }

    // ── SOLVER ──
    write!(o, "!SOLVER, METHOD={}", s.solver_method.frontistr_method()).unwrap();
    if let Some(n) = s.solver_nset {
        let sign = if n > 0 { "+" } else { "" };
        write!(o, ", NSET={sign}{n}").unwrap();
    }
    if s.solver_method.is_iterative() {
        write!(o, ", PRECOND={}", s.preconditioner).unwrap();
        if let Some(enabled) = s.matrix_scaling {
            write!(o, ", SCALING={}", if enabled { "YES" } else { "NO" }).unwrap();
        }
    }
    if let Some(enabled) = s.iteration_log {
        write!(o, ", ITERLOG={}", if enabled { "YES" } else { "NO" }).unwrap();
    }
    if let Some(setting) = s.time_log {
        write!(o, ", TIMELOG={}", setting.frontistr_value()).unwrap();
    }
    if s.matrix_dump_format != fem_core::MatrixDumpFormat::None {
        write!(o, ", DUMPTYPE={}", s.matrix_dump_format.frontistr_value()).unwrap();
    }
    if s.exit_after_matrix_dump {
        write!(o, ", DUMPEXIT=YES").unwrap();
    }
    if let Some(level) = s.preconditioner_log_level {
        write!(o, ", LOGLEVEL={level}").unwrap();
    }
    if let Some(period) = s.condition_estimate_period {
        write!(o, ", ESTCOND={period}").unwrap();
    }
    if s.solver_method.supports_residual_recompute()
        && let Some(period) = s.residual_recompute_period
    {
        write!(o, ", RECOMPUTE_RESIDUAL={period}").unwrap();
    }
    if s.solver_method.supports_fallback() && let Some(method) = s.fallback_method {
        write!(o, ", METHOD2={}", method.frontistr_method()).unwrap();
    }
    if let Some(eliminate) = s.contact_elimination {
        write!(o, ", CONTACT_ELIM={}", u8::from(eliminate)).unwrap();
    }
    writeln!(o).unwrap();
    if s.solver_method.is_iterative() || s.solver_method == fem_core::LinearSolverMethod::DirectMf {
        let counts = [
            s.max_iterations,
            s.preconditioner_iterations,
            s.gmres_subspaces,
            s.ordering_colors,
            s.preconditioner_reuse,
        ].map(|value| value.map(|count| count.to_string()));
        let reals = [s.convergence_tol, s.diagonal_scale, s.ssor_relaxation]
            .map(|value| value.map(|number| format!("{number:e}")));
        let active = s.active_option_kind().map(|kind| s.options(kind));
        let advanced_counts =
            active.map(|options| options.integers.map(|value| value.map(|n| n.to_string())));
        let advanced_reals =
            active.map(|options| options.reals.map(|value| value.map(|n| format!("{n:e}"))));
        write_solver_rows(
            &mut o,
            &[
                &counts,
                &reals,
                advanced_counts.as_ref().map_or(&[], |row| row.as_slice()),
                advanced_reals.as_ref().map_or(&[], |row| row.as_slice()),
            ],
        );
        if s.solver_method == fem_core::LinearSolverMethod::Gmres
            && s.preconditioner == 1
            && let Some([a, b]) = s.gmres_pair
        {
            writeln!(o, " {a:e}, {b:e}").unwrap();
        }
    }

    writeln!(o).unwrap();
    if let Some(frequency) = setup.output.utable_frequency {
        writeln!(o, "!WRITE, UTABLE, FREQUENCY={frequency}").unwrap();
    }
    if let Some(frequency) = setup.output.log_frequency {
        writeln!(o, "!WRITE, LOG, FREQUENCY={frequency}").unwrap();
    }
    for (name, control) in [
        ("RESULT", &setup.output.write_res),
        ("VISUAL", &setup.output.write_vis),
    ] {
        if control.enabled {
            if control.frequency == 1 {
                writeln!(o, "!WRITE, {name}").unwrap();
            } else {
                writeln!(o, "!WRITE, {name}, FREQUENCY={}", control.frequency).unwrap();
            }
        }
    }
    for control in [&setup.output.res, &setup.output.vis] {
        for card in &control.cards {
            writeln!(o, "{}", card.header).unwrap();
            for line in &card.lines {
                writeln!(o, "{line}").unwrap();
            }
        }
    }
    if let Some(visual) = &setup.output.visual {
        for line in &visual.lines {
            writeln!(o, "{line}").unwrap();
        }
    } else {
        writeln!(o, "!VISUAL, METHOD=PSR").unwrap();
        writeln!(o, "!surface_num=1").unwrap();
        writeln!(o, "!surface 1").unwrap();
        writeln!(o, "!output_type=VTK").unwrap();
    }
    writeln!(o, "!END").unwrap();

    o
}

fn write_solver_rows(output: &mut String, rows: &[&[Option<String>]]) {
    let Some(last_row) = rows.iter().rposition(|row| row.iter().any(Option::is_some)) else {
        return;
    };
    for row in &rows[..=last_row] {
        let Some(last_column) = row.iter().rposition(Option::is_some) else {
            // Keep positional rows aligned when only a later row is configured.
            writeln!(output, " ,").unwrap();
            continue;
        };
        for (index, column) in row[..=last_column].iter().enumerate() {
            let separator = if index == 0 { " " } else { ", " };
            write!(output, "{separator}{}", column.as_deref().unwrap_or_default()).unwrap();
        }
        writeln!(output).unwrap();
    }
}

fn write_dynamic_step(out: &mut String, step: &DynamicStep) {
    write!(out, "!STEP, INC_TYPE=FIXED").unwrap();
    if let Some(substeps) = step.substeps {
        write!(out, ", SUBSTEPS={substeps}").unwrap();
    }
    if let Some(max_iterations) = step.max_iterations {
        write!(out, ", MAXITER={max_iterations}").unwrap();
    }
    if let Some(convergence) = step.convergence {
        write!(out, ", CONVERG={convergence:e}").unwrap();
    }
    writeln!(out, "\n {:e}, {:e}", step.increment, step.duration).unwrap();
    write_step_groups(out, &step.groups);
}

fn write_nonlinear_step(out: &mut String, step: &NonlinearStep) {
    if step.visco {
        write!(out, "!STEP, TYPE=VISCO, INC_TYPE=FIXED").unwrap();
    } else {
        write!(out, "!STEP, INC_TYPE=FIXED").unwrap();
    }
    if let Some(substeps) = step.substeps {
        write!(out, ", SUBSTEPS={substeps}").unwrap();
    }
    if let Some(max_iterations) = step.max_iterations {
        write!(out, ", MAXITER={max_iterations}").unwrap();
    }
    if let Some(convergence) = step.convergence {
        write!(out, ", CONVERG={convergence:e}").unwrap();
    }
    writeln!(out).unwrap();
    if let Some(time) = step.time {
        writeln!(out, " {:e}, {:e}", time.increment, time.duration).unwrap();
    }
    write_step_groups(out, &step.groups);
}

fn step_group_fields(group: StepGroup) -> (&'static str, u32) {
    match group {
        StepGroup::Boundary(id) => ("BOUNDARY", id),
        StepGroup::Load(id) => ("LOAD", id),
        StepGroup::Contact(id) => ("CONTACT", id),
    }
}

fn write_step_groups(out: &mut String, groups: &[StepGroup]) {
    for &group in groups {
        let (name, id) = step_group_fields(group);
        writeln!(out, " {name}, {id}").unwrap();
    }
}

fn write_condition_header(
    out: &mut String,
    keyword: &str,
    group_id: u32,
    center: Option<&RotationCenter>,
    amplitude: Option<&str>,
) {
    write!(out, "!{keyword}, GRPID={group_id}").unwrap();
    if let Some(name) = amplitude {
        write!(out, ", AMP={name}").unwrap();
    }
    if let Some(token) = center.and_then(rotation_center_token) {
        write!(out, ", ROT_CENTER={token}").unwrap();
    }
    writeln!(out).unwrap();
}

fn rotation_center_token(center: &RotationCenter) -> Option<String> {
    center
        .ngrp_name
        .clone()
        .or_else(|| center.node.map(|node| node.0.to_string()))
}

fn write_contact(out: &mut String, contact: &ContactPair, group_id: u32) {
    writeln!(
        out,
        "!CONTACT, GRPID={group_id}, INTERACTION={}",
        contact.contact_type.frontistr_interaction()
    )
    .unwrap();
    // As for prescribed displacements and nodal loads, use shortest round-trip
    // decimals. Padding an f32 to nine digits perturbs the solver's f64 input.
    match contact.contact_type {
        ContactType::Tied => writeln!(out, " {}", contact.name).unwrap(),
        ContactType::SmallSliding | ContactType::FiniteSliding => {
            if let Some(factor) = contact.penalty_factor {
                writeln!(
                    out,
                    " {},{:e},{factor:e}",
                    contact.name, contact.friction_coefficient
                )
                .unwrap();
            } else {
                writeln!(out, " {},{:e}", contact.name, contact.friction_coefficient).unwrap();
            }
        }
    }
    writeln!(out).unwrap();
}

fn write_dynamic(output: &mut String, settings: &fem_core::DynamicSettings) {
    let kind = if settings.nonlinear {
        "NONLINEAR"
    } else {
        "LINEAR"
    };
    writeln!(
        output,
        "!DYNAMIC, TYPE={kind}\n {}, 1",
        settings.integration.code()
    )
    .unwrap();
    writeln!(
        output,
        " {:e}, {:e}, {}, {:e}",
        settings.start_time, settings.end_time, settings.fallback_substeps, settings.fallback_increment
    )
    .unwrap();
    writeln!(output, " {:e}, {:e}", settings.gamma, settings.beta).unwrap();
    writeln!(
        output,
        " {}, 1, {:e}, {:e}",
        settings.mass_matrix, settings.rayleigh_mass, settings.rayleigh_stiffness
    )
    .unwrap();
    writeln!(
        output,
        " {}, {}, {}",
        settings.legacy_output_interval, settings.monitor_node_or_group, settings.monitor_interval
    )
    .unwrap();
    let [u, v, a, force, strain, stress] = settings.output_flags;
    writeln!(output, " {u}, {v}, {a}, {force}, {strain}, {stress}").unwrap();
}

fn write_material(o: &mut String, mat: &FemMaterial) {
    // Shortest round-tripping decimals avoid exposing f32 rounding noise
    // to the double-precision solver (e.g. nu = 0.2, not 0.200000003).
    writeln!(o, "!MATERIAL, NAME={}", mat.name).unwrap();
    if let Some(law) = mat.hyperelastic {
        let row = law
            .coefficients()
            .iter()
            .map(|v| format!("{v:e}"))
            .collect::<Vec<_>>()
            .join(", ");
        writeln!(o, "!HYPERELASTIC, TYPE={}\n {row}", law.keyword()).unwrap();
    } else if let Some(mu) = mat.dynamic_viscosity {
        writeln!(o, "!FLUID, TYPE=INCOMP_NEWTONIAN\n {mu:.8e}").unwrap();
    } else if mat.young_modulus.is_some() || mat.poisson_ratio.is_some() {
        writeln!(o, "!ELASTIC{}", if mat.cauchy { ", CAUCHY" } else { "" }).unwrap();
        writeln!(
            o,
            " {}, {}, 0.0",
            mat.young_modulus
                .map(|v| format!("{v:e}"))
                .unwrap_or_default(),
            mat.poisson_ratio
                .map(|v| format!("{v:e}"))
                .unwrap_or_default(),
        )
        .unwrap();
    }
    if !mat.expansion_in_mesh && let Some(alpha) = mat.expansion {
        writeln!(o, "!EXPANSION_COEF\n {alpha:e}").unwrap();
    }
    match &mat.time_dependent {
        Some(fem_core::TimeDependentLaw::Viscoelastic(terms)) => {
            writeln!(o, "!VISCOELASTIC").unwrap();
            for term in terms {
                writeln!(o, " {:e}, {:e}", term.fraction, term.relaxation_time).unwrap();
            }
        }
        Some(fem_core::TimeDependentLaw::Norton { a, n, m }) => {
            writeln!(o, "!CREEP, TYPE=NORTON\n {a:e}, {n:e}, {m:e}").unwrap();
        }
        None => {}
    }
    match &mat.plasticity {
        Some(Plasticity::DruckerPrager {
            cohesion,
            friction_deg,
            hardening_modulus,
            dilation_deg,
        }) => {
            writeln!(o, "!PLASTIC, YIELD=DRUCKER-PRAGER, HARDEN=BILINEAR").unwrap();
            write!(o, " {cohesion:e}, {friction_deg:e}").unwrap();
            if let Some(h) = hardening_modulus {
                write!(o, ", {h:e}").unwrap();
            } else if dilation_deg.is_some() {
                write!(o, ",").unwrap();
            }
            if let Some(psi) = dilation_deg {
                write!(o, ", {psi:e}").unwrap();
            }
            writeln!(o).unwrap();
        }
        Some(Plasticity::Bilinear {
            initial_yield_stress,
            hardening_modulus,
        }) => {
            writeln!(o, "!PLASTIC, YIELD=MISES, HARDEN=BILINEAR\n {initial_yield_stress:e}, {hardening_modulus:e}").unwrap();
        }
        Some(Plasticity::Multilinear(points)) => {
            writeln!(o, "!PLASTIC, YIELD=MISES, HARDEN=MULTILINEAR").unwrap();
            for point in points {
                writeln!(o, " {:e}, {:e}", point.yield_stress, point.plastic_strain).unwrap();
            }
        }
        None => {}
    }
    if let Some(rho) = mat.density {
        writeln!(o, "!DENSITY").unwrap();
        if mat.dynamic_viscosity.is_some() {
            writeln!(o, " {rho:.8e}").unwrap();
        } else {
            writeln!(o, " {rho:e}, 0.0").unwrap();
        }
    }
    writeln!(o).unwrap();
}

fn write_bc(o: &mut String, bc: &BoundaryCondition) {
    // As with material properties, preserve the stored f32 precision,
    // including values smaller than a fixed six-decimal representation.
    // If the original source used a NGRP name, write it back as-is
    // (e.g. "BND0, 1, 3, 0.0") rather than expanding to individual node IDs.
    // This preserves the compact FrontISTR convention and avoids bloating
    // the file when large node groups are involved.
    if let Some(ref grp) = bc.ngrp_name {
        writeln!(
            o,
            "  {},{},{},{:e}",
            grp, bc.dof_start, bc.dof_end, bc.value
        )
        .unwrap();
    } else {
        for node in &bc.nodes {
            writeln!(
                o,
                "  {},{},{},{:e}",
                node.0, bc.dof_start, bc.dof_end, bc.value
            )
            .unwrap();
        }
    }
}

#[derive(Clone, Copy, Hash, Eq, PartialEq)]
pub(crate) struct GroupedLoadKey<'a> {
    pub mesh_index: usize,
    pub group: &'a str,
    group_id: u32,
    name: &'a str,
    dof: u8,
    value: u32,
    amplitude: Option<&'a str>,
    rotation_center: Option<&'a RotationCenter>,
}

pub(crate) fn grouped_load_key(load: &NodalLoad) -> Option<GroupedLoadKey<'_>> {
    Some(GroupedLoadKey {
        mesh_index: load.mesh_index,
        group: load.ngrp_name.as_deref()?,
        group_id: load.group_id,
        name: &load.name,
        dof: load.dof,
        value: load.value.to_bits(),
        amplitude: load.amplitude.as_deref(),
        rotation_center: load.rotation_center.as_ref(),
    })
}

fn write_cload(o: &mut String, load: &NodalLoad) {
    if let Some(ref grp) = load.ngrp_name {
        writeln!(o, "  {},{},{:e}", grp, load.dof, load.value).unwrap();
    } else {
        writeln!(o, "  {},{},{:e}", load.node.0, load.dof, load.value).unwrap();
    }
}
fn write_dload(o: &mut String, dl: &DistributedLoad) {
    match (dl.kind, &dl.target) {
        (DistributedLoadKind::Pressure, DistributedLoadTarget::SurfaceGroup { name, .. }) => {
            writeln!(o, " {name},S,{:e}", dl.value).unwrap();
        }
        // Pressure: one line per element, using that element's own picked
        // local face (P1..P6) — different elements in the same named load
        // can (and often do) have the surface on a different local face,
        // so the face code can't be hoisted to a single shared value.
        (DistributedLoadKind::Pressure, DistributedLoadTarget::Faces(faces)) => {
            for face in faces {
                writeln!(
                    o,
                    " {},P{},{:.8e}",
                    face.element.0, face.local_face.0, dl.value
                )
                .unwrap();
            }
        }
        (DistributedLoadKind::Pressure, DistributedLoadTarget::Elements(_)) => {
            unreachable!("pressure without faces must be rejected before export");
        }
        (DistributedLoadKind::Gravity, target) => {
            let direction = dl
                .direction
                .filter(|direction| direction.length_squared() > f32::EPSILON)
                .map(|direction| direction.normalize())
                .unwrap_or(bevy::prelude::Vec3::NEG_Y);
            for el in target.element_ids() {
                writeln!(
                    o,
                    " {},GRAV,{:.8e},{:.8e},{:.8e},{:.8e}",
                    el.0, dl.value, direction.x, direction.y, direction.z,
                )
                .unwrap();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use bevy::prelude::Vec3;
    use fem_core::{
        BoundaryCondition, ContactPair, ContactType, DistributedLoad, DistributedLoadKind,
        DistributedLoadTarget, ElementId, LinearSolverMethod, NodalLoad, NodeId, SurfaceSetRef,
    };

    use super::*;

    #[test]
    fn drucker_prager_optional_fields_and_surface_pressure_targets_round_trip() {
        let mesh = crate::parse_mesh_str(concat!(
            "!NODE\n1,0,0,0\n2,1,0,0\n3,0,1,0\n4,0,0,1\n",
            "!ELEMENT,TYPE=341\n1,1,2,3,4\n",
            "!SGROUP,SGRP=DL0\n1,1\n1,3\n!EGROUP,EGRP=DL0\n1\n"
        ))
        .unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("can.cnt");
        let source = concat!(
            "!SOLUTION,TYPE=NLSTATIC\n!MATERIAL,NAME=M1\n!ELASTIC\n24000,0.2\n",
            "!PLASTIC,YIELD=DRUCKER-PRAGER\n500,20,,0\n",
            "!DLOAD,GRPID=1\ndl0,S,5.0D-1\n!STEP,SUBSTEPS=10\nLOAD,1\n!END\n"
        );
        let read = |text: &str| {
            std::fs::write(&path, text).unwrap();
            crate::load_cnt_file(&path, &mesh, 0).unwrap()
        };
        let mut setup = AnalysisSetup::default();
        read(source).merge_into(&mut setup);
        assert!(setup.import_issues.is_empty(), "{:?}", setup.import_issues);
        assert!(
            matches!(&setup.distributed_loads[0].target, DistributedLoadTarget::SurfaceGroup { name, faces }
            if name == "DL0" && faces.len() == 2)
        );
        assert_eq!(
            setup.materials[0].plasticity,
            Some(Plasticity::DruckerPrager {
                cohesion: 500.0,
                friction_deg: 20.0,
                hardening_modulus: None,
                dilation_deg: Some(0.0),
            })
        );
        write_cnt_file(&path, &setup).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("DL0,S,5e-1"));
        assert!(text.contains("2.4e4, 2e-1, 0.0"));
        let reload = read(&text);
        assert!(
            reload.import_issues.is_empty(),
            "{:?}",
            reload.import_issues
        );
        assert_eq!(reload.materials, setup.materials);
        assert_eq!(
            reload.distributed_loads[0].target,
            setup.distributed_loads[0].target
        );
        for invalid in [
            "500,,1,2",
            "500,20,1,2,3",
            "500,90",
            "500,20,NaN",
            "500,20\n1,2",
            "500,20,0,-5",
        ] {
            assert!(
                !read(&source.replace("500,20,,0", invalid))
                    .import_issues
                    .is_empty(),
                "{invalid}"
            );
        }
        for bad in [
            "MISSING,S,1",
            "1,S,1",
            "DL0,S,",
            "DL0,S,inf",
            "DL0,S,1e-100",
            "DL0,S,1,2",
        ] {
            assert!(
                !read(&source.replace("dl0,S,5.0D-1", bad))
                    .import_issues
                    .is_empty(),
                "{bad}"
            );
        }
    }

    #[test]
    fn material_constants_round_trip_at_stored_precision() {
        let mut setup = AnalysisSetup::default();
        setup.add_material("EXACT", Some(215_123.45), Some(5.0e-8), Some(1.2345679e-28));
        setup.add_material("NO_DENSITY", Some(69_123.45), Some(-0.2345679), None);
        let path = std::env::temp_dir().join(format!(
            "bevyistr-material-{}-{}.cnt",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
        ));
        write_cnt_file(&path, &setup).unwrap();
        let loaded = crate::load_cnt_file(&path, &fem_core::FemMesh::demo_hex8(), 0);
        std::fs::remove_file(&path).unwrap();
        assert_eq!(loaded.unwrap().materials, setup.materials);
    }

    #[test]
    fn hyperelastic_cards_preserve_density_and_reject_lossy_exports() {
        let mesh = fem_core::FemMesh::demo_hex8();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("law.cnt");
        let card = "!HYPERELASTIC, TYPE=MOONEY-RIVLIN\n1.486D-1,0.4849,0.0789";
        let read = |body: &str| {
            std::fs::write(&path, format!("!SOLUTION,TYPE=NLSTATIC\n{body}\n!END\n")).unwrap();
            crate::load_cnt_file(&path, &mesh, 0).unwrap()
        };
        let mut setup = AnalysisSetup::default();
        read(&format!("!MATERIAL,NAME=A\n{card}\n!DENSITY\n1.25")).merge_into(&mut setup);
        assert!(setup.import_issues.is_empty(), "{:?}", setup.import_issues);
        assert_eq!(setup.materials[0].density, Some(1.25));
        write_cnt_file(&path, &setup).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(!text.contains("!ELASTIC"));
        assert_eq!(
            crate::load_cnt_file(&path, &mesh, 0).unwrap().materials,
            setup.materials
        );
        setup.solver.analysis_type = AnalysisType::Static;
        assert!(write_cnt_file(&path, &setup).is_err());
        setup.solver.analysis_type = AnalysisType::NlStatic;
        setup.materials[0].young_modulus = Some(100.0);
        assert!(write_cnt_file(&path, &setup).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), text);
        assert!(!read(card).import_issues.is_empty());
        for invalid in [
            "1,,3",
            "1,2,3,4",
            "1,2,3\n4,5,6",
            "1,2,0",
            "NaN,1,2",
            "1,inf,3",
            "1e-999,2,3",
            "1,-1,2",
            "1,2,3\n!ELASTIC\n100,0.3",
            "1,2,3\n!PLASTIC\n1,0",
            "1,2,3\n!HYPERELASTIC,TYPE=ARRUDA-BOYCE\n1,2,3",
        ] {
            let body = format!("!MATERIAL,NAME=A\n!HYPERELASTIC,TYPE=MOONEY-RIVLIN\n{invalid}");
            assert!(!read(&body).import_issues.is_empty(), "{body}");
        }
        for params in ["0,1,2", "1,0,2", "1,1,-1"] {
            assert!(
                !read(&format!(
                    "!MATERIAL,NAME=A
!HYPERELASTIC,TYPE=ARRUDA-BOYCE
{params}"
                ))
                .import_issues
                .is_empty()
            );
        }
        for kind in [
            "NEOHOOKE",
            "USER",
            "ARRUDA-BOYCE,DEPENDENCIES=1",
            "MOONEY-RIVLIN-ANISO",
        ] {
            assert!(
                !read(&format!(
                    "!MATERIAL,NAME=A\n!HYPERELASTIC,TYPE={kind}\n1,2,3"
                ))
                .import_issues
                .is_empty()
            );
        }
    }

    #[test]
    fn mises_hardening_round_trips_and_rejects_unrepresentable_materials() {
        use fem_core::FemMesh;

        let mesh = FemMesh::demo_hex8();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("plastic.cnt");
        let input = concat!(
            "!SOLUTION, TYPE=NLSTATIC\n",
            "!MATERIAL, NAME=CURVE\n!ELASTIC\n206900,0.29\n",
            "!Plastic, Yield=mises, Harden=multilinear, Dependencies=0\n",
            "4.50000000000001D2, 0\n608, 0.05\n780, 0.5\n",
            "!DENSITY\n7.85e-9\n",
            "!MATERIAL, NAME=PERFECT\n!ELASTIC\n200000,0.3\n!PLASTIC\n450,0\n",
            "!END\n",
        );
        let read = |source: &str| {
            std::fs::write(&path, source).unwrap();
            crate::load_cnt_file(&path, &mesh, 0).unwrap()
        };
        let data = read(input);
        assert!(data.import_issues.is_empty(), "{:?}", data.import_issues);
        let mut setup = AnalysisSetup::default();
        data.merge_into(&mut setup);
        let [curve, perfect] = setup.materials.as_slice() else {
            panic!("expected two plastic materials");
        };
        assert_eq!(curve.density, Some(7.85e-9));
        assert!(
            matches!(&curve.plasticity, Some(Plasticity::Multilinear(points))
            if points.len() == 3 && points[0].yield_stress == 450.000000000001)
        );
        assert_eq!(
            perfect.plasticity,
            Some(Plasticity::Bilinear {
                initial_yield_stress: 450.0,
                hardening_modulus: 0.0,
            })
        );
        write_cnt_file(&path, &setup).unwrap();
        let reloaded = crate::load_cnt_file(&path, &mesh, 0).unwrap();
        assert!(
            reloaded.import_issues.is_empty(),
            "{:?}",
            reloaded.import_issues
        );
        assert_eq!(reloaded.materials, setup.materials);

        setup.solver.analysis_type = AnalysisType::Static;
        let original = std::fs::read(&path).unwrap();
        assert!(
            write_cnt_file(&path, &setup)
                .unwrap_err()
                .to_string()
                .contains("plasticity requires nonlinear static analysis")
        );
        assert_eq!(std::fs::read(&path).unwrap(), original);
        setup.solver.analysis_type = AnalysisType::NlStatic;
        setup.materials[0].young_modulus = None;
        assert!(
            write_cnt_file(&path, &setup)
                .unwrap_err()
                .to_string()
                .contains("plasticity requires valid isotropic elastic properties")
        );
        assert_eq!(std::fs::read(&path).unwrap(), original);

        for source in [
            input.replace("Dependencies=0", "Dependencies=1"),
            input.replace("Dependencies=0", "Dependencies=0, INFINITESIMAL"),
            input.replace("Harden=multilinear", "Harden=multilinear, Harden=BILINEAR"),
            input.replace("Yield=mises", "Yield=DRUCKER-PRAGER"),
            input.replace("206900,0.29\n", "206900,0.29\n!PLASTIC\n500,30\n"),
            input.replace("!ELASTIC\n206900,0.29\n", ""),
            input.replace("608, 0.05", "608, 0"),
            input.replace("450,0", "450,-1"),
            input.replace("450,0", "NaN,0"),
            input.replace("780, 0.5", "780, 0.5, 20"),
        ] {
            let data = read(&source);
            assert!(
                data.import_issues
                    .iter()
                    .any(|issue| { issue.keyword.to_ascii_uppercase().starts_with("!PLASTIC") }),
                "{source}"
            );
        }
    }

    #[test]
    fn fluid_material_overrides_mesh_placeholders_and_round_trips_as_fluid() {
        let mesh = fem_core::FemMesh::demo_hex8();
        let cnt = "!MATERIAL, NAME=FLUID\n!FLUID, TYPE=INCOMP_NEWTONIAN\n1.2345679D-3\n!DENSITY\n1.0D3\n!END\n";
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("material.cnt");
        std::fs::write(&path, cnt).unwrap();
        let imported = crate::load_cnt_file(&path, &mesh, 0).unwrap();
        assert!(imported.import_issues.is_empty(), "{:?}", imported.import_issues);
        let mut setup = AnalysisSetup::default();
        setup.add_material("FLUID", Some(0.0), Some(0.0), Some(0.0));
        imported.merge_into(&mut setup);
        let [fluid] = setup.materials.as_slice() else {
            panic!("expected one material overriding the mesh placeholders");
        };
        assert_eq!(fluid.dynamic_viscosity, Some(1.2345679e-3));
        assert_eq!(fluid.density, Some(1000.0));
        assert_eq!((fluid.young_modulus, fluid.poisson_ratio), (None, None));

        let mut exported = String::new();
        write_material(&mut exported, fluid);
        assert!(exported.contains("!FLUID, TYPE=INCOMP_NEWTONIAN"));
        assert!(!exported.contains("!ELASTIC"));
        std::fs::write(&path, exported).unwrap();
        let reloaded = crate::load_cnt_file(&path, &mesh, 0).unwrap();
        assert!(reloaded.import_issues.is_empty(), "{:?}", reloaded.import_issues);
        assert_eq!(reloaded.materials, setup.materials);

        let path = directory.path().join("unsupported-flow.cnt");
        for analysis_type in [AnalysisType::Static, AnalysisType::Dynamic] {
            setup.solver.analysis_type = analysis_type;
            assert!(write_cnt_file(&path, &setup).is_err());
            assert!(!path.exists());
        }
    }

    #[test]
    fn invalid_or_temperature_dependent_fluid_cards_are_reported() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("unsupported-material.cnt");
        let mesh = fem_core::FemMesh::demo_hex8();
        for block in [
            "!FLUID, TYPE=OTHER\n0.001",
            "!FLUID, TYPE=INCOMP_NEWTONIAN, TYPE=INCOMP_NEWTONIAN\n0.001",
            "!FLUID, DEPENDENCIES=1\n0.001,20",
            "!FLUID\n0",
            "!FLUID\nNaN",
            "!FLUID\n1e-3\n2e-3",
            "!FLUID\n1e-3\n!FLUID\n2e-3",
            "!FLUID",
        ] {
            let text = format!("!MATERIAL, NAME=FLUID\n{block}\n!DENSITY\n1000\n!END");
            std::fs::write(&path, text).unwrap();
            let parsed = crate::load_cnt_file(&path, &mesh, 0).unwrap();
            assert!(parsed.import_issues.iter().any(|issue| issue.keyword.starts_with("!FLUID")), "{block}");
            assert_eq!(parsed.materials[0].density, Some(1000.0));
        }
    }

    #[test]
    fn preserves_mumps_as_the_frontistr_solver_method() {
        let mut setup = AnalysisSetup::default();
        setup.solver.solver_method = LinearSolverMethod::Mumps;

        let text = build_cnt(&setup, &[]);

        assert!(text.contains("!SOLVER, METHOD=MUMPS,"));
        assert!(!text.contains("METHOD=DIRECT"));
    }

    #[test]
    fn writes_tied_and_sliding_contact_interactions() {
        let contacts = vec![
            ContactPair::new(
                "TIED_PAIR",
                SurfaceSetRef::new(0, 0),
                SurfaceSetRef::new(0, 1),
                ContactType::Tied,
            ),
            ContactPair::new(
                "SMALL_SLIDING_PAIR",
                SurfaceSetRef::new(0, 2),
                SurfaceSetRef::new(0, 3),
                ContactType::SmallSliding,
            ),
            ContactPair::new(
                "FINITE_SLIDING_PAIR",
                SurfaceSetRef::new(0, 4),
                SurfaceSetRef::new(0, 5),
                ContactType::FiniteSliding,
            )
            .with_contact_parameters(0.1, Some(1.0e5)),
        ];

        let text = build_cnt(&AnalysisSetup::default(), &contacts);

        assert!(text.contains("!CONTACT, GRPID=1, INTERACTION=TIED\n TIED_PAIR\n"));
        assert!(
            text.contains("!CONTACT, GRPID=3, INTERACTION=FSLID\n FINITE_SLIDING_PAIR,1e-1,1e5\n")
        );
    }

    #[test]
    fn activates_each_contact_group_in_nonlinear_step() {
        let mut setup = AnalysisSetup::default();
        setup.solver.analysis_type = AnalysisType::NlStatic;
        let contacts = vec![ContactPair::new(
            "PAIR",
            SurfaceSetRef::new(0, 0),
            SurfaceSetRef::new(0, 1),
            ContactType::Tied,
        )];

        let text = build_cnt(&setup, &contacts);

        assert!(text.contains("!SOLUTION, TYPE=STATIC, NONLINEAR\n"));
        assert!(text.contains(&format!(
            "!STEP, SUBSTEPS=1, MAXITER=50, CONVERG={:.8e}\nCONTACT, 1\n",
            1e-3_f32
        )));
    }

    #[test]
    fn writes_vtk_visualization_controls() {
        let text = build_cnt(&AnalysisSetup::default(), &[]);

        assert!(text.contains("!WRITE, VISUAL\n"));
        assert!(
            text.contains("!VISUAL, METHOD=PSR\n!surface_num=1\n!surface 1\n!output_type=VTK\n")
        );
    }

    #[test]
    fn writes_all_required_gravity_parameters() {
        let mut setup = AnalysisSetup::default();
        setup.distributed_loads.push(DistributedLoad {
            group_id: 1,
            name: "GRAVITY".into(),
            mesh_index: 0,
            target: DistributedLoadTarget::Elements(vec![ElementId(7)]),
            kind: DistributedLoadKind::Gravity,
            value: 9.81,
            direction: Some(Vec3::new(0.0, 0.0, -2.0)),
        });

        let text = build_cnt(&setup, &[]);

        assert!(text.contains(&format!(
            "!DLOAD, GRPID=1\n 7,GRAV,{:.8e},0.00000000e0,0.00000000e0,-1.00000000e0\n",
            9.81_f32
        )));
    }

    #[test]
    fn writes_exact_prescribed_rotation_and_nodal_moment() {
        let mut setup = AnalysisSetup::default();
        setup.boundary_conditions.push(BoundaryCondition {
            group_id: 1,
            name: "BC_EXACT".into(),
            mesh_index: 0,
            nodes: vec![NodeId(42)],
            ngrp_name: None,
            amplitude: None,
            rotation_center: None,
            dof_start: 4,
            dof_end: 4,
            value: 0.125,
        });
        setup.nodal_loads.push(NodalLoad {
            group_id: 1,
            name: "MOMENT_EXACT".into(),
            mesh_index: 0,
            node: NodeId(42),
            ngrp_name: None,
            amplitude: None,
            rotation_center: None,
            dof: 6,
            value: -12.5,
        });

        let text = build_cnt(&setup, &[]);

        assert!(text.contains("!BOUNDARY, GRPID=1\n  42,4,4,1.25e-1\n"));
        assert!(text.contains("!CLOAD, GRPID=1\n  42,6,-1.25e1\n"));
    }

    #[test]
    fn writes_rot_center_headers_without_conflating_direct_rotations() {
        let center = RotationCenter::from_node(0, NodeId(7));
        let mut setup = AnalysisSetup::default();
        setup.boundary_conditions.push(BoundaryCondition {
            group_id: 1,
            name: "BC_ROT_CENTER".into(),
            mesh_index: 0,
            nodes: vec![NodeId(42)],
            ngrp_name: None,
            amplitude: None,
            rotation_center: Some(center.clone()),
            dof_start: 1,
            dof_end: 1,
            value: 0.125,
        });
        setup.nodal_loads.push(NodalLoad {
            group_id: 1,
            name: "TORQUE_CENTER".into(),
            mesh_index: 0,
            node: NodeId(42),
            ngrp_name: None,
            amplitude: None,
            rotation_center: Some(center),
            dof: 3,
            value: -12.5,
        });

        let text = build_cnt(&setup, &[]);

        assert!(text.contains("!BOUNDARY, GRPID=1, ROT_CENTER=7\n  42,1,1,1.25e-1\n"));
        assert!(text.contains("!CLOAD, GRPID=1, ROT_CENTER=7\n  42,3,-1.25e1\n"));
    }

    #[test]
    fn writes_a_compact_cload_group_only_once_after_parser_expansion() {
        let mut setup = AnalysisSetup::default();
        for node in [NodeId(1), NodeId(2)] {
            setup.nodal_loads.push(NodalLoad {
                group_id: 1,
                name: "GROUP_LOAD".into(),
                mesh_index: 0,
                node,
                ngrp_name: Some("LOADED_NODES".into()),
                amplitude: None,
                rotation_center: None,
                dof: 1,
                value: 25.0,
            });
        }

        let text = build_cnt(&setup, &[]);

        assert_eq!(text.matches("  LOADED_NODES,1,2.5e1\n").count(), 1);
    }
}
