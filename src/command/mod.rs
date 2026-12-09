//! Command bus: the single channel through which the running application changes.
//!
//! Both the console prompt and the GUI widgets send a [`CommandRequest`] instead
//! of mutating state directly, so every action has a textual form the user can
//! type, read back in the log, and repeat:
//!
//! ```text
//! console prompt ─┐
//!                 ├─> CommandRequest ─> dispatch_commands ─> Effect ─> resources
//! GUI widget   ───┘                                      └─> CommandLog
//! ```
//!
//! A command never touches a resource itself: it returns a [`CommandOutcome`]
//! with lines to print and [`Effect`]s to apply, and [`dispatch_commands`] is the
//! only place that writes them. Commands therefore stay pure and testable, and
//! the log stays honest - what the console shows is what actually happened.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::time::Instant;

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use bevy::window::RequestRedraw;

use crate::app::persist::{ApplyWindow, ConfigStore, LoadedSettings};
use crate::app::settings::{
    BackgroundMode, ConsoleLayout, FontSettings, GizmoSettings, GridColorTarget, GridSettings,
    GuiColors, MenuSettings, NavigationStyle, SidebarLayout, SidebarTab, SnapSettings,
    UnitSettings,
};
use crate::i18n::Language;
use crate::ui::console::ConsolePanel;
use crate::ui::help::HelpDialog;
use crate::ui::settings_file_dialog::{SettingsFileDialog, SettingsFileDialogMode};
use crate::ui::sidebar::SidebarPanel;
use crate::ui::ui_settings::UiSettingsDialog;
use crate::ui::units_dialog::UnitsDialog;
use crate::viewport::{ViewAxis, ViewProjection};

mod builtin;
mod parser;
mod registry;

use parser::format_color;
use registry::{CommandContext, CommandRegistry, SettingsPaths};

/// How many lines the console keeps; older lines are dropped.
///
/// The log is laid out in full on every redraw (egui has no virtualized scroll
/// area), so the cap also bounds the cost of drawing the console.
const LOG_CAPACITY: usize = 500;

/// The authoritative command reference, embedded at build time.
///
/// `help` shows it in the Command Reference dialog and the doc-sync test in
/// `registry` compares it with the registered verbs, so the page a user reads
/// and the commands the application understands are the same document.
pub(crate) const COMMAND_REFERENCE: &str = include_str!("../../docs/commands.md");

/// A line to run, queued by the console prompt or by a GUI widget.
#[derive(Message, Debug, Clone)]
pub(crate) struct CommandRequest {
    /// The raw command line, e.g. `console dock left`.
    pub(crate) line: String,
}

impl CommandRequest {
    /// Queues `line` for the next dispatch.
    pub(crate) fn new(line: impl Into<String>) -> Self {
        Self { line: line.into() }
    }
}

/// Request the command bus publishes for the viewport.
#[derive(Message, Debug, Clone, Copy)]
pub(crate) struct ResetCamera;

/// Ask the viewport to glide the camera onto an axis.
///
/// A message rather than an effect write: the flight belongs to the camera, which
/// owns its own animation state, and `view axis` must also work while one is
/// already running.
#[derive(Message, Debug, Clone, Copy)]
pub(crate) struct AlignCamera(pub(crate) ViewAxis);

/// How a line of the console log is drawn and prefixed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LogKind {
    /// A command the user (or a widget) sent.
    Input,
    /// Ordinary command output.
    Output,
    /// A failed command.
    Error,
    /// A message from the application itself, e.g. the banner.
    Info,
}

impl LogKind {
    /// Prefix printed in front of a line of this kind.
    pub(crate) fn prefix(self) -> &'static str {
        match self {
            Self::Input => "> ",
            Self::Output => "",
            Self::Error => "! ",
            Self::Info => "",
        }
    }
}

/// One line of the console log.
#[derive(Debug, Clone)]
pub(crate) struct LogLine {
    /// Text without the [`LogKind::prefix`].
    pub(crate) text: String,
    /// How the line is drawn.
    pub(crate) kind: LogKind,
}

impl LogLine {
    /// Creates a line of `kind` from `text`.
    pub(crate) fn new(kind: LogKind, text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            kind,
        }
    }
}

/// Output record of the command bus, drawn by the console.
#[derive(Resource, Debug)]
pub(crate) struct CommandLog {
    lines: VecDeque<LogLine>,
}

impl Default for CommandLog {
    fn default() -> Self {
        Self {
            lines: VecDeque::with_capacity(LOG_CAPACITY),
        }
    }
}

impl CommandLog {
    /// Appends a line, dropping the oldest one once the cap is reached.
    pub(crate) fn push(&mut self, line: LogLine) {
        self.lines.push_back(line);
        while self.lines.len() > LOG_CAPACITY {
            self.lines.pop_front();
        }
    }

    /// Appends every line of `lines`.
    pub(crate) fn extend(&mut self, lines: impl IntoIterator<Item = LogLine>) {
        for line in lines {
            self.push(line);
        }
    }

    /// Drops everything.
    pub(crate) fn clear(&mut self) {
        self.lines.clear();
    }

    /// Every line, oldest first.
    pub(crate) fn lines(&self) -> impl ExactSizeIterator<Item = &LogLine> {
        self.lines.iter()
    }

    /// Prints the greeting every console session starts with.
    pub(crate) fn welcome(&mut self) {
        self.push(LogLine::new(
            LogKind::Info,
            format!(
                "rFEA {} - type \"help\" for the command reference",
                env!("CARGO_PKG_VERSION")
            ),
        ));
    }
}

/// Everything a command line can change outside the log.
///
/// Effects are applied by [`dispatch_commands`], so a command can describe a
/// change without knowing which subsystem owns it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Effect {
    /// Replace the GUI colors.
    Colors(GuiColors),
    /// Replace the menu and command-line font sizes.
    Fonts(FontSettings),
    /// Replace the interface language.
    Language(Language),
    /// Replace the mouse bindings of the 3D view.
    Navigation(NavigationStyle),
    /// Replace the corner and size of the orientation gizmo.
    Gizmo(GizmoSettings),
    /// Replace the background colour and opacity of the contextual menus.
    Menu(MenuSettings),
    /// Replace the ground grid: visibility, cell size, subdivisions, colours.
    Grid(GridSettings),
    /// Replace the snapping modes of the editing tools.
    Snap(SnapSettings),
    /// Replace the display units of the project (length, angle, force).
    Units(UnitSettings),
    /// Replace the projection of the 3D view.
    Projection(ViewProjection),
    /// Glide the camera onto an axis.
    ViewAxis(ViewAxis),
    /// Show, hide, dock or resize the console.
    Console(ConsoleLayout),
    /// Show, hide, dock, resize or switch the tab of the tool bar.
    Sidebar(SidebarLayout),
    /// Open the `UI Settings…` dialog.
    OpenUiSettingsDialog,
    /// Open the `Units` dialog.
    OpenUnitsDialog,
    /// Open the `Command Reference` dialog.
    OpenHelpDialog,
    /// Move keyboard focus to the console prompt.
    FocusConsole,
    /// Empty the log.
    ClearLog,
    /// Put the orbit camera back to its spawn pose.
    ResetCamera,
    /// Write the active user settings file now.
    SaveSettings,
    /// Write the settings to `path` and make it the active file; `None` opens the
    /// save dialog, so the user can pick the file.
    SaveSettingsAs(Option<PathBuf>),
    /// Read `path` and make it the active file; `None` opens the load dialog.
    LoadSettings(Option<PathBuf>),
    /// Quit the application.
    Exit,
}

/// Errors a command line can fail with; the text is what the console prints.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub(crate) enum CommandError {
    /// No command with that name is registered.
    #[error("unknown command \"{name}\" - type \"help\" for the command reference")]
    Unknown { name: String },
    /// The arguments did not match the command's usage line.
    #[error("usage: {usage}")]
    Usage { usage: &'static str },
    /// An argument had the right shape but an unusable value.
    #[error("invalid value \"{value}\" - expected {expected}")]
    InvalidValue {
        value: String,
        expected: &'static str,
    },
    /// The line itself could not be read, e.g. an unterminated quote.
    #[error("{0}")]
    Parse(String),
    /// Something the command needs does not exist in this session.
    #[error("{0}")]
    Unavailable(&'static str),
}

/// Composes the command bus: the request queue, the registry and the log.
pub struct CommandPlugin;

impl Plugin for CommandPlugin {
    fn build(&self, app: &mut App) {
        let mut log = CommandLog::default();
        log.welcome();

        app.add_message::<CommandRequest>()
            .add_message::<ResetCamera>()
            .add_message::<AlignCamera>()
            .insert_resource(log)
            .init_resource::<CommandRegistry>()
            .add_systems(Update, dispatch_commands);
    }
}

/// The commands that would restore `colors`, viewport background first.
///
/// The console prints them, and the color dialog sends them on `OK`, so the log
/// always contains the exact lines that reproduce the current colors - including
/// the five chrome surfaces (`colors set frame`, `set dialog`, `set top`,
/// `set intermediate`, `set highlighted`) that the bars, the tabs, the dialog bodies,
/// their sections and the chosen lines are drawn from, and the drag edge colour.
pub(crate) fn color_commands(colors: GuiColors) -> [String; 8] {
    let background = &colors.background;
    let background = match background.mode {
        BackgroundMode::Solid => format!(
            "colors set background solid {}",
            format_color(background.color)
        ),
        BackgroundMode::Gradient => format!(
            "colors set background gradient {} {} {}",
            format_color(background.color),
            format_color(background.gradient.end_color),
            background.gradient.direction.name(),
        ),
    };
    [
        background,
        format!("colors set frame {}", format_color(colors.background_frame)),
        format!(
            "colors set dialog {}",
            format_color(colors.background_dialog)
        ),
        format!("colors set top {}", format_color(colors.background_top)),
        format!(
            "colors set intermediate {}",
            format_color(colors.background_intermediate)
        ),
        format!(
            "colors set highlighted {}",
            format_color(colors.background_highlighted)
        ),
        format!("colors set edge {}", format_color(colors.drag_edge)),
        format!(
            "colors set console {} {}",
            format_color(colors.console.background),
            format_color(colors.console.text)
        ),
    ]
}

/// The commands that would restore `fonts`, menu first.
///
/// Like [`color_commands`], these are the lines the console prints and the lines
/// the UI settings dialog sends on `OK`, so the log always contains the exact
/// commands that reproduce the current text sizes.
pub(crate) fn font_commands(fonts: FontSettings) -> [String; 2] {
    [
        format!("font menu size {}", fonts.menu()),
        format!("font console size {}", fonts.console()),
    ]
}

/// The commands that would restore the contextual menu appearance.
///
/// Like [`font_commands`], these are the lines the console prints and the lines the
/// `Context menu` tab sends on `OK`, so the log always contains the exact commands
/// that reproduce the background, the text colour and the text size.
pub(crate) fn menu_commands(menu: MenuSettings) -> [String; 3] {
    let menu = menu.clamped();
    [
        format!(
            "menu background {} {}",
            crate::app::settings::format_hex(menu.background),
            menu.opacity()
        ),
        format!("menu text {}", crate::app::settings::format_hex(menu.text)),
        format!("menu font size {}", menu.font_size()),
    ]
}

/// The command that selects `language`.
///
/// Like [`font_commands`], this is the line the console prints and the line the
/// `Language` tab sends on `OK`, so the log always contains the exact command that
/// reproduces the current language. The verb and its argument stay English.
pub(crate) fn language_command(language: Language) -> String {
    format!("language {}", language.code())
}

/// The command that selects the 3D navigation `style`.
///
/// Like [`language_command`], this is the line the console prints and the line the
/// `View control` tab sends on `OK`, so the log always contains the exact command
/// that reproduces the current mouse bindings.
pub(crate) fn navigation_command(style: NavigationStyle) -> String {
    format!("view navigation {}", style.name())
}

/// The commands that would restore `gizmo`, corner first.
///
/// Like [`font_commands`], these are the lines the console prints and the lines
/// the `Gizmo` tab sends on `OK`, so the log always contains the exact commands
/// that reproduce the gizmo placement.
pub(crate) fn gizmo_commands(gizmo: GizmoSettings) -> [String; 2] {
    let gizmo = gizmo.clamped();
    [
        format!("gizmo corner {}", gizmo.corner.name()),
        format!("gizmo size {}", gizmo.size),
    ]
}

/// The command that selects `mode`, the projection of the 3D view.
pub(crate) fn projection_command(mode: ViewProjection) -> String {
    format!("view projection {}", mode.name())
}

/// The commands that would restore `layout`, visibility first.
///
/// Like [`grid_commands`], these are the lines the console prints and the lines
/// the tool bar's icons stand for, so the log always contains the exact commands
/// that reproduce the bar: whether it is shown, the edge it is docked to, the tab
/// it shows and how wide it is.
pub(crate) fn sidebar_commands(layout: SidebarLayout) -> [String; 4] {
    let layout = layout.clamped();
    [
        format!("sidebar {}", if layout.visible { "show" } else { "hide" }),
        format!("sidebar dock {}", layout.side.name()),
        sidebar_tab_command(layout.tab),
        format!("sidebar width {}", layout.width),
    ]
}

/// The command that selects `tab` in the tool bar.
///
/// Also what an icon of the strip queues, so clicking a tab and typing the line
/// are the same action and the log records both the same way.
pub(crate) fn sidebar_tab_command(tab: SidebarTab) -> String {
    format!("sidebar tab {}", tab.name())
}

/// The commands that would restore the ground grid, visibility first.
///
/// Like [`gizmo_commands`], these are the lines the console prints and the lines
/// the `Grid` tab sends on `OK`, so the log always contains the exact commands
/// that reproduce the grid: whether it is drawn, the size of one cell, how many
/// cells a major line spans, how far it reaches and the two greys it is painted
/// with. The axis lines are not configurable, so they have no line.
pub(crate) fn grid_commands(grid: GridSettings) -> [String; 6] {
    let grid = grid.clamped();
    let colors = grid.colors;
    [
        format!("grid {}", if grid.visible { "show" } else { "hide" }),
        format!("grid scale {}", grid.scale),
        format!("grid subdivision {}", grid.subdivision),
        format!("grid fade {}", grid.fade),
        format!(
            "grid color {} {}",
            GridColorTarget::Minor.name(),
            format_color(colors.minor)
        ),
        format!(
            "grid color {} {}",
            GridColorTarget::Major.name(),
            format_color(colors.major)
        ),
    ]
}

/// The commands that would restore the snapping modes, grid first.
///
/// Like [`grid_commands`], these are the lines the console prints and the command the
/// status bar's icon queues, so the log always contains the exact line that
/// reproduces the mode: `snap grid on` or `snap grid off`.
pub(crate) fn snap_commands(snap: SnapSettings) -> [String; 1] {
    [format!(
        "snap grid {}",
        if snap.grid { "on" } else { "off" }
    )]
}

/// The commands that would restore the project's display `units`, length first.
///
/// Like [`grid_commands`], these are the lines the console prints and the lines
/// the `Units` dialog sends on `OK`, so the log always contains the exact commands
/// that reproduce the units. Units are project state, so these lines change the
/// session only - nothing is written to the user settings file.
pub(crate) fn unit_commands(units: UnitSettings) -> [String; 3] {
    [
        format!("units length {}", units.length.name()),
        format!("units angle {}", units.angle.name()),
        format!("units force {}", units.force.name()),
    ]
}

/// Every resource a command effect can replace.
///
/// Bundled into one [`SystemParam`] because a system only has so many parameters
/// and this dispatcher already takes the log, the widgets and the effect queues;
/// it also keeps the list of written resources in one auditable place.
#[derive(SystemParam)]
pub(crate) struct CommandTargets<'w> {
    /// GUI and console colors.
    colors: ResMut<'w, GuiColors>,
    /// Menu and command-line font sizes.
    fonts: ResMut<'w, FontSettings>,
    /// Interface language.
    language: ResMut<'w, Language>,
    /// Mouse bindings of the 3D view.
    navigation: ResMut<'w, NavigationStyle>,
    /// Corner and size of the orientation gizmo.
    gizmo: ResMut<'w, GizmoSettings>,
    /// Background colour and opacity of the contextual menus.
    menu: ResMut<'w, MenuSettings>,
    /// Ground grid: visibility, cell size, subdivisions and colours.
    grid: ResMut<'w, GridSettings>,
    /// Snapping modes of the editing tools.
    snap: ResMut<'w, SnapSettings>,
    /// Display units of the project (length, angle, force).
    units: ResMut<'w, UnitSettings>,
    /// Projection of the 3D view.
    projection: ResMut<'w, ViewProjection>,
    /// Where the console sits and how thick it is.
    layout: ResMut<'w, ConsoleLayout>,
    /// Where the tool bar sits, which tab it shows and how wide it is.
    sidebar: ResMut<'w, SidebarLayout>,
    /// The per-user settings file.
    store: ResMut<'w, ConfigStore>,
    /// The console log.
    log: ResMut<'w, CommandLog>,
}

/// Runs every queued line and applies the effects it produced.
///
/// The parameter list is the system's data flow, and this is deliberately the one
/// place that writes command-owned resources; grouping the queues further would
/// only hide that.
#[allow(clippy::too_many_arguments)]
pub(crate) fn dispatch_commands(
    mut requests: MessageReader<CommandRequest>,
    registry: Res<CommandRegistry>,
    mut targets: CommandTargets,
    mut panel: ResMut<ConsolePanel>,
    mut tool_bar: ResMut<SidebarPanel>,
    mut dialog: ResMut<UiSettingsDialog>,
    mut help: ResMut<HelpDialog>,
    mut files: ResMut<SettingsFileDialog>,
    mut units_dialog: ResMut<UnitsDialog>,
    mut redraw: MessageWriter<RequestRedraw>,
    mut resets: MessageWriter<ResetCamera>,
    mut aligns: MessageWriter<AlignCamera>,
    mut windows: MessageWriter<ApplyWindow>,
    mut exit: MessageWriter<AppExit>,
) {
    let mut busy = false;

    for request in requests.read() {
        busy = true;
        // The paths are copied out of the store before the snapshot is built: the
        // context borrows them while the effects below write the store itself.
        let folder = targets.store.folder().map(Path::to_path_buf);
        let current = targets.store.current_path().map(Path::to_path_buf);
        let defaults = targets.store.defaults_path();
        // The snapshot is rebuilt per line, so `console dock left` followed by
        // `console size 400` sees the layout the first line produced.
        let context = CommandContext {
            colors: *targets.colors,
            console: *targets.layout,
            sidebar: *targets.sidebar,
            fonts: *targets.fonts,
            language: *targets.language,
            navigation: *targets.navigation,
            gizmo: *targets.gizmo,
            menu: *targets.menu,
            grid: *targets.grid,
            snap: *targets.snap,
            units: *targets.units,
            projection: *targets.projection,
            settings: SettingsPaths {
                folder: folder.as_deref(),
                current: current.as_deref(),
                defaults: defaults.as_deref(),
            },
            registry: &registry,
        };
        let (mut lines, effects) = run_line(&registry, &request.line, &context);

        for effect in effects {
            match effect {
                Effect::Colors(next) => *targets.colors = next,
                Effect::Fonts(next) => *targets.fonts = next,
                Effect::Language(next) => *targets.language = next,
                Effect::Navigation(next) => *targets.navigation = next,
                Effect::Gizmo(next) => *targets.gizmo = next.clamped(),
                Effect::Menu(next) => *targets.menu = next.clamped(),
                Effect::Grid(next) => *targets.grid = next.clamped(),
                Effect::Snap(next) => *targets.snap = next,
                Effect::Units(next) => *targets.units = next,
                Effect::Projection(next) => *targets.projection = next,
                Effect::ViewAxis(axis) => {
                    aligns.write(AlignCamera(axis));
                }
                Effect::Console(next) => {
                    if (next.size - targets.layout.size).abs() > f32::EPSILON {
                        // The panel is the only place that knows how thick it
                        // really is, so a size change travels through it.
                        panel.request_size(next.size);
                    }
                    *targets.layout = next;
                }
                Effect::Sidebar(next) => {
                    let next = next.clamped();
                    if (next.width - targets.sidebar.width()).abs() > f32::EPSILON {
                        // Like the console: only the panel knows how wide the bar
                        // really is, so a width change travels through it.
                        tool_bar.request_width(next.width);
                    }
                    *targets.sidebar = next;
                }
                Effect::OpenUiSettingsDialog => dialog.open(
                    *targets.colors,
                    *targets.fonts,
                    *targets.language,
                    *targets.navigation,
                    *targets.gizmo,
                    *targets.menu,
                    *targets.grid,
                ),
                Effect::OpenHelpDialog => help.open(),
                Effect::OpenUnitsDialog => units_dialog.open(*targets.units),
                Effect::FocusConsole => panel.request_focus(),
                Effect::ClearLog => targets.log.clear(),
                Effect::ResetCamera => {
                    resets.write(ResetCamera);
                }
                // The command cannot know whether the disk cooperates, so the
                // line reporting the result is written here, next to the write.
                Effect::SaveSettings => match targets.store.save_now(Instant::now()) {
                    Ok(path) => lines.push(LogLine::new(
                        LogKind::Output,
                        format!("settings saved to {}", path.display()),
                    )),
                    Err(error) => lines.push(LogLine::new(
                        LogKind::Error,
                        format!("settings not saved: {error:#}"),
                    )),
                },
                Effect::SaveSettingsAs(path) => match path {
                    Some(path) => match targets.store.save_as(path) {
                        Ok(path) => lines.push(LogLine::new(
                            LogKind::Output,
                            format!("settings saved to {}", path.display()),
                        )),
                        Err(error) => lines.push(LogLine::new(
                            LogKind::Error,
                            format!("settings not saved: {error:#}"),
                        )),
                    },
                    None => open_settings_dialog(
                        &targets.store,
                        &mut files,
                        SettingsFileDialogMode::Save,
                        &mut lines,
                    ),
                },
                Effect::LoadSettings(path) => match path {
                    Some(path) => match targets.store.load_from(path, Instant::now()) {
                        Ok(loaded) => {
                            apply_loaded_settings(
                                &mut targets,
                                &mut panel,
                                &mut tool_bar,
                                &mut windows,
                            );
                            lines.push(loaded_line(&loaded, targets.store.current_path()));
                        }
                        Err(error) => lines.push(LogLine::new(
                            LogKind::Error,
                            format!("settings not loaded: {error:#}"),
                        )),
                    },
                    None => open_settings_dialog(
                        &targets.store,
                        &mut files,
                        SettingsFileDialogMode::Load,
                        &mut lines,
                    ),
                },
                Effect::Exit => {
                    exit.write(AppExit::Success);
                }
            }
        }

        targets.log.extend(lines);
    }

    if busy {
        redraw.write(RequestRedraw);
    }
}

/// Opens the settings file dialog, or says why there is no layout to browse.
fn open_settings_dialog(
    store: &ConfigStore,
    files: &mut SettingsFileDialog,
    mode: SettingsFileDialogMode,
    lines: &mut Vec<LogLine>,
) {
    match (store.folder(), store.defaults_path()) {
        (Some(folder), Some(defaults)) => files.open(
            mode,
            folder.to_path_buf(),
            defaults,
            store.current_path().map(Path::to_path_buf),
        ),
        // The command already refuses this, so the line is a safeguard.
        _ => lines.push(LogLine::new(
            LogKind::Error,
            "settings are not available: this platform has no configuration folder",
        )),
    }
}

/// Writes every loaded setting into the resource that owns it.
///
/// A load replaces all of them at once, so it happens here: the dispatcher stays
/// the only writer, and the store is not allowed to reach into the subsystems.
fn apply_loaded_settings(
    targets: &mut CommandTargets<'_>,
    panel: &mut ConsolePanel,
    tool_bar: &mut SidebarPanel,
    windows: &mut MessageWriter<ApplyWindow>,
) {
    let file = *targets.store.settings();

    *targets.colors = file.colors();
    *targets.fonts = file.fonts();
    *targets.language = file.language();
    *targets.navigation = file.navigation();
    *targets.gizmo = file.gizmo();
    *targets.menu = file.menu();
    // Only the fading distance and the two greys are user settings: the grid's
    // visibility, cell size and subdivision count describe the project.
    let look = file.grid();
    *targets.grid = GridSettings {
        fade: look.fade(),
        colors: look.colors,
        ..*targets.grid
    };

    let console = file.console();
    if (console.size - targets.layout.size).abs() > f32::EPSILON {
        panel.request_size(console.size);
    }
    *targets.layout = console;

    // The tool bar is restored the same way: side, tab and width are settings, so
    // a loaded snapshot puts the bar where the file says.
    let sidebar = file.sidebar();
    if (sidebar.width() - targets.sidebar.width()).abs() > f32::EPSILON {
        tool_bar.request_width(sidebar.width());
    }
    *targets.sidebar = sidebar;

    // The window belongs to the shell, which applies the geometry in `Last`.
    windows.write(ApplyWindow(file.window()));
}

/// Parses and runs one line, collecting the log lines to print and the effects.
///
/// Failures are ordinary log lines: a command that rejects its arguments is not
/// an exceptional condition, it just prints its usage.
fn run_line(
    registry: &CommandRegistry,
    line: &str,
    context: &CommandContext<'_>,
) -> (Vec<LogLine>, Vec<Effect>) {
    let echo = line.trim();
    if echo.is_empty() {
        return (Vec::new(), Vec::new());
    }

    let mut lines = vec![LogLine::new(LogKind::Input, echo)];
    let invocation = match parser::parse_line(echo) {
        Ok(Some(invocation)) => invocation,
        Ok(None) => return (lines, Vec::new()),
        Err(error) => {
            lines.push(LogLine::new(LogKind::Error, error.to_string()));
            return (lines, Vec::new());
        }
    };

    let Some(spec) = registry.find(invocation.verb()) else {
        let error = CommandError::Unknown {
            name: invocation.verb().to_owned(),
        };
        lines.push(LogLine::new(LogKind::Error, error.to_string()));
        return (lines, Vec::new());
    };

    match (spec.run)(context, invocation.args()) {
        Ok(outcome) => {
            lines.extend(
                outcome
                    .lines
                    .into_iter()
                    .map(|text| LogLine::new(LogKind::Output, text)),
            );
            (lines, outcome.effects)
        }
        Err(error) => {
            lines.push(LogLine::new(LogKind::Error, error.to_string()));
            (lines, Vec::new())
        }
    }
}

/// The line a successful load prints, naming where the live file is now.
fn loaded_line(loaded: &LoadedSettings, current: Option<&Path>) -> LogLine {
    let shown = current.map_or_else(|| "?".to_owned(), |path| path.display().to_string());
    let line = if loaded.defaults {
        format!(
            "settings reset to the defaults of {} - changes are saved to {shown}",
            loaded.source.display()
        )
    } else {
        format!(
            "settings loaded from {} - changes are saved to {shown}",
            loaded.source.display()
        )
    };
    LogLine::new(LogKind::Output, line)
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;
    use crate::app::settings::SidebarSide;

    /// Snapshot a command sees while the tests run.
    fn context(registry: &CommandRegistry) -> CommandContext<'_> {
        CommandContext {
            colors: GuiColors::default(),
            console: ConsoleLayout::default(),
            sidebar: SidebarLayout::default(),
            fonts: FontSettings::default(),
            language: Language::default(),
            navigation: NavigationStyle::default(),
            gizmo: GizmoSettings::default(),
            menu: MenuSettings::default(),
            grid: GridSettings::default(),
            snap: SnapSettings::default(),
            units: UnitSettings::default(),
            projection: ViewProjection::default(),
            settings: SettingsPaths::default(),
            registry,
        }
    }

    /// A snapshot that knows the settings layout of a test user.
    fn context_with_settings<'a>(registry: &'a CommandRegistry) -> CommandContext<'a> {
        CommandContext {
            settings: SettingsPaths {
                folder: Some(Path::new("app/user_settings")),
                current: Some(Path::new("app/user_settings/current.toml")),
                defaults: Some(Path::new("app/user_settings/defaults.toml")),
            },
            ..context(registry)
        }
    }

    #[test]
    fn settings_save_asks_the_dispatcher_to_write_the_file() {
        let registry = CommandRegistry::default();
        let (lines, effects) = run_line(
            &registry,
            "settings save",
            &context_with_settings(&registry),
        );

        // The outcome line is written by the dispatcher, after the write.
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].kind, LogKind::Input);
        assert_eq!(effects, [Effect::SaveSettings]);
    }

    #[test]
    fn the_settings_file_forms_reach_the_dispatcher_with_their_paths() {
        let registry = CommandRegistry::default();
        let context = context_with_settings(&registry);

        let (_, effects) = run_line(&registry, "settings save as ada", &context);
        assert_eq!(
            effects,
            [Effect::SaveSettingsAs(Some(PathBuf::from(
                "app/user_settings/ada.toml"
            )))]
        );

        let (_, effects) = run_line(&registry, "settings load ada", &context);
        assert_eq!(
            effects,
            [Effect::LoadSettings(Some(PathBuf::from(
                "app/user_settings/ada.toml"
            )))]
        );

        // Without a file both forms ask for the dialog instead.
        let (_, effects) = run_line(&registry, "settings save as", &context);
        assert_eq!(effects, [Effect::SaveSettingsAs(None)]);
        let (_, effects) = run_line(&registry, "settings load", &context);
        assert_eq!(effects, [Effect::LoadSettings(None)]);
    }

    #[test]
    fn a_load_line_says_where_the_changes_go_now() {
        let current = Path::new("app/user_settings/current.toml");

        // Loading a snapshot: the values come from it, the live file keeps changing.
        let snapshot = LoadedSettings {
            source: PathBuf::from("app/user_settings/ada.toml"),
            defaults: false,
        };
        let line = loaded_line(&snapshot, Some(current));
        assert!(
            line.text.starts_with("settings loaded from "),
            "{}",
            line.text
        );
        assert!(
            line.text
                .ends_with("changes are saved to app/user_settings/current.toml"),
            "{}",
            line.text
        );

        // Loading the defaults is a reset of the same live file.
        let reset = LoadedSettings {
            source: PathBuf::from("app/user_settings/defaults.toml"),
            defaults: true,
        };
        let line = loaded_line(&reset, Some(current));
        assert!(
            line.text.starts_with("settings reset to the defaults of "),
            "{}",
            line.text
        );
        assert!(
            line.text
                .ends_with("changes are saved to app/user_settings/current.toml"),
            "{}",
            line.text
        );
    }

    #[test]
    fn a_successful_line_echoes_its_input_and_prints_the_output() {
        let registry = CommandRegistry::default();
        let (lines, _) = run_line(&registry, "echo hi", &context(&registry));
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].kind, LogKind::Input);
        assert_eq!(lines[0].text, "echo hi");
        assert_eq!(lines[1].kind, LogKind::Output);
        assert_eq!(lines[1].text, "hi");
    }

    #[test]
    fn an_unknown_command_prints_one_error_line() {
        let registry = CommandRegistry::default();
        let (lines, effects) = run_line(&registry, "nope", &context(&registry));
        assert_eq!(lines[0].kind, LogKind::Input);
        assert_eq!(lines[1].kind, LogKind::Error);
        assert!(lines[1].text.contains("unknown command"));
        assert!(effects.is_empty());
    }

    #[test]
    fn a_blank_line_does_nothing() {
        let registry = CommandRegistry::default();
        let (lines, effects) = run_line(&registry, "   ", &context(&registry));
        assert!(lines.is_empty());
        assert!(effects.is_empty());
    }

    #[test]
    fn failing_commands_apply_no_effects() {
        let registry = CommandRegistry::default();
        let (lines, effects) = run_line(&registry, "console dock sideways", &context(&registry));
        assert_eq!(lines[1].kind, LogKind::Error);
        assert!(effects.is_empty());
    }

    #[test]
    fn a_line_the_tokenizer_rejects_prints_a_parse_error() {
        let registry = CommandRegistry::default();
        let (lines, effects) = run_line(&registry, "echo \"open", &context(&registry));
        assert_eq!(lines[1].kind, LogKind::Error);
        assert!(lines[1].text.contains("unterminated"));
        assert!(effects.is_empty());
    }

    #[test]
    fn changing_the_size_reaches_the_console_panel() {
        let registry = CommandRegistry::default();
        let (_, effects) = run_line(&registry, "console size 300", &context(&registry));
        assert!(matches!(
            effects.as_slice(),
            [Effect::Console(layout)] if layout.size == 300.0
        ));
    }

    #[test]
    fn the_log_drops_the_oldest_lines_beyond_its_capacity() {
        let mut log = CommandLog::default();
        for index in 0..LOG_CAPACITY + 10 {
            log.push(LogLine::new(LogKind::Output, index.to_string()));
        }
        assert_eq!(log.lines().len(), LOG_CAPACITY);
        assert_eq!(log.lines().next().unwrap().text, "10");
    }

    #[test]
    fn the_log_can_be_cleared_and_greeted() {
        let mut log = CommandLog::default();
        log.welcome();
        assert_eq!(log.lines().len(), 1);
        assert_eq!(log.lines().next().unwrap().kind, LogKind::Info);

        log.clear();
        assert_eq!(log.lines().len(), 0);
    }

    #[test]
    fn prefixes_mark_input_and_errors() {
        assert_eq!(LogKind::Input.prefix(), "> ");
        assert_eq!(LogKind::Error.prefix(), "! ");
        assert_eq!(LogKind::Output.prefix(), "");
        assert_eq!(LogKind::Info.prefix(), "");
    }

    #[test]
    fn color_commands_reproduce_the_current_colors() {
        let [
            background,
            frame,
            dialog,
            top,
            intermediate,
            highlighted,
            edge,
            console,
        ] = color_commands(GuiColors::default());
        assert_eq!(
            background,
            "colors set background gradient #5B9EE8 #999B9F vertical"
        );
        assert_eq!(frame, "colors set frame #181818");
        assert_eq!(dialog, "colors set dialog #303030");
        assert_eq!(top, "colors set top #242424");
        assert_eq!(intermediate, "colors set intermediate #363636");
        assert_eq!(highlighted, "colors set highlighted #656565");
        assert_eq!(edge, "colors set edge #CCCCCC");
        assert_eq!(console, "colors set console #121214 #7FEB80");

        // ... and running them again reproduces the same colors.
        let registry = CommandRegistry::default();
        for line in color_commands(GuiColors::default()) {
            let (_, effects) = run_line(&registry, &line, &context(&registry));
            assert!(
                matches!(effects.as_slice(), [Effect::Colors(_)]),
                "`{line}` did not set a color"
            );
        }
    }

    #[test]
    fn font_commands_reproduce_the_current_sizes() {
        assert_eq!(
            font_commands(FontSettings::default()),
            ["font menu size 13", "font console size 13"]
        );

        // ... and running them again applies the same sizes.
        let registry = CommandRegistry::default();
        let fonts = FontSettings {
            menu: 18.0,
            console: 9.0,
        };
        let [menu, console] = font_commands(fonts);
        let (_, effects) = run_line(&registry, &menu, &context(&registry));
        assert!(matches!(effects.as_slice(), [Effect::Fonts(applied)] if applied.menu() == 18.0));
        let (_, effects) = run_line(&registry, &console, &context(&registry));
        assert!(matches!(effects.as_slice(), [Effect::Fonts(applied)] if applied.console() == 9.0));
    }

    #[test]
    fn menu_commands_reproduce_the_current_appearance() {
        assert_eq!(
            menu_commands(MenuSettings::default()),
            [
                "menu background #1B1B1F 0.85",
                "menu text #EBEBEB",
                "menu font size 13"
            ]
        );

        // Out-of-range values are echoed clamped, like `font` does.
        let clamped = MenuSettings {
            background: bevy_egui::egui::Color32::from_rgb(0x10, 0x20, 0x30),
            text: bevy_egui::egui::Color32::from_rgb(0xF0, 0xE0, 0xD0),
            opacity: 0.0,
            font_size: 99.0,
        };
        assert_eq!(
            menu_commands(clamped),
            [
                "menu background #102030 0.2",
                "menu text #F0E0D0",
                "menu font size 32"
            ]
        );

        // ... and running the lines again applies the same appearance.
        let registry = CommandRegistry::default();
        for line in menu_commands(MenuSettings {
            background: bevy_egui::egui::Color32::from_rgb(1, 2, 3),
            text: bevy_egui::egui::Color32::from_rgb(4, 5, 6),
            opacity: 0.5,
            font_size: 18.0,
        }) {
            let (_, effects) = run_line(&registry, &line, &context(&registry));
            assert!(
                matches!(effects.as_slice(), [Effect::Menu(_)]),
                "`{line}` did not set the menu appearance"
            );
        }
    }

    #[test]
    fn language_command_reproduces_the_current_language() {
        assert_eq!(language_command(Language::English), "language en");
        assert_eq!(language_command(Language::French), "language fr");

        // ... and running it again applies the same language.
        let registry = CommandRegistry::default();
        let (_, effects) = run_line(
            &registry,
            &language_command(Language::French),
            &context(&registry),
        );
        assert!(matches!(
            effects.as_slice(),
            [Effect::Language(Language::French)]
        ));
    }

    #[test]
    fn navigation_command_reproduces_the_current_style() {
        assert_eq!(
            navigation_command(NavigationStyle::Viewer),
            "view navigation viewer"
        );
        assert_eq!(
            navigation_command(NavigationStyle::Blender),
            "view navigation blender"
        );

        // ... and running it again applies the same style.
        let registry = CommandRegistry::default();
        let (_, effects) = run_line(
            &registry,
            &navigation_command(NavigationStyle::Maya),
            &context(&registry),
        );
        assert!(matches!(
            effects.as_slice(),
            [Effect::Navigation(NavigationStyle::Maya)]
        ));
    }

    #[test]
    fn gizmo_commands_reproduce_the_current_placement() {
        assert_eq!(
            gizmo_commands(GizmoSettings::default()),
            ["gizmo corner top-right", "gizmo size 96"]
        );

        // Out-of-range sizes are echoed clamped, like `font` does.
        assert_eq!(
            gizmo_commands(GizmoSettings {
                corner: crate::app::settings::GizmoCorner::BottomLeft,
                size: 1000.0,
            }),
            ["gizmo corner bottom-left", "gizmo size 240"]
        );

        // ... and running them again applies the same placement.
        let registry = CommandRegistry::default();
        let [corner, size] = gizmo_commands(GizmoSettings {
            corner: crate::app::settings::GizmoCorner::TopLeft,
            size: 120.0,
        });
        let (_, effects) = run_line(&registry, &corner, &context(&registry));
        assert!(matches!(
            effects.as_slice(),
            [Effect::Gizmo(settings)] if settings.corner == crate::app::settings::GizmoCorner::TopLeft
        ));
        let (_, effects) = run_line(&registry, &size, &context(&registry));
        assert!(matches!(
            effects.as_slice(),
            [Effect::Gizmo(settings)] if settings.size() == 120.0
        ));
    }

    #[test]
    fn grid_commands_reproduce_the_current_settings() {
        assert_eq!(
            grid_commands(GridSettings::default()),
            [
                "grid show",
                "grid scale 1",
                "grid subdivision 10",
                "grid fade 200",
                "grid color minor #646464",
                "grid color major #5A5A5A",
            ]
        );

        // The axis lines are fixed red/green: no command can recolour them.
        for line in grid_commands(GridSettings::default()) {
            assert!(
                !line.contains("axis"),
                "`{line}` offers an axis colour, which must stay fixed"
            );
        }

        // A hidden grid is echoed as `grid hide`, and out-of-range numbers are
        // clamped, like `font` and `gizmo` do.
        let hidden = GridSettings {
            visible: false,
            scale: 0.0,
            subdivision: 1000,
            fade: 0.0,
            ..GridSettings::default()
        };
        let lines = grid_commands(hidden);
        assert_eq!(lines[0], "grid hide");
        assert_eq!(lines[1], "grid scale 0.001");
        assert_eq!(lines[2], "grid subdivision 100");
        assert_eq!(lines[3], "grid fade 5");

        // ... and running every line again applies the same grid.
        let registry = CommandRegistry::default();
        for line in grid_commands(GridSettings {
            visible: true,
            scale: 2.5,
            subdivision: 4,
            fade: 60.0,
            colors: crate::app::settings::GridColors {
                minor: bevy_egui::egui::Color32::from_rgb(1, 2, 3),
                ..crate::app::settings::GridColors::default()
            },
        }) {
            let (_, effects) = run_line(&registry, &line, &context(&registry));
            assert!(
                matches!(effects.as_slice(), [Effect::Grid(_)]),
                "`{line}` did not set the grid"
            );
        }
    }

    #[test]
    fn snap_commands_reproduce_the_current_modes() {
        assert_eq!(
            snap_commands(SnapSettings::default()),
            ["snap grid off"],
            "grid snapping starts switched off"
        );
        assert_eq!(snap_commands(SnapSettings { grid: true }), ["snap grid on"]);

        // ... and running the line again applies the same mode.
        let registry = CommandRegistry::default();
        for line in [
            snap_commands(SnapSettings { grid: true })[0].clone(),
            snap_commands(SnapSettings::default())[0].clone(),
        ] {
            let (_, effects) = run_line(&registry, &line, &context(&registry));
            assert!(
                matches!(effects.as_slice(), [Effect::Snap(_)]),
                "`{line}` did not set the snapping mode"
            );
        }
    }

    #[test]
    fn sidebar_commands_reproduce_the_current_bar() {
        assert_eq!(
            sidebar_commands(SidebarLayout::default()),
            [
                "sidebar show",
                "sidebar dock right",
                "sidebar tab geometry",
                "sidebar width 280",
            ]
        );

        // A hidden bar on the other edge, showing another tab, with an
        // out-of-range width: echoed clamped, like `grid` does.
        assert_eq!(
            sidebar_commands(SidebarLayout {
                visible: false,
                side: SidebarSide::Right,
                tab: SidebarTab::Loads,
                width: 5000.0,
            }),
            [
                "sidebar hide",
                "sidebar dock right",
                "sidebar tab loads",
                "sidebar width 640",
            ]
        );

        // ... and running every line again applies the same bar.
        let registry = CommandRegistry::default();
        for line in sidebar_commands(SidebarLayout {
            visible: true,
            side: SidebarSide::Right,
            tab: SidebarTab::Supports,
            width: 320.0,
        }) {
            let (_, effects) = run_line(&registry, &line, &context(&registry));
            assert!(
                matches!(effects.as_slice(), [Effect::Sidebar(_)]),
                "`{line}` did not set the tool bar"
            );
        }
    }

    #[test]
    fn a_tab_icon_queues_the_line_the_user_could_type() {
        for tab in SidebarTab::ALL {
            let line = sidebar_tab_command(tab);
            assert_eq!(line, format!("sidebar tab {}", tab.name()));
            // The line really selects that tab through the registry.
            let registry = CommandRegistry::default();
            let (_, effects) = run_line(&registry, &line, &context(&registry));
            assert!(
                matches!(
                    effects.as_slice(),
                    [Effect::Sidebar(layout)] if layout.tab == tab && layout.visible
                ),
                "`{line}` did not select {tab:?}"
            );
        }
    }

    #[test]
    fn unit_commands_reproduce_the_current_units() {
        assert_eq!(
            unit_commands(UnitSettings::default()),
            ["units length m", "units angle rad", "units force kN",]
        );

        // ... and running every line again applies the same units.
        let registry = CommandRegistry::default();
        let units = UnitSettings {
            length: crate::app::settings::LengthUnit::Millimeter,
            angle: crate::app::settings::AngleUnit::Degree,
            force: crate::app::settings::ForceUnit::DecaNewton,
        };
        for line in unit_commands(units) {
            let (_, effects) = run_line(&registry, &line, &context(&registry));
            assert!(
                matches!(effects.as_slice(), [Effect::Units(_)]),
                "`{line}` did not set the units"
            );
        }
    }

    #[test]
    fn projection_command_reproduces_the_current_mode() {
        assert_eq!(
            projection_command(ViewProjection::Perspective),
            "view projection perspective"
        );
        assert_eq!(
            projection_command(ViewProjection::Parallel),
            "view projection parallel"
        );

        let registry = CommandRegistry::default();
        let (_, effects) = run_line(
            &registry,
            &projection_command(ViewProjection::Parallel),
            &context(&registry),
        );
        assert!(matches!(
            effects.as_slice(),
            [Effect::Projection(ViewProjection::Parallel)]
        ));
    }
}
