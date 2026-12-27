//! Platform-neutral FrontISTR child-process backend.
//!
//! UI state chooses Direct or MPI.  This module prepares an optional runtime
//! environment, resolves a launcher from that environment's PATH, and owns the
//! child process off Bevy's main thread.  Platform adapters stay behind `cfg`.

#[path = "mpi_runtime.rs"]
mod mpi_runtime;
#[path = "solver_process_tree.rs"]
mod process_tree;
use crate::solver_log::RunLog;
use process_tree::ProcessTree;
use std::ffi::OsString;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, Receiver, Sender, SyncSender, TryRecvError};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};
use std::thread;
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SolverLaunchMode {
    Direct,
    Mpi,
}

impl SolverLaunchMode {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Direct => "Direct",
            Self::Mpi => "MPI",
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) enum RuntimeEnvironment {
    Inherited,
    #[cfg(target_os = "windows")]
    WindowsBatch(PathBuf),
}

impl RuntimeEnvironment {
    pub(crate) fn detect() -> Self {
        if std::env::var("FRONTISTR_RUNTIME").is_ok_and(|v| v.eq_ignore_ascii_case("inherit")) {
            return Self::Inherited;
        }
        #[cfg(target_os = "windows")]
        {
            if std::env::var_os("I_MPI_ROOT").is_none() {
                if let Some(path) = detect_oneapi_setvars() {
                    return Self::WindowsBatch(path);
                }
            }
        }
        Self::Inherited
    }

    pub(crate) fn label(&self) -> String {
        match self {
            Self::Inherited => "inherited process environment".to_string(),
            #[cfg(target_os = "windows")]
            Self::WindowsBatch(_) => "Auto (oneAPI for Intel MPI only)".to_string(),
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) struct SolverProcessConfig {
    pub(crate) resume_heat: bool,
    pub(crate) frequency_modes: Option<u32>,
    pub(crate) executable: PathBuf,
    pub(crate) project_stem: String,
    pub(crate) dump_only: bool,
    pub(crate) control_settings: fem_core::FrontistrControlSettings,
    pub(crate) prepared_partition_prefix: Option<String>,
    pub(crate) partitioner: Option<PathBuf>,
    pub(crate) working_directory: PathBuf,
    pub(crate) environment: RuntimeEnvironment,
    pub(crate) launch_mode: SolverLaunchMode,
    pub(crate) mpi_ranks: u16,
    pub(crate) openmp_threads: u16,
    pub(crate) mpi_launcher: Option<PathBuf>,
}

#[derive(Debug, Clone, Copy)]
pub(crate) enum ProcessOutputStream {
    Stdout,
    Stderr,
}

#[derive(Debug)]
pub(crate) enum SolverProcessEvent {
    Output(ProcessOutputStream, String),
    SpawnFailed(String),
    Stage(String),
    Runtime(String),
    Finished(Option<i32>),
    Stopped,
}

pub(crate) struct SolverProcessHandle {
    events: Mutex<Receiver<SolverProcessEvent>>,
    terminal_seen: AtomicBool,
    stop_sender: Sender<()>,
    log_path: PathBuf,
    pub(crate) partition_prefix: Option<String>,
}

impl SolverProcessHandle {
    pub(crate) fn log_path(&self) -> &Path {
        &self.log_path
    }

    pub(crate) fn poll(&self) -> Vec<SolverProcessEvent> {
        let receiver = self
            .events
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        let mut events = Vec::new();
        for _ in 0..256 {
            match receiver.try_recv() {
                Ok(event) => {
                    if matches!(
                        event,
                        SolverProcessEvent::Finished(_)
                            | SolverProcessEvent::Stopped
                            | SolverProcessEvent::SpawnFailed(_)
                    ) {
                        self.terminal_seen.store(true, Ordering::Relaxed);
                    }
                    events.push(event);
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    // A worker can end before sending its normal terminal
                    // event. Unlock the UI once, after draining buffered logs.
                    if !self.terminal_seen.swap(true, Ordering::Relaxed) {
                        events.push(SolverProcessEvent::SpawnFailed(
                            "Solver worker stopped unexpectedly. Review the saved log before retrying."
                                .into(),
                        ));
                    }
                    break;
                }
            }
        }
        events
    }

    pub(crate) fn request_stop(&self) {
        let _ = self.stop_sender.send(());
    }

    #[cfg(test)]
    pub(crate) fn for_test(events: Receiver<SolverProcessEvent>) -> Self {
        let (stop_sender, _) = mpsc::channel();
        Self {
            events: Mutex::new(events),
            terminal_seen: AtomicBool::new(false),
            stop_sender,
            log_path: "worker-test.log".into(),
            partition_prefix: None,
        }
    }
}

pub(crate) fn new_partition_prefix(ranks: u16) -> Result<String, String> {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|error| error.to_string())?
        .as_nanos();
    Ok(format!("bevyistr_part_{ranks}_{}_{stamp}", std::process::id()))
}

pub(crate) fn spawn_solver_process(
    config: SolverProcessConfig,
) -> Result<SolverProcessHandle, String> {
    // The UI is a bounded, best-effort tail. Complete output is recorded on
    // disk even while the UI is busy or its window stops updating.
    let (event_sender, event_receiver) = mpsc::sync_channel(1024);
    let (stop_sender, stop_receiver) = mpsc::channel();
    let log = RunLog::create(&config.working_directory)
        .map_err(|e| format!("Could not create solver log: {e}"))?;
    let log_path = log.path().to_owned();
    let events = ProcessEvents::new(event_sender, log);
    // Share this run's exact prefix with the result reader; never discover
    // partition ownership by guessing among previous runs' files.
    let partition_prefix = if config.launch_mode == SolverLaunchMode::Mpi {
        Some(match &config.prepared_partition_prefix {
            Some(prefix) => prefix.clone(),
            None => new_partition_prefix(config.mpi_ranks)?,
        })
    } else {
        None
    };
    let worker_prefix = partition_prefix.clone();
    thread::Builder::new()
        .name("frontistr-runner".to_string())
        .spawn(move || run_process(config, events, stop_receiver, worker_prefix))
        .map_err(|error| format!("Could not start solver worker: {error}"))?;

    Ok(SolverProcessHandle {
        events: Mutex::new(event_receiver),
        terminal_seen: AtomicBool::new(false),
        stop_sender,
        log_path,
        partition_prefix,
    })
}

#[derive(Clone)]
struct ProcessEvents {
    ui: SyncSender<SolverProcessEvent>,
    log: RunLog,
    log_warning_sent: Arc<AtomicBool>,
}

impl ProcessEvents {
    fn new(ui: SyncSender<SolverProcessEvent>, log: RunLog) -> Self {
        Self {
            ui,
            log,
            log_warning_sent: Arc::new(AtomicBool::new(false)),
        }
    }

    fn send(
        &self,
        mut event: SolverProcessEvent,
    ) -> Result<(), mpsc::SendError<SolverProcessEvent>> {
        let text = match &event {
            SolverProcessEvent::Output(ProcessOutputStream::Stdout, line) => line.clone(),
            SolverProcessEvent::Output(ProcessOutputStream::Stderr, line) => {
                format!("[stderr] {line}")
            }
            SolverProcessEvent::Runtime(label) => format!("FrontISTR runtime: {label}"),
            SolverProcessEvent::Stage(stage) => format!("\n=== {stage} ==="),
            SolverProcessEvent::SpawnFailed(error) => format!("\n=== Run failed: {error} ==="),
            SolverProcessEvent::Finished(code) => {
                format!(
                    "\n=== FrontISTR exit code: {}. Review results and convergence. ===",
                    code.map(|code| code.to_string())
                        .unwrap_or_else(|| "unavailable (signal)".into())
                )
            }
            SolverProcessEvent::Stopped => "\n=== Run stopped by user ===".into(),
        };
        let terminal = matches!(
            event,
            SolverProcessEvent::SpawnFailed(_)
                | SolverProcessEvent::Finished(_)
                | SolverProcessEvent::Stopped
        );
        let result = self
            .log
            .line(&text)
            .and_then(|()| if terminal { self.log.finish() } else { Ok(()) });
        if let Err(error) = result {
            if !self.log_warning_sent.swap(true, Ordering::Relaxed) {
                self.ui.send(SolverProcessEvent::Output(
                    ProcessOutputStream::Stderr,
                    format!("Log recording failed (analysis continues): {error}"),
                ))?;
            }
        }
        // Preserve full lines on disk; only the in-app tail is shortened.
        if let SolverProcessEvent::Output(_, line) = &mut event {
            if let Some((index, _)) = line.char_indices().nth(1024) {
                line.truncate(index);
                line.push('…');
            }
        }
        if terminal {
            // Never discard completion/failure: the UI must unlock Run/Export.
            self.ui.send(event)
        } else {
            match self.ui.try_send(event) {
                Ok(()) | Err(mpsc::TrySendError::Full(_)) => Ok(()),
                Err(mpsc::TrySendError::Disconnected(event)) => Err(mpsc::SendError(event)),
            }
        }
    }
}

#[derive(Debug, Clone)]
struct ProcessStep {
    label: &'static str,
    expected_ranks: Option<u16>,
    require_completion: bool,
    program: PathBuf,
    arguments: Vec<OsString>,
}

enum StepResult {
    Exited(Option<i32>),
    Stopped,
}

fn cancelled(receiver: &Receiver<()>) -> bool {
    matches!(
        receiver.try_recv(),
        Ok(()) | Err(TryRecvError::Disconnected)
    )
}

fn run_process(
    config: SolverProcessConfig,
    event_sender: ProcessEvents,
    stop_receiver: Receiver<()>,
    partition_prefix: Option<String>,
) {
    let result = run_pipeline(&config, &event_sender, &stop_receiver, partition_prefix.as_deref());
    let event = match result {
        Ok(StepResult::Stopped) => SolverProcessEvent::Stopped,
        Ok(StepResult::Exited(code)) => SolverProcessEvent::Finished(code),
        Err(error) => SolverProcessEvent::SpawnFailed(error),
    };
    let _ = event_sender.send(event);
}

fn run_pipeline(
    config: &SolverProcessConfig,
    events: &ProcessEvents,
    stop: &Receiver<()>,
    partition_prefix: Option<&str>,
) -> Result<StepResult, String> {
    if cancelled(stop) {
        return Ok(StepResult::Stopped);
    }
    let _ = events.send(SolverProcessEvent::Stage(
        "Preparing runtime environment".into(),
    ));
    let solver = resolve_program(&config.executable, None).ok_or_else(|| {
        format!(
            "FrontISTR executable not found: {}",
            config.executable.display()
        )
    })?;
    let family = mpi_runtime::detect(&solver);
    // Resolve the solver before setvars can change which fistr1 is found.
    let environment = if family == mpi_runtime::Family::Intel {
        prepare_environment(&config.environment, events)?
    } else {
        None
    };
    if cancelled(stop) {
        return Ok(StepResult::Stopped);
    }
    let runtime = if environment.is_some() {
        "oneAPI"
    } else {
        "inherited"
    };
    let _ = events.send(SolverProcessEvent::Runtime(format!(
        "{} ({runtime})",
        family.label()
    )));
    // Resolve every executable before changing the control files.
    let (program, arguments) = launch_command(config, &solver, family, environment.as_deref())?;
    let mut solve = ProcessStep {
        label: "Solving",
        expected_ranks: Some(if config.launch_mode == SolverLaunchMode::Mpi {
            config.mpi_ranks
        } else {
            1
        }),
        require_completion: !config.dump_only,
        program,
        arguments,
    };
    if let Some(count) = config.frequency_modes {
        if config.launch_mode != SolverLaunchMode::Direct {
            return Err("Frequency response requires Direct execution".into());
        }
        let dir = &config.working_directory;
        // A fresh directory prevents a failed first stage from reusing old modes.
        let tmp = tempfile::tempdir_in(dir).map_err(|e| e.to_string())?;
        let copy = |from: std::path::PathBuf, to: std::path::PathBuf| -> Result<(), String> {
            std::fs::copy(&from, to)
                .map(|_| ())
                .map_err(|e| format!("{}: {e}", from.display()))
        };
        for ext in [".msh", "_eigen.cnt"] {
            let name = format!("{}{ext}", config.project_stem);
            copy(dir.join(&name), tmp.path().join(name))?;
        }
        copy(
            dir.join("hecmw_ctrl_eigen.dat"),
            tmp.path().join("hecmw_ctrl.dat"),
        )?;
        solve.label = "1/2 Eigenvalue analysis";
        match execute_step(&solve, tmp.path(), environment.as_deref(), events, stop)? {
            StepResult::Exited(Some(0)) => {}
            StepResult::Stopped => return Ok(StepResult::Stopped),
            StepResult::Exited(code) => {
                return Err(format!("Eigenvalue analysis failed ({code:?})"));
            }
        }
        let result = config.control_settings.result_header(&config.project_stem);
        let transfer = |source: &str, target: &str| -> Result<(), String> {
            let path = tmp.path().join(source);
            if std::fs::metadata(&path).map_or(true, |m| !m.is_file() || m.len() == 0) {
                return Err(format!("Missing eigen output: {source}"));
            }
            std::fs::rename(path, dir.join(target))
                .map_err(|e| format!("Could not publish {target}: {e}"))
        };
        for n in 1..=count {
            if cancelled(stop) {
                return Ok(StepResult::Stopped);
            }
            let name = format!("eig_{result}.0.{n}");
            transfer(&name, &name)?;
        }
        transfer("0.log", "eigen_0.log")?;
        // The active hecmw_ctrl.dat was staged with the frequency input.
        solve.label = "2/2 Frequency response";
    }
    if config.launch_mode == SolverLaunchMode::Mpi {
        let partitioner = match &config.partitioner {
            Some(path) => resolve_program(path, environment.as_deref()),
            None => solver.parent()
                .and_then(|dir| resolve_program(&dir.join(executable_name("hecmw_part1")), environment.as_deref()))
                .or_else(|| resolve_program(Path::new("hecmw_part1"), environment.as_deref())),
        }.ok_or_else(|| "hecmw_part1 was not found beside fistr1 or on PATH. Set FRONTISTR_PARTITIONER if needed.".to_string())?;
        // A fresh prefix prevents a previous successful run from masking
        // incomplete/missing output from this partitioner invocation.
        let distributed = partition_prefix.ok_or("Missing partition prefix")?;
        if config.prepared_partition_prefix.is_none() {
            hecmw::ctrl_writer::write_parallel_hecmw_ctrl_with_settings(
                &config.working_directory,
                &hecmw::HecmwCtrlParams {
                    mesh_name: &config.project_stem,
                    cnt_name: &config.project_stem,
                    result_name: &config.project_stem,
                },
                distributed,
                config.mpi_ranks,
                &config.control_settings,
                None,
            )
            .map_err(|e| format!("Could not write partition controls: {e}"))?;
        }
        let partition = ProcessStep {
            label: "Partitioning (hecmw_part1)",
            expected_ranks: None,
            require_completion: false,
            program: partitioner,
            arguments: Vec::new(),
        };
        match execute_step(
            &partition,
            &config.working_directory,
            environment.as_deref(),
            events,
            stop,
        )? {
            StepResult::Stopped => return Ok(StepResult::Stopped),
            StepResult::Exited(Some(0)) => {}
            StepResult::Exited(code) => {
                return Err(format!(
                    "hecmw_part1 failed (exit {code:?}); solver was not started."
                ));
            }
        }
        verify_partition_files(
            &config.working_directory,
            distributed,
            config.mpi_ranks,
            config.control_settings.subdirectory_limit(),
        )?;
        if config.resume_heat {
            hecmw::restart::verify_heat_partitions(&config.working_directory, distributed, config.mpi_ranks)?;
        }
        if config.control_settings.temperature_file.is_some() {
            hecmw::project_writer::temperature_series::verify_partitions(
                &config.working_directory, distributed, config.mpi_ranks,
            )?;
        }
    }
    if cancelled(stop) {
        return Ok(StepResult::Stopped);
    }
    execute_step(
        &solve,
        &config.working_directory,
        environment.as_deref(),
        events,
        stop,
    )
}

fn verify_partition_files(
    directory: &Path,
    prefix: &str,
    ranks: u16,
    subdirectory_limit: Option<u32>,
) -> Result<(), String> {
    for rank in 0..ranks {
        let path = hecmw::ctrl_writer::partition_mesh_path(directory, prefix, ranks, rank, subdirectory_limit);
        if !std::fs::metadata(&path).is_ok_and(|m| m.is_file() && m.len() > 0) {
            return Err(format!(
                "Partition output missing or empty: {}; solver was not started.",
                path.display()
            ));
        }
    }
    Ok(())
}

/// Used by both the partitioner and solver, and by subprocess regression tests.
fn execute_step(
    step: &ProcessStep,
    directory: &Path,
    environment: Option<&[(OsString, OsString)]>,
    events: &ProcessEvents,
    stop: &Receiver<()>,
) -> Result<StepResult, String> {
    if cancelled(stop) {
        return Ok(StepResult::Stopped);
    }
    let _ = events.send(SolverProcessEvent::Stage(step.label.into()));
    let _ = events.send(SolverProcessEvent::Output(
        ProcessOutputStream::Stdout,
        format!("{}: {:?} {:?}", step.label, step.program, step.arguments),
    ));
    let mut command = Command::new(&step.program);
    command
        .args(&step.arguments)
        .current_dir(directory)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(env) = environment {
        command.env_clear().envs(env.iter().cloned());
    }
    // GNU Fortran: unbuffer stdout/stderr only, leaving mesh/result file I/O
    // buffered. Intel Fortran's stdout is unbuffered by default.
    command.env("GFORTRAN_UNBUFFERED_PRECONNECTED", "y");
    ProcessTree::configure(&mut command);
    let mut child = command
        .spawn()
        .map_err(|e| format!("Could not start {}: {e}", step.program.display()))?;
    let tree = match ProcessTree::attach(&child) {
        Ok(tree) => tree,
        Err(e) => {
            let _ = child.kill();
            let _ = child.wait();
            return Err(format!("Could not attach solver process control: {e}"));
        }
    };
    let stdout = child
        .stdout
        .take()
        .map(|r| spawn_output_reader(r, ProcessOutputStream::Stdout, events.clone()));
    let stderr = child
        .stderr
        .take()
        .map(|r| spawn_output_reader(r, ProcessOutputStream::Stderr, events.clone()));
    let result = loop {
        if cancelled(stop) {
            let outcome = tree
                .terminate()
                .map_err(|e| format!("Could not stop solver processes: {e}"));
            let _ = child.kill();
            let _ = child.wait();
            break outcome.map(|_| StepResult::Stopped);
        }
        match child.try_wait() {
            Ok(Some(status)) => break Ok(StepResult::Exited(status.code())),
            Ok(None) => thread::sleep(Duration::from_millis(50)),
            Err(e) => {
                let _ = tree.terminate();
                let _ = child.kill();
                let _ = child.wait();
                break Err(format!("Could not monitor {}: {e}", step.label));
            }
        }
    };
    // Release any local launcher descendants before waiting for EOF. Without
    // this, an MPI rank holding a pipe open can leave Stop stuck indefinitely.
    drop(tree);
    let mut completed = false;
    let mut diagnostic = None;
    let mut failure = None;
    for reader in [stdout, stderr].into_iter().flatten() {
        let output = reader
            .join()
            .map_err(|_| "Solver output reader stopped unexpectedly")?;
        completed |= output.completed;
        diagnostic = diagnostic.or(output.diagnostic);
        if let Some(reason) = output.failure {
            failure = Some(reason);
        } else if let (Some(expected), Some(actual)) = (step.expected_ranks, output.processes)
            && expected != actual
        {
            failure.get_or_insert_with(|| format!(
                "Requested {expected} process(es), FrontISTR reported {actual}. Check MPI launcher compatibility."
            ));
        }
    }
    // A Fortran STOP can return zero. Prefer the solver's explanation to
    // a later MPI abort or the missing completion banner on either pipe.
    if let (Ok(StepResult::Exited(code)), Some(reason)) = (&result, diagnostic) {
        let code = code.map_or_else(|| "signal".into(), |n| n.to_string());
        return Err(format!("{} failed (exit {code}): {reason}", step.label));
    }
    if matches!(result, Ok(StepResult::Exited(Some(0)))) {
        if let Some(reason) = failure {
            return Err(format!(
                "{} failed despite exit code 0: {reason}",
                step.label
            ));
        }
        if step.require_completion && !completed {
            return Err(
                "Exit code 0 without a FrontISTR completion message. Check the solver log.".into(),
            );
        }
    }
    result
}

fn executable_name(name: &str) -> OsString {
    #[cfg(windows)]
    {
        OsString::from(format!("{name}.exe"))
    }
    #[cfg(not(windows))]
    {
        OsString::from(name)
    }
}

fn prepare_environment(
    environment: &RuntimeEnvironment,
    _event_sender: &ProcessEvents,
) -> Result<Option<Vec<(OsString, OsString)>>, String> {
    match environment {
        RuntimeEnvironment::Inherited => Ok(None),
        #[cfg(target_os = "windows")]
        RuntimeEnvironment::WindowsBatch(script) => {
            let _ = _event_sender.send(SolverProcessEvent::Output(
                ProcessOutputStream::Stdout,
                format!("Loading runtime environment: {}", script.display()),
            ));
            capture_batch_environment(script).map(Some)
        }
    }
}

fn launch_command(
    config: &SolverProcessConfig,
    executable: &Path,
    family: mpi_runtime::Family,
    environment: Option<&[(OsString, OsString)]>,
) -> Result<(PathBuf, Vec<OsString>), String> {
    if config.launch_mode == SolverLaunchMode::Direct {
        return Ok((executable.to_owned(), Vec::new()));
    }
    let launcher = mpi_runtime::launcher(
        executable,
        family,
        config.mpi_launcher.as_deref(),
        environment,
    )?;
    if config.mpi_ranks == 0 {
        return Err("MPI ranks must be at least 1.".into());
    }
    let ranks = config.mpi_ranks.to_string();
    let arguments = vec![
        OsString::from("-n"),
        OsString::from(&ranks),
        executable.as_os_str().to_owned(),
        OsString::from("-t"),
        OsString::from(config.openmp_threads.to_string()),
    ];
    Ok((launcher, arguments))
}

pub(super) fn resolve_program(
    program: &Path,
    environment: Option<&[(OsString, OsString)]>,
) -> Option<PathBuf> {
    if program.components().count() > 1 {
        return is_executable(program)
            .then(|| std::path::absolute(program).ok())
            .flatten();
    }

    let path_value = environment
        .and_then(|entries| environment_value(entries, "PATH"))
        .or_else(|| {
            environment
                .is_none()
                .then(|| std::env::var_os("PATH"))
                .flatten()
        });
    let path_value = path_value?;
    for directory in std::env::split_paths(&path_value) {
        let candidate = directory.join(program);
        if is_executable(&candidate) {
            return std::path::absolute(candidate).ok();
        }
        #[cfg(target_os = "windows")]
        if program.extension().is_none() {
            let executable = candidate.with_extension("exe");
            if executable.is_file() {
                return std::path::absolute(executable).ok();
            }
        }
    }
    None
}

fn is_executable(path: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(path).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
    }
    #[cfg(not(unix))]
    {
        path.is_file()
    }
}

fn environment_value(environment: &[(OsString, OsString)], requested: &str) -> Option<OsString> {
    environment
        .iter()
        .find(|(name, _)| {
            #[cfg(windows)]
            {
                name.to_string_lossy().eq_ignore_ascii_case(requested)
            }
            #[cfg(not(windows))]
            {
                name == requested
            }
        })
        .map(|(_, value)| value.clone())
}

// Inspect each full line before the bounded UI channel can drop or shorten it.
#[derive(Default)]
struct StepOutput {
    completed: bool,
    processes: Option<u16>,
    diagnostic: Option<&'static str>,
    failure: Option<String>,
}

impl StepOutput {
    fn observe(&mut self, line: &str) {
        let text = line.trim().to_ascii_lowercase();
        if text.ends_with("frontistr completed !!") || text == "frontistr completed" {
            self.completed = true;
        }
        if let Some(count) = text.strip_prefix("processes:")
            && let Ok(count) = count.trim().parse()
        {
            if self.processes.is_some_and(|previous| previous != count) {
                self.failure = Some("Conflicting MPI process counts".into());
            }
            self.processes = Some(count);
        }
        if self.diagnostic.is_none() {
            self.diagnostic = match text.as_str() {
                "error: ml not enabled" => Some(
                    "ML not enabled. Select a FrontISTR build with ML support for PRECOND=5.",
                ),
                "stop mumps not available" => Some(
                    "MUMPS not available. Select a FrontISTR build with MUMPS support.",
                ),
                line if line.starts_with("### number of substeps reached max number") => Some(
                    "Substep limit reached before FrontISTR confirmed the end time. Check the solver log and version.",
                ),
                _ => None,
            };
        }
        if self.failure.is_none()
            && (text.contains("fatal error")
                || text.contains("mpi_abort")
                || text.contains("job aborted")
                || text.contains("invalid rank")
                || text.contains("mpi_errors_are_fatal")
                || text.starts_with("error stop")
                || text.starts_with("forrtl: severe")
                || text.contains("fortran runtime error")
                || text.starts_with("### error")
                || text.contains("has failed to converge")
                || text.contains("maximum number of cutbacks exceeded"))
        {
            self.failure = Some(line.trim().chars().take(256).collect());
        }
    }
}

fn spawn_output_reader<R: Read + Send + 'static>(
    reader: R,
    stream: ProcessOutputStream,
    sender: ProcessEvents,
) -> thread::JoinHandle<StepOutput> {
    thread::spawn(move || {
        let mut output = StepOutput::default();
        for line in BufReader::new(reader).split(b'\n') {
            match line {
                Ok(line) => {
                    // Non-UTF8 diagnostics must not stop pipe drainage and
                    // deadlock a native solver. Save the complete decoded line.
                    let line = String::from_utf8_lossy(&line)
                        .trim_end_matches('\r')
                        .to_owned();
                    output.observe(&line);
                    if sender
                        .send(SolverProcessEvent::Output(stream, line))
                        .is_err()
                    {
                        break;
                    }
                }
                Err(error) => {
                    output.failure = Some(format!("Could not read solver output: {error}"));
                    let _ = sender.send(SolverProcessEvent::Output(
                        ProcessOutputStream::Stderr,
                        format!("Could not read solver output: {error}"),
                    ));
                    break;
                }
            }
        }
        output
    })
}

#[cfg(target_os = "windows")]
fn detect_oneapi_setvars() -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Some(root) = std::env::var_os("ONEAPI_ROOT") {
        candidates.push(PathBuf::from(root).join("setvars.bat"));
    }
    if let Some(program_files_x86) = std::env::var_os("ProgramFiles(x86)") {
        candidates.push(
            PathBuf::from(program_files_x86)
                .join("Intel")
                .join("oneAPI")
                .join("setvars.bat"),
        );
    }
    if let Some(program_files) = std::env::var_os("ProgramFiles") {
        candidates.push(
            PathBuf::from(program_files)
                .join("Intel")
                .join("oneAPI")
                .join("setvars.bat"),
        );
    }
    candidates.into_iter().find(|path| path.is_file())
}

#[cfg(target_os = "windows")]
fn capture_batch_environment(script: &Path) -> Result<Vec<(OsString, OsString)>, String> {
    use std::os::windows::process::CommandExt;

    let command_line = format!("/D /U /S /C \"call \"{}\" >nul && set\"", script.display());
    let command_processor = std::env::var_os("ComSpec").unwrap_or_else(|| "cmd.exe".into());
    let mut command = Command::new(command_processor);
    command
        .raw_arg(command_line)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    configure_command(&mut command);
    let output = command.output().map_err(|error| {
        format!(
            "Could not load runtime environment from {}: {error}",
            script.display()
        )
    })?;
    if !output.status.success() {
        return Err(format!(
            "Runtime environment setup failed with exit code {:?}: {}",
            output.status.code(),
            decode_utf16_output(&output.stderr).trim()
        ));
    }
    parse_environment_dump(&decode_utf16_output(&output.stdout))
}

#[cfg(target_os = "windows")]
fn decode_utf16_output(bytes: &[u8]) -> String {
    let units = bytes
        .chunks_exact(2)
        .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
        .collect::<Vec<_>>();
    String::from_utf16_lossy(&units)
}

#[cfg(target_os = "windows")]
fn parse_environment_dump(dump: &str) -> Result<Vec<(OsString, OsString)>, String> {
    let environment = dump
        .lines()
        .filter_map(|line| {
            let (name, value) = line.split_once('=')?;
            if name.is_empty() || name.starts_with('=') {
                return None;
            }
            Some((OsString::from(name), OsString::from(value)))
        })
        .collect::<Vec<_>>();
    if environment.is_empty() {
        Err("Runtime environment setup returned no variables.".to_string())
    } else {
        Ok(environment)
    }
}

#[cfg(target_os = "windows")]
fn configure_command(command: &mut Command) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    command.creation_flags(CREATE_NO_WINDOW);
}

#[cfg(not(target_os = "windows"))]
fn configure_command(_command: &mut Command) {}

#[cfg(test)]
#[path = "solver_process_tests.rs"]
mod tests;

#[cfg(test)]
pub(crate) use tests::fixture as subprocess_fixture;
