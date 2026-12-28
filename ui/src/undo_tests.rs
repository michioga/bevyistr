//! History boundaries exercised through the same load and keyboard systems as the UI.
use super::{UndoInProgress, UndoStack, push_undo_before_setup_change, undo_redo_system};
use crate::{
    project_io::{CameraFitRequest, apply_pending_cnt_system, mesh_load_system},
    step_import::StepImport,
};
use bevy::prelude::*;
use fem_core::{
    AnalysisSetup, FemMesh, FemModel, FemModelVersion, MeshLoadRequest, MeshLoadStatus, NodeId,
    PendingCntLoad, UiKeyboardState,
};

fn history_app() -> App {
    let mut app = App::new();
    app.init_resource::<AnalysisSetup>()
        .init_resource::<ButtonInput<KeyCode>>()
        .init_resource::<UiKeyboardState>()
        .init_resource::<UndoStack>()
        .init_resource::<UndoInProgress>()
        .add_systems(
            Update,
            (push_undo_before_setup_change, undo_redo_system).chain(),
        );
    app
}

fn shortcut(app: &mut App, key: KeyCode) {
    let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
    keys.press(KeyCode::ControlLeft);
    keys.press(key);
    app.update();
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .reset_all();
    app.update();
}

#[test]
fn fast_history_shortcuts_use_modifiers_at_the_key_press() {
    use KeyCode::*;
    use bevy::input::{
        ButtonState::{Pressed, Released},
        InputPlugin,
        keyboard::{Key, KeyboardInput},
    };
    let mut app = history_app();
    app.add_plugins(InputPlugin);
    app.update();
    app.world_mut()
        .resource_mut::<AnalysisSetup>()
        .add_constraint(0, vec![NodeId(0)], 1, 3, 0.0);
    app.update();
    let mut frame = |events: &[_], expected: usize| {
        for &(key_code, state) in events {
            app.world_mut().write_message(KeyboardInput {
                key_code,
                logical_key: match key_code {
                    ControlLeft => Key::Control,
                    ShiftLeft => Key::Shift,
                    _ => Key::Character("z".into()),
                },
                state,
                text: None,
                repeat: false,
                window: Entity::PLACEHOLDER,
            });
        }
        app.update();
        assert_eq!(
            app.world()
                .resource::<AnalysisSetup>()
                .boundary_conditions
                .len(),
            expected
        );
    };
    frame(
        &[
            (ControlLeft, Pressed),
            (ControlLeft, Released),
            (KeyZ, Pressed),
            (KeyZ, Released),
        ],
        1,
    );
    frame(
        &[
            (ControlLeft, Pressed),
            (KeyZ, Pressed),
            (KeyZ, Released),
            (ControlLeft, Released),
        ],
        0,
    );
    frame(
        &[
            (ControlLeft, Pressed),
            (ShiftLeft, Pressed),
            (KeyZ, Pressed),
            (KeyZ, Released),
            (ShiftLeft, Released),
            (ControlLeft, Released),
        ],
        1,
    );
}

fn edited_model() -> App {
    let mut app = history_app();
    app.insert_resource(FemModel::demo_hex8())
        .init_resource::<MeshLoadRequest>()
        .init_resource::<MeshLoadStatus>()
        .init_resource::<FemModelVersion>()
        .init_resource::<CameraFitRequest>()
        .init_resource::<StepImport>()
        .init_resource::<PendingCntLoad>()
        .add_systems(
            Update,
            (mesh_load_system, apply_pending_cnt_system)
                .chain()
                .before(push_undo_before_setup_change),
        );
    app.update();
    for node in [0, 1] {
        app.world_mut()
            .resource_mut::<AnalysisSetup>()
            .add_constraint(0, vec![NodeId(node)], 1, 3, 0.0);
        app.update();
    }
    shortcut(&mut app, KeyCode::KeyZ);
    assert_eq!(
        app.world()
            .resource::<AnalysisSetup>()
            .boundary_conditions
            .len(),
        1
    );
    app
}

#[test]
fn replacing_mesh_starts_a_fresh_history_even_when_node_ids_overlap() {
    let mut app = edited_model();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("another.msh");
    hecmw::write_msh_geometry_file(&path, &FemMesh::demo_hex8()).unwrap();
    app.world_mut()
        .resource_mut::<MeshLoadRequest>()
        .request(path);
    app.update();
    assert_eq!(app.world().resource::<FemModelVersion>().value, 1);
    for key in [KeyCode::KeyZ, KeyCode::KeyY] {
        shortcut(&mut app, key);
        assert!(
            app.world()
                .resource::<AnalysisSetup>()
                .boundary_conditions
                .is_empty(),
            "a shortcut restored constraints from the previous model"
        );
    }

    // The first edit must still be undoable back to the newly loaded model.
    app.world_mut()
        .resource_mut::<AnalysisSetup>()
        .add_constraint(0, vec![NodeId(3)], 1, 3, 0.0);
    app.update();
    shortcut(&mut app, KeyCode::KeyZ);
    assert!(
        app.world()
            .resource::<AnalysisSetup>()
            .boundary_conditions
            .is_empty()
    );
    shortcut(&mut app, KeyCode::KeyY);
    let constraints = &app.world().resource::<AnalysisSetup>().boundary_conditions;
    assert_eq!(constraints.len(), 1);
    assert_eq!(constraints[0].nodes, [NodeId(3)]);
}

#[test]
fn project_cnt_is_part_of_the_new_history_baseline() {
    let mut app = edited_model();
    let dir = tempfile::tempdir().unwrap();
    let mesh = dir.path().join("project.msh");
    let cnt = dir.path().join("project.cnt");
    hecmw::write_msh_geometry_file(&mesh, &FemMesh::demo_hex8()).unwrap();
    std::fs::write(
        &cnt,
        "!SOLVER,METHOD=CG,PRECOND=1\n1234,2\n1e-8,1,0\n!END\n",
    )
    .unwrap();
    app.world_mut()
        .resource_mut::<MeshLoadRequest>()
        .request(mesh);
    app.world_mut()
        .resource_mut::<PendingCntLoad>()
        .request(cnt, 0, 0);
    app.update();
    let stack = app.world().resource::<UndoStack>();
    assert!(stack.undo.is_empty() && stack.redo.is_empty());
    assert_eq!(
        app.world()
            .resource::<AnalysisSetup>()
            .solver
            .max_iterations,
        Some(1234)
    );
    app.world_mut()
        .resource_mut::<AnalysisSetup>()
        .solver
        .max_iterations = Some(2000);
    app.update();
    shortcut(&mut app, KeyCode::KeyZ);
    assert_eq!(
        app.world()
            .resource::<AnalysisSetup>()
            .solver
            .max_iterations,
        Some(1234)
    );
}

#[test]
fn failed_mesh_load_preserves_undo_and_redo() {
    let mut app = edited_model();
    let dir = tempfile::tempdir().unwrap();
    app.world_mut()
        .resource_mut::<MeshLoadRequest>()
        .request(dir.path().join("missing.msh"));
    app.update();
    assert!(app.world().resource::<MeshLoadStatus>().error.is_some());
    assert_eq!(app.world().resource::<FemModelVersion>().value, 0);
    for (key, count) in [(KeyCode::KeyY, 2), (KeyCode::KeyZ, 1), (KeyCode::KeyZ, 0)] {
        shortcut(&mut app, key);
        assert_eq!(
            app.world()
                .resource::<AnalysisSetup>()
                .boundary_conditions
                .len(),
            count
        );
    }
}

#[test]
#[ignore = "Opt-in measurement of solver edits with large constraint target lists"]
fn large_constraint_history_baseline() {
    use std::time::Instant;
    let mut app = history_app();
    let ids: Vec<_> = if let Some(path) = std::env::var_os("BEVYISTR_HISTORY_MSH") {
        let mesh = hecmw::load_mesh_file(path).unwrap();
        println!("elements={}", mesh.elements.len());
        let ids = mesh.nodes.iter().map(|node| node.id).collect();
        app.insert_resource(FemModel {
            meshes: vec![mesh],
            ..default()
        });
        ids
    } else {
        let count = std::env::var("BEVYISTR_HISTORY_NODES")
            .map(|s| s.parse().unwrap())
            .unwrap_or(100_000);
        (0..count).map(NodeId).collect()
    };
    let nodes = ids.len();
    assert!(nodes > 0);
    for dof in 1..=3 {
        app.world_mut()
            .resource_mut::<AnalysisSetup>()
            .add_constraint(0, ids.clone(), dof, dof, 0.0);
    }
    app.update();
    let original = app
        .world()
        .resource::<AnalysisSetup>()
        .solver
        .max_iterations;
    let mut samples = Vec::new();
    for value in 1001..=1020 {
        let start = Instant::now();
        app.world_mut()
            .resource_mut::<AnalysisSetup>()
            .solver
            .max_iterations = Some(value);
        app.update();
        samples.push(start.elapsed().as_secs_f64() * 1e6);
    }
    samples.sort_by(f64::total_cmp);
    let stack = app.world().resource::<UndoStack>();
    assert_eq!(stack.undo.len(), 20);
    let bytes: usize = stack
        .undo
        .iter()
        .map(|delta| delta.constraint_bytes())
        .sum();
    assert_eq!(bytes, 0);
    println!(
        "undo edits=20 nodes={nodes} dofs=3 median_us={:.1} p95_us={:.1} history_node_bytes={bytes}",
        (samples[9] + samples[10]) / 2.0,
        samples[18]
    );
    for value in (1001..=1020).rev() {
        shortcut(&mut app, KeyCode::KeyZ);
        let setup = app.world().resource::<AnalysisSetup>();
        assert_eq!(
            setup.solver.max_iterations,
            if value == 1001 {
                original
            } else {
                Some(value - 1)
            }
        );
    }
    assert_eq!(
        app.world()
            .resource::<AnalysisSetup>()
            .solver
            .max_iterations,
        original
    );
    for value in 1001..=1020 {
        shortcut(&mut app, KeyCode::KeyY);
        assert_eq!(
            app.world()
                .resource::<AnalysisSetup>()
                .solver
                .max_iterations,
            Some(value)
        );
    }
    let setup = app.world().resource::<AnalysisSetup>();
    assert_eq!(setup.boundary_conditions.len(), 3);
    for bc in &setup.boundary_conditions {
        assert_eq!(bc.nodes, ids);
    }
}

#[test]
fn compound_edits_replay_every_setup_state_in_order() {
    use fem_core::{Amplitude, AmplitudeSource, MpcEquation, MpcTerm, SectionKind};
    let mut app = history_app();
    app.update();
    let mut expected = vec![app.world().resource::<AnalysisSetup>().clone()];
    let mut edit = |apply: fn(&mut AnalysisSetup)| {
        apply(&mut app.world_mut().resource_mut::<AnalysisSetup>());
        app.update();
        expected.push(app.world().resource::<AnalysisSetup>().clone());
    };
    edit(|s| {
        s.add_material("steel", Some(200000.), Some(0.3), None);
        s.add_section(0, "steel", None, SectionKind::Solid);
        for i in 0..4 {
            s.add_constraint(0, vec![NodeId(i), NodeId(i + 1)], 1, 3, i as f32);
        }
    });
    edit(|s| {
        s.add_load(0, &[NodeId(2), NodeId(5)], 2, 3.5);
        s.amplitudes.push(Amplitude {
            source: AmplitudeSource::Cnt,
            name: "ramp".into(),
            absolute: false,
            points: [(0., 0.), (1., 1.)].into(),
        });
        s.boundary_conditions[1].value = -1.;
        s.boundary_conditions[1].amplitude = Some("ramp".into());
        s.boundary_conditions[2].nodes.reverse();
    });
    edit(|s| {
        s.boundary_conditions.remove(1);
        s.solver.max_iterations = Some(200);
        s.output.write_res.frequency = 4;
        s.frontistr_control.binary_result = Some(false);
        s.mpc_equations.push(MpcEquation {
            name: "pair".into(),
            group: None,
            constant: 0.,
            terms: vec![
                MpcTerm::new(0, NodeId(1), 1, 1.),
                MpcTerm::new(0, NodeId(2), 1, -1.),
            ],
        });
    });
    edit(|s| {
        s.boundary_conditions.swap(0, 2);
        s.nodal_loads.clear();
        s.materials[0].density = Some(7.85);
    });
    assert_eq!(
        app.world().resource::<UndoStack>().undo.len(),
        expected.len() - 1
    );
    for _ in 0..3 {
        for (key, index) in (0..expected.len() - 1)
            .rev()
            .map(|i| (KeyCode::KeyZ, i))
            .chain((1..expected.len()).map(|i| (KeyCode::KeyY, i)))
        {
            shortcut(&mut app, key);
            assert_eq!(app.world().resource::<AnalysisSetup>(), &expected[index]);
            assert_eq!(
                app.world().resource::<UndoStack>().previous.as_ref(),
                Some(&expected[index])
            );
        }
    }
}

#[test]
fn replay_does_not_swallow_next_frame_edit_and_noop_preserves_redo() {
    let mut app = history_app();
    app.update();
    app.world_mut()
        .resource_mut::<AnalysisSetup>()
        .add_load(0, &[NodeId(3)], 1, 1.);
    app.update();
    shortcut(&mut app, KeyCode::KeyZ);
    app.world_mut()
        .resource_mut::<AnalysisSetup>()
        .nodal_loads
        .clear();
    app.update();
    shortcut(&mut app, KeyCode::KeyY);
    assert_eq!(app.world().resource::<AnalysisSetup>().nodal_loads.len(), 1);
    let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
    keys.press(KeyCode::ControlLeft);
    keys.press(KeyCode::KeyZ);
    app.update();
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .reset_all();
    app.world_mut()
        .resource_mut::<AnalysisSetup>()
        .solver
        .max_iterations = Some(2345);
    app.update();
    let history = app.world().resource::<UndoStack>();
    assert!(history.redo.is_empty());
    assert_eq!(history.undo.len(), 1);
    shortcut(&mut app, KeyCode::KeyZ);
    assert_eq!(
        app.world().resource::<AnalysisSetup>(),
        &AnalysisSetup::default()
    );
}

#[test]
fn prescribed_values_reuse_nodes_and_keep_last_twenty_edits() {
    let mut app = history_app();
    app.world_mut()
        .resource_mut::<AnalysisSetup>()
        .add_constraint(0, (0..10000).map(NodeId).collect(), 1, 3, 0.);
    app.update();
    for i in 1..=25 {
        app.world_mut()
            .resource_mut::<AnalysisSetup>()
            .boundary_conditions[0]
            .value = i as f32;
        app.update();
    }
    let stack = app.world().resource::<UndoStack>();
    assert_eq!(stack.undo.len(), 20);
    assert!(stack.undo.iter().all(|edit| edit.constraint_bytes() == 0));
    for i in (5..25).rev() {
        shortcut(&mut app, KeyCode::KeyZ);
        assert_eq!(
            app.world().resource::<AnalysisSetup>().boundary_conditions[0].value,
            i as f32
        );
    }
    shortcut(&mut app, KeyCode::KeyZ);
    assert_eq!(
        app.world().resource::<AnalysisSetup>().boundary_conditions[0].value,
        5.
    );
    for i in 6..=25 {
        shortcut(&mut app, KeyCode::KeyY);
        assert_eq!(
            app.world().resource::<AnalysisSetup>().boundary_conditions[0].value,
            i as f32
        );
    }
}
