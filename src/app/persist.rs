//! Per-user settings that survive a restart: one live settings file, plus the
//! snapshots and the defaults the user works with.
//!
//! ```text
//! %APPDATA%\rFEA\user_settings\current.toml          (Windows, the live settings)
//! %APPDATA%\rFEA\user_settings\defaults.toml         (Windows, read-only defaults)
//! ~/Library/Application Support/rFEA/…               (macOS)
//! $XDG_CONFIG_HOME/rfea/…, ~/.config/rfea/…          (Linux, BSD)
//! ```
//!
//! The layout is one folder with one file the application owns:
//!
//! - `current.toml` - **the live settings**: created on the first start and
//!   rewritten whenever a setting changes. Every change goes here, always;
//! - `defaults.toml` - every default of this build, written (or refreshed) on
//!   every start. It can be loaded, but never saved over: it is the reference the
//!   user compares a snapshot with;
//! - any other `*.toml` in that folder (or anywhere else the user points at) is a
//!   **snapshot**: `settings save as` copies the live settings into it and
//!   `settings load` applies it. The application never writes a snapshot on its
//!   own, and loading one does not move the live file - what was loaded becomes
//!   the new content of `current.toml`.
//!
//! `RFEA_CONFIG` replaces the whole path of `current.toml`, which is what a
//! portable install (or a test) needs; `defaults.toml` and the snapshots live in
//! the folder of that file. The settings are read **before** the window is
//! created, so the saved size, position and maximized state are applied by the
//! platform window itself instead of being corrected a frame later.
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
//! unreadable settings file is copied to `<name>.toml.bak` before the defaults
//! are used, a file written by a newer rFEA is left untouched
//! ([`LoadStatus::Newer`]), and a write replaces the file atomically
//! (`<name>.toml.tmp` + rename). Saving over the read-only defaults file is
//! refused by [`ConfigStore::save_as`].

use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use anyhow::{Result, anyhow};
use bevy::ecs::system::NonSendMarker;
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use bevy::window::{
    Monitor, PrimaryWindow, WindowCloseRequested, WindowMoved, WindowPosition, WindowResized,
    WindowResolution,
};
use bevy::winit::WINIT_WINDOWS;
use serde::{Deserialize, Serialize};

use crate::command::{CommandLog, LogKind, LogLine};

use super::settings::{
    BeamDisplay, ConsoleLayout, CursorDisplay, FontSettings, GizmoSettings, GridLook, GridSettings,
    GuiColors, MenuSettings, NavigationStyle, NodeDisplay, PropertiesLayout, SectionDisplay,
    SelectionWindowDisplay, SidebarLayout, TilesFile,
};
use crate::i18n::Language;
use crate::ui::tiles::TilesState;

/// Version of the settings schema; raised when an old file needs migrating.
///
/// Version 2 moved every transparency into the alpha factor of the colour it faded: an older
/// file's `opacity`, `ghost_opacity` and `fill-opacity` keys are folded into the six-digit
/// colours they stood beside when the file is read.
const SETTINGS_VERSION: u32 = 2;

/// Version of the schema of a pointer file written by rFEA 0.1.x.
///
/// Only read to migrate an installation that still has the old pointer/live-file
/// split; nothing writes such a file any more.
const LEGACY_POINTER_VERSION: u32 = 2;

/// Name of the file the old layout used for its pointer and for its settings.
const LEGACY_SETTINGS_FILE: &str = "settings.toml";

/// Name of the profile the old layout created on the first start.
const LEGACY_DEFAULT_PROFILE: &str = "rfea.toml";

/// Folder the settings live in, below the platform's configuration folder.
const USER_SETTINGS_DIR: &str = "user_settings";

/// The live settings file: every change is written here.
const CURRENT_FILE: &str = "current.toml";

/// Name of the read-only file holding the defaults of this build.
const DEFAULTS_FILE: &str = "defaults.toml";

/// Folder of the user's saved sections, inside the settings folder.
///
/// The **user section library** (`section user`) keeps one `*.toml` per saved profile there,
/// next to `current.toml` and `shortcuts.toml`, so it follows the settings folder - and
/// `RFEA_CONFIG` with it.
const SECTIONS_DIR: &str = "sections";

/// File of the **user material library** (`material user`), inside the settings folder.
///
/// One file beside `current.toml` and `shortcuts.toml`, so it follows the settings folder -
/// and `RFEA_CONFIG` with it. Its format is the one the shipped default library uses
/// (`res/materials/default.toml`), which the user may edit by hand.
const MATERIALS_FILE: &str = "materials.toml";

/// Extension every file of the layout keeps, so a picker can filter on it.
const SETTINGS_EXT: &str = "toml";

/// Environment variable that replaces the whole path of `current.toml`.
const CONFIG_ENV: &str = "RFEA_CONFIG";

/// Window size used when the file has none yet, in physical pixels.
const DEFAULT_WINDOW_SIZE: (u32, u32) = (1280, 720);

/// How long a change waits before it is written.
///
/// Dragging a window or a color picker produces one change per frame; the delay
/// turns that into a few writes per second instead of sixty.
const SAVE_INTERVAL: Duration = Duration::from_secs(1);

/// Comment a settings file starts with.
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

/// The live settings file of `os`, or `None` when the environment has no home
/// folder.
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

    Some(
        base.join(os.app_dir())
            .join(USER_SETTINGS_DIR)
            .join(CURRENT_FILE),
    )
}

/// The live settings file of the current user.
fn default_config_path() -> Option<PathBuf> {
    config_path(OS, &|name| std::env::var(name).ok())
}

/// Folder of `path` (`""` for a bare file name).
fn base_folder(path: &Path) -> &Path {
    path.parent().unwrap_or_else(|| Path::new(""))
}

/// The folder the settings of `current` live in.
///
/// `current.toml`, `defaults.toml` and the snapshots sit next to each other, so
/// the folder of the live file is the folder of the whole layout.
pub(crate) fn settings_folder(current: &Path) -> PathBuf {
    base_folder(current).to_path_buf()
}

/// The read-only file holding the defaults of this build, inside `folder`.
pub(crate) fn defaults_file(folder: &Path) -> PathBuf {
    folder.join(DEFAULTS_FILE)
}

/// The folder the user's saved sections live in (`user_settings/sections`), inside `folder`.
pub(crate) fn sections_folder(folder: &Path) -> PathBuf {
    folder.join(SECTIONS_DIR)
}

/// The file of the user material library (`user_settings/materials.toml`), inside `folder`.
pub(crate) fn materials_file(folder: &Path) -> PathBuf {
    folder.join(MATERIALS_FILE)
}

/// The settings file a name typed in the console refers to.
///
/// A bare name (or a relative path) lives inside `folder`, and the extension of
/// the layout is appended when the name has none, so `settings save as ada`
/// writes `user_settings/ada.toml`. An absolute path is used as typed.
pub(crate) fn user_path(folder: &Path, text: &str) -> PathBuf {
    let typed = Path::new(text.trim());
    let path = if typed.is_absolute() {
        typed.to_path_buf()
    } else {
        folder.join(typed)
    };
    if path.extension().is_some() {
        path
    } else {
        path.with_extension(SETTINGS_EXT)
    }
}

/// Whether two paths name the same file.
///
/// The lexical comparison covers a path that was just built and does not exist
/// yet; the canonical one catches the same file spelled another way (`./`, an
/// absolute path to a file the layout also addresses relatively).
pub(crate) fn same_file(a: &Path, b: &Path) -> bool {
    a == b
        || matches!(
            (std::fs::canonicalize(a), std::fs::canonicalize(b)),
            (Ok(a), Ok(b)) if a == b
        )
}

/// Whether `path` is the read-only defaults file of `folder`.
///
/// The defaults file exists as soon as the application has started once, so the
/// comparison is by file identity; the lexical check also covers a path that was
/// just built and does not exist yet.
pub(crate) fn is_defaults_file(folder: &Path, path: &Path) -> bool {
    same_file(path, &defaults_file(folder))
}

/// Resolves a path recorded by an old pointer file.
fn recorded_path(base: &Path, stored: &str) -> PathBuf {
    let stored = Path::new(stored);
    if stored.is_absolute() {
        stored.to_path_buf()
    } else {
        base.join(stored)
    }
}

/// A pointer file written by rFEA 0.1.x, read only to migrate.
///
/// The old layout kept the settings in a named profile and recorded which one was
/// active here. Nothing writes this document any more: `current.toml` is the live
/// file and there is no indirection left to record.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
struct LegacyPointer {
    /// Schema version the old build wrote.
    version: u32,
    /// The file the old layout kept its settings in.
    user_settings: LegacyActiveFile,
}

/// The file the old pointer named.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
struct LegacyActiveFile {
    /// Path of the old active file, relative to the pointer's folder when it lived
    /// below it.
    #[serde(skip_serializing_if = "Option::is_none")]
    active: Option<String>,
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

/// What reading the settings files found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum LoadStatus {
    /// The live settings file was read and is the state the app runs with.
    Loaded,
    /// The live settings file does not exist (yet); the defaults are in use and a
    /// save creates it.
    Missing,
    /// No configuration folder could be resolved; nothing is read or written.
    Disabled,
    /// There was no settings file yet: `current.toml` was created from the
    /// defaults.
    Created,
    /// A file of an older layout held the settings, so they were imported into
    /// `current.toml`.
    Migrated {
        /// The file the settings were read from.
        source: PathBuf,
    },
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
    /// A file of the layout could not be created or written.
    Unwritable {
        /// Why the write failed, on one line.
        error: String,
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
            Self::Created => Some(LogLine::new(
                LogKind::Info,
                format!("settings: created {shown}"),
            )),
            Self::Migrated { source } => {
                let from = source
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_else(|| source.display().to_string());
                Some(LogLine::new(
                    LogKind::Info,
                    format!("settings: imported {from} into {shown}"),
                ))
            }
            Self::Unreadable { error, backup } => {
                let kept = if *backup {
                    " - the previous file was kept next to it as .bak"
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
            Self::Unwritable { error } => Some(LogLine::new(
                LogKind::Error,
                format!("settings not saved: {error}"),
            )),
        }
    }
}

/// How many project files `File ▸ Open recents` remembers.
pub(crate) const RECENT_LIMIT: usize = 7;

/// The last project documents this user opened or saved, most recent first.
///
/// **User** state: it lives in `current.toml` (`recent`), never in the project document -
/// which files this user worked on is not a property of the model. The dispatcher records a
/// path after a successful `file open` / `file save`; an entry already in the list moves to
/// the front instead of appearing twice, and the oldest one falls off at [`RECENT_LIMIT`].
///
/// Stored as a bare array of paths, so the file reads `recent = ["..."]` and a hand-edited
/// list is accepted (the excess is cut off when the settings are read).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub(crate) struct RecentProjects(Vec<PathBuf>);

impl RecentProjects {
    /// The remembered files, most recent first.
    pub(crate) fn paths(&self) -> &[PathBuf] {
        &self.0
    }

    /// Whether nothing has been opened or saved yet.
    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Records `path` as the most recent project.
    ///
    /// The path is stored absolute (a path typed relative to the working directory would
    /// otherwise mean somewhere else the next time), an entry already present is moved to
    /// the front rather than duplicated, and the list never grows past [`RECENT_LIMIT`].
    pub(crate) fn remember(&mut self, path: &Path) {
        let path = absolute(path);
        self.0.retain(|other| !same_file(other, &path));
        self.0.insert(0, path);
        self.0.truncate(RECENT_LIMIT);
    }

    /// Forgets every remembered file.
    pub(crate) fn clear(&mut self) {
        self.0.clear();
    }

    /// The list pulled back to what the file may hold: at most [`RECENT_LIMIT`] entries.
    fn clamped(mut self) -> Self {
        self.0.truncate(RECENT_LIMIT);
        self.0.retain(|path| !path.as_os_str().is_empty());
        self
    }
}

/// `path` made absolute against the working directory when it is not already.
fn absolute(path: &Path) -> PathBuf {
    if path.is_absolute() {
        return path.to_path_buf();
    }
    std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf())
}

/// Everything a user settings file holds.
///
/// This is the schema: a setting that is not reachable from here is not
/// persisted (see the module documentation).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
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
    /// Where the tool bar is docked, which tab it shows and how wide it is.
    sidebar: SidebarLayout,
    /// Whether the properties panel is shown, which sheet it lists and how wide it is.
    properties: PropertiesLayout,
    /// How the node markers are drawn: size, colour, both highlight rings, and the
    /// transparency of the ghost marker the node tool previews.
    nodes: NodeDisplay,
    /// How the beams are drawn: size, colour, the two highlight lines, the local-gizmo
    /// length, and the transparency of the ghost member being drawn.
    beams: BeamDisplay,
    /// How the custom-section editor draws its draft: the point marker, the line and the ring
    /// around a point that is still open.
    section_editor: SectionDisplay,
    /// How the crosshair of an armed creation tool is drawn: its span and colour, and
    /// the size and colour of the tool's name and coordinate fields.
    cursor: CursorDisplay,
    /// How the selection window is drawn: the crossing and enclosing colours and the
    /// transparency of its fill.
    selection_window: SelectionWindowDisplay,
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
    /// The arrangement of the tiled workspace: where every pane sits and how large
    /// it is. View state, like the panel layouts above.
    tiles: TilesFile,
    /// The last `.rfea` project documents opened or saved, most recent first.
    ///
    /// User state like the window geometry: which files this user worked on is not a
    /// property of the model, so it is never written into the project document.
    recent: RecentProjects,
}

impl Default for SettingsFile {
    /// The defaults of every subsystem, at the current schema version.
    fn default() -> Self {
        Self {
            version: SETTINGS_VERSION,
            window: WindowState::default(),
            colors: GuiColors::default(),
            console: ConsoleLayout::default(),
            sidebar: SidebarLayout::default(),
            properties: PropertiesLayout::default(),
            nodes: NodeDisplay::default(),
            beams: BeamDisplay::default(),
            section_editor: SectionDisplay::default(),
            cursor: CursorDisplay::default(),
            selection_window: SelectionWindowDisplay::default(),
            fonts: FontSettings::default(),
            language: Language::default(),
            navigation: NavigationStyle::default(),
            gizmo: GizmoSettings::default(),
            menu: MenuSettings::default(),
            grid: GridLook::default(),
            tiles: TilesFile::default(),
            recent: RecentProjects::default(),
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

    /// Where the tool bar is docked, which tab it shows and how wide it is.
    pub(crate) fn sidebar(&self) -> SidebarLayout {
        self.sidebar
    }

    /// Whether the properties panel is shown, which sheet it lists and how wide it is.
    pub(crate) fn properties(&self) -> PropertiesLayout {
        self.properties
    }

    /// The arrangement of the tiled workspace.
    pub(crate) fn tiles(&self) -> &TilesFile {
        &self.tiles
    }

    /// The last project documents opened or saved, most recent first.
    pub(crate) fn recent(&self) -> &RecentProjects {
        &self.recent
    }

    /// How large the node markers are drawn, in centimetres.
    pub(crate) fn nodes(&self) -> NodeDisplay {
        self.nodes
    }

    /// How large the beams are drawn, in colour, and how they are highlighted.
    pub(crate) fn beams(&self) -> BeamDisplay {
        self.beams
    }

    /// How the custom-section editor draws its points, its lines and the ring of an open point.
    pub(crate) fn section_editor(&self) -> SectionDisplay {
        self.section_editor
    }

    /// How the crosshair of an armed creation tool is drawn.
    pub(crate) fn cursor(&self) -> CursorDisplay {
        self.cursor
    }

    /// How the selection window is drawn.
    pub(crate) fn selection_window(&self) -> SelectionWindowDisplay {
        self.selection_window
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
    fn clamped(&self) -> Self {
        let mut clamped = self.clone();
        clamped.fonts = self.fonts.clamped();
        clamped.gizmo = self.gizmo.clamped();
        clamped.menu = self.menu.clamped();
        clamped.sidebar = self.sidebar.clamped();
        clamped.properties = self.properties.clamped();
        clamped.nodes = self.nodes.clamped();
        clamped.beams = self.beams.clamped();
        clamped.section_editor = self.section_editor.clamped();
        clamped.cursor = self.cursor.clamped();
        clamped.recent = self.recent.clone().clamped();
        clamped
    }
}

/// The settings of this user: the live file, what it holds and whether that is
/// already on disk.
///
/// The resource is the single place that writes the layout - `current.toml` and
/// the read-only `defaults.toml`; systems and commands describe the change
/// (`set_*`, `Effect::SaveSettings`) and the saving policy lives here. Snapshots
/// are written here too, but never become the file the application keeps updating.
#[derive(Resource, Debug)]
pub(crate) struct ConfigStore {
    /// The `user_settings/` folder, `None` when nothing can be written.
    folder: Option<PathBuf>,
    /// The live settings file (`current.toml`).
    current: Option<PathBuf>,
    /// The settings as they will be written on the next save.
    file: SettingsFile,
    /// Whether `file` holds something the file on disk does not.
    dirty: bool,
    /// When `file` was last written, used to throttle the saves.
    written: Instant,
    /// What reading the files found, reported once in the console.
    status: LoadStatus,
}

impl ConfigStore {
    /// Reads the settings of this user, falling back to the defaults.
    pub(crate) fn load() -> Self {
        Self::open(default_config_path(), Instant::now())
    }

    /// A store with no file behind it, for the tests: nothing is read and nothing is written.
    #[cfg(test)]
    pub(crate) fn in_memory() -> Self {
        Self::open(None, Instant::now())
    }

    /// Opens the layout of `current`, reporting what it found.
    ///
    /// `now` is the reference point of the save throttle, so the tests can drive
    /// [`Self::save_if_due`] without waiting.
    fn open(current: Option<PathBuf>, now: Instant) -> Self {
        let Some(current) = current else {
            return Self {
                folder: None,
                current: None,
                file: SettingsFile::default(),
                dirty: false,
                written: now,
                status: LoadStatus::Disabled,
            };
        };

        let folder = settings_folder(&current);
        let (file, status) = open_current(&current, &folder);
        // The defaults file is a reference: it documents every key of this build,
        // so it is (re)written whenever it does not match the defaults.
        let status = match write_defaults_file(&folder) {
            Ok(()) => status,
            Err(error) => LoadStatus::Unwritable {
                error: one_line(&format!("{error:#}")),
            },
        };

        Self {
            folder: Some(folder),
            current: Some(current),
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

    /// The recent project files, most recent first.
    pub(crate) fn recent(&self) -> &RecentProjects {
        self.file.recent()
    }

    /// The live settings file every change is written to.
    pub(crate) fn current_path(&self) -> Option<&Path> {
        self.current.as_deref()
    }

    /// The folder every settings file lives in.
    pub(crate) fn folder(&self) -> Option<&Path> {
        self.folder.as_deref()
    }

    /// The read-only file holding the defaults of this build.
    pub(crate) fn defaults_path(&self) -> Option<PathBuf> {
        self.folder.as_deref().map(defaults_file)
    }

    /// What reading the files found.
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

    /// Replaces the recent project files, marking the file dirty when they differ.
    pub(crate) fn set_recent(&mut self, recent: RecentProjects) {
        let recent = recent.clamped();
        if self.file.recent != recent {
            self.file.recent = recent;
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

    /// Replaces the tool bar layout, marking the file dirty when it differs.
    pub(crate) fn set_sidebar(&mut self, sidebar: SidebarLayout) {
        let sidebar = sidebar.clamped();
        if self.file.sidebar != sidebar {
            self.file.sidebar = sidebar;
            self.dirty = true;
        }
    }

    /// Replaces the properties panel layout, marking the file dirty when it differs.
    pub(crate) fn set_properties(&mut self, properties: PropertiesLayout) {
        let properties = properties.clamped();
        if self.file.properties != properties {
            self.file.properties = properties;
            self.dirty = true;
        }
    }

    /// Replaces the arrangement of the tiled workspace, marking the file dirty
    /// when it differs.
    pub(crate) fn set_tiles(&mut self, tiles: TilesFile) {
        if self.file.tiles != tiles {
            self.file.tiles = tiles;
            self.dirty = true;
        }
    }

    /// Replaces how the beams are drawn, marking the file dirty when it differs.
    pub(crate) fn set_beams(&mut self, beams: BeamDisplay) {
        let beams = beams.clamped();
        if self.file.beams != beams {
            self.file.beams = beams;
            self.dirty = true;
        }
    }

    /// Replaces how the custom-section editor draws its draft - the point marker, the line and
    /// the ring of an open point - marking the file dirty when it differs.
    pub(crate) fn set_section_editor(&mut self, section_editor: SectionDisplay) {
        let section_editor = section_editor.clamped();
        if self.file.section_editor != section_editor {
            self.file.section_editor = section_editor;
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

    /// Replaces how the nodes are drawn - size, colour, both rings and the ghost
    /// transparency - marking the file dirty when it differs.
    pub(crate) fn set_nodes(&mut self, nodes: NodeDisplay) {
        let nodes = nodes.clamped();
        if self.file.nodes != nodes {
            self.file.nodes = nodes;
            self.dirty = true;
        }
    }

    /// Replaces how the creation crosshair is drawn, marking the file dirty when it
    /// differs.
    pub(crate) fn set_cursor(&mut self, cursor: CursorDisplay) {
        let cursor = cursor.clamped();
        if self.file.cursor != cursor {
            self.file.cursor = cursor;
            self.dirty = true;
        }
    }

    /// Replaces how the selection window is drawn, marking the file dirty when it differs.
    pub(crate) fn set_selection_window(&mut self, selection_window: SelectionWindowDisplay) {
        let selection_window = selection_window.clamped();
        if self.file.selection_window != selection_window {
            self.file.selection_window = selection_window;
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

    /// Reads `path` and makes its values the live settings.
    ///
    /// The values are handed to the caller through [`Self::settings`] - applying
    /// them is the dispatcher's job, because it is the single writer of the owned
    /// resources - and `current.toml` is rewritten straight away, so a restart
    /// restores what was just loaded and every later change keeps landing in the
    /// same live file. Loading the read-only defaults file only changes the
    /// content, never which file the application writes.
    ///
    /// # Errors
    ///
    /// Fails when there is no configuration folder, when `path` does not exist or
    /// cannot be read, when it was written by a newer rFEA, or when the live file
    /// cannot be written.
    pub(crate) fn load_from(&mut self, path: PathBuf, now: Instant) -> Result<LoadedSettings> {
        let folder = self.folder.clone().ok_or_else(no_folder)?;
        let defaults = is_defaults_file(&folder, &path);
        let (file, status) = read_settings(&path);
        match status {
            LoadStatus::Newer { version } => {
                return Err(anyhow!(
                    "the user settings file is from a newer rFEA (version {version}) and is left \
                     untouched"
                ));
            }
            LoadStatus::Unreadable { error, .. } => return Err(anyhow!("{error}")),
            LoadStatus::Missing => {
                return Err(anyhow!("no such settings file: {}", path.display()));
            }
            _ => {}
        }

        self.file = file;
        self.status = LoadStatus::Loaded;
        self.written = now;
        self.dirty = true;
        self.save(now)?;
        Ok(LoadedSettings {
            source: path,
            defaults,
        })
    }

    /// Writes a snapshot of the live settings to `path`.
    ///
    /// A snapshot is a copy: it never becomes the file every change is written to
    /// (that is always `current.toml`) and the application never rewrites it
    /// again. Saving over the read-only defaults file is refused.
    ///
    /// # Errors
    ///
    /// Fails when there is no configuration folder, when `path` is the defaults
    /// file, or when the file cannot be written.
    pub(crate) fn save_as(&mut self, path: PathBuf) -> Result<PathBuf> {
        let folder = self.folder.clone().ok_or_else(no_folder)?;
        if is_defaults_file(&folder, &path) {
            return Err(anyhow!(
                "{DEFAULTS_FILE} holds the defaults of this build and is read-only - save under \
                 another name"
            ));
        }

        write_settings(&path, &self.file)?;
        Ok(path)
    }

    /// Serializes `file` over the live settings file and clears the flag.
    fn save(&mut self, now: Instant) -> Result<PathBuf> {
        let Some(current) = self.current.clone() else {
            return Err(no_folder());
        };
        if let LoadStatus::Newer { version } = self.status {
            return Err(anyhow!(
                "the user settings file is from a newer rFEA (version {version}) and is left untouched"
            ));
        }

        write_settings(&current, &self.file)?;
        self.dirty = false;
        self.written = now;
        Ok(current)
    }
}

/// What a load did: which file the values came from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LoadedSettings {
    /// The file the values were read from.
    pub(crate) source: PathBuf,
    /// Whether that file was the read-only defaults file, i.e. a reset.
    pub(crate) defaults: bool,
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
pub(crate) fn keep_backup(path: &Path) -> bool {
    match std::fs::copy(path, sibling(path, ".bak")) {
        Ok(_) => true,
        Err(error) => {
            warn!("could not keep a copy of {}: {error}", path.display());
            false
        }
    }
}

/// The text of a user settings file: the human-readable header and the settings.
fn settings_text(file: &SettingsFile) -> Result<String> {
    let body = toml::to_string_pretty(file)
        .map_err(|error| anyhow!("serializing the settings: {error}"))?;
    Ok(format!("{FILE_HEADER}{body}"))
}

/// Writes `file` to `path`, replacing the file atomically.
///
/// The new content goes to `path.tmp` first and is renamed over the target, so an
/// interrupted write leaves either the old or the new file, never a truncated one.
fn write_settings(path: &Path, file: &SettingsFile) -> Result<()> {
    write_text(path, &settings_text(file)?)
}

/// Writes `text` to `path` atomically, creating the folder it lives in.
///
/// Shared with the shortcut file (`crate::shortcut::file`): one implementation of
/// the atomic replace, so a second settings-like file cannot write less safely.
pub(crate) fn write_text(path: &Path, text: &str) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|error| anyhow!("creating {}: {error}", parent.display()))?;
    }

    let temporary = sibling(path, ".tmp");
    std::fs::write(&temporary, text)
        .map_err(|error| anyhow!("writing {}: {error}", temporary.display()))?;
    std::fs::rename(&temporary, path)
        .map_err(|error| anyhow!("replacing {}: {error}", path.display()))?;
    Ok(())
}

/// Writes the read-only defaults file of `folder` when it is not current.
///
/// The file is the reference a user compares a profile with, so it follows the
/// defaults of the running build rather than a profile: a build that adds a
/// setting documents the new key on the next start.
fn write_defaults_file(folder: &Path) -> Result<()> {
    let path = defaults_file(folder);
    let text = settings_text(&SettingsFile::default())?;
    if std::fs::read_to_string(&path).is_ok_and(|current| current == text) {
        return Ok(());
    }
    write_text(&path, &text)
}

/// Reads the live settings file of `folder`, creating it on the first run.
///
/// Returns the settings and what was found. When `current.toml` does not exist yet
/// the settings of an older layout are imported instead of starting from the
/// defaults - see [`legacy_settings`].
fn open_current(current: &Path, folder: &Path) -> (SettingsFile, LoadStatus) {
    let (file, status) = read_settings(current);
    if status != LoadStatus::Missing {
        return (file, status);
    }

    let (file, status) = match legacy_settings(folder) {
        Some((file, source)) => (file, LoadStatus::Migrated { source }),
        None => (SettingsFile::default(), LoadStatus::Created),
    };
    match write_settings(current, &file) {
        Ok(()) => (file, status),
        Err(error) => (
            file,
            LoadStatus::Unwritable {
                error: one_line(&format!("{error:#}")),
            },
        ),
    }
}

/// The settings an older layout left behind, with the file they came from.
///
/// Tried in order: the profile the old pointer named, the profile the old build
/// created on its first start, and a single-file `settings.toml`. The pointer is
/// removed once it has been consumed - it held nothing but bookkeeping, and the
/// live settings are `current.toml` now.
fn legacy_settings(folder: &Path) -> Option<(SettingsFile, PathBuf)> {
    let pointer = base_folder(folder).join(LEGACY_SETTINGS_FILE);
    if let Ok(text) = std::fs::read_to_string(&pointer)
        && let Ok(parsed) = toml::from_str::<LegacyPointer>(&text)
        && parsed.version <= LEGACY_POINTER_VERSION
    {
        if let Some(stored) = parsed.user_settings.active {
            let named = recorded_path(base_folder(&pointer), &stored);
            let (file, status) = read_settings(&named);
            if status == LoadStatus::Loaded {
                remove_pointer(&pointer);
                return Some((file, named));
            }
        } else if let Ok(file) = toml::from_str::<SettingsFile>(&text)
            && file.version <= SETTINGS_VERSION
            && file.clamped() != SettingsFile::default()
        {
            // The single-file layout kept the settings themselves in that file.
            let file = file.clamped();
            remove_pointer(&pointer);
            return Some((file, pointer));
        }
        // Whatever it pointed at is gone, or it holds nothing usable: it is dead
        // bookkeeping of the old layout, so it goes.
        remove_pointer(&pointer);
    }

    let profile = folder.join(LEGACY_DEFAULT_PROFILE);
    let (file, status) = read_settings(&profile);
    (status == LoadStatus::Loaded).then_some((file, profile))
}

/// Removes a pointer file of the old layout.
fn remove_pointer(path: &Path) {
    if let Err(error) = std::fs::remove_file(path) {
        warn!(
            "could not remove the old pointer {}: {error}",
            path.display()
        );
    }
}

/// Error used when the platform gave no configuration folder.
fn no_folder() -> anyhow::Error {
    anyhow!("settings are not available: this platform has no configuration folder")
}

/// `path` with `suffix` appended to the file name (`settings.toml.tmp`).
fn sibling(path: &Path, suffix: &str) -> PathBuf {
    let mut name = OsString::from(path.as_os_str());
    name.push(suffix);
    PathBuf::from(name)
}

/// Collapses a multi-line error report (the TOML parser explains positions) into
/// one line the console can show.
pub(crate) fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Ask the shell to apply the window geometry of a just-loaded settings file.
///
/// A message rather than a direct write: the window belongs to the shell, and the
/// command bus must not reach into ECS components. The profile carries the
/// geometry, so loading one moves the window the same way the next start would.
#[derive(Message, Debug, Clone, Copy)]
pub(crate) struct ApplyWindow(pub(crate) WindowState);

/// Composes persistence: restore once at startup, then capture and save changes.
pub struct PersistPlugin;

impl Plugin for PersistPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<ApplyWindow>()
            // The tiled workspace is restored from the file before the first pass,
            // like the window geometry: the panes open where they were left.
            .add_systems(
                Startup,
                (apply_saved_window, report_settings, restore_tiles),
            )
            // `Last` runs after `PostUpdate`, so an edit made by an egui panel is
            // captured in the same frame it happened, next to the exit check.
            .add_systems(
                Last,
                (apply_loaded_window, capture_settings, save_settings).chain(),
            );
    }
}

/// Tells the console what reading the settings files found.
fn report_settings(store: Res<ConfigStore>, mut log: ResMut<CommandLog>) {
    if let Some(line) = store.status().line(store.current_path()) {
        log.push(line);
    }
}

/// Builds the tiled workspace from the arrangement the settings file holds.
///
/// A file written before the tile tree existed has no `[tiles]` table: the
/// workspace is then built from the panel layouts, so an installation that has
/// been running for a while still opens with its console and bars where they were.
fn restore_tiles(store: Res<ConfigStore>, mut tiles: ResMut<TilesState>) {
    let file = store.settings();
    tiles.rebuild_from(
        file.tiles(),
        file.console(),
        file.sidebar(),
        file.properties(),
    );
}

/// Applies the window geometry of a settings file loaded while the app runs.
fn apply_loaded_window(
    mut requests: MessageReader<ApplyWindow>,
    mut windows: Query<&mut Window, With<PrimaryWindow>>,
) {
    // Only the last request of the frame matters: two loads in one frame end on the
    // geometry of the file that ended up active.
    let Some(ApplyWindow(state)) = requests.read().last().copied() else {
        return;
    };
    let Ok(mut window) = windows.single_mut() else {
        return;
    };

    window
        .resolution
        .set_physical_resolution(state.width, state.height);
    window.position = state.position();
    window.set_maximized(state.maximized);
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

/// Every resource [`capture_settings`] copies into the store.
///
/// One [`SystemParam`] because a system only holds so many parameters, and this list
/// grows with each setting that is persisted; grouping them also keeps the copied set in
/// one auditable place.
#[derive(SystemParam)]
struct PersistedSettings<'w> {
    /// GUI and console colors.
    colors: Res<'w, GuiColors>,
    /// Where the console sits and how thick it is.
    console: Res<'w, ConsoleLayout>,
    /// Where the tool bar sits, which tab it shows and how wide it is.
    sidebar: Res<'w, SidebarLayout>,
    /// Whether the properties panel is shown, which sheet it lists and how wide it is.
    properties: Res<'w, PropertiesLayout>,
    /// How the node markers are drawn.
    nodes: Res<'w, NodeDisplay>,
    /// How the beams are drawn and highlighted.
    beams: Res<'w, BeamDisplay>,
    /// How the custom-section editor draws its points, its lines and the ring of an open point.
    section_editor: Res<'w, SectionDisplay>,
    /// How the creation crosshair is drawn.
    cursor: Res<'w, CursorDisplay>,
    /// How the selection window is drawn.
    selection_window: Res<'w, SelectionWindowDisplay>,
    /// Menu and console font sizes.
    fonts: Res<'w, FontSettings>,
    /// Interface language.
    language: Res<'w, Language>,
    /// Mouse bindings of the 3D view.
    navigation: Res<'w, NavigationStyle>,
    /// Corner and size of the orientation gizmo.
    gizmo: Res<'w, GizmoSettings>,
    /// Background colour and opacity of the contextual menus.
    menu: Res<'w, MenuSettings>,
    /// The ground grid.
    grid: Res<'w, GridSettings>,
    /// The arrangement of the tiled workspace.
    tiles: ResMut<'w, TilesState>,
}

/// Copies the state of every persisted setting into the store.
///
/// Bevy keeps `Window::position` and `Window::resolution` in sync with the real
/// window, so the geometry only has to be read after a move or a resize. The
/// maximized state is the exception: `Window` only carries the *request*, so the
/// `winit` window is asked - which is why this system is pinned to the main thread
/// with [`NonSendMarker`].
fn capture_settings(
    mut store: ResMut<ConfigStore>,
    mut settings: PersistedSettings,
    mut moved: MessageReader<WindowMoved>,
    mut resized: MessageReader<WindowResized>,
    windows: Query<(Entity, &Window), With<PrimaryWindow>>,
    _main_thread: NonSendMarker,
) {
    if settings.colors.is_changed() {
        store.set_colors(*settings.colors);
    }
    if settings.console.is_changed() {
        store.set_console(*settings.console);
    }
    if settings.sidebar.is_changed() {
        store.set_sidebar(*settings.sidebar);
    }
    if settings.properties.is_changed() {
        store.set_properties(*settings.properties);
    }
    if settings.nodes.is_changed() {
        store.set_nodes(*settings.nodes);
    }
    if settings.beams.is_changed() {
        store.set_beams(*settings.beams);
    }
    if settings.section_editor.is_changed() {
        store.set_section_editor(*settings.section_editor);
    }
    if settings.cursor.is_changed() {
        store.set_cursor(*settings.cursor);
    }
    if settings.selection_window.is_changed() {
        store.set_selection_window(*settings.selection_window);
    }
    if settings.fonts.is_changed() {
        store.set_fonts(*settings.fonts);
    }
    if settings.language.is_changed() {
        store.set_language(*settings.language);
    }
    if settings.navigation.is_changed() {
        store.set_navigation(*settings.navigation);
    }
    if settings.gizmo.is_changed() {
        store.set_gizmo(*settings.gizmo);
    }
    if settings.menu.is_changed() {
        store.set_menu(*settings.menu);
    }
    if settings.grid.is_changed() {
        // Only the fading distance and the greys are persisted; a cell size, a
        // subdivision or a visibility change is project state and leaves the file
        // untouched.
        store.set_grid(settings.grid.look());
    }
    // The tile tree changes on a gesture (a drag, a resize), not on a setting
    // change, so it hands over the arrangement it has when it has really moved.
    if let Some(tiles) = settings.tiles.take_dirty() {
        store.set_tiles(tiles);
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

/// Writes the live settings file: on exit, and every [`SAVE_INTERVAL`] while running.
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
        BackgroundMode, BackgroundTheme, ConsolePalette, ConstructionStyle, DockSide,
        FONT_SIZE_MAX, FONT_SIZE_MIN, GizmoCorner, Gradient, GradientDirection, GridColors,
        PaneKind, PropertiesTab, SECTION_POINT_SIZE_MIN, SidebarSide, SidebarTab, TileNode,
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
        ///
        /// The `user_settings/` folder is created too: it exists as soon as the
        /// application has started once.
        fn new(name: &str) -> Self {
            static COUNTER: AtomicU32 = AtomicU32::new(0);
            let unique = COUNTER.fetch_add(1, Ordering::Relaxed);
            let path =
                std::env::temp_dir().join(format!("rfea-{name}-{}-{unique}", std::process::id()));
            std::fs::create_dir_all(path.join(USER_SETTINGS_DIR))
                .expect("the temporary directory is writable");
            Self { path }
        }

        /// Path of the live settings file of the layout.
        fn current(&self) -> PathBuf {
            self.path.join(USER_SETTINGS_DIR).join(CURRENT_FILE)
        }

        /// The settings folder of the layout.
        fn folder(&self) -> PathBuf {
            settings_folder(&self.current())
        }

        /// The read-only defaults file of the layout.
        fn defaults(&self) -> PathBuf {
            defaults_file(&self.folder())
        }

        /// A snapshot next to the live file.
        fn snapshot(&self, name: &str) -> PathBuf {
            self.folder().join(name)
        }

        /// The pointer file the old layout kept next to `user_settings/`.
        fn legacy_pointer(&self) -> PathBuf {
            self.path.join(LEGACY_SETTINGS_FILE)
        }

        /// The profile the old layout created on its first start.
        fn legacy_profile(&self) -> PathBuf {
            self.folder().join(LEGACY_DEFAULT_PROFILE)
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
                // The five chrome surfaces are settings too, so the fixture moves
                // them away from their defaults as well.
                background_frame: Color32::from_rgb(0x12, 0x14, 0x16),
                background_dialog: Color32::from_rgb(0x22, 0x24, 0x26),
                background_top: Color32::from_rgb(0x32, 0x34, 0x36),
                background_intermediate: Color32::from_rgb(0x2A, 0x2C, 0x2E),
                background_highlighted: Color32::from_rgb(0x60, 0x62, 0x64),
                drag_edge: Color32::from_rgb(0xA0, 0xB0, 0xC0),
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
            // The tool bar round-trips as a whole: visibility, edge, tab and width.
            sidebar: SidebarLayout {
                visible: false,
                side: SidebarSide::Right,
                tab: SidebarTab::Loads,
                width: 360.0,
            },
            // The properties panel round-trips as a whole: visibility, tab and width.
            properties: PropertiesLayout {
                visible: true,
                tab: PropertiesTab::Beams,
                width: 380.0,
            },
            // Not the default: the round-trip test compares the whole struct, so this is
            // what proves the marker size, its colour, both highlight rings and the ghost
            // colour - alpha included - persist.
            nodes: NodeDisplay {
                size: 2.5,
                color: Color32::from_rgb(0x00, 0xFF, 0x80),
                hover_diameter: 8.0,
                hover_color: Color32::from_rgb(0x10, 0x20, 0x30),
                selection_diameter: 18.0,
                selection_color: Color32::from_rgb(0x40, 0x50, 0x60),
                ghost_color: Color32::from_rgba_unmultiplied(0x12, 0x34, 0x56, 0x80),
            },
            // ... and the same for the beams: thickness, both highlight lines, the length of the
            // axes of a selected beam's local gizmo, the size of the middle-snap triangle and the
            // ghost colour. The member's colour is its group's, so the display has none.
            beams: BeamDisplay {
                size: 32.0,
                hover_width: 3.0,
                hover_color: Color32::from_rgb(0x44, 0x55, 0x66),
                selection_width: 5.0,
                selection_color: Color32::from_rgb(0x77, 0x88, 0x99),
                gizmo_size: 48.0,
                middle_size: 12.0,
                snap_size: 18.0,
                ghost_color: Color32::from_rgba_unmultiplied(0x20, 0x44, 0x64, 0x40),
            },
            // ... and the section editor: the point marker, the drawn line, the construction
            // object, the ring of an open point, the highlight of a closed contour, the mesh
            // colour and the arc handles, all thirteen values not the default.
            section_editor: SectionDisplay {
                point_size: 3.5,
                point_color: Color32::from_rgb(0x12, 0x34, 0x56),
                line_width: 2.4,
                line_color: Color32::from_rgb(0x65, 0x43, 0x21),
                construction_width: 1.4,
                construction_color: Color32::from_rgb(0x21, 0x43, 0x65),
                construction_style: ConstructionStyle::Dotted,
                ring_diameter: 12.0,
                ring_color: Color32::from_rgb(0x77, 0x00, 0x77),
                fill_color: Color32::from_rgba_unmultiplied(0x10, 0x20, 0x30, 0x80),
                mesh_color: Color32::from_rgb(0x44, 0x55, 0x66),
                handle_size: 3.5,
                handle_color: Color32::from_rgb(0x88, 0x99, 0xAA),
            },
            // ... and the creation crosshair: its span and colour, the size and colour of the tool
            // name and of the three coordinate fields, and the two plates - alpha included.
            cursor: CursorDisplay {
                size: 48.0,
                color: Color32::from_rgb(0xAA, 0xBB, 0xCC),
                text_size: 18.0,
                text_color: Color32::from_rgb(0xDD, 0xEE, 0xF0),
                field_color: Color32::from_rgba_unmultiplied(0x10, 0x20, 0x30, 0x80),
                locked_color: Color32::from_rgba_unmultiplied(0x44, 0x54, 0x68, 0x40),
            },
            // ... and the selection window: the crossing and enclosing outlines and their fills,
            // so the round trip proves all four persist.
            selection_window: SelectionWindowDisplay {
                crossing_color: Color32::from_rgb(0x11, 0xFF, 0x11),
                crossing_fill: Color32::from_rgba_unmultiplied(0x20, 0x30, 0x20, 0x20),
                window_color: Color32::from_rgb(0x22, 0x33, 0xFF),
                window_fill: Color32::from_rgba_unmultiplied(0x30, 0x30, 0x68, 0x20),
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
                background: Color32::from_rgba_unmultiplied(0x20, 0x22, 0x28, 0x80),
                text: Color32::from_rgb(0xF0, 0xE0, 0xD0),
                font_size: 15.0,
            },
            // Only the fading distance and the two greys are a user setting; the
            // grid's visibility, cell size and subdivision count belong to the
            // project, and the axis lines stay red and green.
            grid: GridLook {
                fade: 120.0,
                colors: GridColors {
                    minor: Color32::from_rgba_unmultiplied(0x70, 0x70, 0x70, 0x40),
                    major: Color32::from_rgba_unmultiplied(0x68, 0x68, 0x68, 0x80),
                },
            },
            // The workspace arrangement is view state too: a visibility and a share
            // that are not the defaults prove it round-trips.
            tiles: TilesFile {
                nodes: vec![
                    TileNode::Pane {
                        pane: PaneKind::Viewport,
                        visible: true,
                    },
                    TileNode::Pane {
                        pane: PaneKind::Console,
                        visible: false,
                    },
                    TileNode::Vertical {
                        children: vec![0, 1],
                        shares: vec![3.0, 1.0],
                    },
                ],
                root: Some(2),
            },
            // The last project documents opened or saved: user state, so it round-trips
            // through `current.toml` like the window geometry.
            recent: RecentProjects(vec![
                PathBuf::from(r"C:\jobs\frame.rfea"),
                PathBuf::from(r"C:\jobs\hall.rfea"),
            ]),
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
                    .join(USER_SETTINGS_DIR)
                    .join(CURRENT_FILE)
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
                    .join(USER_SETTINGS_DIR)
                    .join(CURRENT_FILE)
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
                    .join(USER_SETTINGS_DIR)
                    .join(CURRENT_FILE)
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
                    .join(USER_SETTINGS_DIR)
                    .join(CURRENT_FILE)
            )
        );
        // An empty `XDG_CONFIG_HOME` means "not set", not "the root folder".
        let env = environment(&[("XDG_CONFIG_HOME", ""), ("HOME", "/home/ada")]);
        assert_eq!(
            config_path(Os::Xdg, &env),
            Some(
                PathBuf::from("/home/ada/.config")
                    .join("rfea")
                    .join(USER_SETTINGS_DIR)
                    .join(CURRENT_FILE)
            )
        );
    }

    #[test]
    fn the_environment_can_override_the_whole_path() {
        let env = environment(&[
            (CONFIG_ENV, "/portable/user_settings/current.toml"),
            ("APPDATA", r"C:\Users\ada\AppData\Roaming"),
        ]);
        assert_eq!(
            config_path(Os::Windows, &env),
            Some(PathBuf::from("/portable/user_settings/current.toml"))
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
        let path = dir.current();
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
            "version = 2",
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
            "[nodes]",
            "size = 2.5",
            "color = \"#00FF80\"",
            "ghost_color = \"#12345680\"",
            "[beams]",
            "hover_width = 3.0",
            "selection_color = \"#778899\"",
            "snap_size = 18.0",
            "ghost_color = \"#20446440\"",
            "[section-editor]",
            "point_size = 3.5",
            "point_color = \"#123456\"",
            "line_width = 2.4",
            "line_color = \"#654321\"",
            "ring_diameter = 12.0",
            "ring_color = \"#770077\"",
            "fill_color = \"#10203080\"",
            "[selection-window]",
            "crossing-color = \"#11FF11\"",
            "crossing-fill = \"#20302020\"",
            "window-color = \"#2233FF\"",
            "window-fill = \"#30306820\"",
            "[properties]",
            "width = 380.0",
            "tab = \"beams\"",
            "[gizmo]",
            "corner = \"bottom-left\"",
            "size = 180.0",
            "[menu]",
            "background = \"#20222880\"",
            "text = \"#F0E0D0\"",
            "font-size = 15.0",
            "[tiles]",
            "[[tiles.nodes]]",
            "kind = \"pane\"",
            "pane = \"viewport\"",
            "[[tiles.nodes]]",
            "kind = \"pane\"",
            "visible = false",
            "kind = \"vertical\"",
            "shares = [",
            "recent = [",
            "frame.rfea",
        ] {
            assert!(text.contains(expected), "{expected} missing from\n{text}");
        }
    }

    #[test]
    fn the_recent_projects_keep_the_last_seven_most_recent_first() {
        let folder = std::env::temp_dir();
        let path = |name: &str| folder.join(format!("rfea-recent-{name}.rfea"));

        let mut recent = RecentProjects::default();
        assert!(recent.is_empty());
        for name in ["a", "b", "c", "d", "e", "f", "g", "h", "i"] {
            recent.remember(&path(name));
        }
        // Nine files were remembered: only the newest seven stay, newest first.
        assert_eq!(recent.paths().len(), RECENT_LIMIT);
        assert_eq!(recent.paths()[0], path("i"));
        assert_eq!(recent.paths()[RECENT_LIMIT - 1], path("c"));

        // Remembering a file already in the list moves it to the front, once.
        recent.remember(&path("g"));
        assert_eq!(recent.paths()[0], path("g"));
        assert_eq!(
            recent.paths().iter().filter(|p| **p == path("g")).count(),
            1,
            "the list holds a file twice"
        );

        // A relative name is remembered absolute, so it means the same file next time.
        recent.remember(Path::new("frame.rfea"));
        assert!(recent.paths()[0].is_absolute(), "{:?}", recent.paths()[0]);
        assert!(recent.paths()[0].ends_with("frame.rfea"));

        recent.clear();
        assert!(recent.is_empty());
    }

    #[test]
    fn a_missing_file_yields_the_defaults() {
        let dir = TempDir::new("missing");
        assert_eq!(
            read_settings(&dir.current()),
            (SettingsFile::default(), LoadStatus::Missing)
        );
    }

    #[test]
    fn a_broken_file_is_kept_as_a_backup_and_the_defaults_apply() {
        let dir = TempDir::new("broken");
        let path = dir.current();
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
        let path = dir.current();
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
        let path = dir.current();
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
        let path = dir.current();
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
        let mut store = ConfigStore::open(Some(dir.current()), start);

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
        assert_eq!(written.unwrap(), dir.current());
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
    fn the_startup_restore_builds_a_workspace_for_a_file_without_one() {
        let dir = TempDir::new("tiles-restore");
        let store = ConfigStore::open(Some(dir.current()), Instant::now());

        let mut app = App::new();
        app.insert_resource(store)
            .init_resource::<TilesState>()
            .add_systems(Startup, restore_tiles);
        app.update();

        // The built arrangement is handed to the store, so the first save writes a
        // `[tiles]` table the next start restores.
        let laid_out = app
            .world_mut()
            .resource_mut::<TilesState>()
            .take_dirty()
            .expect("the restored workspace is written");
        assert!(!laid_out.is_empty());
        assert!(laid_out.pane(PaneKind::Viewport).is_some());
    }

    #[test]
    fn a_tile_arrangement_is_written_with_the_other_settings() {
        let dir = TempDir::new("tiles-save");
        let now = Instant::now();
        let mut store = ConfigStore::open(Some(dir.current()), now);
        let layout = TilesFile {
            nodes: vec![TileNode::Pane {
                pane: PaneKind::Viewport,
                visible: true,
            }],
            root: Some(0),
        };
        store.set_tiles(layout.clone());
        let saved = store.save_if_dirty(now).expect("the file is written");
        assert!(saved.is_ok());
        assert_eq!(read_settings(&dir.current()).0.tiles(), &layout);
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
        assert!(unreadable.text.contains(".bak"));

        let newer = line(LoadStatus::Newer { version: 7 });
        assert_eq!(newer.kind, LogKind::Error);
        assert!(newer.text.contains("newer rFEA"));
        assert!(newer.text.contains('7'));

        let migrated = line(LoadStatus::Migrated {
            source: PathBuf::from("/home/ada/.config/rfea/user_settings/rfea.toml"),
        });
        assert_eq!(migrated.kind, LogKind::Info);
        assert!(
            migrated.text.contains("imported rfea.toml into"),
            "{}",
            migrated.text
        );

        assert!(LoadStatus::Disabled.line(None).is_some());
    }

    #[test]
    fn the_first_start_creates_the_live_file_and_the_defaults() {
        let dir = TempDir::new("first-run");
        let store = ConfigStore::open(Some(dir.current()), Instant::now());

        assert_eq!(store.status(), &LoadStatus::Created);
        assert_eq!(store.current_path(), Some(dir.current().as_path()));
        assert_eq!(store.folder(), Some(dir.folder().as_path()));
        assert_eq!(store.settings(), &SettingsFile::default());

        // The live file holds the defaults under the settings header ...
        let live = std::fs::read_to_string(dir.current()).unwrap();
        assert!(live.starts_with("# rFEA settings"), "{live}");
        // ... the defaults file documents the same values ...
        assert_eq!(
            std::fs::read_to_string(dir.defaults()).unwrap(),
            settings_text(&SettingsFile::default()).unwrap()
        );
        // ... and no pointer file of the old layout is created any more.
        assert!(!dir.legacy_pointer().exists());
    }

    #[test]
    fn every_change_is_written_to_the_live_file() {
        let dir = TempDir::new("live-file");
        let now = Instant::now();
        let mut store = ConfigStore::open(Some(dir.current()), now);
        store.set_fonts(FontSettings {
            menu: 22.0,
            console: 16.0,
        });

        assert_eq!(store.save_if_dirty(now).unwrap().unwrap(), dir.current());
        assert_eq!(read_settings(&dir.current()).0.fonts().menu(), 22.0);
    }

    #[test]
    fn the_section_editor_display_is_persistent_data() {
        let dir = TempDir::new("section-editor");
        let now = Instant::now();
        let mut store = ConfigStore::open(Some(dir.current()), now);
        store.set_section_editor(SectionDisplay {
            point_size: 3.5,
            point_color: Color32::from_rgb(0x12, 0x34, 0x56),
            line_width: 2.4,
            line_color: Color32::from_rgb(0x65, 0x43, 0x21),
            construction_width: 1.4,
            construction_color: Color32::from_rgb(0x21, 0x43, 0x65),
            construction_style: ConstructionStyle::Dotted,
            ring_diameter: 12.0,
            ring_color: Color32::from_rgb(0x77, 0x00, 0x77),
            fill_color: Color32::from_rgba_unmultiplied(0x10, 0x20, 0x30, 0x80),
            mesh_color: Color32::from_rgb(0x22, 0x33, 0x44),
            handle_size: 3.2,
            handle_color: Color32::from_rgb(0x88, 0x99, 0xAA),
        });
        assert_eq!(store.save_if_dirty(now).unwrap().unwrap(), dir.current());

        // A later start reads all fourteen back: how the section editor draws belongs to the
        // user's settings file, not to the session or to the model.
        let (parsed, status) = read_settings(&dir.current());
        assert_eq!(status, LoadStatus::Loaded);
        let display = parsed.section_editor();
        assert_eq!(display.point_size(), 3.5);
        assert_eq!(display.point_color(), Color32::from_rgb(0x12, 0x34, 0x56));
        assert_eq!(display.line_width(), 2.4);
        assert_eq!(display.line_color(), Color32::from_rgb(0x65, 0x43, 0x21));
        assert_eq!(display.construction_width(), 1.4);
        assert_eq!(
            display.construction_color(),
            Color32::from_rgb(0x21, 0x43, 0x65)
        );
        assert_eq!(display.construction_style(), ConstructionStyle::Dotted);
        assert_eq!(display.ring_diameter(), 12.0);
        assert_eq!(display.ring_color(), Color32::from_rgb(0x77, 0x00, 0x77));
        assert_eq!(
            display.fill_color(),
            Color32::from_rgba_unmultiplied(0x10, 0x20, 0x30, 0x80)
        );
        assert_eq!(display.fill_color().a(), 0x80);
        assert_eq!(display.mesh_color(), Color32::from_rgb(0x22, 0x33, 0x44));
        assert_eq!(display.handle_size(), 3.2);
        assert_eq!(display.handle_color(), Color32::from_rgb(0x88, 0x99, 0xAA));

        // A hand-edited file with an unreadable value is pulled back into its range instead of
        // poisoning the editor.
        let text = std::fs::read_to_string(dir.current()).unwrap();
        let edited = text.replace("point_size = 3.5", "point_size = -3.5");
        std::fs::write(dir.current(), edited).unwrap();
        let (parsed, _) = read_settings(&dir.current());
        assert_eq!(parsed.section_editor().point_size(), SECTION_POINT_SIZE_MIN);
    }

    #[test]
    fn the_ghost_colours_are_persistent_data() {
        let dir = TempDir::new("ghost-colour");
        let now = Instant::now();
        let mut store = ConfigStore::open(Some(dir.current()), now);
        store.set_nodes(NodeDisplay {
            ghost_color: Color32::from_rgba_unmultiplied(0x10, 0x20, 0x30, 0x80),
            ..NodeDisplay::default()
        });
        store.set_beams(BeamDisplay {
            ghost_color: Color32::from_rgba_unmultiplied(0x44, 0x54, 0x68, 0x40),
            ..BeamDisplay::default()
        });
        assert_eq!(store.save_if_dirty(now).unwrap().unwrap(), dir.current());

        // A later start reads both back: the two ghost colours - alpha included - belong to the
        // user's settings file, not to the tools' session state.
        let (parsed, status) = read_settings(&dir.current());
        assert_eq!(status, LoadStatus::Loaded);
        assert_eq!(
            parsed.nodes().ghost_color(),
            Color32::from_rgba_unmultiplied(0x10, 0x20, 0x30, 0x80)
        );
        assert_eq!(parsed.nodes().ghost_color().a(), 0x80);
        assert_eq!(
            parsed.beams().ghost_color(),
            Color32::from_rgba_unmultiplied(0x44, 0x54, 0x68, 0x40)
        );
        assert_eq!(parsed.beams().ghost_color().a(), 0x40);
    }

    #[test]
    fn the_selection_window_colours_are_persistent_data() {
        let dir = TempDir::new("selection-window");
        let now = Instant::now();
        let mut store = ConfigStore::open(Some(dir.current()), now);
        store.set_selection_window(SelectionWindowDisplay {
            crossing_color: Color32::from_rgb(0x00, 0x80, 0x00),
            crossing_fill: Color32::from_rgba_unmultiplied(0x20, 0x30, 0x20, 0x20),
            ..SelectionWindowDisplay::default()
        });
        assert_eq!(store.save_if_dirty(now).unwrap().unwrap(), dir.current());

        // A later start reads them back: the outlines, the fills and their alpha factors are
        // user settings, not view state that lives only in memory.
        let (parsed, status) = read_settings(&dir.current());
        assert_eq!(status, LoadStatus::Loaded);
        assert_eq!(
            parsed.selection_window().crossing_color(),
            Color32::from_rgb(0x00, 0x80, 0x00)
        );
        assert_eq!(
            parsed.selection_window().crossing_fill(),
            Color32::from_rgba_unmultiplied(0x20, 0x30, 0x20, 0x20)
        );
        assert_eq!(parsed.selection_window().crossing_fill().a(), 0x20);
        // ... and the window colour nobody touched kept its default.
        assert_eq!(
            parsed.selection_window().window_color(),
            SelectionWindowDisplay::default().window_color()
        );
    }

    #[test]
    fn a_legacy_transparency_key_is_folded_into_the_colour_it_used_to_fade() {
        // A file written before the alpha factor moved into the colour: six-digit colours and
        // the opacity keys beside them. Each transparency becomes the alpha of its colour, so
        // the menu, the plates, the highlight and the grid look exactly as they were left.
        let text = "\
version = 1
[nodes]
color = \"#E15555\"
ghost_opacity = 0.5
[beams]
ghost_opacity = 0.25
[section-editor]
fill_color = \"#4CF050\"
fill_opacity = 0.5
[cursor]
field-color = \"#00FF00\"
locked-color = \"#FF0000\"
opacity = 0.5
[selection-window]
crossing-color = \"#90EE90\"
window-color = \"#ADD8E6\"
fill-opacity = 0.5
[menu]
background = \"#1B1B1F\"
opacity = 0.5
[grid]
minor = \"#646464\"
major = \"#5A5A5A\"
";
        let file: SettingsFile = toml::from_str(text).expect("the legacy file is readable");

        let nodes = file.nodes();
        assert_eq!(
            nodes.ghost_color(),
            Color32::from_rgba_unmultiplied(0xE1, 0x55, 0x55, 128)
        );
        assert_eq!(file.beams().ghost_color().a(), 64);
        assert_eq!(
            file.section_editor().fill_color(),
            Color32::from_rgba_unmultiplied(0x4C, 0xF0, 0x50, 128)
        );
        assert_eq!(file.cursor().field_color().a(), 128);
        assert_eq!(file.cursor().locked_color().a(), 128);
        assert_eq!(file.selection_window().crossing_fill().a(), 128);
        assert_eq!(file.selection_window().window_fill().a(), 128);
        assert_eq!(file.menu().background.a(), 128);
        assert_eq!(file.grid().colors.minor.a(), 89);
        assert_eq!(file.grid().colors.major.a(), 153);
        // The fold keeps the colour itself: the menu is the one the file named, at the opacity.
        assert_eq!(
            file.menu().background,
            Color32::from_rgba_unmultiplied(0x1B, 0x1B, 0x1F, 128)
        );
    }

    #[test]
    fn a_snapshot_does_not_change_the_file_the_app_writes() {
        let dir = TempDir::new("snapshot");
        let now = Instant::now();
        let mut store = ConfigStore::open(Some(dir.current()), now);
        store.set_fonts(FontSettings {
            menu: 20.0,
            console: 15.0,
        });
        store.save_now(now).unwrap();

        let snapshot = dir.snapshot("wide.toml");
        assert_eq!(store.save_as(snapshot.clone()).unwrap(), snapshot);
        assert_eq!(read_settings(&snapshot).0.fonts().menu(), 20.0);

        // The copy never becomes the live file: later changes still land there, and
        // the snapshot keeps the values it was taken with.
        assert_eq!(store.current_path(), Some(dir.current().as_path()));
        store.set_fonts(FontSettings {
            menu: 21.0,
            console: 15.0,
        });
        assert_eq!(store.save_now(now).unwrap(), dir.current());
        assert_eq!(read_settings(&snapshot).0.fonts().menu(), 20.0);
        assert_eq!(read_settings(&dir.current()).0.fonts().menu(), 21.0);
    }

    #[test]
    fn the_defaults_file_is_refreshed_but_not_rewritten_when_it_is_current() {
        let dir = TempDir::new("defaults-refresh");
        let folder = dir.folder();
        write_defaults_file(&folder).unwrap();
        std::fs::write(dir.defaults(), "version = 0\n").unwrap();

        write_defaults_file(&folder).unwrap();
        assert_eq!(
            std::fs::read_to_string(dir.defaults()).unwrap(),
            settings_text(&SettingsFile::default()).unwrap()
        );
        // A current file is left alone: no rewrite, no churn on every start.
        let modified = std::fs::metadata(dir.defaults())
            .unwrap()
            .modified()
            .unwrap();
        write_defaults_file(&folder).unwrap();
        assert_eq!(
            std::fs::metadata(dir.defaults())
                .unwrap()
                .modified()
                .unwrap(),
            modified
        );
    }

    #[test]
    fn a_multi_line_error_becomes_one_console_line() {
        let collapsed = one_line("expected a value\n  --> line 3\n   |\n 3 | width = oops");
        assert!(!collapsed.contains('\n'));
        assert!(collapsed.starts_with("expected a value"));
    }

    #[test]
    fn loading_a_snapshot_restores_it_into_the_live_file() {
        let dir = TempDir::new("load");
        let now = Instant::now();
        let mut store = ConfigStore::open(Some(dir.current()), now);

        let snapshot = dir.snapshot("maya.toml");
        let file = SettingsFile {
            navigation: NavigationStyle::Maya,
            fonts: FontSettings {
                menu: 18.0,
                console: 12.0,
            },
            ..SettingsFile::default()
        };
        write_settings(&snapshot, &file).unwrap();

        let loaded = store.load_from(snapshot.clone(), now).unwrap();
        assert_eq!(loaded.source, snapshot);
        assert!(!loaded.defaults);
        assert_eq!(store.settings(), &file);
        // The loaded values are the live settings now, so a restart restores them.
        assert_eq!(store.current_path(), Some(dir.current().as_path()));
        assert_eq!(read_settings(&dir.current()), (file, LoadStatus::Loaded));
    }

    #[test]
    fn loading_the_defaults_resets_the_live_file() {
        let dir = TempDir::new("reset");
        let now = Instant::now();
        let mut store = ConfigStore::open(Some(dir.current()), now);
        store.set_fonts(FontSettings {
            menu: 20.0,
            console: 15.0,
        });
        store.save_now(now).unwrap();

        let loaded = store.load_from(dir.defaults(), now).unwrap();
        assert!(loaded.defaults);
        assert_eq!(store.settings(), &SettingsFile::default());
        assert_eq!(read_settings(&dir.current()).0, SettingsFile::default());
    }

    #[test]
    fn the_defaults_file_can_never_be_written_by_a_snapshot() {
        let dir = TempDir::new("read-only-defaults");
        let now = Instant::now();
        let mut store = ConfigStore::open(Some(dir.current()), now);
        let before = std::fs::read_to_string(dir.defaults()).unwrap();
        store.set_fonts(FontSettings {
            menu: 30.0,
            console: 20.0,
        });

        let error = store.save_as(dir.defaults()).unwrap_err();
        assert!(error.to_string().contains("read-only"), "{error}");
        assert_eq!(std::fs::read_to_string(dir.defaults()).unwrap(), before);
    }

    #[test]
    fn the_old_pointer_is_imported_and_removed() {
        let dir = TempDir::new("migrate-pointer");
        std::fs::create_dir_all(dir.folder()).unwrap();
        let legacy = non_default_settings();
        let profile = dir.snapshot("wide.toml");
        write_settings(&profile, &legacy).unwrap();
        // A pointer of the old layout, naming the profile the way it wrote it.
        let pointer = "version = 2\n\n[user-settings]\nactive = \"user_settings/wide.toml\"\n";
        std::fs::write(dir.legacy_pointer(), pointer).unwrap();

        let store = ConfigStore::open(Some(dir.current()), Instant::now());
        assert_eq!(
            store.status(),
            &LoadStatus::Migrated {
                source: profile.clone()
            }
        );
        assert_eq!(store.settings(), &legacy);
        // The live file holds those settings now, and the pointer is gone.
        assert_eq!(read_settings(&dir.current()), (legacy, LoadStatus::Loaded));
        assert!(!dir.legacy_pointer().exists());
        assert!(profile.exists(), "the old profile stays as a snapshot");
    }

    #[test]
    fn the_old_pointer_may_record_an_absolute_profile() {
        let dir = TempDir::new("migrate-absolute");
        std::fs::create_dir_all(dir.folder()).unwrap();
        let elsewhere = dir.path.join("outside.toml");
        let legacy = non_default_settings();
        write_settings(&elsewhere, &legacy).unwrap();
        let pointer = format!(
            "version = 2\n\n[user-settings]\nactive = \"{}\"\n",
            elsewhere.display().to_string().replace('\\', "/")
        );
        std::fs::write(dir.legacy_pointer(), pointer).unwrap();

        let store = ConfigStore::open(Some(dir.current()), Instant::now());
        assert_eq!(store.status(), &LoadStatus::Migrated { source: elsewhere });
        assert_eq!(store.settings(), &legacy);
    }

    #[test]
    fn the_old_default_profile_is_imported_when_nothing_else_is_there() {
        let dir = TempDir::new("migrate-profile");
        std::fs::create_dir_all(dir.folder()).unwrap();
        let legacy = non_default_settings();
        write_settings(&dir.legacy_profile(), &legacy).unwrap();

        let store = ConfigStore::open(Some(dir.current()), Instant::now());
        assert_eq!(
            store.status(),
            &LoadStatus::Migrated {
                source: dir.legacy_profile()
            }
        );
        assert_eq!(read_settings(&dir.current()).0, legacy);
        assert!(dir.legacy_profile().exists());
    }

    #[test]
    fn a_single_file_layout_is_imported_instead_of_being_lost() {
        let dir = TempDir::new("migrate-single");
        let legacy = non_default_settings();
        write_settings(&dir.legacy_pointer(), &legacy).unwrap();
        let text = std::fs::read_to_string(dir.legacy_pointer()).unwrap();
        assert!(!text.contains("[user-settings]"), "{text}");

        let store = ConfigStore::open(Some(dir.current()), Instant::now());
        assert_eq!(
            store.status(),
            &LoadStatus::Migrated {
                source: dir.legacy_pointer()
            }
        );
        assert_eq!(store.settings(), &legacy);
        assert_eq!(read_settings(&dir.current()).0, legacy);
        assert!(!dir.legacy_pointer().exists());
    }

    #[test]
    fn a_pointer_that_names_a_missing_profile_is_dropped() {
        let dir = TempDir::new("stale-pointer");
        let pointer = "version = 2\n\n[user-settings]\nactive = \"user_settings/gone.toml\"\n";
        std::fs::write(dir.legacy_pointer(), pointer).unwrap();

        let store = ConfigStore::open(Some(dir.current()), Instant::now());
        assert_eq!(store.status(), &LoadStatus::Created);
        assert_eq!(store.settings(), &SettingsFile::default());
        assert!(
            !dir.legacy_pointer().exists(),
            "the dead pointer is removed"
        );
    }

    #[test]
    fn a_bare_name_keeps_the_extension_and_lives_in_the_user_settings_folder() {
        let dir = TempDir::new("resolve");
        let folder = dir.folder();

        assert_eq!(user_path(&folder, "ada"), folder.join("ada.toml"));
        assert_eq!(user_path(&folder, " ada "), folder.join("ada.toml"));
        assert_eq!(user_path(&folder, "ada.toml"), folder.join("ada.toml"));
        assert_eq!(
            user_path(&folder, "shots/one"),
            folder.join("shots").join("one.toml")
        );

        let absolute = if cfg!(windows) {
            r"C:\tmp\ada.toml"
        } else {
            "/tmp/ada.toml"
        };
        assert_eq!(user_path(&folder, absolute), PathBuf::from(absolute));
    }

    #[test]
    fn only_the_defaults_file_of_the_folder_is_read_only() {
        let dir = TempDir::new("read-only");
        let folder = dir.folder();
        std::fs::create_dir_all(&folder).unwrap();
        write_defaults_file(&folder).unwrap();

        assert!(is_defaults_file(&folder, &defaults_file(&folder)));
        // The same file spelled another way is still the defaults file.
        assert!(is_defaults_file(
            &folder,
            &folder.join(".").join(DEFAULTS_FILE)
        ));
        assert!(!is_defaults_file(&folder, &folder.join(CURRENT_FILE)));
        assert!(!is_defaults_file(&folder, &folder.join("ada.toml")));
    }
}
