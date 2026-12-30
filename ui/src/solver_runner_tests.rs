use crate::ButtonInteraction;
use super::*;
use bevy::{asset::AssetPlugin, scene::ScenePlugin};

#[path = "solve_results_tests.rs"]
mod solve_results_tests;

#[path = "solver_workflow_tests.rs"]
mod solver_workflow_tests;

#[test]
fn disconnected_worker_releases_running_state_and_allows_retry_preparation() {
    let dir = tempfile::tempdir().unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    tx.send(SolverProcessEvent::Output(
        ProcessOutputStream::Stderr,
        "last diagnostic".into(),
    ))
    .unwrap();
    drop(tx);
    let mut state = FrontistrRunState::default();
    state.register_export(dir.path().into(), "model".into());
    state.phase = SolverRunPhase::Running;
    state.process = Some(SolverProcessHandle::for_test(rx));
    state.started_at = Some(Instant::now());
    state.stop_requested = true;
    state.results_source = Some(
        crate::run_results::RunResultSource::capture(dir.path(), "model", 1, 0).unwrap(),
    );
    state.poll();
    assert_eq!(state.phase, SolverRunPhase::Failed);
    assert!(!state.is_running());
    assert!(state.process.is_none());
    assert!(state.started_at.is_none());
    assert!(!state.stop_requested);
    assert!(state.completed_results().is_none());
    assert!(state.message.contains("stopped unexpectedly"));
    assert!(
        state.log_lines.iter().any(|line| line.contains("last diagnostic"))
    );
    assert!(
        state
            .prepare_inputs(
                &FemModel::demo_hex8(),
                &AnalysisSetup::default(),
                "model",
                |_| panic!("existing output folder should be reused"),
            )
            .unwrap()
    );
    assert_eq!(state.phase, SolverRunPhase::Ready);
    assert!(state.results_source.is_none());
    assert_eq!(state.project().unwrap().directory, dir.path());
}

#[test]
fn export_target_controls_ready_state_and_can_be_cleared() {
    let mut state = FrontistrRunState::default();
    assert_eq!(state.phase, SolverRunPhase::Idle);
    assert!(state.project().is_none());

    state.register_export(PathBuf::from("project"), "model".to_string());
    assert_eq!(state.phase, SolverRunPhase::Ready);
    assert_eq!(state.project().unwrap().stem, "model");

    state.clear_export_target();
    assert_eq!(state.phase, SolverRunPhase::Idle);
    assert!(state.project().is_none());
}

#[test]
fn solver_log_keeps_a_bounded_tail() {
    let mut state = FrontistrRunState::default();
    for index in 0..(MAX_LOG_LINES + 5) {
        state.append_log(ProcessOutputStream::Stdout, format!("line {index}"));
    }

    assert_eq!(state.log_lines.len(), MAX_LOG_LINES);
    assert_eq!(state.log_lines.front().unwrap(), "line 5");
    assert_eq!(
        state.log_lines.back().unwrap(),
        &format!("line {}", MAX_LOG_LINES + 4)
    );
}

#[test]
fn first_run_writes_inputs_without_a_separate_export() {
    let dir = tempfile::tempdir().unwrap();
    let mut state = FrontistrRunState::default();
    assert!(
        state
            .prepare_inputs(
                &FemModel::demo_hex8(),
                &AnalysisSetup::default(),
                "demo",
                |hint| {
                    assert!(hint.is_none());
                    Some(dir.path().into())
                }
            )
            .unwrap()
    );
    for file in ["demo.msh", "demo.cnt", "hecmw_ctrl.dat"] {
        assert!(dir.path().join(file).is_file(), "missing {file}");
    }
    assert_eq!(state.phase, SolverRunPhase::Ready);
    assert_eq!(state.last_output_directory(), Some(dir.path()));
    // This model can run again without another folder dialog.
    assert!(
        state
            .prepare_inputs(
                &FemModel::demo_hex8(),
                &AnalysisSetup::default(),
                "ignored",
                |_| panic!("unexpected picker")
            )
            .unwrap()
    );
    assert_eq!(state.project().unwrap().stem, "demo");
}

#[test]
fn cancelled_first_run_does_not_reuse_the_previous_output_folder() {
    let dir = tempfile::tempdir().unwrap();
    let mut state = FrontistrRunState::from_preferences(&SolverPreferences {
        last_output_directory: Some(dir.path().into()),
        ..default()
    });
    assert!(
        !state
            .prepare_inputs(
                &FemModel::demo_hex8(),
                &AnalysisSetup::default(),
                "demo",
                |hint| {
                    assert_eq!(hint, Some(dir.path()));
                    None
                }
            )
            .unwrap()
    );
    assert!(state.project().is_none());
    assert!(!state.is_running());
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    assert!(state.message.contains("cancelled"));
}

#[test]
fn validation_precedes_the_run_folder_dialog() {
    let mut setup = AnalysisSetup::default();
    setup.solver.substeps = 0;
    let mut state = FrontistrRunState::default();
    assert!(
        state
            .prepare_inputs(&FemModel::demo_hex8(), &setup, "demo", |_| panic!(
                "invalid input should not open picker"
            ))
            .is_err()
    );
    assert!(state.project().is_none());
}

#[test]
fn unsupported_import_blocks_run_even_with_an_existing_export_target() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("heat.cnt");
    std::fs::write(&source, "!SOLUTION, TYPE=HEAT\n!END\n").unwrap();
    let model = FemModel::demo_hex8();
    let mut setup = AnalysisSetup::default();
    hecmw::load_cnt_file(&source, &model.meshes[0], 0)
        .unwrap()
        .merge_into(&mut setup);
    let mut state = FrontistrRunState::default();
    state.register_export(dir.path().into(), "model".into());
    let error = state
        .prepare_inputs(&model, &setup, "demo", |_| {
            panic!("blocked import must not open picker")
        })
        .unwrap_err();
    let PrepareInputsError::Validation(report) = error else {
        panic!("expected an input validation report");
    };
    assert!(report.summary(report.issues.len()).contains("TYPE=HEAT"));
    assert!(!dir.path().join("model.cnt").exists());
    assert!(!state.is_running());
}

#[test]
fn failed_input_write_does_not_remember_a_new_target() {
    let dir = tempfile::tempdir().unwrap();
    let mut state = FrontistrRunState::default();
    let missing = dir.path().join("missing");
    assert!(
        state
            .prepare_inputs(
                &FemModel::demo_hex8(),
                &AnalysisSetup::default(),
                "demo",
                |_| Some(missing)
            )
            .is_err()
    );
    assert!(state.project().is_none());
    assert!(state.last_output_directory().is_none());
}

#[test]
fn run_button_reports_blocked_import_without_starting_or_overwriting_inputs() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("heat.cnt");
    std::fs::write(&source, "!SOLUTION, TYPE=HEAT\n!END\n").unwrap();
    let model = FemModel::demo_hex8();
    let mut setup = AnalysisSetup::default();
    hecmw::load_cnt_file(&source, &model.meshes[0], 0)
        .unwrap()
        .merge_into(&mut setup);
    let previous_input = dir.path().join("model.cnt");
    std::fs::write(&previous_input, "original input").unwrap();
    let mut state = FrontistrRunState::default();
    state.register_export(dir.path().into(), "model".into());
    let mut app = App::new();
    app.insert_resource(state);
    app.insert_resource(model);
    app.insert_resource(setup);
    let button = app.world_mut().spawn((
        RunFrontistrButton,
        ButtonInteraction::Pressed,
        BackgroundColor::default(),
        BorderColor::default(),
    )).id();
    app.add_systems(Update, run_frontistr_button_system);
    app.update();
    let state = app.world().resource::<FrontistrRunState>();
    assert_eq!(state.phase, SolverRunPhase::Blocked);
    assert!(state.status_label().starts_with("Status: Blocked\nNot started:"));
    assert!(state.message.contains("TYPE=HEAT"));
    assert!(state.process.is_none());
    assert!(state.started_at.is_none());
    assert!(state.completed_results().is_none());
    assert_eq!(std::fs::read_to_string(previous_input).unwrap(), "original input");
    *app.world_mut().get_mut::<ButtonInteraction>(button).unwrap() = ButtonInteraction::None;
    app.update();
    assert_eq!(app.world().get::<BackgroundColor>(button).unwrap().0, RUN_NORMAL);

    // Launch errors and worker failures keep the separate Failed state.
    app.world_mut().resource_mut::<FrontistrRunState>()
        .report_error(SolverRunPhase::Failed, "Could not start solver worker");
    assert!(app.world().resource::<FrontistrRunState>().status_label()
        .starts_with("Status: Failed\nCould not start solver worker"));
}

#[test]
fn run_button_is_available_before_export_and_cannot_start_twice() {
    let mut app = App::new();
    app.init_resource::<FrontistrRunState>();
    app.init_resource::<AnalysisSetup>();
    let button = app
        .world_mut()
        .spawn((
            RunFrontistrButton,
            ButtonInteraction::None,
            BackgroundColor::default(),
            BorderColor::default(),
        ))
        .id();
    app.add_systems(Update, run_frontistr_button_system);
    app.update();
    assert_eq!(
        app.world().get::<BackgroundColor>(button).unwrap().0,
        RUN_NORMAL
    );
    app.world_mut().resource_mut::<FrontistrRunState>().phase = SolverRunPhase::Running;
    *app.world_mut().get_mut::<ButtonInteraction>(button).unwrap() = ButtonInteraction::Pressed;
    app.update();
    assert_eq!(
        app.world().get::<BackgroundColor>(button).unwrap().0,
        BUTTON_DISABLED
    );
    assert!(app.world().resource::<FrontistrRunState>().is_running());
}

#[test]
fn mpi_rank_adjustment_is_exact_and_bounded() {
    let mut state = FrontistrRunState::default();
    state.set_launch_mode(SolverLaunchMode::Mpi);
    state.mpi_ranks = 1;

    state.adjust_mpi_ranks(-1);
    assert_eq!(state.mpi_ranks, 1);
    state.adjust_mpi_ranks(7);
    assert_eq!(state.mpi_ranks, 8);
    state.mpi_ranks = 4096;
    state.adjust_mpi_ranks(1);
    assert_eq!(state.mpi_ranks, 4096);
}

#[test]
fn execution_controls_switch_modes_and_freeze_during_a_run() {
    fn spawn_panel(mut commands: Commands) {
        commands
            .spawn(Node::default())
            .with_children(spawn_solver_execution_ui);
    }
    let mut app = App::new();
    app.add_plugins((
        TaskPoolPlugin::default(),
        AssetPlugin::default(),
        ScenePlugin,
    ));
    app.init_resource::<AnalysisSetup>();
    app.insert_resource(FrontistrRunState {
        launch_mode: SolverLaunchMode::Direct,
        mpi_ranks: 2,
        openmp_threads: 1,
        ..default()
    });
    app.add_systems(Startup, spawn_panel);
    app.add_systems(
        Update,
        (
            solver_launch_mode_button_system,
            mpi_rank_adjust_button_system,
            update_mpi_rank_controls_system,
            openmp_thread_adjust_button_system,
            update_openmp_thread_controls_system,
            run_frontistr_button_system,
            stop_frontistr_button_system,
            update_frontistr_run_ui_system,
        )
            .chain(),
    );
    app.update();
    let controls = app
        .world_mut()
        .query_filtered::<Entity, With<MpiRankControls>>()
        .single(app.world())
        .unwrap();
    assert_eq!(
        app.world().get::<Node>(controls).unwrap().display,
        Display::None
    );
    let mpi_button = app
        .world_mut()
        .query::<(Entity, &SolverLaunchModeButton)>()
        .iter(app.world())
        .find(|(_, mode)| mode.0 == SolverLaunchMode::Mpi)
        .unwrap()
        .0;
    *app.world_mut()
        .get_mut::<ButtonInteraction>(mpi_button)
        .unwrap() = ButtonInteraction::Pressed;
    app.update();
    assert_eq!(
        app.world().get::<Node>(controls).unwrap().display,
        Display::Flex
    );
    let increment = app
        .world_mut()
        .query::<(Entity, &MpiRankAdjustButton)>()
        .iter(app.world())
        .find(|(_, delta)| delta.0 == 1)
        .unwrap()
        .0;
    *app.world_mut()
        .get_mut::<ButtonInteraction>(increment)
        .unwrap() = ButtonInteraction::Pressed;
    app.update();
    assert_eq!(app.world().resource::<FrontistrRunState>().mpi_ranks, 3);

    let thread_increment = app
        .world_mut()
        .query::<(Entity, &OpenMpThreadAdjustButton)>()
        .iter(app.world())
        .find(|(_, delta)| delta.0 == 1)
        .unwrap()
        .0;
    app.world_mut()
        .entity_mut(thread_increment)
        .insert(ButtonInteraction::Pressed);
    app.update();
    assert_eq!(
        app.world().resource::<FrontistrRunState>().openmp_threads,
        2
    );
    let run = app
        .world_mut()
        .query_filtered::<Entity, With<RunFrontistrButton>>()
        .single(app.world())
        .unwrap();
    let stop = app
        .world_mut()
        .query_filtered::<Entity, With<StopFrontistrButton>>()
        .single(app.world())
        .unwrap();
    assert_eq!(
        app.world().get::<BackgroundColor>(run).unwrap().0,
        RUN_NORMAL
    );
    assert_eq!(
        app.world().get::<BackgroundColor>(stop).unwrap().0,
        BUTTON_DISABLED
    );
    app.world_mut()
        .entity_mut(thread_increment)
        .insert(ButtonInteraction::None);

    app.world_mut().resource_mut::<FrontistrRunState>().phase = SolverRunPhase::Running;
    let direct = app
        .world_mut()
        .query::<(Entity, &SolverLaunchModeButton)>()
        .iter(app.world())
        .find(|(_, mode)| mode.0 == SolverLaunchMode::Direct)
        .unwrap()
        .0;
    *app.world_mut()
        .get_mut::<ButtonInteraction>(direct)
        .unwrap() = ButtonInteraction::Pressed;
    *app.world_mut()
        .get_mut::<ButtonInteraction>(increment)
        .unwrap() = ButtonInteraction::None;
    app.update();
    *app.world_mut()
        .get_mut::<ButtonInteraction>(increment)
        .unwrap() = ButtonInteraction::Pressed;
    app.update();
    app.world_mut()
        .entity_mut(thread_increment)
        .insert(ButtonInteraction::Pressed);
    app.update();
    assert_eq!(
        app.world().get::<BackgroundColor>(run).unwrap().0,
        BUTTON_DISABLED
    );
    assert_eq!(
        app.world().get::<BackgroundColor>(stop).unwrap().0,
        STOP_NORMAL
    );
    let state = app.world().resource::<FrontistrRunState>();
    assert_eq!(state.launch_mode, SolverLaunchMode::Mpi);
    assert_eq!(state.mpi_ranks, 3);
    assert_eq!(state.openmp_threads, 2);
}

#[test]
fn project_launch_follows_solver_mesh_even_when_partition_controls_exist() {
    let dir = tempfile::tempdir().unwrap();
    let mut run = FrontistrRunState::default();
    let control = dir.path().join("hecmw_ctrl.dat");
    std::fs::write(dir.path().join("mesh.msh"), "").unwrap();
    std::fs::write(dir.path().join("solver.cnt"), "").unwrap();
    for (kind, count, mode, solver_path, expected_issues) in [
        ("HECMW-DIST", 4, SolverLaunchMode::Mpi, "part", 0),
        ("HECMW-ENTIRE", 8, SolverLaunchMode::Direct, "mesh.msh", 2),
        ("hecmw-dist", 8, SolverLaunchMode::Mpi, "part", 0),
        ("HECMW-DIST", 4, SolverLaunchMode::Mpi, "mesh.msh", 1),
    ] {
        std::fs::write(
            &control,
            format!(
                "!MESH,NAME=part_in,TYPE=HECMW-ENTIRE\nmesh.msh\n\
                     !MESH,NAME=part_out,TYPE=HECMW-DIST\npart\n\
                     !MESH,NAME=fstrMSH,TYPE={kind}\n{solver_path}\n\
                     !CONTROL,NAME=fstrCNT\nsolver.cnt\n"
            ),
        )
        .unwrap();
        std::fs::write(
            dir.path().join("hecmw_part_ctrl.dat"),
            format!("!PARTITION,TYPE=NODE-BASED,METHOD=KMETIS,DOMAIN={count}\n"),
        )
        .unwrap();
        let mut pending = fem_core::PendingCntLoad::default();
        crate::project_io::queue_project_input(
            control.clone(),
            &mut default(),
            &mut default(),
            &mut pending,
            0,
            &mut run,
        );
        let issues = pending.project_control.unwrap().issues;
        assert_eq!(issues.len(), expected_issues, "{issues:?}");
        assert!(issues.iter().all(|issue| issue.keyword.starts_with("!MESH")));
        assert_eq!(run.launch_mode, mode);
        if mode == SolverLaunchMode::Mpi {
            assert_eq!(run.mpi_ranks, count);
        }
    }
    run.set_launch_mode(SolverLaunchMode::Direct);
    assert_eq!(run.launch_mode, SolverLaunchMode::Direct);
}

#[test]
fn completed_run_requires_new_nonempty_results_for_each_rank_only_if_requested() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("job.res.1.1"), "stale").unwrap();
    for case in [
        "nothing", "stale", "empty", "partial", "binary", "off", "dump",
    ] {
        let (tx, rx) = std::sync::mpsc::channel();
        let mut state = FrontistrRunState::default();
        state.process = Some(SolverProcessHandle::for_test(rx));
        state.phase = SolverRunPhase::Running;
        state.dump_only = case == "dump";
        state.auto_load_results = !matches!(case, "off" | "dump");
        state.control_settings.binary_result = Some(case == "binary");
        if state.auto_load_results {
            state.results_source = Some(
                crate::run_results::RunResultSource::capture(dir.path(), "job", 2, 0).unwrap(),
            );
        }
        match case {
            "stale" => std::fs::write(dir.path().join("job.res.0.1"), "new").unwrap(),
            "empty" => std::fs::write(dir.path().join("job.res.0.2"), "").unwrap(),
            "partial" => std::fs::write(dir.path().join("job.res.1.3"), "new").unwrap(),
            "binary" => {
                for rank in 0..2 {
                    std::fs::write(dir.path().join(format!("job.res.{rank}.4")), [1, 2]).unwrap();
                }
            }
            _ => {}
        }
        tx.send(SolverProcessEvent::Finished(Some(0))).unwrap();
        state.poll();
        let allowed = matches!(case, "binary" | "off" | "dump");
        assert_eq!(state.phase == SolverRunPhase::Succeeded, allowed, "{case}");
        assert!(state.completed_results().is_none());
    }
}
