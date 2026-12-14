//! Guided, transactional result opening. File parsing runs off the UI thread.
use crate::{ButtonInteraction, InteractionButton};
use crate::{
    layout::{BUTTON_NORMAL, PANEL_BORDER, SidebarPage, TEXT_MAIN, TEXT_MUTED},
    result_loading::{LoadProgress, MeshInput, ResultInput, ResultLoadTask, ResultSource},
    result_requests::{ResultRequestId, ResultRequests},
    results_ui::{OpenResultButton, PlaybackState, ResultLoadError, ResultStatsText},
    slider::{SliderId, SliderState, SliderTrack},
    ui_font::{ButtonIcon, button_icon_scene, button_text_scene},
};
use bevy::{
    input_focus::tab_navigation::TabIndex,
    prelude::*,
    scene::Scene,
    text::LineBreak,
    ui_widgets::{Activate, Button as WidgetButton},
};
use fem_core::{FemModel, FemResultSet, ResultGeometry};
use hecmw::result_series::{FrameSelection, detect_result_series, selected_step_number};
use std::path::{Path, PathBuf};

pub(crate) const LOAD_FULL_SERIES_LABEL: &str = "Load full series";

const OPEN_HINT: &str = concat!(
    "VTU / PVTU: open directly, including geometry.\n",
    "RES: choose its mesh when prompted.\n",
    "Your editable model is preserved."
);

#[derive(Component)]
pub(crate) struct ResultSourceText;

#[derive(Resource, Default)]
pub(crate) struct ResultOpenState {
    pub(crate) displayed: Option<ResultSource>,
    pending: Option<ResultLoadTask>,
    request: Option<ResultRequestId>,
    path: PathBuf,
    frames: Option<FrameSelection>,
    preview_path: Option<PathBuf>,
    expanding_preview: bool,
    pub status: String,
}

impl ResultOpenState {
    pub(crate) fn begin(
        &mut self,
        path: PathBuf,
        task: ResultLoadTask,
        frames: Option<FrameSelection>,
        requests: &mut ResultRequests,
    ) {
        self.request = Some(requests.begin());
        self.status = format!(
            "Loading {} ...\nYour editable model is preserved.",
            path.file_name().unwrap_or_default().to_string_lossy()
        );
        self.path = path;
        self.frames = frames;
        self.expanding_preview = false;
        self.pending = Some(task);
    }

    pub(crate) fn pending_load(&self) -> Option<(ResultRequestId, &LoadProgress)> {
        Some((self.request?, &self.pending.as_ref()?.progress))
    }

    pub(crate) fn cancel_load(&mut self, request: ResultRequestId) {
        if self.request == Some(request) && self.pending.is_some() {
            self.pending = None;
            self.expanding_preview = false;
            // The preview and its source path still belong to the displayed scene.
            self.status = if let Some(preview) = &self.preview_path {
                let name = preview.file_name().unwrap_or_default().to_string_lossy();
                format!("Result loading cancelled.\n{name} | Selected frame only.")
            } else {
                "Result loading cancelled. Previous display retained.".into()
            };
        }
    }

    fn expandable_preview(&self, requests: &ResultRequests) -> Option<&Path> {
        if self.pending.is_some() || !self.request.is_some_and(|id| requests.is_current(id)) {
            return None;
        }
        self.preview_path.as_deref()
    }
}

#[derive(Component)]
pub(crate) struct OpenResultRequested;

#[derive(Component, FromTemplate)]
pub(crate) struct LoadFullSeriesButton;

pub(crate) fn spawn(parent: &mut ChildSpawnerCommands) {
    let panel = parent.target_entity();
    let mut commands = parent.commands();
    commands
        .spawn_scene(bsn! {
            Node
            Children [
                @result_file_button("Open Results...")
                Node { flex_grow: 1.0 }
                OpenResultButton
                Name::new("OpenResultButton")
                on(request_result_open)
            ]
        })
        .insert(ChildOf(panel));
    commands
        .spawn_scene(bsn! {
            Text::new(OPEN_HINT)
            TextLayout { linebreak: LineBreak::WordOrCharacter }
            TextFont { font_size: FontSize::Px(11.5) }
            TextColor(TEXT_MAIN)
        })
        .insert((ChildOf(panel), ResultSourceText));
    commands
        .spawn_scene(bsn! {
            Text::new("Result: none loaded")
            TextFont { font_size: FontSize::Px(11.5) }
            TextColor(TEXT_MUTED)
        })
        .insert((ChildOf(panel), ResultStatsText));
    commands
        .spawn_scene(bsn! {
            @result_file_button(LOAD_FULL_SERIES_LABEL)
            Node { display: Display::None, width: percent(100) }
            LoadFullSeriesButton
            on(load_full_series)
        })
        .insert(ChildOf(panel));
}

fn result_file_button(label: &'static str) -> impl Scene {
    bsn! {
        InteractionButton
        ~{WidgetButton}
        ~{TabIndex(0)}
        Node {
            height: px(28.0),
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            border: UiRect::all(px(1.0)),
            border_radius: BorderRadius::all(px(5.0)),
        }
        BackgroundColor(BUTTON_NORMAL)
        BorderColor::all(PANEL_BORDER)
        Children [
            @button_icon_scene(ButtonIcon::Open, 12.0, TEXT_MAIN)
            --
            @button_text_scene(label, 12.0, TEXT_MAIN)
        ]
    }
}

pub(crate) fn sync_result_source(
    state: Res<ResultOpenState>,
    results: Res<FemResultSet>,
    mut labels: Query<&mut Text, With<ResultSourceText>>,
) {
    if !state.is_changed() && !results.is_changed() {
        return;
    }
    let label = results.active.as_ref()
        .filter(|_| results.has_results())
        .and_then(|active| state.displayed.as_ref()?.label(active.step_index))
        .unwrap_or_else(|| OPEN_HINT.into());
    for mut text in &mut labels {
        text.set_if_neq(Text::new(&label));
    }
}

pub(crate) fn sync_load_full_series(
    state: Res<ResultOpenState>,
    requests: Res<ResultRequests>,
    mut buttons: Query<&mut Node, With<LoadFullSeriesButton>>,
) {
    let display = if state.expandable_preview(&requests).is_some() {
        Display::Flex
    } else {
        Display::None
    };
    for mut button in &mut buttons {
        if button.display != display {
            button.display = display;
        }
    }
}

pub(crate) fn load_full_series(
    _: On<Activate>,
    page: Res<SidebarPage>,
    geometry: Res<ResultGeometry>,
    mut state: ResMut<ResultOpenState>,
    mut requests: ResMut<ResultRequests>,
    mut playback: ResMut<PlaybackState>,
    mut error: ResMut<ResultLoadError>,
) {
    if *page != SidebarPage::Results {
        return;
    }
    let Some(path) = state.expandable_preview(&requests).map(Path::to_path_buf) else {
        return;
    };
    let input = if is_vtk_result(&path) {
        ResultInput::Vtk {
            path: path.clone(),
            frames: FrameSelection::All,
        }
    } else {
        let Some([mesh]) = geometry.model.as_ref().map(|model| model.meshes.as_slice()) else {
            return;
        };
        let Some(source) = &state.displayed else {
            return;
        };
        ResultInput::WithMesh {
            path: path.clone(),
            mesh: MeshInput::Snapshot(mesh.clone(), source.mesh_label.clone()),
            frames: FrameSelection::All,
        }
    };
    match ResultLoadTask::spawn(input) {
        Ok(task) => {
            playback.playing = false;
            error.0 = None;
            state.begin(path, task, Some(FrameSelection::All), &mut requests);
            state.expanding_preview = true;
        }
        Err(message) => error.0 = Some(message),
    }
}

/// Completed click or keyboard activation opens the dialog.
/// Menu items are separate from this button and must never open the dialog.
pub(crate) fn request_result_open(
    event: On<Activate>,
    buttons: Query<(), With<OpenResultButton>>,
    page: Res<SidebarPage>,
    state: Res<ResultOpenState>,
    mut commands: Commands,
) {
    if *page == SidebarPage::Results && state.pending.is_none() && buttons.contains(event.entity) {
        commands.entity(event.entity).insert(OpenResultRequested);
    }
}

fn candidate_mesh(path: &Path) -> Option<PathBuf> {
    let stem = path.file_name()?.to_str()?.split(".res").next()?;
    for dir in path.parent()?.ancestors().take(4) {
        let mesh = dir.join(format!("{stem}.msh"));
        if mesh.is_file() {
            return Some(mesh);
        }
        let ctrl = dir.join("hecmw_ctrl.dat");
        if let Ok(content) = hecmw::load_hecmw_ctrl(&ctrl) {
            if let (Some(mesh), _) = hecmw::resolve_paths(&ctrl, &content) {
                if mesh.is_file() {
                    return Some(mesh);
                }
            }
        }
    }
    None
}

/// Use the same label-to-action mapping for both result dialogs.
fn result_choice<T>(
    ask: impl FnOnce(String, rfd::MessageButtons) -> rfd::MessageDialogResult,
    description: String,
    (first_label, first): (&str, T),
    (second_label, second): (&str, T),
) -> Option<T> {
    let buttons = rfd::MessageButtons::YesNoCancelCustom(
        first_label.into(),
        second_label.into(),
        "Cancel".into(),
    );
    match ask(description, buttons) {
        // Hosts without custom label support return the standard button IDs.
        rfd::MessageDialogResult::Yes => Some(first),
        rfd::MessageDialogResult::No => Some(second),
        rfd::MessageDialogResult::Custom(name) if name == first_label => Some(first),
        rfd::MessageDialogResult::Custom(name) if name == second_label => Some(second),
        _ => None,
    }
}

fn choose_mesh(path: &Path, model: Option<&FemModel>) -> Option<MeshInput> {
    select_mesh(
        path,
        model,
        |description, buttons| {
            rfd::MessageDialog::new()
                .set_title("Open result with its mesh")
                .set_description(description)
                .set_buttons(buttons)
                .show()
        },
        || {
            rfd::FileDialog::new()
                .set_title("Select the matching MSH for this RES (editable model is preserved)")
                .add_filter("HEC-MW mesh", &["msh"])
                .pick_file()
        },
    )
}

fn select_mesh(
    path: &Path,
    model: Option<&FemModel>,
    ask: impl FnOnce(String, rfd::MessageButtons) -> rfd::MessageDialogResult,
    pick: impl FnOnce() -> Option<PathBuf>,
) -> Option<MeshInput> {
    let candidate = candidate_mesh(path);
    let current = model.filter(|m| {
        candidate.is_none()
            && m.meshes.len() == 1
            && m.meshes[0].nodes != fem_core::FemMesh::demo_hex8().nodes
    });
    let part_name = |m: &FemModel| m.parts.first().map_or_else(|| "Model".into(), |p| p.name.clone());
    let (label, proposal) = if let Some(file) = &candidate {
        (
            "Use suggested mesh",
            format!("Suggested mesh\n{}", file.display()),
        )
    } else if let Some(model) = current {
        let part = part_name(model);
        let mesh = &model.meshes[0];
        let info = format!(
            "Current mesh\n{part} (Nodes {}, Elements {})",
            mesh.nodes.len(),
            mesh.elements.len()
        );
        ("Use current mesh", info)
    } else {
        return pick().map(MeshInput::File);
    };

    let result = path.file_name().unwrap_or_default().to_string_lossy();
    let use_proposal = result_choice(
        ask,
        format!("Choose the mesh that matches {result}.\n\n{proposal}\n\nYour editable model will not be replaced."),
        (label, true),
        ("Choose another mesh...", false),
    )?;
    if use_proposal {
        candidate.map(MeshInput::File).or_else(|| {
            let model = current?;
            Some(MeshInput::Snapshot(
                model.meshes[0].clone(),
                format!("Mesh: current ({})", part_name(model)),
            ))
        })
    } else {
        pick().map(MeshInput::File)
    }
}

fn is_vtk_result(path: &Path) -> bool {
    path.extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("vtu") || extension.eq_ignore_ascii_case("pvtu"))
}

fn choose_result_frames(path: &Path) -> Option<FrameSelection> {
    select_result_frames(path, |description, buttons| {
        rfd::MessageDialog::new()
            .set_title("Open result series")
            .set_description(description)
            .set_buttons(buttons)
            .show()
    })
}

fn select_result_frames(
    path: &Path,
    ask: impl FnOnce(String, rfd::MessageButtons) -> rfd::MessageDialogResult,
) -> Option<FrameSelection> {
    let Some(step) = selected_step_number(path) else {
        return Some(FrameSelection::All);
    };
    let count = detect_result_series(path).len();
    if count <= 1 {
        return Some(FrameSelection::All);
    }

    result_choice(
        ask,
        format!("Open just the selected frame (step {step}) or load all {count} frames for playback?"),
        ("Selected frame only", FrameSelection::Selected),
        (&format!("Load all {count} frames"), FrameSelection::All),
    )
}

pub(crate) fn open_result_button_system(
    mut buttons: Query<
        (
            Entity,
            &ButtonInteraction,
            &mut BackgroundColor,
            Has<OpenResultRequested>,
        ),
        With<OpenResultButton>,
    >,
    mut commands: Commands,
    page: Res<SidebarPage>,
    model: Option<Res<FemModel>>,
    mut state: ResMut<ResultOpenState>,
    mut error: ResMut<ResultLoadError>,
    mut playback: ResMut<PlaybackState>,
    mut requests: ResMut<ResultRequests>,
) {
    for (entity, interaction, mut background, requested) in &mut buttons {
        *background = BackgroundColor(if state.pending.is_some() {
            Color::srgb(0.13, 0.15, 0.16)
        } else if *interaction == ButtonInteraction::None {
            Color::srgb(0.10, 0.12, 0.14)
        } else {
            Color::srgb(0.18, 0.45, 0.55)
        });
        if !requested {
            continue;
        }
        commands.entity(entity).remove::<OpenResultRequested>();
        if state.pending.is_some() || *page != SidebarPage::Results {
            continue;
        }
        let Some(path) = rfd::FileDialog::new()
            .set_title("Open results: VTU/PVTU includes geometry; RES will ask for its mesh")
            .add_filter("All results (including .res.rank.step)", &["*"])
            .add_filter("VTK results", &["vtu", "pvtu"])
            .pick_file()
        else {
            continue;
        };
        if path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("inp")) {
            error.0 = Some("MicroAVS .inp results cannot be displayed. Choose a .res.rank.step file from the same run, or a VTU/PVTU result.".into());
            state.status = "Result not opened; previous display retained.".into();
            continue;
        }
        let Some(frames) = choose_result_frames(&path) else {
            continue;
        };
        let input = if is_vtk_result(&path) {
            ResultInput::Vtk { path: path.clone(), frames }
        } else {
            let Some(mesh) = choose_mesh(&path, model.as_deref()) else {
                continue;
            };
            ResultInput::WithMesh { path: path.clone(), mesh, frames }
        };
        let pending = match ResultLoadTask::spawn(input) {
            Ok(pending) => pending,
            Err(message) => {
                error.0 = Some(message);
                state.status = "Result not opened; previous display retained.".into();
                continue;
            }
        };
        playback.playing = false;
        error.0 = None;
        state.begin(path, pending, Some(frames), &mut requests);
    }
}

pub(crate) fn poll_result_open(
    mut state: ResMut<ResultOpenState>,
    requests: Res<ResultRequests>,
    mut error: ResMut<ResultLoadError>,
    mut geometry: ResMut<ResultGeometry>,
    mut results: ResMut<FemResultSet>,
    mut settings: ResMut<visualization::VisualizationSettings>,
    mut page: ResMut<SidebarPage>,
    mut playback: ResMut<PlaybackState>,
    mut sliders: Query<&mut SliderState, With<SliderTrack>>,
    mut fit: ResMut<crate::project_io::CameraFitRequest>,
) {
    if state
        .request
        .is_some_and(|request| !requests.is_current(request))
    {
        state.pending = None;
        state.request = None;
        state.frames = None;
        state.preview_path = None;
        // Discard the old request's status too, so an analysis handoff cannot
        // retain the previous manual filename in the result description.
        state.status.clear();
        return;
    }
    let Some(task) = &state.pending else {
        return;
    };
    let Some(loaded) = task.poll() else {
        return;
    };
    state.pending = None;
    let scene = match loaded {
        Ok(s) => s,
        Err(e) => {
            error.0 = Some(e);
            state.status = "Result not opened; previous display retained.".into();
            return;
        }
    };
    let requested = selected_step_number(&state.path);
    let count = scene.steps[0].len();
    let index = scene.steps[0]
        .iter()
        .position(|s| Some(s.step) == requested)
        .unwrap_or(0);
    *results = FemResultSet {
        by_mesh: scene.steps,
        active: None,
    };
    results.activate_first();
    if let Some(active) = &mut results.active {
        active.step_index = index;
    }
    let step = &results.by_mesh[0][index];
    let previous_contour = settings.contour.as_ref().filter(|contour| {
        state.expanding_preview && step.field_by_name(&contour.field_name).is_some()
    });
    let name = previous_contour
        .map(|contour| contour.field_name.clone())
        .or_else(|| {
            step.fields
                .iter()
                .find(|field| field.name().eq_ignore_ascii_case("NodalMISES"))
                .or_else(|| step.fields.first())
                .map(|field| field.name().to_string())
        });
    let deformation = step.field_by_name("Displacement").is_some();
    if let (Some(name), Some(active)) = (name, &mut results.active) {
        active.field_name = name.clone();
        let mut contour = previous_contour.cloned().unwrap_or(visualization::ContourSettings {
            mesh_index: 0,
            step_index: index,
            field_name: name,
            show_deformation: deformation,
            displacement_field: "Displacement".into(),
            deformation_scale: 1.,
        });
        contour.step_index = index;
        settings.contour = Some(contour);
    }
    let piece_count = scene.model.meshes.len();
    state.displayed = Some(scene.source);
    geometry.model = Some(scene.model);
    geometry.visible = true;
    *page = SidebarPage::Results;
    playback.playing = false;
    playback.elapsed = 0.;
    for mut s in &mut sliders {
        match s.id {
            SliderId::ResultStep => {
                s.max = (count - 1) as f32;
                s.value = index as f32;
            }
            SliderId::DeformScale if !state.expanding_preview => s.value = 1.,
            _ => {}
        }
    }
    error.0 = None;
    if !state.expanding_preview {
        fit.request();
    }
    state.preview_path = (state.frames == Some(FrameSelection::Selected))
        .then(|| state.path.clone());
    state.status = "Result geometry only; Model returns to your editable model.".into();
    if state.preview_path.is_some() {
        state.status.push_str("\nSelected frame only.");
    }
    if piece_count > 1 {
        state.status.push_str(&format!("\n{piece_count} VTK pieces | local IDs; common color range.\nPartitions are not welded. Unmarked overlaps / internal boundaries remain."));
    }
}

pub(crate) fn sync_result_page(
    page: Res<SidebarPage>,
    mut geometry: ResMut<ResultGeometry>,
    mut fit: ResMut<crate::project_io::CameraFitRequest>,
    mut playback: ResMut<PlaybackState>,
) {
    let visible = *page == SidebarPage::Results;
    if visible != geometry.visible {
        if !visible {
            playback.playing = false;
        }
        geometry.visible = visible;
        if geometry.model.is_some() {
            fit.request();
        }
    }
}

#[cfg(test)]
#[path = "result_open_tests.rs"]
mod tests;
