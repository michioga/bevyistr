//! Link an original job to the mesh loaded by Open Project. The editable
//! export destination remains independent of every original run.
use super::*;
use hecmw::original_project::OriginalProject;
use std::path::Path;

pub(super) struct OriginalRun {
    path: PathBuf,
    mesh: PathBuf,
    version: u64,
    source: Result<OriginalProject, String>,
    output: Option<OriginalOutput>,
}

struct OriginalOutput {
    write_res: bool,
    dump_only: bool,
}

impl FrontistrRunState {
    pub(crate) fn remember_original(
        &mut self,
        path: PathBuf,
        content: &hecmw::HecmwCtrlContent,
        partition: Option<&fem_core::FrontistrPartitionSettings>,
        mesh: &Path,
        current_version: u64,
    ) {
        let source = OriginalProject::capture(&path, content, partition).map_err(|e| e.to_string());
        self.original = Some(OriginalRun {
            path,
            mesh: mesh.to_owned(),
            version: current_version.saturating_add(1),
            source,
            output: None,
        });
    }

    pub(crate) fn original_loaded(&mut self, version: u64, data: &hecmw::CntData) {
        if let Some(job) = &mut self.original
            && job.version == version
        {
            job.output = Some(OriginalOutput {
                write_res: data.output.write_res.enabled,
                dump_only: data.solver.as_ref().is_some_and(|s| {
                    s.exit_after_matrix_dump
                        && s.matrix_dump_format != fem_core::MatrixDumpFormat::None
                }),
            });
        }
    }

    pub(super) fn original_available(&self, version: u64, status: Option<&MeshLoadStatus>) -> bool {
        self.original.as_ref().is_some_and(|job| {
            job.version == version
                && job.output.is_some()
                && status
                    .is_some_and(|s| s.error.is_none() && s.last_path.as_ref() == Some(&job.mesh))
        })
    }

    pub(super) fn choose_original_run(&mut self, version: u64) {
        let Some(job) = &self.original else { return };
        let source = match &job.source {
            Ok(source) => source,
            Err(error) => {
                self.report_error(
                    SolverRunPhase::Blocked,
                    format!("Cannot run original project: {error}"),
                );
                return;
            }
        };
        let mode = source
            .partition()
            .map_or_else(|| "Direct".to_owned(), |(_, n)| format!("MPI, {n} ranks"));
        let choice = rfd::MessageDialog::new()
            .set_title("Run Original Project?")
            .set_description(format!(
                "{}\n\n{mode} from the original control files. All edits in bevyistr are ignored.\n\nChoose a parent folder for a new copy. Only run trusted projects.",
                job.path.display()
            ))
            .set_buttons(rfd::MessageButtons::OkCancel)
            .show();
        if choice != rfd::MessageDialogResult::Ok {
            return;
        }
        let mut dialog =
            rfd::FileDialog::new().set_title("Choose parent folder for a new original run");
        if let Some(previous) = self.last_output_directory().filter(|p| p.is_dir()) {
            dialog = dialog.set_directory(previous);
        }
        if let Some(parent) = dialog.pick_folder()
            && let Err(error) = self.start_original(version, &parent)
        {
            self.report_error(
                SolverRunPhase::Blocked,
                format!("Original project not started: {error}"),
            );
        }
    }

    pub(super) fn start_original(&mut self, version: u64, parent: &Path) -> Result<(), String> {
        if self.is_running() {
            return Err("FrontISTR is already running.".into());
        }
        let job = self
            .original
            .as_ref()
            .filter(|job| job.version == version)
            .ok_or("Reopen the original project before running.")?;
        let output = job
            .output
            .as_ref()
            .ok_or("Original project has not finished loading.")?;
        let source = job.source.as_ref().map_err(String::clone)?;
        let dir = source
            .stage(parent)
            .map_err(|e| format!("Could not copy project: {e}"))?;
        let target = FrontistrProjectTarget {
            directory: dir.path().to_owned(),
            stem: crate::run_output::project_stem(Some(&job.mesh)),
        };
        let mut config = self.process_config(&target, output.dump_only);
        config.control_settings = source.control().clone();
        config.launch_mode = SolverLaunchMode::Direct;
        if let Some((prefix, ranks)) = source.partition() {
            config.launch_mode = SolverLaunchMode::Mpi;
            config.mpi_ranks = ranks;
            config.prepared_partition_prefix = Some(prefix.to_owned());
        }
        let mesh_file = dir.path().join(source.mesh_path());
        self.start_config(version, config, output.write_res)?;
        if let Some(results) = &mut self.results_source {
            results.mesh_file = mesh_file;
        }
        self.original_directory = Some(dir.path().to_owned());
        self.preflight.clear();
        self.message = format!("Running original files in {}", dir.keep().display());
        Ok(())
    }
}
