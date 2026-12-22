use fem_core::{AnalysisSetup, AnalysisType, FemModel};
use hecmw::{
    load_cnt_file, load_hecmw_ctrl, load_mesh_project, validate_frontistr_project,
    write_frontistr_project,
};
use std::{fs, path::Path};
const MESH: &str = "!NODE
1,0,0,0
2,1,0,0
3,0,1,0
4,0,0,1
!ELEMENT,TYPE=341,EGRP=EALL
1,1,2,3,4
!MATERIAL,NAME=M,ITEM=2
!ITEM=1,SUBITEM=2
210000,0.3
!ITEM=2
7.87e-9
!SECTION,TYPE=SOLID,EGRP=EALL,MATERIAL=M
!NGROUP,NGRP=FIX
1,2,3
!NGROUP,NGRP=TIP
4
!END
";
const MODES: &str = "!SOLUTION,TYPE=EIGEN
!EIGEN
10,1e-8,60
";
const SWEEP: &str = "!SOLUTION,TYPE=DYNAMIC
!DYNAMIC
11,2
14000,16000,20,15000
0.,6.6e-5
1,1,0,7.2e-7
10,2,1
1,1,1,1,1,1
!EIGENREAD
eigen_0.log
1,5
!FLOAD,LOAD CASE=2
TIP,2,1.
";
const COMMON: &str = "!BOUNDARY
FIX,1,3,0
!SOLVER,METHOD=CG,PRECOND=1
10000,1
1e-8,1,1
!WRITE,RESULT
!END
";
fn read(dir: &Path) -> (FemModel, AnalysisSetup) {
    let mesh = load_mesh_project(dir.join("beam.msh")).unwrap();
    let mut setup = AnalysisSetup {
        materials: mesh.materials,
        sections: mesh.sections,
        import_issues: mesh.import_issues,
        ..Default::default()
    };
    load_cnt_file(dir.join("beam_freq.cnt"), &mesh.mesh, 0)
        .unwrap()
        .merge_into(&mut setup);
    (
        FemModel {
            meshes: vec![mesh.mesh],
            ..Default::default()
        },
        setup,
    )
}
fn input(dir: &Path) {
    fs::write(dir.join("beam.msh"), MESH).unwrap();
    fs::write(dir.join("beam_eigen.cnt"), format!("{MODES}{COMMON}")).unwrap();
    fs::write(dir.join("beam_freq.cnt"), format!("{SWEEP}{COMMON}")).unwrap();
}
#[test]
fn paired_export_retains_modes_loads_and_result_links() {
    let dir = tempfile::tempdir().unwrap();
    input(dir.path());
    let (model, mut setup) = read(dir.path());
    assert!(setup.import_issues.is_empty(), "{:?}", setup.import_issues);
    assert_eq!(setup.solver.analysis_type, AnalysisType::Frequency);
    assert_eq!(setup.solver.eigen.mode_count, 10);
    setup.solver.frequency.as_mut().unwrap().loads[0].amplitude = -1.5;
    let out = tempfile::tempdir().unwrap();
    write_frontistr_project(out.path(), "beam", &model, &setup).unwrap();
    let (after, other) = read(out.path());
    assert!(
        !validate_frontistr_project(&after, &other).has_errors(),
        "{:?}",
        other.import_issues
    );
    assert_eq!(setup.solver.frequency, other.solver.frequency);
    assert_eq!(setup.solver.eigen, other.solver.eigen);
    let freq = out.path().join("hecmw_ctrl_freq.dat");
    assert_eq!(
        fs::read(&freq).unwrap(),
        fs::read(out.path().join("hecmw_ctrl.dat")).unwrap()
    );
    assert!(load_hecmw_ctrl(&freq).unwrap().import_issues.is_empty());
    let damaged = fs::read_to_string(&freq)
        .unwrap()
        .replace("eig_beam.res", "old.res");
    fs::write(&freq, damaged).unwrap();
    assert!(!load_hecmw_ctrl(&freq).unwrap().import_issues.is_empty());
}
#[test]
fn incomplete_or_inconsistent_frequency_setups_are_blocked() {
    let dir = tempfile::tempdir().unwrap();
    for (from, to) in [
        ("1,5", "1,11"),
        ("TIP,2", "MISSING,2"),
        ("11,2", "11,1"),
        ("TIP,2,1.", "TIP,2,NaN"),
        ("CASE=2", "CASE=3"),
        ("eigen_0.log", "../old.log"),
        ("14000", "17000"),
    ] {
        input(dir.path());
        fs::write(
            dir.path().join("beam_freq.cnt"),
            format!("{}{COMMON}", SWEEP.replace(from, to)),
        )
        .unwrap();
        let (m, s) = read(dir.path());
        assert!(validate_frontistr_project(&m, &s).has_errors(), "{to}");
    }
    input(dir.path());
    fs::write(
        dir.path().join("beam_eigen.cnt"),
        format!("{MODES}{}", COMMON.replace("FIX,1", "FIX,2")),
    )
    .unwrap();
    assert!(!read(dir.path()).1.import_issues.is_empty());
    fs::remove_file(dir.path().join("beam_eigen.cnt")).unwrap();
    assert!(!read(dir.path()).1.import_issues.is_empty());
}
