use crate::{ButtonInteraction, step_import::StepImport};
use super::*;
use crate::{
    project_io::{CameraFitRequest, mesh_load_system},
    result_requests::ResultRequests,
    results_ui::PlaybackState,
    solve_results_ui::{SolveResultsState, open_run_results_system, poll_run_results_system},
};
use fem_core::{
    BoundaryCondition, ElementId, FemElement, FemMaterial, FemMesh, FemModelVersion, FemNode,
    FemResultSet, MeshLoadRequest, NodalLoad, NodeId, PendingCntLoad, ResultField, ResultGeometry,
    Section, SectionKind,
};
use std::path::Path;
use visualization::VisualizationSettings;

const LENGTH: u32 = 4;
const YOUNG_MODULUS: f32 = 1000.0;
const NODAL_FORCE: f32 = 1.0;

// Unit cross section, Poisson ratio zero, uniform end traction. The exact
// displacement is Ux = 4 * nodal_force * x / E, with Uy and Uz zero.
fn reference_bar(mesh_index: usize) -> (FemMesh, AnalysisSetup) {
    let id = |x: u32, y: u32, z: u32| NodeId(1 + 4 * x + 2 * z + y);
    let mut nodes = Vec::new();
    for x in 0..=LENGTH {
        for z in 0..=1 {
            for y in 0..=1 {
                nodes.push(FemNode::new(
                    id(x, y, z),
                    Vec3::new(x as f32, y as f32, z as f32),
                ));
            }
        }
    }
    let elements = (0..LENGTH)
        .map(|x| {
            FemElement::new_hex8(
                ElementId(x + 1),
                [
                    id(x, 0, 0),
                    id(x + 1, 0, 0),
                    id(x + 1, 1, 0),
                    id(x, 1, 0),
                    id(x, 0, 1),
                    id(x + 1, 0, 1),
                    id(x + 1, 1, 1),
                    id(x, 1, 1),
                ],
            )
        })
        .collect();
    let mut setup = AnalysisSetup::default();
    setup.materials.push(FemMaterial {
        name: "BAR".into(),
        young_modulus: Some(YOUNG_MODULUS),
        poisson_ratio: Some(0.0),
        density: None,
        ..Default::default()
    });
    setup.sections.push(Section {
        name: "BAR".into(),
        mesh_index,
        material_name: "BAR".into(),
        element_set_name: None,
        kind: SectionKind::Solid,
    });
    setup.boundary_conditions.push(BoundaryCondition {
        group_id: 1,
        name: "Fixed end".into(),
        mesh_index,
        nodes: nodes
            .iter()
            .filter(|node| node.position.x == 0.0)
            .map(|node| node.id)
            .collect(),
        ngrp_name: None,
        amplitude: None,
        rotation_center: None,
        dof_start: 1,
        dof_end: 3,
        value: 0.0,
    });
    setup.nodal_loads.extend(
        nodes
            .iter()
            .filter(|node| node.position.x == LENGTH as f32)
            .map(|node| NodalLoad {
                group_id: 1,
                name: "End traction".into(),
                mesh_index,
                node: node.id,
                ngrp_name: None,
                amplitude: None,
                rotation_center: None,
                dof: 1,
                value: NODAL_FORCE,
            }),
    );
    setup.output.write_vis.enabled = false;
    (FemMesh::new(nodes, elements), setup)
}

fn write_reference_project(directory: &Path) {
    let (mesh, setup) = reference_bar(0);
    let model = FemModel::single_mesh("Elastic bar", mesh);
    hecmw::write_frontistr_project(directory, "bar", &model, &setup).unwrap();
}

fn load_workflow_project(
    input: &Path,
    output: &Path,
    stem: &str,
    run: FrontistrRunState,
) -> (App, Entity, Entity) {
    let control = input.join("hecmw_ctrl.dat");
    let mut request = MeshLoadRequest::default();
    let requested = run.launch_mode;
    request.request(control);
    let mut app = App::new();
    app.insert_resource(request)
        .init_resource::<PendingCntLoad>()
        .insert_resource(run)
        .insert_resource(SidebarPage::Solve)
        .init_resource::<FemModel>()
        .init_resource::<MeshLoadStatus>()
        .init_resource::<StepImport>()
        .init_resource::<FemModelVersion>()
        .init_resource::<CameraFitRequest>()
        .init_resource::<AnalysisSetup>()
        .init_resource::<FemResultSet>()
        .init_resource::<ResultGeometry>()
        .init_resource::<ResultRequests>()
        .init_resource::<SolveResultsState>()
        .init_resource::<crate::result_open::ResultOpenState>()
        .init_resource::<VisualizationSettings>()
        .init_resource::<PlaybackState>()
        .add_systems(
            Update,
            (
                mesh_load_system,
                run_frontistr_button_system,
                stop_frontistr_button_system,
                poll_frontistr_process_system,
                open_run_results_system,
                poll_run_results_system,
            )
                .chain(),
        );
    let button = app
        .world_mut()
        .spawn((
            RunFrontistrButton,
            ButtonInteraction::None,
            BackgroundColor::default(),
            BorderColor::default(),
        ))
        .id();
    let stop_button = app
        .world_mut()
        .spawn((
            StopFrontistrButton,
            ButtonInteraction::None,
            BackgroundColor::default(),
            BorderColor::default(),
        ))
        .id();
    wait_until(&mut app, 90, |w| {
        w.resource::<FemModelVersion>().value > 0 || w.resource::<MeshLoadStatus>().error.is_some()
    });
    {
        let mut run = app.world_mut().resource_mut::<FrontistrRunState>();
        // Some tests intentionally switch an entire project to MPI after opening.
        if requested == SolverLaunchMode::Mpi {
            run.set_launch_mode(requested);
        }
        run.register_export(output.into(), stem.into());
    }
    let world = app.world();
    let mesh_status = world.resource::<MeshLoadStatus>();
    assert!(mesh_status.error.is_none(), "{mesh_status:?}");
    (app, button, stop_button)
}

fn load_project(input: &Path, output: &Path, run: FrontistrRunState) -> (App, Entity, Entity) {
    let (app, button, stop_button) = load_workflow_project(input, output, "bar", run);
    let world = app.world();
    let mesh = &world.resource::<FemModel>().meshes[0];
    assert_eq!(mesh.elements.len(), LENGTH as usize);
    let setup = world.resource::<AnalysisSetup>();
    assert_eq!(setup.nodal_loads.len(), 4);
    assert_eq!(
        setup
            .boundary_conditions
            .iter()
            .map(|bc| bc.nodes.len())
            .sum::<usize>(),
        4
    );
    assert!(setup.output.write_res.enabled);
    (app, button, stop_button)
}

fn click(app: &mut App, button: Entity) {
    *app.world_mut().get_mut::<ButtonInteraction>(button).unwrap() = ButtonInteraction::Pressed;
    app.update();
    *app.world_mut().get_mut::<ButtonInteraction>(button).unwrap() = ButtonInteraction::None;
}

fn wait_until(app: &mut App, seconds: u64, mut finished: impl FnMut(&World) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(seconds);
    loop {
        app.update();
        if finished(app.world()) {
            return;
        }
        if Instant::now() >= deadline {
            app.world_mut()
                .resource_mut::<FrontistrRunState>()
                .request_stop();
            let stop_deadline = Instant::now() + Duration::from_secs(10);
            while app.world().resource::<FrontistrRunState>().is_running()
                && Instant::now() < stop_deadline
            {
                std::thread::sleep(Duration::from_millis(20));
                app.update();
            }
            let run = app.world().resource::<FrontistrRunState>();
            panic!(
                "Solver workflow timed out: {}\n{}",
                run.status_label(),
                run.log_label()
            );
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn solve_and_check(app: &mut App, button: Entity, force: f32, seconds: u64) -> u64 {
    *app.world_mut().resource_mut::<SidebarPage>() = SidebarPage::Solve;
    click(app, button);
    wait_until(app, seconds, |world| {
        let run = world.resource::<FrontistrRunState>();
        let status = &world.resource::<SolveResultsState>().status;
        assert!(
            run.is_running()
                || (run.completed_results().is_some() && !status.starts_with("Could not")),
            "{:?}: {}\n{status}\n{}",
            run.launch_mode,
            run.status_label(),
            run.log_label()
        );
        *world.resource::<SidebarPage>() == SidebarPage::Results
    });
    let world = app.world();
    let run = world.resource::<FrontistrRunState>();
    let launch_mode = run.launch_mode;
    assert_eq!(run.phase, SolverRunPhase::Succeeded);
    let log = std::fs::read_to_string(run.log_path.as_ref().unwrap()).unwrap();
    assert!(log.contains("FrontISTR exit code: 0"));
    assert_eq!(
        log.contains("=== Partitioning (hecmw_part1) ==="),
        launch_mode == SolverLaunchMode::Mpi
    );
    let results = world.resource::<FemResultSet>();
    let active = results.active.as_ref().unwrap();
    let steps = &results.by_mesh[0];
    assert_eq!(
        steps.iter().map(|step| step.step).collect::<Vec<_>>(),
        [0, 1]
    );
    assert_eq!(active.step_index, 1);
    assert_eq!(active.field_name, "Displacement");
    let contour = world
        .resource::<VisualizationSettings>()
        .contour
        .as_ref()
        .unwrap();
    assert_eq!(contour.step_index, 1);
    assert_eq!(contour.field_name, "Displacement");
    let Some(ResultField::NodeVector {
        values, max_mag, ..
    }) = steps[1].field_by_name("Displacement")
    else {
        panic!("Missing displacement vector");
    };
    let nodes = &world.resource::<FemModel>().meshes[0].nodes;
    assert_eq!(values.len(), nodes.len());
    for (node, value) in nodes.iter().zip(values) {
        let expected = Vec3::X * (4.0 * force * node.position.x / YOUNG_MODULUS);
        assert!(
            value.abs_diff_eq(expected, 1e-5),
            "{launch_mode:?}, node {:?}: {value:?}, expected {expected:?}",
            node.id
        );
    }
    println!(
        "{launch_mode:?}: {force} per loaded node, {} solved nodes, max displacement {max_mag:.6}",
        nodes.len()
    );
    run.completed_results().unwrap().id
}

fn check_latest_results(run: FrontistrRunState, fixture: bool) {
    let input = tempfile::tempdir().unwrap();
    write_reference_project(input.path());
    let output = tempfile::tempdir().unwrap();
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        run_round_trip(input.path(), output.path(), run, fixture);
    }));
    if let Err(panic) = result {
        if !fixture {
            let directory = output.keep();
            eprintln!(
                "Solver input and full diagnostics retained at {}",
                directory.display()
            );
        }
        std::panic::resume_unwind(panic);
    }
}

fn run_round_trip(input: &Path, output: &Path, run: FrontistrRunState, fixture: bool) {
    let old_result = output.join("bar.res.0.9");
    std::fs::write(&old_result, "old result").unwrap();
    let (mut app, button, stop_button) = load_project(input, output, run);
    let seconds = if fixture { 10 } else { 90 };
    let first_id = solve_and_check(&mut app, button, NODAL_FORCE, seconds);
    for load in &mut app.world_mut().resource_mut::<AnalysisSetup>().nodal_loads {
        load.value *= 2.0;
    }
    if fixture {
        stop_running_fixture(&mut app, button, stop_button, output);
    }
    let second_id = solve_and_check(&mut app, button, NODAL_FORCE * 2.0, seconds);
    assert_ne!(first_id, second_id);
    assert_eq!(std::fs::read_to_string(old_result).unwrap(), "old result");
}

fn stop_running_fixture(app: &mut App, run_button: Entity, stop_button: Entity, output: &Path) {
    let old_results = std::fs::read(output.join("bar.res.0.1")).unwrap();
    let gate = output.join("live-output");
    std::fs::write(&gate, "").unwrap();
    *app.world_mut().resource_mut::<SidebarPage>() = SidebarPage::Solve;
    click(app, run_button);
    wait_until(app, 10, |world| {
        let run = world.resource::<FrontistrRunState>();
        assert!(run.is_running(), "{}", run.status_label());
        run.log_lines
            .iter()
            .any(|line| line == "running-before-completion")
    });
    click(app, stop_button);
    wait_until(app, 10, |world| {
        !world.resource::<FrontistrRunState>().is_running()
    });
    let world = app.world();
    let run = world.resource::<FrontistrRunState>();
    assert_eq!(run.phase, SolverRunPhase::Stopped);
    assert!(run.completed_results().is_none());
    assert_eq!(*world.resource::<SidebarPage>(), SidebarPage::Solve);
    let results = world.resource::<FemResultSet>();
    let Some(ResultField::NodeVector { max_mag, .. }) =
        results.by_mesh[0][1].field_by_name("Displacement")
    else {
        panic!("Stop discarded the previous result");
    };
    assert!((*max_mag - 0.016).abs() < 1e-6);
    let log = std::fs::read_to_string(run.log_path.as_ref().unwrap()).unwrap();
    assert!(log.contains("=== Run stopped by user ==="));
    assert_eq!(
        std::fs::read(output.join("bar.res.0.1")).unwrap(),
        old_results
    );
    std::fs::remove_file(gate).unwrap();
}

fn fixture_run(directory: &Path) -> FrontistrRunState {
    let executable = directory.join(if cfg!(windows) {
        "bar-solver.exe"
    } else {
        "bar-solver"
    });
    std::fs::copy(crate::solver_process::subprocess_fixture(), &executable).unwrap();
    FrontistrRunState {
        executable,
        launch_mode: SolverLaunchMode::Direct,
        runtime_environment: RuntimeEnvironment::Inherited,
        ..default()
    }
}

#[test]
fn subprocess_workflow_preserves_results_on_stop_and_loads_the_retry() {
    let directory = tempfile::tempdir().unwrap();
    check_latest_results(fixture_run(directory.path()), true);
}

#[test]
fn subprocess_workflow_loads_a_custom_result_header_from_the_imported_project() {
    let input = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();
    write_reference_project(input.path());
    let control = input.path().join("hecmw_ctrl.dat");
    let source = std::fs::read_to_string(&control).unwrap();
    std::fs::write(
        &control,
        source.replace(" bar.res\n", " custom/bar-solver.out\n")
            .replace(" bar_vis\n", " plots/bar-preview\n"),
    ).unwrap();
    std::fs::write(output.path().join("bar.res.0.99"), "unrelated").unwrap();
    let run = fixture_run(output.path());
    let (mut app, button, _) = load_project(input.path(), output.path(), run);
    solve_and_check(&mut app, button, NODAL_FORCE, 10);
    assert!(output.path().join("custom/bar-solver.out.0.1").is_file());
    let opening = app.world().resource::<crate::result_open::ResultOpenState>();
    assert_eq!(
        opening.displayed.as_ref().unwrap().label(1).unwrap(),
        "RES: bar-solver.out.0.1\nMSH: bar.msh"
    );
    assert!(output.path().join("plots").is_dir());
    let exported = hecmw::load_hecmw_ctrl(output.path().join("hecmw_ctrl.dat")).unwrap();
    assert_eq!(exported.settings.visual_header.as_deref(), Some("plots/bar-preview"));
}

fn installed_run(launch_mode: SolverLaunchMode) -> FrontistrRunState {
    FrontistrRunState::from_preferences(&SolverPreferences {
        executable: std::env::var_os("FRONTISTR_EXECUTABLE")
            .map_or_else(|| "fistr1".into(), PathBuf::from),
        partitioner: std::env::var_os("FRONTISTR_PARTITIONER").map(PathBuf::from),
        mpi_launcher: std::env::var_os("FRONTISTR_MPI_LAUNCHER").map(PathBuf::from),
        launch_mode,
        mpi_ranks: 2,
        ..default()
    })
}

#[test]
#[ignore = "Requires installed FrontISTR"]
fn installed_frontistr_workflow_direct() {
    check_latest_results(installed_run(SolverLaunchMode::Direct), false);
}

#[test]
#[ignore = "Requires installed FrontISTR, a matching MPI launcher and hecmw_part1"]
fn installed_frontistr_named_output_groups_round_trip() {
    use fem_core::{FemNodeSet, OutputCard};
    use std::collections::BTreeSet;

    const STEM: &str = "named_groups";
    const RES: &str = "!OUTPUT_RES, GROUP=BASE_BAR_CLAMP, ACTION=SUM";
    const VIS: &str = "!OUTPUT_VIS, GROUP=UPPER_BAR_TIP";

    let (mut base, mut setup) = reference_bar(0);
    let (mut upper, upper_setup) = reference_bar(1);
    base.node_sets.push(FemNodeSet {
        name: "CLAMP".into(),
        nodes: (1..=4).map(NodeId).collect(),
    });
    upper.node_sets.push(FemNodeSet {
        name: "TIP".into(),
        nodes: (17..=20).map(NodeId).collect(),
    });
    let mut model = FemModel::single_mesh("Base bar", base);
    model.add_mesh("Upper bar", upper);
    assert!(model.translate_part(1, 3.0 * Vec3::Y));

    setup.sections.extend(upper_setup.sections);
    setup
        .boundary_conditions
        .extend(upper_setup.boundary_conditions);
    setup.nodal_loads.extend(upper_setup.nodal_loads);
    setup.output.write_vis.enabled = true;
    setup.output.res.cards.push(OutputCard {
        header: "!OUTPUT_RES, GROUP=CLAMP, ACTION=SUM".into(),
        lines: vec!["DISP, ON".into(), "REACTION, ON".into()],
    });
    setup.output.vis.cards.push(OutputCard {
        header: "!OUTPUT_VIS, GROUP=TIP".into(),
        lines: vec!["DISP, ON".into()],
    });

    let check_export = |directory: &Path| {
        let mesh = hecmw::load_mesh_project(directory.join(format!("{STEM}.msh"))).unwrap();
        let cnt_path = directory.join(format!("{STEM}.cnt"));
        let text = std::fs::read_to_string(&cnt_path).unwrap();
        assert!(!text.lines().any(|line| {
            line.starts_with("!WRITE")
                && line.split(',').any(|parameter| parameter.trim() == "UTABLE")
        }));
        let cnt = hecmw::load_cnt_file(cnt_path, &mesh.mesh, 0).unwrap();
        assert!(mesh.import_issues.is_empty(), "{:?}", mesh.import_issues);
        assert!(cnt.import_issues.is_empty(), "{:?}", cnt.import_issues);
        assert_eq!((mesh.mesh.nodes.len(), mesh.mesh.elements.len()), (40, 8));
        assert!(cnt.output.res.cards.iter().any(|card| {
            card.header == RES && card.lines.iter().any(|line| line == "REACTION, ON")
        }));
        assert!(cnt.output.vis.cards.iter().any(|card| card.header == VIS));
        for (name, expected) in [("BASE_BAR_CLAMP", 1..=4), ("UPPER_BAR_TIP", 38..=41)] {
            let group = mesh
                .mesh
                .node_sets
                .iter()
                .find(|group| group.name == name)
                .unwrap();
            assert_eq!(group.nodes, expected.map(NodeId).collect::<Vec<_>>());
        }
    };

    let input = tempfile::tempdir().unwrap();
    let summary = hecmw::write_frontistr_project(input.path(), STEM, &model, &setup).unwrap();
    assert_eq!(summary.part_count, 2);
    check_export(input.path());
    println!("Assembly export: {RES} -> nodes 1–4; {VIS} -> nodes 38–41");

    for mode in [SolverLaunchMode::Direct, SolverLaunchMode::Mpi] {
        let output = tempfile::tempdir().unwrap();
        let (mut app, button, _) =
            load_workflow_project(input.path(), output.path(), STEM, installed_run(mode));
        solve_and_check(&mut app, button, NODAL_FORCE, 90);
        check_export(output.path());
        assert!(std::fs::read_dir(output.path()).unwrap().all(|entry| {
            !entry.unwrap().file_name().to_string_lossy().starts_with("utable.")
        }));

        let pvtu = output.path().join(format!("{STEM}_vis_psf.0001.pvtu"));
        let visual = hecmw::vtk_scene::load_scene(&pvtu).unwrap();
        let mut points = BTreeSet::new();
        for (mesh, steps) in visual.model.meshes.iter().zip(&visual.steps) {
            let last = steps.last().unwrap();
            assert_eq!(last.step, 1);
            let Some(ResultField::NodeVector { values, .. }) = last.field_by_name("Displacement")
            else {
                panic!("{mode:?}: PVTU is missing nodal displacements");
            };
            assert_eq!(values.len(), mesh.nodes.len());
            for (node, value) in mesh.nodes.iter().zip(values) {
                let expected = Vec3::X * (4.0 * NODAL_FORCE * node.position.x / YOUNG_MODULUS);
                assert!(
                    value.abs_diff_eq(expected, 1e-5),
                    "{mode:?}: {node:?}, {value:?}"
                );
                points.insert(node.position.to_array().map(f32::to_bits));
            }
        }
        assert_eq!(points.len(), 40);
        println!(
            "{mode:?}: both named GROUP references retained, {} points reloaded from PVTU",
            points.len()
        );
    }
}

#[test]
#[ignore = "Requires FrontISTR 6.0 with ML and LAPACK"]
fn installed_frontistr_advanced_solver_option_rows() {
    use fem_core::{LinearSolverMethod, SolverOptionKind};

    let input = tempfile::tempdir().unwrap();
    write_reference_project(input.path());
    for (method, preconditioner, kind) in [
        (LinearSolverMethod::Cg, 5, SolverOptionKind::MlAmg),
        (LinearSolverMethod::Cg, 22, SolverOptionKind::SaAmg),
        (LinearSolverMethod::DirectMf, 1, SolverOptionKind::DirectMf),
    ] {
        let output = tempfile::tempdir().unwrap();
        let run = installed_run(SolverLaunchMode::Direct);
        let (mut app, button, _) = load_project(input.path(), output.path(), run);
        let expected = {
            let mut setup = app.world_mut().resource_mut::<AnalysisSetup>();
            let solver = &mut setup.solver;
            solver.solver_method = method;
            solver.preconditioner = preconditioner;
            solver.preconditioner_log_level = Some(1);
            let options = solver.options_mut(kind);
            match kind {
                SolverOptionKind::MlAmg => {
                    options.integers[0] = Some(1);
                    options.integers[2] = Some(1);
                    options.integers[5] = Some(2);
                }
                SolverOptionKind::SaAmg => {
                    options.integers[0] = Some(2);
                    options.integers[3] = Some(8);
                    options.integers[5] = Some(2);
                    options.reals[0] = Some(0.0);
                    options.reals[2] = Some(1.1);
                }
                SolverOptionKind::DirectMf => {
                    options.integers[0] = Some(1);
                    options.integers[2] = Some(0);
                    options.integers[3] = Some(2);
                    options.integers[4] = Some(64);
                    options.reals[2] = Some(0.01);
                }
            }
            options.clone()
        };

        println!("FrontISTR 6.0 with {kind:?}");
        solve_and_check(&mut app, button, NODAL_FORCE, 60);
        let model = app.world().resource::<FemModel>();
        let reloaded =
            hecmw::load_cnt_file(output.path().join("bar.cnt"), &model.meshes[0], 0).unwrap();
        assert!(reloaded.import_issues.is_empty(), "{:?}", reloaded.import_issues);
        let solver = reloaded.solver.unwrap();
        assert_eq!(solver.solver_method, method);
        assert_eq!(solver.active_option_kind(), Some(kind));
        assert_eq!(solver.options(kind), &expected);
        assert_eq!(solver.preconditioner_log_level, Some(1));
    }
}

#[test]
#[ignore = "Requires installed FrontISTR"]
fn installed_frontistr_bicgstab_scaling() {
    let input = tempfile::tempdir().unwrap();
    write_reference_project(input.path());
    for (enabled, expected) in [(false, "NO"), (true, "YES")] {
        let output = tempfile::tempdir().unwrap();
        let run = installed_run(SolverLaunchMode::Direct);
        let (mut app, button, _) = load_project(input.path(), output.path(), run);
        {
            let mut setup = app.world_mut().resource_mut::<AnalysisSetup>();
            setup.solver.solver_method = fem_core::LinearSolverMethod::BiCgStab;
            setup.solver.matrix_scaling = Some(enabled);
        }
        println!("BiCGSTAB with SCALING={expected}");
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            solve_and_check(&mut app, button, NODAL_FORCE, 90);
        }));
        if let Err(panic) = result {
            eprintln!("Solver input and diagnostics retained at {}", output.keep().display());
            std::panic::resume_unwind(panic);
        }
        let cnt = std::fs::read_to_string(output.path().join("bar.cnt")).unwrap();
        assert!(cnt.contains("METHOD=BiCGSTAB"));
        assert!(cnt.contains(&format!("SCALING={expected}")));
    }
}

fn check_matrix_dump_workflow(run: FrontistrRunState, native: bool) {
    let input = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();
    write_reference_project(input.path());
    let (mut app, button, _) = load_project(input.path(), output.path(), run);
    let seconds = if native { 90 } else { 10 };
    {
        let mut setup = app.world_mut().resource_mut::<AnalysisSetup>();
        setup.solver.matrix_dump_format = fem_core::MatrixDumpFormat::MatrixMarket;
        setup.solver.exit_after_matrix_dump = true;
    }

    click(&mut app, button);
    wait_until(&mut app, seconds, |world| {
        !world.resource::<FrontistrRunState>().is_running()
    });
    let run = app.world().resource::<FrontistrRunState>();
    assert_eq!(
        run.phase,
        SolverRunPhase::Succeeded,
        "{}\n{}",
        run.status_label(),
        run.log_label()
    );
    assert!(
        run.message
            .contains("Check the run folder for matrix dumps")
    );
    assert!(run.completed_results().is_none());
    assert!(app.world().resource::<FemResultSet>().active.is_none());
    assert_eq!(*app.world().resource::<SidebarPage>(), SidebarPage::Solve);
    if native {
        let matrix = std::fs::read_to_string(output.path().join("dump_matrix_1_0.mm")).unwrap();
        assert!(matrix.starts_with("%%MatrixMarket"));
        assert!(output.path().join("dump_matrix_1_0.rhs").is_file());
    } else {
        // The test solver deliberately writes results to exercise suppression.
        // Remove them before retrying so the test does not depend on timestamps.
        for step in 0..=1 {
            std::fs::remove_file(output.path().join(format!("bar.res.0.{step}"))).unwrap();
        }
    }

    app.world_mut()
        .resource_mut::<AnalysisSetup>()
        .solver
        .exit_after_matrix_dump = false;
    solve_and_check(&mut app, button, NODAL_FORCE, seconds);
    if native {
        assert!(output.path().join("dump_matrix_1_0.sol").is_file());
    }
}

#[test]
fn matrix_dump_only_skips_result_loading_and_continue_restores_it() {
    let directory = tempfile::tempdir().unwrap();
    check_matrix_dump_workflow(fixture_run(directory.path()), false);
}

#[test]
#[ignore = "Requires installed FrontISTR"]
fn installed_frontistr_matrix_dump_then_normal_result_load() {
    check_matrix_dump_workflow(installed_run(SolverLaunchMode::Direct), true);
}

#[test]
#[ignore = "Requires installed FrontISTR, a matching MPI launcher and hecmw_part1"]
fn installed_frontistr_workflow_mpi() {
    check_latest_results(installed_run(SolverLaunchMode::Mpi), false);
}

#[test]
#[ignore = "Requires the FrontISTR mixed shell/solid tutorial and an installed solver"]
fn installed_frontistr_mixed_shell_solid_round_trip() {
    let tutorial = std::env::var_os("BEVYISTR_TUTORIAL_DIR")
        .map(PathBuf::from)
        .expect("Set BEVYISTR_TUTORIAL_DIR to the FrontISTR tutorial directory")
        .join("20_shell_solid_mix");

    for (variant, mesh_name, element_count) in
        [(761, "mix_model.msh", 4), (781, "mix_model_781.msh", 3)]
    {
        let input = tempfile::tempdir().unwrap();
        let output = tempfile::tempdir().unwrap();
        let stem = format!("mix_model_{variant}");
        let cnt_name = format!("{stem}.cnt");
        for (source, target) in [
            (format!("hecmw_ctrl_{variant}.dat"), "hecmw_ctrl.dat"),
            (mesh_name.into(), mesh_name),
            (cnt_name.clone(), cnt_name.as_str()),
        ] {
            std::fs::copy(tutorial.join(source), input.path().join(target)).unwrap();
        }
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let mut settings = installed_run(SolverLaunchMode::Direct);
            settings.openmp_threads = 1;
            let (mut app, button, _) =
                load_workflow_project(input.path(), output.path(), &stem, settings);
            let setup = app.world().resource::<AnalysisSetup>();
            let mesh = &app.world().resource::<FemModel>().meshes[0];
            assert_eq!(mesh.elements.len(), element_count);
            assert_eq!(mesh.nodes.len(), 16);
            let node_ids: Vec<_> = mesh.nodes.iter().map(|node| node.id).collect();
            let sections = setup.sections.clone();

            // Run the copied original files before exercising bevyistr's export.
            let mut baseline = installed_run(SolverLaunchMode::Direct);
            baseline.openmp_threads = 1;
            baseline.register_export(input.path().into(), stem.clone());
            baseline.control_settings = setup.frontistr_control.clone();
            baseline.start(0, setup).unwrap();
            let mut original = App::new();
            original
                .insert_resource(baseline)
                .add_systems(Update, poll_frontistr_process_system);
            wait_until(&mut original, 60, |world| {
                !world.resource::<FrontistrRunState>().is_running()
            });
            let original_run = original.world().resource::<FrontistrRunState>();
            assert_eq!(
                original_run.phase,
                SolverRunPhase::Succeeded,
                "{}\n{}",
                original_run.status_label(),
                original_run.log_label()
            );
            let reference =
                hecmw::load_result_file(input.path().join(format!("{stem}.res.0.1")), &node_ids)
                    .unwrap();

            click(&mut app, button);
            wait_until(&mut app, 60, |world| {
                let run = world.resource::<FrontistrRunState>();
                let status = &world.resource::<SolveResultsState>().status;
                assert!(
                    run.is_running()
                        || (run.completed_results().is_some() && !status.starts_with("Could not")),
                    "{variant}: {}\n{status}\n{}",
                    run.status_label(),
                    run.log_label()
                );
                *world.resource::<SidebarPage>() == SidebarPage::Results
            });
            let run = app.world().resource::<FrontistrRunState>();
            assert_eq!(run.phase, SolverRunPhase::Succeeded);
            let results = app.world().resource::<FemResultSet>();
            let steps = &results.by_mesh[0];
            assert_eq!(
                steps.iter().map(|step| step.step).collect::<Vec<_>>(),
                [0, 1]
            );
            assert_eq!(results.active.as_ref().unwrap().step_index, 1);
            let pvtu = output.path().join(format!("{stem}_vis_psf.0001.pvtu"));
            let visual = hecmw::vtk_scene::load_scene(&pvtu).unwrap();
            let exported_cnt = std::fs::read_to_string(output.path().join(&cnt_name)).unwrap();
            assert!(exported_cnt.contains("!output_type=BIN_VTK"));
            let last = steps.last().unwrap();

            let exported =
                hecmw::load_mesh_project(output.path().join(format!("{stem}.msh"))).unwrap();
            let imported_mesh = &app.world().resource::<FemModel>().meshes[0];
            assert_eq!(exported.mesh.elements, imported_mesh.elements);
            assert_eq!(exported.mesh.node_sets, imported_mesh.node_sets);
            assert_eq!(exported.mesh.element_sets, imported_mesh.element_sets);
            assert_eq!(exported.sections, sections);
            assert!(
                exported.import_issues.is_empty(),
                "{:?}",
                exported.import_issues
            );

            let displacement =
                |step: &fem_core::StepResult| match step.field_by_name("Displacement") {
                    Some(ResultField::NodeVector { values, .. }) => values.clone(),
                    _ => panic!("missing nodal displacements"),
                };
            assert_eq!(visual.model.meshes.len(), 1);
            assert_eq!(visual.model.meshes[0].nodes.len(), node_ids.len());
            assert_eq!(visual.model.meshes[0].elements.len(), element_count);
            let visual_steps = &visual.steps[0];
            assert_eq!(
                visual_steps
                    .iter()
                    .map(|step| step.step)
                    .collect::<Vec<_>>(),
                [0, 1]
            );
            assert_eq!(visual_steps[1].time, last.time);
            let matched_vtu = hecmw::vtu::load_vtu_for_mesh(&pvtu, imported_mesh).unwrap();
            let visual_values = displacement(&visual_steps[1]);
            assert_eq!(displacement(&matched_vtu), visual_values);
            let (expected, actual) = (displacement(&reference), displacement(last));
            assert_eq!(expected.len(), node_ids.len());
            assert_eq!(actual.len(), node_ids.len());
            assert_eq!(visual_values.len(), node_ids.len());
            let mut max_visual_difference = 0.0_f32;
            for (actual, visual) in actual.iter().zip(visual_values) {
                let error = actual.distance(visual);
                assert!(
                    error <= 1.0e-7 + actual.length() * 1.0e-5,
                    "PVTU/RES: {error}"
                );
                max_visual_difference = max_visual_difference.max(error);
            }
            println!(
                "{variant} BIN_VTK / RES max displacement difference {max_visual_difference:.9e}"
            );
            let mut max_displacement = 0.0_f32;
            let mut max_difference = 0.0_f32;
            for ((node, expected), actual) in node_ids.iter().zip(expected).zip(actual) {
                assert!(expected.is_finite() && actual.is_finite(), "node {node:?}");
                let error = expected.distance(actual);
                assert!(
                    error <= 1.0e-7 + expected.length() * 1.0e-5,
                    "node {node:?}: {error}"
                );
                max_displacement = max_displacement.max(actual.length());
                max_difference = max_difference.max(error);
            }
            assert!(max_displacement > 0.0);
            println!(
                "{variant}: {element_count} elements, {} nodes, max displacement {max_displacement:.9e}, max difference {max_difference:.9e}",
                node_ids.len()
            );
        }));
        if let Err(panic) = result {
            eprintln!(
                "{variant} original input/results: {}\n{variant} re-export input/results: {}",
                input.keep().display(),
                output.keep().display()
            );
            std::panic::resume_unwind(panic);
        }
    }
}

#[test]
#[ignore = "Requires the FrontISTR cavity tutorial, installed solver, partitioner and matching MPI launcher"]
fn installed_frontistr_cavity_flow_mpi() {
    check_parallel_tutorial("18_cavity_flow", "cavityflow", 8, 21600);
}

#[test]
#[ignore = "Requires the FrontISTR parallel hinge tutorial and installed MPI tools"]
fn installed_frontistr_hinge_mpi() {
    check_parallel_tutorial("02_elastic_hinge_parallel", "hinge", 4, 600);
}

fn check_parallel_tutorial(case: &str, stem: &str, ranks: u16, timeout: u64) {
    let tutorial = std::env::var_os("BEVYISTR_TUTORIAL_DIR")
        .map(PathBuf::from)
        .expect("Set BEVYISTR_TUTORIAL_DIR to the FrontISTR tutorial directory");
    let input = tutorial.join(case);
    let keep = std::env::var_os("BEVYISTR_TUTORIAL_OUTPUT");
    let output = match &keep {
        Some(root) => tempfile::Builder::new()
            .prefix(case)
            .tempdir_in(root)
            .unwrap(),
        None => tempfile::tempdir().unwrap(),
    };
    println!("Output: {}", output.path().display());
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let (mut app, button, _) = load_workflow_project(
            &input,
            output.path(),
            stem,
            installed_run(SolverLaunchMode::Direct),
        );
        let run = app.world().resource::<FrontistrRunState>();
        assert_eq!(run.launch_mode, SolverLaunchMode::Mpi);
        assert_eq!(run.mpi_ranks, ranks);
        assert_eq!(
            app.world()
                .resource::<AnalysisSetup>()
                .frontistr_partition
                .as_ref()
                .unwrap()
                .domains
                .get(),
            ranks
        );
        click(&mut app, button);
        wait_until(&mut app, timeout, |world| {
            let run = world.resource::<FrontistrRunState>();
            let state = &world.resource::<SolveResultsState>().status;
            assert!(
                run.is_running()
                    || (run.completed_results().is_some() && !state.starts_with("Could not")),
                "{}\n{state}\n{}",
                run.status_label(),
                run.log_label()
            );
            *world.resource::<SidebarPage>() == SidebarPage::Results
        });
        let results = app.world().resource::<FemResultSet>();
        let frames = &results.by_mesh[0];
        assert_eq!(
            app.world().resource::<FrontistrRunState>().phase,
            SolverRunPhase::Succeeded
        );
        if stem == "hinge" {
            assert_eq!(frames.len(), 2);
            assert_eq!((frames[1].step, frames[1].time), (1, 1.0));
            let Some(ResultField::NodeVector {
                values, max_mag, ..
            }) = frames[1].field_by_name("Displacement")
            else {
                panic!("No displacement");
            };
            assert_eq!(values.len(), 84056);
            assert!(values.iter().all(|v| v.is_finite()));
            assert!((*max_mag - 0.039515566).abs() < 1e-6);
            println!("Hinge: {} frames, max displacement {max_mag}", frames.len());
            return;
        }
        assert_eq!(frames.len(), 101);
        for (index, frame) in frames.iter().enumerate() {
            assert_eq!(frame.step, index as u32 * 100);
            assert!(frame.field_by_name("VELOCITY").is_some());
            assert!(frame.field_by_name("PRESSURE").is_some());
        }
        let last = frames.last().unwrap();
        assert_eq!((last.step, last.time), (10000, 100000.0));
        assert!(matches!(
            last.field_by_name("VELOCITY"),
            Some(ResultField::NodeVector { .. })
        ));
        assert!(last.field_by_name("PRESSURE").is_some());
        println!(
            "Cavity flow: {} frames with velocity and pressure",
            frames.len()
        );
    }));
    if let Err(panic) = result {
        eprintln!(
            "{case} inputs and logs retained at {}",
            output.keep().display()
        );
        std::panic::resume_unwind(panic);
    }
    if keep.is_some() {
        println!("Results saved at {}", output.keep().display());
    }
}

#[test]
#[ignore = "Requires Gmsh on PATH"]
fn step_model_preserves_analysis_groups_in_mesh_and_solver_inputs() {
    use crate::{
        assembly::AssemblyEditorState,
        project_io::{SaveStepMeshControls, StepMeshSettings, save_step_mesh_button_system},
        step_import::{StepImportAction, step_action_buttons},
        step_preview_view::{
            StepContactHighlight, draw_step_preview, update_step_contact_highlight,
        },
    };
    use bevy::camera::visibility::RenderLayers;
    use camera::OrbitCamera;
    use fem_core::{ContactPair, ContactType, MainViewportCamera, SurfaceSetRef};

    let input = tempfile::tempdir().unwrap();
    write_step_box(input.path());

    bevy::tasks::IoTaskPool::get_or_init(bevy::tasks::TaskPool::new);
    let mut request = MeshLoadRequest::default();
    request.request(input.path().join("box.step"));
    let old_path = input.path().join("old.msh");
    let original = FemModel::single_mesh("old.msh", FemMesh::new(vec![], vec![]));
    let mut status = MeshLoadStatus::default();
    status.loaded(old_path.clone());
    let mut run = FrontistrRunState::default();
    run.register_export(input.path().into(), "old".into());

    let mut pending_cnt = PendingCntLoad::default();
    pending_cnt.request(input.path().join("superseded.cnt"), 0, 0);
    let mut app = App::new();
    app.insert_resource(request)
        .insert_resource(pending_cnt)
        .insert_resource(original)
        .insert_resource(status)
        .insert_resource(run)
        .init_resource::<StepImport>()
        .init_resource::<StepMeshSettings>()
        .init_resource::<FemModelVersion>()
        .init_resource::<CameraFitRequest>()
        .init_resource::<AnalysisSetup>()
        .init_resource::<AssemblyEditorState>()
        .init_resource::<SidebarPage>()
        .init_resource::<Assets<Mesh>>()
        .init_resource::<Assets<StandardMaterial>>()
        .add_systems(
            Update,
            (
                step_action_buttons,
                mesh_load_system,
                draw_step_preview,
                update_step_contact_highlight,
                save_step_mesh_button_system,
            )
                .chain(),
        );
    app.world_mut()
        .resource_mut::<AnalysisSetup>()
        .materials
        .push(FemMaterial {
            name: "OLD".into(),
            young_modulus: Some(1000.0),
            poisson_ratio: Some(0.25),
            density: None,
            ..Default::default()
        });
    let initial_view = Transform::from_xyz(4.0, 10.0, 20.0);
    let original_layers = RenderLayers::layer(0);
    let camera = app
        .world_mut()
        .spawn((
            MainViewportCamera,
            initial_view,
            original_layers.clone(),
            OrbitCamera {
                focus: Vec3::ZERO,
                target_focus: Vec3::ZERO,
                radius: 10.0,
                min_radius: 1.0,
                max_radius: 100.0,
            },
        ))
        .id();
    let accept = app
        .world_mut()
        .spawn((StepImportAction::Accept, ButtonInteraction::None))
        .id();
    let retry = app
        .world_mut()
        .spawn((StepImportAction::Regenerate, ButtonInteraction::None))
        .id();
    let discard = app
        .world_mut()
        .spawn((StepImportAction::Discard, ButtonInteraction::None))
        .id();
    let save_controls = app
        .world_mut()
        .spawn((
            SaveStepMeshControls,
            Node {
                display: Display::None,
                ..default()
            },
        ))
        .id();
    app.update();
    assert!(app.world().resource::<StepImport>().is_meshing());
    assert!(app.world().resource::<PendingCntLoad>().path.is_none());
    wait_until(&mut app, 30, |world| {
        world.resource::<StepImport>().preview().is_some()
    });
    let world = app.world();
    assert_eq!(world.resource::<FemModel>().parts[0].name, "old.msh");
    assert_eq!(world.resource::<AnalysisSetup>().materials[0].name, "OLD");
    assert_eq!(
        world.resource::<MeshLoadStatus>().last_path.as_deref(),
        Some(old_path.as_path())
    );
    assert_eq!(
        world
            .resource::<FrontistrRunState>()
            .project()
            .unwrap()
            .stem,
        "old"
    );
    assert_eq!(world.resource::<FemModelVersion>().value, 0);
    assert_ne!(world.get::<RenderLayers>(camera), Some(&original_layers));

    // WGPU rejects a nonzero depth bias on the preview's line pipeline.
    let world = app.world_mut();
    let mut visuals = world.query_filtered::<
        (&Mesh3d, &MeshMaterial3d<StandardMaterial>),
        With<crate::step_preview_view::StepPreviewVisual>,
    >();
    let meshes = world.resource::<Assets<Mesh>>();
    let materials = world.resource::<Assets<StandardMaterial>>();
    let mut visible_edge_meshes = 0;
    for (mesh, material) in visuals.iter(world) {
        if meshes.get(&mesh.0).unwrap().primitive_topology()
            == bevy::mesh::PrimitiveTopology::LineList
        {
            visible_edge_meshes += 1;
            assert_eq!(materials.get(&material.0).unwrap().depth_bias, 0.0);
        }
    }
    assert_eq!(visible_edge_meshes, 1);

    click(&mut app, discard);
    assert!(app.world().resource::<StepImport>().preview().is_none());
    assert_eq!(
        app.world().get::<RenderLayers>(camera),
        Some(&original_layers)
    );
    assert_eq!(app.world().get::<Transform>(camera), Some(&initial_view));

    app.world_mut()
        .resource_mut::<MeshLoadRequest>()
        .request(input.path().join("box.step"));
    wait_until(&mut app, 30, |world| {
        world.resource::<StepImport>().preview().is_some()
    });
    app.world_mut()
        .resource_mut::<StepMeshSettings>()
        .options
        .max_size_mm = Some(4.0);
    click(&mut app, accept);
    assert_eq!(app.world().resource::<FemModelVersion>().value, 0);
    click(&mut app, retry);
    wait_until(&mut app, 30, |world| {
        world.resource::<StepImport>().preview().is_some()
    });

    let mark_contact_face = |app: &mut App| {
        app.world_mut()
            .resource_mut::<StepImport>()
            .toggle_contact_face(Vec3::new(-1.0, 5.0, 3.0), Vec3::X);
        app.update();
    };
    mark_contact_face(&mut app);
    assert!(
        app.world()
            .resource::<StepImport>()
            .contact_highlight_revision()
            .is_some()
    );
    mark_contact_face(&mut app);
    assert!(
        app.world()
            .resource::<StepImport>()
            .contact_highlight_revision()
            .is_none()
    );
    mark_contact_face(&mut app);
    let world = app.world_mut();
    let mut highlights = world.query_filtered::<&Mesh3d, With<StepContactHighlight>>();
    let highlight = highlights.single(world).unwrap();
    let mesh = world.resource::<Assets<Mesh>>().get(&highlight.0).unwrap();
    assert_eq!(
        mesh.primitive_topology(),
        bevy::mesh::PrimitiveTopology::TriangleList
    );
    click(&mut app, accept);
    assert_eq!(app.world().resource::<FemModelVersion>().value, 0);

    let step_path = input.path().join("box.step");
    let source_bytes = std::fs::read(&step_path).unwrap();
    std::fs::write(&step_path, "changed after initial preview").unwrap();
    click(&mut app, retry);
    assert!(app.world().resource::<StepImport>().is_meshing());
    wait_until(&mut app, 30, |world| {
        world.resource::<StepImport>().preview().is_some()
    });
    std::fs::write(&step_path, source_bytes).unwrap();
    assert!(
        app.world()
            .resource::<StepImport>()
            .contact_highlight_revision()
            .is_some()
    );
    click(&mut app, accept);
    assert!(app.world().resource::<StepImport>().preview().is_none());
    assert_eq!(highlights.iter(app.world()).count(), 0);
    assert_eq!(app.world().resource::<FemModelVersion>().value, 1);
    assert!(app.world().resource::<AnalysisSetup>().materials.is_empty());
    assert_eq!(
        app.world().get::<RenderLayers>(camera),
        Some(&original_layers)
    );
    let world = app.world();
    assert_eq!(
        world.get::<Node>(save_controls).unwrap().display,
        Display::Flex
    );
    let model = world.resource::<FemModel>();
    assert_eq!(model.parts[0].name, "box.step");
    assert!(
        world
            .resource::<MeshLoadStatus>()
            .message
            .contains("20.000000")
    );
    let mesh = &model.meshes[0];
    let group_at_end = |x: f32| {
        mesh.node_sets
            .iter()
            .find(|group| {
                group
                    .nodes
                    .iter()
                    .all(|node| (mesh.node_position(*node).unwrap().x - x).abs() < 1.0e-5_f32)
            })
            .unwrap()
    };
    let fixed = group_at_end(0.0_f32);
    let loaded = group_at_end(20.0_f32);
    assert_ne!(fixed.name, loaded.name);
    assert_eq!(mesh.node_sets.len(), 6);
    let mesh_path = input.path().join("geometry.msh");
    assert_eq!(
        hecmw::write_msh_geometry_file(&mesh_path, mesh).unwrap(),
        (mesh.nodes.len(), mesh.elements.len())
    );
    let geometry = hecmw::load_mesh_project(&mesh_path).unwrap();
    assert_eq!(geometry.mesh.node_sets, mesh.node_sets);
    assert_eq!(geometry.mesh.surface_sets, mesh.surface_sets);
    assert_eq!(geometry.mesh.element_sets, mesh.element_sets);
    assert_eq!(geometry.mesh.elements, mesh.elements);
    assert!(geometry.materials.is_empty());
    assert!(geometry.sections.is_empty());

    let mut setup = AnalysisSetup::default();
    setup.materials.push(FemMaterial {
        name: "STEEL".into(),
        young_modulus: Some(210_000.0),
        poisson_ratio: Some(0.3),
        density: None,
        ..Default::default()
    });
    setup.sections.push(Section {
        name: "Solid".into(),
        mesh_index: 0,
        material_name: "STEEL".into(),
        element_set_name: Some("STEP_SOLID".into()),
        kind: SectionKind::Solid,
    });
    setup.boundary_conditions.push(BoundaryCondition {
        group_id: 1,
        name: "Fixed end".into(),
        mesh_index: 0,
        nodes: fixed.nodes.clone(),
        ngrp_name: Some(fixed.name.clone()),
        amplitude: None,
        rotation_center: None,
        dof_start: 1,
        dof_end: 3,
        value: 0.0,
    });
    setup
        .nodal_loads
        .extend(loaded.nodes.iter().map(|&node| NodalLoad {
            group_id: 1,
            name: "Axial force".into(),
            mesh_index: 0,
            node,
            ngrp_name: Some(loaded.name.clone()),
            amplitude: None,
            rotation_center: None,
            dof: 1,
            value: NODAL_FORCE,
        }));

    for launch_mode in [SolverLaunchMode::Direct, SolverLaunchMode::Mpi] {
        let output = tempfile::tempdir().unwrap();
        let mut run = FrontistrRunState {
            launch_mode,
            mpi_ranks: 2,
            ..default()
        };
        assert!(
            run.prepare_inputs(model, &setup, "box", |_| Some(output.path().into()))
                .unwrap()
        );
        let control = output.path().join("hecmw_ctrl.dat");
        let references = hecmw::load_hecmw_ctrl(&control).unwrap();
        assert!(
            references.import_issues.is_empty(),
            "{:?}",
            references.import_issues
        );
        let parallel = launch_mode == SolverLaunchMode::Mpi;
        assert_eq!(references.distributed_mesh_path.is_some(), parallel);
        assert_eq!(
            output.path().join("hecmw_part_ctrl.dat").is_file(),
            parallel
        );
        let (mesh_path, cnt_path) = hecmw::resolve_paths(&control, &references);
        let project = hecmw::load_mesh_project(mesh_path.unwrap()).unwrap();
        assert_eq!(project.mesh.elements, mesh.elements);
        assert_eq!(project.mesh.node_sets, mesh.node_sets);
        assert_eq!(project.mesh.surface_sets, mesh.surface_sets);
        assert_eq!(project.mesh.element_sets, mesh.element_sets);
        assert_eq!(project.materials.len(), 1);
        assert_eq!(project.materials[0].name, "STEEL");
        assert_eq!(
            project.sections[0].element_set_name.as_deref(),
            Some("STEP_SOLID")
        );
        let cnt = hecmw::load_cnt_file(cnt_path.unwrap(), &project.mesh, 0).unwrap();
        assert!(cnt.import_issues.is_empty(), "{:?}", cnt.import_issues);
        assert_eq!(cnt.boundary_conditions[0].nodes, fixed.nodes);
        assert_eq!(
            cnt.nodal_loads
                .iter()
                .map(|load| load.node)
                .collect::<Vec<_>>(),
            loaded.nodes
        );
        assert!(cnt.nodal_loads.iter().all(|load| load.value == NODAL_FORCE));
    }

    let mate_path = input.path().join("mate.step");
    std::fs::copy(&step_path, &mate_path).unwrap();
    app.world_mut()
        .resource_mut::<MeshLoadRequest>()
        .request_import(mate_path);
    wait_until(&mut app, 30, |world| {
        world.resource::<StepImport>().preview().is_some()
    });
    assert_eq!(app.world().resource::<FemModel>().parts.len(), 1);
    click(&mut app, accept);
    assert_eq!(app.world().resource::<FemModel>().parts.len(), 2);

    let mut model = app.world_mut().resource_mut::<FemModel>();
    let surface_at = |mesh_index, x: f32| {
        let mesh: &FemMesh = &model.meshes[mesh_index];
        let group_name = &mesh
            .node_sets
            .iter()
            .find(|group| {
                !group.nodes.is_empty()
                    && group
                        .nodes
                        .iter()
                        .all(|node| (mesh.node_position(*node).unwrap().x - x).abs() < 1.0e-5)
            })
            .unwrap()
            .name;
        let surface_set_index = mesh
            .surface_sets
            .iter()
            .position(|group| group.name == *group_name)
            .unwrap();
        SurfaceSetRef {
            mesh_index,
            surface_set_index,
        }
    };
    let slave = surface_at(0, 0.0);
    let master = surface_at(1, 20.0);
    let slave_group = &model.meshes[0].surface_sets[slave.surface_set_index];
    let master_group = &model.meshes[1].surface_sets[master.surface_set_index];
    assert!(slave_group.surfaces.len() > master_group.surfaces.len() * 2);
    let slave_name = format!("BOX_STEP_{}", slave_group.name);
    let master_name = format!("MATE_STEP_{}", master_group.name);
    model.contacts.push(ContactPair::new(
        "CP_STEP",
        master,
        slave,
        ContactType::SmallSliding,
    ));
    let assembly_path = input.path().join("contact.msh");
    hecmw::write_msh_assembly(&assembly_path, &model).unwrap();
    let (mesh, _, _, pairs, _) =
        hecmw::load_mesh_file_with_setup_and_contacts(&assembly_path).unwrap();
    assert!(
        mesh.surface_sets
            .iter()
            .any(|group| group.name == slave_name)
    );
    assert!(
        mesh.surface_sets
            .iter()
            .any(|group| group.name == master_name)
    );
    assert_eq!(pairs.len(), 1);
    assert_eq!(pairs[0].slave_group_name, slave_name);
    assert_eq!(pairs[0].master_surface_name, master_name);
}

fn write_step_box(directory: &Path) {
    std::fs::write(
        directory.join("box.geo"),
        "SetFactory(\"OpenCASCADE\");\nBox(1) = {0,0,0,20,10,6};\nSave \"box.step\";\n",
    )
    .unwrap();
    let gmsh = std::process::Command::new("gmsh")
        .current_dir(directory)
        .args(["box.geo", "-parse_and_exit", "-nopopup"])
        .output()
        .unwrap();
    assert!(
        gmsh.status.success() && directory.join("box.step").is_file(),
        "{}\n{}",
        String::from_utf8_lossy(&gmsh.stdout),
        String::from_utf8_lossy(&gmsh.stderr)
    );
}

#[path = "step_contact_workflow_tests.rs"]
mod step_contact;

fn run_original_and_reload(
    app: &mut App,
    input: &Path,
    output: &Path,
    stem: &str,
    timeout: u64,
) -> PathBuf {
    let version = app.world().resource::<FemModelVersion>().value;
    let state = app.world().resource::<FrontistrRunState>();
    assert!(state.original_available(version, Some(app.world().resource::<MeshLoadStatus>())));
    let previous = state.project().cloned();
    app.world_mut()
        .resource_mut::<FrontistrRunState>()
        .start_original(version, output)
        .unwrap();
    let run = app.world().resource::<FrontistrRunState>();
    assert_eq!(run.project(), previous.as_ref());
    let directory = run.log_path.as_ref().unwrap().parent().unwrap().to_owned();
    println!("Original run: {}", directory.display());
    assert_eq!(directory.parent(), Some(output));
    for name in [
        "hecmw_ctrl.dat".into(),
        format!("{stem}.cnt"),
        format!("{stem}.msh"),
    ] {
        assert!(
            std::fs::read(input.join(&name)).unwrap()
                == std::fs::read(directory.join(&name)).unwrap(),
            "{name} was altered"
        );
    }
    wait_until(app, timeout, |world| {
        let run = world.resource::<FrontistrRunState>();
        let status = &world.resource::<SolveResultsState>().status;
        assert!(
            run.is_running()
                || (run.completed_results().is_some() && !status.starts_with("Could not")),
            "{}\n{status}\n{}",
            run.status_label(),
            run.log_label()
        );
        *world.resource::<SidebarPage>() == SidebarPage::Results
    });
    let frames = &app.world().resource::<FemResultSet>().by_mesh[0];
    let last = frames.last().expect("No results loaded");
    println!(
        "{stem}: {} frames, last step {}, time {}",
        frames.len(),
        last.step,
        last.time
    );
    directory
}

#[test]
fn original_project_bypasses_only_reexport_and_ignores_ui_edits() {
    let input = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();
    write_reference_project(input.path());
    let cnt = input.path().join("bar.cnt");
    let mut source = std::fs::read_to_string(&cnt).unwrap();
    source.insert_str(0, "!UNSUPPORTED_TEST_CARD\n");
    std::fs::write(&cnt, &source).unwrap();
    std::fs::write(input.path().join("bar.res.0.999"), "old result").unwrap();
    let (mut app, run, _) = load_project(input.path(), output.path(), fixture_run(output.path()));
    click(&mut app, run);
    assert_eq!(
        app.world().resource::<FrontistrRunState>().phase,
        SolverRunPhase::Blocked
    );
    let mut setup = app.world_mut().resource_mut::<AnalysisSetup>();
    setup.output.write_res.enabled = false;
    setup.nodal_loads.clear();
    let mut state = app.world_mut().resource_mut::<FrontistrRunState>();
    state.set_launch_mode(SolverLaunchMode::Mpi);
    let directory = run_original_and_reload(&mut app, input.path(), output.path(), "bar", 30);
    assert!(!directory.join("bar.res.0.999").exists());
    assert_eq!(std::fs::read_to_string(&cnt).unwrap(), source);
    assert_eq!(app.world().resource::<FemResultSet>().by_mesh[0].len(), 2);
    assert!(
        app.world()
            .resource::<AnalysisSetup>()
            .nodal_loads
            .is_empty()
    );
    assert_eq!(
        app.world().resource::<FrontistrRunState>().launch_mode,
        SolverLaunchMode::Mpi
    );
    let version = app.world().resource::<FemModelVersion>().value;
    let mut run = app.world_mut().resource_mut::<FrontistrRunState>();
    assert!(run.start_original(version + 1, output.path()).is_err());
    std::fs::write(&cnt, "changed after open").unwrap();
    assert!(
        run.start_original(version, output.path())
            .unwrap_err()
            .contains("changed")
    );
}

macro_rules! original_tutorial {
    ($test:ident, $case:literal, $stem:literal, $frames:literal) => {
        #[test]
        #[ignore = "Requires installed FrontISTR and BEVYISTR_TUTORIAL_DIR"]
        fn $test() {
            let input =
                PathBuf::from(std::env::var_os("BEVYISTR_TUTORIAL_DIR").unwrap()).join($case);
            let temp = tempfile::tempdir().unwrap();
            let output = std::env::var_os("BEVYISTR_TUTORIAL_OUTPUT")
                .map(PathBuf::from)
                .unwrap_or_else(|| temp.path().to_owned());
            println!("Original tutorial: {}", $case);
            let (mut app, button, _) = load_workflow_project(
                &input,
                &output,
                $stem,
                installed_run(SolverLaunchMode::Direct),
            );
            if !app
                .world()
                .resource::<AnalysisSetup>()
                .import_issues
                .is_empty()
            {
                click(&mut app, button);
                assert_eq!(
                    app.world().resource::<FrontistrRunState>().phase,
                    SolverRunPhase::Blocked
                );
            }
            run_original_and_reload(&mut app, &input, &output, $stem, 3600);
            let results = &app.world().resource::<FemResultSet>().by_mesh[0];
            assert_eq!(results.len(), $frames);
        }
    };
}

original_tutorial!(
    installed_original_02,
    "02_elastic_hinge_parallel",
    "hinge",
    2
);
original_tutorial!(
    installed_original_03,
    "03_hyperelastic_cylinder",
    "cylinder",
    6
);
original_tutorial!(installed_original_04, "04_hyperelastic_spring", "spring", 2);
original_tutorial!(installed_original_06, "06_plastic_can", "can", 11);
original_tutorial!(
    installed_original_07,
    "07_viscoelastic_cylinder",
    "cylinder",
    11
);
original_tutorial!(installed_original_08, "08_creep_cylinder", "cylinder", 6);
original_tutorial!(installed_original_12, "12_dynamic_beam", "beam", 101);
original_tutorial!(
    installed_original_13,
    "13_dynamic_beam_nonlinear",
    "beam",
    1001
);
original_tutorial!(
    installed_original_14,
    "14_dynamic_plate_contact",
    "plateToGround",
    21
);
original_tutorial!(installed_original_16, "16_heat_block", "block", 1);

#[test]
#[ignore = "Requires FrontISTR and BEVYISTR_TUTORIAL_DIR"]
fn installed_normal_hyperelastic_03() {
    check_hyperelastic_run(
        "03_hyperelastic_cylinder",
        "cylinder",
        "MOONEY-RIVLIN",
        6,
        None,
    );
}

#[test]
#[ignore = "Requires FrontISTR and BEVYISTR_TUTORIAL_DIR"]
fn installed_edited_hyperelastic_03() {
    check_hyperelastic_run(
        "03_hyperelastic_cylinder",
        "cylinder",
        "MOONEY-RIVLIN",
        6,
        Some("0.1786"),
    );
}

#[test]
#[ignore = "Requires FrontISTR with ML and BEVYISTR_TUTORIAL_DIR"]
fn installed_normal_hyperelastic_04() {
    check_hyperelastic_run("04_hyperelastic_spring", "spring", "ARRUDA-BOYCE", 2, None);
}

#[test]
#[ignore = "Requires FrontISTR and BEVYISTR_TUTORIAL_DIR"]
fn installed_normal_plastic_can_06() {
    check_material_run("06_plastic_can", "can", 11, 1.0, |app| {
        let setup = app.world().resource::<AnalysisSetup>();
        assert_eq!(
            setup.materials[0].plasticity,
            Some(fem_core::Plasticity::DruckerPrager {
                cohesion: 500.0,
                friction_deg: 20.0,
                hardening_modulus: Some(0.0),
                dilation_deg: None,
            })
        );
        assert_eq!(setup.distributed_loads.len(), 3);
        for (load, (target, value)) in
            setup
                .distributed_loads
                .iter()
                .zip([("DL0", 1.0), ("DL1", 1.0), ("DL2", 0.5)])
        {
            assert_eq!((load.group_id, load.value), (1, value));
            assert!(
                matches!(&load.target, fem_core::DistributedLoadTarget::SurfaceGroup { name, faces }
                if name == target && !faces.is_empty())
            );
        }
    });
}

fn check_hyperelastic_run(
    case: &str,
    stem: &str,
    law: &str,
    count: usize,
    edited_c10: Option<&str>,
) {
    check_material_run(case, stem, count, 1.0, |app| {
        if let Some(value) = edited_c10 {
            use crate::material_editor::{MaterialField, tests::edit_project_coefficient};
            edit_project_coefficient(app, MaterialField::C10, value);
        }
        let model = app.world().resource::<AnalysisSetup>().materials[0]
            .hyperelastic
            .unwrap();
        assert_eq!(model.keyword(), law);
        if let Some(value) = edited_c10 {
            assert_eq!(model.coefficients()[0], value.parse::<f64>().unwrap());
        }
    });
}

#[test]
#[ignore = "Requires FrontISTR and BEVYISTR_TUTORIAL_DIR"]
fn installed_viscoelastic_07() {
    use fem_core::{RelaxationTerm, TimeDependentLaw};
    for edited in [false, true] {
        check_material_run("07_viscoelastic_cylinder", "cylinder", 11, 2.0, |app| {
            if edited {
                crate::material_editor::tests::edit_project_law(app, "RelaxationTerms", "0.4, 1");
            }
            let setup = app.world().resource::<AnalysisSetup>();
            let step = &setup.solver.nonlinear_steps[0];
            assert!(step.visco);
            assert_eq!(step.substeps, None);
            assert_eq!(step.time.unwrap().increment, 0.2);
            assert_eq!(step.time.unwrap().duration, 2.0);
            assert_eq!(
                setup.materials[0].time_dependent,
                Some(TimeDependentLaw::Viscoelastic(vec![RelaxationTerm {
                    fraction: if edited { 0.4 } else { 0.5 },
                    relaxation_time: 1.0
                }]))
            );
        });
    }
}

#[test]
#[ignore = "Requires FrontISTR and BEVYISTR_TUTORIAL_DIR"]
fn installed_norton_creep_08() {
    for edited in [false, true] {
        check_material_run("08_creep_cylinder", "cylinder", 6, 1.0, |app| {
            if edited {
                crate::material_editor::tests::edit_project_law(app, "CreepA", "2e-10");
            }
            let setup = app.world().resource::<AnalysisSetup>();
            let step = &setup.solver.nonlinear_steps[0];
            assert!(!step.visco && step.time.is_none());
            assert_eq!(step.substeps, Some(5));
            assert_eq!(
                setup.materials[0].time_dependent,
                Some(fem_core::TimeDependentLaw::Norton {
                    a: if edited { 2e-10 } else { 1e-10 },
                    n: 5.0,
                    m: 0.0,
                })
            );
        });
    }
}

// The tutorial's default STATIC step passes zero material time. Use a
// separate pair of VISCO runs with coefficients that converge for this mesh.
#[test]
#[ignore = "Requires FrontISTR and BEVYISTR_TUTORIAL_DIR"]
fn installed_norton_creep_08_visco_sensitivity() {
    let maxima = ["1e-24", "2e-24"].map(|a| {
        check_material_run("08_creep_cylinder", "cylinder", 6, 1.0, |app| {
            crate::material_editor::tests::edit_project_law(app, "CreepA", a);
            crate::solver_menu::tests::select_project_visco_step(app);
            let setup = app.world().resource::<AnalysisSetup>();
            assert!(setup.solver.nonlinear_steps[0].visco);
            assert_eq!(setup.solver.nonlinear_steps[0].substeps, Some(5));
            assert_eq!(
                setup.materials[0].time_dependent,
                Some(fem_core::TimeDependentLaw::Norton {
                    a: a.parse().unwrap(),
                    n: 5.0,
                    m: 0.0
                })
            );
        })
    });
    assert!((maxima[0] - maxima[1]).abs() > 1e-4, "{maxima:?}");
}

fn check_material_run(
    case: &str,
    stem: &str,
    count: usize,
    end_time: f32,
    check: impl FnOnce(&mut App),
) -> f32 {
    let input = PathBuf::from(std::env::var_os("BEVYISTR_TUTORIAL_DIR").unwrap()).join(case);
    let temp = tempfile::tempdir().unwrap();
    let output = std::env::var_os("BEVYISTR_TUTORIAL_OUTPUT").map_or_else(
        || temp.path().to_owned(),
        |root| {
            tempfile::Builder::new()
                .prefix(case)
                .tempdir_in(root)
                .unwrap()
                .keep()
        },
    );
    println!("Normal Run FrontISTR: {}", output.display());
    let (mut app, button, _) = load_workflow_project(
        &input,
        &output,
        stem,
        installed_run(SolverLaunchMode::Direct),
    );
    let setup = app.world().resource::<AnalysisSetup>();
    assert!(setup.import_issues.is_empty(), "{:?}", setup.import_issues);
    check(&mut app);
    let setup = app.world().resource::<AnalysisSetup>();
    let material = setup.materials[0].clone();
    let pressures = setup.distributed_loads.clone();
    let solver = setup.solver.clone();
    click(&mut app, button);
    let run = app.world().resource::<FrontistrRunState>();
    assert!(run.is_running(), "{}", run.status_label());
    assert!(run.original_directory.is_none());
    let cnt = output.join(format!("{stem}.cnt"));
    let mesh = hecmw::load_mesh_file(output.join(format!("{stem}.msh"))).unwrap();
    let reloaded = hecmw::load_cnt_file(&cnt, &mesh, 0).unwrap();
    assert!(
        reloaded.import_issues.is_empty(),
        "{:?}",
        reloaded.import_issues
    );
    assert_eq!(reloaded.materials, vec![material]);
    assert_eq!(reloaded.distributed_loads, pressures);
    let mut after = AnalysisSetup::default();
    reloaded.merge_into(&mut after);
    assert_eq!(after.solver.preconditioner, solver.preconditioner);
    assert_eq!(after.solver.nonlinear_steps, solver.nonlinear_steps);
    wait_until(&mut app, 900, |world| {
        let run = world.resource::<FrontistrRunState>();
        let status = &world.resource::<SolveResultsState>().status;
        assert!(
            run.is_running()
                || (run.completed_results().is_some() && !status.starts_with("Could not")),
            "{}\n{status}\n{}",
            run.status_label(),
            run.log_label()
        );
        *world.resource::<SidebarPage>() == SidebarPage::Results
    });
    let frames = &app.world().resource::<FemResultSet>().by_mesh[0];
    assert_eq!(frames.len(), count);
    let mut last_max = 0.0;
    for (i, frame) in frames.iter().enumerate() {
        assert_eq!(frame.step, i as u32);
        let Some(ResultField::NodeVector {
            values, max_mag, ..
        }) = frame.field_by_name("Displacement")
        else {
            panic!("No displacement for frame {i}");
        };
        last_max = *max_mag;
        assert_eq!(values.len(), mesh.nodes.len());
        assert!(values.iter().all(|v| v.is_finite()));
        println!(
            "step {} time {} max displacement {max_mag}",
            frame.step, frame.time
        );
    }
    assert_eq!(frames.last().unwrap().time, end_time);
    last_max
}

#[test]
#[ignore = "Requires FrontISTR tutorials and installed fistr1 (500000 steps)"]
fn installed_normal_dynamic_12() {
    check_dynamic_run("12_dynamic_beam", 5000, 101, 0.005, false);
}

#[test]
#[ignore = "Requires FrontISTR tutorials and installed fistr1 (100000 steps)"]
fn installed_normal_dynamic_13() {
    check_dynamic_run("13_dynamic_beam_nonlinear", 100, 1001, 0.001, false);
}

#[test]
#[ignore = "Requires FrontISTR tutorials and installed fistr1"]
fn installed_edited_dynamic_12_and_13() {
    check_dynamic_run("12_dynamic_beam", 5000, 3, 5e-5, true);
    check_dynamic_run("13_dynamic_beam_nonlinear", 100, 3, 1e-6, true);
}

fn check_dynamic_run(case: &str, stride: u32, count: usize, end_time: f32, edit: bool) {
    let stem = "beam";
    let (mut app, button, output) = tutorial_project(case, stem, edit);
    let setup = app.world().resource::<AnalysisSetup>();
    assert!(setup.import_issues.is_empty(), "{:?}", setup.import_issues);
    assert_eq!(setup.amplitudes.len(), 1);
    assert_eq!(setup.amplitudes[0].points.len(), 501);
    assert_eq!(
        setup.boundary_conditions[0].amplitude.as_deref(),
        Some("AMP1")
    );
    assert_eq!(setup.nodal_loads[0].amplitude.as_deref(), Some("AMP1"));
    assert_eq!(setup.output.write_res.frequency, stride);
    let linear = case == "12_dynamic_beam";
    assert_eq!(setup.output.log_frequency, linear.then_some(5000));
    assert_eq!(
        setup.solver.dynamic.as_ref().unwrap().integration.code(),
        if linear { 11 } else { 1 }
    );
    if !linear {
        assert_eq!(
            setup.materials[0].hyperelastic,
            Some(fem_core::Hyperelastic::NeoHooke {
                c10: 1000.0,
                d: 0.00005
            })
        );
    }
    if edit {
        if !linear {
            use crate::material_editor::{MaterialField, tests::edit_project_coefficient};
            edit_project_coefficient(&mut app, MaterialField::C10, "975");
        }
        crate::solver_editor::dynamic_tests::edit_dynamic_project(&mut app, stride * 2);
    }
    let setup = app.world().resource::<AnalysisSetup>().clone();
    click(&mut app, button);
    let run = app.world().resource::<FrontistrRunState>();
    assert!(
        run.is_running(),
        "{} {}",
        run.status_label(),
        run.log_label()
    );
    assert!(run.original_directory.is_none());
    let project = hecmw::load_mesh_project(output.join("beam.msh")).unwrap();
    assert!(
        project.import_issues.is_empty(),
        "{:?}",
        project.import_issues
    );
    assert_eq!(project.amplitudes, setup.amplitudes);
    let reloaded = hecmw::load_cnt_file(output.join("beam.cnt"), &project.mesh, 0).unwrap();
    assert!(
        reloaded.import_issues.is_empty(),
        "{:?}",
        reloaded.import_issues
    );
    let mut after = AnalysisSetup::default();
    after.materials = project.materials;
    reloaded.merge_into(&mut after);
    assert_eq!(after.solver.dynamic, setup.solver.dynamic);
    assert_eq!(after.solver.dynamic_step, setup.solver.dynamic_step);
    assert_eq!(after.materials, setup.materials);
    if edit && !linear {
        assert_eq!(
            after.materials[0].hyperelastic,
            Some(fem_core::Hyperelastic::NeoHooke {
                c10: 975.0,
                d: 0.00005
            })
        );
    }
    assert_eq!(after.output.write_res, setup.output.write_res);
    assert_eq!(after.output.log_frequency, setup.output.log_frequency);
    assert_eq!(
        after.nodal_loads[0].amplitude,
        setup.nodal_loads[0].amplitude
    );
    assert_eq!(
        after.boundary_conditions[0].amplitude,
        setup.boundary_conditions[0].amplitude
    );
    check_dynamic_frames(
        &mut app,
        case,
        stride,
        count,
        end_time,
        project.mesh.nodes.len(),
    );
}

fn tutorial_project(case: &str, stem: &str, edit: bool) -> (App, Entity, PathBuf) {
    let input = PathBuf::from(std::env::var_os("BEVYISTR_TUTORIAL_DIR").unwrap()).join(case);
    let temp = tempfile::tempdir().unwrap();
    let output = std::env::var_os("BEVYISTR_TUTORIAL_OUTPUT").map_or_else(
        || temp.path().to_owned(),
        |root| {
            tempfile::Builder::new()
                .prefix(&format!("{}{case}", if edit { "edited-" } else { "" }))
                .tempdir_in(root)
                .unwrap()
                .keep()
        },
    );
    println!("Normal Run FrontISTR: {}", output.display());
    let (mut app, button, _) = load_workflow_project(
        &input,
        &output,
        stem,
        installed_run(SolverLaunchMode::Direct),
    );
    // The worker stages inputs after this helper returns. Keep the default
    // output directory alive until the test has finished reading results.
    #[derive(Resource)]
    struct TutorialOutput {
        _directory: tempfile::TempDir,
    }
    app.insert_resource(TutorialOutput { _directory: temp });
    (app, button, output)
}

fn check_dynamic_frames(
    app: &mut App,
    case: &str,
    stride: u32,
    count: usize,
    end_time: f32,
    node_count: usize,
) {
    wait_until(app, 7200, |world| {
        let run = world.resource::<FrontistrRunState>();
        let status = &world.resource::<SolveResultsState>().status;
        assert!(
            run.is_running()
                || (run.completed_results().is_some() && !status.starts_with("Could not")),
            "{}\n{status}\n{}",
            run.status_label(),
            run.log_label()
        );
        *world.resource::<SidebarPage>() == SidebarPage::Results
    });
    let frames = &app.world().resource::<FemResultSet>().by_mesh[0];
    assert_eq!(frames.len(), count);
    for (i, frame) in frames.iter().enumerate() {
        assert_eq!(frame.step, i as u32 * stride);
        let Some(ResultField::NodeVector {
            values, max_mag, ..
        }) = frame.field_by_name("Displacement")
        else {
            panic!("No displacement for frame {i}")
        };
        assert_eq!(values.len(), node_count);
        assert!(values.iter().all(|v| v.is_finite()));
        if i + 1 == count {
            println!(
                "{case} step {} time {} max displacement {max_mag}",
                frame.step, frame.time
            );
        }
    }
    assert!((frames.last().unwrap().time - end_time).abs() < 1e-9);
}

#[test]
#[ignore = "Requires tutorial 14 and fistr1 with MUMPS"]
fn installed_normal_dynamic_contact_14() {
    check_dynamic_contact(false);
}

#[test]
#[ignore = "Requires tutorial 14 and fistr1 with MUMPS"]
fn installed_edited_dynamic_contact_14() {
    check_dynamic_contact(true);
}

fn check_dynamic_contact(edit: bool) {
    let case = "14_dynamic_plate_contact";
    let stem = "plateToGround";
    let (mut app, button, output) = tutorial_project(case, stem, edit);
    let setup = app.world().resource::<AnalysisSetup>();
    assert!(setup.import_issues.is_empty(), "{:?}", setup.import_issues);
    assert_eq!(
        setup.solver.initial_velocity.as_ref().unwrap().value,
        -4427.
    );
    assert_eq!(setup.materials.len(), 2);
    assert!(
        setup
            .materials
            .iter()
            .all(|m| m.density == Some(8e-9) && m.plasticity.is_some())
    );
    if edit {
        crate::solver_editor::dynamic_tests::edit_dynamic_contact(&mut app);
    }
    let setup = app.world().resource::<AnalysisSetup>().clone();
    let velocity = setup.solver.initial_velocity.as_ref().unwrap();
    assert_eq!(velocity.value, if edit { -4200. } else { -4427. });
    let step = setup.solver.dynamic_step.as_ref().unwrap();
    assert_eq!(step.max_iterations, Some(if edit { 90 } else { 100 }));
    assert_eq!(step.convergence, Some(if edit { 2e-5 } else { 1e-5 }));
    assert!(step.groups.contains(&fem_core::StepGroup::Contact(1)));
    click(&mut app, button);
    let run = app.world().resource::<FrontistrRunState>();
    assert!(
        run.is_running(),
        "{} {}",
        run.status_label(),
        run.log_label()
    );
    assert!(run.original_directory.is_none());
    let project = hecmw::load_mesh_project(output.join("plateToGround.msh")).unwrap();
    assert!(
        project.import_issues.is_empty(),
        "{:?}",
        project.import_issues
    );
    assert_eq!(project.contacts.len(), 1);
    let reloaded =
        hecmw::load_cnt_file(output.join("plateToGround.cnt"), &project.mesh, 0).unwrap();
    assert!(
        reloaded.import_issues.is_empty(),
        "{:?}",
        reloaded.import_issues
    );
    assert_eq!(reloaded.contact_settings.len(), 1);
    let pair = &reloaded.contact_settings[0];
    assert_eq!(pair.pair_name, "CP1");
    assert_eq!(pair.contact_type, fem_core::ContactType::FiniteSliding);
    assert_eq!(pair.penalty_factor, Some(1e5));
    let mut after = AnalysisSetup::default();
    after.materials = project.materials;
    reloaded.merge_into(&mut after);
    assert_eq!(after.solver.initial_velocity, setup.solver.initial_velocity);
    assert_eq!(after.solver.dynamic, setup.solver.dynamic);
    assert_eq!(after.solver.dynamic_step, setup.solver.dynamic_step);
    assert_eq!(
        after.solver.contact_algorithm,
        fem_core::ContactAlgorithm::LagrangeMultipliers
    );
    assert_eq!(after.materials, setup.materials);
    let (count, time) = if edit { (2, 1e-7) } else { (21, 2e-6) };
    check_dynamic_frames(&mut app, case, 10, count, time, project.mesh.nodes.len());
}

#[test]
#[ignore = "Requires tutorial 16 and fistr1"]
fn installed_heat_16() {
    for edit in [false, true] {
        let (mut app, button, output) = tutorial_project("16_heat_block", "block", edit);
        let setup = app.world().resource::<AnalysisSetup>();
        assert!(setup.import_issues.is_empty(), "{:?}", setup.import_issues);
        assert_eq!(setup.solver.analysis_type, fem_core::AnalysisType::Heat);
        assert_eq!(setup.solver.fixed_temperatures.len(), 5);
        assert_eq!(setup.solver.fixed_temperatures[0].node_group, "FTMPC");
        assert_eq!(
            setup.materials[0].thermal.as_ref().unwrap().tables[2][1],
            (230., 100.)
        );
        if edit {
            crate::solver_editor::dynamic_tests::edit_heat_project(&mut app);
        }
        let before = app.world().resource::<AnalysisSetup>().clone();
        let hot = if edit { 90. } else { 100. };
        assert_eq!(before.solver.fixed_temperatures[0].temperature, hot);
        if edit {
            assert_eq!(
                before.materials[0].thermal.as_ref().unwrap().tables[2][1],
                (225., 110.)
            );
        }
        click(&mut app, button);
        let run = app.world().resource::<FrontistrRunState>();
        assert!(
            run.is_running(),
            "{} {}",
            run.status_label(),
            run.log_label()
        );
        assert!(run.original_directory.is_none());
        let msh = hecmw::load_mesh_project(output.join("block.msh")).unwrap();
        assert!(msh.import_issues.is_empty(), "{:?}", msh.import_issues);
        assert_eq!(msh.materials, before.materials);
        let cnt = hecmw::load_cnt_file(output.join("block.cnt"), &msh.mesh, 0).unwrap();
        assert!(cnt.import_issues.is_empty(), "{:?}", cnt.import_issues);
        let solver = cnt.solver.unwrap();
        assert_eq!(solver.analysis_type, fem_core::AnalysisType::Heat);
        assert_eq!(solver.fixed_temperatures, before.solver.fixed_temperatures);
        wait_until(&mut app, 120, |world| {
            let run = world.resource::<FrontistrRunState>();
            let status = &world.resource::<SolveResultsState>().status;
            assert!(
                run.is_running()
                    || (run.completed_results().is_some() && !status.starts_with("Could not")),
                "{} {status} {}",
                run.status_label(),
                run.log_label()
            );
            *world.resource::<SidebarPage>() == SidebarPage::Results
        });
        let frames = &app.world().resource::<FemResultSet>().by_mesh[0];
        assert_eq!(frames.len(), 1);
        let Some(ResultField::NodeScalar {
            values,
            min,
            max,
            name,
        }) = frames[0].fields.first()
        else {
            panic!("missing temperature")
        };
        println!("{} nodes: {name} {min}..{max}", values.len());
        assert!(name.eq_ignore_ascii_case("Temperature"));
        assert_eq!(values.len(), 37386);
        assert!(values.iter().all(|v| v.is_finite()));
        assert!((*max - hot as f32).abs() < 1e-3 && (*min - 20.).abs() < 1e-3);
    }
}

#[test]
#[ignore = "Requires tutorial 17 and FrontISTR"]
fn installed_frequency_17() {
    for edit in [false, true] {
        let (mut app, button, output) = tutorial_project("17_freq_beam", "beam", edit);
        let setup = app.world().resource::<AnalysisSetup>();
        assert!(setup.import_issues.is_empty(), "{:?}", setup.import_issues);
        assert_eq!(setup.solver.eigen.mode_count, 10);
        assert_eq!(setup.solver.frequency.as_ref().unwrap().loads.len(), 2);
        if edit {
            crate::solver_editor::dynamic_tests::edit_frequency(&mut app);
        }
        let before = app.world().resource::<AnalysisSetup>().clone();
        let count = if edit { 10 } else { 20 };
        assert_eq!(before.solver.frequency.as_ref().unwrap().samples, count);
        click(&mut app, button);
        let run = app.world().resource::<FrontistrRunState>();
        assert!(
            run.is_running(),
            "{} {}",
            run.status_label(),
            run.log_label()
        );
        assert!(run.original_directory.is_none());
        let ctrl = hecmw::load_hecmw_ctrl(output.join("hecmw_ctrl.dat")).unwrap();
        assert!(ctrl.import_issues.is_empty(), "{:?}", ctrl.import_issues);
        let msh = hecmw::load_mesh_project(output.join("beam.msh")).unwrap();
        assert!(msh.import_issues.is_empty(), "{:?}", msh.import_issues);
        assert_eq!(msh.materials, before.materials);
        let cnt = hecmw::load_cnt_file(output.join("beam_freq.cnt"), &msh.mesh, 0).unwrap();
        assert!(cnt.import_issues.is_empty(), "{:?}", cnt.import_issues);
        let solver = cnt.solver.unwrap();
        assert_eq!(solver.frequency, before.solver.frequency);
        assert_eq!(solver.eigen, before.solver.eigen);
        wait_until(&mut app, 120, |world| {
            let run = world.resource::<FrontistrRunState>();
            let status = &world.resource::<SolveResultsState>().status;
            assert!(
                run.is_running()
                    || (run.completed_results().is_some() && !status.starts_with("Could not")),
                "{} {status} {}",
                run.status_label(),
                run.log_label()
            );
            *world.resource::<SidebarPage>() == SidebarPage::Results
        });
        let frames = &app.world().resource::<FemResultSet>().by_mesh[0];
        assert_eq!(frames.len(), count as usize);
        for frame in frames {
            assert_eq!(
                frame.frequency_hz,
                Some(14000. + 2000. * frame.step as f64 / count as f64)
            );
            assert!(frame.field_by_name("DISPLACEMENT_real[1]").is_some());
            assert!(frame.field_by_name("DISPLACEMENT_imag[1]").is_some());
        }
        for name in ["eig_beam.res.0.10", "eigen_0.log", "beam_dyna.res.0.10"] {
            assert!(output.join(name).is_file(), "{name}");
        }
    }
}

#[test]
#[ignore = "Requires FrontISTR and tutorial 12, two shortened dynamic runs"]
fn installed_cnt_amplitude_and_utable() {
    use crate::solver_editor::dynamic_tests::{edit_dynamic_project, edit_utable_interval};
    use fem_core::AmplitudeSource;
    use std::fs;

    let source = PathBuf::from(std::env::var_os("BEVYISTR_TUTORIAL_DIR").unwrap())
        .join("12_dynamic_beam");
    let mesh = fs::read_to_string(source.join("beam.msh")).unwrap();
    let cnt = fs::read_to_string(source.join("beam.cnt")).unwrap();
    let (head, table) = mesh.split_once("!AMPLITUDE, NAME=AMP1").unwrap();
    let mut reference = Vec::new();
    for origin in [AmplitudeSource::Msh, AmplitudeSource::Cnt] {
        let input = tempfile::tempdir().unwrap();
        let output = tempfile::tempdir().unwrap();
        let out = output.path();
        fs::copy(source.join("hecmw_ctrl.dat"), input.path().join("hecmw_ctrl.dat")).unwrap();
        let (msh, control) = match origin {
            AmplitudeSource::Msh => (mesh.clone(), cnt.clone()),
            AmplitudeSource::Cnt => {
                let rows = table.split_once("!END").unwrap().0;
                let amp = format!("!AMPLITUDE, NAME=AMP1, DEFINITION=TABULAR, TIME=STEP, VALUE=RELATIVE{rows}");
                (format!("{head}!END\n"), cnt.replacen("!BOUNDARY", &format!("{amp}!BOUNDARY"), 1))
            }
        };
        fs::write(input.path().join("beam.msh"), msh).unwrap();
        fs::write(input.path().join("beam.cnt"), control).unwrap();
        let (mut app, button, _) = load_workflow_project(
            input.path(), out, "beam", installed_run(SolverLaunchMode::Direct),
        );
        let setup = app.world().resource::<AnalysisSetup>();
        assert!(setup.import_issues.is_empty(), "{:?}", setup.import_issues);
        assert_eq!(setup.amplitudes[0].source, origin);
        edit_dynamic_project(&mut app, 10000);
        edit_utable_interval(&mut app);
        click(&mut app, button);
        let run = app.world().resource::<FrontistrRunState>();
        assert!(run.original_directory.is_none());
        assert!(run.is_running(), "{} {}", run.status_label(), run.log_label());
        let project = hecmw::load_mesh_project(out.join("beam.msh")).unwrap();
        assert!(project.import_issues.is_empty());
        let reload = hecmw::load_cnt_file(out.join("beam.cnt"), &project.mesh, 0).unwrap();
        assert!(reload.import_issues.is_empty(), "{:?}", reload.import_issues);
        assert_eq!(reload.output.utable_frequency, Some(5000));
        let mut tables = project.amplitudes;
        tables.extend(reload.amplitudes);
        assert_eq!(tables, app.world().resource::<AnalysisSetup>().amplitudes);
        check_dynamic_frames(&mut app, &format!("{origin:?}"), 5000, 3, 5e-5, project.mesh.nodes.len());
        assert!(out.join("utable.0.dat").is_file());
        for (i, frame) in app.world().resource::<FemResultSet>().by_mesh[0].iter().enumerate() {
            let Some(ResultField::NodeVector { values, .. }) = frame.field_by_name("Displacement") else {
                panic!("missing displacement");
            };
            if origin == AmplitudeSource::Msh {
                reference.push(values.clone());
            } else {
                assert_eq!(values, &reference[i], "frame {i}");
            }
        }
    }
}

#[test]
#[ignore = "Requires tutorial 16 and installed FrontISTR"]
fn installed_transient_heat_fluxes() {
    use std::fs;
    let src =
        PathBuf::from(std::env::var_os("BEVYISTR_TUTORIAL_DIR").unwrap()).join("16_heat_block");
    let mesh = fs::read_to_string(src.join("block.msh")).unwrap().replace(
        "!END",
        "!NGROUP,NGRP=SOURCE\n1838\n!EGROUP,EGRP=INNER\n6646\n!END",
    );
    let source = fs::read_to_string(src.join("block.cnt"))
        .unwrap()
        .replace("\r\n", "\n");
    let control = |step: &str, node: i32, body: i32, face: i32| {
        let head = source
            .split("!VISUAL")
            .next()
            .unwrap()
            .replace("!WRITE,VISUAL", "");
        head.replace("!HEAT\n 0.0",&format!("!HEAT,BETA=1\n {step}\n!CFLUX\n SOURCE, {node}\n!DFLUX\n INNER, BF, {body}\n 6646, S1, {face}"))+"!END\n"
    };
    let original = control("0.1, 0.3", 1000, 50, 100);
    for edit in [false, true] {
        let input = tempfile::tempdir().unwrap();
        let output = tempfile::tempdir().unwrap();
        let baseline = tempfile::tempdir().unwrap();
        for path in [input.path(), baseline.path()] {
            fs::copy(src.join("hecmw_ctrl.dat"), path.join("hecmw_ctrl.dat")).unwrap();
            fs::write(path.join("block.msh"), &mesh).unwrap();
            fs::write(path.join("block.cnt"), &original).unwrap();
        }
        if edit {
            fs::write(
                baseline.path().join("block.cnt"),
                control("0.05, 0.2", 2000, 75, -10),
            )
            .unwrap();
        }
        let direct = std::process::Command::new(
            std::env::var_os("FRONTISTR_EXECUTABLE").unwrap_or_else(|| "fistr1".into()),
        )
        .args(["-t", "1"])
        .current_dir(baseline.path())
        .output()
        .unwrap();
        assert!(
            direct.status.success()
                && String::from_utf8_lossy(&direct.stdout).contains("FrontISTR Completed")
        );
        let out = output.path();
        let (mut app, button, _) = load_workflow_project(
            input.path(),
            out,
            "block",
            installed_run(SolverLaunchMode::Direct),
        );
        if edit {
            crate::solver_editor::dynamic_tests::edit_heat_fluxes(&mut app);
        }
        let before = app.world().resource::<AnalysisSetup>().clone();
        assert!(
            before.import_issues.is_empty(),
            "{:?}",
            before.import_issues
        );
        assert_eq!(before.solver.heat_fluxes.len(), 3);
        click(&mut app, button);
        let run = app.world().resource::<FrontistrRunState>();
        assert!(
            run.is_running() && run.original_directory.is_none(),
            "{} {}",
            run.status_label(),
            run.log_label()
        );
        let msh = hecmw::load_mesh_project(out.join("block.msh")).unwrap();
        assert!(msh.import_issues.is_empty());
        assert_eq!(msh.materials, before.materials);
        let cnt = hecmw::load_cnt_file(out.join("block.cnt"), &msh.mesh, 0).unwrap();
        assert!(cnt.import_issues.is_empty(), "{:?}", cnt.import_issues);
        let solver = cnt.solver.unwrap();
        assert_eq!(solver.heat, before.solver.heat);
        assert_eq!(solver.heat_fluxes, before.solver.heat_fluxes);
        wait_until(&mut app, 120, |world| {
            let run = world.resource::<FrontistrRunState>();
            let status = &world.resource::<SolveResultsState>().status;
            assert!(
                run.is_running()
                    || (run.completed_results().is_some() && !status.starts_with("Could not")),
                "{status} {}",
                run.log_label()
            );
            *world.resource::<SidebarPage>() == SidebarPage::Results
        });
        let frames = &app.world().resource::<FemResultSet>().by_mesh[0];
        assert_eq!(frames.len(), if edit { 5 } else { 4 });
        let mut worst = 0.0_f64;
        for (i, frame) in frames.iter().enumerate() {
            assert_eq!(frame.step, i as u32);
            assert!(
                (frame.time - i as f32 * before.solver.heat.rows[0].increment as f32).abs() < 1e-6
            );
            let Some(ResultField::NodeScalar { values, .. }) = frame
                .fields
                .iter()
                .find(|field| field.name().eq_ignore_ascii_case("TEMPERATURE"))
            else {
                panic!("missing temperature")
            };
            assert_eq!(values.len(), 37386);
            assert!(values.iter().all(|v| v.is_finite()));
            let file = format!("block.res.0.{i}");
            let reference = fs::read_to_string(baseline.path().join(&file)).unwrap();
            let result = fs::read_to_string(out.join(&file)).unwrap();
            let rows = |text: &str| {
                text.split_once("TEMPERATURE")
                    .unwrap()
                    .1
                    .split_whitespace()
                    .map(|n| n.parse::<f64>().unwrap())
                    .collect::<Vec<_>>()
            };
            let a = rows(&reference);
            let b = rows(&result);
            assert_eq!(a.len(), 2 * values.len());
            assert_eq!(a.len(), b.len());
            let temperatures: std::collections::HashMap<_, _> = b.chunks_exact(2)
                .map(|row| (row[0] as u32, row[1] as f32)).collect();
            assert_eq!(temperatures.len(), msh.mesh.nodes.len());
            for (node, &loaded) in msh.mesh.nodes.iter().zip(values.iter()) {
                assert_eq!(loaded, temperatures[&node.id.0], "step={i} node={:?}", node.id);
            }
            for (x, y) in a.chunks_exact(2).zip(b.chunks_exact(2)) {
                assert_eq!(x[0], y[0]);
                let err = (x[1] - y[1]).abs();
                assert!(err < 1e-7, "step={i} node={} {err}", x[0]);
                worst = worst.max(err);
            }
        }
        println!(
            "edited={edit} frames={} nodes=37386 max absolute temperature error={worst:e}",
            frames.len()
        );
    }
}

#[test]
#[ignore = "Requires installed FrontISTR"]
fn installed_heat_films() {
    check_heat_project("heat_film");
}

#[test]
#[ignore = "Requires installed FrontISTR"]
fn installed_heat_radiation() {
    check_heat_project("heat_radiation");
}

#[test]
#[ignore = "Requires installed FrontISTR"]
fn installed_heat_intervals() {
    check_heat_project("heat_intervals");
}

#[test]
#[ignore = "Requires installed FrontISTR"]
fn installed_heat_fixtemp() {
    check_heat_project("heat_fixtemp");
}

#[test]
#[ignore = "Requires installed FrontISTR"]
fn installed_heat_sflux() {
    check_heat_project("heat_sflux");
}

fn check_heat_project(fixture: &str) {
    let sflux = fixture == "heat_sflux";
    let fixtemp = fixture == "heat_fixtemp";
    let radiation = fixture == "heat_radiation";
    let intervals = fixture == "heat_intervals";
    use std::fs;
    let input = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../hecmw/tests/fixtures")
        .join(fixture);
    for edit in [false, true] {
        let baseline = tempfile::tempdir().unwrap();
        let output = tempfile::tempdir().unwrap();
        let out = output.path();
        for name in ["block.msh", "hecmw_ctrl.dat"] {
            fs::copy(input.join(name), baseline.path().join(name)).unwrap();
        }
        let mut control = fs::read_to_string(input.join("block.cnt")).unwrap();
        if edit && sflux {
            control = control.replace("TOP,100", "TOP,150").replace("BOTTOM,-20", "BOTTOM,-30");
        } else if edit && fixtemp {
            let mesh = baseline.path().join("block.msh");
            let content = fs::read_to_string(&mesh).unwrap().replace("1,0.2", "0.875,0.25");
            fs::write(mesh,content).unwrap();
            control = control.replace("\r\n","\n")
                .replace("LOWER,60", "LOWER,80")
                .replace("20,0.4","24,0.4")
                .replace("!INITIAL_CONDITION","!AMPLITUDE,NAME=BOOST\n1,0\n1.25,0.4\n!INITIAL_CONDITION")
                .replace("!FIXTEMP\n6,40","!FIXTEMP,AMP=BOOST\n6,40");
        } else if edit && intervals {
            control = control
                .replace("\r\n", "\n")
                .replace(
                    "!TIME_POINTS,NAME=CHECK,TIME=TOTAL\n0.125\n0.375\n0.625\n0.875",
                    "!TIME_POINTS,NAME=GRID,TIME=TOTAL,GENERATE\n0.25,1,0.25",
                )
                .replace("TIMEPOINTS=CHECK", "TIMEPOINTS=GRID")
                .replace("0.2,0.5", "0.125,0.5");
        } else if edit {
            control = control
                .replace("LOWER,30", "LOWER,25")
                .replace("UPPER,40", "UPPER,45")
                .replace("F1,5,120", "F1,8,100")
                .replace("TOP,2,10", "TOP,4,15")
                .replace("R1,4e-8,120", "R1,6e-8,100")
                .replace("TOP,2e-8,10", "TOP,3e-8,15");
        }
        fs::write(baseline.path().join("block.cnt"), control).unwrap();
        let direct = std::process::Command::new(
            std::env::var_os("FRONTISTR_EXECUTABLE").unwrap_or_else(|| "fistr1".into()),
        )
        .args(["-t", "1"])
        .current_dir(baseline.path())
        .output()
        .unwrap();
        assert!(
            direct.status.success()
                && String::from_utf8_lossy(&direct.stdout).contains("FrontISTR Completed")
        );
        let (mut app, button, _) = load_workflow_project(
            &input,
            out,
            "block",
            installed_run(SolverLaunchMode::Direct),
        );
        if edit && sflux {
            crate::solver_editor::dynamic_tests::edit_heat_sflux(&mut app);
        } else if edit && fixtemp {
            crate::solver_editor::dynamic_tests::edit_heat_fixtemp(&mut app);
        } else if edit && intervals {
            crate::solver_editor::dynamic_tests::edit_heat_intervals(&mut app);
        } else if edit {
            crate::solver_editor::dynamic_tests::edit_heat_exchanges(&mut app, radiation);
        }
        let before = app.world().resource::<AnalysisSetup>().clone();
        assert!(
            before.import_issues.is_empty(),
            "{:?}",
            before.import_issues
        );
        click(&mut app, button);
        let run = app.world().resource::<FrontistrRunState>();
        assert!(
            run.is_running() && run.original_directory.is_none(),
            "{} {}",
            run.status_label(),
            run.log_label()
        );
        let msh = hecmw::load_mesh_project(out.join("block.msh")).unwrap();
        assert!(msh.import_issues.is_empty());
        assert_eq!(msh.mesh.absolute_zero, radiation.then_some(-273.16));
        assert_eq!(msh.materials, before.materials);
        assert_eq!(msh.mesh.surface_sets[0].name, "TOP");
        let cnt = hecmw::load_cnt_file(out.join("block.cnt"), &msh.mesh, 0).unwrap();
        assert!(cnt.import_issues.is_empty(), "{:?}", cnt.import_issues);
        let mut tables = msh.amplitudes;
        tables.extend(cnt.amplitudes);
        assert_eq!(tables, before.amplitudes);
        let solver = cnt.solver.unwrap();
        assert_eq!(
            solver.initial_temperatures,
            before.solver.initial_temperatures
        );
        assert_eq!(solver.fixed_temperatures, before.solver.fixed_temperatures);
        assert_eq!(solver.heat, before.solver.heat);
        assert_eq!(solver.heat_timepoints, before.solver.heat_timepoints);
        assert_eq!(solver.heat_exchanges, before.solver.heat_exchanges);
        assert_eq!(solver.heat_fluxes, before.solver.heat_fluxes);
        wait_until(&mut app, 60, |world| {
            let run = world.resource::<FrontistrRunState>();
            let status = &world.resource::<SolveResultsState>().status;
            assert!(
                run.is_running()
                    || (run.completed_results().is_some() && !status.starts_with("Could not")),
                "{status} {}",
                run.log_label()
            );
            *world.resource::<SidebarPage>() == SidebarPage::Results
        });
        let frames = &app.world().resource::<FemResultSet>().by_mesh[0];
        let expected: &[(u32, f64)] = match (intervals, edit) {
            (true, false) => &[
                (0, 0.),
                (1, 0.125),
                (2, 0.375),
                (3, 0.5),
                (4, 0.625),
                (5, 0.875),
                (6, 1.),
            ],
            (true, true) => &[(0, 0.), (1, 0.25), (2, 0.5), (4, 0.75), (5, 1.)],
            _ => &[(0, 0.), (1, 0.1), (2, 0.2), (3, 0.3), (4, 0.4)],
        };
        assert_eq!(frames.len(), expected.len());
        let mut worst = 0.0_f64;
        for (frame, &(i, time)) in frames.iter().zip(expected) {
            assert_eq!(frame.step, i);
            assert!((frame.time - time as f32).abs() < 1e-6);
            let Some(ResultField::NodeScalar { values, .. }) = frame
                .fields
                .iter()
                .find(|f| f.name().eq_ignore_ascii_case("TEMPERATURE"))
            else {
                panic!("missing temperature")
            };
            assert_eq!(values.len(), 8);
            let read = |dir: &Path| {
                let text = fs::read_to_string(dir.join(format!("block.res.0.{i}"))).unwrap();
                let t: f64 = text
                    .split_once("TOTALTIME")
                    .unwrap()
                    .1
                    .split_whitespace()
                    .next()
                    .unwrap()
                    .parse()
                    .unwrap();
                assert!((t - time).abs() < 1e-10);
                let mut tokens = text.split_once("TEMPERATURE").unwrap().1.split_whitespace();
                let mut map = std::collections::HashMap::new();
                while let Some(id) = tokens.next() {
                    let t = tokens.next().unwrap().parse::<f64>().unwrap();
                    assert!(map.insert(id.parse::<u32>().unwrap(), t).is_none());
                }
                assert_eq!(map.len(), 8);
                map
            };
            let a = read(baseline.path());
            let b = read(out);
            if sflux {
                // Unit cube, capacity 20, beta=1. Integrate the two signed face loads.
                let energy: f64 = (1..=i).map(|k| 0.1 * (80. + 5. * k as f64)).sum();
                let mean = 35. + energy * if edit { 1.5 } else { 1. } / 20.;
                assert!((b.values().sum::<f64>() / 8. - mean).abs() < 1e-8);
            }
            if fixtemp && i > 0 {
                let lower = if edit { [52.,64.,200./3.,60.] } else { [45.,60.,52.5,45.] };
                assert!((b[&1] - lower[i as usize-1]).abs() < 1e-8);
                assert!((b[&5] - (40. - time * if edit {40.} else {50.})).abs() < 1e-8);
                assert!((b[&6] - (40. + time * if edit {25.} else {0.})).abs() < 1e-8);
            }
            for (node, &loaded) in msh.mesh.nodes.iter().zip(values.iter()) {
                let id = node.id.0;
                let err = (a[&id] - b[&id]).abs();
                assert!(err < 1e-8, "step {i} node {id} error {err}");
                worst = worst.max(err);
                assert_eq!(loaded, b[&id] as f32);
                if i == 0 {
                    assert_eq!(
                        loaded,
                        solver.initial_temperatures[usize::from(id > 4)].temperature as f32
                    );
                }
            }
            if i == expected.last().unwrap().0 {
                println!(
                    "edited={edit} frames={} nodes=8 final temperatures={} / {} max error={worst:e}",
                    frames.len(),
                    b[&1],
                    b[&5]
                );
            }
        }
    }
}

#[test]
#[ignore = "Requires installed FrontISTR"]
fn installed_thermal_stress() {
    let input = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../hecmw/tests/fixtures")
        .join("thermal_stress");
    for edit in [false, true] {
        check_thermal_stress(&input, edit, false, None);
    }
}

#[test]
#[ignore = "Requires installed FrontISTR and BEVYISTR_TUTORIAL_DIR"]
fn installed_thermal_stress_f361() {
    let tutorial = std::env::var_os("BEVYISTR_TUTORIAL_DIR").unwrap();
    let source = Path::new(&tutorial).join("../tests/feature/analysis/static/exF");
    let input = tempfile::tempdir().unwrap();
    for ext in ["cnt", "msh"] {
        std::fs::copy(
            source.join(format!("F361.{ext}")),
            input.path().join(format!("block.{ext}")),
        )
        .unwrap();
    }
    std::fs::write(
        input.path().join("hecmw_ctrl.dat"),
        "!MESH, NAME=fstrMSH, TYPE=HECMW-ENTIRE\n block.msh\n\
         !CONTROL, NAME=fstrCNT\n block.cnt\n\
         !RESULT, NAME=fstrRES, IO=OUT\n block.res\n",
    )
    .unwrap();
    check_thermal_stress(input.path(), false, true, None);
}

#[test]
#[ignore = "Requires installed FrontISTR"]
fn installed_thermal_stress_readresult() {
    use std::fs;
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../hecmw/tests/fixtures");
    let heat = tempfile::tempdir().unwrap();
    let input = fixtures.join("stress_readresult");
    let (mut app, button, _) = load_workflow_project(
        &fixtures.join("heat_sflux"), heat.path(), "block", installed_run(SolverLaunchMode::Direct),
    );
    click(&mut app, button);
    wait_until(&mut app, 60, |world| {
        let run = world.resource::<FrontistrRunState>();
        assert!(run.original_directory.is_none());
        assert!(run.is_running() || run.completed_results().is_some(), "{}", run.log_label());
        *world.resource::<SidebarPage>() == SidebarPage::Results
    });
    let first = input.join("heat.res.0.1");
    let original = fs::read(&first).unwrap();
    check_thermal_stress(&input, false, false, Some(&first));
    let last = heat.path().join("block.res.0.4");
    let snapshot = fs::read(&last).unwrap();
    check_thermal_stress(&input, true, false, Some(&last));
    assert_eq!(fs::read(first).unwrap(), original);
    assert_eq!(fs::read(last).unwrap(), snapshot);
}

fn check_thermal_stress(input: &Path, edit: bool, f361: bool, heat_file: Option<&Path>) {
    use std::fs;
    let baseline = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();
    let out = output.path();
    for name in ["block.msh", "hecmw_ctrl.dat"] {
        fs::copy(input.join(name), baseline.path().join(name)).unwrap();
    }
    let mut control = fs::read_to_string(input.join("block.cnt")).unwrap();
    if let Some(path) = heat_file {
        fs::copy(path, baseline.path().join("heat.res.0.1")).unwrap();
    } else if edit {
        control = control
            .replace("\r\n", "\n")
            .replace("!REFTEMP\n20", "!REFTEMP\n10")
            .replace("ALL,20", "ALL,10")
            .replace("UPPER,120", "UPPER,150");
        let path = baseline.path().join("block.msh");
        let raw = fs::read_to_string(&path)
            .unwrap()
            .replace("1.2e-5", "1.4e-5");
        fs::write(path, raw).unwrap();
    }
    fs::write(baseline.path().join("block.cnt"), control).unwrap();
    let direct = std::process::Command::new(
        std::env::var_os("FRONTISTR_EXECUTABLE").unwrap_or_else(|| "fistr1".into()),
    )
    .args(["-t", "1"])
    .current_dir(baseline.path())
    .output()
    .unwrap();
    assert!(
        direct.status.success()
            && String::from_utf8_lossy(&direct.stdout).contains("FrontISTR Completed")
    );
    let (mut app, button, _) =
        load_workflow_project(input, out, "block", installed_run(SolverLaunchMode::Direct));
    if edit {
        if let Some(path) = heat_file {
            crate::solver_editor::dynamic_tests::edit_heat_result(&mut app, path);
        } else {
            crate::solver_editor::dynamic_tests::edit_thermal_stress(&mut app);
        }
    }
    let before = app.world().resource::<AnalysisSetup>().clone();
    assert!(
        before.import_issues.is_empty(),
        "{:?}",
        before.import_issues
    );
    click(&mut app, button);
    let run = app.world().resource::<FrontistrRunState>();
    assert!(
        run.is_running() && run.original_directory.is_none(),
        "{} {}",
        run.status_label(),
        run.log_label()
    );
    let msh = hecmw::load_mesh_project(out.join("block.msh")).unwrap();
    assert!(msh.import_issues.is_empty());
    let cnt = hecmw::load_cnt_file(out.join("block.cnt"), &msh.mesh, 0).unwrap();
    assert!(cnt.import_issues.is_empty(), "{:?}", cnt.import_issues);
    let solver = cnt.solver.unwrap();
    assert_eq!(solver.temperature_result, before.solver.temperature_result);
    if let Some(path) = heat_file {
        assert!(solver.temperature_result.is_some() && solver.applied_temperatures.is_empty());
        let ctrl = hecmw::load_hecmw_ctrl(out.join("hecmw_ctrl.dat")).unwrap();
        assert!(ctrl.import_issues.is_empty());
        let staged = ctrl.settings.temperature_file.unwrap();
        assert_eq!(staged.parent(), Some(out));
        assert_eq!(fs::read(staged).unwrap(), fs::read(path).unwrap());
    }
    assert_eq!(
        solver.reference_temperature,
        Some(if edit && heat_file.is_none() { 10. } else { 20. })
    );
    assert_eq!(
        solver.applied_temperatures,
        before.solver.applied_temperatures
    );
    assert_eq!(
        solver.initial_temperatures,
        before.solver.initial_temperatures
    );
    assert_eq!(
        msh.materials[0].expansion,
        Some(if f361 {
            1e-5
        } else if edit && heat_file.is_none() {
            1.4e-5
        } else {
            1.2e-5
        })
    );
    wait_until(&mut app, 60, |world| {
        let run = world.resource::<FrontistrRunState>();
        let status = &world.resource::<SolveResultsState>().status;
        assert!(
            run.is_running()
                || (run.completed_results().is_some() && !status.starts_with("Could not")),
            "{status} {}",
            run.log_label()
        );
        *world.resource::<SidebarPage>() == SidebarPage::Results
    });
    let frames = &app.world().resource::<FemResultSet>().by_mesh[0];
    // F361 includes unused nodes. FrontISTR emits only element nodes in RES.
    let used: std::collections::HashSet<_> = msh.mesh.elements.iter()
        .flat_map(|el| el.nodes.iter().copied()).collect();
    let raw = fs::read_to_string(baseline.path().join("block.res.0.1")).unwrap();
    let expected = hecmw::native_result::NativeResult::parse(&raw).unwrap()
        .step_for_mesh(&msh.mesh, 1).unwrap();
    let loaded = frames.last().unwrap();
    let read = |dir: &Path| {
        let raw = fs::read_to_string(dir.join("block.res.0.1")).unwrap();
        let (_, data) = raw.split_once("NodalMISES").unwrap();
        data.split_whitespace()
            .map(|v| v.parse::<f64>().unwrap())
            .collect::<Vec<_>>()
    };
    let reference = read(baseline.path());
    let actual = read(out);
    assert_eq!(actual.len(), used.len() * 11);
    assert_eq!(actual.len(), reference.len());
    let mut worst = [0.0_f64; 3];
    for (a, b) in actual.chunks_exact(11).zip(reference.chunks_exact(11)) {
        assert_eq!(a[0], b[0]);
        for j in 1..=10 {
            let k = match j {
                1..=3 => 0,
                4..=9 => 1,
                _ => 2,
            };
            let diff = (a[j] - b[j]).abs();
            assert!(
                diff < 1e-8,
                "edit={edit} node={} column={j}: {} vs {}",
                a[0],
                a[j],
                b[j]
            );
            worst[k] = worst[k].max(diff);
        }
    }
    if f361 {
        assert_eq!(used.len(), 99);
        println!(
            "F361 nodes={} max errors [disp,stress,mises]={worst:?}",
            used.len()
        );
    } else {
        assert!(actual[10] > 1.);
        assert!(actual[47].abs() > 1e-6);
        println!(
            "edit={edit} node5 uz={} node1 mises={} max errors [disp,stress,mises]={worst:?}",
            actual[47], actual[10]
        );
    }
    assert_eq!(loaded.fields.len(), expected.fields.len());
    for field in &expected.fields {
        let actual = loaded.field_by_name(field.name()).unwrap();
        let bits = |field: &ResultField| -> Vec<u32> {
            match field {
                ResultField::NodeVector { values, .. } => values.iter()
                    .flat_map(|v| v.to_array().map(f32::to_bits)).collect(),
                ResultField::NodeScalar { values, .. } => values.iter().map(|v| v.to_bits()).collect(),
                _ => panic!("unexpected element result"),
            }
        };
        // Bit comparison also verifies the NaN markers on unused nodes.
        assert_eq!(bits(actual), bits(field), "{}", field.name());
    }
}

#[test]
#[ignore = "Requires installed FrontISTR"]
fn installed_thermal_stress_series() {
    use std::fs;
    let input = Path::new(env!("CARGO_MANIFEST_DIR")).join("../hecmw/tests/fixtures/stress_series");
    for edit in [false, true] {
        let baseline = tempfile::tempdir().unwrap();
        let output = tempfile::tempdir().unwrap();
        let out = output.path();
        for name in [
            "block.msh",
            "hecmw_ctrl.dat",
            "heat.res.0.1",
            "heat.res.0.2",
            "heat.res.0.3",
            "heat.res.0.4",
        ] {
            fs::copy(input.join(name), baseline.path().join(name)).unwrap();
        }
        let mut cnt = fs::read_to_string(input.join("block.cnt")).unwrap();
        if edit {
            cnt = cnt.replace(
                "READRESULT=4,SSTEP=2,INTERVAL=2,READTYPE=STEP",
                "READRESULT=3,SSTEP=1,INTERVAL=3,READTYPE=TIME",
            );
        }
        fs::write(baseline.path().join("block.cnt"), cnt).unwrap();
        let direct = std::process::Command::new(
            std::env::var_os("FRONTISTR_EXECUTABLE").unwrap_or_else(|| "fistr1".into()),
        )
        .args(["-t", "1"])
        .current_dir(baseline.path())
        .output()
        .unwrap();
        assert!(
            direct.status.success()
                && String::from_utf8_lossy(&direct.stdout).contains("FrontISTR Completed")
        );
        let (mut app, button, _) = load_workflow_project(
            &input,
            out,
            "block",
            installed_run(SolverLaunchMode::Direct),
        );
        if edit {
            crate::solver_editor::dynamic_tests::edit_temperature_series(&mut app);
        }
        let before = app.world().resource::<AnalysisSetup>().clone();
        assert!(
            before.import_issues.is_empty(),
            "{:?}",
            before.import_issues
        );
        click(&mut app, button);
        let run = app.world().resource::<FrontistrRunState>();
        assert!(
            run.is_running() && run.original_directory.is_none(),
            "{} {}",
            run.status_label(),
            run.log_label()
        );
        let msh = hecmw::load_mesh_project(out.join("block.msh")).unwrap();
        let cnt = hecmw::load_cnt_file(out.join("block.cnt"), &msh.mesh, 0).unwrap();
        assert!(
            msh.import_issues.is_empty() && cnt.import_issues.is_empty(),
            "{:?}",
            cnt.import_issues
        );
        let solver = cnt.solver.unwrap();
        assert_eq!(solver.temperature_result, before.solver.temperature_result);
        assert_eq!(solver.nonlinear_steps, before.solver.nonlinear_steps);
        let r = solver.temperature_result.unwrap();
        assert_eq!(r.by_time(), edit);
        let ctrl = hecmw::load_hecmw_ctrl(out.join("hecmw_ctrl.dat")).unwrap();
        assert!(ctrl.import_issues.is_empty());
        let first = ctrl.settings.temperature_file.unwrap();
        for n in 1..=4 {
            let staged = first.with_extension(n.to_string());
            if if edit { n <= 3 } else { n % 2 == 0 } {
                assert_eq!(
                    fs::read(staged).unwrap(),
                    fs::read(input.join(format!("heat.res.0.{n}"))).unwrap()
                );
            } else {
                assert!(!staged.exists());
            }
        }
        wait_until(&mut app, 60, |world| {
            let run = world.resource::<FrontistrRunState>();
            assert!(
                run.is_running() || run.completed_results().is_some(),
                "{}",
                run.log_label()
            );
            *world.resource::<SidebarPage>() == SidebarPage::Results
        });
        let frames = &app.world().resource::<FemResultSet>().by_mesh[0];
        assert_eq!(frames.len(), 5);
        for (i, frame) in frames.iter().enumerate() {
            let step = i as u32;
            assert!((frame.time - 0.075 * step as f32).abs() < 1e-6);
            let name = format!("block.res.0.{step}");
            let reference = fs::read_to_string(baseline.path().join(&name)).unwrap();
            let actual = fs::read_to_string(out.join(name)).unwrap();
            let expected = hecmw::native_result::NativeResult::parse(&reference)
                .unwrap()
                .step_for_mesh(&msh.mesh, step)
                .unwrap();
            assert_eq!(frame.step, step);
            assert_eq!(frame.time, expected.time);
            let data = |raw: &str| {
                raw.split_once("NodalMISES")
                    .unwrap()
                    .1
                    .split_whitespace()
                    .map(|v| v.parse::<f64>().unwrap())
                    .collect::<Vec<_>>()
            };
            let a = data(&actual);
            let b = data(&reference);
            assert_eq!(a.len(), 88);
            assert_eq!(a.len(), b.len());
            let mut worst = [0.0_f64; 3];
            for (x, y) in a.chunks_exact(11).zip(b.chunks_exact(11)) {
                assert_eq!(x[0], y[0]);
                for j in 1..11 {
                    let k = match j {
                        1..=3 => 0,
                        4..=9 => 1,
                        _ => 2,
                    };
                    let diff = (x[j] - y[j]).abs();
                    assert!(
                        diff < 1e-8,
                        "step={step}, node={}, column={j}: {diff}",
                        x[0]
                    );
                    worst[k] = worst[k].max(diff);
                }
            }
            println!(
                "TIME={edit} step={step} t={} uz5={} mises1={} errors={worst:?}",
                frame.time, a[47], a[10]
            );
            assert_eq!(frame.fields, expected.fields);
        }
    }
}

#[test]
#[ignore = "Requires FrontISTR, partitioner and MPI launcher"]
fn installed_thermal_stress_mpi() {
    use std::{fs, process::Command};
    let fixtures =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../hecmw/tests/fixtures/mpi_temperature");
    let prepare = |name: &str| {
        let dir = tempfile::tempdir().unwrap();
        for file in [
            "block.msh",
            "block.cnt",
            "hecmw_ctrl.dat",
            "hecmw_part_ctrl.dat",
        ] {
            fs::copy(fixtures.join(name).join(file), dir.path().join(file)).unwrap();
        }
        dir
    };
    let solve = |dir: &Path| {
        let run = |cmd: &mut Command| {
            let output = cmd.current_dir(dir).output().unwrap();
            let log = String::from_utf8_lossy(&output.stdout).to_string()
                + &String::from_utf8_lossy(&output.stderr);
            assert!(output.status.success(), "{log}");
            log
        };
        run(&mut Command::new(
            std::env::var_os("FRONTISTR_PARTITIONER").unwrap(),
        ));
        let log = run(
            Command::new(std::env::var_os("FRONTISTR_MPI_LAUNCHER").unwrap())
                .args(["-n", "2"])
                .arg(std::env::var_os("FRONTISTR_EXECUTABLE").unwrap())
                .args(["-t", "1"]),
        );
        assert!(log.contains("FrontISTR Completed"), "{log}");
    };
    let heat = prepare("heat");
    solve(heat.path());
    let gui_heat = tempfile::tempdir().unwrap();
    let (mut app, button, _) = load_workflow_project(
        &fixtures.join("heat"), gui_heat.path(), "block", installed_run(SolverLaunchMode::Mpi),
    );
    click(&mut app, button);
    wait_until(&mut app, 60, |world| {
        let run = world.resource::<FrontistrRunState>();
        assert!(run.original_directory.is_none());
        assert!(run.is_running() || run.completed_results().is_some(),
            "{} {}", run.status_label(), run.log_label());
        *world.resource::<SidebarPage>() == SidebarPage::Results
    });
    assert_eq!(app.world().resource::<FemResultSet>().by_mesh[0].len(), 5);
    let mut max_heat_error = 0.0_f64;
    for step in 0..=4 {
        for rank in 0..2 {
            let file = format!("fstrRES/STEP{step}/TRUNK{rank}/heat.res.{rank}.{step}");
            let read = |dir: &Path| {
                fs::read_to_string(dir.join(&file)).unwrap().split_once("TEMPERATURE").unwrap().1
                    .split_whitespace().map(|v| v.parse::<f64>().unwrap()).collect::<Vec<_>>()
            };
            let a = read(heat.path());
            let b = read(gui_heat.path());
            assert_eq!(a.len(), 32);
            assert_eq!(a.len(), b.len());
            for (x, y) in a.chunks_exact(2).zip(b.chunks_exact(2)) {
                assert_eq!(x[0], y[0]);
                let diff = (x[1] - y[1]).abs();
                assert!(diff < 1e-8, "{file} node {}: {diff}", x[0]);
                max_heat_error = max_heat_error.max(diff);
            }
        }
    }
    println!("MPI 2 heat frames=5 max absolute temperature error={max_heat_error}");
    for (time, layout) in [
        (false, "ON,LIMIT=1"),
        (true, "ON,LIMIT=1"),
        (true, "OFF"),
        (true, "ON"),
    ] {
        let source = prepare("stress");
        let input = source.path();
        let output = tempfile::tempdir().unwrap();
        let out = output.path();
        for step in 1..=4 {
            for rank in 0..2 {
                let name = format!("STEP{step}/TRUNK{rank}/heat.res.{rank}.{step}");
                let path = input.join("fstrTEMP").join(&name);
                fs::create_dir_all(path.parent().unwrap()).unwrap();
                fs::copy(heat.path().join("fstrRES").join(name), path).unwrap();
            }
        }
        let (mut app, button, _) =
            load_workflow_project(input, out, "block", installed_run(SolverLaunchMode::Mpi));
        if time {
            let cnt = input.join("block.cnt");
            fs::write(
                &cnt,
                fs::read_to_string(&cnt).unwrap().replace(
                    "READRESULT=4,SSTEP=2,INTERVAL=2,READTYPE=STEP",
                    "READRESULT=3,SSTEP=1,INTERVAL=3,READTYPE=TIME",
                ),
            )
            .unwrap();
            crate::solver_editor::dynamic_tests::edit_mpi_temperature(
                &mut app,
                &gui_heat.path().join("fstrRES/STEP2/TRUNK1/heat.res.1.2"),
                layout,
            );
        }
        solve(input);
        let before = app.world().resource::<AnalysisSetup>().clone();
        assert!(
            before.import_issues.is_empty(),
            "{:?}",
            before.import_issues
        );
        click(&mut app, button);
        let run = app.world().resource::<FrontistrRunState>();
        assert!(
            run.is_running() && run.original_directory.is_none(),
            "{} {}",
            run.status_label(),
            run.log_label()
        );
        let msh = hecmw::load_mesh_project(out.join("block.msh")).unwrap();
        let cnt = hecmw::load_cnt_file(out.join("block.cnt"), &msh.mesh, 0).unwrap();
        let ctrl = hecmw::load_hecmw_ctrl(out.join("hecmw_ctrl.dat")).unwrap();
        assert!(
            ctrl.import_issues.is_empty()
                && msh.import_issues.is_empty()
                && cnt.import_issues.is_empty()
        );
        assert_eq!(
            ctrl.settings.subdirectory_limit(),
            match layout {
                "ON" => Some(5000),
                "OFF" => None,
                _ => Some(1),
            }
        );
        assert_eq!(
            ctrl.settings.restart_files[0].header,
            if time { "newstate" } else { "state" }
        );
        let spec = cnt.solver.unwrap().temperature_result.unwrap();
        assert_eq!(Some(spec), before.solver.temperature_result);
        assert_eq!(spec.by_time(), time);
        wait_until(&mut app, 60, |world| {
            let run = world.resource::<FrontistrRunState>();
            assert!(
                run.is_running() || run.completed_results().is_some(),
                "{} {}",
                run.status_label(),
                run.log_label()
            );
            *world.resource::<SidebarPage>() == SidebarPage::Results
        });
        let frames = &app.world().resource::<FemResultSet>().by_mesh[0];
        assert_eq!(frames.len(), 5);
        let owners = hecmw::distributed_nodes::read_partition_owners(&[
            input.join("MESH/TRUNK0/parts.0"),
            input.join("MESH/TRUNK1/parts.1"),
        ])
        .unwrap();
        let mut worst = [0.0_f64; 3];
        for (step, frame) in frames.iter().enumerate() {
            let files = [0, 1].map(|rank| {
                input.join(format!(
                    "fstrRES/STEP{step}/TRUNK{rank}/block.res.{rank}.{step}"
                ))
            });
            let reference = hecmw::distributed_nodes::read_partitioned_step(
                &[files[0].as_path(), files[1].as_path()],
                Some(&owners),
            )
            .unwrap()
            .step_for_mesh(&msh.mesh, step as u32)
            .unwrap();
            assert_eq!(frame.fields, reference.fields);
            assert_eq!(frame.step, step as u32);
            assert!((frame.time - step as f32 * 0.075).abs() < 1e-6);
            for rank in 0..2 {
                let name = format!("fstrRES/STEP{step}/TRUNK{rank}/block.res.{rank}.{step}");
                let data = |path: std::path::PathBuf| {
                    fs::read_to_string(path)
                        .unwrap()
                        .split_once("NodalMISES")
                        .unwrap()
                        .1
                        .split_whitespace()
                        .map(|v| v.parse::<f64>().unwrap())
                        .collect::<Vec<_>>()
                };
                let a = data(input.join(&name));
                let b = data(out.join(match layout {
                    "OFF" => format!("block.res.{rank}.{step}"),
                    "ON" => format!("fstrRES/STEP{step}/block.res.{rank}.{step}"),
                    _ => name,
                }));
                assert_eq!(a.len(), b.len());
                assert_eq!(a.len(), 16 * 11);
                for (x, y) in a.chunks_exact(11).zip(b.chunks_exact(11)) {
                    assert_eq!(x[0], y[0]);
                    for j in 1..11 {
                        let k = match j {
                            1..=3 => 0,
                            4..=9 => 1,
                            _ => 2,
                        };
                        let diff = (x[j] - y[j]).abs();
                        assert!(diff < 1e-8, "{step}/{rank}/{j}: {diff}");
                        worst[k] = worst[k].max(diff);
                    }
                }
            }
        }
        if !time {
            let verify = || {
                hecmw::project_writer::temperature_series::verify_partitions(
                    out,
                    ctrl.distributed_mesh_path.as_deref().unwrap(),
                    2,
                )
            };
            let file = out.join("fstrTEMP/STEP2/TRUNK0/bevyistr_temperature_1.res.0.2");
            let text = fs::read_to_string(&file).unwrap();
            let mut lines: Vec<_> = text.lines().collect();
            let start = lines
                .iter()
                .position(|s| s.trim() == "TEMPERATURE")
                .unwrap()
                + 1;
            lines.swap(start, start + 2);
            fs::write(&file, lines.join("\n")).unwrap();
            assert!(verify().unwrap_err().contains("node order"));
            fs::remove_file(file).unwrap();
            assert!(verify().unwrap_err().contains("Incomplete"));
        }
        println!(
            "MPI 2 SUBDIR={layout} TIME={time} frames=5 max abs [disp,stress,mises]={worst:?}"
        );
    }
}

#[test]
#[ignore = "Requires FrontISTR, partitioner and MPI launcher"]
fn installed_restart_stop_resume() {
    use std::{fs, process::Command};
    let fixtures =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../hecmw/tests/fixtures/mpi_temperature/heat");
    for mode in [SolverLaunchMode::Direct, SolverLaunchMode::Mpi] {
        let mpi = mode == SolverLaunchMode::Mpi;
        let ranks = if mpi { 2 } else { 1 };
        let baseline = tempfile::tempdir().unwrap();
        let input = baseline.path();
        let interrupted = tempfile::tempdir().unwrap();
        let saved = interrupted.path();
        let resumed = tempfile::tempdir().unwrap();
        let out = resumed.path();
        for name in ["block.msh", "hecmw_ctrl.dat", "hecmw_part_ctrl.dat"] {
            fs::copy(fixtures.join(name), input.join(name)).unwrap();
        }
        let cnt = fs::read_to_string(fixtures.join("block.cnt"))
            .unwrap()
            .replace("0.1,0.4", "0.0001220703125,1.0")
            .replace("!WRITE,RESULT", "!WRITE,RESULT,FREQUENCY=1024");
        fs::write(input.join("block.cnt"), cnt).unwrap();
        if !mpi {
            fs::write(input.join("hecmw_ctrl.dat"),"!MESH,NAME=fstrMSH,TYPE=HECMW-ENTIRE\n block.msh\n!CONTROL,NAME=fstrCNT\n block.cnt\n!RESULT,NAME=fstrRES,IO=OUT\n heat.res\n").unwrap();
        }
        let exe = std::env::var_os("FRONTISTR_EXECUTABLE").unwrap();
        let mut cmd = if mpi {
            let status = Command::new(std::env::var_os("FRONTISTR_PARTITIONER").unwrap())
                .current_dir(input)
                .output()
                .unwrap();
            assert!(status.status.success());
            let mut c = Command::new(std::env::var_os("FRONTISTR_MPI_LAUNCHER").unwrap());
            c.args(["-n", "2"]).arg(&exe);
            c
        } else {
            Command::new(&exe)
        };
        let log = cmd.args(["-t", "1"]).current_dir(input).output().unwrap();
        assert!(
            log.status.success()
                && String::from_utf8_lossy(&log.stdout).contains("FrontISTR Completed")
        );
        let state = |rank| {
            if mpi {
                format!("restart-out/TRUNK{rank}/state.{rank}")
            } else {
                format!("state.{rank}")
            }
        };
        let result = |rank, step| {
            if mpi {
                format!("fstrRES/STEP{step}/TRUNK{rank}/heat.res.{rank}.{step}")
            } else {
                format!("heat.res.{rank}.{step}")
            }
        };
        let (mut app, button, stop) =
            load_workflow_project(input, saved, "block", installed_run(mode));
        crate::solver_editor::dynamic_tests::edit_restart(&mut app, None);
        click(&mut app, button);
        wait_until(&mut app, 60, |world| {
            let run = world.resource::<FrontistrRunState>();
            assert!(
                run.is_running(),
                "{} {}",
                run.status_label(),
                run.log_label()
            );
            (0..ranks).all(|rank| fs::metadata(saved.join(state(rank))).is_ok_and(|m| m.len() > 48))
        });
        click(&mut app, stop);
        wait_until(&mut app, 20, |w| {
            !w.resource::<FrontistrRunState>().is_running()
        });
        assert_eq!(
            app.world().resource::<FrontistrRunState>().phase,
            SolverRunPhase::Stopped
        );
        drop(app);
        let snapshots = (0..ranks)
            .map(|rank| fs::read(saved.join(state(rank))).unwrap())
            .collect::<Vec<_>>();
        let offset = 2 * size_of::<usize>() + 4;
        let step = i32::from_ne_bytes(snapshots[0][offset..offset + 4].try_into().unwrap());
        assert!(step > 0 && step < 8192);
        println!("ranks={ranks} interrupted after checkpoint {step}");
        let (mut app, button, _) = load_workflow_project(saved, out, "block", installed_run(mode));
        assert_eq!(
            app.world()
                .resource::<AnalysisSetup>()
                .solver
                .restart
                .unwrap()
                .frequency,
            Some(1024)
        );
        crate::solver_editor::dynamic_tests::edit_restart(&mut app, Some(saved));
        click(&mut app, button);
        wait_until(&mut app, 90, |world| {
            let run = world.resource::<FrontistrRunState>();
            assert!(run.original_directory.is_none());
            assert!(
                run.is_running() || run.completed_results().is_some(),
                "{} {}",
                run.status_label(),
                run.log_label()
            );
            *world.resource::<SidebarPage>() == SidebarPage::Results
        });
        let msh = hecmw::load_mesh_project(out.join("block.msh")).unwrap();
        let cnt = hecmw::load_cnt_file(out.join("block.cnt"), &msh.mesh, 0).unwrap();
        let ctrl = hecmw::load_hecmw_ctrl(out.join("hecmw_ctrl.dat")).unwrap();
        assert!(
            msh.import_issues.is_empty()
                && cnt.import_issues.is_empty()
                && ctrl.import_issues.is_empty()
        );
        assert_eq!(
            ctrl.settings.restart_files[0].io,
            fem_core::RestartIo::InOut
        );
        let r = cnt.solver.unwrap().restart.unwrap();
        assert_eq!((r.frequency, r.version), (Some(-1024), Some(6)));
        let frames = &app.world().resource::<FemResultSet>().by_mesh[0];
        assert_eq!(frames.last().unwrap().step, 8192);
        let mut worst = 0.0_f64;
        for rank in 0..ranks {
            assert_eq!(
                fs::read(saved.join(state(rank))).unwrap(),
                snapshots[rank as usize]
            );
            assert!(!out.join(result(rank, 0)).exists());
            for n in (1024..=8192).step_by(1024) {
                let file = result(rank, n);
                let dir = if n <= step { saved } else { out };
                let data = |path: &Path| {
                    fs::read_to_string(path.join(&file))
                        .unwrap()
                        .split_once("TEMPERATURE")
                        .unwrap()
                        .1
                        .split_whitespace()
                        .map(|s| s.parse::<f64>().unwrap())
                        .collect::<Vec<_>>()
                };
                let a = data(input);
                let b = data(dir);
                assert_eq!(a.len(), if mpi { 32 } else { 40 });
                assert_eq!(a.len(), b.len());
                for (x, y) in a.chunks_exact(2).zip(b.chunks_exact(2)) {
                    assert_eq!(x[0], y[0]);
                    let diff = (x[1] - y[1]).abs();
                    assert!(diff < 1e-8, "{file} node {} error={diff}", x[0]);
                    worst = worst.max(diff);
                }
            }
        }
        println!(
            "ranks={ranks} resumed frames={} final={} max temperature error={worst}",
            frames.len(),
            frames.last().unwrap().time
        );
    }
}

#[path = "structural_restart_tests.rs"]
mod structural_restart;
