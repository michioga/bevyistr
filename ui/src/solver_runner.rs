//! Asynchronous FrontISTR process execution and its Solve-page controls.
//!
//! The process is deliberately kept outside Bevy's main thread.  A successful
//! export or first Run establishes the working directory and project stem;
//! Run writes the current model/setup before starting `fistr1` there.

use crate::{ButtonInteraction, InteractionButton};
use crate::layout::{SidebarPage, SidebarPageContent};
use crate::app_settings::{AppSettingsText, SolverPreferences};
use crate::solver_process::{
    ProcessOutputStream, RuntimeEnvironment, SolverLaunchMode, SolverProcessConfig,
    SolverProcessEvent, SolverProcessHandle, spawn_solver_process,
};
use crate::ui_font::{ButtonIcon, button_icon_scene, button_text_scene};
use bevy::{prelude::*, scene::Scene};
use fem_core::{AnalysisSetup, FemModel, MeshLoadStatus};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::time::{Duration, Instant};

#[path = "mpi_tools_ui.rs"]
mod mpi_tools_ui;
#[path = "original_project.rs"]
mod original_project;
pub(crate) use mpi_tools_ui::{update_mpi_partition, update_mpi_tools};

const PANEL_BORDER: Color = Color::srgba(0.34, 0.40, 0.44, 0.72);
const TEXT_MAIN: Color = Color::srgb(0.88, 0.92, 0.94);
const TEXT_MUTED: Color = Color::srgb(0.58, 0.66, 0.70);
const BUTTON_NORMAL: Color = Color::srgba(0.10, 0.12, 0.14, 0.94);
const BUTTON_HOVERED: Color = Color::srgba(0.18, 0.22, 0.24, 0.96);
const BUTTON_PRESSED: Color = Color::srgb(0.22, 0.55, 0.66);
const BUTTON_ACTIVE: Color = Color::srgb(0.18, 0.45, 0.55);
const BUTTON_DISABLED: Color = Color::srgba(0.08, 0.09, 0.10, 0.72);
const RUN_NORMAL: Color = Color::srgb(0.10, 0.32, 0.18);
const RUN_HOVERED: Color = Color::srgb(0.14, 0.48, 0.24);
const STOP_NORMAL: Color = Color::srgb(0.38, 0.12, 0.12);
const STOP_HOVERED: Color = Color::srgb(0.52, 0.16, 0.16);
const MAX_LOG_LINES: usize = 14;
const MAX_LOG_CHARS: usize = 240;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FrontistrProjectTarget {
    pub(crate) directory: PathBuf,
    pub(crate) stem: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SolverRunPhase {
    Idle,
    Ready,
    Blocked,
    Running,
    Succeeded,
    ResultError,
    Failed,
    Stopped,
}

impl SolverRunPhase {
    fn label(self) -> &'static str {
        match self {
            Self::Idle => "Idle",
            Self::Ready => "Ready",
            Self::Blocked => "Blocked",
            Self::Running => "Running",
            Self::Succeeded => "Completed",
            Self::ResultError => "Result read failed",
            Self::Failed => "Failed",
            Self::Stopped => "Stopped",
        }
    }
}

#[derive(Debug)]
enum PrepareInputsError {
    Validation(hecmw::FrontistrValidationReport),
    Other(String),
}

impl From<String> for PrepareInputsError {
    fn from(message: String) -> Self {
        Self::Other(message)
    }
}

#[derive(Resource)]
pub(crate) struct FrontistrRunState {
    pub(crate) preflight: crate::preflight_ui::PreflightFeedback,
    executable: PathBuf,
    runtime_environment: RuntimeEnvironment,
    detected_runtime: Option<String>,
    launch_mode: SolverLaunchMode,
    mpi_ranks: u16,
    openmp_threads: u16,
    mpi_launcher: Option<PathBuf>,
    partitioner: Option<PathBuf>,
    last_output_directory: Option<PathBuf>,
    log_path: Option<PathBuf>,
    project: Option<FrontistrProjectTarget>,
    original: Option<original_project::OriginalRun>,
    original_directory: Option<PathBuf>,
    phase: SolverRunPhase,
    message: String,
    log_lines: VecDeque<String>,
    started_at: Option<Instant>,
    elapsed: Duration,
    process: Option<SolverProcessHandle>,
    stop_requested: bool,
    results_source: Option<crate::run_results::RunResultSource>,
    auto_load_results: bool,
    dump_only: bool,
    control_settings: fem_core::FrontistrControlSettings,
    prepared_partition_prefix: Option<String>,
}

impl Default for FrontistrRunState {
    fn default() -> Self {
        let executable = std::env::var_os("FRONTISTR_EXECUTABLE")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("fistr1"));
        let launch_mode = match std::env::var("FRONTISTR_LAUNCH_MODE") {
            Ok(value) if value.eq_ignore_ascii_case("mpi") => SolverLaunchMode::Mpi,
            _ => SolverLaunchMode::Direct,
        };
        let mpi_ranks = std::env::var("FRONTISTR_MPI_RANKS")
            .ok()
            .and_then(|value| value.parse::<u16>().ok())
            .filter(|ranks| (1..=4096).contains(ranks))
            .unwrap_or(4);
        let openmp_threads = std::env::var("FRONTISTR_OPENMP_THREADS")
            .ok()
            .and_then(|value| value.parse::<u16>().ok())
            .filter(|threads| (1..=4096).contains(threads))
            .unwrap_or(1);
        Self {
            preflight: Default::default(),
            executable,
            runtime_environment: RuntimeEnvironment::detect(),
            detected_runtime: None,
            launch_mode,
            mpi_ranks,
            openmp_threads,
            mpi_launcher: std::env::var_os("FRONTISTR_MPI_LAUNCHER").map(PathBuf::from),
            partitioner: std::env::var_os("FRONTISTR_PARTITIONER").map(PathBuf::from),
            last_output_directory: None,
            log_path: None,
            project: None,
            original: None,
            original_directory: None,
            phase: SolverRunPhase::Idle,
            message: "Press Run FrontISTR to choose an output folder and start.".to_string(),
            log_lines: VecDeque::new(),
            started_at: None,
            elapsed: Duration::ZERO,
            process: None,
            stop_requested: false,
            results_source: None,
            auto_load_results: true,
            dump_only: false,
            control_settings: Default::default(),
            prepared_partition_prefix: None,
        }
    }
}

impl FrontistrRunState {
    pub(crate) fn from_preferences(prefs: &SolverPreferences) -> Self {
        Self {
            executable: prefs.executable.clone(),
            partitioner: prefs.partitioner.clone(),
            mpi_launcher: prefs.mpi_launcher.clone(),
            launch_mode: prefs.launch_mode,
            mpi_ranks: prefs.mpi_ranks,
            openmp_threads: prefs.openmp_threads,
            last_output_directory: prefs.last_output_directory.clone(),
            ..default()
        }
    }

    pub(crate) fn preferences(&self) -> SolverPreferences {
        SolverPreferences {
            executable: self.executable.clone(),
            partitioner: self.partitioner.clone(),
            mpi_launcher: self.mpi_launcher.clone(),
            launch_mode: self.launch_mode,
            mpi_ranks: self.mpi_ranks,
            openmp_threads: self.openmp_threads,
            last_output_directory: self.last_output_directory.clone(),
        }
    }

    pub(crate) fn last_output_directory(&self) -> Option<&std::path::Path> {
        self.last_output_directory.as_deref()
    }

    pub(crate) fn phase(&self) -> SolverRunPhase {
        self.phase
    }

    pub(crate) fn is_running(&self) -> bool {
        self.phase == SolverRunPhase::Running
    }

    pub(crate) fn completed_results(&self) -> Option<&crate::run_results::RunResultSource> {
        if self.auto_load_results
            && matches!(
                self.phase,
                SolverRunPhase::Succeeded | SolverRunPhase::ResultError
            )
        {
            self.results_source.as_ref()
        } else {
            None
        }
    }

    // A read failure keeps the run snapshot available for a retry. The model
    // and the last valid display are left intact by the result loader.
    pub(crate) fn result_read_finished(&mut self, success: bool) {
        if success {
            self.phase = SolverRunPhase::Succeeded;
            self.message =
                "FrontISTR finished. Results loaded. Review convergence in the solver log.".into();
        } else {
            self.phase = SolverRunPhase::ResultError;
            self.message = "Solver finished but results could not be read. Check the log.".into();
        }
    }

    pub(crate) fn register_export(&mut self, directory: PathBuf, stem: String) {
        self.results_source = None;
        self.last_output_directory = Some(directory.clone());
        self.original_directory = None;
        self.project = Some(FrontistrProjectTarget { directory, stem });
        if !self.is_running() {
            self.phase = SolverRunPhase::Ready;
            self.message = "Export is current; ready to run FrontISTR.".to_string();
        }
    }

    pub(crate) fn clear_export_target(&mut self) {
        self.results_source = None;
        self.control_settings = Default::default();
        self.prepared_partition_prefix = None;
        self.project = None;
        self.original = None;
        self.original_directory = None;
        if self.is_running() {
            return;
        }
        self.phase = SolverRunPhase::Idle;
        self.message = "Press Run FrontISTR to choose an output folder and start.".to_string();
        self.log_lines.clear();
        self.elapsed = Duration::ZERO;
    }

    pub(crate) fn project(&self) -> Option<&FrontistrProjectTarget> {
        self.project.as_ref()
    }

    fn set_executable(&mut self, executable: PathBuf) {
        if !self.is_running() {
            self.executable = executable;
            self.detected_runtime = None;
            self.message = "FrontISTR executable selected.".to_string();
        }
    }

    fn set_launch_mode(&mut self, mode: SolverLaunchMode) {
        if self.is_running() {
            return;
        }
        self.launch_mode = mode;
        self.message = match mode {
            SolverLaunchMode::Direct => "Direct launch selected (one process).".to_string(),
            SolverLaunchMode::Mpi => {
                format!("MPI launch selected ({} ranks).", self.mpi_ranks)
            }
        };
    }

    pub(crate) fn adopt_project(&mut self, staged: Self, domains: Option<u16>) {
        self.original = staged.original;
        self.use_project_launch(staged.launch_mode == SolverLaunchMode::Mpi, domains);
    }

    pub(crate) fn use_project_launch(&mut self, distributed: bool, domains: Option<u16>) {
        if self.is_running() {
            return;
        }
        // Only fstrMSH defines the solver input. part_out can also be DIST
        // when the project runs on the entire mesh.
        if distributed {
            if let Some(ranks) = domains {
                self.mpi_ranks = ranks;
            }
            self.set_launch_mode(SolverLaunchMode::Mpi);
        } else {
            self.set_launch_mode(SolverLaunchMode::Direct);
        }
    }

    fn adjust_mpi_ranks(&mut self, delta: i16) {
        if self.is_running() {
            return;
        }
        self.mpi_ranks = (i32::from(self.mpi_ranks) + i32::from(delta)).clamp(1, 4096) as u16;
        self.message = format!("MPI process count set to {} ranks.", self.mpi_ranks);
    }

    fn adjust_openmp_threads(&mut self, delta: i16) {
        if self.is_running() {
            return;
        }
        self.openmp_threads = (i32::from(self.openmp_threads) + i32::from(delta)).clamp(1, 4096) as u16;
        self.message = format!("OpenMP thread count set to {}.", self.openmp_threads);
    }

    fn launch_label(&self) -> String {
        match self.launch_mode {
            SolverLaunchMode::Direct => "Direct (1 process)".to_string(),
            SolverLaunchMode::Mpi => {
                let launcher = self
                    .mpi_launcher
                    .as_ref()
                    .map(|path| path.display().to_string())
                    .unwrap_or_else(|| "auto: match solver MPI".to_string());
                format!("MPI ({} ranks, {launcher})", self.mpi_ranks)
            }
        }
    }

    fn report_error(&mut self, phase: SolverRunPhase, message: impl Into<String>) {
        self.phase = phase;
        self.message = message.into();
        self.started_at = None;
        self.elapsed = Duration::ZERO;
    }

    /// The picker is injected so cancel/first-run behavior can be tested
    /// without native dialogs or launching a solver.
    fn prepare_inputs(
        &mut self,
        model: &FemModel,
        setup: &AnalysisSetup,
        stem: &str,
        pick: impl FnOnce(Option<&std::path::Path>) -> Option<PathBuf>,
    ) -> Result<bool, PrepareInputsError> {
        if self.is_running() {
            return Err(PrepareInputsError::Other("FrontISTR is already running.".into()));
        }
        let validation = hecmw::validate_frontistr_project(model, setup);
        if validation.has_errors() {
            return Err(PrepareInputsError::Validation(validation));
        }
        let target = match self.project().cloned() {
            Some(target) => target,
            None => {
                let Some(directory) = pick(self.last_output_directory()) else {
                    self.message = "Run cancelled: no output folder selected. Press Run to try again.".into();
                    return Ok(false);
                };
                FrontistrProjectTarget {
                    directory,
                    stem: stem.to_string(),
                }
            }
        };
        let prepared_partition_prefix = if self.launch_mode == SolverLaunchMode::Mpi {
            let prefix = crate::solver_process::new_partition_prefix(self.mpi_ranks)?;
            hecmw::write_parallel_frontistr_project(
                &target.directory, &target.stem, model, setup, &prefix, self.mpi_ranks,
            )
            .map_err(|error| format!("Could not write MPI solver input: {error}"))?;
            Some(prefix)
        } else {
            hecmw::write_frontistr_project(&target.directory, &target.stem, model, setup)
                .map_err(|error| format!("Could not write solver input: {error}"))?;
            None
        };
        self.register_export(target.directory, target.stem);
        self.control_settings = setup.frontistr_control.clone();
        self.prepared_partition_prefix = prepared_partition_prefix;
        Ok(true)
    }

    fn start(&mut self, model_version: u64, setup: &AnalysisSetup) -> Result<(), String> {
        let target = self
            .project
            .as_ref()
            .ok_or_else(|| "Choose an output folder before starting FrontISTR.".to_string())?;
        if self.is_running() {
            return Err("FrontISTR is already running.".to_string());
        }
        let dump_only = setup.solver.exit_after_matrix_dump
            && setup.solver.matrix_dump_format != fem_core::MatrixDumpFormat::None;
        let mut config = self.process_config(target, dump_only);
        config.resume_heat = setup.solver.analysis_type == fem_core::AnalysisType::Heat
            && setup.solver.restart.is_some_and(|r| r.resumes());
        config.frequency_modes = setup
            .solver
            .frequency
            .as_ref()
            .map(|_| setup.solver.eigen.mode_count);
        config.prepared_partition_prefix = self.prepared_partition_prefix.take();
        self.start_config(model_version, config, setup.output.write_res.enabled)
    }

    fn process_config(
        &self,
        target: &FrontistrProjectTarget,
        dump_only: bool,
    ) -> SolverProcessConfig {
        SolverProcessConfig {
            resume_heat: false,
            frequency_modes: None,
            dump_only,
            executable: self.executable.clone(),
            project_stem: target.stem.clone(),
            control_settings: self.control_settings.clone(),
            prepared_partition_prefix: None,
            partitioner: self.partitioner.clone(),
            working_directory: target.directory.clone(),
            environment: self.runtime_environment.clone(),
            launch_mode: self.launch_mode,
            mpi_ranks: self.mpi_ranks,
            openmp_threads: self.openmp_threads,
            mpi_launcher: self.mpi_launcher.clone(),
        }
    }

    fn start_config(
        &mut self,
        model_version: u64,
        config: SolverProcessConfig,
        write_res: bool,
    ) -> Result<(), String> {
        let dump_only = config.dump_only;
        let auto_load_results = write_res && !dump_only;
        let mut results_source = if auto_load_results {
            Some(
                crate::run_results::RunResultSource::capture_with_subdirectories(
                    &config.working_directory,
                    &config.project_stem,
                    &config.control_settings.result_header(&config.project_stem),
                    if config.launch_mode == SolverLaunchMode::Mpi {
                        config.mpi_ranks
                    } else {
                        1
                    },
                    model_version,
                    config.control_settings.subdirectory_limit(),
                )?,
            )
        } else {
            None
        };
        let control = config.control_settings.clone();
        let process = spawn_solver_process(config)?;
        self.control_settings = control;
        if let Some(source) = &mut results_source {
            source.partition_prefix = process.partition_prefix.clone();
        }
        self.phase = SolverRunPhase::Running;
        self.detected_runtime = None;
        self.message = "Preparing FrontISTR run...".to_string();
        self.log_lines.clear();
        self.started_at = Some(Instant::now());
        self.elapsed = Duration::ZERO;
        self.log_path = Some(process.log_path().to_owned());
        self.process = Some(process);
        self.stop_requested = false;
        self.results_source = results_source;
        self.auto_load_results = auto_load_results;
        self.dump_only = dump_only;
        Ok(())
    }

    fn request_stop(&mut self) {
        if !self.is_running() || self.stop_requested {
            return;
        }
        if let Some(process) = &self.process {
            process.request_stop();
        }
        self.stop_requested = true;
        self.message = "Stopping FrontISTR...".to_string();
    }

    fn poll(&mut self) {
        if self.is_running() {
            if let Some(started_at) = self.started_at {
                self.elapsed = started_at.elapsed();
            }
        }

        let pending = self
            .process
            .as_ref()
            .map(SolverProcessHandle::poll)
            .unwrap_or_default();

        let mut terminal = false;
        for event in pending {
            match event {
                SolverProcessEvent::Runtime(label) => self.detected_runtime = Some(label),
                SolverProcessEvent::Stage(stage) => {
                    if !self.stop_requested {
                        self.message = stage;
                    }
                }
                SolverProcessEvent::Output(stream, line) => self.append_log(stream, line),
                SolverProcessEvent::SpawnFailed(error) => {
                    self.phase = SolverRunPhase::Failed;
                    self.message = error;
                    terminal = true;
                }
                SolverProcessEvent::Finished(code) => {
                    if code == Some(0) {
                        self.phase = SolverRunPhase::Succeeded;
                        self.message = if self.dump_only {
                            "FrontISTR exited with code 0. Check the run folder for matrix dumps."
                        } else {
                            "FrontISTR exited with code 0. Review solver output and results."
                        }
                        .to_string();
                    } else {
                        self.phase = SolverRunPhase::Failed;
                        self.message = match code {
                            Some(code) => format!("FrontISTR exited with code {code}."),
                            None => "FrontISTR ended without an exit code.".to_string(),
                        };
                    }
                    terminal = true;
                }
                SolverProcessEvent::Stopped => {
                    self.phase = SolverRunPhase::Stopped;
                    self.message = "FrontISTR was stopped by the user.".to_string();
                    terminal = true;
                }
            }
        }

        if terminal {
            if self.phase == SolverRunPhase::Succeeded {
                if self.dump_only {
                    self.results_source = None;
                } else if !self.auto_load_results {
                    self.message.push_str(" RES output was OFF: automatic result loading skipped. Use Open Results for any VTK output.");
                    self.results_source = None;
                } else if let Some(source) = &mut self.results_source {
                    if let Err(error) = source.finish() {
                        self.phase = SolverRunPhase::Failed;
                        self.message = format!("Result verification failed: {error}");
                        self.results_source = None;
                    } else if self.control_settings.binary_result == Some(true) {
                        self.message
                            .push_str(" Binary RES saved. Use Open Results for any VTK output.");
                        self.results_source = None;
                    }
                }
            }
            if let Some(started_at) = self.started_at.take() {
                self.elapsed = started_at.elapsed();
            }
            self.process = None;
            self.stop_requested = false;
        }
    }

    fn append_log(&mut self, stream: ProcessOutputStream, line: String) {
        let mut shortened = line.chars().take(MAX_LOG_CHARS).collect::<String>();
        if line.chars().count() > MAX_LOG_CHARS {
            shortened.push('…');
        }
        if matches!(stream, ProcessOutputStream::Stderr) {
            // HEC-MW also reports routine partition progress on stderr.
            shortened.insert_str(0, "stderr  ");
        }
        self.log_lines.push_back(shortened);
        while self.log_lines.len() > MAX_LOG_LINES {
            self.log_lines.pop_front();
        }
    }

    fn executable_label(&self) -> String {
        if self.executable.components().count() == 1 {
            format!("{} (PATH)", self.executable.display())
        } else {
            self.executable.display().to_string()
        }
    }

    fn environment_label(&self) -> String {
        self.detected_runtime
            .clone()
            .unwrap_or_else(|| self.runtime_environment.label())
    }

    fn project_label(&self) -> String {
        if let Some(directory) = &self.original_directory {
            return format!("Original copy: {}", directory.display());
        }
        self.project
            .as_ref()
            .map(|target| {
                target
                    .directory
                    .join(format!("{}.*", target.stem))
                    .display()
                    .to_string()
            })
            .unwrap_or_else(|| "Choose output folder on first Run".to_string())
    }

    fn status_label(&self) -> String {
        let elapsed = if matches!(
            self.phase,
            SolverRunPhase::Running
                | SolverRunPhase::Succeeded
                | SolverRunPhase::ResultError
                | SolverRunPhase::Failed
                | SolverRunPhase::Stopped
        ) && self.elapsed > Duration::ZERO
        {
            format!("  {:.1}s", self.elapsed.as_secs_f32())
        } else {
            String::new()
        };
        format!("Status: {}{elapsed}\n{}", self.phase.label(), self.message)
    }

    fn log_label(&self) -> String {
        let tail = if self.log_lines.is_empty() {
            "Solver output appears here.".to_string()
        } else {
            self.log_lines
                .iter()
                .cloned()
                .collect::<Vec<_>>()
                .join("\n")
        };
        match &self.log_path {
            Some(path) => format!("Full log: {}\n\n{tail}", path.display()),
            None => tail,
        }
    }
}

#[derive(Component, FromTemplate)]
pub(crate) struct SelectFrontistrExecutableButton;

#[derive(Component, Debug, Clone, Copy)]
pub(crate) struct SolverLaunchModeButton(pub(crate) SolverLaunchMode);

#[derive(Component, Debug, Clone, Copy)]
pub(crate) struct MpiRankAdjustButton(pub(crate) i16);

#[derive(Component, FromTemplate)]
pub(crate) struct MpiRankText;

#[derive(Component, FromTemplate)]
pub(crate) struct MpiRankControls;

#[derive(Component, Debug, Clone, Copy)]
pub(crate) struct OpenMpThreadAdjustButton(pub(crate) i16);

#[derive(Component, FromTemplate)]
pub(crate) struct OpenMpThreadText;

#[derive(Component, FromTemplate)]
pub(crate) struct OpenMpThreadControls;

#[derive(Component, FromTemplate)]
pub(crate) struct RunFrontistrButton;

#[derive(Component)]
pub(crate) struct RunOriginalProjectButton;

#[derive(Component, FromTemplate)]
pub(crate) struct StopFrontistrButton;

#[derive(Component, FromTemplate)]
pub(crate) struct FrontistrExecutableText;

#[derive(Component)]
pub(crate) struct FrontistrProjectText;

#[derive(Component)]
pub(crate) struct FrontistrStatusText;

#[derive(Component)]
pub(crate) struct FrontistrLogText;

pub(crate) fn spawn_solver_execution_ui(parent: &mut ChildSpawnerCommands) {
    let section = parent.target_entity();
    parent
        .commands()
        .spawn_scene(bsn! {
            Node {
                flex_direction: FlexDirection::Column,
                row_gap: px(5.0),
                margin: UiRect::top(px(6.0)),
                padding: UiRect::all(px(6.0)),
                border: UiRect::all(px(1.0)),
                border_radius: BorderRadius::all(px(5.0)),
            }
            BorderColor::all(Color::srgba(0.20, 0.48, 0.34, 0.62))
            Name::new("FrontistrExecutionPanel")
            Children [
                @execution_text("FRONTISTR EXECUTION", 9.5, Color::srgba(0.55, 0.88, 0.68, 0.94))
                --
                @execution_icon_button(ButtonIcon::Open, "Change fistr1 executable...", 10.5, TEXT_MAIN)
                Node { height: px(26.0) }
                BackgroundColor(BUTTON_NORMAL)
                BorderColor::all(PANEL_BORDER)
                SelectFrontistrExecutableButton
                Name::new("SelectFrontistrExecutableButton")
                --
                @execution_text(
                    "Executable: fistr1 (PATH)\nRuntime: detecting environment...\nLaunch: Direct (1 process)",
                    9.5,
                    TEXT_MUTED,
                )
                FrontistrExecutableText
                --
                Node { column_gap: px(5.0) }
                Children [
                    @launch_mode_button(SolverLaunchMode::Direct)
                    --
                    @launch_mode_button(SolverLaunchMode::Mpi)
                ]
                --
                @mpi_rank_row()
            ]
        })
        .insert((ChildOf(section), SidebarPageContent::page(SidebarPage::Solve)))
        .with_children(|panel| {
            let parent = panel.target_entity();
            mpi_tools_ui::spawn(panel);
            let mut commands = panel.commands();
            commands
                .spawn_scene(openmp_row())
                .insert(ChildOf(parent));
            commands
                .spawn_scene(execution_text("Execution preferences are saved automatically.", 9.0, TEXT_MUTED))
                .insert((ChildOf(parent), AppSettingsText));
            commands
                .spawn_scene(execution_text("Project: choose output folder on first Run", 9.5, TEXT_MUTED))
                .insert((ChildOf(parent), FrontistrProjectText));
            commands
                .spawn_scene(run_action_row())
                .insert(ChildOf(parent));
            commands
                .spawn_scene(execution_icon_button(ButtonIcon::Run, "Run Original Project...", 11.0, TEXT_MAIN))
                .insert((ChildOf(parent), RunOriginalProjectButton, Name::new("RunOriginalProjectButton"),
                    BackgroundColor(BUTTON_NORMAL), BorderColor::all(PANEL_BORDER)));
            commands
                .spawn_scene(execution_text(
                    "Open Project first. Original runs a copy of the files on disk and ignores edits in bevyistr.",
                    9.5, TEXT_MUTED,
                ))
                .insert(ChildOf(parent));
            commands
                .spawn_scene(execution_text(
                    "Status: Idle\nPress Run FrontISTR to choose an output folder and start.",
                    10.0,
                    TEXT_MAIN,
                ))
                .insert((ChildOf(parent), FrontistrStatusText));
            crate::solve_results_ui::spawn_results_handoff(panel);
            let mut commands = panel.commands();
            commands
                .spawn_scene(execution_text(
                    "Run writes inputs to the output folder, then starts analysis. MPI partitions first. Output appears below and is also saved to a log file. Stop cancels analysis.",
                    9.5,
                    TEXT_MUTED,
                ))
                .insert(ChildOf(parent));
            commands
                .spawn_scene(execution_text("Solver output appears here.", 9.0, Color::srgba(0.58, 0.72, 0.62, 0.88)))
                .insert((ChildOf(parent), FrontistrLogText));
        });
}

fn execution_text(label: &'static str, size: f32, color: Color) -> impl Scene {
    bsn! {
        Text::new(label)
        TextFont { font_size: FontSize::Px(size) }
        TextColor(color)
    }
}

pub(crate) fn execution_icon_button(
    icon: ButtonIcon,
    label: &'static str,
    size: f32,
    color: Color,
) -> impl Scene {
    bsn! {
        InteractionButton
        Node {
            height: px(28.0),
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            border: UiRect::all(px(1.0)),
            border_radius: BorderRadius::all(px(5.0)),
        }
        Children [
            @button_icon_scene(icon, size, color)
            --
            @button_text_scene(label, size, color)
        ]
    }
}

fn execution_small_button(label: &'static str, size: f32) -> impl Scene {
    bsn! {
        InteractionButton
        Node {
            height: px(24.0),
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            border: UiRect::all(px(1.0)),
            border_radius: BorderRadius::all(px(4.0)),
        }
        BackgroundColor(BUTTON_NORMAL)
        BorderColor::all(PANEL_BORDER)
        Children [ @execution_text(label, size, TEXT_MAIN) ]
    }
}

fn launch_mode_button(mode: SolverLaunchMode) -> impl Scene {
    bsn! {
        @execution_small_button(mode.label(), 10.0)
        Node { flex_grow: 1.0 }
        ~{SolverLaunchModeButton(mode)}
        Name::new(format!("SolverLaunchMode_{}", mode.label()))
    }
}

fn count_text(count: &'static str) -> impl Scene {
    bsn! {
        @execution_text(count, 10.5, TEXT_MAIN)
        Node {
            width: px(48.0),
            height: px(24.0),
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            border: UiRect::all(px(1.0)),
            border_radius: BorderRadius::all(px(4.0)),
        }
        BorderColor::all(PANEL_BORDER)
    }
}

fn count_button(label: &'static str) -> impl Scene {
    bsn! {
        @execution_small_button(label, 12.0)
        Node { width: px(34.0) }
    }
}

fn mpi_rank_row() -> impl Scene {
    bsn! {
        Node { align_items: AlignItems::Center, column_gap: px(5.0) }
        MpiRankControls
        Name::new("MpiRankControls")
        Children [
            @execution_text("MPI ranks", 10.0, TEXT_MUTED)
            Node { flex_grow: 1.0 }
            --
            @count_button("-")
            ~{MpiRankAdjustButton(-1)}
            Name::new("DecreaseMpiRanks")
            --
            @count_text("4")
            MpiRankText
            --
            @count_button("+")
            ~{MpiRankAdjustButton(1)}
            Name::new("IncreaseMpiRanks")
        ]
    }
}

fn openmp_row() -> impl Scene {
    bsn! {
        Node { align_items: AlignItems::Center, column_gap: px(5.0) }
        OpenMpThreadControls
        Name::new("OpenMpThreadControls")
        Children [
            @execution_text("OpenMP threads (-t)", 10.0, TEXT_MUTED)
            Node { flex_grow: 1.0 }
            --
            @count_text("1")
            OpenMpThreadText
            --
            @count_button("-")
            ~{OpenMpThreadAdjustButton(-1)}
            --
            @count_button("+")
            ~{OpenMpThreadAdjustButton(1)}
        ]
    }
}

fn run_action_row() -> impl Scene {
    bsn! {
        Node { column_gap: px(6.0) }
        Children [
            @execution_icon_button(ButtonIcon::Run, "Run FrontISTR", 11.0, Color::srgb(0.75, 0.97, 0.80))
            Node { flex_grow: 1.0 }
            BackgroundColor(BUTTON_DISABLED)
            BorderColor::all(Color::srgb(0.15, 0.50, 0.28))
            RunFrontistrButton
            Name::new("RunFrontistrButton")
            --
            @execution_icon_button(ButtonIcon::Stop, "Stop", 11.0, Color::srgb(0.98, 0.76, 0.76))
            Node { width: px(72.0) }
            BackgroundColor(BUTTON_DISABLED)
            BorderColor::all(Color::srgb(0.48, 0.18, 0.18))
            StopFrontistrButton
            Name::new("StopFrontistrButton")
        ]
    }
}

pub(crate) fn select_frontistr_executable_system(
    mut state: ResMut<FrontistrRunState>,
    mut buttons: Query<
        (Ref<ButtonInteraction>, &mut BackgroundColor, &mut BorderColor),
        With<SelectFrontistrExecutableButton>,
    >,
) {
    for (interaction, mut background, mut border) in &mut buttons {
        let enabled = !state.is_running();
        if enabled && *interaction == ButtonInteraction::Pressed && interaction.is_changed() {
            let dialog = rfd::FileDialog::new().set_title("Choose FrontISTR executable");
            #[cfg(windows)]
            let dialog = dialog.add_filter("FrontISTR executable", &["exe"]);
            let dialog = dialog.add_filter("All files", &["*"]);
            if let Some(path) = dialog.pick_file() {
                state.set_executable(path);
            }
        }
        *background = BackgroundColor(ordinary_button_color(*interaction, enabled));
        *border = BorderColor::all(PANEL_BORDER);
    }
}

pub(crate) fn solver_launch_mode_button_system(
    mut state: ResMut<FrontistrRunState>,
    mut buttons: Query<
        (
            Ref<ButtonInteraction>,
            &mut BackgroundColor,
            &mut BorderColor,
            &SolverLaunchModeButton,
        ),
        With<SolverLaunchModeButton>,
    >,
) {
    for (interaction, mut background, mut border, button) in &mut buttons {
        let enabled = !state.is_running();
        if enabled && *interaction == ButtonInteraction::Pressed && interaction.is_changed() {
            state.set_launch_mode(button.0);
        }
        let active = state.launch_mode == button.0;
        *background = BackgroundColor(if !enabled {
            BUTTON_DISABLED
        } else if active {
            match *interaction {
                ButtonInteraction::Pressed => BUTTON_PRESSED,
                ButtonInteraction::Hovered | ButtonInteraction::None => BUTTON_ACTIVE,
            }
        } else {
            ordinary_button_color(*interaction, true)
        });
        *border = BorderColor::all(PANEL_BORDER);
    }
}

pub(crate) fn mpi_rank_adjust_button_system(
    mut state: ResMut<FrontistrRunState>,
    mut buttons: Query<
        (
            Ref<ButtonInteraction>,
            &mut BackgroundColor,
            &mut BorderColor,
            &MpiRankAdjustButton,
        ),
        With<MpiRankAdjustButton>,
    >,
) {
    for (interaction, mut background, mut border, button) in &mut buttons {
        let enabled = state.launch_mode == SolverLaunchMode::Mpi && !state.is_running();
        if enabled && *interaction == ButtonInteraction::Pressed && interaction.is_changed() {
            state.adjust_mpi_ranks(button.0);
        }
        *background = BackgroundColor(ordinary_button_color(*interaction, enabled));
        *border = BorderColor::all(PANEL_BORDER);
    }
}

pub(crate) fn update_mpi_rank_controls_system(
    state: Res<FrontistrRunState>,
    mut controls: Query<&mut Node, With<MpiRankControls>>,
    mut labels: Query<&mut Text, With<MpiRankText>>,
) {
    if let Ok(mut node) = controls.single_mut() {
        let display = if state.launch_mode == SolverLaunchMode::Mpi {
            Display::Flex
        } else {
            Display::None
        };
        if node.display != display {
            node.display = display;
        }
    }
    if let Ok(mut text) = labels.single_mut() {
        text.set_if_neq(Text::new(state.mpi_ranks.to_string()));
    }
}

pub(crate) fn openmp_thread_adjust_button_system(
    mut state: ResMut<FrontistrRunState>,
    mut buttons: Query<
        (Ref<ButtonInteraction>, &mut BackgroundColor, &mut BorderColor, &OpenMpThreadAdjustButton),
        With<OpenMpThreadAdjustButton>,
    >,
) {
    for (interaction, mut background, mut border, button) in &mut buttons {
        let enabled = !state.is_running();
        if enabled && *interaction == ButtonInteraction::Pressed && interaction.is_changed() {
            state.adjust_openmp_threads(button.0);
        }
        *background = BackgroundColor(ordinary_button_color(*interaction, enabled));
        *border = BorderColor::all(PANEL_BORDER);
    }
}

pub(crate) fn update_openmp_thread_controls_system(
    state: Res<FrontistrRunState>,
    mut labels: Query<&mut Text, With<OpenMpThreadText>>,
) {
    if let Ok(mut text) = labels.single_mut() {
        text.set_if_neq(Text::new(state.openmp_threads.to_string()));
    }
}

pub(crate) fn run_frontistr_button_system(
    model: Option<Res<FemModel>>,
    status: Option<Res<MeshLoadStatus>>,
    version: Option<Res<fem_core::FemModelVersion>>,
    setup: Res<AnalysisSetup>,
    mut state: ResMut<FrontistrRunState>,
    mut buttons: Query<
        (
            Ref<ButtonInteraction>,
            &mut BackgroundColor,
            &mut BorderColor,
            Has<RunOriginalProjectButton>,
        ),
        Or<(With<RunFrontistrButton>, With<RunOriginalProjectButton>)>,
    >,
) {
    for (interaction, mut background, mut border, original) in &mut buttons {
        let enabled = !state.is_running();
        if original {
            let version = version.as_deref().map_or(0, |v| v.value);
            let available = enabled && state.original_available(version, status.as_deref());
            *background = BackgroundColor(ordinary_button_color(*interaction, available));
            if available && *interaction == ButtonInteraction::Pressed && interaction.is_changed() {
                state.choose_original_run(version);
            }
            continue;
        }
        if enabled && *interaction == ButtonInteraction::Pressed && interaction.is_changed() {
            state.preflight.clear();
            let Some(model) = model.as_ref() else {
                state.report_error(
                    SolverRunPhase::Blocked,
                    "Not started: no mesh is loaded.",
                );
                continue;
            };
            let stem = crate::run_output::project_stem(
                status.as_deref().and_then(|s| s.last_path.as_deref()),
            );
            match state.prepare_inputs(model, &setup, &stem, |previous| {
                crate::run_output::choose_output_directory(&stem, previous)
            }) {
                Ok(true) => {}
                Ok(false) => continue,
                Err(PrepareInputsError::Validation(report)) => {
                    let summary = report.summary(1);
                    state.preflight.show(report, model, &setup);
                    state.report_error(
                        SolverRunPhase::Blocked,
                        format!("Not started: input validation blocked. See input errors at the top of Solve.\n{summary}"),
                    );
                    continue;
                }
                Err(PrepareInputsError::Other(error)) => {
                    state.report_error(
                        SolverRunPhase::Blocked,
                        format!("Not started: input preparation blocked.\n{error}"),
                    );
                    continue;
                }
            }
            if let Err(error) = state.start(version.as_deref().map_or(0, |v| v.value), &setup) {
                state.report_error(SolverRunPhase::Failed, error);
            }
        }

        *background = BackgroundColor(if !enabled {
            BUTTON_DISABLED
        } else {
            match *interaction {
                ButtonInteraction::Pressed => BUTTON_PRESSED,
                ButtonInteraction::Hovered => RUN_HOVERED,
                ButtonInteraction::None => RUN_NORMAL,
            }
        });
        *border = BorderColor::all(Color::srgb(0.15, 0.50, 0.28));
    }
}

pub(crate) fn stop_frontistr_button_system(
    mut state: ResMut<FrontistrRunState>,
    mut buttons: Query<
        (Ref<ButtonInteraction>, &mut BackgroundColor, &mut BorderColor),
        With<StopFrontistrButton>,
    >,
) {
    for (interaction, mut background, mut border) in &mut buttons {
        let enabled = state.is_running() && !state.stop_requested;
        if enabled && *interaction == ButtonInteraction::Pressed && interaction.is_changed() {
            state.request_stop();
        }
        *background = BackgroundColor(if !enabled {
            BUTTON_DISABLED
        } else {
            match *interaction {
                ButtonInteraction::Pressed => BUTTON_PRESSED,
                ButtonInteraction::Hovered => STOP_HOVERED,
                ButtonInteraction::None => STOP_NORMAL,
            }
        });
        *border = BorderColor::all(Color::srgb(0.48, 0.18, 0.18));
    }
}

pub(crate) fn poll_frontistr_process_system(
    mut state: ResMut<FrontistrRunState>,
    setup: Option<ResMut<AnalysisSetup>>,
) {
    let running = state.is_running();
    state.poll();
    if running && state.phase == SolverRunPhase::Stopped && state.original_directory.is_none()
        && let Some(mut setup) = setup
        && setup.solver.restart.and_then(|r|r.frequency).is_some_and(|n|n!=0)
        && let Some(project) = state.project()
    {
        setup.frontistr_control.restart_directory = Some(project.directory.clone());
        state.message = "Stopped. Resume from the last complete checkpoint with a negative RESTART frequency. Check the DAT input binding first.".into();
    }
}

pub(crate) fn update_frontistr_run_ui_system(
    state: Res<FrontistrRunState>,
    mut executable_text: Query<
        &mut Text,
        (
            With<FrontistrExecutableText>,
            Without<FrontistrProjectText>,
            Without<FrontistrStatusText>,
            Without<FrontistrLogText>,
        ),
    >,
    mut project_text: Query<
        &mut Text,
        (
            With<FrontistrProjectText>,
            Without<FrontistrExecutableText>,
            Without<FrontistrStatusText>,
            Without<FrontistrLogText>,
        ),
    >,
    mut status_text: Query<
        &mut Text,
        (
            With<FrontistrStatusText>,
            Without<FrontistrExecutableText>,
            Without<FrontistrProjectText>,
            Without<FrontistrLogText>,
        ),
    >,
    mut log_text: Query<
        &mut Text,
        (
            With<FrontistrLogText>,
            Without<FrontistrExecutableText>,
            Without<FrontistrProjectText>,
            Without<FrontistrStatusText>,
        ),
    >,
) {
    if let Ok(mut text) = executable_text.single_mut() {
        text.set_if_neq(Text::new(format!(
            "Executable: {}\nRuntime: {}\nLaunch: {}",
            state.executable_label(),
            state.environment_label(),
            state.launch_label()
        )));
    }
    if let Ok(mut text) = project_text.single_mut() {
        text.set_if_neq(Text::new(format!("Project: {}", state.project_label())));
    }
    if let Ok(mut text) = status_text.single_mut() {
        text.set_if_neq(Text::new(state.status_label()));
    }
    if let Ok(mut text) = log_text.single_mut() {
        text.set_if_neq(Text::new(state.log_label()));
    }
}

pub(super) fn ordinary_button_color(interaction: ButtonInteraction, enabled: bool) -> Color {
    if !enabled {
        return BUTTON_DISABLED;
    }
    match interaction {
        ButtonInteraction::Pressed => BUTTON_PRESSED,
        ButtonInteraction::Hovered => BUTTON_HOVERED,
        ButtonInteraction::None => BUTTON_NORMAL,
    }
}

#[cfg(test)]
#[path = "solver_runner_tests.rs"]
mod tests;
