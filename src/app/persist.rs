//! Per-user settings that survive a restart: one TOML file in the platform's
//! configuration folder.
//!
//! ```text
//! %APPDATA%\rFEA\settings.toml                          (Windows)
//! ~/Library/Application Support/rFEA/settings.toml      (macOS)
//! $XDG_CONFIG_HOME/rfea/settings.toml, ~/.config/rfea/… (Linux, BSD)
//! ```
//!
//! `RFEA_CONFIG` overrides the whole path, which is what a portable install (or
//! a test) needs. The file is read **before** the window is created, so the
//! saved size, position and maximized state are applied by the platform window
//! itself instead of being corrected a frame later.
//!
//! # Adding a setting
//!
//! Every user-facing setting belongs in [`SettingsFile`], or in a struct it
//! reaches ([`GuiColors`], [`ConsoleLayout`], [`WindowState`]). Those carry
//! `serde` derives with `#[serde(default)]`, so:
//!
//! - a new field is written and read automatically, and an old file that does
//!   not contain it keeps the value from `Default`;
//! - `every_setting_round_trips_through_the_file` builds its fixture without
//!   `..Default::default()`, so adding a field breaks the *compilation* of that
//!   test - add the field there, and it is covered.
//!
//! Settings that live somewhere else (a resource of another subsystem) are
//! persisted by adding a `set_*` call to [`capture_settings`] and a table to
//! [`SettingsFile`]; a field marked `#[serde(skip)]` is a bug.
//!
//! # Failure behaviour
//!
//! Nothing here is allowed to stop the application: a missing folder, an
//! unreadable file or a failed write only produce one console line. An
//! unreadable file is copied to `settings.toml.bak` before the defaults are used,
//! a file written by a newer rFEA is left untouched ([`LoadStatus::Newer`]), and
//! a write replaces the file atomically (`settings.toml.tmp` + rename).

use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use anyhow::{Result, anyhow};
use bevy::ecs::system::NonSendMarker;
use bevy::prelude::*;
use bevy::window::{
    Monitor, PrimaryWindow, WindowCloseRequested, WindowMoved, WindowPosition, WindowResized,
    WindowResolution,
};
use bevy::winit::WINIT_WINDOWS;
use serde::{Deserialize, Serialize};

use crate::command::{CommandLog, LogKind, LogLine};

use super::settings::{
    ConsoleLayout, FontSettings, GizmoSettings, GridLook, GridSettings, GuiColors, MenuSettings,
    NavigationStyle,
};
use crate::i18n::Language;

/// Version of the settings schema; raised when an old file needs migrating.
const SETTINGS_VERSION: u32 = 1;

/// File name used inside the per-user configuration folder.
const SETTINGS_FILE: &str = "settings.toml";

/// Environment variable that replaces the whole path of the settings file.
const CONFIG_ENV: &str = "RFEA_CONFIG";

/// Window size used when the file has none yet, in physical pixels.
const DEFAULT_WINDOW_SIZE: (u32, u32) = (1280, 720);

/// How long a change waits before it is written.
///
/// Dragging a window or a color picker produces one change per frame; the delay
/// turns that into a few writes per second instead of sixty.
const SAVE_INTERVAL: Duration = Duration::from_secs(1);

/// Comment the settings file starts with.
const FILE_HEADER: &str = "# rFEA settings - restored on the next start.\n\
                           # Delete this file to go back to the defaults; unknown keys are ignored.\n\
                           \n";

/// Configuration folder layout a platform uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Os {
    /// `%APPDATA%\<app>`
    Windows,
    /// `~/Library/Application Support/<app>`
    Mac,
    /// `$XDG_CONFIG_HOME/<app>`, falling back to `~/.config/<app>`
    Xdg,
}

/// Platform this build resolves its configuration folder for.
pub(crate) const OS: Os = if cfg!(windows) {
    Os::Windows
} else if cfg!(target_os = "macos") {
    Os::Mac
} else {
    Os::Xdg
};

impl Os {
    /// Folder created below the platform's configuration directory.
    ///
    /// Windows and macOS use the product name, the XDG layout uses the
    /// lowercase app id (the same string the Wayland app id and the desktop file
    /// are named after).
    fn app_dir(self) -> &'static str {
        match self {
            Self::Windows | Self::Mac => "rFEA",
            Self::Xdg => "rfea",
        }
    }
}

/// The settings file of `os`, or `None` when the environment has no home folder.
///
/// `env` is a lookup so the whole platform table is testable without touching
/// the process environment.
pub(crate) fn config_path(os: Os, env: &dyn Fn(&str) -> Option<String>) -> Option<PathBuf> {
    if let Some(path) = env(CONFIG_ENV).filter(|path| !path.is_empty()) {
        return Some(PathBuf::from(path));
    }

    let base = match os {
        Os::Windows => env("APPDATA").map(PathBuf::from),
        Os::Mac => {
            env("HOME").map(|home| Path::new(&home).join("Library").join("Application Support"))
        }
        Os::Xdg => env("XDG_CONFIG_HOME")
            .filter(|dir| !dir.is_empty())
            .map(PathBuf::from)
            .or_else(|| env("HOME").map(|home| Path::new(&home).join(".config"))),
    }?;

    Some(base.join(os.app_dir()).join(SETTINGS_FILE))
}

/// The settings file of the current user.
fn default_config_path() -> Option<PathBuf> {
    config_path(OS, &|name| std::env::var(name).ok())
}

/// Geometry and maximized state of the main window, in physical pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub(crate) struct WindowState {
    /// Inner width in physical pixels.
    pub(crate) width: u32,
    /// Inner height in physical pixels.
    pub(crate) height: u32,
    /// Left edge in physical pixels; `None` until the window has been placed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) x: Option<i32>,
    /// Top edge in physical pixels; `None` until the window has been placed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) y: Option<i32>,
    /// Whether the window was maximized when it was last seen.
    pub(crate) maximized: bool,
}

impl Default for WindowState {
    fn default() -> Self {
        Self {
            width: DEFAULT_WINDOW_SIZE.0,
            height: DEFAULT_WINDOW_SIZE.1,
            x: None,
            y: None,
            maximized: false,
        }
    }
}

impl WindowState {
    /// Where the window is created, or `Automatic` while it has never been moved.
    pub(crate) fn position(self) -> WindowPosition {
        match (self.x, self.y) {
            (Some(x), Some(y)) => WindowPosition::At(IVec2::new(x, y)),
            _ => WindowPosition::Automatic,
        }
    }

    /// Size the window is created with, in physical pixels.
    pub(crate) fn resolution(self) -> WindowResolution {
        WindowResolution::new(self.width, self.height)
    }
}

/// A monitor's rectangle, in physical pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct MonitorRect {
    /// Top-left corner of the monitor in the virtual desktop.
    pub(crate) position: IVec2,
    /// Size of the monitor in physical pixels.
    pub(crate) size: UVec2,
}

impl MonitorRect {
    /// Right edge.
    fn right(self) -> i64 {
        i64::from(self.position.x) + i64::from(self.size.x)
    }

    /// Bottom edge.
    fn bottom(self) -> i64 {
        i64::from(self.position.y) + i64::from(self.size.y)
    }

    /// Area shared with a `size`-sized rectangle at `position`, `0` when apart.
    fn overlap(self, position: IVec2, size: UVec2) -> i64 {
        let left = i64::from(position.x).max(i64::from(self.position.x));
        let top = i64::from(position.y).max(i64::from(self.position.y));
        let right = (i64::from(position.x) + i64::from(size.x)).min(self.right());
        let bottom = (i64::from(position.y) + i64::from(size.y)).min(self.bottom());
        let (width, height) = (right - left, bottom - top);
        if width > 0 && height > 0 {
            width * height
        } else {
            0
        }
    }

    /// Squared distance between the centre of the monitor and of a window.
    fn distance(self, position: IVec2, size: UVec2) -> i64 {
        let centre = |start: i32, length: u32| i64::from(start) + i64::from(length) / 2;
        let x = centre(self.position.x, self.size.x) - centre(position.x, size.x);
        let y = centre(self.position.y, self.size.y) - centre(position.y, size.y);
        x * x + y * y
    }
}

/// Moves `state` onto a monitor that exists right now.
///
/// A saved position can point at a screen that has been unplugged, or at a
/// resolution that no longer exists: the window would then open outside the
/// desktop, where the user cannot reach it. The best overlapping monitor wins,
/// the nearest one when the window is entirely off every screen, and the window
/// is shrunk to that monitor when it is larger than the screen.
pub(crate) fn fit_to_monitors(state: WindowState, monitors: &[MonitorRect]) -> WindowState {
    let (Some(x), Some(y)) = (state.x, state.y) else {
        // The window has never been placed: let the window manager decide.
        return state;
    };
    let position = IVec2::new(x, y);
    let size = UVec2::new(state.width.max(1), state.height.max(1));

    let best = monitors
        .iter()
        .copied()
        .filter(|monitor| monitor.overlap(position, size) > 0)
        .max_by_key(|monitor| monitor.overlap(position, size))
        .or_else(|| {
            monitors
                .iter()
                .copied()
                .min_by_key(|monitor| monitor.distance(position, size))
        });
    let Some(best) = best else {
        // No monitor is known yet (headless run, or a backend without monitors).
        return state;
    };

    // Only shrink: a window that already fits keeps the size the user chose.
    let width = state.width.min(best.size.x).max(1);
    let height = state.height.min(best.size.y).max(1);
    let max_x = (best.right() - i64::from(width)) as i32;
    let max_y = (best.bottom() - i64::from(height)) as i32;

    WindowState {
        width,
        height,
        x: Some(x.clamp(best.position.x, max_x)),
        y: Some(y.clamp(best.position.y, max_y)),
        maximized: state.maximized,
    }
}

/// What reading the settings file found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum LoadStatus {
    /// The file was read and is the state the app runs with.
    Loaded,
    /// There is no file yet; the defaults are in use.
    Missing,
    /// No configuration folder could be resolved; nothing is read or written.
    Disabled,
    /// The file could not be read or parsed.
    Unreadable {
        /// Why the file was rejected, on one line.
        error: String,
        /// Whether the rejected file was kept next to itself as `.bak`.
        backup: bool,
    },
    /// The file was written by a newer rFEA and is left untouched.
    Newer {
        /// Schema version of the file.
        version: u32,
    },
}

impl LoadStatus {
    /// The console line reporting this status, or `None` when there is nothing to say.
    fn line(&self, path: Option<&Path>) -> Option<LogLine> {
        let shown = path.map_or_else(|| "?".to_owned(), |path| path.display().to_string());
        match self {
            Self::Loaded => Some(LogLine::new(
                LogKind::Info,
                format!("settings loaded from {shown}"),
            )),
            Self::Missing => Some(LogLine::new(
                LogKind::Info,
                format!("settings: no file yet, defaults in use ({shown})"),
            )),
            Self::Disabled => Some(LogLine::new(
                LogKind::Info,
                "settings not persisted: this platform has no configuration folder".to_owned(),
            )),
            Self::Unreadable { error, backup } => {
                let kept = if *backup {
                    " - the previous file was kept as settings.toml.bak"
                } else {
                    ""
                };
                Some(LogLine::new(
                    LogKind::Error,
                    format!("settings unreadable, defaults in use: {error}{kept}"),
                ))
            }
            Self::Newer { version } => Some(LogLine::new(
                LogKind::Error,
                format!(
                    "settings file is from a newer rFEA (version {version}, this build writes \
                     {SETTINGS_VERSION}) - not loaded and not overwritten ({shown})"
                ),
            )),
        }
    }
}

/// Everything `settings.toml` holds.
///
/// This is the schema: a setting that is not reachable from here is not
/// persisted (see the module documentation).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub(crate) struct SettingsFile {
    /// Schema version, so a file from a newer rFEA is not mistaken for this one.
    version: u32,
    /// Geometry and maximized state of the main window.
    window: WindowState,
    /// GUI and console colors.
    colors: GuiColors,
    /// Where the command-line console is docked and how thick it is.
    console: ConsoleLayout,
    /// Size of the UI text.
    fonts: FontSettings,
    /// Language the user-interface chrome is drawn in.
    language: Language,
    /// Mouse chords that orbit, pan and zoom the 3D view.
    navigation: NavigationStyle,
    /// Where the orientation gizmo sits and how big it is.
    gizmo: GizmoSettings,
    /// Background colour and opacity of the contextual menus.
    menu: MenuSettings,
    /// The grid's user settings: fading distance and the two line greys.
    ///
    /// The grid's visibility, cell size and subdivision count are **not** here:
    /// they describe the ground plane of the model, so they belong to the project
    /// and will be saved with the project file - not per user. The axis lines are
    /// not here either: the `X` axis is always red and the `Y` axis always green.
    grid: GridLook,
}

impl Default for SettingsFile {
    /// The defaults of every subsystem, at the current schema version.
    fn default() -> Self {
        Self {
            version: SETTINGS_VERSION,
            window: WindowState::default(),
            colors: GuiColors::default(),
            console: ConsoleLayout::default(),
            fonts: FontSettings::default(),
            language: Language::default(),
            navigation: NavigationStyle::default(),
            gizmo: GizmoSettings::default(),
            menu: MenuSettings::default(),
            grid: GridLook::default(),
        }
    }
}

impl SettingsFile {
    /// Geometry and maximized state of the main window.
    pub(crate) fn window(&self) -> WindowState {
        self.window
    }

    /// GUI and console colors.
    pub(crate) fn colors(&self) -> GuiColors {
        self.colors
    }

    /// Where the console is docked and how thick it is.
    pub(crate) fn console(&self) -> ConsoleLayout {
        self.console
    }

    /// Size of the UI text.
    pub(crate) fn fonts(&self) -> FontSettings {
        self.fonts
    }

    /// Language the user-interface chrome is drawn in.
    pub(crate) fn language(&self) -> Language {
        self.language
    }

    /// Mouse chords that orbit, pan and zoom the 3D view.
    pub(crate) fn navigation(&self) -> NavigationStyle {
        self.navigation
    }

    /// Where the orientation gizmo sits and how big it is.
    pub(crate) fn gizmo(&self) -> GizmoSettings {
        self.gizmo
    }

    /// Background colour and opacity of the contextual menus.
    pub(crate) fn menu(&self) -> MenuSettings {
        self.menu
    }

    /// The grid's user settings: fading distance and the two line greys.
    pub(crate) fn grid(&self) -> GridLook {
        self.grid
    }

    /// The file with every value pulled back into its allowed range.
    ///
    /// A hand-edited file can hold a font size of `0.0` or `nan`; normalizing it
    /// on the way in keeps the invalid value from ever reaching egui.
    fn clamped(mut self) -> Self {
        self.fonts = self.fonts.clamped();
        self.gizmo = self.gizmo.clamped();
        self.menu = self.menu.clamped();
        self
    }
}

/// The per-user settings file: where it lives, what it holds and whether that is
/// already on disk.
///
/// The resource is the single place that writes `settings.toml`; systems and
/// commands describe the change (`set_*`, `Effect::SaveSettings`) and the saving
/// policy lives here.
#[derive(Resource, Debug)]
pub(crate) struct ConfigStore {
    /// Where the file is read from and written to; `None` when no folder exists.
    path: Option<PathBuf>,
    /// The settings as they will be written on the next save.
    file: SettingsFile,
    /// Whether `file` holds something the file on disk does not.
    dirty: bool,
    /// When `file` was last written, used to throttle the saves.
    written: Instant,
    /// What reading the file found, reported once in the console.
    status: LoadStatus,
}

impl ConfigStore {
    /// Reads the settings of this user, falling back to the defaults.
    pub(crate) fn load() -> Self {
        Self::open(default_config_path(), Instant::now())
    }

    /// Reads the settings file at `path`, reporting what was found.
    ///
    /// `now` is the reference point of the save throttle, so the tests can drive
    /// [`Self::save_if_due`] without waiting.
    fn open(path: Option<PathBuf>, now: Instant) -> Self {
        let Some(path) = path else {
            return Self {
                path: None,
                file: SettingsFile::default(),
                dirty: false,
                written: now,
                status: LoadStatus::Disabled,
            };
        };

        let (file, status) = read_settings(&path);
        Self {
            path: Some(path),
            file,
            dirty: false,
            written: now,
            status,
        }
    }

    /// The settings as they will be written.
    pub(crate) fn settings(&self) -> &SettingsFile {
        &self.file
    }

    /// Where the settings file lives, `None` when nothing can be written.
    pub(crate) fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    /// What reading the file found.
    pub(crate) fn status(&self) -> &LoadStatus {
        &self.status
    }

    /// Replaces the GUI colors, marking the file dirty when they differ.
    pub(crate) fn set_colors(&mut self, colors: GuiColors) {
        if self.file.colors != colors {
            self.file.colors = colors;
            self.dirty = true;
        }
    }

    /// Replaces the console layout, marking the file dirty when it differs.
    pub(crate) fn set_console(&mut self, console: ConsoleLayout) {
        if self.file.console != console {
            self.file.console = console;
            self.dirty = true;
        }
    }

    /// Replaces the UI font size, marking the file dirty when it differs.
    pub(crate) fn set_fonts(&mut self, fonts: FontSettings) {
        let fonts = fonts.clamped();
        if self.file.fonts != fonts {
            self.file.fonts = fonts;
            self.dirty = true;
        }
    }

    /// Replaces the interface language, marking the file dirty when it differs.
    pub(crate) fn set_language(&mut self, language: Language) {
        if self.file.language != language {
            self.file.language = language;
            self.dirty = true;
        }
    }

    /// Replaces the 3D navigation style, marking the file dirty when it differs.
    pub(crate) fn set_navigation(&mut self, navigation: NavigationStyle) {
        if self.file.navigation != navigation {
            self.file.navigation = navigation;
            self.dirty = true;
        }
    }

    /// Replaces the orientation gizmo placement, marking the file dirty when it
    /// differs.
    pub(crate) fn set_gizmo(&mut self, gizmo: GizmoSettings) {
        let gizmo = gizmo.clamped();
        if self.file.gizmo != gizmo {
            self.file.gizmo = gizmo;
            self.dirty = true;
        }
    }

    /// Replaces the contextual menu appearance, marking the file dirty when it
    /// differs.
    pub(crate) fn set_menu(&mut self, menu: MenuSettings) {
        let menu = menu.clamped();
        if self.file.menu != menu {
            self.file.menu = menu;
            self.dirty = true;
        }
    }

    /// Replaces the ground grid's user settings, marking the file dirty when they
    /// differ.
    ///
    /// Only the fading distance and the two greys are user settings: the grid's
    /// visibility, cell size and subdivision count belong to the project, so
    /// changing them never touches this file.
    pub(crate) fn set_grid(&mut self, grid: GridLook) {
        let grid = GridLook {
            fade: grid.fade(),
            colors: grid.colors,
        };
        if self.file.grid != grid {
            self.file.grid = grid;
            self.dirty = true;
        }
    }

    /// Replaces the window geometry, marking the file dirty when it differs.
    pub(crate) fn set_window(&mut self, window: WindowState) {
        if self.file.window != window {
            self.file.window = window;
            self.dirty = true;
        }
    }

    /// Writes the file when it is out of date and [`SAVE_INTERVAL`] has passed.
    ///
    /// Returns `None` when there was nothing to do, so the caller can stay quiet.
    pub(crate) fn save_if_due(&mut self, now: Instant) -> Option<Result<PathBuf>> {
        if !self.dirty || now.duration_since(self.written) < SAVE_INTERVAL {
            return None;
        }
        Some(self.save(now))
    }

    /// Writes the file when it is out of date, ignoring the throttle.
    ///
    /// This is the exit path: the process is about to end, so waiting for the
    /// interval would lose the last change.
    pub(crate) fn save_if_dirty(&mut self, now: Instant) -> Option<Result<PathBuf>> {
        self.dirty.then(|| self.save(now))
    }

    /// Writes the file now, whether or not it changed.
    pub(crate) fn save_now(&mut self, now: Instant) -> Result<PathBuf> {
        self.save(now)
    }

    /// Serializes `file` over the settings file and clears the dirty flag.
    fn save(&mut self, now: Instant) -> Result<PathBuf> {
        let Some(path) = self.path.clone() else {
            return Err(anyhow!(
                "settings are not available: this platform has no configuration folder"
            ));
        };
        if let LoadStatus::Newer { version } = self.status {
            return Err(anyhow!(
                "the settings file is from a newer rFEA (version {version}) and is left untouched"
            ));
        }

        write_settings(&path, &self.file)?;
        self.dirty = false;
        self.written = now;
        Ok(path)
    }
}

/// Reads and validates `path`, keeping an unreadable file next to itself.
fn read_settings(path: &Path) -> (SettingsFile, LoadStatus) {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return (SettingsFile::default(), LoadStatus::Missing);
        }
        Err(error) => {
            return (
                SettingsFile::default(),
                LoadStatus::Unreadable {
                    error: one_line(&error.to_string()),
                    backup: false,
                },
            );
        }
    };

    let parsed = toml::from_str::<SettingsFile>(&text);
    match parsed {
        // An older file simply lacks keys; every field of the schema has a default.
        Ok(file) if file.version <= SETTINGS_VERSION => (file.clamped(), LoadStatus::Loaded),
        Ok(file) => {
            warn!(
                "settings file {} is version {} but this build writes {SETTINGS_VERSION}",
                path.display(),
                file.version
            );
            (
                SettingsFile::default(),
                LoadStatus::Newer {
                    version: file.version,
                },
            )
        }
        Err(error) => {
            // The user put work into a hand-edited file: keep it instead of
            // overwriting it with the defaults on the next save.
            let backup = keep_backup(path);
            (
                SettingsFile::default(),
                LoadStatus::Unreadable {
                    error: one_line(&error.to_string()),
                    backup,
                },
            )
        }
    }
}

/// Copies `path` to `path.bak`, reporting whether it worked.
fn keep_backup(path: &Path) -> bool {
    match std::fs::copy(path, sibling(path, ".bak")) {
        Ok(_) => true,
        Err(error) => {
            warn!("could not keep a copy of {}: {error}", path.display());
            false
        }
    }
}

/// Writes `file` to `path`, replacing the file atomically.
///
/// The new content goes to `path.tmp` first and is renamed over the target, so an
/// interrupted write leaves either the old or the new file, never a truncated one.
fn write_settings(path: &Path, file: &SettingsFile) -> Result<()> {
    let body = toml::to_string_pretty(file)
        .map_err(|error| anyhow!("serializing the settings: {error}"))?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|error| anyhow!("creating {}: {error}", parent.display()))?;
    }

    let temporary = sibling(path, ".tmp");
    std::fs::write(&temporary, format!("{FILE_HEADER}{body}"))
        .map_err(|error| anyhow!("writing {}: {error}", temporary.display()))?;
    std::fs::rename(&temporary, path)
        .map_err(|error| anyhow!("replacing {}: {error}", path.display()))?;
    Ok(())
}

/// `path` with `suffix` appended to the file name (`settings.toml.tmp`).
fn sibling(path: &Path, suffix: &str) -> PathBuf {
    let mut name = OsString::from(path.as_os_str());
    name.push(suffix);
    PathBuf::from(name)
}

/// Collapses a multi-line error report (the TOML parser explains positions) into
/// one line the console can show.
fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Composes persistence: restore once at startup, then capture and save changes.
pub struct PersistPlugin;

impl Plugin for PersistPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, (apply_saved_window, report_settings))
            // `Last` runs after `PostUpdate`, so an edit made by an egui panel is
            // captured in the same frame it happened, next to the exit check.
            .add_systems(Last, (capture_settings, save_settings).chain());
    }
}

/// Tells the console what reading the settings file found.
fn report_settings(store: Res<ConfigStore>, mut log: ResMut<CommandLog>) {
    if let Some(line) = store.status().line(store.path()) {
        log.push(line);
    }
}

/// Applies the saved geometry once the window and the monitors exist.
///
/// Size and position were already used when the window was created; what is left
/// is correcting them against the screens that are connected *now* and asking for
/// the maximized state, which the window backend applies on the next frame.
fn apply_saved_window(
    store: Res<ConfigStore>,
    mut windows: Query<&mut Window, With<PrimaryWindow>>,
    monitors: Query<&Monitor>,
) {
    let Ok(mut window) = windows.single_mut() else {
        return;
    };

    let screens: Vec<MonitorRect> = monitors
        .iter()
        .map(|monitor| MonitorRect {
            position: monitor.physical_position,
            size: UVec2::new(monitor.physical_width, monitor.physical_height),
        })
        .collect();

    let saved = store.settings().window();
    let fitted = fit_to_monitors(saved, &screens);
    if fitted != saved {
        window
            .resolution
            .set_physical_resolution(fitted.width, fitted.height);
        window.position = fitted.position();
    }

    if fitted.maximized {
        window.set_maximized(true);
    }
}

/// Copies the state of every persisted setting into the store.
///
/// Bevy keeps `Window::position` and `Window::resolution` in sync with the real
/// window, so the geometry only has to be read after a move or a resize. The
/// maximized state is the exception: `Window` only carries the *request*, so the
/// `winit` window is asked - which is why this system is pinned to the main thread
/// with [`NonSendMarker`].
#[allow(clippy::too_many_arguments)]
fn capture_settings(
    mut store: ResMut<ConfigStore>,
    colors: Res<GuiColors>,
    console: Res<ConsoleLayout>,
    fonts: Res<FontSettings>,
    language: Res<Language>,
    navigation: Res<NavigationStyle>,
    gizmo: Res<GizmoSettings>,
    menu: Res<MenuSettings>,
    grid: Res<GridSettings>,
    mut moved: MessageReader<WindowMoved>,
    mut resized: MessageReader<WindowResized>,
    windows: Query<(Entity, &Window), With<PrimaryWindow>>,
    _main_thread: NonSendMarker,
) {
    if colors.is_changed() {
        store.set_colors(*colors);
    }
    if console.is_changed() {
        store.set_console(*console);
    }
    if fonts.is_changed() {
        store.set_fonts(*fonts);
    }
    if language.is_changed() {
        store.set_language(*language);
    }
    if navigation.is_changed() {
        store.set_navigation(*navigation);
    }
    if gizmo.is_changed() {
        store.set_gizmo(*gizmo);
    }
    if menu.is_changed() {
        store.set_menu(*menu);
    }
    if grid.is_changed() {
        // Only the fading distance and the greys are persisted; a cell size, a
        // subdivision or a visibility change is project state and leaves the file
        // untouched.
        store.set_grid(grid.look());
    }

    if moved.read().count() + resized.read().count() == 0 {
        return;
    }
    let Ok((entity, window)) = windows.single() else {
        return;
    };

    let maximized = WINIT_WINDOWS
        .with_borrow(|windows| {
            windows
                .get_window(entity)
                .map(|window| window.is_maximized())
        })
        .unwrap_or(false);
    let placed = match window.position {
        WindowPosition::At(position) => Some(position),
        _ => None,
    };

    // A maximized window reports the maximized rectangle; keeping the previous
    // one means that un-maximizing later restores the size the user chose.
    let state = if maximized {
        let previous = store.settings().window();
        WindowState {
            maximized: true,
            ..previous
        }
    } else {
        WindowState {
            width: window.resolution.physical_width(),
            height: window.resolution.physical_height(),
            x: placed.map(|position| position.x),
            y: placed.map(|position| position.y),
            maximized: false,
        }
    };
    store.set_window(state);
}

/// Writes the settings file: on exit, and every [`SAVE_INTERVAL`] while running.
fn save_settings(
    mut store: ResMut<ConfigStore>,
    mut exits: MessageReader<AppExit>,
    mut close_requests: MessageReader<WindowCloseRequested>,
    mut log: ResMut<CommandLog>,
) {
    // A close request and the exit message can arrive in the same frame; either
    // of them means the process is about to end and the throttle has to be ignored.
    let exiting = exits.read().count() + close_requests.read().count() > 0;
    let now = Instant::now();

    let saved = if exiting {
        store.save_if_dirty(now)
    } else {
        store.save_if_due(now)
    };
    match saved {
        None => {}
        Some(Ok(_)) => {}
        // The user is watching the application go away: say what was lost.
        Some(Err(error)) if exiting => log.push(LogLine::new(
            LogKind::Error,
            format!("settings not saved: {error:#}"),
        )),
        // A failing disk must not fill the log every second; the process log
        // keeps the detail.
        Some(Err(error)) => error!("settings not saved: {error:#}"),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU32, Ordering};

    use bevy_egui::egui::Color32;

    use super::*;
    use crate::app::settings::{
        BackgroundMode, BackgroundTheme, ConsolePalette, DockSide, FONT_SIZE_MAX, FONT_SIZE_MIN,
        GizmoCorner, Gradient, GradientDirection, GridColors,
    };

    /// An environment lookup over a fixed table of variables.
    fn environment<'a>(vars: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<String> + 'a {
        move |name| {
            vars.iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| (*value).to_owned())
        }
    }

    /// A throw-away folder in the temporary directory.
    struct TempDir {
        /// Folder created by [`TempDir::new`] and removed on drop.
        path: PathBuf,
    }

    impl TempDir {
        /// Creates an empty folder whose name is unique to this process and call.
        fn new(name: &str) -> Self {
            static COUNTER: AtomicU32 = AtomicU32::new(0);
            let unique = COUNTER.fetch_add(1, Ordering::Relaxed);
            let path =
                std::env::temp_dir().join(format!("rfea-{name}-{}-{unique}", std::process::id()));
            std::fs::create_dir_all(&path).expect("the temporary directory is writable");
            Self { path }
        }

        /// Path of the settings file inside the folder.
        fn file(&self) -> PathBuf {
            self.path.join(SETTINGS_FILE)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.path);
        }
    }

    /// A settings file with every value away from its default.
    ///
    /// The struct literals are deliberately complete - no `..Default::default()`:
    /// adding a setting therefore stops this test from compiling, which is the
    /// reminder that the new setting has to round-trip through the file too.
    fn non_default_settings() -> SettingsFile {
        SettingsFile {
            version: SETTINGS_VERSION,
            window: WindowState {
                width: 1600,
                height: 900,
                x: Some(120),
                y: Some(80),
                maximized: true,
            },
            colors: GuiColors {
                background: BackgroundTheme {
                    mode: BackgroundMode::Solid,
                    color: Color32::from_rgb(0x10, 0x20, 0x30),
                    gradient: Gradient {
                        end_color: Color32::from_rgb(0x40, 0x50, 0x60),
                        direction: GradientDirection::DiagonalUp,
                    },
                },
                console: ConsolePalette {
                    background: Color32::from_rgb(1, 2, 3),
                    text: Color32::from_rgb(4, 5, 6),
                },
            },
            console: ConsoleLayout {
                visible: false,
                dock: DockSide::Left,
                size: 512.0,
            },
            fonts: FontSettings {
                menu: 22.0,
                console: 16.0,
            },
            language: Language::French,
            navigation: NavigationStyle::Maya,
            // Deliberately not the defaults: the round-trip test compares the
            // whole struct, so this is what proves the gizmo is persisted.
            gizmo: GizmoSettings {
                corner: GizmoCorner::BottomLeft,
                size: 180.0,
            },
            menu: MenuSettings {
                background: Color32::from_rgb(0x20, 0x22, 0x28),
                opacity: 0.6,
                text: Color32::from_rgb(0xF0, 0xE0, 0xD0),
                font_size: 15.0,
            },
            // Only the fading distance and the two greys are a user setting; the
            // grid's visibility, cell size and subdivision count belong to the
            // project, and the axis lines stay red and green.
            grid: GridLook {
                fade: 120.0,
                colors: GridColors {
                    minor: Color32::from_rgb(0x70, 0x70, 0x70),
                    major: Color32::from_rgb(0xA0, 0xA0, 0xA0),
                },
            },
        }
    }

    #[test]
    fn windows_stores_the_file_in_the_roaming_application_data() {
        let env = environment(&[("APPDATA", r"C:\Users\ada\AppData\Roaming")]);
        assert_eq!(
            config_path(Os::Windows, &env),
            Some(
                PathBuf::from(r"C:\Users\ada\AppData\Roaming")
                    .join("rFEA")
                    .join(SETTINGS_FILE)
            )
        );
    }

    #[test]
    fn macos_stores_the_file_in_application_support() {
        let env = environment(&[("HOME", "/Users/ada")]);
        assert_eq!(
            config_path(Os::Mac, &env),
            Some(
                PathBuf::from("/Users/ada/Library/Application Support")
                    .join("rFEA")
                    .join(SETTINGS_FILE)
            )
        );
    }

    #[test]
    fn linux_uses_the_xdg_config_home() {
        let env = environment(&[
            ("XDG_CONFIG_HOME", "/home/ada/.config"),
            ("HOME", "/home/ada"),
        ]);
        assert_eq!(
            config_path(Os::Xdg, &env),
            Some(
                PathBuf::from("/home/ada/.config")
                    .join("rfea")
                    .join(SETTINGS_FILE)
            )
        );
    }

    #[test]
    fn linux_falls_back_to_dot_config_in_the_home_folder() {
        let env = environment(&[("HOME", "/home/ada")]);
        assert_eq!(
            config_path(Os::Xdg, &env),
            Some(
                PathBuf::from("/home/ada/.config")
                    .join("rfea")
                    .join(SETTINGS_FILE)
            )
        );
        // An empty `XDG_CONFIG_HOME` means "not set", not "the root folder".
        let env = environment(&[("XDG_CONFIG_HOME", ""), ("HOME", "/home/ada")]);
        assert_eq!(
            config_path(Os::Xdg, &env),
            Some(
                PathBuf::from("/home/ada/.config")
                    .join("rfea")
                    .join(SETTINGS_FILE)
            )
        );
    }

    #[test]
    fn the_environment_can_override_the_whole_path() {
        let env = environment(&[
            (CONFIG_ENV, "/portable/rfea.toml"),
            ("APPDATA", r"C:\Users\ada\AppData\Roaming"),
        ]);
        assert_eq!(
            config_path(Os::Windows, &env),
            Some(PathBuf::from("/portable/rfea.toml"))
        );
    }

    #[test]
    fn no_home_folder_means_no_settings_file() {
        let env = environment(&[]);
        assert_eq!(config_path(Os::Windows, &env), None);
        assert_eq!(config_path(Os::Mac, &env), None);
        assert_eq!(config_path(Os::Xdg, &env), None);
    }

    #[test]
    fn every_setting_round_trips_through_the_file() {
        let dir = TempDir::new("round-trip");
        let path = dir.file();
        let file = non_default_settings();

        write_settings(&path, &file).expect("the settings file is writable");
        let (parsed, status) = read_settings(&path);

        assert_eq!(status, LoadStatus::Loaded);
        assert_eq!(parsed, file, "a setting was lost in the round trip");
        // The human-readable header is part of the file, not of the settings.
        let written = std::fs::read_to_string(&path).unwrap();
        assert!(written.starts_with("# rFEA settings"), "{written}");
    }

    #[test]
    fn the_file_is_readable_toml_with_the_documented_sections() {
        let text = toml::to_string_pretty(&non_default_settings()).unwrap();
        for expected in [
            "version = 1",
            "[window]",
            "width = 1600",
            "maximized = true",
            "[colors.background]",
            "mode = \"solid\"",
            "color = \"#102030\"",
            "[colors.background.gradient]",
            "end-color = \"#405060\"",
            "direction = \"diagonal-up\"",
            "[colors.console]",
            "[console]",
            "dock = \"left\"",
            "visible = false",
            "[fonts]",
            "menu = 22.0",
            "console = 16.0",
            "language = \"french\"",
            "navigation = \"maya\"",
            "[gizmo]",
            "corner = \"bottom-left\"",
            "size = 180.0",
            "[menu]",
            "background = \"#202228\"",
            "opacity = 0.6",
            "text = \"#F0E0D0\"",
            "font-size = 15.0",
        ] {
            assert!(text.contains(expected), "{expected} missing from\n{text}");
        }
    }

    #[test]
    fn a_missing_file_yields_the_defaults() {
        let dir = TempDir::new("missing");
        assert_eq!(
            read_settings(&dir.file()),
            (SettingsFile::default(), LoadStatus::Missing)
        );
    }

    #[test]
    fn a_broken_file_is_kept_as_a_backup_and_the_defaults_apply() {
        let dir = TempDir::new("broken");
        let path = dir.file();
        let broken = "version = 1\n[window\nwidth = oops\n";
        std::fs::write(&path, broken).unwrap();

        let (file, status) = read_settings(&path);
        assert_eq!(file, SettingsFile::default());
        assert!(
            matches!(status, LoadStatus::Unreadable { backup: true, .. }),
            "{status:?}"
        );
        // Neither the rejected file nor the copy is lost.
        assert_eq!(std::fs::read_to_string(&path).unwrap(), broken);
        assert_eq!(
            std::fs::read_to_string(sibling(&path, ".bak")).unwrap(),
            broken
        );
    }

    #[test]
    fn a_file_from_a_newer_rfea_is_neither_loaded_nor_overwritten() {
        let dir = TempDir::new("newer");
        let path = dir.file();
        let newer = "version = 99\n[console]\nsize = 400.0\n";
        std::fs::write(&path, newer).unwrap();

        let now = Instant::now();
        let mut store = ConfigStore::open(Some(path.clone()), now);
        assert_eq!(store.status(), &LoadStatus::Newer { version: 99 });
        assert_eq!(
            store.settings().console().size,
            ConsoleLayout::default().size,
            "a newer file must not be read"
        );

        // An explicit save refuses to destroy it.
        store.set_console(ConsoleLayout {
            size: 100.0,
            ..ConsoleLayout::default()
        });
        assert!(store.save_now(now).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), newer);
    }

    #[test]
    fn a_hand_edited_file_only_replaces_the_keys_it_names() {
        let dir = TempDir::new("partial");
        let path = dir.file();
        std::fs::write(&path, "version = 1\n[console]\nsize = 300.0\n").unwrap();

        let (file, status) = read_settings(&path);
        assert_eq!(status, LoadStatus::Loaded);
        assert_eq!(file.console().size, 300.0);
        // Every key the file does not mention keeps its default.
        assert_eq!(
            ConsoleLayout {
                size: ConsoleLayout::default().size,
                ..file.console()
            },
            ConsoleLayout::default()
        );
        assert_eq!(file.colors(), GuiColors::default());
        assert_eq!(file.window(), WindowState::default());
        assert_eq!(file.fonts(), FontSettings::default());
        assert_eq!(file.language(), Language::default());
        assert_eq!(file.navigation(), NavigationStyle::default());
    }

    #[test]
    fn an_out_of_range_font_size_is_clamped_when_read() {
        let dir = TempDir::new("font-clamp");
        let path = dir.file();
        std::fs::write(
            &path,
            "version = 1\n[fonts]\nmenu = 400.0\nconsole = -3.0\n",
        )
        .unwrap();

        let (file, status) = read_settings(&path);
        assert_eq!(status, LoadStatus::Loaded);
        // Each size is clamped on its own, so one bad value cannot reset the other.
        assert_eq!(file.fonts().menu(), FONT_SIZE_MAX);
        assert_eq!(file.fonts().console(), FONT_SIZE_MIN);
    }

    #[test]
    fn an_off_screen_window_is_pulled_back_onto_a_monitor() {
        let screen = MonitorRect {
            position: IVec2::new(0, 0),
            size: UVec2::new(1920, 1080),
        };
        let saved = WindowState {
            width: 800,
            height: 600,
            x: Some(5000),
            y: Some(-2000),
            maximized: false,
        };

        let fitted = fit_to_monitors(saved, &[screen]);
        assert_eq!((fitted.width, fitted.height), (800, 600));
        assert_eq!(fitted.x, Some(1920 - 800));
        assert_eq!(fitted.y, Some(0));
    }

    #[test]
    fn an_oversized_window_is_shrunk_to_the_monitor() {
        let screen = MonitorRect {
            position: IVec2::new(0, 0),
            size: UVec2::new(1920, 1080),
        };
        let saved = WindowState {
            width: 4000,
            height: 3000,
            x: Some(10),
            y: Some(10),
            maximized: false,
        };

        let fitted = fit_to_monitors(saved, &[screen]);
        assert_eq!((fitted.width, fitted.height), (1920, 1080));
        assert_eq!((fitted.x, fitted.y), (Some(0), Some(0)));
    }

    #[test]
    fn a_window_on_the_second_monitor_stays_there() {
        let laptop = MonitorRect {
            position: IVec2::new(0, 0),
            size: UVec2::new(1920, 1080),
        };
        let external = MonitorRect {
            position: IVec2::new(1920, 200),
            size: UVec2::new(2560, 1440),
        };
        let saved = WindowState {
            width: 800,
            height: 600,
            x: Some(2400),
            y: Some(400),
            maximized: true,
        };

        let fitted = fit_to_monitors(saved, &[laptop, external]);
        assert_eq!((fitted.x, fitted.y), (Some(2400), Some(400)));
        assert!(fitted.maximized, "the maximized flag survives the fit");

        // Dragged mostly onto the laptop, the laptop wins the fit.
        let straddling = WindowState {
            x: Some(1000),
            ..saved
        };
        assert_eq!(
            fit_to_monitors(straddling, &[laptop, external]).x,
            Some(1000)
        );
    }

    #[test]
    fn an_unplaced_window_keeps_automatic_positioning() {
        let screen = MonitorRect {
            position: IVec2::new(0, 0),
            size: UVec2::new(1920, 1080),
        };
        let unplaced = WindowState {
            width: 4000,
            height: 600,
            x: None,
            y: None,
            maximized: false,
        };

        // Nothing to correct: the window manager places the window.
        assert_eq!(fit_to_monitors(unplaced, &[screen]), unplaced);
        // ... and without a monitor there is nothing to fit against either.
        let placed = WindowState {
            x: Some(9000),
            ..unplaced
        };
        assert_eq!(fit_to_monitors(placed, &[]), placed);
    }

    #[test]
    fn changes_are_written_at_most_once_per_interval() {
        let dir = TempDir::new("throttle");
        let start = Instant::now();
        let mut store = ConfigStore::open(Some(dir.file()), start);

        assert!(store.save_if_due(start).is_none(), "nothing changed yet");

        store.set_console(ConsoleLayout {
            visible: false,
            ..ConsoleLayout::default()
        });
        assert!(
            store
                .save_if_due(start + Duration::from_millis(500))
                .is_none(),
            "a save must wait for the interval"
        );

        let written = store
            .save_if_due(start + SAVE_INTERVAL + Duration::from_millis(1))
            .expect("dirty settings are written after the interval");
        assert_eq!(written.unwrap(), dir.file());
        assert!(
            store.save_if_due(start + SAVE_INTERVAL * 2).is_none(),
            "a written file is not written again"
        );

        // The exit path ignores the interval.
        store.set_window(WindowState {
            width: 1000,
            ..WindowState::default()
        });
        assert!(store.save_if_dirty(start).is_some());
        assert!(store.save_if_dirty(start).is_none());
    }

    #[test]
    fn the_console_line_explains_what_loading_found() {
        let path = Path::new("/home/ada/.config/rfea/settings.toml");
        let line = |status: LoadStatus| status.line(Some(path)).expect("a line is reported");

        let loaded = line(LoadStatus::Loaded);
        assert_eq!(loaded.kind, LogKind::Info);
        assert!(loaded.text.contains("settings.toml"), "{}", loaded.text);

        let missing = line(LoadStatus::Missing);
        assert_eq!(missing.kind, LogKind::Info);
        assert!(missing.text.contains("defaults in use"), "{}", missing.text);

        let unreadable = line(LoadStatus::Unreadable {
            error: "expected a value".to_owned(),
            backup: true,
        });
        assert_eq!(unreadable.kind, LogKind::Error);
        assert!(unreadable.text.contains("expected a value"));
        assert!(unreadable.text.contains("settings.toml.bak"));

        let newer = line(LoadStatus::Newer { version: 7 });
        assert_eq!(newer.kind, LogKind::Error);
        assert!(newer.text.contains("newer rFEA"));
        assert!(newer.text.contains('7'));

        assert!(LoadStatus::Disabled.line(None).is_some());
    }

    #[test]
    fn a_multi_line_error_becomes_one_console_line() {
        let collapsed = one_line("expected a value\n  --> line 3\n   |\n 3 | width = oops");
        assert!(!collapsed.contains('\n'));
        assert!(collapsed.starts_with("expected a value"));
    }
}
