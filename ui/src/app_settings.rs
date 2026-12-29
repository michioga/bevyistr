//! User preferences, not project data. Never restore an active export target.
use crate::solver_process::SolverLaunchMode;
use crate::solver_runner::FrontistrRunState;
use bevy::prelude::*;
use std::io::Write;
use std::path::{Path, PathBuf};
use toml_edit::{DocumentMut, Item, value};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SolverPreferences {
    pub(crate) executable: PathBuf,
    pub(crate) partitioner: Option<PathBuf>,
    pub(crate) mpi_launcher: Option<PathBuf>,
    pub(crate) launch_mode: SolverLaunchMode,
    pub(crate) mpi_ranks: u16,
    pub(crate) openmp_threads: u16,
    pub(crate) last_output_directory: Option<PathBuf>,
}

impl Default for SolverPreferences {
    fn default() -> Self {
        Self {
            executable: "fistr1".into(),
            partitioner: None,
            mpi_launcher: None,
            launch_mode: SolverLaunchMode::Direct,
            mpi_ranks: 4,
            openmp_threads: 1,
            last_output_directory: None,
        }
    }
}

impl SolverPreferences {
    fn read(document: &DocumentMut) -> Result<Self, String> {
        let mut settings = Self::default();
        let Some(table) = document.get("frontistr") else {
            return Ok(settings);
        };
        if !table.is_table() {
            return Err("[frontistr] must be a TOML table".into());
        }
        let string = |key: &str| -> Result<Option<&str>, String> {
            table
                .get(key)
                .map(|item| {
                    item.as_str()
                        .ok_or_else(|| format!("frontistr.{key} must be a string"))
                })
                .transpose()
        };
        let path = |key: &str| -> Result<Option<PathBuf>, String> {
            Ok(string(key)?
                .filter(|s| !s.trim().is_empty())
                .map(PathBuf::from))
        };
        settings.executable = path("executable")?.unwrap_or_else(|| "fistr1".into());
        settings.partitioner = path("partitioner")?;
        settings.mpi_launcher = path("mpi_launcher")?;
        settings.last_output_directory = path("last_output_directory")?;
        if let Some(mode) = string("launch_mode")? {
            settings.launch_mode = match mode {
                "direct" => SolverLaunchMode::Direct,
                "mpi" => SolverLaunchMode::Mpi,
                _ => return Err("frontistr.launch_mode must be 'direct' or 'mpi'".into()),
            };
        }
        if let Some(ranks) = table.get("mpi_ranks") {
            settings.mpi_ranks = ranks
                .as_integer()
                .filter(|n| (1..=4096).contains(n))
                .ok_or("frontistr.mpi_ranks must be an integer from 1 to 4096")?
                as u16;
        }
        if let Some(threads) = table.get("openmp_threads") {
            settings.openmp_threads = threads
                .as_integer()
                .filter(|n| (1..=4096).contains(n))
                .ok_or("frontistr.openmp_threads must be an integer from 1 to 4096")?
                as u16;
        }
        Ok(settings)
    }

    fn apply_environment(&mut self) {
        for (name, target) in [
            ("FRONTISTR_PARTITIONER", &mut self.partitioner),
            ("FRONTISTR_MPI_LAUNCHER", &mut self.mpi_launcher),
        ] {
            if let Some(path) = std::env::var_os(name).filter(|s| !s.is_empty()) {
                *target = Some(path.into());
            }
        }
        if let Some(path) = std::env::var_os("FRONTISTR_EXECUTABLE").filter(|s| !s.is_empty()) {
            self.executable = path.into();
        }
        if let Ok(mode) = std::env::var("FRONTISTR_LAUNCH_MODE") {
            match mode.to_ascii_lowercase().as_str() {
                "mpi" => self.launch_mode = SolverLaunchMode::Mpi,
                "direct" => self.launch_mode = SolverLaunchMode::Direct,
                _ => {}
            }
        }
        if let Some(ranks) = std::env::var("FRONTISTR_MPI_RANKS")
            .ok()
            .and_then(|s| s.parse::<u16>().ok())
            .filter(|n| (1..=4096).contains(n))
        {
            self.mpi_ranks = ranks;
        }
        if let Some(threads) = std::env::var("FRONTISTR_OPENMP_THREADS")
            .ok()
            .and_then(|s| s.parse::<u16>().ok())
            .filter(|n| (1..=4096).contains(n))
        {
            self.openmp_threads = threads;
        }
    }
}

use crate::workspace_panes::{MIN, PaneState};
use bevy::{
    ecs::system::NonSendMarker,
    window::{PrimaryWindow, WindowCloseRequested},
    winit::WINIT_WINDOWS,
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct LayoutPreferences {
    widths: [f32; 2],
    folded: [bool; 2],
    size: [u32; 2],
    maximized: bool,
}

impl Default for LayoutPreferences {
    fn default() -> Self {
        let panes = PaneState::default();
        let window = Window::default();
        Self {
            widths: panes.preferred,
            folded: panes.folded,
            size: [window.physical_width(), window.physical_height()],
            maximized: false,
        }
    }
}

impl LayoutPreferences {
    fn read(ui: Option<&Item>) -> Self {
        let mut layout = Self::default();
        let Some(ui) = ui else { return layout };
        let flag = |key: &str| ui.get(key).and_then(Item::as_bool).unwrap_or(false);
        for (i, side) in ["left", "right"].iter().enumerate() {
            if let Some(width) = ui
                .get(&format!("{side}_pane_width"))
                .and_then(|v| v.as_float().or_else(|| v.as_integer().map(|n| n as f64)))
                .filter(|w| (f64::from(MIN[i])..=16384.).contains(w))
            {
                layout.widths[i] = width as f32;
            }
            layout.folded[i] = flag(&format!("{side}_pane_collapsed"));
        }
        for (i, key) in ["window_width", "window_height"].iter().enumerate() {
            if let Some(n) = ui
                .get(key)
                .and_then(Item::as_integer)
                .filter(|n| (1..=16384).contains(n))
            {
                layout.size[i] = n as u32;
            }
        }
        layout.maximized = flag("window_maximized");
        layout
    }

    pub(crate) fn restore(&self, world: &mut World) {
        world.init_resource::<PaneState>();
        let mut panes = world.resource_mut::<PaneState>();
        panes.preferred = self.widths;
        panes.folded = self.folded;
        // WindowPlugin has spawned the primary entity, before winit creates the OS window.
        if let Ok(mut window) = world
            .query_filtered::<&mut Window, With<PrimaryWindow>>()
            .single_mut(world)
        {
            let limits = window.resize_constraints;
            window.resolution.set(
                (self.size[0] as f32).max(limits.min_width),
                (self.size[1] as f32).max(limits.min_height),
            );
            if self.maximized {
                window.set_maximized(true);
            }
        }
    }

    fn observe(&mut self, window: &Window, maximized: bool) {
        self.maximized = maximized;
        if !maximized
            && window.width() >= window.resize_constraints.min_width
            && window.height() >= window.resize_constraints.min_height
        {
            self.size = [
                window.width().round() as u32,
                window.height().round() as u32,
            ];
        }
    }

    fn save(&self, path: &Path) -> Result<(), String> {
        update_ui(path, |ui| {
            for (i, side) in ["left", "right"].iter().enumerate() {
                ui.insert(
                    &format!("{side}_pane_width"),
                    value(f64::from(self.widths[i])),
                );
                ui.insert(&format!("{side}_pane_collapsed"), value(self.folded[i]));
            }
            ui.insert("window_width", value(i64::from(self.size[0])));
            ui.insert("window_height", value(i64::from(self.size[1])));
            ui.insert("window_maximized", value(self.maximized));
        })
    }
}

// Only commit on normal close. No disk I/O during pane or native resize drags.
pub(crate) fn remember_layout(
    windows: Query<(Entity, Ref<Window>), With<PrimaryWindow>>,
    panes: Res<PaneState>,
    settings: Res<AppSettings>,
    mut current: Local<Option<LayoutPreferences>>,
    mut closing: MessageReader<WindowCloseRequested>,
    _main_thread: NonSendMarker,
) {
    let Ok((entity, window)) = windows.single() else {
        return;
    };
    let layout = current.get_or_insert(settings.layout);
    if window.is_changed() {
        WINIT_WINDOWS.with_borrow(|backend| {
            if let Some(native) = backend.get_window(entity)
                && native.is_minimized() != Some(true)
            {
                layout.observe(&window, native.is_maximized());
            }
        });
    }
    if closing.read().any(|event| event.window == entity) {
        layout.widths = panes.preferred;
        layout.folded = panes.folded;
        if *layout != settings.layout
            && let Some(path) = &settings.path
            && let Err(error) = layout.save(path)
        {
            warn!("Could not save workspace layout: {error}");
        }
    }
}

#[derive(Resource)]
pub(crate) struct AppSettings {
    path: Option<PathBuf>,
    pub(crate) solver: SolverPreferences,
    pub(crate) layout: LayoutPreferences,
    quick_guide_seen: bool,
    warning: Option<String>,
}

impl AppSettings {
    pub(crate) fn load_default() -> Self {
        let mut settings = match default_path() {
            Ok(path) => Self::load(path),
            Err(error) => Self {
                path: None,
                solver: Default::default(),
                layout: default(),
                quick_guide_seen: false,
                warning: Some(error),
            },
        };
        settings.solver.apply_environment();
        settings
    }

    fn load(path: PathBuf) -> Self {
        let document = read_document(&path);
        let solver = document
            .as_ref()
            .map_err(Clone::clone)
            .and_then(SolverPreferences::read);
        let quick_guide_seen = document
            .as_ref()
            .ok()
            .and_then(|doc| doc.get("ui"))
            .and_then(|ui| ui.get("quick_guide_seen"))
            .and_then(Item::as_bool)
            .unwrap_or(false);
        Self {
            path: Some(path),
            warning: solver.as_ref().err().cloned(),
            solver: solver.unwrap_or_default(),
            layout: LayoutPreferences::read(document.as_ref().ok().and_then(|doc| doc.get("ui"))),
            quick_guide_seen,
        }
    }

    pub(crate) fn quick_guide_seen(&self) -> bool {
        self.quick_guide_seen
    }

    pub(crate) fn mark_quick_guide_seen(&mut self) {
        if self.quick_guide_seen {
            return;
        }
        self.quick_guide_seen = true;
        if let Some(path) = &self.path
            && let Err(error) = save_quick_guide_seen(path)
        {
            self.warning = Some(error);
        }
    }

    fn save_changed(&mut self, solver: SolverPreferences) {
        if solver == self.solver {
            return;
        }
        self.solver = solver;
        // Retry on the next edit, not every frame if the disk is read-only.
        self.warning = match &self.path {
            Some(path) => save_preferences(path, &self.solver).err(),
            None => Some("No user configuration directory available".into()),
        };
    }

    fn label(&self) -> String {
        let path = self
            .path
            .as_deref()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| "unavailable".into());
        match &self.warning {
            Some(warning) => format!("Settings: {path}\nNot saved/loaded: {warning}"),
            None => format!("Settings: {path}\nExecution preferences are saved automatically."),
        }
    }
}

fn default_path() -> Result<PathBuf, String> {
    if let Some(path) = std::env::var_os("BEVYISTR_CONFIG").filter(|s| !s.is_empty()) {
        return std::path::absolute(PathBuf::from(path)).map_err(|e| e.to_string());
    }
    user_config_directory()
        .map(|directory| directory.join("bevyistr.toml"))
        .ok_or_else(|| "Set BEVYISTR_CONFIG to a writable bevyistr.toml path".into())
}

pub(crate) fn user_config_directory() -> Option<PathBuf> {
    config_directory(cfg!(windows), |key| {
        std::env::var_os(key).map(PathBuf::from)
    })
}

fn config_directory(windows: bool, get: impl Fn(&str) -> Option<PathBuf>) -> Option<PathBuf> {
    let absolute = |key| get(key).filter(|p| p.is_absolute());
    let base = if windows {
        absolute("APPDATA").or_else(|| absolute("USERPROFILE").map(|p| p.join("AppData/Roaming")))
    } else {
        absolute("XDG_CONFIG_HOME").or_else(|| absolute("HOME").map(|p| p.join(".config")))
    }?;
    Some(base.join("bevyistr"))
}

fn read_document(path: &Path) -> Result<DocumentMut, String> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(DocumentMut::new()),
        Err(e) => return Err(e.to_string()),
    };
    text.parse::<DocumentMut>()
        .map_err(|e| format!("Invalid bevyistr.toml: {e}"))
}

fn save_preferences(path: &Path, settings: &SolverPreferences) -> Result<(), String> {
    // Re-read before saving: preserve unrelated tables/keys, and never replace
    // a malformed file with defaults after a manual editing mistake.
    let mut doc = read_document(path)?;
    SolverPreferences::read(&doc)?;
    if doc.get("frontistr").is_none() {
        doc["frontistr"] = Item::Table(Default::default());
    }
    for (key, path) in [
        ("executable", Some(settings.executable.as_path())),
        ("partitioner", settings.partitioner.as_deref()),
        ("mpi_launcher", settings.mpi_launcher.as_deref()),
        (
            "last_output_directory",
            settings.last_output_directory.as_deref(),
        ),
    ] {
        let path = path
            .map(|p| p.to_str().ok_or("Path cannot be represented in UTF-8 TOML"))
            .transpose()?
            .unwrap_or("");
        doc["frontistr"][key] = value(path);
    }
    doc["frontistr"]["launch_mode"] = value(match settings.launch_mode {
        SolverLaunchMode::Direct => "direct",
        SolverLaunchMode::Mpi => "mpi",
    });
    doc["frontistr"]["mpi_ranks"] = value(i64::from(settings.mpi_ranks));
    doc["frontistr"]["openmp_threads"] = value(i64::from(settings.openmp_threads));
    write_document(path, &doc)
}

fn save_quick_guide_seen(path: &Path) -> Result<(), String> {
    update_ui(path, |ui| {
        ui.insert("quick_guide_seen", value(true));
    })
}

fn update_ui(path: &Path, edit: impl FnOnce(&mut dyn toml_edit::TableLike)) -> Result<(), String> {
    let mut doc = read_document(path)?;
    if doc.get("ui").is_none() {
        doc["ui"] = Item::Table(Default::default());
    }
    let ui = doc["ui"]
        .as_table_like_mut()
        .ok_or("[ui] must be a TOML table")?;
    edit(ui);
    write_document(path, &doc)
}

fn write_document(path: &Path, doc: &DocumentMut) -> Result<(), String> {
    let parent = path
        .parent()
        .ok_or("Settings path has no parent directory")?;
    std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    // Same-directory temporary file + replacement, including on Windows.
    // A failed write leaves the previous settings intact.
    let mut file = tempfile::NamedTempFile::new_in(parent).map_err(|e| e.to_string())?;
    file.write_all(doc.to_string().as_bytes())
        .map_err(|e| e.to_string())?;
    file.as_file().sync_all().map_err(|e| e.to_string())?;
    file.persist(path).map_err(|e| e.to_string())?;
    Ok(())
}

#[derive(Component)]
pub(crate) struct AppSettingsText;

pub(crate) fn save_settings_system(
    state: Res<FrontistrRunState>,
    mut settings: ResMut<AppSettings>,
) {
    if state.is_changed() {
        settings.save_changed(state.preferences());
    }
}

pub(crate) fn update_settings_text_system(
    settings: Res<AppSettings>,
    mut labels: Query<&mut Text, With<AppSettingsText>>,
) {
    for mut label in &mut labels {
        label.set_if_neq(Text::new(settings.label()));
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn workspace_round_trip_keeps_hidden_width_normal_size_and_other_settings() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("bevyistr.toml");
        std::fs::write(
            &path,
            "[frontistr]\nmpi_ranks = 6\n[ui]\nquick_guide_seen = true\nextra = 42\n",
        )
        .unwrap();
        let mut layout = LayoutPreferences::default();
        layout.widths = [220.5, 420.];
        layout.folded = [false, true];
        let mut window = Window::default();
        window.resolution.set(1090., 641.);
        layout.observe(&window, false);
        window.resolution.set(1920., 1080.);
        layout.observe(&window, true);
        layout.save(&path).unwrap();
        let settings = AppSettings::load(path.clone());
        assert_eq!(settings.layout, layout);
        assert!(settings.quick_guide_seen());
        assert_eq!(settings.solver.mpi_ranks, 6);
        assert_eq!(
            read_document(&path).unwrap()["ui"]["extra"].as_integer(),
            Some(42)
        );
        let mut world = World::new();
        let id = world.spawn((Window::default(), PrimaryWindow)).id();
        settings.layout.restore(&mut world);
        let panes = world.resource::<PaneState>();
        assert_eq!(panes.preferred, layout.widths);
        assert_eq!(panes.folded, layout.folded);
        let window = world.get::<Window>(id).unwrap();
        assert_eq!([window.width(), window.height()], [1090., 641.]);
        assert!(settings.layout.maximized);
    }

    #[test]
    fn invalid_layout_values_fall_back_independently_and_bad_toml_is_preserved() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("bevyistr.toml");
        assert_eq!(
            AppSettings::load(path.clone()).layout,
            LayoutPreferences::default()
        );
        std::fs::write(&path, "[ui]\nleft_pane_width = nan\nright_pane_width = 432\nwindow_width = -1\nwindow_height = 0\nleft_pane_collapsed = true\n").unwrap();
        let layout = AppSettings::load(path.clone()).layout;
        assert_eq!(layout.widths, [156., 432.]);
        assert_eq!(layout.folded, [true, false]);
        assert_eq!(layout.size, LayoutPreferences::default().size);
        for bad in ["[ui", "ui = 0"] {
            std::fs::write(&path, bad).unwrap();
            assert!(layout.save(&path).is_err());
            assert_eq!(std::fs::read_to_string(&path).unwrap(), bad);
        }
    }

    use super::*;

    #[test]
    fn solver_settings_load_and_save_alongside_legacy_navigation() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("bevyistr.toml");
        std::fs::write(
            &path,
            "[frontistr]\nmpi_ranks = 8\n[navigation]\nscheme = 'touchpad_space'\ncustom = 'keep'\n",
        ).unwrap();

        let mut settings = AppSettings::load(path.clone());
        assert!(settings.warning.is_none());
        assert_eq!(settings.solver.mpi_ranks, 8);
        let mut solver = settings.solver.clone();
        solver.mpi_ranks = 4;
        settings.save_changed(solver);
        assert!(settings.warning.is_none());

        let reloaded = AppSettings::load(path.clone());
        assert!(reloaded.warning.is_none());
        assert_eq!(reloaded.solver.mpi_ranks, 4);
        let document = read_document(&path).unwrap();
        assert_eq!(
            document["navigation"]["scheme"].as_str(),
            Some("touchpad_space")
        );
        assert_eq!(document["navigation"]["custom"].as_str(), Some("keep"));
    }

    #[test]
    fn quick_guide_can_be_dismissed_and_reopened_and_remembers_first_use() {
        use crate::ButtonInteraction;
        use crate::quick_guide::{self, GuidePanel, QuickGuide};

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("bevyistr.toml");
        std::fs::write(&path, "[frontistr]\nmpi_ranks = 8\n[ui]\ncustom = 'keep'\n").unwrap();

        let mut app = App::new();
        crate::widget_test_input::enable_bsn(&mut app);
        let settings = AppSettings::load(path.clone());
        app.insert_resource(QuickGuide::on_startup(&settings, true))
            .insert_resource(settings)
            .add_systems(Startup, |mut commands: Commands| {
                commands.spawn(Node::default()).with_children(|parent| {
                    quick_guide::spawn_launcher(parent);
                    quick_guide::spawn_panel(parent);
                });
            })
            .add_systems(Update, quick_guide::update);
        app.update();

        let panel = app
            .world_mut()
            .query_filtered::<Entity, With<GuidePanel>>()
            .single(app.world())
            .unwrap();
        let named = |app: &mut App, label: &str| {
            app.world_mut()
                .query::<(Entity, &Name)>()
                .iter(app.world())
                .find_map(|(entity, name)| (name.as_str() == label).then_some(entity))
                .unwrap()
        };
        let dismiss = named(&mut app, "QuickGuideDismiss");
        let launcher = named(&mut app, "QuickGuideLauncher");
        let display = |app: &App| app.world().get::<Node>(panel).unwrap().display;

        assert_eq!(display(&app), Display::None);
        let settings = AppSettings::load(path.clone());
        app.insert_resource(QuickGuide::on_startup(&settings, false));
        app.update();
        assert_eq!(display(&app), Display::Flex);

        app.world_mut()
            .entity_mut(dismiss)
            .insert(ButtonInteraction::Pressed);
        app.update();
        assert_eq!(display(&app), Display::None);

        let settings = AppSettings::load(path.clone());
        assert!(settings.quick_guide_seen());
        assert_eq!(settings.solver.mpi_ranks, 8);
        assert_eq!(
            read_document(&path).unwrap()["ui"]["custom"].as_str(),
            Some("keep")
        );
        app.insert_resource(QuickGuide::on_startup(&settings, false));
        app.update();
        assert_eq!(display(&app), Display::None);

        app.world_mut()
            .entity_mut(launcher)
            .insert(ButtonInteraction::Pressed);
        app.update();
        assert_eq!(display(&app), Display::Flex);
    }

    #[test]
    fn save_and_reload_paths_modes_and_output_hint() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nested/bevyistr.toml");
        let mut store = AppSettings::load(path.clone());
        let prefs = SolverPreferences {
            executable: PathBuf::from("C:\\Program Files\\解析's tools\\fistr1.exe"),
            partitioner: Some("/opt/frontistr/hecmw_part1".into()),
            mpi_launcher: Some("/opt/mpi/mpiexec".into()),
            launch_mode: SolverLaunchMode::Mpi,
            mpi_ranks: 8,
            openmp_threads: 4,
            last_output_directory: Some(dir.path().into()),
        };
        store.save_changed(prefs.clone());
        assert!(store.warning.is_none(), "{:?}", store.warning);
        assert_eq!(AppSettings::load(path.clone()).solver, prefs);
        let mut next = prefs.clone();
        next.mpi_ranks = 2;
        store.save_changed(next.clone());
        assert!(store.warning.is_none());
        assert_eq!(AppSettings::load(path).solver, next);
        let state = FrontistrRunState::from_preferences(&prefs);
        assert!(
            state.project().is_none(),
            "old output hint must not become a run target"
        );
        assert_eq!(state.preferences(), prefs);
    }

    #[test]
    fn malformed_or_invalid_settings_are_not_overwritten() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("bevyistr.toml");
        for text in [
            "[bad",
            "[frontistr]\nmpi_ranks = 0",
            "[frontistr]\nexecutable = 42",
            "[frontistr]\nlaunch_mode = 'unknown'",
        ] {
            std::fs::write(&path, text).unwrap();
            let mut store = AppSettings::load(path.clone());
            assert!(store.warning.is_some());
            let mut prefs = SolverPreferences::default();
            prefs.mpi_ranks = 3;
            store.save_changed(prefs);
            assert!(store.warning.is_some());
            assert_eq!(std::fs::read_to_string(&path).unwrap(), text);
        }
    }

    #[test]
    fn save_preserves_unrelated_settings() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("bevyistr.toml");
        std::fs::write(
            &path,
            "# user comment\n[view]\ncolor = 'material'\n[frontistr]\ncustom = 'keep'\n",
        )
        .unwrap();
        save_preferences(&path, &SolverPreferences::default()).unwrap();
        let doc = read_document(&path).unwrap();
        assert_eq!(doc["view"]["color"].as_str(), Some("material"));
        assert_eq!(doc["frontistr"]["custom"].as_str(), Some("keep"));
        assert!(
            std::fs::read_to_string(path)
                .unwrap()
                .contains("# user comment")
        );
    }

    #[test]
    fn config_location_is_independent_of_working_directory() {
        let root = std::env::temp_dir();
        let expected = root.join("bevyistr");
        assert_eq!(
            config_directory(true, |k| (k == "APPDATA").then(|| root.clone())),
            Some(expected.clone())
        );
        assert_eq!(
            config_directory(false, |k| (k == "XDG_CONFIG_HOME").then(|| root.clone())),
            Some(expected)
        );
        assert_eq!(
            config_directory(false, |k| match k {
                "XDG_CONFIG_HOME" => Some("relative".into()),
                "HOME" => Some(root.clone()),
                _ => None,
            }),
            Some(root.join(".config/bevyistr"))
        );
    }

    #[test]
    fn unwritable_settings_report_failure_without_panicking() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("bevyistr.toml");
        std::fs::create_dir(&path).unwrap();
        let mut store = AppSettings::load(path.clone());
        let mut prefs = SolverPreferences::default();
        prefs.mpi_ranks = 3;
        store.save_changed(prefs);
        assert!(store.warning.is_some());
        assert!(path.is_dir());
    }

    #[test]
    fn preferences_system_saves_changes_but_not_startup_or_transient_state() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("bevyistr.toml");
        let store = AppSettings::load(path.clone());
        let mut prefs = store.solver.clone();
        let mut app = App::new();
        app.insert_resource(FrontistrRunState::from_preferences(&prefs));
        app.insert_resource(store);
        app.add_systems(Update, save_settings_system);
        app.update();
        assert!(!path.exists());
        prefs.executable = "C:/FrontISTR/bin/fistr1.exe".into();
        prefs.launch_mode = SolverLaunchMode::Mpi;
        prefs.mpi_ranks = 2;
        *app.world_mut().resource_mut::<FrontistrRunState>() =
            FrontistrRunState::from_preferences(&prefs);
        app.update();
        assert_eq!(AppSettings::load(path.clone()).solver, prefs);
        let before = std::fs::read(&path).unwrap();
        app.world_mut()
            .resource_mut::<FrontistrRunState>()
            .clear_export_target();
        app.update();
        assert_eq!(std::fs::read(path).unwrap(), before);
    }
}
