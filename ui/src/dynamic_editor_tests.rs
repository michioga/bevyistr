use super::*;
use bevy::asset::AssetPlugin;
use fem_core::AnalysisSetup;

fn type_value(app: &mut App, field: SolverField, value: &str) {
    let entity = app
        .world_mut()
        .query::<(Entity, &SolverValueInput)>()
        .iter(app.world())
        .find(|(_, f)| f.0 == field)
        .unwrap()
        .0;
    crate::widget_test_input::focus_text_input(app, entity);
    app.world_mut()
        .get_mut::<EditableText>(entity)
        .unwrap()
        .editor_mut()
        .set_text(value);
}

fn key(app: &mut App, code: KeyCode) {
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(code);
    app.update();
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .reset_all();
}

/// Exercise the same Bevy text widgets and Enter handling as the Solve panel.
pub(crate) fn edit_dynamic_project(app: &mut App, steps: u32) {
    use SolverField::*;
    attach(app);
    let count = steps.to_string();
    let duration = format!("{:e}", steps as f64 * 5e-9);
    for (field, value) in [
        (DynamicEnd, "0.02"),
        (DynamicIncrement, "5e-9"),
        (DynamicSubsteps, &count),
        (DynamicStepIncrement, "5e-9"),
        (DynamicStepDuration, &duration),
        (DynamicStepCount, &count),
        (DynamicLog, "100"),
        (TableValue, "0.5"),
        (TableRow, "2"),
        (TableValue, "0.75"),
        (TableTime, "9e-6"),
    ] {
        type_value(app, field, value);
        key(app, KeyCode::Enter);
        assert!(
            app.world().resource::<InputFocus>().get().is_none(),
            "{field:?}"
        );
    }
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .reset_all();
    app.update();
    let setup = app.world().resource::<AnalysisSetup>();
    let d = setup.solver.dynamic.as_ref().unwrap();
    assert_eq!(
        (d.end_time, d.fallback_increment, d.fallback_substeps),
        (0.02, 5e-9, steps)
    );
    let step = setup.solver.dynamic_step.as_ref().unwrap();
    assert_eq!(
        (step.increment, step.duration, step.substeps),
        (5e-9, steps as f64 * 5e-9, Some(steps))
    );
    assert_eq!(setup.output.log_frequency, Some(100));
    assert_eq!(setup.amplitudes[0].points[..2], [(0.5, 0.0), (0.75, 9e-6)]);
}

pub(crate) fn edit_utable_interval(app: &mut App) {
    type_value(app, SolverField::DynamicUtable, "5000");
    key(app, KeyCode::Enter);
    assert_eq!(app.world().resource::<AnalysisSetup>().output.utable_frequency, Some(5000));
}

pub(crate) fn edit_dynamic_contact(app: &mut App) {
    use SolverField::*;
    attach(app);
    for (field, value) in [
        (InitialVelocity, "-4200"),
        (DynamicMaxIterations, "90"),
        (DynamicTolerance, "2e-5"),
        (DynamicStepCount, "10"),
        (DynamicSubsteps, "10"),
        (DynamicStepDuration, "1e-7"),
    ] {
        type_value(app, field, value);
        key(app, KeyCode::Enter);
        assert!(
            app.world().resource::<InputFocus>().get().is_none(),
            "{field:?}"
        );
    }
    app.update();
}

fn attach(app: &mut App) {
    if !app.is_plugin_added::<AssetPlugin>() {
        crate::widget_test_input::enable_bsn(app);
    }
    app.init_resource::<ButtonInput<KeyCode>>()
        .init_resource::<InputFocus>()
        .init_resource::<UiKeyboardState>()
        .init_resource::<SolverEditorState>()
        .add_systems(Update, solver_numeric_input_system);
    app.world_mut()
        .commands()
        .spawn(Node::default())
        .with_children(spawn_solver_exact_editor);
    app.world_mut().flush();
    app.update();
}

#[test]
fn selecting_points_updates_the_heading_and_time_edits_respect_neighbors() {
    use SolverField::*;
    let mut app = App::new();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("beam.cnt");
    std::fs::write(
        &path,
        concat!(
            "!SOLUTION,TYPE=DYNAMIC\n!DYNAMIC,TYPE=LINEAR\n",
            "11,1\n0,1,500000,1e-8\n0.5,0.25\n1,1,0,0\n100000,1,500\n1,1,1,1,1,1\n",
            "!STEP,SUBSTEPS=500000\n1e-8,5e-3\n!END\n",
        ),
    )
    .unwrap();
    let mut setup = AnalysisSetup::default();
    hecmw::load_cnt_file(&path, &fem_core::FemMesh::demo_hex8(), 0)
        .unwrap()
        .merge_into(&mut setup);
    setup.amplitudes.push(fem_core::Amplitude {
        source: fem_core::AmplitudeSource::Msh,
        absolute: false,
        name: "AMP1".into(),
        points: vec![(1., 0.), (2., 1e-5), (3., 2e-5)].into(),
    });
    let original = setup.amplitudes[0].clone();
    app.insert_resource(setup);
    attach(&mut app);
    type_value(&mut app, TableRow, "2");
    key(&mut app, KeyCode::Enter);
    let world = app.world_mut();
    let heading = world
        .query::<(&SolverControlGroup, &Text)>()
        .iter(world)
        .find(|(g, _)| matches!(g, SolverControlGroup::AmplitudeInfo))
        .unwrap()
        .1;
    assert!(heading.0.contains("Point 2 / 3"), "{}", heading.0);
    let settings = &world.resource::<AnalysisSetup>().solver;
    assert!(!NewmarkGamma.active(settings));
    assert!(!NewmarkBeta.active(settings));
    for (field, bad) in [
        (TableRow, "4"),
        (TableTime, "0"),
        (TableTime, "2e-5"),
        (TableValue, "NaN"),
    ] {
        type_value(&mut app, field, bad);
        key(&mut app, KeyCode::Enter);
        assert!(app.world().resource::<SolverEditorState>().error.is_some());
        key(&mut app, KeyCode::Escape);
    }
    type_value(&mut app, TableTime, "9.5e-6");
    key(&mut app, KeyCode::Enter);
    let table = &app.world().resource::<AnalysisSetup>().amplitudes[0];
    assert_eq!(table.points[1], (2., 9.5e-6));
    assert_eq!(original.points[1], (2., 1e-5));
}

pub(crate) fn edit_heat_project(app: &mut App) {
    use SolverField::*;
    attach(app);
    for (field, value) in [
        (FixedGroup, "1"),
        (FixedValue, "90"),
        (HeatTable, "3"),
        (HeatPoint, "2"),
        (HeatTemperature, "110"),
        (HeatValue, "225"),
    ] {
        type_value(app, field, value);
        key(app, KeyCode::Enter);
        app.update();
        assert!(app.world().resource::<SolverEditorState>().error.is_none());
    }
}

#[test]
fn heat_edits_target_the_selected_row_and_reject_unordered_temperatures() {
    let mut setup = AnalysisSetup::default();
    setup.solver.analysis_type = AnalysisType::Heat;
    setup.solver.fixed_temperatures.push(fem_core::FixedTemperature {
        node_group: "HOT".into(),
        temperature: 100.,
        amplitude: None,
        starts_card: true,
    });
    let mut material = fem_core::FemMaterial::new("AL");
    material.thermal = Some(fem_core::ThermalProperties {
        tables: [vec![(2690., 0.)], vec![(0.88, 0.)], vec![(236., 0.), (230., 100.)]],
    });
    setup.materials.push(material);
    let mut app = App::new();
    app.insert_resource(setup);
    edit_heat_project(&mut app);
    type_value(&mut app, SolverField::HeatTemperature, "0");
    key(&mut app, KeyCode::Enter);
    assert!(app.world().resource::<SolverEditorState>().error.is_some());
    let setup = app.world().resource::<AnalysisSetup>();
    assert_eq!(setup.solver.fixed_temperatures[0].temperature, 90.);
    assert_eq!(setup.materials[0].thermal.as_ref().unwrap().tables[2], [(236., 0.), (225., 110.)]);
}

pub(crate) fn edit_frequency(app: &mut App) {
    attach(app);
    for (field, value) in [
        (SolverField::FreqCount, "10"),
        (SolverField::FloadIndex, "2"),
        (SolverField::FloadAmplitude, "2"),
    ] {
        type_value(app, field, value);
        key(app, KeyCode::Enter);
        app.update();
    }
    assert_eq!(
        app.world()
            .resource::<AnalysisSetup>()
            .solver
            .frequency
            .as_ref()
            .unwrap()
            .loads[1]
            .amplitude,
        2.
    );
}

pub(crate) fn edit_heat_fluxes(app: &mut App) {
    use SolverField::*;
    attach(app);
    for (field, value) in [
        (HeatIncrement, "0.05"),
        (HeatDuration, "0.2"),
        (HeatBeta, "1"),
        (FluxIndex, "1"),
        (FluxEntry, "N, SOURCE, 2000"),
        (FluxIndex, "2"),
        (FluxEntry, "BF, INNER, 75"),
        (FluxIndex, "3"),
        (FluxEntry, "S1, 6646, -10"),
    ] {
        type_value(app, field, value);
        key(app, KeyCode::Enter);
        assert!(
            app.world().resource::<SolverEditorState>().error.is_none(),
            "{field:?}"
        );
    }
}

#[test]
fn heat_flux_widgets_add_remove_and_validate_rows() {
    let mut setup = AnalysisSetup::default();
    setup.solver.analysis_type = AnalysisType::Heat;
    let mut app = App::new();
    app.insert_resource(setup);
    edit_heat_fluxes(&mut app);
    let s = &app.world().resource::<AnalysisSetup>().solver;
    assert_eq!(s.heat_fluxes.len(), 3);
    assert_eq!(s.heat_fluxes[2].value, -10.);
    assert_eq!(s.heat.rows[0].duration, Some(0.2));
    for (field, bad) in [
        (SolverField::FluxEntry, "S7,1,10"),
        (SolverField::HeatBeta, "1.1"),
        (SolverField::FluxIndex, "5"),
    ] {
        type_value(&mut app, field, bad);
        key(&mut app, KeyCode::Enter);
        assert!(app.world().resource::<SolverEditorState>().error.is_some());
        key(&mut app, KeyCode::Escape);
    }
    type_value(&mut app, SolverField::FluxEntry, "-");
    key(&mut app, KeyCode::Enter);
    assert_eq!(
        app.world()
            .resource::<AnalysisSetup>()
            .solver
            .heat_fluxes
            .len(),
        2
    );
}

pub(crate) fn edit_heat_exchanges(app: &mut App, radiation: bool) {
    let (element, surface) = if radiation {
        ("R1, BLOCK1, 6e-8, 100, HT", "SR, TOP, 3e-8, 15, , AIR")
    } else {
        ("F1, BLOCK1, 8, 100, HT", "SF, TOP, 4, 15, , AIR")
    };
    use SolverField::*;
    attach(app);
    for (field, value) in [
        (InitialIndex, "1"),
        (InitialEntry, "LOWER, 25"),
        (InitialIndex, "2"),
        (InitialEntry, "UPPER, 45"),
        (ExchangeIndex, "1"),
        (ExchangeEntry, element),
        (ExchangeIndex, "2"),
        (ExchangeEntry, surface),
    ] {
        type_value(app, field, value);
        key(app, KeyCode::Enter);
        assert!(
            app.world().resource::<SolverEditorState>().error.is_none(),
            "{field:?}"
        );
    }
}

#[test]
fn thermal_rows_can_be_added_and_removed_without_losing_amp2() {
    let mut setup = AnalysisSetup::default();
    setup.solver.analysis_type = AnalysisType::Heat;
    let mut app = App::new();
    app.insert_resource(setup);
    edit_heat_exchanges(&mut app, false);
    let s = &app.world().resource::<AnalysisSetup>().solver;
    assert_eq!(s.initial_temperatures[1].temperature, 45.);
    assert_eq!(s.heat_exchanges[1].ambient_amp.as_deref(), Some("AIR"));
    assert_eq!(s.heat_exchanges[1].coefficient_amp, None);
    for row in &s.heat_exchanges {
        assert_eq!(&parse_exchange(&exchange_text(row)).unwrap(), row);
    }
    for (field, bad) in [
        (SolverField::ExchangeEntry, "SF, TOP, -1, 10"),
        (SolverField::ExchangeEntry, "F7, 1, 2, 3"),
        (SolverField::InitialEntry, "UPPER, NaN"),
    ] {
        type_value(&mut app, field, bad);
        key(&mut app, KeyCode::Enter);
        assert!(app.world().resource::<SolverEditorState>().error.is_some());
        key(&mut app, KeyCode::Escape);
    }
    for field in [SolverField::InitialEntry, SolverField::ExchangeEntry] {
        type_value(&mut app, field, "-");
        key(&mut app, KeyCode::Enter);
    }
    let s = &app.world().resource::<AnalysisSetup>().solver;
    assert_eq!(s.initial_temperatures.len(), 1);
    assert_eq!(s.heat_exchanges.len(), 1);
}

#[test]
fn radiation_editor_preserves_surface_and_optional_amplitudes() {
    let mut setup = AnalysisSetup::default();
    setup.solver.analysis_type = AnalysisType::Heat;
    let mut app = App::new();
    app.insert_resource(setup);
    edit_heat_exchanges(&mut app, true);
    let rows = &app.world().resource::<AnalysisSetup>().solver.heat_exchanges;
    assert_eq!(rows[0].keyword(), "RADIATE");
    assert_eq!(rows[1].keyword(), "SRADIATE");
    for row in rows {
        assert_eq!(&parse_exchange(&exchange_text(row)).unwrap(), row);
    }
    for bad in ["R7, 1, 1, 2", "SR, TOP, -1, 30", "SR, 1, 1, 2", "R1, 1, NaN, 30"] {
        assert!(parse_exchange(bad).is_err(), "{bad}");
    }
    type_value(&mut app, SolverField::ExchangeEntry, "-");
    key(&mut app, KeyCode::Enter);
    assert_eq!(app.world().resource::<AnalysisSetup>().solver.heat_exchanges.len(), 1);
}

pub(crate) fn edit_heat_intervals(app: &mut App) {
    use SolverField::*;
    attach(app);
    for (field, value) in [
        (HeatRowIndex, "2"),
        (HeatRowEntry, "0.125,0.5,0.001,100,30"),
        (TimeSetIndex, "1"),
        (TimeSetEntry, "GRID, TOTAL, GENERATE, 0.25, 1, 0.25"),
        (HeatTimeName, "GRID"),
    ] {
        type_value(app, field, value);
        key(app, KeyCode::Enter);
        assert!(
            app.world().resource::<SolverEditorState>().error.is_none(),
            "{field:?}"
        );
    }
}

#[test]
fn heat_intervals_edit_selected_row_and_protect_referenced_tables() {
    use SolverField::*;
    let mut setup = AnalysisSetup::default();
    setup.solver.analysis_type = AnalysisType::Heat;
    let mut app = App::new();
    app.insert_resource(setup);
    edit_heat_intervals(&mut app);
    for (field, value) in [
        (HeatDuration, "1"),
        (HeatIncrement, "0.2"),
        (TimeSetEntry, "CHECK, STEP, LIST, 0, 0.25, 1"),
    ] {
        type_value(&mut app, field, value);
        key(&mut app, KeyCode::Enter);
        assert!(
            app.world().resource::<SolverEditorState>().error.is_none(),
            "{field:?}"
        );
    }
    let solver = &app.world().resource::<AnalysisSetup>().solver;
    assert_eq!(solver.heat.rows[0].increment, 0.);
    assert_eq!(solver.heat.rows[1].increment, 0.2);
    assert_eq!(solver.heat.rows[1].duration, Some(1.));
    assert_eq!(solver.heat.timepoints.as_deref(), Some("CHECK"));
    for (field, value) in [
        (TimeSetEntry, "-"),
        (HeatTimeName, "missing"),
        (TimeSetEntry, "X,,LIST,2,1"),
        (HeatRowIndex, "5"),
    ] {
        type_value(&mut app, field, value);
        key(&mut app, KeyCode::Enter);
        assert!(
            app.world().resource::<SolverEditorState>().error.is_some(),
            "{field:?}"
        );
        key(&mut app, KeyCode::Escape);
    }
    for field in [HeatTimeName, TimeSetEntry, HeatRowEntry] {
        type_value(&mut app, field, "-");
        key(&mut app, KeyCode::Enter);
    }
    let solver = &app.world().resource::<AnalysisSetup>().solver;
    assert!(solver.heat.timepoints.is_none() && solver.heat_timepoints.is_empty());
    assert_eq!(solver.heat.rows.len(), 1);
}

pub(crate) fn edit_heat_sflux(app: &mut App) {
    use SolverField::*;
    attach(app);
    for (field, value) in [
        (FluxIndex, "1"),
        (FluxEntry, "SF, TOP, 150, HT"),
        (FluxIndex, "2"),
        (FluxEntry, "SF, BOTTOM, -30"),
    ] {
        type_value(app, field, value);
        key(app, KeyCode::Enter);
        let state = app.world().resource::<SolverEditorState>();
        assert!(state.error.is_none(), "{field:?} {:?}", state.error);
    }
}

pub(crate) fn edit_heat_fixtemp(app: &mut App) {
    use SolverField::*;
    attach(app);
    for (field, value) in [
        (FixedGroup, "1"),
        (FixedValue, "80"),
        (TableNumber, "1"),
        (TableRow, "2"),
        (TableValue, "0.875"),
        (TableTime, "0.25"),
        (TableNumber, "2"),
        (TableRow, "2"),
        (TableValue, "24"),
        (NewHeatAmp, "BOOST, RELATIVE, 1, 0, 1.25, 0.4"),
        (FixedGroup, "3"),
        (FixedEntry, "6, 40, BOOST"),
    ] {
        type_value(app, field, value);
        key(app, KeyCode::Enter);
        let state = app.world().resource::<SolverEditorState>();
        assert!(state.error.is_none(), "{field:?} {:?}", state.error);
    }
}

#[test]
fn fixed_temperature_rows_can_be_created_reassigned_and_removed() {
    use SolverField::*;
    let mut setup = AnalysisSetup::default();
    setup.solver.analysis_type = AnalysisType::Heat;
    let mut app = App::new();
    app.insert_resource(setup);
    attach(&mut app);
    for (field,value) in [
        (NewHeatAmp,"COOL, ABSOLUTE, 50, 0, 20, 1"),
        (FixedEntry,"TOP, 50, COOL"),
        (FixedGroup,"2"),
        (FixedEntry,"3, 40"),
        (NewHeatAmp,"WARM, RELATIVE, 1, 0, 2, 1"),
        (TableRow,"2"),
        (FixedGroup,"1"),
    ] {
        type_value(&mut app, field, value);
        key(&mut app, KeyCode::Enter);
        assert!(app.world().resource::<SolverEditorState>().error.is_none(), "{field:?}");
    }
    let state = app.world().resource::<SolverEditorState>();
    assert_eq!((state.table, state.row), (0, 0));
    type_value(&mut app, FixedGroup, "2");
    key(&mut app, KeyCode::Enter);
    for (field, value) in [
        (FixedEntry,"TOP, 60"), (FixedEntry,"3, 40, UNKNOWN"),
        (FixedEntry,"0, 10"), (FixedEntry,"3, NaN"),
        (NewHeatAmp,"cool, RELATIVE, 1, 0"), (NewHeatAmp,"X, RELATIVE, 1, 1, 2, 1"),
    ] {
        type_value(&mut app, field, value);
        key(&mut app, KeyCode::Enter);
        assert!(app.world().resource::<SolverEditorState>().error.is_some(), "{value}");
        key(&mut app, KeyCode::Escape);
    }
    let setup = app.world().resource::<AnalysisSetup>();
    assert!(setup.amplitudes[0].absolute);
    assert_eq!(setup.solver.fixed_temperatures[0].amplitude.as_deref(), Some("COOL"));
    for (field, value) in [(FixedEntry, "-"), (FixedGroup, "1"), (FixedEntry, "TOP, 30")] {
        type_value(&mut app, field, value);
        key(&mut app, KeyCode::Enter);
    }
    let rows = &app.world().resource::<AnalysisSetup>().solver.fixed_temperatures;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].amplitude, None);
    assert_eq!(rows[0].temperature, 30.);
}

pub(crate) fn edit_thermal_stress(app: &mut App) {
    use SolverField::*;
    attach(app);
    for (field, value) in [
        (ReferenceTemp, "10"),
        (InitialIndex, "1"),
        (InitialEntry, "ALL, 10"),
        (AppliedIndex, "2"),
        (AppliedEntry, "UPPER, 150"),
        (ExpansionMaterial, "1"),
        (ExpansionValue, "1.4e-5"),
    ] {
        type_value(app, field, value);
        key(app, KeyCode::Enter);
        let state = app.world().resource::<SolverEditorState>();
        assert!(state.error.is_none(), "{field:?} {:?}", state.error);
    }
}

pub(crate) fn edit_heat_result(app: &mut App, path: &std::path::Path) {
    attach(app);
    for text in ["-", path.to_str().unwrap()] {
        type_value(app, SolverField::HeatResultFile, text);
        key(app, KeyCode::Enter);
        let state = app.world().resource::<SolverEditorState>();
        assert!(state.error.is_none(), "{:?}", state.error);
        let setup = app.world().resource::<AnalysisSetup>();
        assert_eq!(setup.solver.temperature_result.is_some(), text != "-");
        assert_eq!(setup.frontistr_control.temperature_file.as_deref(), (text != "-").then_some(path));
    }
}

pub(crate) fn edit_temperature_series(app: &mut App) {
    use SolverField::*;
    attach(app);
    for (field, value) in [
        (ReadResult, "3"),
        (ReadStart, "1"),
        (ReadInterval, "3"),
        (ReadType, "TIME"),
    ] {
        type_value(app, field, value);
        key(app, KeyCode::Enter);
        let state = app.world().resource::<SolverEditorState>();
        assert!(state.error.is_none(), "{field:?} {:?}", state.error);
    }
}

pub(crate) fn edit_mpi_temperature(app: &mut App, path: &std::path::Path, layout: &str) {
    use SolverField::*;
    attach(app);
    for (field, value) in [
        (HeatResultFile, path.to_str().unwrap()),
        (ReadResult, "3"),
        (ReadStart, "1"),
        (ReadInterval, "3"),
        (ReadType, "TIME"),
        (DatSubdir, layout),
        (DatRestart, "restart-out,OUT,newstate"),
    ] {
        type_value(app, field, value);
        key(app, KeyCode::Enter);
        let state = app.world().resource::<SolverEditorState>();
        assert!(state.error.is_none(), "{field:?} {:?}", state.error);
    }
}

pub(crate) fn edit_restart(app: &mut App, resume: Option<&std::path::Path>) {
    edit_checkpoint(
        app,
        if resume.is_some() { "-1024" } else { "1024" },
        "6",
        resume,
    );
}

pub(crate) fn edit_checkpoint(
    app: &mut App,
    frequency: &str,
    version: &str,
    resume: Option<&std::path::Path>,
) {
    use SolverField::*;
    attach(app);
    let mut fields = vec![
        (DatRestart, "restart-out,INOUT,state"),
        (RestartFrequency, frequency),
        (RestartVersion, version),
    ];
    if let Some(dir) = resume {
        fields.push((RestartDirectory, dir.to_str().unwrap()));
    }
    for (field, value) in fields {
        type_value(app, field, value);
        key(app, KeyCode::Enter);
        let state = app.world().resource::<SolverEditorState>();
        assert!(state.error.is_none(), "{field:?} {:?}", state.error);
    }
}
