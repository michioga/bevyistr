use super::*;
use std::{fs, path::Path, process::Command};

fn source(case: &str) -> PathBuf {
    let base = PathBuf::from(std::env::var_os("BEVYISTR_TUTORIAL_DIR").unwrap());
    base.parent()
        .unwrap()
        .join("tests/feature/analysis")
        .join(match case {
            "I361" => "static/exI",
            "ri_solid" => "static/reduced_integration",
            _ => "interaction/contact_restart_fric",
        })
}

fn prepare(case: &str, suffix: &str, mpi: bool) -> tempfile::TempDir {
    let src = source(case);
    let root = tempfile::tempdir().unwrap();
    let dir = root.path();
    fs::copy(src.join(format!("{case}.msh")), dir.join("job.msh")).unwrap();
    fs::copy(src.join(format!("{case}{suffix}.cnt")), dir.join("job.cnt")).unwrap();
    let mesh = if mpi {
        fs::write(
            dir.join("hecmw_part_ctrl.dat"),
            "!PARTITION,TYPE=NODE-BASED,METHOD=PMETIS,DOMAIN=2\n",
        )
        .unwrap();
        "!MESH,NAME=part_in,TYPE=HECMW-ENTIRE\n job.msh\n!MESH,NAME=part_out,TYPE=HECMW-DIST\n parts\n!MESH,NAME=fstrMSH,TYPE=HECMW-DIST\n parts"
    } else {
        "!MESH,NAME=fstrMSH,TYPE=HECMW-ENTIRE\n job.msh"
    };
    fs::write(dir.join("hecmw_ctrl.dat"),format!("{mesh}\n!CONTROL,NAME=fstrCNT\n job.cnt\n!RESULT,NAME=fstrRES,IO=OUT\n job.res\n!RESTART,NAME=restart-out,IO=INOUT\n state\n")).unwrap();
    root
}

fn baseline(dir: &Path, mpi: bool) {
    let run = |cmd: &mut Command| {
        let output = cmd.current_dir(dir).output().unwrap();
        assert!(output.status.success(), "{output:?}");
        String::from_utf8_lossy(&output.stdout).into_owned()
    };
    let exe = std::env::var_os("FRONTISTR_EXECUTABLE").unwrap();
    let mut cmd = if mpi {
        run(&mut Command::new(
            std::env::var_os("FRONTISTR_PARTITIONER").unwrap(),
        ));
        let mut cmd = Command::new(std::env::var_os("FRONTISTR_MPI_LAUNCHER").unwrap());
        cmd.args(["-n", "2"]).arg(exe);
        cmd
    } else {
        Command::new(exe)
    };
    let log = run(cmd.args(["-t", "1"]));
    assert!(log.contains("FrontISTR Completed"), "{log}");
}

fn compare(reference: &Path, out: &Path, name: &str, tol: f64) -> f64 {
    let read = |dir: &Path| fs::read_to_string(dir.join(name)).unwrap();
    let a = read(reference);
    let b = read(out);
    assert!(a.contains("DISPLACEMENT"));
    let mut worst = 0.0_f64;
    let mut right = b.split_whitespace();
    for (i, x) in a.split_whitespace().enumerate() {
        let y = right.next().unwrap();
        if let (Ok(v), Ok(w)) = (x.parse::<f64>(), y.parse::<f64>()) {
            let diff = (v - w).abs();
            assert!(diff <= tol * (1. + v.abs()), "{name} token {i}: {x} vs {y}");
            worst = worst.max(diff);
        } else {
            assert_eq!(x, y, "{name} token {i}");
        }
    }
    assert!(right.next().is_none());
    worst
}

fn verify(case: &str, interval: i32) {
    for mode in [SolverLaunchMode::Direct, SolverLaunchMode::Mpi] {
        let mpi = mode == SolverLaunchMode::Mpi;
        let ranks = if mpi { 2 } else { 1 };
        let full = prepare(case, "", mpi);
        baseline(full.path(), mpi);
        // Frictional contact may converge on a different iteration after restart.
        // Also require exact agreement with FrontISTR's own split run.
        let split = (case == "contact_restart_fric").then(|| {
            let dir = prepare(case, "_half", mpi);
            baseline(dir.path(), mpi);
            fs::copy(
                source(case).join(format!("{case}_restart.cnt")),
                dir.path().join("job.cnt"),
            )
            .unwrap();
            baseline(dir.path(), mpi);
            dir
        });
        let saved = tempfile::tempdir().unwrap();
        let resumed = tempfile::tempdir().unwrap();
        let mid = case == "I361";
        let checkpoint = tempfile::tempdir().unwrap();
        for resume in [false, true] {
            let src = prepare(
                case,
                if mid {
                    ""
                } else if resume {
                    "_restart"
                } else {
                    "_half"
                },
                mpi,
            );
            let out = if resume { resumed.path() } else { saved.path() };
            let (mut app, button, stop) =
                load_workflow_project(src.path(), out, "job", installed_run(mode));
            let setup = app.world().resource::<AnalysisSetup>();
            assert!(setup.import_issues.is_empty(), "{:?}", setup.import_issues);
            let freq = if resume { -interval } else { interval };
            crate::solver_editor::dynamic_tests::edit_checkpoint(
                &mut app,
                &freq.to_string(),
                "7",
                resume.then_some(if mid { checkpoint.path() } else { saved.path() }),
            );
            click(&mut app, button);
            if mid && !resume {
                // The ten increments can finish within a single GUI poll. Preserve
                // the completed fifth checkpoint before the final write replaces it.
                let deadline = Instant::now() + Duration::from_secs(60);
                let sixth = out.join("job.res.0.6");
                while !sixth.exists() {
                    assert!(Instant::now() < deadline);
                    app.update();
                    let run = app.world().resource::<FrontistrRunState>();
                    assert!(
                        run.is_running(),
                        "{} {}",
                        run.status_label(),
                        run.log_label()
                    );
                    std::thread::yield_now();
                }
                for rank in 0..ranks {
                    let name = format!("state.{rank}");
                    let bytes = fs::read(out.join(&name)).unwrap();
                    let offset = size_of::<usize>() + 4;
                    assert_eq!(
                        i32::from_ne_bytes(bytes[offset..offset + 4].try_into().unwrap()),
                        interval
                    );
                    fs::write(checkpoint.path().join(name), bytes).unwrap();
                }
                click(&mut app, stop);
                wait_until(&mut app, 20, |w| {
                    !w.resource::<FrontistrRunState>().is_running()
                });
                assert_eq!(
                    app.world().resource::<FrontistrRunState>().phase,
                    SolverRunPhase::Stopped
                );
                for name in [
                    "job.msh",
                    "job.cnt",
                    "hecmw_ctrl.dat",
                    "hecmw_part_ctrl.dat",
                ] {
                    if out.join(name).is_file() {
                        fs::copy(out.join(name), checkpoint.path().join(name)).unwrap();
                    }
                }
            } else {
                wait_until(&mut app, 60, |world| {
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
            }
            let msh = hecmw::load_mesh_project(out.join("job.msh")).unwrap();
            let cnt = hecmw::load_cnt_file(out.join("job.cnt"), &msh.mesh, 0).unwrap();
            let ctrl = hecmw::load_hecmw_ctrl(out.join("hecmw_ctrl.dat")).unwrap();
            assert!(
                msh.import_issues.is_empty()
                    && cnt.import_issues.is_empty()
                    && ctrl.import_issues.is_empty(),
                "{:?}",
                cnt.import_issues
            );
            assert_eq!(
                ctrl.settings.restart_files[0].io,
                fem_core::RestartIo::InOut
            );
            let solver = cnt.solver.unwrap();
            let input = &app.world().resource::<AnalysisSetup>().solver;
            assert_eq!(solver.solid_integration, input.solid_integration);
            if case == "ri_solid" {
                assert_eq!(solver.solid_integration.len(), 6);
                assert!(cnt.materials.iter().any(|m| m.cauchy));
            } else if case == "contact_restart_fric" {
                assert_eq!(solver.solver_nset, Some(0));
                assert_eq!(solver.gmres_pair, Some([0.1, 0.1]));
                assert_eq!(cnt.boundary_conditions.len(), 4);
            }
            let r = solver.restart.unwrap();
            assert_eq!((r.frequency, r.version), (Some(freq), Some(7)));
            if mid && !resume {
                for rank in 0..ranks {
                    for step in 1..=interval {
                        compare(full.path(), out, &format!("job.res.{rank}.{step}"), 1e-8);
                    }
                }
                continue;
            }
            let frames = &app.world().resource::<FemResultSet>().by_mesh[0];
            let end = if mid {
                10
            } else if resume {
                4
            } else {
                2
            };
            assert_eq!(frames.last().unwrap().step, end);
            let mut worst = 0.0_f64;
            for rank in 0..ranks {
                for step in (if resume { if mid { 6 } else { 3 } } else { 1 })..=end {
                    if case == "ri_solid" && step % 2 == 1 {
                        continue;
                    }
                    let name = format!("job.res.{rank}.{step}");
                    if let Some(dir) = &split {
                        compare(dir.path(), out, &name, 0.);
                    }
                    worst = worst.max(compare(
                        full.path(),
                        out,
                        &name,
                        if split.is_some() { 1e-6 } else { 1e-8 },
                    ));
                }
            }
            println!(
                "{case} ranks={ranks} resume={resume} frames={} max_abs={worst:e}",
                frames.len()
            );
        }
    }
}

#[test]
#[ignore = "Requires FrontISTR source, solver, partitioner and MPI"]
fn nonlinear() {
    verify("I361", 5)
}
#[test]
#[ignore = "Requires FrontISTR source, solver, partitioner and MPI"]
fn plastic() {
    verify("ri_solid", 2)
}
#[test]
#[ignore = "Requires FrontISTR source, solver, partitioner and MPI"]
fn friction() {
    verify("contact_restart_fric", 1)
}
