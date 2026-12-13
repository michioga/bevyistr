//! Result I/O and worker completion, independent of dialogs and ECS/UI updates.
use fem_core::{FemMesh, FemModel};
use hecmw::{
    result_series::{FrameProgress, FrameSelection},
    vtk_scene::ResultScene,
};
use std::{
    path::PathBuf,
    sync::{Arc, Mutex, mpsc},
};

pub(crate) type Loaded = Result<ResultScene, String>;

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
    Current(FemMesh),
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
                hecmw::vtk_scene::try_load_scene_frames(&path, frames, progress)
            }
            Self::WithMesh { path, mesh, frames } => {
                let mesh = match mesh {
                    MeshInput::File(path) => {
                        hecmw::load_mesh_file(path).map_err(|e| e.to_string())?
                    }
                    MeshInput::Current(mesh) => mesh,
                };
                let steps = if path
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("frd"))
                {
                    hecmw::load_frd_file(
                        &path,
                        &mesh.nodes.iter().map(|n| n.id).collect::<Vec<_>>(),
                    )
                    .map_err(|e| e.to_string())?
                } else {
                    hecmw::result_series::try_load_mesh_result_frames(
                        &path, &mesh, frames, progress,
                    )?
                };
                Ok(ResultScene {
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

fn validate_scene(scene: ResultScene) -> Loaded {
    let count = scene
        .steps
        .first()
        .filter(|steps| !steps.is_empty())
        .ok_or("No result steps")?
        .len();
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
