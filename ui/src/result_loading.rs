//! Result I/O and worker completion, independent of dialogs and ECS/UI updates.
use fem_core::{FemMesh, FemModel, StepResult};
use hecmw::result_series::{FrameFiles, FrameProgress, FrameSelection};
use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex, mpsc},
};

pub(crate) type Loaded = Result<LoadedScene, String>;

pub(crate) struct LoadedScene {
    pub model: FemModel,
    pub steps: Vec<Vec<StepResult>>,
    pub source: ResultSource,
}

/// Installed together with the results, independent of any pending request.
pub(crate) struct ResultSource {
    pub files: FrameFiles,
    pub mesh_label: String,
}

impl ResultSource {
    pub fn label(&self, index: usize) -> Option<String> {
        let file = self.files.paths.get(index)?;
        let name = file.file_name()?.to_string_lossy();
        let kind = match file.extension().and_then(|ext| ext.to_str()) {
            Some(ext) if ext.eq_ignore_ascii_case("vtu") => "VTU",
            Some(ext) if ext.eq_ignore_ascii_case("pvtu") => "PVTU",
            Some(ext) if ext.eq_ignore_ascii_case("frd") => "FRD",
            _ => "RES",
        };
        let ranks = if self.files.ranks > 1 {
            format!(" ({} MPI ranks)", self.files.ranks)
        } else {
            String::new()
        };
        Some(format!("{kind}: {name}{ranks}\n{}", self.mesh_label))
    }

    pub fn mesh_file(path: &Path) -> String {
        format!("MSH: {}", path.file_name().unwrap_or_default().to_string_lossy())
    }

    #[cfg(test)]
    pub fn fixture(name: &str) -> Self {
        Self {
            files: FrameFiles { paths: vec![name.into()], ranks: 1 },
            mesh_label: "Mesh: included in result".into(),
        }
    }
}

/// The UI owns the slot. A worker holds only a weak reference, so cancellation
/// and supersession both stop the reader at the next progress callback.
#[derive(Default)]
pub(crate) struct LoadProgress(Arc<Mutex<Option<FrameProgress>>>);

impl LoadProgress {
    pub fn reporter(&self) -> impl FnMut(FrameProgress) -> Result<(), String> + use<> {
        let reader = Arc::downgrade(&self.0);
        move |frame| {
            let slot = reader.upgrade().ok_or("Result loading cancelled")?;
            *slot.lock().map_err(|_| "Result progress unavailable")? = Some(frame);
            Ok(())
        }
    }

    pub fn current(&self) -> Option<FrameProgress> {
        *self.0.lock().ok()?
    }
}

pub(crate) enum MeshInput {
    File(PathBuf),
    // A preview reuses its exact mesh and source label when expanding the series.
    Snapshot(FemMesh, String),
}

pub(crate) enum ResultInput {
    Vtk {
        path: PathBuf,
        frames: FrameSelection,
    },
    WithMesh {
        path: PathBuf,
        mesh: MeshInput,
        frames: FrameSelection,
    },
}

impl ResultInput {
    #[cfg(test)]
    pub fn load(self) -> Loaded {
        self.load_with_progress(|_| Ok(()))
    }

    fn load_with_progress(
        self,
        progress: impl FnMut(FrameProgress) -> Result<(), String>,
    ) -> Loaded {
        match self {
            Self::Vtk { path, frames } => {
                let (scene, files) =
                    hecmw::vtk_scene::try_load_scene_frames_with_files(&path, frames, progress)?;
                Ok(LoadedScene {
                    model: scene.model,
                    steps: scene.steps,
                    source: ResultSource { files, mesh_label: "Mesh: included in result".into() },
                })
            }
            Self::WithMesh { path, mesh, frames } => {
                let (mesh, mesh_label) = match mesh {
                    MeshInput::File(path) => (
                        hecmw::load_mesh_file(&path).map_err(|e| e.to_string())?,
                        ResultSource::mesh_file(&path),
                    ),
                    MeshInput::Snapshot(mesh, label) => (mesh, label),
                };
                let (steps, files) = if path
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("frd"))
                {
                    let steps = hecmw::load_frd_file(
                        &path,
                        &mesh.nodes.iter().map(|n| n.id).collect::<Vec<_>>(),
                    )
                    .map_err(|e| e.to_string())?;
                    let files = FrameFiles { paths: vec![path; steps.len()], ranks: 1 };
                    (steps, files)
                } else {
                    hecmw::result_series::try_load_mesh_result_frames_with_files(
                        &path, &mesh, frames, progress,
                    )?
                };
                Ok(LoadedScene {
                    source: ResultSource { files, mesh_label },
                    model: FemModel::single_mesh("Result mesh", mesh),
                    steps: vec![steps],
                })
            }
        }
    }
}

pub(crate) struct ResultLoadTask {
    receiver: Mutex<mpsc::Receiver<Loaded>>,
    pub progress: LoadProgress,
}

impl ResultLoadTask {
    pub fn spawn(input: ResultInput) -> Result<Self, String> {
        let (tx, rx) = mpsc::channel();
        let progress = LoadProgress::default();
        let report = progress.reporter();
        std::thread::Builder::new()
            .name("bevyistr-result-reader".into())
            .spawn(move || {
                let loaded = input.load_with_progress(report);
                let _ = tx.send(loaded);
            })
            .map_err(|e| format!("Could not start result reader: {e}"))?;
        Ok(Self {
            receiver: Mutex::new(rx),
            progress,
        })
    }

    /// None means still loading. Every terminal reply is validated before the
    /// UI can replace its current geometry, values or timeline.
    pub fn poll(&self) -> Option<Loaded> {
        let receiver = match self.receiver.lock() {
            Ok(receiver) => receiver,
            Err(_) => return Some(Err("Result reader state unavailable".into())),
        };
        match receiver.try_recv() {
            Ok(loaded) => Some(loaded.and_then(validate_scene)),
            Err(mpsc::TryRecvError::Empty) => None,
            Err(mpsc::TryRecvError::Disconnected) => {
                Some(Err("Result reader stopped unexpectedly".into()))
            }
        }
    }

    #[cfg(test)]
    pub(crate) fn from_receiver(receiver: mpsc::Receiver<Loaded>) -> Self {
        Self {
            receiver: Mutex::new(receiver),
            progress: LoadProgress::default(),
        }
    }
}

fn validate_scene(scene: LoadedScene) -> Loaded {
    let count = scene
        .steps
        .first()
        .filter(|steps| !steps.is_empty())
        .ok_or("No result steps")?
        .len();
    if scene.source.files.paths.len() != count {
        return Err("Result files and frame count disagree".into());
    }
    if scene.model.meshes.len() != scene.steps.len() {
        return Err("Result geometry and piece count disagree".into());
    }
    if scene.steps.iter().any(|steps| steps.len() != count) {
        return Err("Result pieces have different frame counts".into());
    }
    if scene
        .steps
        .iter()
        .flatten()
        .any(|step| step.fields.is_empty())
    {
        return Err("No display fields in a result frame".into());
    }
    Ok(scene)
}

#[cfg(test)]
#[path = "result_loading_tests.rs"]
mod tests;
