use fem_core::{AnalysisSetup, FemModel, Hyperelastic, TimeIntegration};
use hecmw::{
    load_cnt_file, load_mesh_project, validate_frontistr_project, write_frontistr_project,
};
use std::{fs, path::Path};

const MESH: &str = "\
!NODE
1,0,0,0
2,1,0,0
3,0,1,0
3121,0,0,1
!ELEMENT,TYPE=341,EGRP=EALL
1,1,2,3,3121
!MATERIAL,NAME=M1,ITEM=2
!ITEM=1,SUBITEM=2
4000,0.3
!ITEM=2
1e-9
!SECTION,TYPE=SOLID,EGRP=EALL,MATERIAL=M1
!NGROUP,NGRP=FIX
1,2,3
!NGROUP,NGRP=CL1
3121
!AMPLITUDE, NAME=AMP1
1,0,0.125,1D-05
-2.000000000000001,2e-5
!AMPLITUDE,NAME=AMP2
0,0
1,1
!END
";

const CONTROL: &str = "\
!VERSION
3
!WRITE,LOG,FREQUENCY=5000
!WRITE,RESULT,FREQUENCY=100
!SOLUTION, TYPE=DYNAMIC
!DYNAMIC,TYPE=LINEAR
11,1
0,1,500000,1e-8
0.5,0.25
1,1,0,0
100000,3121,500
1,1,1,1,1,1
!BOUNDARY,GRPID=1,AMP=AMP1
FIX,1,3,0
!CLOAD,GRPID=1,AMP=AMP1
CL1,3,-1
!CLOAD,GRPID=1,AMP=AMP2
CL1,3,-1
!STEP,SUBSTEPS=500000
1e-8,5e-3
BOUNDARY,1
LOAD,1
!END
";

fn read(dir: &Path) -> (FemModel, AnalysisSetup) {
    let p = load_mesh_project(dir.join("beam.msh")).unwrap();
    let mut setup = AnalysisSetup {
        materials: p.materials,
        sections: p.sections,
        amplitudes: p.amplitudes,
        import_issues: p.import_issues,
        ..Default::default()
    };
    load_cnt_file(dir.join("beam.cnt"), &p.mesh, 0)
        .unwrap()
        .merge_into(&mut setup);
    let model = FemModel {
        meshes: vec![p.mesh],
        ..Default::default()
    };
    (model, setup)
}

fn project(mesh: &str, cnt: &str) -> (FemModel, AnalysisSetup) {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("beam.msh"), mesh).unwrap();
    fs::write(dir.path().join("beam.cnt"), cnt).unwrap();
    read(dir.path())
}

#[test]
fn structural_steps_keep_distinct_times_amplitudes_and_material_sources() {
    for nonlinear in [false, true] {
        let cnt = if nonlinear {
            CONTROL.replace("TYPE=LINEAR\n11,1","TYPE=NONLINEAR\n1,1")
                .replace("!END","!MATERIAL,NAME=M1\n!DENSITY\n1e-8\n!HYPERELASTIC,TYPE=NEOHOOKE\n1000,5e-5\n!END")
        } else {
            CONTROL.to_owned()
        };
        let (model, setup) = project(MESH, &cnt);
        assert!(setup.import_issues.is_empty(), "{:?}", setup.import_issues);
        let d = setup.solver.dynamic.as_ref().unwrap();
        assert_eq!(
            d.integration,
            if nonlinear {
                TimeIntegration::Newmark
            } else {
                TimeIntegration::CentralDifference
            }
        );
        assert_eq!(d.monitor_node_or_group, "3121");
        assert_eq!(d.end_time, 1.0);
        assert_eq!(setup.solver.dynamic_step.as_ref().unwrap().duration, 0.005);
        assert_eq!(
            setup.amplitudes[0].points.as_ref(),
            &[(1., 0.), (0.125, 1e-5), (-2.000000000000001, 2e-5)]
        );
        if nonlinear {
            let mat = &setup.materials[0];
            assert_eq!(mat.density, Some(1e-8));
            assert_eq!(mat.mesh_elastic, Some((4000., 0.3, Some(1e-9))));
            assert_eq!(
                mat.hyperelastic,
                Some(Hyperelastic::NeoHooke {
                    c10: 1000.,
                    d: 5e-5
                })
            );
        }
        let dir = tempfile::tempdir().unwrap();
        write_frontistr_project(dir.path(), "beam", &model, &setup).unwrap();
        let (_, mut after) = read(dir.path());
        assert!(after.import_issues.is_empty(), "{:?}", after.import_issues);
        assert_eq!(after.solver.dynamic, setup.solver.dynamic);
        assert_eq!(after.solver.dynamic_step, setup.solver.dynamic_step);
        assert_eq!(after.materials, setup.materials);
        assert_eq!(after.amplitudes, setup.amplitudes);
        assert_eq!(after.output.log_frequency, Some(5000));
        assert_eq!(after.output.write_res.frequency, 100);
        assert_eq!(
            after.boundary_conditions[0].amplitude.as_deref(),
            Some("AMP1")
        );
        assert_eq!(after.nodal_loads.len(), 2);
        assert_eq!(after.nodal_loads[0].amplitude.as_deref(), Some("AMP1"));
        after.remove_load_group(0);
        assert_eq!(after.nodal_loads.len(), 1);
        assert_eq!(after.nodal_loads[0].amplitude.as_deref(), Some("AMP2"));
    }
}

#[test]
fn malformed_tables_and_unsupported_amplitude_modes_block_publication() {
    for (old, new) in [
        ("NAME=AMP2", "NAME=amp1"),
        ("NAME=AMP2", "NAME=HECMW_TEST"),
        ("NAME=AMP2", "NAME=AMP2,VALUE=UNKNOWN"),
        ("NAME=AMP2", "NAME=AMP2,TYPE=TIMEVALUE"),
        ("1D-05", "NaN"),
        ("1D-05", "0"),
        ("0.125,1D-05", "0.125"),
    ] {
        let (model, setup) = project(&MESH.replace(old, new), CONTROL);
        assert!(
            setup
                .import_issues
                .iter()
                .any(|i| i.keyword.starts_with("!AMPLITUDE")),
            "{new}"
        );
        let dir = tempfile::tempdir().unwrap();
        assert!(write_frontistr_project(dir.path(), "beam", &model, &setup).is_err());
        assert!(!dir.path().join("beam.msh").exists());
    }
}

#[test]
fn dynamic_export_rechecks_references_and_method_after_edits() {
    let (model, original) = project(MESH, CONTROL);
    assert!(!validate_frontistr_project(&model, &original).has_errors());
    let blocked = |change: fn(&mut AnalysisSetup)| {
        let mut setup = original.clone();
        change(&mut setup);
        assert!(validate_frontistr_project(&model, &setup).has_errors());
    };
    blocked(|s| s.amplitudes.clear());
    blocked(|s| s.nodal_loads[0].amplitude = Some("MISSING".into()));
    blocked(|s| s.boundary_conditions[0].amplitude = Some("MISSING".into()));
    blocked(|s| s.solver.dynamic.as_mut().unwrap().monitor_node_or_group = "999".into());
    blocked(|s| s.solver.dynamic.as_mut().unwrap().mass_matrix = 2);
    blocked(|s| s.materials[0].density = None);
    blocked(|s| s.nodal_loads.clear());
    blocked(|s| s.output.log_frequency = Some(0));
}

fn impact_control() -> String {
    CONTROL.replace("TYPE=LINEAR\n11,1", "TYPE=NONLINEAR\n1,1")
        .replace("!STEP,", "!VELOCITY, TYPE=INITIAL, GRPID=7\nCL1,3,3,-4427\n!CONTACT_ALGO, TYPE=SLAGRANGE\n!CONTACT, GRPID=2, INTERACTION=FSLID\nCP1,0,1e5\n!STEP,")
        .replace("LOAD,1\n!END", "LOAD,1\nBOUNDARY,7\nCONTACT,2\n!MATERIAL,NAME=M1\n!ELASTIC\n4000,0.3\n!PLASTIC\n70,0\n!END")
}

#[test]
fn dynamic_contact_keeps_initial_velocity_mass_and_step_references() {
    use fem_core::{ContactPair, ContactType, NodeSetRef, SurfaceSetRef};
    let (model, mut setup) = project(MESH, &impact_control());
    assert!(setup.import_issues.is_empty(), "{:?}", setup.import_issues);
    assert_eq!(setup.materials[0].density, Some(1e-9));
    let velocity = setup.solver.initial_velocity.as_mut().unwrap();
    assert_eq!(velocity.value, -4427.);
    velocity.value = 0.;
    let mut pair = ContactPair::new_node_surface(
        "CP1",
        SurfaceSetRef::new(0, 0),
        NodeSetRef::new(0, 1),
        ContactType::FiniteSliding,
    )
    .with_contact_parameters(0., Some(1e5));
    pair.group_id = Some(2);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("impact.cnt");
    assert!(hecmw::write_cnt_file(&path, &setup).is_err());
    let write = |setup: &AnalysisSetup| {
        hecmw::write_cnt_file_with_contacts(&path, setup, std::slice::from_ref(&pair))
    };
    write(&setup).unwrap();
    let data = load_cnt_file(&path, &model.meshes[0], 0).unwrap();
    assert!(data.import_issues.is_empty(), "{:?}", data.import_issues);
    let solver = data.solver.unwrap();
    assert_eq!(solver.initial_velocity, setup.solver.initial_velocity);
    assert_eq!(solver.dynamic_step, setup.solver.dynamic_step);
    assert_eq!(data.contact_settings[0].group_id, 2);
    setup.solver.dynamic_step.as_mut().unwrap().groups.pop();
    assert!(write(&setup).is_err());
}

#[test]
fn unsupported_initial_velocities_cannot_be_silently_exported() {
    for bad in [
        "MISSING,3,3,1",
        "CL1,3,3,NaN",
        "CL1,1,3,1",
        "CL1,3,3,0\nCL1,2,2,1",
        "CL1,4,4,1",
    ] {
        let (_, setup) = project(MESH, &impact_control().replace("CL1,3,3,-4427", bad));
        assert!(
            setup
                .import_issues
                .iter()
                .any(|issue| issue.keyword.starts_with("!VELOCITY")),
            "{bad}"
        );
    }
}

#[test]
fn mixed_amplitudes_keep_their_source_and_value_mode() {
    let (head, _) = MESH.split_once("!AMPLITUDE,NAME=AMP2").unwrap();
    let mesh = head.replace("NAME=AMP1","NAME=AMP1,DEFINITION=TABULAR,TIME=STEP TIME,VALUE=ABSOLUTE") + "!END\n";
    let cnt = CONTROL.replace("!END","!AMPLITUDE,NAME=AMP2,TIME=STEP,VALUE=RELATIVE\n0,0\n1,1\n!END");
    let (model, setup) = project(&mesh, &cnt);
    assert!(setup.import_issues.is_empty(), "{:?}", setup.import_issues);
    assert!(setup.amplitudes[0].absolute);
    assert!(!setup.amplitudes[1].absolute);
    let dir = tempfile::tempdir().unwrap();
    write_frontistr_project(dir.path(), "beam", &model, &setup).unwrap();
    for (file, name) in [("beam.msh","AMP1"),("beam.cnt","AMP2")] {
        let text = fs::read_to_string(dir.path().join(file)).unwrap();
        assert_eq!(text.matches("!AMPLITUDE").count(), 1);
        assert!(text.contains(&format!("!AMPLITUDE, NAME={name}")));
    }
    let (_, after) = read(dir.path());
    assert_eq!(after.amplitudes,setup.amplitudes);
    let (_, duplicate) = project(MESH, &cnt);
    let empty = tempfile::tempdir().unwrap();
    assert!(write_frontistr_project(empty.path(), "beam", &model, &duplicate).is_err());
    assert!(!empty.path().join("beam.msh").exists());
}
