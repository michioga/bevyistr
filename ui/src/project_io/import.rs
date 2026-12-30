//! Project input shared by the command line and the file dialogs.

use super::{
    BUTTON_HOVERED, BUTTON_NORMAL, BUTTON_PRESSED, CameraFitRequest, PANEL_BORDER,
    step_mesh::{StepMeshSettings, is_step},
};
use crate::{
    ButtonInteraction,
    layout::UndoStack,
    solver_runner::FrontistrRunState,
    step_import::{StepImport, StepSource},
};
use bevy::prelude::*;
use fem_core::{FemMesh, PendingCntLoad};
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicU8, Ordering},
};

use fem_core::{
    AnalysisSetup, ContactType, FemModel, FemModelVersion, MeshLoadRequest, MeshLoadStatus,
};
use std::{
    io,
    path::{Path, PathBuf},
};

/// Opens `hecmw_ctrl.dat`, reads mesh/cnt stems, and loads both files in
/// one click — the "Open Project" shortcut.
#[derive(Component, FromTemplate)]
pub(crate) struct OpenProjectButton;

#[derive(Component, FromTemplate)]
pub(crate) struct OpenSetupButton;

/// Initial input requested by the application's command line.
#[derive(Resource)]
pub struct StartupInput(pub PathBuf);

pub(crate) fn queue_startup_input(
    input: Option<Res<StartupInput>>,
    mut request: ResMut<MeshLoadRequest>,
) {
    if let Some(input) = input {
        request.request(input.0.clone());
    }
}

pub(crate) fn queue_project_input(
    ctrl_path: PathBuf,
    request: &mut MeshLoadRequest,
    load_status: &mut MeshLoadStatus,
    pending_cnt: &mut fem_core::PendingCntLoad,
    version: u64,
    run_state: &mut FrontistrRunState,
) {
    let mut content = match hecmw::load_hecmw_ctrl(&ctrl_path) {
        Ok(content) => content,
        Err(error) => {
            load_status.failed(
                ctrl_path,
                format!(
                    "Could not read project control: {}",
                    file_io_message(&error)
                ),
            );
            return;
        }
    };
    let (Some(mesh_path), Some(cnt_path)) = hecmw::resolve_paths(&ctrl_path, &content) else {
        load_status.failed(
            ctrl_path,
            "Project mesh or analysis control file was not found",
        );
        return;
    };
    let distributed = content.distributed_mesh_path.is_some();
    let partition = if content.has_partition_input || distributed {
        let path = ctrl_path.with_file_name("hecmw_part_ctrl.dat");
        match hecmw::partition_control::load(&path) {
            Ok(partition) => Some(partition),
            Err(error)
                if error.kind() == std::io::ErrorKind::NotFound
                    && content.distributed_mesh_path.is_none() =>
            {
                None
            }
            Err(error) => {
                content.import_issues.push(fem_core::SetupImportIssue {
                    source: path.display().to_string(),
                    line: 1,
                    keyword: "!PARTITION".into(),
                    message: file_io_message(&error),
                });
                None
            }
        }
    } else {
        None
    };
    run_state.clear_export_target();
    run_state.use_project_launch(distributed, partition.as_ref().map(|p| p.domains.get()));
    run_state.remember_original(ctrl_path, &content, partition.as_ref(), &mesh_path, version);
    load_status.loading(mesh_path.clone());
    request.request(mesh_path);
    pending_cnt.request(cnt_path, 0, version);
    pending_cnt.project_control = Some(fem_core::FrontistrControlImport {
        control: content.settings,
        partition,
        issues: content.import_issues,
    });
}

/// Opens `hecmw_ctrl.dat` and queues its mesh and control files together.
pub(crate) fn open_project_button_system(
    mut request: ResMut<MeshLoadRequest>,
    mut buttons: Query<
        (
            Ref<ButtonInteraction>,
            &mut BackgroundColor,
            &mut BorderColor,
        ),
        With<OpenProjectButton>,
    >,
) {
    for (interaction, mut bg, mut border) in &mut buttons {
        if *interaction == ButtonInteraction::Pressed && interaction.is_changed() {
            let Some(ctrl_path) = rfd::FileDialog::new()
                .set_title("Open FrontISTR project (hecmw_ctrl.dat)")
                .add_filter("FrontISTR project", &["dat"])
                .add_filter("All files", &["*"])
                .pick_file()
            else {
                continue;
            };

            request.request(ctrl_path);
        }

        let color = match *interaction {
            ButtonInteraction::Pressed => Color::srgb(0.12, 0.44, 0.22),
            ButtonInteraction::Hovered => Color::srgb(0.14, 0.52, 0.26),
            ButtonInteraction::None => Color::srgb(0.10, 0.30, 0.18),
        };
        *bg = BackgroundColor(color);
        *border = BorderColor::all(Color::srgb(0.15, 0.46, 0.26));
    }
}

/// Loads a standalone FrontISTR `.cnt` into the current model.
pub(crate) fn open_setup_button_system(
    mut request: ResMut<MeshLoadRequest>,
    mut buttons: Query<
        (
            Ref<ButtonInteraction>,
            &mut BackgroundColor,
            &mut BorderColor,
        ),
        With<OpenSetupButton>,
    >,
) {
    for (interaction, mut background, mut border) in &mut buttons {
        if *interaction == ButtonInteraction::Pressed && interaction.is_changed() {
            if let Some(path) = rfd::FileDialog::new()
                .set_title("Open analysis control file")
                .add_filter("FrontISTR control (.cnt)", &["cnt"])
                .pick_file()
            {
                request.request(path);
            }
        }

        let color = match *interaction {
            ButtonInteraction::Pressed => BUTTON_PRESSED,
            ButtonInteraction::Hovered => BUTTON_HOVERED,
            ButtonInteraction::None => BUTTON_NORMAL,
        };
        *background = BackgroundColor(color);
        *border = BorderColor::all(PANEL_BORDER);
    }
}

fn merge_analysis_control(
    path: &Path,
    mut data: hecmw::CntData,
    model: &mut FemModel,
    setup: &mut AnalysisSetup,
    require_all_contacts: bool,
) -> usize {
    data.check_contact_references(&model.contacts, path, require_all_contacts);
    for issue in &data.import_issues {
        bevy::log::warn!("Setup import: {issue}; Export/Run blocked (viewing is available)");
    }
    let applied_contacts = data.apply_contact_settings(&mut model.contacts);
    data.merge_into(setup);
    applied_contacts
}

// Windows I/O messages follow the OS language, which the UI font may
// not cover. Keep the error readable and retain the system error number.
fn file_io_message(error: &io::Error) -> String {
    let Some(code) = error.raw_os_error() else {
        return error.to_string();
    };
    let message = match error.kind() {
        io::ErrorKind::NotFound => "File not found",
        io::ErrorKind::PermissionDenied => "Permission denied",
        io::ErrorKind::IsADirectory => "Expected a file, found a directory",
        _ => "File I/O error",
    };
    format!("{message} (OS error {code})")
}

#[derive(Component)]
pub(crate) struct CancelLoadButton;

#[derive(Default)]
struct Progress {
    cancelled: AtomicBool,
    stage: AtomicU8,
}

impl Progress {
    fn message(&self) -> &'static str {
        match self.stage.load(Ordering::Relaxed) {
            1 => "Loading MSH and topology",
            2 => "Loading CNT",
            _ => "Opening project",
        }
    }
}

struct Prepared {
    path: PathBuf,
    project: Option<hecmw::HecmwMeshProject>,
    control: Option<fem_core::FrontistrControlImport>,
    cnt: Option<(PathBuf, hecmw::CntData)>,
    launch: Option<FrontistrRunState>,
}

pub(crate) struct Loading {
    path: PathBuf,
    import: bool,
    version: u64,
    edit: u32,
    model_edit: u32,
    progress: Arc<Progress>,
    task: Option<std::thread::JoinHandle<Result<Prepared, String>>>,
}
impl Drop for Loading {
    fn drop(&mut self) {
        self.progress.cancelled.store(true, Ordering::Relaxed);
    }
}

// A standalone CNT needs group membership and IDs (ALL), never the spatial indices.
fn control_view(mesh: &FemMesh) -> FemMesh {
    let mut view = FemMesh::default();
    view.nodes = mesh.nodes.clone();
    view.elements = mesh
        .elements
        .iter()
        .map(|e| fem_core::FemElement {
            id: e.id,
            element_type: e.element_type.clone(),
            nodes: vec![],
        })
        .collect();
    view.node_sets = mesh.node_sets.clone();
    view.element_sets = mesh.element_sets.clone();
    view.surface_sets = mesh.surface_sets.clone();
    view
}

fn prepare(
    mut path: PathBuf,
    mut pending: PendingCntLoad,
    view: Option<FemMesh>,
    version: u64,
    progress: Arc<Progress>,
) -> Result<Prepared, String> {
    let cancelled = || progress.cancelled.load(Ordering::Relaxed);
    let mut launch = None;
    if path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("dat"))
    {
        let mut staged = FrontistrRunState::default();
        let mut request = MeshLoadRequest::default();
        let mut status = MeshLoadStatus::default();
        queue_project_input(
            path,
            &mut request,
            &mut status,
            &mut pending,
            version,
            &mut staged,
        );
        path = request
            .path
            .ok_or_else(|| status.error.unwrap_or_default())?;
        launch = Some(staged);
    }
    if cancelled() {
        return Err("Cancelled".into());
    }
    let project = if view.is_some() {
        pending.path = Some(path.clone());
        None
    } else {
        progress.stage.store(1, Ordering::Relaxed);
        let project = match hecmw::load_mesh_project_cancellable(&path, &cancelled) {
            Ok(p) if !p.mesh.nodes.is_empty() => p,
            Err(hecmw::HecmwLoadError::Io(e)) => return Err(file_io_message(&e)),
            other => {
                if cancelled() {
                    return Err("Cancelled".into());
                }
                let mesh = gmsh::load_msh_file(&path).map_err(|e| {
                    other
                        .err()
                        .map_or_else(|| e.to_string(), |err| err.to_string())
                })?;
                hecmw::HecmwMeshProject {
                    mesh,
                    materials: vec![],
                    sections: vec![],
                    contacts: vec![],
                    equations: vec![],
                    amplitudes: vec![],
                    import_issues: vec![],
                }
            }
        };
        if project.mesh.nodes.is_empty() {
            return Err("No mesh nodes found".into());
        }
        Some(project)
    };
    if cancelled() {
        return Err("Cancelled".into());
    }
    let cnt = if let Some(file) = pending.path {
        progress.stage.store(2, Ordering::Relaxed);
        let mesh = view
            .as_ref()
            .unwrap_or_else(|| &project.as_ref().unwrap().mesh);
        let data = hecmw::load_cnt_file_cancellable(&file, mesh, pending.mesh_index, &cancelled)
            .map_err(|e| format!("{}: {e}", file.display()))?;
        Some((file, data))
    } else {
        None
    };
    Ok(Prepared {
        path,
        project,
        control: pending.project_control,
        cnt,
        launch,
    })
}

/// Only this system publishes a completed project. A cancelled worker never
/// holds a reference to the live model or to the undo/redo stacks.
pub(crate) fn mesh_load_system(
    prompt: Option<Res<crate::unsaved::DiscardPrompt>>,
    mut model: ResMut<FemModel>,
    mut request: ResMut<MeshLoadRequest>,
    mut status: ResMut<MeshLoadStatus>,
    mut version: ResMut<FemModelVersion>,
    mut camera_fit: ResMut<CameraFitRequest>,
    mut setup: ResMut<fem_core::AnalysisSetup>,
    step_settings: Option<Res<StepMeshSettings>>,
    mut run_state: Option<ResMut<FrontistrRunState>>,
    mut step: ResMut<StepImport>,
    pending_cnt: Option<ResMut<fem_core::PendingCntLoad>>,
    mut history: Option<ResMut<UndoStack>>,
    mut job: Local<Option<Loading>>,
    mut buttons: Query<(Ref<ButtonInteraction>, &mut Node), With<CancelLoadButton>>,
) {
    let cancel = buttons
        .iter()
        .any(|(b, _)| b.is_changed() && *b == ButtonInteraction::Pressed);
    let ready = job
        .as_ref()
        .is_some_and(|j| j.task.as_ref().unwrap().is_finished());
    for (_, mut node) in &mut buttons {
        let display = if job.is_some() && !cancel && !ready {
            Display::Flex
        } else {
            Display::None
        };
        if node.display != display {
            node.display = display;
        }
    }

    let cancelled = |adding: bool, history: Option<&UndoStack>, status: &mut MeshLoadStatus| {
        if !adding && let (Some(prompt), Some(stack)) = (&prompt, history)
            && stack.dirty(model.last_changed(), &setup) && !(prompt.0)("Replace")
        {
            status.message = "Load cancelled. Current edits kept.".into();
            return true;
        }
        false
    };

    let options = step_settings
        .as_deref()
        .map(|settings| settings.options)
        .unwrap_or_default();

    let Some((path, import)) = request.take() else {
        if job.is_some() {
            if cancel {
                *job = None;
                status.message = "Load cancelled".into();
                return;
            }
            if !ready {
                let stage = job.as_ref().unwrap().progress.message();
                if status.message != stage {
                    status.message = stage.into();
                }
                return;
            }
            let mut finished = job.take().unwrap();
            if finished.version != version.value || finished.edit != setup.last_changed().get()
                || finished.model_edit != model.last_changed().get() {
                status.message = "Load discarded: model or settings changed".into();
                return;
            }
            let result = finished
                .task
                .take()
                .unwrap()
                .join()
                .unwrap_or_else(|_| Err("Input worker failed".into()));
            let Prepared {
                path,
                project,
                control,
                cnt,
                launch,
            } = match result {
                Ok(input) => input,
                Err(error) => {
                    if status.last_path.is_some() {
                        status.error = Some(format!("{}: {error}", finished.path.display()));
                        status.message.clear();
                    } else {
                        status.failed(finished.path.clone(), error);
                    }
                    return;
                }
            };
            let import = finished.import;
            if cancelled(import, history.as_deref(), &mut status) {
                return;
            }
            let with_mesh = project.is_some();
            if let Some(project) = project {
                if !import && let Some(run) = run_state.as_deref_mut() {
                    run.clear_export_target();
                    if let Some(staged) = launch {
                        run.adopt_project(
                            staged,
                            control
                                .as_ref()
                                .and_then(|c| c.partition.as_ref())
                                .map(|p| p.domains.get()),
                        );
                    }
                }
                let hecmw::HecmwMeshProject {
                    mesh,
                    materials,
                    sections,
                    contacts: contact_pairs,
                    mut equations,
                    amplitudes,
                    import_issues,
                } = project;
                let mesh_index = if import { model.meshes.len() } else { 0 };
                apply_prepared_mesh(
                    mesh,
                    &path,
                    import,
                    &mut model,
                    &mut status,
                    &mut version,
                    &mut camera_fit,
                    &mut setup,
                    history.as_deref_mut(),
                );
                let loaded_contacts =
                    merge_mesh_contact_pairs(&mut model, mesh_index, contact_pairs);
                if loaded_contacts > 0 {
                    bevy::log::info!(
                        "Loaded {loaded_contacts} contact pair(s) from {:?}",
                        path.file_name()
                    );
                }

                let mut changed = !amplitudes.is_empty();
                setup.amplitudes.extend(amplitudes);
                for material in materials {
                    if setup.material_by_name(&material.name).is_none() {
                        setup.materials.push(material);
                        changed = true;
                    }
                }
                for mut section in sections {
                    section.mesh_index = mesh_index;
                    setup.sections.push(section);
                    changed = true;
                }
                for equation in &mut equations {
                    for term in &mut equation.terms {
                        term.mesh_index = mesh_index;
                    }
                }
                if !equations.is_empty() {
                    setup.mpc_equations.extend(equations);
                    changed = true;
                }
                if !import_issues.is_empty() {
                    setup.import_issues.extend(import_issues);
                    changed = true;
                }
                if changed {
                    setup.set_changed();
                }
            }

            let project = control.is_some();
            if let Some(import) = control {
                setup.frontistr_control = import.control;
                setup.frontistr_partition = import.partition;
                setup.import_issues.extend(import.issues);
            }
            if let Some((file, data)) = cnt {
                if project && let Some(run) = run_state.as_deref_mut() {
                    run.original_loaded(version.value, &data);
                }
                merge_analysis_control(&file, data, &mut model, &mut setup, with_mesh);
                if !with_mesh {
                    status.message = "Analysis control loaded".into();
                }
            }
            return;
        }
        if step.has_action()
            && let Some((source, mesh)) = step.apply_action(options)
        {
            if cancelled(source.add_part, history.as_deref(), &mut status) {
                return;
            }
            let size = mesh.bounds().map(|(min, max)| max - min);
            if !source.add_part
                && let Some(run) = run_state.as_deref_mut()
            {
                run.clear_export_target();
            }
            apply_mesh(
                mesh,
                &source.path,
                source.add_part,
                &mut model,
                &mut status,
                &mut version,
                &mut camera_fit,
                &mut setup,
                history.as_deref_mut(),
            );
            if let Some(size) = size {
                status.message = format!(
                    "STEP meshed | {:.6} x {:.6} x {:.6} mm (X x Y x Z)",
                    size.x, size.y, size.z
                );
            }
        }
        if step.is_meshing() {
            step.poll();
        }
        return;
    };

    // A newer load owns the viewport. A previously queued STEP result cannot
    // become the preview or change the new model once its task is dropped.
    *job = None;
    step.clear();
    if is_step(&path) {
        if let Some(mut pending_cnt) = pending_cnt {
            // A control file from a superseded project must not attach to the accepted STEP.
            *pending_cnt = default();
        }
        step.start(
            StepSource {
                path,
                add_part: import,
            },
            options,
        );
        return;
    }

    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();

    match ext.as_str() {
        "geo" => match gmsh::run_gmsh(&path, None) {
            Ok(mesh) => {
                if cancelled(import, history.as_deref(), &mut status) {
                    return;
                }
                if !import && let Some(run) = run_state.as_deref_mut() {
                    run.clear_export_target();
                }
                apply_mesh(
                    mesh,
                    &path,
                    import,
                    &mut model,
                    &mut status,
                    &mut version,
                    &mut camera_fit,
                    &mut setup,
                    history.as_deref_mut(),
                )
            }
            Err(gmsh::GmshError::Io(error)) => status.failed(path, file_io_message(&error)),
            Err(error) => status.failed(path, error.to_string()),
        },
        "inp" => match hecmw::load_inp_file(&path) {
            Ok(mesh) => {
                if cancelled(import, history.as_deref(), &mut status) {
                    return;
                }
                if !import && let Some(run) = run_state.as_deref_mut() {
                    run.clear_export_target();
                }
                apply_mesh(
                    mesh,
                    &path,
                    import,
                    &mut model,
                    &mut status,
                    &mut version,
                    &mut camera_fit,
                    &mut setup,
                    history.as_deref_mut(),
                )
            }
            Err(hecmw::InpError::Io(error)) => status.failed(path, file_io_message(&error)),
            Err(error) => status.failed(path, error.to_string()),
        },
        _ => {
            let pending = pending_cnt
                .map(|mut p| std::mem::take(&mut *p))
                .unwrap_or_default();
            let view = if ext == "cnt" {
                let Some(mesh) = model.meshes.first() else {
                    status.failed(path, "Open a mesh first");
                    return;
                };
                Some(control_view(mesh))
            } else {
                None
            };
            let progress = Arc::new(Progress::default());
            let flag = progress.clone();
            let source = path.clone();
            let snapshot = version.value;
            let task = std::thread::Builder::new()
                .name("project-input".into())
                .spawn(move || prepare(source, pending, view, snapshot, flag));
            match task {
                Ok(task) => {
                    status.error = None;
                    status.message = "Loading input...".into();
                    *job = Some(Loading {
                        path,
                        import,
                        version: snapshot,
                        edit: setup.last_changed().get(),
                        model_edit: model.last_changed().get(),
                        progress,
                        task: Some(task),
                    });
                }
                Err(e) => status.failed(path, file_io_message(&e)),
            }
        }
    }
}

pub(crate) fn merge_mesh_contact_pairs(
    model: &mut FemModel,
    mesh_index: usize,
    definitions: Vec<hecmw::HecmwContactPairDefinition>,
) -> usize {
    let Some(mesh) = model.meshes.get(mesh_index) else {
        return 0;
    };
    let mut resolved = Vec::new();

    for definition in definitions {
        let master = mesh.surface_sets.iter().position(|set| {
            set.name
                .eq_ignore_ascii_case(&definition.master_surface_name)
        });
        let Some(master) = master else {
            bevy::log::warn!(
                "Contact pair '{}' refers to missing master surface '{}'",
                definition.name,
                definition.master_surface_name
            );
            continue;
        };

        let master = fem_core::SurfaceSetRef::new(mesh_index, master);
        let contact =
            match definition.pair_type {
                hecmw::HecmwContactPairType::NodeSurface => {
                    let Some(slave) = mesh.node_sets.iter().position(|set| {
                        set.name.eq_ignore_ascii_case(&definition.slave_group_name)
                    }) else {
                        bevy::log::warn!(
                            "Contact pair '{}' refers to missing slave node group '{}'",
                            definition.name,
                            definition.slave_group_name
                        );
                        continue;
                    };
                    fem_core::ContactPair::new_node_surface(
                        definition.name,
                        master,
                        fem_core::NodeSetRef::new(mesh_index, slave),
                        ContactType::SmallSliding,
                    )
                }
                hecmw::HecmwContactPairType::SurfaceSurface => {
                    let Some(slave) = mesh.surface_sets.iter().position(|set| {
                        set.name.eq_ignore_ascii_case(&definition.slave_group_name)
                    }) else {
                        bevy::log::warn!(
                            "Contact pair '{}' refers to missing slave surface '{}'",
                            definition.name,
                            definition.slave_group_name
                        );
                        continue;
                    };
                    fem_core::ContactPair::new(
                        definition.name,
                        master,
                        fem_core::SurfaceSetRef::new(mesh_index, slave),
                        ContactType::SmallSliding,
                    )
                }
            };
        resolved.push(contact);
    }

    let count = resolved.len();
    model.contacts.extend(resolved);
    count
}

pub(crate) fn apply_mesh(
    mesh: fem_core::FemMesh,
    path: &std::path::PathBuf,
    import: bool,
    model: &mut FemModel,
    status: &mut MeshLoadStatus,
    version: &mut FemModelVersion,
    camera_fit: &mut CameraFitRequest,
    setup: &mut fem_core::AnalysisSetup,
    history: Option<&mut UndoStack>,
) {
    let mut mesh = mesh;
    mesh.rebuild_topology_cache();
    apply_prepared_mesh(
        mesh, path, import, model, status, version, camera_fit, setup, history,
    );
}

// HECMW and Gmsh loaders already indexed the mesh on the worker.
fn apply_prepared_mesh(
    mesh: fem_core::FemMesh,
    path: &std::path::PathBuf,
    import: bool,
    model: &mut FemModel,
    status: &mut MeshLoadStatus,
    version: &mut FemModelVersion,
    camera_fit: &mut CameraFitRequest,
    setup: &mut fem_core::AnalysisSetup,
    history: Option<&mut UndoStack>,
) {
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("mesh")
        .to_string();
    if !import {
        setup.clear();
        // Output controls (including imported GROUP references) are project-local.
        setup.output = fem_core::OutputSettings::default();
        *model = FemModel::default();
        // Commit the boundary only on replacement, never on request, failure or Add Part.
        if let Some(history) = history {
            history.reset_for_new_model();
        }
    }
    model
        .parts
        .push(fem_core::Part::from_mesh(name, model.meshes.len(), &mesh));
    model.meshes.push(mesh);
    status.loaded(path.clone());
    version.bump();
    camera_fit.request();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_startup_input_has_readable_file_error() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("release");
        let code = std::fs::File::open(&path)
            .unwrap_err()
            .raw_os_error()
            .unwrap();
        let mut app = App::new();
        app.insert_resource(StartupInput(path.clone()))
            .insert_resource(FemModel::demo_hex8())
            .init_resource::<MeshLoadRequest>()
            .init_resource::<MeshLoadStatus>()
            .init_resource::<fem_core::PendingCntLoad>()
            .init_resource::<FemModelVersion>()
            .init_resource::<FrontistrRunState>()
            .init_resource::<AnalysisSetup>()
            .init_resource::<CameraFitRequest>()
            .init_resource::<StepImport>()
            .add_systems(Startup, queue_startup_input)
            .add_systems(Update, mesh_load_system);

        for _ in 0..5000 {
            app.update();
            if app.world().resource::<MeshLoadStatus>().error.is_some() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        let status = app.world().resource::<MeshLoadStatus>();
        assert_eq!(status.last_path.as_deref(), Some(path.as_path()));
        assert_eq!(
            super::super::load_status_line(status),
            format!("File: release  Error: File not found (OS error {code})"),
        );
        assert_eq!(app.world().resource::<FemModelVersion>().value, 0);
    }

    #[test]
    fn startup_project_keeps_global_control_and_requires_parallel_input_settings() {
        let directory = tempfile::tempdir().unwrap();
        let ctrl = directory.path().join("parallel.dat");
        std::fs::write(directory.path().join("mesh.msh"), "").unwrap();
        std::fs::write(directory.path().join("solver.cnt"), "").unwrap();
        std::fs::write(
            &ctrl,
            "!MESH,NAME=part_in,TYPE=HECMW-ENTIRE\nmesh.msh\n\
             !MESH,NAME=fstrMSH,TYPE=HECMW-DIST\nmesh_dist\n\
             !CONTROL,NAME=fstrCNT\nsolver.cnt\n\
             !RESULT,NAME=fstrRES,IO=OUT,TYPE=BINARY\nsolver.res\n",
        )
        .unwrap();
        let mut pending = PendingCntLoad::default();
        let mut request = MeshLoadRequest::default();
        queue_project_input(
            ctrl,
            &mut request,
            &mut default(),
            &mut pending,
            0,
            &mut default(),
        );
        assert_eq!(request.path, Some(directory.path().join("mesh.msh")));
        let import = pending.project_control.as_ref().unwrap();
        assert_eq!(import.control.binary_result, Some(true));
        assert_eq!(import.issues.len(), 1);
        assert!(import.issues[0].source.ends_with("hecmw_part_ctrl.dat"));
    }
}
