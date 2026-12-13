//! Automatic, asynchronous Solve -> Results handoff. A completed run starts
//! loading in the background; the Solve button remains available to reopen.
use crate::{ButtonInteraction, InteractionButton};
use crate::{
    layout::{ChildSceneExt, SidebarPage},
    run_results::RunFrameProgress,
    result_requests::{ResultRequestId, ResultRequests},
    results_ui::PlaybackState,
    slider::{SliderId, SliderState, SliderTrack},
    solver_runner::FrontistrRunState,
};
use crate::ui_font::{ButtonIcon, button_icon_scene, button_text_scene};
use bevy::prelude::*;
use fem_core::{FemModel, FemModelVersion, FemResultSet, NodeId, StepResult};
use std::sync::{
    Arc, Mutex,
    mpsc::{self, Receiver, TryRecvError},
};
use visualization::{ContourSettings, VisualizationSettings};

type Loaded = Result<Vec<Vec<StepResult>>, String>;
struct Pending {
    request: ResultRequestId,
    run_id: u64,
    version: u64,
    receiver: Mutex<Receiver<Loaded>>,
    progress: Arc<Mutex<Option<RunFrameProgress>>>,
}
#[derive(Resource, Default)]
pub(crate) struct SolveResultsState {
    pending: Option<Pending>,
    pub(crate) status: String,
    last_run: Option<u64>,
}

#[cfg(test)]
impl SolveResultsState {
    pub(crate) fn pending_for_test(
        run_id: u64, version: u64, request: ResultRequestId, receiver: Receiver<Loaded>,
    ) -> Self {
        Self {
            pending: Some(Pending {
                request,
                run_id,
                version,
                receiver: Mutex::new(receiver),
                progress: default(),
            }),
            status: "Loading this run's results...".into(),
            last_run: Some(run_id),
        }
    }
}
#[derive(Component, FromTemplate)]
pub(crate) struct OpenRunResultsButton;
#[derive(Component)]
pub(crate) struct RunResultsText;

pub(crate) fn spawn_results_handoff(panel: &mut ChildSpawnerCommands) {
    let parent = panel.target_entity();
    panel
        .commands()
        .spawn_scene(bsn! {
            InteractionButton
            OpenRunResultsButton
            Node {
                height: px(28.0),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                border: UiRect::all(px(1.0)),
                border_radius: BorderRadius::all(px(4.0)),
            }
            BackgroundColor(Color::srgb(0.10, 0.12, 0.14))
            BorderColor::all(Color::srgb(0.2, 0.5, 0.4))
            Children [
                @button_icon_scene(ButtonIcon::Open, 11.0, Color::WHITE)
                --
                @button_text_scene("Open analysis results again", 11.0, Color::WHITE)
            ]
        })
        .insert(ChildOf(parent));
    panel
        .commands()
        .spawn_scene(bsn! {
            Text::new("Results open automatically after a successful analysis; this reopens them.")
            TextFont { font_size: FontSize::Px(9.5) }
            TextColor(Color::srgb(0.65, 0.75, 0.70))
        })
        .insert((ChildOf(parent), RunResultsText));
}

#[derive(Component, FromTemplate)]
pub(crate) struct RunLoadPanel;
#[derive(Component, FromTemplate)]
pub(crate) struct RunLoadText;
#[derive(Component, FromTemplate)]
pub(crate) struct CancelRunLoad;

pub(crate) fn spawn_run_load_panel(parent: &mut ChildSpawnerCommands) {
    parent.spawn_scene(bsn! {
        RunLoadPanel
        Node {
            display: Display::None,
            flex_shrink: 0.0,
            flex_direction: FlexDirection::Column,
            padding: UiRect::axes(px(12.0), px(8.0)),
            row_gap: px(6.0),
        }
        BackgroundColor(Color::srgb(0.07, 0.13, 0.16))
        Children [
            RunLoadText
            Text::new("")
            TextFont { font_size: FontSize::Px(11.0) }
            TextColor(Color::srgb(0.80, 0.92, 0.97))
            --
            InteractionButton
            CancelRunLoad
            Node {
                height: px(26.0),
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                border: UiRect::all(px(1.0)),
                border_radius: BorderRadius::all(px(4.0)),
            }
            BackgroundColor(Color::srgb(0.10, 0.12, 0.14))
            BorderColor::all(Color::srgb(0.34, 0.40, 0.44))
            Children [
                @button_text_scene("Cancel Result Load", 11.0, Color::WHITE)
            ]
        ]
    });
}

fn progress_label(progress: Option<RunFrameProgress>) -> String {
    let Some(RunFrameProgress { completed, total, reading_step }) = progress else {
        return "Preparing analysis results...".into();
    };
    let phase = match reading_step {
        Some(step) => format!("Reading step {step}"),
        None => "Checking result files...".into(),
    };
    let percent = completed * 100 / total;
    format!("Analysis results: {completed} / {total} frames ({percent}%)\n{phase}")
}

#[test]
fn progress_distinguishes_frame_count_from_step_number_and_final_check() {
    let mut frame = RunFrameProgress { completed: 1, total: 2, reading_step: Some(10) };
    let reading = progress_label(Some(frame));
    assert!(reading.contains("1 / 2 frames (50%)"));
    assert!(reading.contains("Reading step 10"));
    frame.completed = 2;
    frame.reading_step = None;
    let checking = progress_label(Some(frame));
    assert!(checking.contains("2 / 2 frames (100%)"));
    assert!(checking.contains("Checking result files"));
}

pub(crate) fn sync_run_load_panel(
    state: Res<SolveResultsState>,
    mut panels: Query<&mut Node, With<RunLoadPanel>>,
    mut labels: Query<&mut Text, With<RunLoadText>>,
    mut buttons: Query<(&ButtonInteraction, &mut BackgroundColor), With<CancelRunLoad>>,
) {
    let display = if state.pending.is_some() { Display::Flex } else { Display::None };
    for mut node in &mut panels {
        if node.display != display {
            node.display = display;
        }
    }
    let Some(pending) = &state.pending else { return };
    let progress = *pending.progress.lock().unwrap();
    for mut text in &mut labels {
        text.set_if_neq(Text::new(progress_label(progress)));
    }
    for (interaction, mut background) in &mut buttons {
        background.set_if_neq(BackgroundColor(if *interaction == ButtonInteraction::Hovered {
            Color::srgb(0.18, 0.26, 0.30)
        } else {
            Color::srgb(0.10, 0.12, 0.14)
        }));
    }
}

fn queue_results_load(
    source: &crate::run_results::RunResultSource,
    model: &FemModel,
    version: u64,
    state: &mut SolveResultsState,
    requests: &mut ResultRequests,
) {
    let offsets = hecmw::assembly_id_offsets(model);
    let parts: Vec<Vec<NodeId>> = model
        .meshes
        .iter()
        .enumerate()
        .map(|(mi, mesh)| {
            mesh.nodes
                .iter()
                .map(|node| hecmw::remap_node(&offsets, mi, node.id))
                .collect()
        })
        .collect();
    let source = source.clone();
    let elements: Vec<Vec<fem_core::ElementId>> = model.meshes.iter().enumerate()
        .map(|(mi,mesh)|mesh.elements.iter().map(|e|hecmw::remap_element(&offsets,mi,e.id)).collect()).collect();
    let used_nodes: Vec<std::collections::HashSet<NodeId>> = model.meshes.iter().enumerate()
        .map(|(mi, mesh)| mesh.elements.iter().flat_map(|element| &element.nodes)
            .map(|&id| hecmw::remap_node(&offsets, mi, id)).collect())
        .collect();
    let run_id = source.id;
    let (tx, rx) = mpsc::channel();
    // Only the pending request owns the progress slot. Dropping it also stops
    // superseded workers at the next frame boundary, without joining on Update.
    let progress = Arc::new(Mutex::new(None));
    let worker_progress = Arc::downgrade(&progress);
    state.pending = Some(Pending {
        progress,
        request: requests.begin(),
        run_id,
        version,
        receiver: Mutex::new(rx),
    });
    state.status = "Loading this run's results...".into();
    std::thread::spawn(move || {
        let loaded = source.load_with_mesh_ids(&parts, &elements, Some(&used_nodes), |frame| {
            let slot = worker_progress.upgrade().ok_or("Result loading cancelled")?;
            *slot.lock().unwrap() = Some(frame);
            Ok(())
        });
        let _ = tx.send(loaded);
    });
}

pub(crate) fn open_run_results_system(
    run: Res<FrontistrRunState>,
    model: Option<Res<FemModel>>,
    version: Res<FemModelVersion>,
    mut state: ResMut<SolveResultsState>,
    mut requests: ResMut<ResultRequests>,
    mut buttons: Query<(Ref<ButtonInteraction>, &mut BackgroundColor), With<OpenRunResultsButton>>,
    mut labels: Query<&mut Text, With<RunResultsText>>,
    cancel: Query<&ButtonInteraction, (With<CancelRunLoad>, Changed<ButtonInteraction>)>,
) {
    // Cancel the displayed request before polling a ready reply or queuing a new run.
    if state.pending.is_some() && cancel.iter().any(|i| *i == ButtonInteraction::Pressed) {
        state.pending = None;
        state.status = "Result loading cancelled. Use the button above to retry.".into();
    }
    let source = run.completed_results();
    let id = source.map(|s| s.id);
    let new_run = state.last_run != id;
    if new_run {
        state.pending = None;
        state.status.clear();
        state.last_run = id;
    }
    let compatible = source.is_some_and(|s| s.model_version == version.value);
    if new_run {
        if let (Some(source), Some(model)) = (source, model.as_deref()) {
            if compatible {
                queue_results_load(source, model, version.value, &mut state, &mut requests);
            }
        }
    }
    let enabled = compatible && model.is_some() && state.pending.is_none();
    for (interaction, mut background) in &mut buttons {
        if enabled && *interaction == ButtonInteraction::Pressed && interaction.is_changed() {
            if let (Some(model), Some(source)) = (model.as_deref(), source) {
                queue_results_load(source, model, version.value, &mut state, &mut requests);
            }
        }
        background.set_if_neq(BackgroundColor(if enabled {
            if *interaction == ButtonInteraction::Hovered {
                Color::srgb(0.16, 0.5, 0.3)
            } else {
                Color::srgb(0.10, 0.32, 0.20)
            }
        } else {
            Color::srgb(0.08, 0.09, 0.10)
        }));
    }
    let status = if source.is_some() && !compatible {
        "Model changed since this run. Run again before opening its results."
    } else if !state.status.is_empty() {
        &state.status
    } else if enabled {
        "Completed. Results open automatically; use the button to reopen them."
    } else {
        "Results open automatically after a successful analysis."
    };
    for mut text in &mut labels {
        text.set_if_neq(Text::new(status));
    }
}

pub(crate) fn poll_run_results_system(
    requests: Res<ResultRequests>,
    run: Res<FrontistrRunState>,
    version: Res<FemModelVersion>,
    mut state: ResMut<SolveResultsState>,
    mut results: ResMut<FemResultSet>,
    mut geometry: ResMut<fem_core::ResultGeometry>,
    mut settings: ResMut<VisualizationSettings>,
    mut page: ResMut<SidebarPage>,
    mut playback: ResMut<PlaybackState>,
    mut sliders: Query<&mut SliderState, With<SliderTrack>>,
    mut fit: ResMut<crate::project_io::CameraFitRequest>,
) {
    let Some(pending) = state.pending.as_ref() else {
        return;
    };
    if !requests.is_current(pending.request) {
        state.pending = None;
        state.status = "Result loading cancelled: a newer result was requested.".into();
        return;
    }
    if version.value != pending.version
        || run.completed_results().map(|s| s.id) != Some(pending.run_id)
    {
        state.pending = None;
        state.status = "Result loading cancelled: model or run changed.".into();
        return;
    }
    let reply = pending.receiver.lock().unwrap().try_recv();
    let loaded = match reply {
        Ok(reply) => reply,
        Err(TryRecvError::Empty) => return,
        Err(TryRecvError::Disconnected) => Err("Result loading worker ended unexpectedly".into()),
    };
    state.pending = None;
    match loaded {
        Err(error) => state.status = format!("Could not open results: {error}"),
        Ok(by_mesh) => {
            // A manual result may have a different position/scale from the
            // editable model used by this run. Fit when returning to it.
            if geometry.model.take().is_some() {
                fit.request();
            }
            let steps = by_mesh.first().map_or(0, Vec::len);
            install_results(
                by_mesh,
                &mut results,
                &mut settings,
                &mut playback,
                &mut sliders,
            );
            *page = SidebarPage::Results;
            state.status =
                format!("Loaded {steps} step(s) from this run. Reopening replaces these results.");
        }
    }
}

fn install_results(
    by_mesh: Vec<Vec<StepResult>>,
    results: &mut FemResultSet,
    settings: &mut VisualizationSettings,
    playback: &mut PlaybackState,
    sliders: &mut Query<&mut SliderState, With<SliderTrack>>,
) {
    // Replace, do not append stale steps or reactivate an earlier run's field.
    *results = FemResultSet {
        by_mesh,
        active: None,
    };
    results.activate_first();
    if let Some(active) = &mut results.active {
        // Open the solved state, not the undeformed time-zero output. Rewind
        // remains available for playing the complete series from the start.
        active.step_index = results.by_mesh[active.mesh_index].len() - 1;
        let step = &results.by_mesh[active.mesh_index][active.step_index];
        active.field_name = step.fields[0].name().to_string();
        if step.field_by_name("Displacement").is_some() {
            active.field_name = "Displacement".into();
        }
        settings.contour = Some(ContourSettings {
            mesh_index: active.mesh_index,
            step_index: active.step_index,
            field_name: active.field_name.clone(),
            show_deformation: step.field_by_name("Displacement").is_some(),
            displacement_field: "Displacement".into(),
            deformation_scale: 1.0,
        });
    }
    playback.playing = false;
    playback.elapsed = 0.0;
    for mut slider in sliders.iter_mut() {
        if slider.id == SliderId::ResultStep {
            slider.max = results
                .by_mesh
                .first()
                .map_or(0, Vec::len)
                .saturating_sub(1) as f32;
            slider.value = slider.max;
        } else if slider.id == SliderId::DeformScale {
            slider.value = 1.0;
        }
    }
}
