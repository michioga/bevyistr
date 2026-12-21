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
    const NODES: u32 = 100_000;
    for dof in 1..=3 {
        app.world_mut()
            .resource_mut::<AnalysisSetup>()
            .add_constraint(0, (0..NODES).map(NodeId).collect(), dof, dof, 0.0);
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
        .flat_map(|s| &s.boundary_conditions)
        .map(|bc| bc.nodes.capacity() * size_of::<NodeId>())
        .sum();
    println!(
        "undo edits=20 nodes={NODES} dofs=3 median_us={:.1} p95_us={:.1} history_node_bytes={bytes}",
        (samples[9] + samples[10]) / 2.0,
        samples[18]
    );
    for _ in 0..20 {
        shortcut(&mut app, KeyCode::KeyZ);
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
}
