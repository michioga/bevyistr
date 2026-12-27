use fem_core::{AnalysisSetup, AnalysisType, FemModel};
use hecmw::{
    load_cnt_file, load_mesh_project, validate_frontistr_project, write_frontistr_project,
};
use std::{fs, path::Path};

const MESH: &str = "!NODE
1,0,0,0
2,1,0,0
3,0,1,0
4,0,0,1
!ELEMENT,TYPE=341,EGRP=EALL
1,1,2,3,4
!MATERIAL,NAME=AL,ITEM=3
!ITEM=1,SUBITEM=1
2690,0
2690,100
!ITEM=2,SUBITEM=1
0.88,0
0.86,100
!ITEM=3,SUBITEM=1
236,0
230,100
!SECTION,TYPE=SOLID,EGRP=EALL,MATERIAL=AL
!NGROUP,NGRP=HOT
1
!NGROUP,NGRP=COLD
2,3,4
!END
";
const CNT: &str = "!SOLUTION,TYPE=HEAT
!HEAT
0.0
!FIXTEMP
HOT,100
COLD,0
!WRITE,RESULT
!SOLVER,METHOD=CG,PRECOND=1
100,1
1e-8,1,1
!END
";
fn read(dir: &Path) -> (FemModel, AnalysisSetup) {
    let input = load_mesh_project(dir.join("block.msh")).unwrap();
    let mut setup = AnalysisSetup {
        amplitudes: input.amplitudes,
        materials: input.materials,
        sections: input.sections,
        import_issues: input.import_issues,
        ..Default::default()
    };
    load_cnt_file(dir.join("block.cnt"), &input.mesh, 0)
        .unwrap()
        .merge_into(&mut setup);
    (
        FemModel {
            meshes: vec![input.mesh],
            ..Default::default()
        },
        setup,
    )
}
fn project(mesh: &str, control: &str) -> (FemModel, AnalysisSetup) {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("block.msh"), mesh).unwrap();
    fs::write(dir.path().join("block.cnt"), control).unwrap();
    read(dir.path())
}
#[test]
fn heat_roundtrip_retains_all_tables_and_zero_temperature() {
    let (model, mut setup) = project(MESH, CNT);
    assert!(setup.import_issues.is_empty(), "{:?}", setup.import_issues);
    assert_eq!(setup.solver.analysis_type, AnalysisType::Heat);
    assert_eq!(setup.solver.fixed_temperatures[1].temperature, 0.);
    assert!(setup.materials[0].young_modulus.is_none());
    let thermal = setup.materials[0].thermal.as_mut().unwrap();
    assert_eq!(thermal.tables[1], [(0.88, 0.), (0.86, 100.)]);
    thermal.tables[2][1] = (201.125, 120.);
    setup.solver.fixed_temperatures[0].temperature = -1.5;
    let dir = tempfile::tempdir().unwrap();
    write_frontistr_project(dir.path(), "block", &model, &setup).unwrap();
    let (after, reloaded) = read(dir.path());
    assert!(!validate_frontistr_project(&after, &reloaded).has_errors());
    assert_eq!(reloaded.materials, setup.materials);
    assert_eq!(
        reloaded.solver.fixed_temperatures,
        setup.solver.fixed_temperatures
    );
    assert!(
        !fs::read_to_string(dir.path().join("block.cnt"))
            .unwrap()
            .contains("!ELASTIC")
    );
}
#[test]
fn incomplete_transient_or_invalid_temperature_inputs_block_export() {
    for (from, to) in [
        ("0.0", "0.1"),
        ("0.0", "0.0,1"),
        ("!FIXTEMP", "!FIXTEMP,AMP=A"),
        ("COLD,0", "MISSING,0"),
        ("COLD,0", "HOT,0"),
        ("COLD,0", "COLD,NaN"),
        ("COLD,0", "COLD,0,5"),
        ("!END", "!HEAT\n0\n!END"),
        ("!END", "!FILM\nX,1,2\n!END"),
    ] {
        let (m, s) = project(MESH, &CNT.replace(from, to));
        assert!(validate_frontistr_project(&m, &s).has_errors(), "{to}");
    }
}
#[test]
fn invalid_thermal_materials_or_changed_analysis_block_export() {
    for row in [
        "-1,100",
        "230,0",
        "NaN,100",
        "230,1,100",
        "230,100\n!ITEM=2\n1",
    ] {
        let (m, s) = project(&MESH.replace("230,100", row), CNT);
        assert!(validate_frontistr_project(&m, &s).has_errors(), "{row}");
    }
    let (m, mut s) = project(MESH, CNT);
    s.solver.analysis_type = AnalysisType::Static;
    assert!(validate_frontistr_project(&m, &s).has_errors());
}

#[test]
fn transient_flux_round_trip_and_invalid_targets() {
    let cnt = CNT.replace(
        "!HEAT\n0.0",
        "!HEAT,BETA=0.5\n0.1,1,,,30,1d-6\n!CFLUX\n1,2\nCOLD,-3\n!DFLUX\nEALL,BF,4\n1,S4,-5",
    );
    let (m, s) = project(MESH, &cnt);
    let out = tempfile::tempdir().unwrap();
    write_frontistr_project(out.path(), "block", &m, &s).unwrap();
    let (_, again) = read(out.path());
    assert!(again.import_issues.is_empty());
    assert_eq!(again.solver.heat, s.solver.heat);
    assert_eq!(again.solver.heat_fluxes, s.solver.heat_fluxes);
    assert_eq!(s.solver.heat.rows[0].iterations, Some(30));
    assert_eq!(s.solver.heat_fluxes.len(), 4);
    for (from, to) in [
        ("BETA=0.5", "BETA=1.2"),
        ("0.1,1", "0.1,0.01"),
        ("0.1,1", "-1,1"),
        ("1,S4", "1,S5"),
        ("1,S4", "1,X"),
        ("1,S4", "2,S4"),
        ("COLD,-3", "MISSING,-3"),
        ("EALL,BF", "COLD,BF"),
        ("1,2\nCOLD", "999,2\nCOLD"),
        ("!CFLUX", "!CFLUX,AMP=MISSING"),
        ("COLD,-3", "COLD,NaN"),
        ("1,S4,-5", "1,S4,-5,0"),
        ("!HEAT,BETA", "!HEAT,TIMEPOINTS=A,BETA"),
    ] {
        let (m, s) = project(MESH, &cnt.replace(from, to));
        assert!(validate_frontistr_project(&m, &s).has_errors(), "{to}");
    }
}

const FILM_MESH: &str = include_str!("fixtures/heat_film/block.msh");
const FILM_CNT: &str = include_str!("fixtures/heat_film/block.cnt");

#[test]
fn films_and_initial_temperatures_round_trip() {
    let (m, s) = project(FILM_MESH, FILM_CNT);
    assert!(s.import_issues.is_empty(), "{:?}", s.import_issues);
    let out = tempfile::tempdir().unwrap();
    write_frontistr_project(out.path(), "block", &m, &s).unwrap();
    let (after, again) = read(out.path());
    assert!(again.import_issues.is_empty(), "{:?}", again.import_issues);
    assert_eq!(
        again.solver.initial_temperatures,
        s.solver.initial_temperatures
    );
    assert_eq!(again.solver.heat_exchanges, s.solver.heat_exchanges);
    assert_eq!(again.amplitudes, s.amplitudes);
    assert_eq!(after.meshes[0].surface_sets[0].name, "TOP");
    assert_eq!(
        after.meshes[0].surface_sets[0].surfaces,
        m.meshes[0].surface_sets[0].surfaces
    );
    assert_eq!(again.solver.heat_exchanges[0].face, Some(1));
    assert_eq!(
        again.solver.heat_exchanges[1].ambient_amp.as_deref(),
        Some("AIR")
    );
    assert_eq!(again.solver.initial_temperatures[0].temperature, 30.);
}

#[test]
fn invalid_thermal_conditions_cannot_be_published() {
    for (a, b) in [
        ("TYPE=TEMPERATURE", "TYPE=VELOCITY"),
        ("LOWER,30", "UNKNOWN,30"),
        ("LOWER,30", "LOWER,NaN"),
        ("UPPER,40", "UPPER,40,2"),
        ("F1,5", "F7,5"),
        ("F1,5", "F1,-1"),
        ("TOP,2,10", "TOP,2,NaN"),
        ("TOP,2,10", "TOP,2,10,0"),
        ("TOP,2,10", "BLOCK1,2,10"),
        ("BLOCK1,F1", "TOP,F1"),
        ("AMP1=HT", "AMP1=UNKNOWN"),
        ("AMP2=AIR", "AMP2=NONE"),
        ("AMP2=AIR", "AMP2=AIR,AMP2=HT"),
        ("AMP1=HT", "AMP=HT"),
    ] {
        let (m, s) = project(FILM_MESH, &FILM_CNT.replace(a, b));
        assert!(validate_frontistr_project(&m, &s).has_errors(), "{b}");
    }
    let (m, s) = project(
        &FILM_MESH
            .replace("\r\n", "\n")
            .replace("1,2\n!END", "1,7\n!END"),
        FILM_CNT,
    );
    assert!(validate_frontistr_project(&m, &s).has_errors());
}

#[test]
fn steady_convection_can_supply_the_temperature_reference() {
    let control = FILM_CNT
        .replace("\r\n", "\n")
        .replace("0.1,0.4", "0.0")
        .replace("BLOCK1,F1", "1,F0");
    let (m, s) = project(FILM_MESH, &control);
    assert!(
        !validate_frontistr_project(&m, &s).has_errors(),
        "{:?}",
        s.import_issues
    );
    assert_eq!(s.solver.heat_exchanges[0].face, Some(0));
}

const RAD_MESH: &str = include_str!("fixtures/heat_radiation/block.msh");
const RAD_CNT: &str = include_str!("fixtures/heat_radiation/block.cnt");

#[test]
fn mixed_radiation_and_convection_keep_order_faces_and_absolute_zero() {
    for zero in [Some(-273.16), Some(0.0), None] {
        let mesh = RAD_MESH.replace("\r\n", "\n").replace(
            "!ZERO\n-273.16\n",
            &zero.map_or_else(String::new, |z| format!("!ZERO\n{z}\n")),
        );
        let control = RAD_CNT
            .replace("BLOCK1,R1", "1,R0")
            .replace("!SRADIATE", "!FILM,AMP1=HT\nBLOCK1,F3,2,10\n!SRADIATE");
        let (m, s) = project(&mesh, &control);
        let out = tempfile::tempdir().unwrap();
        write_frontistr_project(out.path(), "block", &m, &s).unwrap();
        let (after, again) = read(out.path());
        assert!(again.import_issues.is_empty(), "{:?}", again.import_issues);
        assert_eq!(after.meshes[0].absolute_zero, zero);
        let rows = &again.solver.heat_exchanges;
        assert_eq!(rows, &s.solver.heat_exchanges);
        assert_eq!(
            rows.iter().map(|r| r.keyword()).collect::<Vec<_>>(),
            ["RADIATE", "FILM", "SRADIATE"]
        );
        assert_eq!(rows[0].face, Some(0));
        assert_eq!(rows[2].ambient_amp.as_deref(), Some("AIR"));
    }
}

#[test]
fn radiation_validates_targets_coefficients_and_references() {
    let (m, s) = project(RAD_MESH, &RAD_CNT.replace("0.1,0.4", "0.0"));
    assert!(!validate_frontistr_project(&m, &s).has_errors());
    for (a, b) in [
        ("R1", "F1"),
        ("R1", "R7"),
        ("4e-8", "-1"),
        ("2e-8", "inf"),
        ("TOP,2", "UNKNOWN,2"),
        ("BLOCK1,R1", "TOP,R1"),
        ("AMP1=HT", "AMP1=UNKNOWN"),
        ("AMP2=AIR", "AMP2=UNKNOWN"),
        ("TYPE=HEAT", "TYPE=STATIC"),
    ] {
        let (m, s) = project(RAD_MESH, &RAD_CNT.replace(a, b));
        assert!(validate_frontistr_project(&m, &s).has_errors(), "{b}");
    }
    for bad in ["NaN", "1\n2", "0\n!ZERO\n1", ""] {
        let (m, s) = project(&RAD_MESH.replace("-273.16", bad), RAD_CNT);
        assert!(validate_frontistr_project(&m, &s).has_errors(), "{bad}");
    }
}

const INTERVAL_CNT: &str = include_str!("fixtures/heat_intervals/block.cnt");

#[test]
fn heat_rows_keep_local_limits_and_named_schedules() {
    let cnt = INTERVAL_CNT
        .replace("\r\n", "\n")
        .replace("!TIME_POINTS", "!TIMEPOINTS")
        .replace(
            "!HEAT,",
            "!TIME_POINTS,NAME=GRID,TIME=STEP,GENERATE\n0,1,0.125\n!HEAT,",
        )
        .replace("0.2,0.5,0.001,100,30", "0.2,0.5,0,,30");
    let (m, s) = project(FILM_MESH, &cnt);
    assert!(s.import_issues.is_empty(), "{:?}", s.import_issues);
    let out = tempfile::tempdir().unwrap();
    write_frontistr_project(out.path(), "block", &m, &s).unwrap();
    let text = fs::read_to_string(out.path().join("block.cnt")).unwrap();
    assert_eq!(text.matches("!HEAT").count(), 1);
    assert_eq!(text.matches("!TIME_POINTS").count(), 2);
    assert!(text.find("!TIME_POINTS").unwrap() < text.find("!HEAT").unwrap());
    let (_, again) = read(out.path());
    assert!(again.import_issues.is_empty(), "{:?}", again.import_issues);
    assert_eq!(again.solver.heat, s.solver.heat);
    assert_eq!(again.solver.heat_timepoints, s.solver.heat_timepoints);
    let h = &again.solver.heat;
    assert_eq!(h.timepoints.as_deref(), Some("CHECK"));
    assert_eq!(h.rows.len(), 2);
    assert_eq!(h.rows[0].iterations, None);
    assert_eq!(h.rows[0].tolerance, Some(1e-6));
    assert_eq!(h.rows[1].minimum_increment, Some(0.));
    assert_eq!(h.rows[1].max_temperature_change, None);
    assert_eq!(h.rows[1].iterations, Some(30));
    assert_eq!(h.rows[1].tolerance, None);
    assert!(matches!(
        again.solver.heat_timepoints[1].schedule,
        fem_core::TimeSchedule::Generate { .. }
    ));
}

#[test]
fn invalid_heat_intervals_and_time_tables_block_publication() {
    let cnt = INTERVAL_CNT.replace("\r\n", "\n");
    for (from, to) in [
        ("0.2,0.5", "0.2,-1"),
        ("0.2,0.5", "0.2,0.5,1"),
        ("TIMEPOINTS=CHECK", "TIMEPOINTS=MISSING"),
        ("0.375", "0.125"),
        ("0.375", "NaN"),
        ("0.375", "0.3,0.4"),
        ("TIME=TOTAL", "TIME=DAY"),
        ("TIME=TOTAL", "TIME=STEP,GENERATE"),
        ("!HEAT,", "!TIME_POINTS,NAME=check\n0.2\n!HEAT,"),
        ("!HEAT,", "!TIME_POINTS,NAME=X,GENERATE\n0,1,0\n!HEAT,"),
        ("!HEAT,", "!TIME_POINTS,NAME=X,GENERATE\n1,0,1\n!HEAT,"),
        ("!HEAT,", "!TIME_POINTS,NAME=X,GENERATE\n0,1,1e-30\n!HEAT,"),
        ("!HEAT,", "!TIME_POINTS,NAME=X\n!HEAT,"),
    ] {
        let (m, s) = project(FILM_MESH, &cnt.replace(from, to));
        assert!(validate_frontistr_project(&m, &s).has_errors(), "{to}");
    }
}

const FIXED_MESH: &str = include_str!("fixtures/heat_fixtemp/block.msh");
const FIXED_CNT: &str = include_str!("fixtures/heat_fixtemp/block.cnt");

#[test]
fn fixed_cards_keep_boundaries_amp_scope_and_both_table_sources() {
    let cnt = FIXED_CNT.replace("\r\n", "\n").replace("6,40\n", "6,40\n7,0\n!FIXTEMP\n8,20\n");
    let (m,s) = project(FIXED_MESH, &cnt);
    assert!(s.import_issues.is_empty(), "{:?}",s.import_issues);
    let rows = &s.solver.fixed_temperatures;
    assert_eq!(rows.len(), 5);
    assert_eq!(rows[0].amplitude.as_deref(), Some("RAMP"));
    assert_eq!(rows[1].amplitude.as_deref(), Some("COOL"));
    assert!(rows[2..].iter().all(|bc| bc.amplitude.is_none()));
    assert!(!rows[3].starts_card && rows[4].starts_card);
    let out = tempfile::tempdir().unwrap();
    write_frontistr_project(out.path(),"block",&m,&s).unwrap();
    let text = fs::read_to_string(out.path().join("block.cnt")).unwrap();
    assert_eq!(text.matches("!FIXTEMP").count(),4);
    assert!(text.find("!AMPLITUDE").unwrap() < text.find("!FIXTEMP").unwrap());
    let (_,again) = read(out.path());
    assert!(again.import_issues.is_empty());
    assert_eq!(again.solver.fixed_temperatures, *rows);
    assert_eq!(again.amplitudes,s.amplitudes);
}

#[test]
fn invalid_fixed_temperature_cards_cannot_be_published() {
    for (a,b) in [
        ("AMP=COOL","AMP=NONE"),("AMP=COOL","AMP="),("AMP=COOL","AMP=COOL,AMP=RAMP"),
        ("AMP=COOL","AMP1=COOL"),("6,40","5,30"),("6,40","LOWER,30"),
        ("6,40","999,40"),("6,40","6,NaN"),("5,40","5,40,1"),
    ] {
        let (m,s) = project(FIXED_MESH,&FIXED_CNT.replace(a,b));
        assert!(validate_frontistr_project(&m,&s).has_errors(),"{b}");
    }
}

#[test]
fn surface_flux_round_trip_and_invalid_targets() {
    let mesh = include_str!("fixtures/heat_sflux/block.msh").replace("\r\n", "\n");
    let cnt = include_str!("fixtures/heat_sflux/block.cnt").replace("\r\n", "\n")
        .replace("TOP,100", "TOP,100\nBOTTOM,0")
        .replace("!SOLVER", "!DFLUX\n1,S2,10\n!SOLVER");
    let (m, s) = project(&mesh, &cnt);
    assert!(s.import_issues.is_empty(), "{:?}", s.import_issues);
    let rows = &s.solver.heat_fluxes;
    assert_eq!(rows.len(), 4);
    assert_eq!(rows[0].kind, fem_core::HeatFluxKind::Surface);
    assert_eq!(rows[1].amplitude.as_deref(), Some("HT"));
    assert_eq!(rows[1].value, 0.);
    assert_eq!(rows[2].amplitude, None);
    let out = tempfile::tempdir().unwrap();
    write_frontistr_project(out.path(), "block", &m, &s).unwrap();
    let (again, setup) = read(out.path());
    assert!(setup.import_issues.is_empty());
    assert_eq!(&setup.solver.heat_fluxes, rows);
    assert_eq!(again.meshes[0].surface_sets, m.meshes[0].surface_sets);
    for bad in ["1,100", "LOWER,100", "BLOCK1,100", "TOP,NaN", "TOP,100,1", "TOP"] {
        let (m, s) = project(&mesh, &cnt.replace("TOP,100", bad));
        assert!(validate_frontistr_project(&m, &s).has_errors(), "{bad}");
    }
    let (m, s) = project(&mesh, &cnt.replace("AMP=HT", "AMP=UNKNOWN"));
    assert!(validate_frontistr_project(&m, &s).has_errors());
}

#[test]
fn static_temperature_targets_and_expansion_round_trip() {
    let mesh = include_str!("fixtures/thermal_stress/block.msh").replace("\r\n", "\n");
    let cnt = include_str!("fixtures/thermal_stress/block.cnt").replace("\r\n", "\n");
    for in_mesh in [true, false] {
        let mut mesh = mesh.clone();
        let mut cnt = cnt.replace("UPPER,120", "5,120").replace("!REFTEMP\n20", "!REFTEMP\n0");
        if !in_mesh {
            mesh = mesh.replace("ITEM=3\n!ITEM=1", "ITEM=2\n!ITEM=1").replace("!ITEM=3\n1.2e-5\n", "");
            cnt = cnt.replace("!SOLVER", "!MATERIAL,NAME=MAT\n!ELASTIC\n200000,0.3\n!DENSITY\n7.85e-9\n!EXPANSION_COEF,TYPE=ISOTROPIC\n1.2d-5\n!SOLVER");
        }
        let (model, setup) = project(&mesh, &cnt);
        assert!(setup.import_issues.is_empty(), "{:?}", setup.import_issues);
        assert_eq!(setup.materials[0].expansion, Some(1.2e-5));
        assert_eq!(setup.materials[0].expansion_in_mesh, in_mesh);
        assert_eq!(setup.solver.reference_temperature, Some(0.));
        assert_eq!(setup.solver.applied_temperatures[1].node_group, "5");
        let out = tempfile::tempdir().unwrap();
        write_frontistr_project(out.path(), "block", &model, &setup).unwrap();
        let (_, again) = read(out.path());
        assert!(again.import_issues.is_empty(), "{:?}", again.import_issues);
        assert_eq!(again.materials, setup.materials);
        assert_eq!(again.solver.reference_temperature, Some(0.));
        assert_eq!(again.solver.applied_temperatures, setup.solver.applied_temperatures);
        assert_eq!(again.solver.initial_temperatures, setup.solver.initial_temperatures);
    }
    for (from, to) in [
        ("UPPER,120", "UNKNOWN,120"), ("UPPER,120", "999,120"),
        ("UPPER,120", "UPPER,NaN"), ("UPPER,120", "UPPER,120,0"),
        ("!TEMPERATURE", "!TEMPERATURE,READRESULT=1"),
        ("!REFTEMP\n20", "!REFTEMP\n20\n10"), ("!REFTEMP\n20", "!REFTEMP\nNaN"),
        ("!REFTEMP", "!REFTEMP\n10\n!REFTEMP"),
        ("TYPE=STATIC", "TYPE=EIGEN"),
    ] {
        let (m, s) = project(&mesh, &cnt.replace(from, to));
        assert!(validate_frontistr_project(&m, &s).has_errors(), "{to}");
    }
}

#[test]
fn temperature_result_stages_a_portable_frame_and_checks_inputs() {
    let input = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/stress_readresult");
    let mesh = fs::read_to_string(input.join("block.msh")).unwrap();
    let cnt = fs::read_to_string(input.join("block.cnt")).unwrap()
        .replace("READRESULT=1", "READRESULT=1,SSTEP=1,INTERVAL=1,READTYPE=STEP,GRPID=1");
    let (model, mut setup) = project(&mesh, &cnt);
    assert!(setup.import_issues.is_empty(), "{:?}", setup.import_issues);
    assert!(validate_frontistr_project(&model, &setup).has_errors());
    let ctrl = hecmw::load_hecmw_ctrl(input.join("hecmw_ctrl.dat")).unwrap();
    assert!(ctrl.import_issues.is_empty());
    setup.frontistr_control = ctrl.settings;
    let source = input.join("heat.res.0.1");
    let original = fs::read_to_string(&source).unwrap();
    let out = tempfile::tempdir().unwrap();
    let dir = out.path();
    let occupied = dir.join("bevyistr_temperature_1.res.0.1");
    fs::write(&occupied, "unrelated").unwrap();
    for _ in 0..2 {
        write_frontistr_project(dir, "block", &model, &setup).unwrap();
        let (_, reload) = read(dir);
        assert!(reload.import_issues.is_empty());
        assert_eq!(reload.solver.temperature_result, setup.solver.temperature_result);
        assert!(reload.solver.applied_temperatures.is_empty());
        let ctrl = hecmw::load_hecmw_ctrl(dir.join("hecmw_ctrl.dat")).unwrap();
        assert!(ctrl.import_issues.is_empty());
        let frame = ctrl.settings.temperature_file.unwrap();
        assert_eq!(frame, dir.join("bevyistr_temperature_2.res.0.1"));
        assert_eq!(fs::read_to_string(frame).unwrap(), original);
        assert_eq!(fs::read_to_string(&occupied).unwrap(), "unrelated");
    }
    let control = fs::read(dir.join("hecmw_ctrl.dat")).unwrap();
    let invalid = dir.join("bad.res.0.1");
    setup.frontistr_control.temperature_file = Some(invalid.clone());
    assert!(write_frontistr_project(dir, "block", &model, &setup).is_err());
    let raw = original.replace("\r\n", "\n");
    for bad in [
        raw.replace("TEMPERATURE", "NodalMISES"),
        raw.replace("8 1\n", "8 2\n"),
        raw.replace("TEMPERATURE\n1\n", "TEMPERATURE\n2\n"),
        raw.replace("3.0118396226422576E+01", "NaN"),
        raw.lines().take(21).collect::<Vec<_>>().join("\n"),
    ] {
        fs::write(&invalid, bad).unwrap();
        assert!(write_frontistr_project(dir, "block", &model, &setup).is_err());
        assert_eq!(fs::read(dir.join("hecmw_ctrl.dat")).unwrap(), control);
    }
    fs::write(&invalid, original).unwrap();
    setup.frontistr_control.result_header = Some("bad.res".into());
    assert!(write_frontistr_project(dir, "block", &model, &setup).is_err());
    for bad in ["READRESULT=0", "SSTEP=2", "INTERVAL=0", "READTYPE=BAD", "GRPID=2", "GRPID=1\nALL,20"] {
        let key = bad.split('=').next().unwrap();
        let from = format!("{key}={}", if key == "READTYPE" { "STEP" } else { "1" });
        let (_, broken) = project(&mesh, &cnt.replace(&from, bad));
        assert!(!broken.import_issues.is_empty(), "{bad}");
    }
}

#[test]
fn heat_series_preserves_sparse_time_inputs_and_rejects_invalid_steps() {
    let input = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/stress_series");
    let src = tempfile::tempdir().unwrap();
    let out = tempfile::tempdir().unwrap();
    let mesh = fs::read_to_string(input.join("block.msh")).unwrap();
    let cnt = fs::read_to_string(input.join("block.cnt")).unwrap();
    let (m, mut s) = project(&mesh, &cnt);
    assert!(s.import_issues.is_empty(), "{:?}", s.import_issues);
    let frame = |n| src.path().join(format!("heat.res.0.{n}"));
    let copy = |n| fs::copy(input.join(format!("heat.res.0.{n}")), frame(n)).unwrap();
    s.frontistr_control.temperature_file = Some(frame(1));
    copy(2);
    assert!(write_frontistr_project(out.path(), "block", &m, &s).is_err());
    copy(4);
    write_frontistr_project(out.path(), "block", &m, &s).unwrap();
    let (_, again) = read(out.path());
    assert!(again.import_issues.is_empty(), "{:?}", again.import_issues);
    assert_eq!(s.solver.temperature_result, again.solver.temperature_result);
    let ctrl = || {
        hecmw::load_hecmw_ctrl(out.path().join("hecmw_ctrl.dat"))
            .unwrap()
            .settings
    };
    let mut reopened = again;
    reopened.frontistr_control = ctrl();
    let second = tempfile::tempdir().unwrap();
    write_frontistr_project(second.path(), "block", &m, &reopened).unwrap();
    let mut spec = s.solver.temperature_result.unwrap();
    spec.start = Some(1);
    s.solver.temperature_result = Some(spec);
    assert!(write_frontistr_project(out.path(), "block", &m, &s).is_err());
    spec.mode = Some(fem_core::TemperatureReadType::Time);
    s.solver.temperature_result = Some(spec);
    write_frontistr_project(out.path(), "block", &m, &s).unwrap();
    let sparse = ctrl().temperature_file.unwrap();
    assert!(!sparse.exists() && !sparse.with_extension("3").exists());
    copy(3);
    write_frontistr_project(out.path(), "block", &m, &s).unwrap();
    let full = ctrl().temperature_file.unwrap();
    assert_ne!(full, sparse);
    assert!(full.with_extension("3").is_file());
    fs::copy(frame(2), frame(3)).unwrap();
    assert!(write_frontistr_project(out.path(), "block", &m, &s).is_err());
    assert_eq!(ctrl().temperature_file.unwrap(), full);
    for bad in [
        "READRESULT=0",
        "READRESULT=1,SSTEP=2",
        "READRESULT=3,INTERVAL=0",
        "READRESULT=4,READTYPE=UNKNOWN",
        "READRESULT=4,READTYPE=STEP,SSTEP=0",
    ] {
        let (_, invalid) = project(
            &mesh,
            &cnt.replace("READRESULT=4,SSTEP=2,INTERVAL=2,READTYPE=STEP", bad),
        );
        assert!(!invalid.import_issues.is_empty(), "{bad}");
    }
}

#[test]
fn restart_controls_preserve_omission_and_reject_ambiguous_or_incomplete_state() {
    let base = CNT.replace("0.0\n!FIXTEMP", "0.1,1.0\n!FIXTEMP");
    let with = |card: &str| project(MESH, &base.replace("!HEAT", &format!("{card}\n!HEAT")));
    for card in ["!RESTART", "!RESTART,FREQUENCY=0", "!RESTART,VERSION=6", "!RESTART,FREQUENCY=2,VERSION=6"] {
        let (model, mut setup) = with(card);
        assert!(setup.import_issues.is_empty(), "{:?}", setup.import_issues);
        setup.frontistr_control.restart_files.push(hecmw::ctrl_reader::restart_binding("save","INOUT","state").unwrap());
        let dir = tempfile::tempdir().unwrap();
        write_frontistr_project(dir.path(), "block", &model, &setup).unwrap();
        let (_,again)=read(dir.path());
        assert_eq!(again.solver.restart,setup.solver.restart);
        assert!(again.solver.restart.is_some());
    }
    for card in ["!RESTART,FREQUENCY=x", "!RESTART,VERSION=0", "!RESTART,FREQUENCY=-2147483648",
        "!RESTART,FREQUENCY=1,FREQUENCY=2","!RESTART\n!RESTART","!RESTART,READ","!RESTART\n1,2"] {
        assert!(!with(card).1.import_issues.is_empty(), "{card}");
    }
    let (model,mut setup)=with("!RESTART,FREQUENCY=-2");
    let dir=tempfile::tempdir().unwrap();
    assert!(validate_frontistr_project(&model,&setup).has_errors());
    setup.frontistr_control.restart_files.push(hecmw::ctrl_reader::restart_binding("save","INOUT","state").unwrap());
    assert!(!validate_frontistr_project(&model,&setup).has_errors());
    assert!(write_frontistr_project(dir.path(),"block",&model,&setup).is_err());
    fs::write(dir.path().join("state.0"),[4,0,0]).unwrap();
    assert!(write_frontistr_project(dir.path(),"block",&model,&setup).is_err());
    assert!(!dir.path().join("hecmw_ctrl.dat").exists());
}
