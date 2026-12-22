use super::*;
use std::sync::mpsc;

#[test]
fn series_dialog_labels_select_the_requested_range_or_cancel() {
    use rfd::{MessageButtons, MessageDialogResult};

    let dir = tempfile::tempdir().unwrap();
    for (first, selected) in [
        ("job.res.0.2", "job.res.0.4000"),
        ("job.0002.vtu", "job.4000.vtu"),
        ("job.0002.pvtu", "job.4000.pvtu"),
    ] {
        let path = dir.path().join(selected);
        std::fs::write(&path, "").unwrap();
        assert!(select_result_frames(&path, |_, _| panic!("single frame")).is_some_and(
            |selection| selection == FrameSelection::All
        ));
        std::fs::write(dir.path().join(first), "").unwrap();
        for (clicked, expected) in [
            (Some(0usize), Some(FrameSelection::Selected)),
            (Some(1), Some(FrameSelection::All)),
            (Some(2), None),
            (None, None),
        ] {
            let choice = select_result_frames(&path, |description, buttons| {
                assert!(description.contains("step 4000"));
                let MessageButtons::YesNoCancelCustom(single, all, cancel) = buttons else {
                    panic!("expected explicit frame choices")
                };
                let labels = [single, all, cancel];
                assert_eq!(labels, ["Selected frame only", "Load all 2 frames", "Cancel"]);
                match clicked {
                    Some(index) => MessageDialogResult::Custom(labels[index].clone()),
                    None => MessageDialogResult::Cancel,
                }
            });
            assert!(choice == expected);
        }
    }
}

fn queued_state(
    path: &str,
    receiver: mpsc::Receiver<crate::result_loading::Loaded>,
) -> (ResultOpenState, ResultRequests) {
    let mut requests = ResultRequests::default();
    let mut state = ResultOpenState::default();
    state.begin(
        path.into(),
        ResultLoadTask::from_receiver(receiver),
        None,
        &mut requests,
    );
    (state, requests)
}
#[test]
fn opening_is_transactional_and_model_page_preserves_pre_geometry() {
    for piece_count in [1, 2] {
        check_transactional_open(piece_count);
    }
}

fn check_transactional_open(piece_count: usize) {
    let mut app = App::new();
    let pre = FemModel::demo_hex8();
    let mut result_mesh = fem_core::FemMesh::demo_hex8();
    result_mesh.nodes[0].position.x = 10.;
    let (tx, rx) = mpsc::channel();
    let mut scene = crate::result_loading::LoadedScene {
        source: ResultSource::fixture("job.0005.pvtu"),
        model: FemModel::single_mesh("Result", result_mesh),
        steps: vec![vec![fem_core::StepResult {
            step: 5,
            frequency_hz: None,
            eigenvalue: None,
            time: 1.,
            fields: vec![fem_core::ResultField::NodeScalar {
                name: "NodalMISES".into(),
                values: vec![1.; 8],
                min: 1.,
                max: 1.,
            }],
        }]],
    };
    if piece_count == 2 {
        scene
            .model
            .add_mesh("Second piece", fem_core::FemMesh::demo_hex8());
        scene.steps.push(scene.steps[0].clone());
    }
    tx.send(Ok(scene)).unwrap();
    let (opening, requests) = queued_state("job.0005.pvtu", rx);
    app.insert_resource(pre.clone())
        .insert_resource(opening)
        .insert_resource(requests)
        .init_resource::<ResultLoadError>()
        .init_resource::<ResultGeometry>()
        .init_resource::<FemResultSet>()
        .init_resource::<visualization::VisualizationSettings>()
        .init_resource::<PlaybackState>()
        .init_resource::<crate::project_io::CameraFitRequest>()
        .insert_resource(SidebarPage::Model)
        .add_systems(Update, (poll_result_open, sync_result_page).chain());
    app.update();
    assert_eq!(
        app.world().resource::<FemResultSet>().by_mesh.len(),
        piece_count
    );
    assert_eq!(
        app.world()
            .resource::<ResultGeometry>()
            .model
            .as_ref()
            .unwrap()
            .meshes
            .len(),
        piece_count
    );
    assert_eq!(
        app.world()
            .resource::<ResultOpenState>()
            .status
            .contains("not welded"),
        piece_count > 1
    );
    assert_eq!(
        app.world().resource::<FemModel>().meshes[0].nodes,
        pre.meshes[0].nodes
    );
    assert_eq!(*app.world().resource::<SidebarPage>(), SidebarPage::Results);
    assert!(app.world().resource::<ResultGeometry>().visible);
    *app.world_mut().resource_mut::<SidebarPage>() = SidebarPage::Model;
    app.update();
    assert!(!app.world().resource::<ResultGeometry>().visible);
    assert_eq!(
        app.world().resource::<FemModel>().meshes[0].nodes,
        pre.meshes[0].nodes
    );
    let (tx, rx) = mpsc::channel();
    tx.send(Err("invalid data".into())).unwrap();
    app.world_mut().resource_mut::<ResultOpenState>().pending =
        Some(ResultLoadTask::from_receiver(rx));
    app.update();
    assert_eq!(app.world().resource::<FemResultSet>().by_mesh[0][0].step, 5);
    assert_eq!(*app.world().resource::<SidebarPage>(), SidebarPage::Model);
    let opening = app.world().resource::<ResultOpenState>();
    assert!(opening.displayed.as_ref().unwrap().label(0).unwrap().contains("job.0005.pvtu"));
}
#[test]
fn failed_or_empty_readers_keep_display_and_finish_the_loading_status() {
    for outcome in ["empty", "error", "disconnected"] {
        let pre = FemModel::demo_hex8();
        let old_fields = vec![fem_core::ResultField::NodeScalar {
            name: "Old".into(),
            values: vec![99.0; 8],
            min: 99.0,
            max: 99.0,
        }];
        let old_contour = visualization::ContourSettings {
            mesh_index: 0,
            step_index: 0,
            field_name: "Old".into(),
            show_deformation: false,
            displacement_field: "Displacement".into(),
            deformation_scale: 3.0,
        };
        let (tx, rx) = mpsc::channel();
        let mut app = App::new();
        let (opening, requests) = queued_state("new.0010.vtu", rx);
        app.insert_resource(pre.clone())
            .insert_resource(opening)
            .insert_resource(requests)
            .init_resource::<ResultLoadError>()
            .insert_resource(ResultGeometry {
                model: Some(pre.clone()),
                visible: false,
            })
            .insert_resource(FemResultSet {
                by_mesh: vec![vec![fem_core::StepResult {
                    step: 99,
                    fields: old_fields.clone(),
                    ..default()
                }]],
                active: None,
            })
            .insert_resource(visualization::VisualizationSettings {
                contour: Some(old_contour.clone()),
                ..default()
            })
            .insert_resource(PlaybackState {
                playing: false,
                elapsed: 0.25,
                ..default()
            })
            .insert_resource(crate::project_io::CameraFitRequest { revision: 9 })
            .insert_resource(SidebarPage::Model)
            .add_systems(Update, poll_result_open);
        let slider = app
            .world_mut()
            .spawn((
                SliderTrack,
                SliderState {
                    id: SliderId::ResultStep,
                    min: 0.0,
                    max: 20.0,
                    value: 7.0,
                    dragging: false,
                },
            ))
            .id();
        app.update(); // waiting keeps the existing display
        assert!(
            app.world()
                .resource::<ResultOpenState>()
                .status
                .starts_with("Loading")
        );
        match outcome {
            "empty" => {
                let mut model = FemModel::demo_hex8();
                model.meshes[0].nodes[0].position.x = 100.0;
                tx.send(Ok(crate::result_loading::LoadedScene {
                    source: ResultSource::fixture("new.0010.vtu"),
                    model,
                    steps: vec![vec![]],
                }))
                .unwrap();
            }
            "error" => {
                tx.send(Err("bad file".into())).unwrap();
            }
            _ => drop(tx),
        }
        app.update();
        let state = app.world().resource::<ResultOpenState>();
        assert!(state.pending.is_none());
        assert!(state.status.contains("previous display retained"));
        assert!(!state.status.starts_with("Loading"));
        assert!(app.world().resource::<ResultLoadError>().0.is_some());
        let results = app.world().resource::<FemResultSet>();
        assert_eq!(results.by_mesh[0][0].step, 99);
        assert_eq!(results.by_mesh[0][0].fields, old_fields);
        assert_eq!(
            app.world()
                .resource::<visualization::VisualizationSettings>()
                .contour,
            Some(old_contour)
        );
        assert_eq!(
            app.world().resource::<FemModel>().meshes[0].nodes,
            pre.meshes[0].nodes
        );
        let geometry = app.world().resource::<ResultGeometry>();
        assert_eq!(
            geometry.model.as_ref().unwrap().meshes[0].nodes,
            pre.meshes[0].nodes
        );
        assert!(!geometry.visible);
        assert_eq!(*app.world().resource::<SidebarPage>(), SidebarPage::Model);
        assert_eq!(
            app.world()
                .resource::<crate::project_io::CameraFitRequest>()
                .revision,
            9
        );
        assert_eq!(app.world().get::<SliderState>(slider).unwrap().value, 7.0);
        assert_eq!(app.world().get::<SliderState>(slider).unwrap().max, 20.0);
        assert!(!app.world().resource::<PlaybackState>().playing);
        assert_eq!(app.world().resource::<PlaybackState>().elapsed, 0.25);
    }
}

#[test]
fn finds_res_mesh_in_project_ancestor() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("job.msh"), "").unwrap();
    let res = dir.path().join("fstrRES/STEP1/job.res.0.1");
    assert_eq!(candidate_mesh(&res), Some(dir.path().join("job.msh")));
    assert!(candidate_mesh(&dir.path().join("unknown.res.0.1")).is_none());
}

#[test]
fn mesh_dialog_prefers_the_suggested_file_and_can_browse_or_cancel() {
    use rfd::{MessageButtons, MessageDialogResult};

    let dir = tempfile::tempdir().unwrap();
    let res = dir.path().join("job.res.0.7");
    let suggested = dir.path().join("job.msh");
    let other = dir.path().join("other.msh");
    std::fs::write(&suggested, "").unwrap();
    let mut model = FemModel::demo_hex8();
    model.meshes[0].nodes[0].position.x += 2.0;

    let selected = select_mesh(
        &res,
        Some(&model),
        |description, buttons| {
            assert!(description.contains("job.res.0.7"));
            assert!(description.contains(&suggested.display().to_string()));
            let MessageButtons::YesNoCancelCustom(use_mesh, browse, cancel) = buttons else {
                panic!("expected explicit mesh choices")
            };
            assert_eq!(use_mesh, "Use suggested mesh");
            assert_eq!(browse, "Choose another mesh...");
            assert_eq!(cancel, "Cancel");
            MessageDialogResult::Custom(use_mesh)
        },
        || panic!("the proposed file was accepted"),
    );
    assert!(matches!(selected, Some(MeshInput::File(path)) if path == suggested));

    let browse = |_: String, _: MessageButtons| {
        MessageDialogResult::Custom("Choose another mesh...".into())
    };
    let selected = select_mesh(&res, None, browse, || Some(other.clone()));
    assert!(matches!(selected, Some(MeshInput::File(path)) if path == other));
    assert!(select_mesh(&res, None, browse, || None).is_none());

    for cancel in [MessageDialogResult::Custom("Cancel".into()), MessageDialogResult::Cancel] {
        let selected = select_mesh(&res, Some(&model), |_, _| cancel, || panic!("cancelled"));
        assert!(selected.is_none());
    }
}

#[test]
fn mesh_dialog_identifies_the_current_mesh_and_skips_ineligible_models() {
    use rfd::{MessageButtons, MessageDialogResult};

    let dir = tempfile::tempdir().unwrap();
    let res = dir.path().join("orphan.res.0.5");
    let mut model = FemModel::demo_hex8();
    let pick_directly = |model: Option<&FemModel>| {
        let path = dir.path().join("manual.msh");
        let selected = select_mesh(&res, model, |_, _| panic!("no proposal"), || Some(path.clone()));
        assert!(matches!(selected, Some(MeshInput::File(file)) if file == path));
    };
    pick_directly(None);
    pick_directly(Some(&model));

    model.parts[0].name = "Bracket".into();
    model.meshes[0].nodes[0].position.x += 2.0;
    let selected = select_mesh(
        &res,
        Some(&model),
        |description, buttons| {
            assert!(description.contains("Bracket (Nodes 8, Elements 1)"));
            let MessageButtons::YesNoCancelCustom(use_mesh, browse, _) = buttons else {
                panic!("expected current mesh choice")
            };
            assert_eq!(use_mesh, "Use current mesh");
            assert_eq!(browse, "Choose another mesh...");
            MessageDialogResult::Custom(use_mesh)
        },
        || panic!("the current mesh was accepted"),
    );
    assert!(matches!(selected, Some(MeshInput::Snapshot(mesh, label))
        if mesh.nodes == model.meshes[0].nodes && label == "Mesh: current (Bracket)"));

    model.add_mesh("Second", fem_core::FemMesh::demo_hex8());
    pick_directly(Some(&model));
}

#[test]
fn full_res_button_expands_step_zero_preview_and_enables_playback() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("cavityflow.res.0.0");
    let mesh = fem_core::FemMesh::demo_hex8();
    let frame_data = "*fstrresult\n8 0\n2 0\n1 1\nNodalMISES\nPRESSURE\n";
    for step in (0..=10000).step_by(100) {
        let mut data = frame_data.to_owned();
        for node in &mesh.nodes {
            data.push_str(&format!("{} 0 {step}\n", node.id.0));
        }
        std::fs::write(directory.path().join(format!("cavityflow.res.0.{step}")), data).unwrap();
    }

    let mesh_path = directory.path().join("custom.msh");
    hecmw::write_msh_file(&mesh_path, &FemModel::single_mesh("part", mesh), 0).unwrap();
    let input = ResultInput::WithMesh {
        path: path.clone(),
        mesh: MeshInput::File(mesh_path),
        frames: FrameSelection::Selected,
    };
    check_preview_expands(path, input, 1, 0);
}

#[test]
fn full_series_button_expands_vtu_and_multipart_pvtu_previews() {
    let directory = tempfile::tempdir().unwrap();
    let piece = concat!(
        r#"<VTKFile><UnstructuredGrid><Piece NumberOfPoints="4" NumberOfCells="1">"#,
        r#"<Points><DataArray NumberOfComponents="3">0 0 0 1 0 0 0 1 0 0 0 1</DataArray></Points>"#,
        r#"<Cells><DataArray Name="connectivity">0 1 2 3</DataArray><DataArray Name="offsets">4</DataArray><DataArray Name="types">10</DataArray></Cells>"#,
        r#"<PointData><DataArray Name="NodalMISES">0 0 0 0</DataArray><DataArray Name="PRESSURE">1 2 3 4</DataArray></PointData>"#,
        r#"</Piece></UnstructuredGrid></VTKFile>"#
    );
    for name in ["a.vtu", "b.vtu"] {
        std::fs::write(directory.path().join(name), piece).unwrap();
    }
    let wrapper = r#"<VTKFile><PUnstructuredGrid><Piece Source="a.vtu"/><Piece Source="b.vtu"/></PUnstructuredGrid></VTKFile>"#;
    for (extension, data, pieces) in [("vtu", piece, 1), ("pvtu", wrapper, 2)] {
        for step in (0..=10000).step_by(100) {
            std::fs::write(
                directory
                    .path()
                    .join(format!("cavity.{step:04}.{extension}")),
                data,
            )
            .unwrap();
        }
        let path = directory.path().join(format!("cavity.4000.{extension}"));
        let input = ResultInput::Vtk {
            path: path.clone(),
            frames: FrameSelection::Selected,
        };
        check_preview_expands(path, input, pieces, 40);
    }
}

fn check_preview_expands(path: PathBuf, input: ResultInput, pieces: usize, index: usize) {
    use crate::playback_controls::{self, Action};
    use crate::result_load_panel::{self, CancelResultLoad, ResultLoadPanel};
    use bevy::ecs::system::RunSystemOnce;
    use bevy::{asset::AssetPlugin, scene::ScenePlugin, ui::InteractionDisabled};

    let mut app = App::new();
    app.add_plugins((
        TaskPoolPlugin::default(),
        AssetPlugin::default(),
        ScenePlugin,
        bevy::ui_widgets::ButtonPlugin,
    ))
    .init_resource::<ResultOpenState>()
    .init_resource::<crate::solve_results_ui::SolveResultsState>()
    .init_resource::<ResultRequests>()
    .init_resource::<ResultLoadError>()
    .init_resource::<ResultGeometry>()
    .init_resource::<FemResultSet>()
    .init_resource::<visualization::VisualizationSettings>()
    .init_resource::<PlaybackState>()
    .init_resource::<crate::project_io::CameraFitRequest>()
    .insert_resource(SidebarPage::Results)
    .add_systems(Startup, |mut commands: Commands| {
        commands.spawn(Node::default()).with_children(|panel| {
            spawn(panel);
            playback_controls::spawn(panel);
            result_load_panel::spawn(panel);
        });
    })
    .add_systems(
        Update,
        (
            result_load_panel::cancel,
            poll_result_open,
            result_load_panel::sync,
            sync_load_full_series,
            crate::results_ui::apply_slider_to_results,
            sync_result_source,
            crate::results_ui::update_result_stats_text,
            playback_controls::sync,
        )
            .chain(),
    );
    app.world_mut().spawn((
        SliderTrack,
        SliderState {
            id: SliderId::ResultStep,
            min: 0.,
            max: 0.,
            value: 0.,
            dragging: false,
        },
    ));
    app.update();
    let world = app.world_mut();
    let button = world
        .query_filtered::<Entity, With<LoadFullSeriesButton>>()
        .single(world)
        .unwrap();
    let open = world
        .query_filtered::<Entity, With<OpenResultButton>>()
        .single(world)
        .unwrap();
    let stats = world
        .query_filtered::<Entity, With<ResultStatsText>>()
        .single(world)
        .unwrap();
    assert_eq!(world.get::<Text>(stats).unwrap().0, "Result: none loaded");
    let source = world.query_filtered::<Entity, With<ResultSourceText>>().single(world).unwrap();
    assert_eq!(world.get::<Text>(source).unwrap().0, OPEN_HINT);

    crate::widget_test_input::click(app.world_mut(), open);
    assert!(app.world().entity(open).contains::<OpenResultRequested>());
    app.world_mut()
        .entity_mut(open)
        .remove::<OpenResultRequested>();
    assert_eq!(
        app.world().get::<Node>(button).unwrap().display,
        Display::None
    );

    let preview_name = path.file_name().unwrap().to_string_lossy().into_owned();
    let expected = if is_vtk_result(&path) {
        let prefix = path.extension().unwrap().to_string_lossy().to_uppercase();
        format!("{prefix}: {preview_name}\nMesh: included in result")
    } else {
        format!("RES: {preview_name}\nMSH: custom.msh")
    };
    let preview = ResultLoadTask::spawn(input).unwrap();
    app.world_mut()
        .resource_scope(|world, mut requests: Mut<ResultRequests>| {
            world.resource_mut::<ResultOpenState>().begin(
                path,
                preview,
                Some(FrameSelection::Selected),
                &mut requests,
            );
        });
    crate::widget_test_input::click(app.world_mut(), open);
    assert!(!app.world().entity(open).contains::<OpenResultRequested>());
    finish_reading(&mut app);
    assert_eq!(app.world().get::<Text>(source).unwrap().0, expected);
    let summary = &app.world().get::<Text>(stats).unwrap().0;
    assert!(summary.contains("Frame 1/1"));
    assert!(summary.contains("Selected frame only."));
    assert_eq!(
        app.world().get::<Node>(button).unwrap().display,
        Display::Flex
    );
    let play = {
        let world = app.world_mut();
        let mut buttons = world.query::<(Entity, &Action)>();
        buttons
            .iter(world)
            .find(|(_, action)| **action == Action::PlayPause)
            .unwrap()
            .0
    };
    assert!(app.world().get::<InteractionDisabled>(play).is_some());

    app.world_mut()
        .resource_mut::<visualization::VisualizationSettings>()
        .contour
        .as_mut()
        .unwrap()
        .field_name = "PRESSURE".into();
    let fit = app
        .world()
        .resource::<crate::project_io::CameraFitRequest>()
        .revision;
    crate::widget_test_input::click(app.world_mut(), button);
    assert!(app.world().resource::<ResultOpenState>().pending.is_some());

    // Present the pending request before polling so even a fully queued reply
    // races deterministically with the user's cancellation.
    let world = app.world_mut();
    world.run_system_once(result_load_panel::sync).unwrap();
    let panel = world.query_filtered::<Entity, With<ResultLoadPanel>>().single(world).unwrap();
    let cancel = world.query_filtered::<Entity, With<CancelResultLoad>>().single(world).unwrap();
    assert_eq!(world.get::<Node>(panel).unwrap().display, Display::Flex);
    *world.get_mut::<ButtonInteraction>(cancel).unwrap() = ButtonInteraction::Pressed;
    app.update();
    let world = app.world_mut();
    let state = world.resource::<ResultOpenState>();
    assert!(state.pending.is_none());
    assert!(state.status.contains("cancelled"));
    assert!(state.status.contains(&preview_name));
    assert_eq!(world.get::<Text>(source).unwrap().0, expected);
    assert!(world.resource::<ResultLoadError>().0.is_none());
    assert_eq!(world.get::<Node>(panel).unwrap().display, Display::None);
    assert_eq!(world.get::<Node>(button).unwrap().display, Display::Flex);
    let results = world.resource::<FemResultSet>();
    assert!(results.by_mesh.iter().all(|frames| frames.len() == 1));
    assert_eq!(results.active.as_ref().unwrap().step_index, 0);
    assert_eq!(world.resource::<crate::project_io::CameraFitRequest>().revision, fit);
    *world.get_mut::<ButtonInteraction>(cancel).unwrap() = ButtonInteraction::None;
    crate::widget_test_input::click(world, button);
    finish_reading(&mut app);
    assert_eq!(app.world().get::<Text>(source).unwrap().0, expected);
    assert_eq!(
        app.world().get::<Node>(button).unwrap().display,
        Display::None
    );
    assert!(app.world().get::<InteractionDisabled>(play).is_none());
    let results = app.world().resource::<FemResultSet>();
    assert_eq!(results.by_mesh.len(), pieces);
    assert!(results.by_mesh.iter().all(|frames| frames.len() == 101));
    assert_eq!(results.active.as_ref().unwrap().step_index, index);
    let summary = &app.world().get::<Text>(stats).unwrap().0;
    assert!(summary.contains(&format!("Frame {}/101", index + 1)));
    assert!(!summary.contains("Selected frame only."));
    assert_eq!(results.active.as_ref().unwrap().field_name, "PRESSURE");
    assert_eq!(
        app.world()
            .resource::<crate::project_io::CameraFitRequest>()
            .revision,
        fit
    );
    let world = app.world_mut();
    let mut sliders = world.query_filtered::<&mut SliderState, With<SliderTrack>>();
    sliders.single_mut(world).unwrap().value = 1.0;
    app.update();
    let next = expected.replace("4000.", "0100.").replace(".0.0\n", ".0.100\n");
    assert_eq!(app.world().get::<Text>(source).unwrap().0, next);
    assert!(!app.world().get::<Text>(stats).unwrap().0.contains(&preview_name));
    crate::widget_test_input::click(app.world_mut(), play);
    assert!(app.world().resource::<PlaybackState>().playing);
}

fn finish_reading(app: &mut App) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while app.world().resource::<ResultOpenState>().pending.is_some() {
        app.update();
        assert!(std::time::Instant::now() < deadline, "Result reader timed out");
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    assert!(app.world().resource::<ResultLoadError>().0.is_none());
}
