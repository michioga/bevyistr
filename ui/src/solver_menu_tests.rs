use super::*;
use crate::layout::{UndoInProgress, UndoStack, push_undo_before_setup_change, undo_redo_system};
use bevy::{asset::AssetPlugin, scene::ScenePlugin};
use bevy::input::{
    ButtonState,
    keyboard::{Key, KeyboardInput},
};

fn app() -> App {
    let mut app = App::new();
    app.add_plugins((
        TaskPoolPlugin::default(),
        AssetPlugin::default(),
        ScenePlugin,
    ));
    crate::widget_test_input::enable_menu_widgets(&mut app);
    app.init_resource::<AnalysisSetup>()
        .init_resource::<InputFocus>()
        .init_resource::<UndoStack>()
        .init_resource::<UndoInProgress>()
        .init_resource::<ButtonInput<KeyCode>>()
        .init_resource::<fem_core::UiKeyboardState>()
        .insert_resource(SidebarPage::Solve)
        .add_message::<KeyboardInput>()
        .add_systems(
            PreUpdate,
            bevy::input_focus::dispatch_focused_input::<KeyboardInput>,
        )
        .add_systems(
            Update,
            (push_undo_before_setup_change, undo_redo_system).chain(),
        )
        .add_systems(Startup, |mut commands: Commands| {
            commands.spawn(Node::default()).with_children(spawn);
        });
    app.world_mut().spawn(bevy::window::PrimaryWindow);
    register(&mut app);
    app.update();
    app
}
fn button(app: &mut App, kind: Kind) -> Entity {
    app.world_mut()
        .query::<(&Kind, &Children)>()
        .iter(app.world())
        .find(|(k, _)| **k == kind)
        .unwrap()
        .1[0]
}
fn open(app: &mut App, kind: Kind) -> Entity {
    let button = button(app, kind);
    assert!(app.world().get::<WidgetButton>(button).is_some());
    let label = app.world().get::<Children>(button).unwrap()[0];
    assert_eq!(app.world().get::<Pickable>(label), Some(&Pickable::IGNORE));
    crate::widget_test_input::click(app.world_mut(), button);
    app.update();
    let popup = app
        .world_mut()
        .query_filtered::<Entity, With<Popup>>()
        .single(app.world())
        .unwrap();
    let entity = app.world().entity(popup);
    assert!(entity.contains::<ScrollArea>());
    assert!(entity.contains::<bevy::ui::ScrollPosition>());
    assert!(entity.contains::<UiInputCapture>());
    popup
}
fn item(app: &mut App, choice: Choice) -> Entity {
    app.world_mut()
        .query::<(Entity, &Choice)>()
        .iter(app.world())
        .find(|(_, c)| **c == choice)
        .unwrap()
        .0
}
fn click_choice(app: &mut App, choice: Choice) {
    let entity = item(app, choice);
    let label = app.world().get::<Children>(entity).unwrap()[0];
    assert_eq!(app.world().get::<Pickable>(label), Some(&Pickable::IGNORE));
    crate::widget_test_input::click(app.world_mut(), entity);
    app.update();
}
fn key(app: &mut App, code: KeyCode, logical_key: Key) {
    let window = app
        .world_mut()
        .query_filtered::<Entity, With<bevy::window::PrimaryWindow>>()
        .single(app.world())
        .unwrap();
    app.world_mut().write_message(KeyboardInput {
        key_code: code,
        logical_key,
        state: ButtonState::Pressed,
        text: None,
        repeat: false,
        window,
    });
    app.update();
}
fn assert_export(app: &App, choice: Choice) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("model.cnt");
    let setup = app.world().resource::<AnalysisSetup>();
    let result = hecmw::cnt_writer::write_cnt_file(&path, setup);
    if setup.solver.analysis_type == AnalysisType::Heat {
        assert!(result.unwrap_err().to_string().contains("FIXTEMP"));
        assert!(!path.exists(), "must not emit header-only heat input");
        return;
    }
    if setup.solver.analysis_type == fem_core::AnalysisType::Dynamic {
        assert!(result.unwrap_err().to_string().contains("Dynamic setup is incomplete"));
        assert!(!path.exists(), "must not emit header-only dynamic input");
        return;
    }
    result.unwrap();
    let cnt = std::fs::read_to_string(path).unwrap();
    assert!(
        cnt.contains(&choice.keyword()),
        "{} missing from export",
        choice.keyword()
    );
}

#[test]
fn solver_options_survive_menu_switches_and_cnt_reload() {
    use crate::{measurement::editable_value, solver_editor};
    use bevy::text::EditableText;

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("solver.cnt");
    let mesh = fem_core::FemMesh::demo_hex8();
    for (header, rows, field_name, typed) in [
        ("METHOD=CG, PRECOND=5", "0,,2,10,,2", "Smoother sweeps", "3"),
        ("METHOD=CG, PRECOND=22", "0,,2,18,,3\n0,,1.1", "Spectral safety", "1.25"),
        ("METHOD=DIRECTmf", "0,,0,-1,128\n0,,0.02", "SolverLogLevelInput", "0"),
    ] {
        std::fs::write(
            &path,
            format!("!SOLUTION, TYPE=STATIC\n!SOLVER, {header}\n100,1\n1e-6,1,0\n{rows}\n!END\n"),
        )
        .unwrap();
        let mut app = app();
        app.init_resource::<solver_editor::SolverEditorState>()
            .add_systems(Update, solver_editor::solver_numeric_input_system);
        app.world_mut()
            .commands()
            .spawn(Node::default())
            .with_children(solver_editor::spawn_solver_exact_editor);
        let imported = hecmw::load_cnt_file(&path, &mesh, 0).unwrap();
        assert!(imported.import_issues.is_empty(), "{:?}", imported.import_issues);
        imported.merge_into(&mut app.world_mut().resource_mut::<AnalysisSetup>());
        app.update();
        let input = app
            .world_mut()
            .query_filtered::<(Entity, &Name), With<EditableText>>()
            .iter(app.world())
            .find(|(_, name)| name.as_str() == field_name)
            .unwrap()
            .0;
        app.world_mut()
            .get_mut::<EditableText>(input)
            .unwrap()
            .editor_mut()
            .set_text(typed);
        app.world_mut()
            .resource_mut::<InputFocus>()
            .set(input, FocusCause::Navigated);
        app.world_mut().resource_mut::<ButtonInput<KeyCode>>().press(KeyCode::Enter);
        app.update();
        app.world_mut().resource_mut::<ButtonInput<KeyCode>>().reset_all();
        assert!(app.world().resource::<InputFocus>().get().is_none(), "{header}");
        let expected = app.world().resource::<AnalysisSetup>().solver.clone();
        match expected.active_option_kind().unwrap() {
            fem_core::SolverOptionKind::MlAmg => assert_eq!(expected.ml_amg.integers[5], Some(3)),
            fem_core::SolverOptionKind::SaAmg => assert_eq!(expected.sa_amg.reals[2], Some(1.25)),
            fem_core::SolverOptionKind::DirectMf => assert_eq!(expected.preconditioner_log_level, Some(0)),
        }

        open(&mut app, Kind::Method);
        click_choice(&mut app, Choice::Method(LinearSolverMethod::Mumps));
        assert_eq!(
            app.world().resource::<AnalysisSetup>().solver.solver_method,
            LinearSolverMethod::Mumps,
        );
        open(&mut app, Kind::Method);
        click_choice(&mut app, Choice::Method(expected.solver_method));
        if expected.solver_method.is_iterative() {
            open(&mut app, Kind::Preconditioner);
            click_choice(&mut app, Choice::Preconditioner(1));
            assert_eq!(app.world().resource::<AnalysisSetup>().solver.preconditioner, 1);
            open(&mut app, Kind::Preconditioner);
            click_choice(&mut app, Choice::Preconditioner(expected.preconditioner));
        }

        let setup = app.world().resource::<AnalysisSetup>();
        assert_eq!(setup.solver, expected, "{header}");
        let restored = editable_value(app.world().get::<EditableText>(input).unwrap());
        assert_eq!(restored.parse::<f64>().unwrap(), typed.parse::<f64>().unwrap(), "{header}");
        hecmw::write_cnt_file(&path, setup).unwrap();
        let reloaded = hecmw::load_cnt_file(&path, &mesh, 0).unwrap();
        assert!(reloaded.import_issues.is_empty(), "{:?}", reloaded.import_issues);
        assert_eq!(reloaded.solver.unwrap(), expected, "{header}");
    }
}

#[test]
fn contact_algorithm_menu_applies_for_nonlinear_setup_and_reaches_export() {
    use fem_core::{ContactPair, ContactType, SurfaceSetRef};
    let mut app = app();
    assert!(!Kind::ContactAlgorithm.available(&app.world().resource::<AnalysisSetup>().solver));
    {
        let mut setup = app.world_mut().resource_mut::<AnalysisSetup>();
        setup.solver.analysis_type = AnalysisType::NlStatic;
        setup.solver.contact_augmentation_iterations = Some(4);
    }
    app.update();
    open(&mut app, Kind::ContactAlgorithm);
    let selected = ContactAlgorithm::LagrangeMultipliers;
    click_choice(&mut app, Choice::ContactAlgorithm(selected));
    let setup = app.world().resource::<AnalysisSetup>();
    assert_eq!(setup.solver.contact_algorithm, selected);
    assert_eq!(setup.solver.contact_augmentation_iterations, None);

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("contact.cnt");
    let pair = ContactPair::new(
        "CP1",
        SurfaceSetRef::new(0, 0),
        SurfaceSetRef::new(0, 1),
        ContactType::SmallSliding,
    );
    hecmw::write_cnt_file_with_contacts(&path, setup, &[pair]).unwrap();
    let output = std::fs::read_to_string(path).unwrap();
    assert!(output.lines().any(|line| line == "!CONTACT_ALGO, TYPE=SLAGRANGE"));
}

#[test]
fn matrix_dump_menus_control_export_without_changing_the_solver_method() {
    let mut app = app();
    open(&mut app, Kind::MatrixDump);
    click_choice(&mut app, Choice::MatrixDump(MatrixDumpFormat::MatrixMarket));
    open(&mut app, Kind::DumpExit);
    click_choice(&mut app, Choice::DumpExit(true));

    let setup = app.world().resource::<AnalysisSetup>();
    assert_eq!(setup.solver.solver_method, LinearSolverMethod::Cg);
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("model.cnt");
    hecmw::cnt_writer::write_cnt_file(&path, setup).unwrap();
    let cnt = std::fs::read_to_string(path).unwrap();
    assert!(cnt.contains(", DUMPTYPE=MM, DUMPEXIT=YES\n"));
}

#[test]
fn preconditioner_menu_exports_the_selected_code_and_hides_for_direct_methods() {
    let mut app = app();
    open(&mut app, Kind::Preconditioner);
    click_choice(&mut app, Choice::Preconditioner(3));
    assert_export(&app, Choice::Preconditioner(3));
    let selector = button(&mut app, Kind::Preconditioner);
    let anchor = app.world().get::<ChildOf>(selector).unwrap().parent();
    app.world_mut().resource_mut::<InputFocus>().set(selector, FocusCause::Navigated);
    app.world_mut().resource_mut::<AnalysisSetup>().solver.solver_method =
        LinearSolverMethod::Mumps;
    app.update();
    assert_eq!(app.world().get::<Node>(anchor).unwrap().display, Display::None);
    assert!(app.world().resource::<InputFocus>().get().is_none());
    app.world_mut().resource_mut::<AnalysisSetup>().solver.solver_method =
        LinearSolverMethod::Cg;
    app.update();
    assert_eq!(app.world().get::<Node>(anchor).unwrap().display, Display::Flex);
    assert_export(&app, Choice::Preconditioner(3));
}

#[test]
fn bicgstab_and_matrix_scaling_menus_preserve_the_iterative_setting() {
    let mut app = app();
    let bicgstab = Choice::Method(LinearSolverMethod::BiCgStab);
    open(&mut app, Kind::Method);
    click_choice(&mut app, bicgstab);
    assert_export(&app, bicgstab);

    open(&mut app, Kind::Scaling);
    click_choice(&mut app, Choice::Scaling(Some(false)));
    assert_export(&app, Choice::Scaling(Some(false)));
    open(&mut app, Kind::Scaling);
    click_choice(&mut app, Choice::Scaling(Some(true)));
    assert_export(&app, Choice::Scaling(Some(true)));

    open(&mut app, Kind::Method);
    click_choice(&mut app, Choice::Method(LinearSolverMethod::Mumps));
    let selector = button(&mut app, Kind::Scaling);
    let anchor = app.world().get::<ChildOf>(selector).unwrap().parent();
    assert_eq!(app.world().get::<Node>(anchor).unwrap().display, Display::None);
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("model.cnt");
    hecmw::cnt_writer::write_cnt_file(&path, app.world().resource::<AnalysisSetup>()).unwrap();
    assert!(!std::fs::read_to_string(&path).unwrap().contains("SCALING="));

    open(&mut app, Kind::Method);
    click_choice(&mut app, bicgstab);
    assert_export(&app, Choice::Scaling(Some(true)));
    open(&mut app, Kind::Scaling);
    click_choice(&mut app, Choice::Scaling(None));
    let setup = app.world().resource::<AnalysisSetup>();
    assert_eq!(setup.solver.matrix_scaling, None);
    hecmw::cnt_writer::write_cnt_file(&path, setup).unwrap();
    assert!(!std::fs::read_to_string(path).unwrap().contains("SCALING="));
}

#[test]
fn solver_log_menus_keep_settings_across_method_changes_and_export() {
    let mut app = app();
    open(&mut app, Kind::ResidualLog);
    click_choice(&mut app, Choice::ResidualLog(Some(false)));
    open(&mut app, Kind::TimingLog);
    click_choice(&mut app, Choice::TimingLog(Some(SolverTimeLog::Verbose)));
    open(&mut app, Kind::Method);
    click_choice(&mut app, Choice::Method(LinearSolverMethod::Mumps));
    assert_export(&app, Choice::ResidualLog(Some(false)));
    assert_export(&app, Choice::TimingLog(Some(SolverTimeLog::Verbose)));

    open(&mut app, Kind::TimingLog);
    click_choice(&mut app, Choice::TimingLog(None));
    let setup = app.world().resource::<AnalysisSetup>();
    assert_eq!(setup.solver.iteration_log, Some(false));
    assert_eq!(setup.solver.time_log, None);
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("model.cnt");
    hecmw::cnt_writer::write_cnt_file(&path, setup).unwrap();
    let cnt = std::fs::read_to_string(path).unwrap();
    assert!(cnt.contains("!SOLVER, METHOD=MUMPS, ITERLOG=NO\n"));
    assert!(!cnt.contains("TIMELOG="));
}

#[test]
fn pointer_selection_preserves_numbers_exports_and_supports_undo_redo() {
    let mut app = app();
    let original = SolverSettings {
        substeps: 17,
        max_iterations: Some(123),
        convergence_tol: Some(2e-7),
        nonlinear_max_iterations: 37,
        nonlinear_convergence_tol: 3.456789e-4,
        eigen: fem_core::EigenSettings { mode_count: 7, tolerance: 1.2345678901234567e-9, max_iterations: 90, shift: -0.12345678901234567 },
        ..default()
    };
    app.world_mut().resource_mut::<AnalysisSetup>().solver = original.clone();
    app.update();
    app.world_mut().resource_mut::<UndoStack>().undo.clear();
    let popup = open(&mut app, Kind::Method);
    let list = app.world_mut().query_filtered::<Entity, With<SolverChoices>>()
        .single(app.world()).unwrap();
    let choices: Vec<Choice> = app.world().get::<Children>(list).unwrap().iter()
        .filter_map(|e| app.world().get::<Choice>(e).copied())
        .collect();
    assert_eq!(choices[0], Choice::Method(LinearSolverMethod::Mumps));
    click_choice(&mut app, choices[0]);
    assert!(app.world().get_entity(popup).is_err());
    let mut expected = original.clone();
    expected.solver_method = LinearSolverMethod::Mumps;
    assert_eq!(app.world().resource::<AnalysisSetup>().solver, expected);
    assert_eq!(app.world().resource::<UndoStack>().undo.len(), 1);
    assert_export(&app, choices[0]);
    // Selecting the current value must not create another undo entry.
    open(&mut app, Kind::Method);
    click_choice(&mut app, choices[0]);
    assert_eq!(app.world().resource::<UndoStack>().undo.len(), 1);
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::ControlLeft);
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::KeyZ);
    app.update();
    assert_eq!(app.world().resource::<AnalysisSetup>().solver, original);
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .reset_all();
    app.update();
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::ControlLeft);
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::KeyY);
    app.update();
    assert_eq!(app.world().resource::<AnalysisSetup>().solver, expected);
}

#[test]
fn keyboard_escape_cancels_and_enter_selects_analysis() {
    let mut app = app();
    let original = app.world().resource::<AnalysisSetup>().solver.clone();
    let selector = button(&mut app, Kind::Analysis);
    let popup = open(&mut app, Kind::Analysis);
    key(&mut app, KeyCode::Escape, Key::Escape);
    assert!(app.world().get_entity(popup).is_err());
    assert_eq!(
        app.world().resource::<InputFocus>().get(),
        Some(selector)
    );
    assert_eq!(app.world().resource::<AnalysisSetup>().solver, original);
    assert!(app.world().resource::<UndoStack>().undo.is_empty());
    open(&mut app, Kind::Analysis);
    let choice = Choice::Analysis(AnalysisType::NlStatic);
    let selected = item(&mut app, choice);
    key(&mut app, KeyCode::ArrowDown, Key::ArrowDown);
    assert_eq!(crate::widget_test_input::active_list_row(app.world()), Some(selected));
    key(&mut app, KeyCode::Enter, Key::Enter);
    assert_eq!(
        app.world().resource::<AnalysisSetup>().solver.analysis_type,
        AnalysisType::NlStatic
    );
    assert_eq!(
        app.world().resource::<AnalysisSetup>().solver.solver_method,
        original.solver_method
    );
    assert_export(&app, choice);
}

#[test]
fn focus_loss_page_change_and_external_settings_change_close_without_applying() {
    let mut app = app();
    let original = app.world().resource::<AnalysisSetup>().solver.clone();
    let popup = open(&mut app, Kind::Method);
    app.world_mut().resource_mut::<InputFocus>().clear();
    app.update();
    assert!(app.world().get_entity(popup).is_err());
    assert_eq!(app.world().resource::<AnalysisSetup>().solver, original);
    let popup = open(&mut app, Kind::Method);
    *app.world_mut().resource_mut::<SidebarPage>() = SidebarPage::Results;
    app.update();
    assert!(app.world().get_entity(popup).is_err());
    assert!(app.world().resource::<InputFocus>().get().is_none());
    assert_eq!(app.world().resource::<AnalysisSetup>().solver, original);
    *app.world_mut().resource_mut::<SidebarPage>() = SidebarPage::Solve;
    open(&mut app, Kind::Method);
    app.world_mut()
        .resource_mut::<AnalysisSetup>()
        .solver
        .solver_method = LinearSolverMethod::Direct;
    // A stale click before sync cannot overwrite the externally restored value.
    click_choice(&mut app, Choice::Method(LinearSolverMethod::Mumps));
    assert_eq!(
        app.world().resource::<AnalysisSetup>().solver.solver_method,
        LinearSolverMethod::Direct
    );
    let label = app
        .world_mut()
        .query::<(&Label, &Text)>()
        .iter(app.world())
        .find(|(l, _)| l.0 == Kind::Method)
        .unwrap()
        .1;
    assert!(label.0.contains("Direct"));
}

#[test]
fn all_menu_choices_keep_existing_cnt_mapping() {
    let mut app = app();
    for kind in [Kind::Method, Kind::Analysis] {
        for choice in kind.choices() {
            open(&mut app, kind);
            click_choice(&mut app, choice);
            assert_export(&app, choice);
        }
    }
}

/// The solver workflow harness has already installed material editor widgets.
pub(crate) fn select_project_visco_step(app: &mut App) {
    app.world_mut().spawn(bevy::window::PrimaryWindow);
    app.world_mut()
        .commands()
        .spawn(Node::default())
        .with_children(spawn);
    app.world_mut().flush();
    register(app);
    app.update();
    open(app, Kind::StepType);
    click_choice(app, Choice::ViscoStep(true));
}

#[test]
fn step_type_menu_preserves_explicit_groups_and_generated_step_counts() {
    let mut app = app();
    {
        let mut setup = app.world_mut().resource_mut::<AnalysisSetup>();
        setup.solver.analysis_type = AnalysisType::NlStatic;
        setup.solver.substeps = 5;
    }
    app.update();
    open(&mut app, Kind::StepType);
    click_choice(&mut app, Choice::ViscoStep(true));
    assert_export(&app, Choice::ViscoStep(true));
    let step = fem_core::NonlinearStep {
        visco: false,
        time: None,
        substeps: Some(5),
        max_iterations: None,
        convergence: Some(1e-5),
        groups: vec![fem_core::StepGroup::Boundary(1)],
    };
    {
        let mut setup = app.world_mut().resource_mut::<AnalysisSetup>();
        assert_eq!(setup.solver.substeps, 5);
        setup.solver.nonlinear_steps.push(step.clone());
        assert!(!setup.solver.has_visco_step());
    }
    app.update();
    for visco in [true, false] {
        open(&mut app, Kind::StepType);
        click_choice(&mut app, Choice::ViscoStep(visco));
        let setup = app.world().resource::<AnalysisSetup>();
        assert_eq!(
            setup.solver.nonlinear_steps,
            [fem_core::NonlinearStep {
                visco,
                ..step.clone()
            }]
        );
    }
}
