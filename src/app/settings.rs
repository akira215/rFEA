//! Application settings: the colors the GUI and the viewport are drawn with, the
//! layout of the docked console, the UI text sizes, the appearance of the
//! contextual menus and the mouse navigation style of the 3D view.
//!
//! [`GuiColors`] is the single owner of the color state. The egui layer edits it
//! through the `Settings ▸ UI Settings…` dialog and the color commands, and both
//! the frame clear color and the viewport background material are derived from
//! it, so a color change never has to be propagated to several places by hand.
//!
//! [`FontSettings`] owns the text sizes the same way, in two independent values:
//! the egui layer derives every menu/dialog text style from `menu`, and the console
//! log and prompt are drawn at `console`, so changing one size never disturbs the
//! other. Both share the same limits and default.
//!
//! [`MenuSettings`] owns everything a contextual menu is painted with: a background
//! colour, an opacity, a text colour and a text size. The colour is kept apart from
//! the opacity so fading a menu never loses the colour that was picked, and the text
//! size lives here rather than in [`FontSettings`] because a menu is the only
//! surface it sizes.
//!
//! [`ConsoleLayout`] owns where the command-line console sits and how thick it
//! is; the panel draws itself from it and writes the dragged size back, so a
//! `console size` command and a drag on the panel edge share one value.
//!
//! [`SidebarLayout`] owns the docked tool bar the same way: its side, the tab it
//! shows, its width and whether it is visible. The tab is persisted so the bar
//! reopens on the tool the user was last using, and the icon strip only ever
//! queues the `sidebar tab …` command that selects one.
//!
//! [`NavigationStyle`] owns which mouse chords orbit, pan and zoom the 3D view. It
//! is the only description of that mapping the interface has: the camera controller
//! reads the resource and the `View control` tab prints the table of the same
//! styles, so a screenshot of the dialog is the truth about the bindings.
//!
//! [`GizmoSettings`] owns where the orientation gizmo sits and how big it is; the
//! egui overlay draws itself from it and the `Gizmo` tab edits it, so the corner
//! and size have a single owner.
//!
//! [`GridSettings`] owns the ground grid: visibility, cell size, subdivision count
//! and the two greys its lines are drawn with. Only [`GridSettings::colors`] is a
//! user setting - the rest describes the model's ground plane, so it belongs to the
//! project and is kept in the session until `io/` saves it with the project file.
//! The axis lines are not part of it at all: the `X` axis is always red and the
//! `Y` axis always green, because that pair is the orientation cue.
//!
//! [`SnapSettings`] owns the snapping modes of the editing tools, the ortho lock of the
//! beam tool and [`NodeTool`] which tool is armed in the 3D view. Both are **project**
//! state like [`UnitSettings`]: `snap grid` - and the `Nodes` frame's icon, which queues
//! it - toggles snapping, `snap ortho` locks the member being drawn on an axis,
//! `model node tool` and the same frame's other icon arm the node tool, the node tool is
//! what reads the snapping mode, and `io/` will save both with
//! the project file rather than per user. [`PropertiesLayout`] is the opposite: where
//! the properties panel sits - and which of its two sheets (nodes, beams) is open - is
//! **view** state, persisted with the other panel layouts.
//!
//! [`TilesFile`] is the arrangement of the tiled workspace: the `egui_tiles` tree
//! the panes live in, flattened into a list of nodes with their shares. It is
//! **view** state persisted as `[tiles]`, next to the panel layouts it was built
//! from when it is still empty.
//!
//! The structs are serialized as the `[colors]`, `[console]`, `[sidebar]`,
//! `[fonts]`, `[menu]`, `[gizmo]`, `[grid]` and `[tiles]` tables of the per-user
//! `settings.toml`, and [`NavigationStyle`] as its top-level `navigation` key (see
//! [`super::persist`]), so a new field on any of them is persisted automatically. A
//! brand-new settings struct only has to be reachable from
//! [`super::persist::SettingsFile`] and appear in that module's round-trip test.
//! `[grid]` holds the colours only, on purpose.

use bevy::prelude::*;
use bevy_egui::egui::Color32;
use serde::{Deserialize, Serialize};

use crate::model::{Beam, BeamId};

/// Default start color of the gradient background: a sky blue, as an 8-bit sRGB
/// color.
const DEFAULT_GRADIENT_START: Color32 = Color32::from_rgb(91, 158, 232);

/// Default end color of the gradient background: a neutral grey.
const DEFAULT_GRADIENT_END: Color32 = Color32::from_rgb(153, 155, 159);

/// How the viewport background is filled.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum BackgroundMode {
    /// A single flat color, [`BackgroundTheme::color`].
    Solid,
    /// Two colors blended across the viewport.
    #[default]
    Gradient,
}

/// Axis a [`BackgroundMode::Gradient`] runs along.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum GradientDirection {
    /// [`BackgroundTheme::color`] on the top edge, [`Gradient::end_color`] on the bottom.
    #[default]
    Vertical,
    /// Start color on the left edge, end color on the right edge.
    Horizontal,
    /// Start color in the top-left corner, end color in the bottom-right corner.
    DiagonalDown,
    /// Start color in the top-right corner, end color in the bottom-left corner.
    DiagonalUp,
}

impl GradientDirection {
    /// Every direction, in the order the settings dialog lists them.
    pub(crate) const ALL: [Self; 4] = [
        Self::Vertical,
        Self::Horizontal,
        Self::DiagonalDown,
        Self::DiagonalUp,
    ];

    /// Name used on the command line, e.g. `diagonal-down`.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Vertical => "vertical",
            Self::Horizontal => "horizontal",
            Self::DiagonalDown => "diagonal-down",
            Self::DiagonalUp => "diagonal-up",
        }
    }

    /// Parses a [`Self::name`], ignoring case.
    pub(crate) fn from_name(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|direction| direction.name().eq_ignore_ascii_case(name))
    }
}

/// Second color and direction of a gradient background.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub(crate) struct Gradient {
    /// Color reached at the far edge or corner selected by `direction`.
    #[serde(with = "hex_color")]
    pub(crate) end_color: Color32,
    /// Axis the blend runs along.
    pub(crate) direction: GradientDirection,
}

impl Default for Gradient {
    /// The gradient the default background uses: sky blue to neutral grey.
    fn default() -> Self {
        Self {
            end_color: DEFAULT_GRADIENT_END,
            direction: GradientDirection::Vertical,
        }
    }
}

/// How the viewport background is painted.
///
/// Both colors are kept even in [`BackgroundMode::Solid`] mode, so switching
/// between the two modes never loses an edit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub(crate) struct BackgroundTheme {
    /// Solid or gradient fill.
    pub(crate) mode: BackgroundMode,
    /// Fill color, or the start color of the gradient.
    #[serde(with = "hex_color")]
    pub(crate) color: Color32,
    /// Second color and direction, only used by [`BackgroundMode::Gradient`].
    pub(crate) gradient: Gradient,
}

impl BackgroundTheme {
    /// Background colors at the four viewport corners, in linear space, ordered
    /// top-left, top-right, bottom-left, bottom-right.
    ///
    /// Solid mode returns the same color four times, so one shader and one
    /// uniform cover both modes.
    pub(crate) fn corners(self) -> [[f32; 4]; 4] {
        let start = linear(self.color);
        let end = linear(self.gradient.end_color);
        match self.mode {
            BackgroundMode::Solid => [start; 4],
            BackgroundMode::Gradient => match self.gradient.direction {
                GradientDirection::Vertical => [start, start, end, end],
                GradientDirection::Horizontal => [start, end, start, end],
                // The two off corners sit exactly halfway so the blend stays a
                // clean diagonal instead of a bilinear "diamond".
                GradientDirection::DiagonalDown => {
                    let middle = mix(start, end);
                    [start, middle, middle, end]
                }
                GradientDirection::DiagonalUp => {
                    let middle = mix(start, end);
                    [middle, start, end, middle]
                }
            },
        }
    }
}

impl Default for BackgroundTheme {
    /// A vertical sky-to-grey gradient: the viewport looks like a horizon, which
    /// gives the 3D scene a readable backdrop without tinting the geometry.
    fn default() -> Self {
        Self {
            mode: BackgroundMode::Gradient,
            color: DEFAULT_GRADIENT_START,
            gradient: Gradient {
                end_color: DEFAULT_GRADIENT_END,
                direction: GradientDirection::Vertical,
            },
        }
    }
}

/// Default chrome background: near black, so the application bar, the tool sidedock
/// strip and the dialog frames read as one shell.
const DEFAULT_BACKGROUND_FRAME: Color32 = Color32::from_rgb(0x18, 0x18, 0x18);

/// Default raised surface (the open tab and the content area): one step lighter than
/// the chrome, so a tab that uses it merges with the content beside it.
const DEFAULT_BACKGROUND_DIALOG: Color32 = Color32::from_rgb(0x30, 0x30, 0x30);

/// Default top-level surface: the fill of a section inside a dialog body, one step
/// darker than the body so a group of controls reads as a section cut into it.
const DEFAULT_BACKGROUND_TOP: Color32 = Color32::from_rgb(0x24, 0x24, 0x24);

/// Default intermediate surface: the recessed area inside a section (a preview well),
/// one step darker than the top-level surface it sits in.
const DEFAULT_BACKGROUND_INTERMEDIATE: Color32 = Color32::from_rgb(0x36, 0x36, 0x36);

/// Default highlighted surface: the background of a chosen line (the selected row of
/// the `View control` table).
const DEFAULT_BACKGROUND_HIGHLIGHTED: Color32 = Color32::from_rgb(0x65, 0x65, 0x65);

/// Default colour of a drag edge: the line a panel shows while its edge is hovered or
/// being dragged.
const DEFAULT_DRAG_EDGE: Color32 = Color32::from_rgb(0xCC, 0xCC, 0xCC);

/// Editable GUI colors, owned by the app shell and edited by the settings dialog.
///
/// Five of them are the whole colour scheme of the chrome: `background_frame` is the
/// surface every frame is drawn on (the application bar, the tool sidedock strip,
/// the dialog frames and the tabs of a dialog that are not open), `background_dialog`
/// is the raised surface that the open tab and the content area share (which is what
/// makes a tab look like the tab of its pane), `background_top` is the fill of a
/// section inside a dialog body (`chrome::section`), `background_intermediate` is the
/// recessed area inside such a section and `background_highlighted` the background of
/// a chosen line. All of them are user settings: no widget may hard-code a chrome
/// surface colour.
#[derive(Resource, Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub(crate) struct GuiColors {
    /// How the 3D viewport background is painted.
    pub(crate) background: BackgroundTheme,
    /// Chrome surface: application bar, status bar, tool sidedock strip, dialog
    /// frames and inactive dialog tabs.
    #[serde(with = "hex_color")]
    pub(crate) background_frame: Color32,
    /// Raised surface: the open tab and the content area beside/below it (the tool
    /// sidedock pane and every dialog body).
    #[serde(with = "hex_color")]
    pub(crate) background_dialog: Color32,
    /// Top-level surface: the fill of every section inside a dialog body.
    #[serde(with = "hex_color")]
    pub(crate) background_top: Color32,
    /// Intermediate surface: the recessed area inside a section, e.g. the text
    /// preview of the `Fonts` tab.
    #[serde(with = "hex_color")]
    pub(crate) background_intermediate: Color32,
    /// Highlighted surface: the background of a chosen line.
    #[serde(with = "hex_color")]
    pub(crate) background_highlighted: Color32,
    /// Colour of every edge the user can drag (console panel, tool sidedock) while it
    /// is hovered or being dragged.
    #[serde(with = "hex_color")]
    pub(crate) drag_edge: Color32,
    /// Colors the command-line console is painted with.
    pub(crate) console: ConsolePalette,
}

impl Default for GuiColors {
    /// The default scheme: near-black chrome with one step lighter content surfaces.
    fn default() -> Self {
        Self {
            background: BackgroundTheme::default(),
            background_frame: DEFAULT_BACKGROUND_FRAME,
            background_dialog: DEFAULT_BACKGROUND_DIALOG,
            background_top: DEFAULT_BACKGROUND_TOP,
            background_intermediate: DEFAULT_BACKGROUND_INTERMEDIATE,
            background_highlighted: DEFAULT_BACKGROUND_HIGHLIGHTED,
            drag_edge: DEFAULT_DRAG_EDGE,
            console: ConsolePalette::default(),
        }
    }
}

impl GuiColors {
    /// Color the frame is cleared to.
    ///
    /// The background start color doubles as the clear color, so a frame never
    /// flashes a color the viewport background does not start with.
    pub(crate) fn clear_color(self) -> ClearColor {
        ClearColor(to_color(self.background.color))
    }
}

/// Default console background: near black, so the log reads like a terminal.
const DEFAULT_CONSOLE_BACKGROUND: Color32 = Color32::from_rgb(18, 18, 20);

/// Default console text: a terminal green, readable on that background.
const DEFAULT_CONSOLE_TEXT: Color32 = Color32::from_rgb(127, 235, 128);

/// Smallest thickness the console panel can be dragged to, in egui points.
pub(crate) const CONSOLE_MIN_SIZE: f32 = 80.0;

/// Thickness a freshly opened console panel starts with, in egui points.
pub(crate) const CONSOLE_DEFAULT_SIZE: f32 = 220.0;

/// Largest fraction of the viewport the console may take along its axis.
pub(crate) const CONSOLE_MAX_FRACTION: f32 = 0.85;

/// The two colors the command-line console is painted with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub(crate) struct ConsolePalette {
    /// Fill of the console panel.
    #[serde(with = "hex_color")]
    pub(crate) background: Color32,
    /// Color of the log, the prompt and its hint text.
    #[serde(with = "hex_color")]
    pub(crate) text: Color32,
}

impl ConsolePalette {
    /// Color of the console outline and of the line above the prompt.
    ///
    /// A half-way blend keeps the edge a shade of the palette instead of
    /// introducing a third color the settings dialog would have to expose.
    pub(crate) fn edge(self) -> Color32 {
        let blend = |start: u8, end: u8| ((u16::from(start) + u16::from(end)) / 2) as u8;
        Color32::from_rgb(
            blend(self.background.r(), self.text.r()),
            blend(self.background.g(), self.text.g()),
            blend(self.background.b(), self.text.b()),
        )
    }
}

impl Default for ConsolePalette {
    /// A dark terminal palette: readable without competing with the 3D view.
    fn default() -> Self {
        Self {
            background: DEFAULT_CONSOLE_BACKGROUND,
            text: DEFAULT_CONSOLE_TEXT,
        }
    }
}

/// Edge of the window the console panel is docked to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum DockSide {
    /// Along the bottom edge.
    #[default]
    Bottom,
    /// Along the top edge, right below the application bar.
    Top,
    /// Along the left edge.
    Left,
    /// Along the right edge.
    Right,
}

impl DockSide {
    /// Every side, in the order `help` lists them.
    pub(crate) const ALL: [Self; 4] = [Self::Bottom, Self::Top, Self::Left, Self::Right];

    /// Name used on the command line, also used to salt the egui panel id.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Bottom => "bottom",
            Self::Top => "top",
            Self::Left => "left",
            Self::Right => "right",
        }
    }

    /// Parses a [`Self::name`], ignoring case.
    pub(crate) fn from_name(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|side| side.name().eq_ignore_ascii_case(name))
    }

    /// Axis the panel grows along: `1` for top/bottom, `0` for left/right.
    pub(crate) fn axis(self) -> usize {
        match self {
            Self::Top | Self::Bottom => 1,
            Self::Left | Self::Right => 0,
        }
    }
}

/// Where the console panel is docked and how much room it takes.
///
/// `size` is measured along [`DockSide::axis`] and is written back by the panel
/// whenever the user drags its edge, so a `console size` command and a drag
/// never disagree about how thick the panel is.
#[derive(Resource, Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub(crate) struct ConsoleLayout {
    /// Whether the panel is shown.
    pub(crate) visible: bool,
    /// Edge of the window the panel is docked to.
    pub(crate) dock: DockSide,
    /// Thickness of the panel along [`DockSide::axis`], in egui points.
    pub(crate) size: f32,
}

impl Default for ConsoleLayout {
    /// A visible panel docked to the bottom edge.
    fn default() -> Self {
        Self {
            visible: true,
            dock: DockSide::default(),
            size: CONSOLE_DEFAULT_SIZE,
        }
    }
}

/// Edge of the window the tool bar is docked to.
///
/// Only the two vertical edges exist: the bar is a column of tab icons with a
/// content pane beside it, so a top or bottom dock would have nothing to lay out
/// along.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum SidebarSide {
    /// Along the left edge.
    Left,
    /// Along the right edge, the default.
    #[default]
    Right,
}

impl SidebarSide {
    /// Every side, in the order `help` lists them.
    pub(crate) const ALL: [Self; 2] = [Self::Left, Self::Right];

    /// The accepted sides, as an `invalid value` error lists them.
    ///
    /// `CommandError::InvalidValue` holds a `&'static str`, so the list is a
    /// constant; a unit test rebuilds it from [`Self::ALL`] so it cannot drift.
    pub(crate) const EXPECTED_NAMES: &str = "left or right";

    /// Name used on the command line, also used to salt the egui panel id.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Left => "left",
            Self::Right => "right",
        }
    }

    /// Parses a [`Self::name`], ignoring case.
    pub(crate) fn from_name(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|side| side.name().eq_ignore_ascii_case(name))
    }
}

/// One tab of the docked tool bar.
///
/// The order of [`Self::ALL`] is the order the icons are stacked in, top to
/// bottom, and the order the `sidebar` reference lists them. Each tab is drawn
/// as an icon only; its translated label is the tooltip and [`Self::name`] is the
/// command token, so the tab stays typeable.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum SidebarTab {
    /// Nodes and members of the frame.
    #[default]
    Geometry,
    /// Move, rotate and copy geometry.
    Transform,
    /// Materials assigned to the members.
    Materials,
    /// Cross-sections of the members.
    Sections,
    /// Joints between members.
    Joints,
    /// Supports and restraints.
    Supports,
    /// Loads and load cases.
    Loads,
}

impl SidebarTab {
    /// Every tab, in the order the icons are stacked.
    pub(crate) const ALL: [Self; 7] = [
        Self::Geometry,
        Self::Transform,
        Self::Materials,
        Self::Sections,
        Self::Joints,
        Self::Supports,
        Self::Loads,
    ];

    /// The accepted tabs, as an `invalid value` error lists them.
    ///
    /// `CommandError::InvalidValue` holds a `&'static str`, so the list is a
    /// constant; a unit test rebuilds it from [`Self::ALL`] so it cannot drift.
    pub(crate) const EXPECTED_NAMES: &str =
        "geometry, transform, materials, sections, joints, supports or loads";

    /// Name used on the command line and stored in `settings.toml`.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Geometry => "geometry",
            Self::Transform => "transform",
            Self::Materials => "materials",
            Self::Sections => "sections",
            Self::Joints => "joints",
            Self::Supports => "supports",
            Self::Loads => "loads",
        }
    }

    /// Parses a [`Self::name`], ignoring case.
    pub(crate) fn from_name(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|tab| tab.name().eq_ignore_ascii_case(name))
    }
}

/// Smallest width the tool bar can be dragged to, in egui points.
///
/// Wide enough for the icon strip plus a readable content pane.
pub(crate) const SIDEBAR_WIDTH_MIN: f32 = 160.0;

/// Largest width the tool bar can be dragged to, in egui points.
pub(crate) const SIDEBAR_WIDTH_MAX: f32 = 640.0;

/// Width a freshly shown tool bar starts with, in egui points.
pub(crate) const SIDEBAR_WIDTH_DEFAULT: f32 = 280.0;

/// Largest fraction of the viewport the tool bar may take along its axis.
pub(crate) const SIDEBAR_MAX_FRACTION: f32 = 0.6;

/// Where the tool bar is docked, which tab it shows and how wide it is.
///
/// `width` covers the whole bar - the icon strip plus the content pane - and is
/// written back by the panel whenever the user drags its edge, so a
/// `sidebar width` command and a drag never disagree about how thick the bar is.
#[derive(Resource, Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub(crate) struct SidebarLayout {
    /// Whether the bar is shown.
    pub(crate) visible: bool,
    /// Edge of the window the bar is docked to.
    pub(crate) side: SidebarSide,
    /// Tab whose icon is highlighted and whose pane is shown.
    pub(crate) tab: SidebarTab,
    /// Width of the whole bar, in egui points, kept inside
    /// [`SIDEBAR_WIDTH_MIN`]..=[`SIDEBAR_WIDTH_MAX`].
    pub(crate) width: f32,
}

impl SidebarLayout {
    /// The width floored and capped into the allowed range.
    ///
    /// A hand-edited `settings.toml` can hold any number (even a TOML `nan`), so
    /// the value is clamped whenever it is read, set or applied.
    pub(crate) fn clamped(self) -> Self {
        Self {
            width: clamp_sidebar_width(self.width),
            ..self
        }
    }

    /// Width of the whole bar, in egui points, inside the allowed range.
    pub(crate) fn width(self) -> f32 {
        self.clamped().width
    }
}

impl Default for SidebarLayout {
    /// A visible bar docked to the right edge, showing the geometry tab.
    fn default() -> Self {
        Self {
            visible: true,
            side: SidebarSide::default(),
            tab: SidebarTab::default(),
            width: SIDEBAR_WIDTH_DEFAULT,
        }
    }
}

/// `width` floored and capped into
/// [`SIDEBAR_WIDTH_MIN`]..=[`SIDEBAR_WIDTH_MAX`].
///
/// A non-finite value (a TOML `nan`, a mis-parsed command argument) falls back to
/// [`SIDEBAR_WIDTH_DEFAULT`] instead of poisoning the whole setting.
pub(crate) fn clamp_sidebar_width(width: f32) -> f32 {
    if width.is_finite() {
        width.clamp(SIDEBAR_WIDTH_MIN, SIDEBAR_WIDTH_MAX)
    } else {
        SIDEBAR_WIDTH_DEFAULT
    }
}

/// Smallest width the properties panel can be dragged to, in egui points.
///
/// Wide enough for the id, the two ends, the group and the angle (or the coordinates), and the
/// delete button of one row.
pub(crate) const PROPERTIES_WIDTH_MIN: f32 = 200.0;

/// Largest width the properties panel can be dragged to, in egui points.
pub(crate) const PROPERTIES_WIDTH_MAX: f32 = 720.0;

/// Width a freshly shown properties panel starts with, in egui points.
pub(crate) const PROPERTIES_WIDTH_DEFAULT: f32 = 320.0;

/// Largest fraction of the free view the properties panel may take along its axis.
pub(crate) const PROPERTIES_MAX_FRACTION: f32 = 0.7;

/// Which sheet the properties panel shows.
///
/// The node table, the beam table and the group table are the three tabs of one pane, so
/// *which* list is open is one piece of view state - the twin of the tool sidedock's tab.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum PropertiesTab {
    /// The node table.
    #[default]
    Nodes,
    /// The beam table.
    Beams,
    /// The group table: the named, coloured buckets the members are painted with.
    Groups,
    /// The section table: the profiles the groups' members are made of.
    Sections,
    /// The material table: the materials the groups' members are made of.
    Materials,
}

impl PropertiesTab {
    /// Every tab, in the order the panel's tab strip shows them.
    pub(crate) const ALL: [Self; 5] = [
        Self::Nodes,
        Self::Beams,
        Self::Groups,
        Self::Sections,
        Self::Materials,
    ];

    /// The name this tab has on the command line, e.g. `nodes`.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Nodes => "nodes",
            Self::Beams => "beams",
            Self::Groups => "groups",
            Self::Sections => "sections",
            Self::Materials => "materials",
        }
    }

    /// The tab a command-line name stands for.
    pub(crate) fn from_name(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|tab| tab.name() == text)
    }

    /// The names the `tab` sub-command accepts, for the `invalid value` error.
    pub(crate) const EXPECTED_NAMES: &'static str =
        "`nodes`, `beams`, `groups`, `sections` or `materials`";
}

/// Whether the properties panel is shown, which sheet it lists and how wide it is.
///
/// **View state**, like [`ConsoleLayout`], [`SidebarLayout`] and the tool sidedock's tab,
/// so it *is* a user setting (persisted as the `[properties]` table): where a panel sits
/// is how the user works, not part of the model. The three sheets have **no switch of
/// their own** - the panel is the only thing that is shown or hidden, and the tab strip
/// picks which list it holds.
#[derive(Resource, Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub(crate) struct PropertiesLayout {
    /// Whether the panel is shown.
    pub(crate) visible: bool,
    /// The sheet its tab strip shows.
    pub(crate) tab: PropertiesTab,
    /// Width of the panel, in egui points, kept inside
    /// [`PROPERTIES_WIDTH_MIN`]..=[`PROPERTIES_WIDTH_MAX`].
    pub(crate) width: f32,
}

impl PropertiesLayout {
    /// The layout with its width floored and capped into the allowed range.
    pub(crate) fn clamped(self) -> Self {
        Self {
            width: clamp_properties_width(self.width),
            ..self
        }
    }

    /// Width of the panel, in egui points, inside the allowed range.
    pub(crate) fn width(self) -> f32 {
        self.clamped().width
    }
}

impl Default for PropertiesLayout {
    /// Shown, on the `Nodes` tab: the panel lists the model the user is building, in the
    /// room the tool sidedock takes (stacked under it).
    fn default() -> Self {
        Self {
            visible: true,
            tab: PropertiesTab::default(),
            width: PROPERTIES_WIDTH_DEFAULT,
        }
    }
}

/// `width` floored and capped into
/// [`PROPERTIES_WIDTH_MIN`]..=[`PROPERTIES_WIDTH_MAX`].
///
/// Like [`clamp_sidebar_width`], a non-finite value falls back to the default instead of
/// poisoning the setting.
pub(crate) fn clamp_properties_width(width: f32) -> f32 {
    if width.is_finite() {
        width.clamp(PROPERTIES_WIDTH_MIN, PROPERTIES_WIDTH_MAX)
    } else {
        PROPERTIES_WIDTH_DEFAULT
    }
}

/// One pane of the tiled workspace.
///
/// The tiled area between the menu strip and the status strip is a tree of
/// [`TilesFile`] nodes; every leaf is one of these panes. A pane is unique in
/// the workspace: the tile tree holds exactly one of each, so the commands that
/// show, hide, dock or resize one always find it by this kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum PaneKind {
    /// The 3D view.
    Viewport,
    /// The command-line console.
    Console,
    /// The docked tool sidedock (icon strip and content pane).
    ToolSidedock,
    /// The properties panel: the node table, the beam table and the group table, as its tabs.
    Properties,
    /// The custom-section editor: the 2D Y–Z canvas drawn beside the 3D view.
    SectionEditor,
}

/// One node of the saved tile tree.
///
/// Children are indices into [`TilesFile::nodes`] rather than nested tables, so
/// the file stays a flat, readable list of TOML tables and a malformed entry can
/// be rejected without walking a recursive document. The node list is written in
/// pre-order (a parent before its children), which is also the order the tree is
/// rebuilt in.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub(crate) enum TileNode {
    /// A leaf: one of the workspace panes.
    Pane {
        /// Which pane this leaf is.
        pane: PaneKind,
        /// Whether the pane is shown (a hidden pane keeps its place in the tree).
        visible: bool,
    },
    /// A tab group: one child is open at a time.
    Tabs {
        /// The tabs, in order.
        children: Vec<usize>,
        /// Index of the open child, if any.
        active: Option<usize>,
    },
    /// A left-to-right split.
    Horizontal {
        /// The split children, left to right.
        children: Vec<usize>,
        /// Relative width of each child, in the same order.
        shares: Vec<f32>,
    },
    /// A top-down split.
    Vertical {
        /// The split children, top to bottom.
        children: Vec<usize>,
        /// Relative height of each child, in the same order.
        shares: Vec<f32>,
    },
}

/// The persisted arrangement of the tiled workspace.
///
/// This is **view** state, like the panel layouts: where a pane sits and how large
/// it is says how the user works, not what the model is. An empty file means "no
/// arrangement has been saved yet", and the workspace is built from the panel
/// layouts (`[console]`, `[sidebar]`, `[node-table]`, `[beam-table]`) instead, so
/// a settings file written before the tile tree existed still opens where its
/// panels were left.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub(crate) struct TilesFile {
    /// Every node of the tree, a parent before its children.
    pub(crate) nodes: Vec<TileNode>,
    /// Index of the root node.
    pub(crate) root: Option<usize>,
}

impl TilesFile {
    /// Whether no arrangement has been saved yet.
    pub(crate) fn is_empty(&self) -> bool {
        self.root.is_none() || self.nodes.is_empty()
    }

    /// The node index and visibility of `pane`, if the tree holds it.
    #[cfg(test)]
    pub(crate) fn pane(&self, pane: PaneKind) -> Option<(usize, bool)> {
        self.nodes
            .iter()
            .enumerate()
            .find_map(|(index, node)| match node {
                TileNode::Pane {
                    pane: kind,
                    visible,
                } if *kind == pane => Some((index, *visible)),
                _ => None,
            })
    }
}

/// Smallest font size the user can choose for either text size, in egui points.
pub(crate) const FONT_SIZE_MIN: f32 = 8.0;

/// Largest font size the user can choose for either text size, in egui points.
pub(crate) const FONT_SIZE_MAX: f32 = 32.0;

/// Font size both text sizes start with, in egui points.
///
/// This is egui's own body text size, so the interface looks unchanged until one
/// of the two settings is edited.
pub(crate) const FONT_SIZE_DEFAULT: f32 = 13.0;

/// Size of the text in menus and dialogs, and of the command-line console.
///
/// The two sizes are independent - tuning the console never moves the menus and
/// vice versa - but they share the same limits ([`FONT_SIZE_MIN`]..=
/// [`FONT_SIZE_MAX`]) and the same default. The egui text styles, the app bar
/// height and the command reference are derived from [`Self::menu`]; the console
/// log and prompt are drawn at [`Self::console`]. The contextual menu has its own
/// size in [`MenuSettings::font_size`], because a menu is the only surface it sizes.
#[derive(Resource, Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub(crate) struct FontSettings {
    /// Size of the menu, dialog and label text, in egui points, kept inside
    /// [`FONT_SIZE_MIN`]..=[`FONT_SIZE_MAX`].
    pub(crate) menu: f32,
    /// Size of the command-line console text, in egui points, kept inside
    /// [`FONT_SIZE_MIN`]..=[`FONT_SIZE_MAX`].
    pub(crate) console: f32,
}

impl FontSettings {
    /// Every size floored and capped into the allowed range.
    ///
    /// A hand-edited `settings.toml` can hold any number (even a TOML `nan`), so
    /// the values are clamped whenever they are read, set or applied: the UI can
    /// never be scaled into something unusable. The fields are clamped
    /// independently, so one bad value does not reset the others.
    pub(crate) fn clamped(self) -> Self {
        Self {
            menu: clamp_font_size(self.menu),
            console: clamp_font_size(self.console),
        }
    }

    /// Menu, dialog and label text size, in egui points, inside the allowed range.
    pub(crate) fn menu(self) -> f32 {
        self.clamped().menu
    }

    /// Command-line console text size, in egui points, inside the allowed range.
    pub(crate) fn console(self) -> f32 {
        self.clamped().console
    }

    /// Factor that turns egui's default text sizes into the chosen menu size.
    pub(crate) fn menu_scale(self) -> f32 {
        self.menu() / FONT_SIZE_DEFAULT
    }
}

impl Default for FontSettings {
    /// egui's body size for both sizes: the interface is unchanged until the user
    /// edits one of them.
    fn default() -> Self {
        Self {
            menu: FONT_SIZE_DEFAULT,
            console: FONT_SIZE_DEFAULT,
        }
    }
}

/// `size` floored and capped into [`FONT_SIZE_MIN`]..=[`FONT_SIZE_MAX`].
///
/// A non-finite value (a TOML `nan`, a mis-parsed command argument) falls back to
/// [`FONT_SIZE_DEFAULT`] instead of poisoning the whole setting.
pub(crate) fn clamp_font_size(size: f32) -> f32 {
    if size.is_finite() {
        size.clamp(FONT_SIZE_MIN, FONT_SIZE_MAX)
    } else {
        FONT_SIZE_DEFAULT
    }
}

/// Background contextual menus start with: a dark neutral, one shade above the
/// console, at the `0.85` alpha a contextual menu has always been drawn with.
const DEFAULT_MENU_BACKGROUND: Color32 =
    Color32::from_rgba_unmultiplied_const(0x1B, 0x1B, 0x1F, 217);

/// Alpha a contextual menu background was drawn with while the transparency was a
/// setting of its own: the value a legacy `[menu] opacity` key is read against.
const MENU_OPACITY_DEFAULT: f32 = 0.85;

/// Text colour contextual menus start with: a near-white that reads on the default
/// background.
const DEFAULT_MENU_TEXT: Color32 = Color32::from_gray(235);

/// How a contextual menu is painted.
///
/// The background colour carries its own alpha factor, so the transparency of the
/// menu is part of the colour the picker edits. The text colour and size belong to
/// the menu - not to [`FontSettings`] - because a menu is the only surface they affect.
#[derive(Resource, Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) struct MenuSettings {
    /// Background colour of a contextual menu, alpha included.
    #[serde(with = "hex_color")]
    pub(crate) background: Color32,
    /// Colour of the menu items.
    #[serde(with = "hex_color")]
    pub(crate) text: Color32,
    /// Size of the menu text, in egui points, kept inside
    /// [`FONT_SIZE_MIN`]..=[`FONT_SIZE_MAX`].
    pub(crate) font_size: f32,
}

/// The keys of a `[menu]` table, with the legacy `opacity` key the transparency used to be
/// stored in.
#[derive(Deserialize)]
#[serde(default, rename_all = "kebab-case")]
struct MenuSettingsFile {
    /// Background colour as written; `None` while the key is missing.
    background: Option<String>,
    /// Transparency a file written before the alpha factor moved into the colour carries.
    opacity: Option<f32>,
    /// Text colour as written; `None` while the key is missing.
    text: Option<String>,
    /// Text size; the struct default already holds [`FONT_SIZE_DEFAULT`].
    font_size: f32,
}

impl Default for MenuSettingsFile {
    /// Every missing key falls back to the default of the setting it names.
    fn default() -> Self {
        Self {
            background: None,
            opacity: None,
            text: None,
            font_size: FONT_SIZE_DEFAULT,
        }
    }
}

impl<'de> Deserialize<'de> for MenuSettings {
    /// Reads a `[menu]` table, folding a legacy `opacity` key into the background colour.
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let file = MenuSettingsFile::deserialize(deserializer)?;
        let defaults = MenuSettings::default();
        let mut background = match file.background {
            Some(text) => parse_hex_field(&text)?,
            None => defaults.background,
        };
        if let Some(opacity) = file.opacity {
            background = legacy_alpha(background, opacity, MENU_OPACITY_DEFAULT);
        }
        let text = match file.text {
            Some(text) => parse_hex_field(&text)?,
            None => defaults.text,
        };
        Ok(Self {
            background,
            text,
            font_size: file.font_size,
        }
        .clamped())
    }
}

impl MenuSettings {
    /// Every value pulled back into its allowed range.
    ///
    /// A hand-edited `settings.toml` can hold any number (even a TOML `nan`), so the text
    /// size is clamped whenever it is read, set or applied.
    pub(crate) fn clamped(self) -> Self {
        Self {
            background: self.background,
            text: self.text,
            font_size: clamp_font_size(self.font_size),
        }
    }

    /// Size of the menu text, in egui points, inside the allowed range.
    pub(crate) fn font_size(self) -> f32 {
        self.clamped().font_size
    }
}

impl Default for MenuSettings {
    /// A dark, slightly transparent menu with near-white text.
    fn default() -> Self {
        Self {
            background: DEFAULT_MENU_BACKGROUND,
            text: DEFAULT_MENU_TEXT,
            font_size: FONT_SIZE_DEFAULT,
        }
    }
}

/// Mouse chords that orbit, pan and zoom the 3D view.
///
/// The styles differ only in which buttons and modifier keys they use; the wheel
/// zooms in all of them. The mapping itself lives in
/// `viewport::orbit::drag_gesture` - one function, so the camera and the table the
/// `View control` tab prints can never describe different bindings.
#[derive(Resource, Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum NavigationStyle {
    /// Blender: middle drag orbits, `Shift` + middle drag pans, wheel zooms.
    /// This is the default.
    #[default]
    Blender,
    /// AutoCAD: middle drag pans, `Shift` + middle drag orbits, wheel zooms.
    ///
    /// Renamed explicitly because `kebab-case` would spell it `auto-cad`, which
    /// is not the [`Self::name`] the command line and `settings.toml` use.
    #[serde(rename = "autocad")]
    AutoCad,
    /// Maya: `Alt` + left drag orbits, `Alt` + middle drag pans, wheel zooms.
    Maya,
    /// rFEA's own bindings: `Ctrl` + middle drag orbits, middle
    /// drag pans, wheel zooms.
    Viewer,
}

impl NavigationStyle {
    /// Every style, in the order the `View control` tab lists them.
    pub(crate) const ALL: [Self; 4] = [Self::Blender, Self::AutoCad, Self::Maya, Self::Viewer];

    /// The accepted styles, as an `invalid value` error lists them.
    ///
    /// `CommandError::InvalidValue` holds a `&'static str`, so the list is a
    /// constant; a unit test rebuilds it from [`Self::ALL`] so it cannot drift.
    pub(crate) const EXPECTED_NAMES: &str = "blender, autocad, maya or viewer";

    /// Name used on the command line, e.g. `maya`.
    ///
    /// The variants are single words, so this is also what `settings.toml` stores.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Blender => "blender",
            Self::AutoCad => "autocad",
            Self::Maya => "maya",
            Self::Viewer => "viewer",
        }
    }

    /// Parses a [`Self::name`], ignoring case.
    pub(crate) fn from_name(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|style| style.name().eq_ignore_ascii_case(name))
    }
}

/// Corner of the 3D view the orientation gizmo is drawn in.
///
/// The gizmo floats over the viewport, so the corner names the corner of the
/// *free* 3D area - the app bar and a docked console are already excluded.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum GizmoCorner {
    /// Top right, the default: away from the menu bar's menus and the console.
    #[default]
    TopRight,
    /// Top left.
    TopLeft,
    /// Bottom right.
    BottomRight,
    /// Bottom left.
    BottomLeft,
}

impl GizmoCorner {
    /// Every corner, in the order the `Gizmo` tab lists them.
    pub(crate) const ALL: [Self; 4] = [
        Self::TopRight,
        Self::TopLeft,
        Self::BottomRight,
        Self::BottomLeft,
    ];

    /// The accepted corners, as an `invalid value` error lists them.
    ///
    /// `CommandError::InvalidValue` holds a `&'static str`, so the list is a
    /// constant; a unit test rebuilds it from [`Self::ALL`] so it cannot drift.
    pub(crate) const EXPECTED_NAMES: &str = "top-right, top-left, bottom-right or bottom-left";

    /// Name used on the command line, e.g. `bottom-left`.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::TopRight => "top-right",
            Self::TopLeft => "top-left",
            Self::BottomRight => "bottom-right",
            Self::BottomLeft => "bottom-left",
        }
    }

    /// Parses a [`Self::name`], ignoring case.
    pub(crate) fn from_name(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|corner| corner.name().eq_ignore_ascii_case(name))
    }

    /// Whether this corner sits on the left edge of the view.
    pub(crate) fn is_left(self) -> bool {
        matches!(self, Self::TopLeft | Self::BottomLeft)
    }

    /// Whether this corner sits on the top edge of the view.
    pub(crate) fn is_top(self) -> bool {
        matches!(self, Self::TopLeft | Self::TopRight)
    }
}

/// Smallest disc diameter the orientation gizmo may be set to, in egui points.
pub(crate) const GIZMO_SIZE_MIN: f32 = 48.0;

/// Largest disc diameter the orientation gizmo may be set to, in egui points.
pub(crate) const GIZMO_SIZE_MAX: f32 = 240.0;

/// Disc diameter the orientation gizmo starts with, in egui points.
pub(crate) const GIZMO_SIZE_DEFAULT: f32 = 96.0;

/// Where the orientation gizmo sits and how big it is.
///
/// `size` is the diameter of the gizmo disc, so a `gizmo size 96` command and the
/// slider in the `Gizmo` tab mean the same thing: how much room the gizmo takes
/// in its corner.
#[derive(Resource, Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct GizmoSettings {
    /// Corner of the 3D view the gizmo is drawn in.
    pub(crate) corner: GizmoCorner,
    /// Diameter of the gizmo, in egui points, kept inside
    /// [`GIZMO_SIZE_MIN`]..=[`GIZMO_SIZE_MAX`].
    pub(crate) size: f32,
}

impl GizmoSettings {
    /// The size floored and capped into the allowed range.
    ///
    /// A hand-edited `settings.toml` can hold any number (even a TOML `nan`), so
    /// the value is clamped whenever it is read, set or applied.
    pub(crate) fn clamped(self) -> Self {
        Self {
            corner: self.corner,
            size: clamp_gizmo_size(self.size),
        }
    }

    /// Diameter of the gizmo, in egui points, inside the allowed range.
    pub(crate) fn size(self) -> f32 {
        self.clamped().size
    }
}

impl Default for GizmoSettings {
    /// The design default: a 96-point gizmo in the top-right corner.
    fn default() -> Self {
        Self {
            corner: GizmoCorner::default(),
            size: GIZMO_SIZE_DEFAULT,
        }
    }
}

/// `size` floored and capped into [`GIZMO_SIZE_MIN`]..=[`GIZMO_SIZE_MAX`].
///
/// A non-finite value (a TOML `nan`, a mis-parsed command argument) falls back to
/// [`GIZMO_SIZE_DEFAULT`] instead of poisoning the whole setting.
pub(crate) fn clamp_gizmo_size(size: f32) -> f32 {
    if size.is_finite() {
        size.clamp(GIZMO_SIZE_MIN, GIZMO_SIZE_MAX)
    } else {
        GIZMO_SIZE_DEFAULT
    }
}

/// Smallest diameter a node marker may be drawn with, in centimetres.
pub(crate) const NODE_SIZE_MIN: f32 = 0.0;

/// Largest diameter a node marker may be drawn with, in centimetres.
pub(crate) const NODE_SIZE_MAX: f32 = 10.0;

/// Diameter a node marker starts with, in centimetres.
///
/// A small brand: `2.5` cm reads as a point on the model at the default camera
/// distance; `0` collapses the markers to nothing, which is how the user hides them.
pub(crate) const NODE_SIZE_DEFAULT: f32 = 2.5;

/// Colour every node marker is drawn with.
///
/// A soft red: it reads against the grey ground grid and the default background gradient
/// without competing with the red `X` / green `Y` axis lines.
pub(crate) const NODE_COLOR_DEFAULT: Color32 = Color32::from_rgb(0xE1, 0x55, 0x55);

/// Smallest extra diameter a highlight ring may be drawn with, in points.
pub(crate) const HIGHLIGHT_DIAMETER_MIN: f32 = 0.0;

/// Largest extra diameter a highlight ring may be drawn with, in points.
pub(crate) const HIGHLIGHT_DIAMETER_MAX: f32 = 40.0;

/// Extra diameter the ring around a hovered node starts with, in points.
///
/// The band drawn is half of it (`2` points), so the ring reads as an outline of the
/// marker instead of a second disc around it.
pub(crate) const HOVER_DIAMETER_DEFAULT: f32 = 4.0;

/// Colour the ring around a hovered node starts with.
///
/// A warm sand gold (RGB 250/200/130): it stands out against the red marker and still
/// reads as a highlight of it, not as another node.
pub(crate) const HOVER_COLOR_DEFAULT: Color32 = Color32::from_rgb(0xFA, 0xC8, 0x82);

/// Extra diameter the ring around a selected node starts with, in points.
///
/// Two points more than the hover ring: the selection band is a `3` point outline.
pub(crate) const SELECTION_DIAMETER_DEFAULT: f32 = 6.0;

/// Colour the ring around a selected node - and the id beside it - starts with.
///
/// A near-white: the selection ring is told apart from the sand-gold hover ring by its
/// colour as well as by its wider band and its id.
pub(crate) const SELECTION_COLOR_DEFAULT: Color32 = Color32::from_rgb(0xFA, 0xFA, 0xFA);

/// Colour the ghost marker the node tool previews starts with: the marker red at the quarter
/// alpha a ghost has always been drawn with.
pub(crate) const NODE_GHOST_COLOR_DEFAULT: Color32 =
    Color32::from_rgba_unmultiplied_const(0xE1, 0x55, 0x55, 64);

/// Colour the ghost of a member being drawn starts with: the near-white of the default group
/// at the quarter alpha a ghost has always been drawn with.
pub(crate) const BEAM_GHOST_COLOR_DEFAULT: Color32 =
    Color32::from_rgba_unmultiplied_const(0xFA, 0xFA, 0xFA, 64);

/// Alpha the two ghosts were drawn with while the transparency was a setting of its own: the
/// value a legacy `ghost_opacity` key is read against.
const GHOST_OPACITY_DEFAULT: f32 = 0.25;

/// How the node markers and their highlight rings are drawn.
///
/// `size` is the **diameter** of the sphere a node is drawn as, in centimetres - the
/// unit the node table shows its coordinates in, so the two read together - and `color`
/// is the one colour **every** marker is painted with, alpha included. Both are display
/// preferences, not project state: the model carries neither, so `nodes size 4` /
/// `nodes color #00FF00` and the fields of the `Nodes` frame mean the same thing, and they
/// are stored per user in the `[nodes]` table of the settings file.
///
/// The two highlight rings are preferences for the same reason: `hover_diameter` and
/// `selection_diameter` are how much **larger than the marker** the ring is drawn, in
/// points of screen, and their colours are the band - and, for the selection, the id
/// beside it. The ring is a filled band **around** the marker, so the node stays visible:
/// its inner edge is the marker's own on-screen edge, its outer edge half the extra
/// diameter beyond it; `0` leaves no band at all.
///
/// `ghost_color` is the colour - alpha included - of the **ghost marker** the node tool
/// previews on the point the next click would use: the ghost takes the marker's size, and is
/// drawn in its own translucent colour so it reads apart from a node that exists.
#[derive(Resource, Debug, Clone, Copy, PartialEq, Serialize)]
pub(crate) struct NodeDisplay {
    /// Diameter of a node marker, in centimetres, kept inside
    /// [`NODE_SIZE_MIN`]..=[`NODE_SIZE_MAX`].
    pub(crate) size: f32,
    /// Colour every node marker is painted with, alpha included.
    #[serde(with = "hex_color")]
    pub(crate) color: Color32,
    /// Extra diameter of the hover ring, in points, kept inside
    /// [`HIGHLIGHT_DIAMETER_MIN`]..=[`HIGHLIGHT_DIAMETER_MAX`].
    pub(crate) hover_diameter: f32,
    /// Colour of the hover ring, alpha included.
    #[serde(with = "hex_color")]
    pub(crate) hover_color: Color32,
    /// Extra diameter of the selection ring, in points, kept inside
    /// [`HIGHLIGHT_DIAMETER_MIN`]..=[`HIGHLIGHT_DIAMETER_MAX`].
    pub(crate) selection_diameter: f32,
    /// Colour of the selection ring and of the id beside a selected node, alpha included.
    #[serde(with = "hex_color")]
    pub(crate) selection_color: Color32,
    /// Colour of the ghost marker the node tool previews, alpha included.
    #[serde(with = "hex_color")]
    pub(crate) ghost_color: Color32,
}

/// The keys of a `[nodes]` table, with the legacy `ghost_opacity` key the ghost's transparency
/// used to be stored in.
#[derive(Deserialize)]
#[serde(default)]
struct NodeDisplayFile {
    /// Marker diameter; the struct default already holds [`NODE_SIZE_DEFAULT`].
    size: f32,
    /// Marker colour as written; `None` while the key is missing.
    color: Option<String>,
    /// Hover-ring extra diameter; the struct default already holds its default.
    hover_diameter: f32,
    /// Hover-ring colour as written; `None` while the key is missing.
    hover_color: Option<String>,
    /// Selection-ring extra diameter; the struct default already holds its default.
    selection_diameter: f32,
    /// Selection-ring colour as written; `None` while the key is missing.
    selection_color: Option<String>,
    /// Ghost colour as written; `None` while the key is missing.
    ghost_color: Option<String>,
    /// Transparency a file written before the ghost had a colour of its own carries.
    ghost_opacity: Option<f32>,
}

impl Default for NodeDisplayFile {
    /// Every missing key falls back to the default of the setting it names.
    fn default() -> Self {
        let defaults = NodeDisplay::default();
        Self {
            size: defaults.size,
            color: None,
            hover_diameter: defaults.hover_diameter,
            hover_color: None,
            selection_diameter: defaults.selection_diameter,
            selection_color: None,
            ghost_color: None,
            ghost_opacity: None,
        }
    }
}

impl<'de> Deserialize<'de> for NodeDisplay {
    /// Reads a `[nodes]` table, turning a legacy `ghost_opacity` into the alpha of a ghost
    /// marker that takes the marker's colour, the way the ghost used to be drawn.
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let file = NodeDisplayFile::deserialize(deserializer)?;
        let defaults = NodeDisplay::default();
        let color = match file.color {
            Some(text) => parse_hex_field(&text)?,
            None => defaults.color,
        };
        let ghost_color = match (file.ghost_color, file.ghost_opacity) {
            (Some(text), _) => parse_hex_field(&text)?,
            (None, Some(opacity)) => legacy_alpha(color, opacity, GHOST_OPACITY_DEFAULT),
            (None, None) => defaults.ghost_color,
        };
        Ok(Self {
            size: file.size,
            color,
            hover_diameter: file.hover_diameter,
            hover_color: match file.hover_color {
                Some(text) => parse_hex_field(&text)?,
                None => defaults.hover_color,
            },
            selection_diameter: file.selection_diameter,
            selection_color: match file.selection_color {
                Some(text) => parse_hex_field(&text)?,
                None => defaults.selection_color,
            },
            ghost_color,
        }
        .clamped())
    }
}

impl NodeDisplay {
    /// Every value floored and capped into its allowed range, the colours unchanged.
    ///
    /// A hand-edited `settings.toml` can hold any number (even a TOML `nan`), so each
    /// value is clamped whenever it is read, set or applied.
    pub(crate) fn clamped(self) -> Self {
        Self {
            size: clamp_node_size(self.size),
            color: self.color,
            hover_diameter: clamp_highlight_diameter(self.hover_diameter),
            hover_color: self.hover_color,
            selection_diameter: clamp_highlight_diameter(self.selection_diameter),
            selection_color: self.selection_color,
            ghost_color: self.ghost_color,
        }
    }

    /// Diameter of a node marker, in centimetres, inside the allowed range.
    pub(crate) fn size(self) -> f32 {
        self.clamped().size
    }

    /// Colour every node marker is painted with.
    pub(crate) fn color(self) -> Color32 {
        self.color
    }

    /// Extra diameter of the hover ring, in points, inside the allowed range.
    pub(crate) fn hover_diameter(self) -> f32 {
        self.clamped().hover_diameter
    }

    /// Colour of the ring around a hovered node.
    pub(crate) fn hover_color(self) -> Color32 {
        self.hover_color
    }

    /// Extra diameter of the selection ring, in points, inside the allowed range.
    pub(crate) fn selection_diameter(self) -> f32 {
        self.clamped().selection_diameter
    }

    /// Colour of the ring around a selected node, and of the id beside it.
    pub(crate) fn selection_color(self) -> Color32 {
        self.selection_color
    }

    /// Colour of the ghost marker the node tool previews, alpha included.
    pub(crate) fn ghost_color(self) -> Color32 {
        self.ghost_color
    }

    /// Radius of the sphere a node is drawn as, in world units (metres).
    ///
    /// A model unit is a metre, so the centimetre diameter is converted and halved:
    /// the marker is scaled from a unit sphere instead of rebuilding its mesh.
    pub(crate) fn radius(self) -> f32 {
        self.size() * 0.005
    }
}

impl Default for NodeDisplay {
    /// The design default: a small marker the user can see at the default camera distance,
    /// in a soft red, and two rings that read at a glance - a sand-gold hover band a little
    /// wider than the marker, and a wider near-white selection band a step further out. The
    /// ghost marker of the node tool is the same marker at a little under half opacity.
    fn default() -> Self {
        Self {
            size: NODE_SIZE_DEFAULT,
            color: NODE_COLOR_DEFAULT,
            hover_diameter: HOVER_DIAMETER_DEFAULT,
            hover_color: HOVER_COLOR_DEFAULT,
            selection_diameter: SELECTION_DIAMETER_DEFAULT,
            selection_color: SELECTION_COLOR_DEFAULT,
            ghost_color: NODE_GHOST_COLOR_DEFAULT,
        }
    }
}

/// `diameter` floored and capped into
/// [`HIGHLIGHT_DIAMETER_MIN`]..=[`HIGHLIGHT_DIAMETER_MAX`].
///
/// A non-finite value (a TOML `nan`, a mis-parsed command argument) falls back to
/// [`HIGHLIGHT_DIAMETER_MIN`] - no ring band - instead of poisoning the whole setting.
/// Unlike a size, no ring has a "more sensible" width than another, so the fallback is the
/// same for both of them.
pub(crate) fn clamp_highlight_diameter(diameter: f32) -> f32 {
    if diameter.is_finite() {
        diameter.clamp(HIGHLIGHT_DIAMETER_MIN, HIGHLIGHT_DIAMETER_MAX)
    } else {
        HIGHLIGHT_DIAMETER_MIN
    }
}

/// `size` floored and capped into [`NODE_SIZE_MIN`]..=[`NODE_SIZE_MAX`].
///
/// A non-finite value (a TOML `nan`, a mis-parsed command argument) falls back to
/// [`NODE_SIZE_DEFAULT`] instead of poisoning the whole setting.
pub(crate) fn clamp_node_size(size: f32) -> f32 {
    if size.is_finite() {
        size.clamp(NODE_SIZE_MIN, NODE_SIZE_MAX)
    } else {
        NODE_SIZE_DEFAULT
    }
}

/// Alpha the fill of a selection window was drawn with while the transparency was a setting of
/// its own: the value a legacy `[selection-window] fill-opacity` key is read against.
///
/// A fifth: the fill tells the user which surface the rectangle covers without hiding the
/// geometry and the live highlights inside it, which is what the box is about.
const SELECTION_WINDOW_FILL_OPACITY_DEFAULT: f32 = 0.2;

/// Colour the selection window is outlined with while the pointer moves **left** of the point
/// the click landed on.
///
/// A light green: that direction is the **crossing** selection, which takes every object
/// with any part inside the box.
pub(crate) const SELECTION_WINDOW_CROSSING_COLOR_DEFAULT: Color32 =
    Color32::from_rgb(0x90, 0xEE, 0x90);

/// Colour the surface of a crossing selection window is filled with: its outline colour at a
/// fifth alpha.
pub(crate) const SELECTION_WINDOW_CROSSING_FILL_DEFAULT: Color32 =
    Color32::from_rgba_unmultiplied_const(0x90, 0xEE, 0x90, 51);

/// Colour the selection window is outlined with while the pointer moves **right** of the point
/// the click landed on.
///
/// A light blue: that direction is the **enclosing** selection, which takes only the
/// objects wholly inside the box.
pub(crate) const SELECTION_WINDOW_COLOR_DEFAULT: Color32 = Color32::from_rgb(0xAD, 0xD8, 0xE6);

/// Colour the surface of an enclosing selection window is filled with: its outline colour at a
/// fifth alpha.
pub(crate) const SELECTION_WINDOW_FILL_DEFAULT: Color32 =
    Color32::from_rgba_unmultiplied_const(0xAD, 0xD8, 0xE6, 51);

/// How the selection window - the rubber band a click on the empty view starts - is drawn.
///
/// Four colours, each with its own alpha factor: the **outline** and the **fill** the pointer
/// takes from the point the click landed on - `crossing_color` / `crossing_fill` while it moves
/// **left** (light green, every object with any part inside), `window_color` / `window_fill`
/// while it moves **right** (light blue, only the objects wholly inside). The free-form lasso a
/// press-and-drag draws is a crossing selection too, so it takes the crossing pair.
///
/// All four are display preferences, not project state: they are stored per user in the
/// `[selection-window]` table of the settings file, and `select window crossing color #00FF00`
/// means exactly what the same line on the console means.
#[derive(Resource, Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) struct SelectionWindowDisplay {
    /// Colour of the crossing window's outline - the pointer moving left - and of the lasso's.
    #[serde(with = "hex_color")]
    pub(crate) crossing_color: Color32,
    /// Colour the crossing window is filled with, alpha included.
    #[serde(with = "hex_color")]
    pub(crate) crossing_fill: Color32,
    /// Colour of the enclosing window's outline - the pointer moving right.
    #[serde(with = "hex_color")]
    pub(crate) window_color: Color32,
    /// Colour the enclosing window is filled with, alpha included.
    #[serde(with = "hex_color")]
    pub(crate) window_fill: Color32,
}

/// The keys of a `[selection-window]` table, with the legacy `fill-opacity` key the fill's
/// transparency used to be stored in.
#[derive(Deserialize)]
#[serde(default, rename_all = "kebab-case")]
struct SelectionWindowDisplayFile {
    /// Crossing outline colour as written; `None` while the key is missing.
    crossing_color: Option<String>,
    /// Crossing fill colour as written; `None` while the key is missing.
    crossing_fill: Option<String>,
    /// Enclosing outline colour as written; `None` while the key is missing.
    window_color: Option<String>,
    /// Enclosing fill colour as written; `None` while the key is missing.
    window_fill: Option<String>,
    /// Transparency a file written before the fill had a colour of its own carries.
    fill_opacity: Option<f32>,
}

impl Default for SelectionWindowDisplayFile {
    /// Every missing key falls back to the default of the setting it names.
    fn default() -> Self {
        Self {
            crossing_color: None,
            crossing_fill: None,
            window_color: None,
            window_fill: None,
            fill_opacity: None,
        }
    }
}

impl<'de> Deserialize<'de> for SelectionWindowDisplay {
    /// Reads a `[selection-window]` table, turning a legacy `fill-opacity` into the alpha of
    /// two fills that take their outline's colour, the way the fill used to be drawn.
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let file = SelectionWindowDisplayFile::deserialize(deserializer)?;
        let defaults = SelectionWindowDisplay::default();
        let crossing_color = match file.crossing_color {
            Some(text) => parse_hex_field(&text)?,
            None => defaults.crossing_color,
        };
        let window_color = match file.window_color {
            Some(text) => parse_hex_field(&text)?,
            None => defaults.window_color,
        };
        let crossing_fill = match (file.crossing_fill, file.fill_opacity) {
            (Some(text), _) => parse_hex_field(&text)?,
            (None, Some(opacity)) => legacy_alpha(
                crossing_color,
                opacity,
                SELECTION_WINDOW_FILL_OPACITY_DEFAULT,
            ),
            (None, None) => defaults.crossing_fill,
        };
        let window_fill = match (file.window_fill, file.fill_opacity) {
            (Some(text), _) => parse_hex_field(&text)?,
            (None, Some(opacity)) => {
                legacy_alpha(window_color, opacity, SELECTION_WINDOW_FILL_OPACITY_DEFAULT)
            }
            (None, None) => defaults.window_fill,
        };
        Ok(Self {
            crossing_color,
            crossing_fill,
            window_color,
            window_fill,
        })
    }
}

impl SelectionWindowDisplay {
    /// The display as it is: a colour is never clamped, so this is the value itself.
    pub(crate) fn clamped(self) -> Self {
        self
    }

    /// Colour of the crossing window's outline - the pointer moving left - and of the lasso's.
    pub(crate) fn crossing_color(self) -> Color32 {
        self.crossing_color
    }

    /// Colour the crossing window is filled with, alpha included.
    pub(crate) fn crossing_fill(self) -> Color32 {
        self.crossing_fill
    }

    /// Colour of the enclosing window's outline - the pointer moving right.
    pub(crate) fn window_color(self) -> Color32 {
        self.window_color
    }

    /// Colour the enclosing window is filled with, alpha included.
    pub(crate) fn window_fill(self) -> Color32 {
        self.window_fill
    }
}

impl Default for SelectionWindowDisplay {
    /// The design default: a light green crossing box and a light blue enclosing one, each
    /// filled with its own colour at a fifth of its opacity.
    fn default() -> Self {
        Self {
            crossing_color: SELECTION_WINDOW_CROSSING_COLOR_DEFAULT,
            crossing_fill: SELECTION_WINDOW_CROSSING_FILL_DEFAULT,
            window_color: SELECTION_WINDOW_COLOR_DEFAULT,
            window_fill: SELECTION_WINDOW_FILL_DEFAULT,
        }
    }
}

/// Smallest diameter a beam may be drawn with, in centimetres.
pub(crate) const BEAM_SIZE_MIN: f32 = 0.0;

/// Largest diameter a beam may be drawn with, in centimetres.
pub(crate) const BEAM_SIZE_MAX: f32 = 50.0;

/// Diameter a beam starts with, in centimetres.
///
/// A thin member - about a third of the node marker - which keeps the nodes the handles the eye
/// finds first; `0` collapses the beams to nothing, which is how the user hides them.
pub(crate) const BEAM_SIZE_DEFAULT: f32 = 0.8;

/// Smallest extra width a beam highlight line may be drawn with, in points.
pub(crate) const BEAM_WIDTH_MIN: f32 = 0.0;

/// Largest extra width a beam highlight line may be drawn with, in points.
pub(crate) const BEAM_WIDTH_MAX: f32 = 20.0;

/// Extra width the line over a hovered beam starts with, in points.
pub(crate) const BEAM_HOVER_WIDTH_DEFAULT: f32 = 2.0;

/// Colour the line over a hovered beam starts with.
///
/// The sand gold the node rings use (RGB 250/200/130), so a highlight reads the same
/// everywhere in the viewport, whatever is under the pointer.
pub(crate) const BEAM_HOVER_COLOR_DEFAULT: Color32 = Color32::from_rgb(0xFA, 0xC8, 0x82);

/// Extra width the line over a selected beam starts with, in points.
pub(crate) const BEAM_SELECTION_WIDTH_DEFAULT: f32 = 2.0;

/// Colour the line over a selected beam - and the id beside it - starts with.
///
/// Near-white (RGB 250/250/250), so the selection line stands apart from the sand-gold hover
/// line and is what carries the id.
pub(crate) const BEAM_SELECTION_COLOR_DEFAULT: Color32 = Color32::from_rgb(250, 250, 250);

/// Smallest length one axis of a selected beam's local gizmo may be drawn with, in points.
pub(crate) const BEAM_GIZMO_SIZE_MIN: f32 = 8.0;

/// Largest length one axis of a selected beam's local gizmo may be drawn with, in points.
pub(crate) const BEAM_GIZMO_SIZE_MAX: f32 = 120.0;

/// Length one axis of a selected beam's local gizmo starts with, in points.
///
/// A little longer than the extra diameter of the node selection ring, so the gizmo reads
/// as a frame rather than as a crosshair, and it stays on the member at the default zoom.
pub(crate) const BEAM_GIZMO_SIZE_DEFAULT: f32 = 34.0;

/// Smallest **mid handle** the middle snapping may mark a member's middle with, in points.
///
/// `0` draws nothing, which is how a user turns the mark off without turning the capture off.
pub(crate) const BEAM_MIDDLE_SIZE_MIN: f32 = 0.0;

/// Largest mid handle the middle snapping may mark a member's middle with, in points.
pub(crate) const BEAM_MIDDLE_SIZE_MAX: f32 = 40.0;

/// Mid handle the middle snapping starts marking a captured middle with, in points.
///
/// It is deliberately small - a mark on the point the next click would use, not an object of
/// the model, so it stays smaller than a node marker - and it is drawn in the node hover
/// colour, so it reads like a hover.
pub(crate) const BEAM_MIDDLE_SIZE_DEFAULT: f32 = 16.0;

/// Smallest **snap handle** the beam snapping may mark a captured point of a member with, in
/// points.
///
/// `0` draws nothing, which is how a user turns the mark off without turning the capture off.
pub(crate) const BEAM_SNAP_SIZE_MIN: f32 = 0.0;

/// Largest snap handle the beam snapping may mark a captured point of a member with, in points.
pub(crate) const BEAM_SNAP_SIZE_MAX: f32 = 40.0;

/// Snap handle the beam snapping starts marking a captured point with, in points.
///
/// The size the mid handle starts with, because the two marks say the same thing - where a node
/// would be created on the member - and are drawn in the same colour.
pub(crate) const BEAM_SNAP_SIZE_DEFAULT: f32 = 16.0;

/// How the beams are drawn and highlighted.
///
/// `size` is the **diameter** of the member a beam is drawn as, in centimetres; the colour is
/// not here - a member is painted in the colour of **its group** (`model group color`), so a
/// run of members takes one colour at once and the 3D view never disagrees with the group
/// table. The thickness is a preference and is stored per user in the `[beams]` table.
///
/// The two highlight lines are preferences for the same reason: `hover_width` and
/// `selection_width` are how much **wider than the beam** the line drawn over it is, in
/// points of screen, and their colours paint that line (and, for the selection, the id
/// beside it). `gizmo_size` is how long one axis of the **local gizmo** of a selected beam
/// is drawn, in points of screen, so the gizmo keeps its size at any zoom.
///
/// `ghost_color` is the colour - alpha included - of the **ghost member** the creation crosshair
/// previews while a beam is being drawn: the ghost takes the thickness of the member it
/// previews, and is drawn in its own translucent colour so it reads apart from a member that
/// exists.
///
/// `middle_size` is how large the **mid handle** the middle snapping draws on the middle of the
/// member it captured is, in points of screen - the mark that shows where a node would be
/// created, and therefore where the member will be cut in two.
///
/// `snap_size` is how large the **snap handle** the beam snapping draws on the point of the member
/// it captured is, in points of screen: the hourglass that slides along the member, and therefore
/// where a validated distance will cut it.
#[derive(Resource, Debug, Clone, Copy, PartialEq, Serialize)]
pub(crate) struct BeamDisplay {
    /// Diameter of a beam, in centimetres, kept inside
    /// [`BEAM_SIZE_MIN`]..=[`BEAM_SIZE_MAX`].
    pub(crate) size: f32,
    /// Extra width of the hover line, in points, kept inside
    /// [`BEAM_WIDTH_MIN`]..=[`BEAM_WIDTH_MAX`].
    pub(crate) hover_width: f32,
    /// Colour of the hover line, alpha included.
    #[serde(with = "hex_color")]
    pub(crate) hover_color: Color32,
    /// Extra width of the selection line, in points, kept inside
    /// [`BEAM_WIDTH_MIN`]..=[`BEAM_WIDTH_MAX`].
    pub(crate) selection_width: f32,
    /// Colour of the selection line and of the id beside a selected beam, alpha included.
    #[serde(with = "hex_color")]
    pub(crate) selection_color: Color32,
    /// Length of one axis of the local gizmo of a selected beam, in points, kept inside
    /// [`BEAM_GIZMO_SIZE_MIN`]..=[`BEAM_GIZMO_SIZE_MAX`].
    pub(crate) gizmo_size: f32,
    /// Size of the mid handle the middle snapping marks a captured middle with, in points,
    /// kept inside [`BEAM_MIDDLE_SIZE_MIN`]..=[`BEAM_MIDDLE_SIZE_MAX`].
    pub(crate) middle_size: f32,
    /// Size of the snap handle the beam snapping marks a captured point of a member with, in
    /// points, kept inside [`BEAM_SNAP_SIZE_MIN`]..=[`BEAM_SNAP_SIZE_MAX`].
    pub(crate) snap_size: f32,
    /// Colour of the ghost member the creation crosshair previews, alpha included.
    #[serde(with = "hex_color")]
    pub(crate) ghost_color: Color32,
}

/// The keys of a `[beams]` table, with the legacy `ghost_opacity` key the ghost's transparency
/// used to be stored in.
#[derive(Deserialize)]
#[serde(default)]
struct BeamDisplayFile {
    /// Member diameter; the struct default already holds [`BEAM_SIZE_DEFAULT`].
    size: f32,
    /// Hover-line extra width; the struct default already holds its default.
    hover_width: f32,
    /// Hover-line colour as written; `None` while the key is missing.
    hover_color: Option<String>,
    /// Selection-line extra width; the struct default already holds its default.
    selection_width: f32,
    /// Selection-line colour as written; `None` while the key is missing.
    selection_color: Option<String>,
    /// Local-gizmo axis length; the struct default already holds its default.
    gizmo_size: f32,
    /// Mid-handle size; the struct default already holds its default.
    middle_size: f32,
    /// Snap-handle size; the struct default already holds its default.
    snap_size: f32,
    /// Ghost colour as written; `None` while the key is missing.
    ghost_color: Option<String>,
    /// Transparency a file written before the ghost had a colour of its own carries.
    ghost_opacity: Option<f32>,
}

impl Default for BeamDisplayFile {
    /// Every missing key falls back to the default of the setting it names.
    fn default() -> Self {
        let defaults = BeamDisplay::default();
        Self {
            size: defaults.size,
            hover_width: defaults.hover_width,
            hover_color: None,
            selection_width: defaults.selection_width,
            selection_color: None,
            gizmo_size: defaults.gizmo_size,
            middle_size: defaults.middle_size,
            snap_size: defaults.snap_size,
            ghost_color: None,
            ghost_opacity: None,
        }
    }
}

impl<'de> Deserialize<'de> for BeamDisplay {
    /// Reads a `[beams]` table, turning a legacy `ghost_opacity` into the alpha of a ghost
    /// member in the near-white of the default group, the way the ghost used to be drawn.
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let file = BeamDisplayFile::deserialize(deserializer)?;
        let defaults = BeamDisplay::default();
        let ghost_color = match (file.ghost_color, file.ghost_opacity) {
            (Some(text), _) => parse_hex_field(&text)?,
            (None, Some(opacity)) => {
                legacy_alpha(default_group_colour(), opacity, GHOST_OPACITY_DEFAULT)
            }
            (None, None) => defaults.ghost_color,
        };
        Ok(Self {
            size: file.size,
            hover_width: file.hover_width,
            hover_color: match file.hover_color {
                Some(text) => parse_hex_field(&text)?,
                None => defaults.hover_color,
            },
            selection_width: file.selection_width,
            selection_color: match file.selection_color {
                Some(text) => parse_hex_field(&text)?,
                None => defaults.selection_color,
            },
            gizmo_size: file.gizmo_size,
            middle_size: file.middle_size,
            snap_size: file.snap_size,
            ghost_color,
        }
        .clamped())
    }
}

impl BeamDisplay {
    /// Every value floored and capped into its allowed range, the colours unchanged.
    pub(crate) fn clamped(self) -> Self {
        Self {
            size: clamp_beam_size(self.size),
            hover_width: clamp_beam_width(self.hover_width),
            hover_color: self.hover_color,
            selection_width: clamp_beam_width(self.selection_width),
            selection_color: self.selection_color,
            gizmo_size: clamp_beam_gizmo_size(self.gizmo_size),
            middle_size: clamp_beam_middle_size(self.middle_size),
            snap_size: clamp_beam_snap_size(self.snap_size),
            ghost_color: self.ghost_color,
        }
    }

    /// Diameter of a beam, in centimetres, inside the allowed range.
    pub(crate) fn size(self) -> f32 {
        self.clamped().size
    }

    /// Extra width of the hover line, in points, inside the allowed range.
    pub(crate) fn hover_width(self) -> f32 {
        self.clamped().hover_width
    }

    /// Colour of the line drawn over a hovered beam.
    pub(crate) fn hover_color(self) -> Color32 {
        self.hover_color
    }

    /// Extra width of the selection line, in points, inside the allowed range.
    pub(crate) fn selection_width(self) -> f32 {
        self.clamped().selection_width
    }

    /// Colour of the line drawn over a selected beam, and of its id.
    pub(crate) fn selection_color(self) -> Color32 {
        self.selection_color
    }

    /// Length of one axis of the local gizmo of a selected beam, in points, inside the
    /// allowed range.
    pub(crate) fn gizmo_size(self) -> f32 {
        self.clamped().gizmo_size
    }

    /// Size of the mid handle the middle snapping marks a captured middle with, in points,
    /// inside the allowed range.
    pub(crate) fn middle_size(self) -> f32 {
        self.clamped().middle_size
    }

    /// Size of the snap handle the beam snapping marks a captured point of a member with, in
    /// points, inside the allowed range.
    pub(crate) fn snap_size(self) -> f32 {
        self.clamped().snap_size
    }

    /// Colour of the ghost member the creation crosshair previews, alpha included.
    pub(crate) fn ghost_color(self) -> Color32 {
        self.ghost_color
    }

    /// Radius of the cylinder a beam is drawn as, in world units (metres).
    pub(crate) fn radius(self) -> f32 {
        self.size() * 0.005
    }
}

impl Default for BeamDisplay {
    /// A thin member, with highlight lines that read at a glance - the hover one sand-gold, the
    /// selection one the same width, near-white and carrying the id. The ghost member of the
    /// creation crosshair is the same member at a quarter opacity. The member's colour is its
    /// group's, so the display has none.
    fn default() -> Self {
        Self {
            size: BEAM_SIZE_DEFAULT,
            hover_width: BEAM_HOVER_WIDTH_DEFAULT,
            hover_color: BEAM_HOVER_COLOR_DEFAULT,
            selection_width: BEAM_SELECTION_WIDTH_DEFAULT,
            selection_color: BEAM_SELECTION_COLOR_DEFAULT,
            gizmo_size: BEAM_GIZMO_SIZE_DEFAULT,
            middle_size: BEAM_MIDDLE_SIZE_DEFAULT,
            snap_size: BEAM_SNAP_SIZE_DEFAULT,
            ghost_color: BEAM_GHOST_COLOR_DEFAULT,
        }
    }
}

/// `size` floored and capped into [`BEAM_SIZE_MIN`]..=[`BEAM_SIZE_MAX`].
///
/// A non-finite value (a TOML `nan`, a mis-parsed command argument) falls back to
/// [`BEAM_SIZE_DEFAULT`] instead of poisoning the whole setting.
pub(crate) fn clamp_beam_size(size: f32) -> f32 {
    if size.is_finite() {
        size.clamp(BEAM_SIZE_MIN, BEAM_SIZE_MAX)
    } else {
        BEAM_SIZE_DEFAULT
    }
}

/// `width` floored and capped into [`BEAM_WIDTH_MIN`]..=[`BEAM_WIDTH_MAX`].
pub(crate) fn clamp_beam_width(width: f32) -> f32 {
    if width.is_finite() {
        width.clamp(BEAM_WIDTH_MIN, BEAM_WIDTH_MAX)
    } else {
        BEAM_WIDTH_MIN
    }
}

/// `size` floored and capped into [`BEAM_GIZMO_SIZE_MIN`]..=[`BEAM_GIZMO_SIZE_MAX`].
///
/// A non-finite value (a TOML `nan`, a mis-parsed command argument) falls back to
/// [`BEAM_GIZMO_SIZE_DEFAULT`] instead of poisoning the drawn gizmo.
pub(crate) fn clamp_beam_gizmo_size(size: f32) -> f32 {
    if size.is_finite() {
        size.clamp(BEAM_GIZMO_SIZE_MIN, BEAM_GIZMO_SIZE_MAX)
    } else {
        BEAM_GIZMO_SIZE_DEFAULT
    }
}

/// `size` floored and capped into [`BEAM_MIDDLE_SIZE_MIN`]..=[`BEAM_MIDDLE_SIZE_MAX`].
///
/// A non-finite value (a TOML `nan`, a mis-parsed command argument) falls back to
/// [`BEAM_MIDDLE_SIZE_DEFAULT`] instead of poisoning the drawn mid handle.
pub(crate) fn clamp_beam_middle_size(size: f32) -> f32 {
    if size.is_finite() {
        size.clamp(BEAM_MIDDLE_SIZE_MIN, BEAM_MIDDLE_SIZE_MAX)
    } else {
        BEAM_MIDDLE_SIZE_DEFAULT
    }
}

/// `size` floored and capped into [`BEAM_SNAP_SIZE_MIN`]..=[`BEAM_SNAP_SIZE_MAX`].
///
/// A non-finite value (a TOML `nan`, a mis-parsed command argument) falls back to
/// [`BEAM_SNAP_SIZE_DEFAULT`] instead of poisoning the drawn snap handle.
pub(crate) fn clamp_beam_snap_size(size: f32) -> f32 {
    if size.is_finite() {
        size.clamp(BEAM_SNAP_SIZE_MIN, BEAM_SNAP_SIZE_MAX)
    } else {
        BEAM_SNAP_SIZE_DEFAULT
    }
}

/// Smallest **point marker** the section editor may draw a draft point with, in millimetres.
///
/// `0` draws no dot - the point is still there, and the ring of an open point still marks it,
/// so only the marker itself goes away.
pub(crate) const SECTION_POINT_SIZE_MIN: f32 = 0.0;

/// Largest point marker the section editor may draw a draft point with, in millimetres.
pub(crate) const SECTION_POINT_SIZE_MAX: f32 = 20.0;

/// Point marker the section editor starts with, in millimetres.
///
/// A point of the outline is a measurement of the section, so its marker is a **world** size in
/// the section's own unit: it shrinks and grows with the zoom, like the lines around it.
pub(crate) const SECTION_POINT_SIZE_DEFAULT: f32 = 2.0;

/// Colour the point markers of the section editor start with.
///
/// Red, like the node markers of the 3D view: a draft point and a node mean the same thing - a
/// point the geometry is built from.
pub(crate) const SECTION_POINT_COLOR_DEFAULT: Color32 = Color32::from_rgb(0xE1, 0x55, 0x55);

/// Smallest thickness a drawn line may be painted with, in points.
pub(crate) const SECTION_LINE_WIDTH_MIN: f32 = 0.0;

/// Largest thickness a drawn line may be painted with, in points.
pub(crate) const SECTION_LINE_WIDTH_MAX: f32 = 8.0;

/// Thickness a drawn line starts with, in points - the width the editor has always drawn with.
pub(crate) const SECTION_LINE_WIDTH_DEFAULT: f32 = 1.6;

/// Colour a drawn line starts with - the near-white the editor has always drawn with.
pub(crate) const SECTION_LINE_COLOR_DEFAULT: Color32 = Color32::from_rgb(0xFA, 0xFA, 0xFA);

/// Extra diameter of the ring around an **open** point, in points, the editor starts with.
///
/// The ring goes around the point's own marker, so its diameter is the marker's on-screen
/// diameter **plus** this much: 8 points beyond the point, which is what `8 pt` reads as in the
/// `Style` group of the `Sections` pane.
pub(crate) const SECTION_RING_DIAMETER_DEFAULT: f32 = 8.0;

/// Colour the ring around an open point starts with.
///
/// Red: the ring marks work left to do - a point that is connected to no line, or to one - so it
/// is the colour of the point marker it surrounds.
pub(crate) const SECTION_RING_COLOR_DEFAULT: Color32 = Color32::from_rgb(0xE1, 0x55, 0x55);

/// Alpha the highlight of a closed contour was filled with while the transparency was a setting
/// of its own: the value a legacy `[section-editor] fill_opacity` key is read against.
const SECTION_FILL_OPACITY_DEFAULT: f32 = 0.40;

/// Colour the highlight of a closed contour starts with.
///
/// A bright green (`RGB 76 240 80`) at the `0.40` alpha the highlight has always been filled
/// with: distinct from the near-white lines and the red points, so the filled material reads as
/// the section's surface under the outline.
pub(crate) const SECTION_FILL_COLOR_DEFAULT: Color32 =
    Color32::from_rgba_unmultiplied_const(0x4C, 0xF0, 0x50, 102);

/// Colour the tessellation of a section starts with: the same bright green as the fill highlight
/// (the RDM7 mesh green), so the mesh reads as the discretisation of the filled material.
pub(crate) const SECTION_MESH_COLOR_DEFAULT: Color32 = Color32::from_rgb(0x4C, 0xF0, 0x50);

/// Smallest **arc handle** the section editor may draw a handle of an arc edge with, in
/// millimetres.
///
/// `0` draws no handle - the handle is still there, and still picks and snaps.
pub(crate) const SECTION_HANDLE_SIZE_MIN: f32 = 0.0;

/// Largest arc handle the section editor may draw a handle of an arc edge with, in millimetres.
pub(crate) const SECTION_HANDLE_SIZE_MAX: f32 = 20.0;

/// Arc handle size the section editor starts with, in millimetres.
///
/// A handle is a control mark of an arc edge, so its size is a **world** size in the section's
/// own unit, like the point marker: it shrinks and grows with the zoom, around the geometry it
/// belongs to.
pub(crate) const SECTION_HANDLE_SIZE_DEFAULT: f32 = 2.5;

/// Colour the arc handles of the section editor start with.
///
/// An amber, distinct from the red point markers, the near-white lines and the green fill: a
/// handle is neither a point nor an edge of the outline.
pub(crate) const SECTION_HANDLE_COLOR_DEFAULT: Color32 = Color32::from_rgb(0xF0, 0xB0, 0x40);

/// Smallest thickness a **construction** object may be painted with, in points.
pub(crate) const SECTION_CONSTRUCTION_WIDTH_MIN: f32 = 0.0;

/// Largest thickness a construction object may be painted with, in points.
pub(crate) const SECTION_CONSTRUCTION_WIDTH_MAX: f32 = 8.0;

/// Thickness a construction object starts with, in points - lighter than the `1.6` pt outline.
pub(crate) const SECTION_CONSTRUCTION_WIDTH_DEFAULT: f32 = 1.0;

/// Colour a construction object starts with.
///
/// A muted light grey, lighter than the near-white outline: a construction object guides the
/// tessellation without being part of the contour, so it reads behind the outline.
pub(crate) const SECTION_CONSTRUCTION_COLOR_DEFAULT: Color32 = Color32::from_rgb(0x9A, 0xA0, 0xA6);

/// The line type a construction object is painted with when the settings file has none.
pub(crate) const SECTION_CONSTRUCTION_STYLE_DEFAULT: ConstructionStyle = ConstructionStyle::Dashed;

/// How a construction object of the section editor is drawn along its curve.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum ConstructionStyle {
    /// An unbroken line.
    Solid,
    /// Short dashes with gaps.
    Dashed,
    /// Dots with gaps.
    Dotted,
}

impl ConstructionStyle {
    /// Every line type, in the order the `Type:` control of the `Section view` tab lists them.
    pub(crate) const ALL: [Self; 3] = [Self::Solid, Self::Dashed, Self::Dotted];

    /// The word a `sections construction style …` line and the settings file spell it with.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Solid => "solid",
            Self::Dashed => "dashed",
            Self::Dotted => "dotted",
        }
    }

    /// The line type `text` names, or `None` when it names none.
    pub(crate) fn from_name(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|style| style.name() == text)
    }
}

/// How the custom-section editor draws the draft it is being given.
///
/// The draft is **points and the lines between them**, so the editor paints two things of its
/// own: every point's marker (`point_size`, a world diameter in millimetres, and `point_color`)
/// and every line (`line_width` in points of screen, and `line_color`).
///
/// A point that fewer than two lines meet is not part of the outline yet, so it is ringed - the
/// ring is `ring_diameter` **beyond** the marker's own on-screen diameter, painted thin in
/// `ring_color`. The ring is a read-out of the draft, never a record: connecting the point drops
/// it, because the geometry has progressed.
///
/// A contour that is **closed** is highlighted: the material its loops enclose is filled with
/// `fill_color` - its alpha factor sets the transparency - a background the outline is drawn
/// on.
///
/// The section's **tessellation** is painted in `mesh_color`: its triangle edges and the nodes the
/// user placed or refined, which are the only mesh nodes that carry a marker.
///
/// Every **arc edge** wears its two handles in `handle_color`, `handle_size` millimetres across
/// (a world size): a filled diamond at the middle of the arc and a thin cross at the centre of
/// the circle the arc runs on.
///
/// A **construction** object - a line, an arc edge or a circle the user toggled into a guide - is
/// painted apart, lighter than the outline: `construction_width` points wide in
/// `construction_color`, drawn `construction_style` (solid, dashed or dotted).
///
/// All thirteen values are display preferences, not project state: they belong to the user, are
/// stored in the `[section-editor]` table of the settings file, and `sections point size 2` /
/// `sections line color #FFFFFF` mean exactly what the controls of the `Section view` tab of the
/// `UI Settings` dialog send on `OK`.
#[derive(Resource, Debug, Clone, Copy, PartialEq, Serialize)]
pub(crate) struct SectionDisplay {
    /// Diameter of a draft point's marker, in millimetres, kept inside
    /// [`SECTION_POINT_SIZE_MIN`]..=[`SECTION_POINT_SIZE_MAX`].
    pub(crate) point_size: f32,
    /// Colour every draft point's marker is painted with, alpha included.
    #[serde(with = "hex_color")]
    pub(crate) point_color: Color32,
    /// Thickness of a drawn line, in points, kept inside
    /// [`SECTION_LINE_WIDTH_MIN`]..=[`SECTION_LINE_WIDTH_MAX`].
    pub(crate) line_width: f32,
    /// Colour every drawn line is painted with, alpha included.
    #[serde(with = "hex_color")]
    pub(crate) line_color: Color32,
    /// Thickness a construction object is painted with, in points, kept inside
    /// [`SECTION_CONSTRUCTION_WIDTH_MIN`]..=[`SECTION_CONSTRUCTION_WIDTH_MAX`].
    pub(crate) construction_width: f32,
    /// Colour a construction object is painted with, alpha included.
    #[serde(with = "hex_color")]
    pub(crate) construction_color: Color32,
    /// The line type a construction object is painted with.
    pub(crate) construction_style: ConstructionStyle,
    /// Extra diameter of the ring around an open point, in points, kept inside
    /// [`HIGHLIGHT_DIAMETER_MIN`]..=[`HIGHLIGHT_DIAMETER_MAX`].
    pub(crate) ring_diameter: f32,
    /// Colour of the ring around an open point, alpha included.
    #[serde(with = "hex_color")]
    pub(crate) ring_color: Color32,
    /// Colour the highlight of a closed contour is filled with, alpha included.
    #[serde(with = "hex_color")]
    pub(crate) fill_color: Color32,
    /// Colour the tessellation of the section is painted with: its edges and the user's mesh
    /// nodes, alpha included.
    #[serde(with = "hex_color")]
    pub(crate) mesh_color: Color32,
    /// Size of an arc edge's handles, in millimetres, kept inside
    /// [`SECTION_HANDLE_SIZE_MIN`]..=[`SECTION_HANDLE_SIZE_MAX`].
    pub(crate) handle_size: f32,
    /// Colour every arc edge's handles are painted with, alpha included.
    #[serde(with = "hex_color")]
    pub(crate) handle_color: Color32,
}

/// The keys of a `[section-editor]` table, with the legacy `fill_opacity` key the highlight's
/// transparency used to be stored in.
#[derive(Deserialize)]
#[serde(default)]
struct SectionDisplayFile {
    /// Point marker diameter; the struct default already holds its default.
    point_size: f32,
    /// Point colour as written; `None` while the key is missing.
    point_color: Option<String>,
    /// Line thickness; the struct default already holds its default.
    line_width: f32,
    /// Line colour as written; `None` while the key is missing.
    line_color: Option<String>,
    /// Construction thickness; the struct default already holds its default.
    construction_width: f32,
    /// Construction colour as written; `None` while the key is missing.
    construction_color: Option<String>,
    /// Construction line type; the struct default already holds its default.
    construction_style: ConstructionStyle,
    /// Ring extra diameter; the struct default already holds its default.
    ring_diameter: f32,
    /// Ring colour as written; `None` while the key is missing.
    ring_color: Option<String>,
    /// Fill colour as written; `None` while the key is missing.
    fill_color: Option<String>,
    /// Transparency a file written before the fill colour carried its alpha has.
    fill_opacity: Option<f32>,
    /// Mesh colour as written; `None` while the key is missing.
    mesh_color: Option<String>,
    /// Handle size; the struct default already holds its default.
    handle_size: f32,
    /// Handle colour as written; `None` while the key is missing.
    handle_color: Option<String>,
}

impl Default for SectionDisplayFile {
    /// Every missing key falls back to the default of the setting it names.
    fn default() -> Self {
        let defaults = SectionDisplay::default();
        Self {
            point_size: defaults.point_size,
            point_color: None,
            line_width: defaults.line_width,
            line_color: None,
            construction_width: defaults.construction_width,
            construction_color: None,
            construction_style: defaults.construction_style,
            ring_diameter: defaults.ring_diameter,
            ring_color: None,
            fill_color: None,
            fill_opacity: None,
            mesh_color: None,
            handle_size: defaults.handle_size,
            handle_color: None,
        }
    }
}

impl<'de> Deserialize<'de> for SectionDisplay {
    /// Reads a `[section-editor]` table, folding a legacy `fill_opacity` into the alpha of the
    /// fill colour.
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let file = SectionDisplayFile::deserialize(deserializer)?;
        let defaults = SectionDisplay::default();
        let fill_color = match (file.fill_color, file.fill_opacity) {
            (Some(text), Some(opacity)) => legacy_alpha(
                parse_hex_field(&text)?,
                opacity,
                SECTION_FILL_OPACITY_DEFAULT,
            ),
            (Some(text), None) => parse_hex_field(&text)?,
            (None, Some(opacity)) => {
                legacy_alpha(defaults.fill_color, opacity, SECTION_FILL_OPACITY_DEFAULT)
            }
            (None, None) => defaults.fill_color,
        };
        Ok(Self {
            point_size: file.point_size,
            point_color: match file.point_color {
                Some(text) => parse_hex_field(&text)?,
                None => defaults.point_color,
            },
            line_width: file.line_width,
            line_color: match file.line_color {
                Some(text) => parse_hex_field(&text)?,
                None => defaults.line_color,
            },
            construction_width: file.construction_width,
            construction_color: match file.construction_color {
                Some(text) => parse_hex_field(&text)?,
                None => defaults.construction_color,
            },
            construction_style: file.construction_style,
            ring_diameter: file.ring_diameter,
            ring_color: match file.ring_color {
                Some(text) => parse_hex_field(&text)?,
                None => defaults.ring_color,
            },
            fill_color,
            mesh_color: match file.mesh_color {
                Some(text) => parse_hex_field(&text)?,
                None => defaults.mesh_color,
            },
            handle_size: file.handle_size,
            handle_color: match file.handle_color {
                Some(text) => parse_hex_field(&text)?,
                None => defaults.handle_color,
            },
        }
        .clamped())
    }
}

impl SectionDisplay {
    /// Every value floored and capped into its allowed range, the colours unchanged.
    pub(crate) fn clamped(self) -> Self {
        Self {
            point_size: clamp_section_point_size(self.point_size),
            point_color: self.point_color,
            line_width: clamp_section_line_width(self.line_width),
            line_color: self.line_color,
            construction_width: clamp_section_construction_width(self.construction_width),
            construction_color: self.construction_color,
            construction_style: self.construction_style,
            ring_diameter: clamp_highlight_diameter(self.ring_diameter),
            ring_color: self.ring_color,
            fill_color: self.fill_color,
            mesh_color: self.mesh_color,
            handle_size: clamp_section_handle_size(self.handle_size),
            handle_color: self.handle_color,
        }
    }

    /// Diameter of a draft point's marker, in millimetres, inside the allowed range.
    pub(crate) fn point_size(self) -> f32 {
        self.clamped().point_size
    }

    /// Colour every draft point's marker is painted with.
    pub(crate) fn point_color(self) -> Color32 {
        self.point_color
    }

    /// Thickness of a drawn line, in points, inside the allowed range.
    pub(crate) fn line_width(self) -> f32 {
        self.clamped().line_width
    }

    /// Colour every drawn line is painted with.
    pub(crate) fn line_color(self) -> Color32 {
        self.line_color
    }

    /// Thickness a construction object is painted with, in points, inside the allowed range.
    pub(crate) fn construction_width(self) -> f32 {
        self.clamped().construction_width
    }

    /// Colour a construction object is painted with.
    pub(crate) fn construction_color(self) -> Color32 {
        self.construction_color
    }

    /// The line type a construction object is painted with.
    pub(crate) fn construction_style(self) -> ConstructionStyle {
        self.construction_style
    }

    /// Extra diameter of the ring around an open point, in points, inside the allowed range.
    pub(crate) fn ring_diameter(self) -> f32 {
        self.clamped().ring_diameter
    }

    /// Colour of the ring around an open point.
    pub(crate) fn ring_color(self) -> Color32 {
        self.ring_color
    }

    /// Colour the highlight of a closed contour is filled with, alpha included.
    pub(crate) fn fill_color(self) -> Color32 {
        self.fill_color
    }

    /// Colour the tessellation of the section is painted with: its edges and the user's mesh
    /// nodes.
    pub(crate) fn mesh_color(self) -> Color32 {
        self.mesh_color
    }

    /// Size of an arc edge's handles, in millimetres, inside the allowed range.
    pub(crate) fn handle_size(self) -> f32 {
        self.clamped().handle_size
    }

    /// Colour every arc edge's handles are painted with.
    pub(crate) fn handle_color(self) -> Color32 {
        self.handle_color
    }
}

impl Default for SectionDisplay {
    /// The design default: a small red point marker - the brand red of the node markers - a
    /// near-white line of the width the editor has always drawn, a thin red ring 8 points
    /// beyond a point that is still open, a soft green highlight under a closed contour, and a
    /// thin dashed light-grey construction object.
    fn default() -> Self {
        Self {
            point_size: SECTION_POINT_SIZE_DEFAULT,
            point_color: SECTION_POINT_COLOR_DEFAULT,
            line_width: SECTION_LINE_WIDTH_DEFAULT,
            line_color: SECTION_LINE_COLOR_DEFAULT,
            construction_width: SECTION_CONSTRUCTION_WIDTH_DEFAULT,
            construction_color: SECTION_CONSTRUCTION_COLOR_DEFAULT,
            construction_style: SECTION_CONSTRUCTION_STYLE_DEFAULT,
            ring_diameter: SECTION_RING_DIAMETER_DEFAULT,
            ring_color: SECTION_RING_COLOR_DEFAULT,
            fill_color: SECTION_FILL_COLOR_DEFAULT,
            mesh_color: SECTION_MESH_COLOR_DEFAULT,
            handle_size: SECTION_HANDLE_SIZE_DEFAULT,
            handle_color: SECTION_HANDLE_COLOR_DEFAULT,
        }
    }
}

/// `size` floored and capped into
/// [`SECTION_POINT_SIZE_MIN`]..=[`SECTION_POINT_SIZE_MAX`].
///
/// A non-finite value (a TOML `nan`, a mis-parsed command argument) falls back to
/// [`SECTION_POINT_SIZE_DEFAULT`] instead of poisoning the whole setting.
pub(crate) fn clamp_section_point_size(size: f32) -> f32 {
    if size.is_finite() {
        size.clamp(SECTION_POINT_SIZE_MIN, SECTION_POINT_SIZE_MAX)
    } else {
        SECTION_POINT_SIZE_DEFAULT
    }
}

/// `width` floored and capped into
/// [`SECTION_LINE_WIDTH_MIN`]..=[`SECTION_LINE_WIDTH_MAX`].
///
/// A non-finite value falls back to [`SECTION_LINE_WIDTH_DEFAULT`].
pub(crate) fn clamp_section_line_width(width: f32) -> f32 {
    if width.is_finite() {
        width.clamp(SECTION_LINE_WIDTH_MIN, SECTION_LINE_WIDTH_MAX)
    } else {
        SECTION_LINE_WIDTH_DEFAULT
    }
}

/// `width` floored and capped into
/// [`SECTION_CONSTRUCTION_WIDTH_MIN`]..=[`SECTION_CONSTRUCTION_WIDTH_MAX`].
///
/// A non-finite value falls back to [`SECTION_CONSTRUCTION_WIDTH_DEFAULT`].
pub(crate) fn clamp_section_construction_width(width: f32) -> f32 {
    if width.is_finite() {
        width.clamp(
            SECTION_CONSTRUCTION_WIDTH_MIN,
            SECTION_CONSTRUCTION_WIDTH_MAX,
        )
    } else {
        SECTION_CONSTRUCTION_WIDTH_DEFAULT
    }
}

/// `size` floored and capped into
/// [`SECTION_HANDLE_SIZE_MIN`]..=[`SECTION_HANDLE_SIZE_MAX`].
///
/// A non-finite value falls back to [`SECTION_HANDLE_SIZE_DEFAULT`] instead of poisoning the
/// whole setting.
pub(crate) fn clamp_section_handle_size(size: f32) -> f32 {
    if size.is_finite() {
        size.clamp(SECTION_HANDLE_SIZE_MIN, SECTION_HANDLE_SIZE_MAX)
    } else {
        SECTION_HANDLE_SIZE_DEFAULT
    }
}

/// Smallest span the creation crosshair may be drawn with, in points.
pub(crate) const CURSOR_SIZE_MIN: f32 = 6.0;

/// Largest span the creation crosshair may be drawn with, in points.
pub(crate) const CURSOR_SIZE_MAX: f32 = 120.0;

/// Span the creation crosshair starts with, in points.
///
/// A span just wider than the node marker at the default camera distance: it marks
/// the point the next click would use without covering what is already there.
pub(crate) const CURSOR_SIZE_DEFAULT: f32 = 24.0;

/// Colour the creation crosshair starts with.
pub(crate) const CURSOR_COLOR_DEFAULT: Color32 = Color32::WHITE;

/// Smallest size the creation tool's name and its three fields may be drawn with, in
/// points.
pub(crate) const CURSOR_TEXT_SIZE_MIN: f32 = 8.0;

/// Largest size the creation tool's name and its three fields may be drawn with, in
/// points.
pub(crate) const CURSOR_TEXT_SIZE_MAX: f32 = 32.0;

/// Size the creation tool's name and its three fields start with, in points.
///
/// The menu font size, so the crosshair's text reads like the rest of the chrome.
pub(crate) const CURSOR_TEXT_SIZE_DEFAULT: f32 = FONT_SIZE_DEFAULT;

/// Colour of the creation tool's name and of the coordinates beside it.
pub(crate) const CURSOR_TEXT_COLOR_DEFAULT: Color32 = Color32::WHITE;

/// Colour the plate of the field being entered starts with: green at the three-quarter alpha the
/// plates have always been drawn with.
///
/// Green: the field that takes the keystrokes reads as "go ahead, type here" at a glance, next to the
/// red of the fields already locked and the frame surface of the ones not reached yet.
pub(crate) const CURSOR_FIELD_COLOR_DEFAULT: Color32 =
    Color32::from_rgba_unmultiplied_const(0x00, 0xFF, 0x00, 191);

/// Colour the plate of a locked field starts with: red at the three-quarter alpha the plates have
/// always been drawn with.
///
/// Red: a field the user has locked with `,` reads as "done, out of reach" - the counterpart of the
/// green of the field taking the keystrokes.
pub(crate) const CURSOR_LOCKED_COLOR_DEFAULT: Color32 =
    Color32::from_rgba_unmultiplied_const(0xFF, 0x00, 0x00, 191);

/// Alpha the two coordinate plates were drawn with while the transparency was a setting of its own:
/// the value a legacy `[cursor] opacity` key is read against.
///
/// Three quarters: the colours stay clearly readable while the 3D view still shows through them.
const CURSOR_OPACITY_DEFAULT: f32 = 0.75;

/// How the crosshair of an armed creation tool is drawn.
///
/// A creation tool replaces the pointer over the 3D view with a crosshair, names itself against it
/// (`Node`, `Beam`) and shows the point it will create in three fields, `X`, `Y` and `Z`. `size` is
/// the **span** of the crosshair, in points - the end-to-end length of each of its two strokes - and
/// `color` is the colour they are painted in; `text_size` and `text_color` are the size and the
/// colour of the tool's name **and** of its three coordinate fields, so one pair governs the whole
/// block.
///
/// The three fields are entered one after the other: the field taking the keystrokes is plated with
/// `field_color`, a field the user has locked with `,` with `locked_color`, and a field that still
/// reads the pointer with the frame surface at the alpha of `field_color` - so the block reads as
/// one group over the 3D view and each plate carries its own transparency.
///
/// All six colours and sizes are display preferences, not project state: they belong to the user,
/// are stored in the `[cursor]` table of the settings file, and `cursor size 40` / `cursor field
/// color #00FF00` mean exactly what the fields of the `Crosshair` tab of the UI Settings dialog
/// mean.
#[derive(Resource, Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) struct CursorDisplay {
    /// Span of the crosshair, in points, kept inside
    /// [`CURSOR_SIZE_MIN`]..=[`CURSOR_SIZE_MAX`].
    pub(crate) size: f32,
    /// Colour the crosshair is painted with, alpha included.
    #[serde(with = "hex_color")]
    pub(crate) color: Color32,
    /// Size of the tool's name and of its coordinate fields, in points, kept inside
    /// [`CURSOR_TEXT_SIZE_MIN`]..=[`CURSOR_TEXT_SIZE_MAX`].
    pub(crate) text_size: f32,
    /// Colour of the tool's name and of its coordinate fields, alpha included.
    #[serde(with = "hex_color")]
    pub(crate) text_color: Color32,
    /// Colour of the plate of the field the user is entering, alpha included.
    #[serde(with = "hex_color")]
    pub(crate) field_color: Color32,
    /// Colour of the plate of a field the user has locked, alpha included.
    #[serde(with = "hex_color")]
    pub(crate) locked_color: Color32,
}

/// The keys of a `[cursor]` table, with the legacy `opacity` key the plates' transparency used to
/// be stored in.
#[derive(Deserialize)]
#[serde(default, rename_all = "kebab-case")]
struct CursorDisplayFile {
    /// Crosshair span; the struct default already holds [`CURSOR_SIZE_DEFAULT`].
    size: f32,
    /// Crosshair colour as written; `None` while the key is missing.
    color: Option<String>,
    /// Text size; the struct default already holds [`CURSOR_TEXT_SIZE_DEFAULT`].
    text_size: f32,
    /// Text colour as written; `None` while the key is missing.
    text_color: Option<String>,
    /// Field-plate colour as written; `None` while the key is missing.
    field_color: Option<String>,
    /// Locked-plate colour as written; `None` while the key is missing.
    locked_color: Option<String>,
    /// Transparency a file written before the plates had colours of their own carries.
    opacity: Option<f32>,
}

impl Default for CursorDisplayFile {
    /// Every missing key falls back to the default of the setting it names.
    fn default() -> Self {
        let defaults = CursorDisplay::default();
        Self {
            size: defaults.size,
            color: None,
            text_size: defaults.text_size,
            text_color: None,
            field_color: None,
            locked_color: None,
            opacity: None,
        }
    }
}

impl<'de> Deserialize<'de> for CursorDisplay {
    /// Reads a `[cursor]` table, folding a legacy `opacity` into the alpha of both plate colours.
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let file = CursorDisplayFile::deserialize(deserializer)?;
        let defaults = CursorDisplay::default();
        let field_color = match (file.field_color, file.opacity) {
            (Some(text), Some(opacity)) => {
                legacy_alpha(parse_hex_field(&text)?, opacity, CURSOR_OPACITY_DEFAULT)
            }
            (Some(text), None) => parse_hex_field(&text)?,
            (None, Some(opacity)) => {
                legacy_alpha(defaults.field_color, opacity, CURSOR_OPACITY_DEFAULT)
            }
            (None, None) => defaults.field_color,
        };
        let locked_color = match (file.locked_color, file.opacity) {
            (Some(text), Some(opacity)) => {
                legacy_alpha(parse_hex_field(&text)?, opacity, CURSOR_OPACITY_DEFAULT)
            }
            (Some(text), None) => parse_hex_field(&text)?,
            (None, Some(opacity)) => {
                legacy_alpha(defaults.locked_color, opacity, CURSOR_OPACITY_DEFAULT)
            }
            (None, None) => defaults.locked_color,
        };
        Ok(Self {
            size: file.size,
            color: match file.color {
                Some(text) => parse_hex_field(&text)?,
                None => defaults.color,
            },
            text_size: file.text_size,
            text_color: match file.text_color {
                Some(text) => parse_hex_field(&text)?,
                None => defaults.text_color,
            },
            field_color,
            locked_color,
        }
        .clamped())
    }
}

impl CursorDisplay {
    /// Every value floored and capped into its allowed range, the colours unchanged.
    ///
    /// A hand-edited `settings.toml` can hold any number (even a TOML `nan`), so each
    /// value is clamped whenever it is read, set or applied.
    pub(crate) fn clamped(self) -> Self {
        Self {
            size: clamp_cursor_size(self.size),
            color: self.color,
            text_size: clamp_cursor_text_size(self.text_size),
            text_color: self.text_color,
            field_color: self.field_color,
            locked_color: self.locked_color,
        }
    }

    /// Span of the crosshair, in points, inside the allowed range.
    pub(crate) fn size(self) -> f32 {
        self.clamped().size
    }

    /// Colour the crosshair is painted with.
    pub(crate) fn color(self) -> Color32 {
        self.color
    }

    /// Half the span: how far each of the crosshair's four arms reaches, in points.
    pub(crate) fn half_span(self) -> f32 {
        0.5 * self.size()
    }

    /// Size of the tool's name and of its coordinate fields, in points, inside the
    /// allowed range.
    pub(crate) fn text_size(self) -> f32 {
        self.clamped().text_size
    }

    /// Colour of the tool's name and of its coordinate fields.
    pub(crate) fn text_color(self) -> Color32 {
        self.text_color
    }

    /// Colour of the plate of the field the user is entering.
    pub(crate) fn field_color(self) -> Color32 {
        self.field_color
    }

    /// Colour of the plate of a field the user has locked.
    pub(crate) fn locked_color(self) -> Color32 {
        self.locked_color
    }
}

impl Default for CursorDisplay {
    /// A white crosshair at the default size, its name and its coordinates at the menu font size,
    /// and three plates that read as one group over the 3D view.
    fn default() -> Self {
        Self {
            size: CURSOR_SIZE_DEFAULT,
            color: CURSOR_COLOR_DEFAULT,
            text_size: CURSOR_TEXT_SIZE_DEFAULT,
            text_color: CURSOR_TEXT_COLOR_DEFAULT,
            field_color: CURSOR_FIELD_COLOR_DEFAULT,
            locked_color: CURSOR_LOCKED_COLOR_DEFAULT,
        }
    }
}

/// `size` floored and capped into [`CURSOR_SIZE_MIN`]..=[`CURSOR_SIZE_MAX`].
///
/// A non-finite value (a TOML `nan`, a mis-parsed command argument) falls back to
/// [`CURSOR_SIZE_DEFAULT`] instead of poisoning the whole setting.
pub(crate) fn clamp_cursor_size(size: f32) -> f32 {
    if size.is_finite() {
        size.clamp(CURSOR_SIZE_MIN, CURSOR_SIZE_MAX)
    } else {
        CURSOR_SIZE_DEFAULT
    }
}

/// `size` floored and capped into
/// [`CURSOR_TEXT_SIZE_MIN`]..=[`CURSOR_TEXT_SIZE_MAX`].
///
/// A non-finite value falls back to [`CURSOR_TEXT_SIZE_DEFAULT`], for the same reason
/// as [`clamp_cursor_size`].
pub(crate) fn clamp_cursor_text_size(size: f32) -> f32 {
    if size.is_finite() {
        size.clamp(CURSOR_TEXT_SIZE_MIN, CURSOR_TEXT_SIZE_MAX)
    } else {
        CURSOR_TEXT_SIZE_DEFAULT
    }
}

/// Smallest cell size the ground grid can be set to, in world units.
pub(crate) const GRID_SCALE_MIN: f32 = 0.001;

/// Largest cell size the ground grid can be set to, in world units.
pub(crate) const GRID_SCALE_MAX: f32 = 1000.0;

/// Cell size the ground grid starts with: one model unit.
pub(crate) const GRID_SCALE_DEFAULT: f32 = 1.0;

/// Fewest subdivisions the ground grid can be set to: a single-level grid.
pub(crate) const GRID_SUBDIVISION_MIN: u32 = 1;

/// Most subdivisions the ground grid can be set to.
pub(crate) const GRID_SUBDIVISION_MAX: u32 = 100;

/// Subdivisions the ground grid starts with: a major line every ten cells.
pub(crate) const GRID_SUBDIVISION_DEFAULT: u32 = 10;

/// Shortest fading distance the ground grid can be set to, in world units.
pub(crate) const GRID_FADE_MIN: f32 = 5.0;

/// Longest fading distance the ground grid can be set to, in world units.
pub(crate) const GRID_FADE_MAX: f32 = 5000.0;

/// Fading distance the ground grid starts with, in world units.
///
/// The grid is fully gone this far along the view and starts to fade at half of
/// it, so a default scene keeps a readable ground plane out to the horizon.
pub(crate) const GRID_FADE_DEFAULT: f32 = 200.0;

/// Default colour of the thin, one-per-cell grid lines: RGB(100, 100, 100) at the `0.35` alpha the
/// minor lines have always been drawn with.
const DEFAULT_GRID_MINOR: Color32 = Color32::from_rgba_unmultiplied_const(100, 100, 100, 89);

/// Default colour of the major lines, drawn every subdivision: RGB(90, 90, 90) at the `0.6` alpha
/// the major lines have always been drawn with.
const DEFAULT_GRID_MAJOR: Color32 = Color32::from_rgba_unmultiplied_const(90, 90, 90, 153);

/// Alpha the minor grid lines were drawn with while the shader held it: the value a legacy
/// six-digit `minor` grey is read against.
const GRID_MINOR_ALPHA_DEFAULT: f32 = 0.35;

/// Alpha the major grid lines were drawn with while the shader held it: the value a legacy
/// six-digit `major` grey is read against.
const GRID_MAJOR_ALPHA_DEFAULT: f32 = 0.6;

/// One of the two greys the ground grid lines are drawn with.
///
/// The axis lines are deliberately *not* here: the `X` axis is always red and the
/// `Y` axis always green, at every time and in every language, because that pair is
/// what tells the user which way the ground plane runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum GridColorTarget {
    /// Thin lines, one every cell.
    Minor,
    /// Lines every [`GridSettings::subdivision`] cells.
    Major,
}

impl GridColorTarget {
    /// Every colour, in the order `grid` prints them.
    pub(crate) const ALL: [Self; 2] = [Self::Minor, Self::Major];

    /// The accepted names, as an `invalid value` error lists them.
    ///
    /// `CommandError::InvalidValue` holds a `&'static str`, so the list is a
    /// constant; a unit test rebuilds it from [`Self::ALL`] so it cannot drift.
    pub(crate) const EXPECTED_NAMES: &str = "minor or major";

    /// Name used on the command line, e.g. `major`.
    ///
    /// The same spelling is the key `settings.toml` stores the colour under.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Minor => "minor",
            Self::Major => "major",
        }
    }

    /// Parses a [`Self::name`], ignoring case.
    pub(crate) fn from_name(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|target| target.name().eq_ignore_ascii_case(name))
    }
}

/// The two greys the ground grid lines are drawn with, alpha included.
///
/// This is the only part of [`GridSettings`] that is a user setting: it lives in
/// the `[grid]` table of `settings.toml`. Each grey carries its own alpha factor, so the
/// transparency of a level is part of its colour. The `X` and `Y` axis lines are not
/// configurable - they stay red and green.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) struct GridColors {
    /// Thin lines, one every cell, alpha included.
    #[serde(with = "hex_color")]
    pub(crate) minor: Color32,
    /// Lines every [`GridSettings::subdivision`] cells, alpha included.
    #[serde(with = "hex_color")]
    pub(crate) major: Color32,
}

/// The keys of the two greys as a `[grid]` table writes them.
#[derive(Deserialize)]
#[serde(default, rename_all = "kebab-case")]
struct GridColorsFile {
    /// Minor grey as written; `None` while the key is missing.
    minor: Option<String>,
    /// Major grey as written; `None` while the key is missing.
    major: Option<String>,
}

impl Default for GridColorsFile {
    /// Both colours missing: the caller falls back to [`GridColors::default`].
    fn default() -> Self {
        Self {
            minor: None,
            major: None,
        }
    }
}

impl<'de> Deserialize<'de> for GridColors {
    /// Reads the two greys, giving a legacy six-digit grey the alpha its level was drawn with
    /// while the shader held the opacity; an eight-digit grey keeps the alpha it names.
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let file = GridColorsFile::deserialize(deserializer)?;
        let defaults = GridColors::default();
        let read = |text: &str, level_alpha: f32| -> Result<Color32, D::Error> {
            let color = parse_hex_field(text)?;
            Ok(grid_alpha(color, level_alpha))
        };
        Ok(Self {
            minor: match file.minor {
                Some(text) => read(&text, GRID_MINOR_ALPHA_DEFAULT)?,
                None => defaults.minor,
            },
            major: match file.major {
                Some(text) => read(&text, GRID_MAJOR_ALPHA_DEFAULT)?,
                None => defaults.major,
            },
        })
    }
}

/// `color` as a grid colour: a six-digit (opaque) grey takes the historical opacity of its level,
/// any other colour keeps the alpha it carries.
fn grid_alpha(color: Color32, level_alpha: f32) -> Color32 {
    if color.a() == 255 {
        with_alpha(color, level_alpha)
    } else {
        color
    }
}

impl GridColors {
    /// The colour selected by `target`.
    pub(crate) fn get(self, target: GridColorTarget) -> Color32 {
        match target {
            GridColorTarget::Minor => self.minor,
            GridColorTarget::Major => self.major,
        }
    }

    /// Replaces the colour selected by `target`.
    pub(crate) fn set(&mut self, target: GridColorTarget, color: Color32) {
        match target {
            GridColorTarget::Minor => self.minor = color,
            GridColorTarget::Major => self.major = color,
        }
    }
}

impl Default for GridColors {
    /// Two grey levels, so the grid structure reads without competing with the
    /// scene.
    fn default() -> Self {
        Self {
            minor: DEFAULT_GRID_MINOR,
            major: DEFAULT_GRID_MAJOR,
        }
    }
}

/// The parts of the ground grid that are user settings.
///
/// Stored in the `[grid]` table of `settings.toml`: the fading distance and the two
/// greys of the lines, flattened so the table stays hand-editable
/// (`fade`, `minor`, `major`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub(crate) struct GridLook {
    /// Distance along the view at which the grid has completely faded, in world
    /// units, inside [`GRID_FADE_MIN`]..=[`GRID_FADE_MAX`].
    pub(crate) fade: f32,
    /// The two greys of the lines.
    #[serde(flatten)]
    pub(crate) colors: GridColors,
}

impl GridLook {
    /// The fading distance floored and capped into the allowed range.
    pub(crate) fn fade(self) -> f32 {
        clamp_grid_fade(self.fade)
    }
}

impl Default for GridLook {
    /// The default greys and fading distance of a fresh install.
    fn default() -> Self {
        Self {
            fade: GRID_FADE_DEFAULT,
            colors: GridColors::default(),
        }
    }
}

/// What the ground grid looks like and how it is laid out.
///
/// [`Self::colors`] and [`Self::fade`] are user settings (the `[grid]` table of
/// `settings.toml`). The visibility, the cell size and the subdivision count
/// describe the ground plane of the *model*, so they belong to the project: they
/// live in the session and will be written by `io/` with the project file instead
/// of being stored per user.
#[derive(Resource, Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub(crate) struct GridSettings {
    /// Whether the grid is drawn at all.
    pub(crate) visible: bool,
    /// Size of one minor cell in world units, inside
    /// [`GRID_SCALE_MIN`]..=[`GRID_SCALE_MAX`].
    pub(crate) scale: f32,
    /// Number of minor cells between two major lines, inside
    /// [`GRID_SUBDIVISION_MIN`]..=[`GRID_SUBDIVISION_MAX`].
    pub(crate) subdivision: u32,
    /// Distance along the view at which the grid has completely faded, in world
    /// units, inside [`GRID_FADE_MIN`]..=[`GRID_FADE_MAX`].
    pub(crate) fade: f32,
    /// Colours of the minor and the major lines.
    pub(crate) colors: GridColors,
}

impl GridSettings {
    /// Every number pulled back into its allowed range.
    ///
    /// A hand-edited file can hold a cell size of `0.0` or `nan`, so the values
    /// are clamped whenever they are read, set or applied; the shader divides by
    /// the cell size, which must never be zero.
    pub(crate) fn clamped(self) -> Self {
        Self {
            visible: self.visible,
            scale: clamp_grid_scale(self.scale),
            subdivision: clamp_grid_subdivision(self.subdivision),
            fade: clamp_grid_fade(self.fade),
            colors: self.colors,
        }
    }

    /// Size of one minor cell in world units, inside the allowed range.
    pub(crate) fn scale(self) -> f32 {
        self.clamped().scale
    }

    /// Number of minor cells between two major lines, inside the allowed range.
    pub(crate) fn subdivision(self) -> u32 {
        self.clamped().subdivision
    }

    /// Distance along the view at which the grid has completely faded, in world
    /// units, inside the allowed range.
    pub(crate) fn fade(self) -> f32 {
        self.clamped().fade
    }

    /// The user-settable part of this grid: the fading distance and the greys.
    pub(crate) fn look(self) -> GridLook {
        GridLook {
            fade: self.fade(),
            colors: self.colors,
        }
    }
}

impl Default for GridSettings {
    /// A visible grid with one-unit cells, a major line every ten cells, the
    /// default fading distance and the default colours.
    fn default() -> Self {
        Self {
            visible: true,
            scale: GRID_SCALE_DEFAULT,
            subdivision: GRID_SUBDIVISION_DEFAULT,
            fade: GRID_FADE_DEFAULT,
            colors: GridColors::default(),
        }
    }
}

/// `scale` floored and capped into [`GRID_SCALE_MIN`]..=[`GRID_SCALE_MAX`].
///
/// A non-finite value (a TOML `nan`, a mis-parsed command argument) falls back to
/// [`GRID_SCALE_DEFAULT`] instead of poisoning the whole setting.
pub(crate) fn clamp_grid_scale(scale: f32) -> f32 {
    if scale.is_finite() {
        scale.clamp(GRID_SCALE_MIN, GRID_SCALE_MAX)
    } else {
        GRID_SCALE_DEFAULT
    }
}

/// `subdivision` floored and capped into
/// [`GRID_SUBDIVISION_MIN`]..=[`GRID_SUBDIVISION_MAX`].
pub(crate) fn clamp_grid_subdivision(subdivision: u32) -> u32 {
    subdivision.clamp(GRID_SUBDIVISION_MIN, GRID_SUBDIVISION_MAX)
}

/// `fade` floored and capped into [`GRID_FADE_MIN`]..=[`GRID_FADE_MAX`].
///
/// A non-finite value falls back to [`GRID_FADE_DEFAULT`], like the other grid
/// numbers.
pub(crate) fn clamp_grid_fade(fade: f32) -> f32 {
    if fade.is_finite() {
        fade.clamp(GRID_FADE_MIN, GRID_FADE_MAX)
    } else {
        GRID_FADE_DEFAULT
    }
}

/// Whether the editing tools snap, and how close a node has to be to capture the pointer.
///
/// **Project** state, not a user setting: the snapping modes belong to the model being
/// edited, so they live in the session and are **not** written to `current.toml` - the same
/// split [`GridSettings`] uses for its project-level fields. The project document does not
/// store them yet: they start at their defaults on every launch.
///
/// `grid` lands the node tool and the beam tool on the nearest node of the ground grid.
/// `node` makes the **beam tool** capture a node instead of the ground under the pointer, so
/// a member ends exactly on a node; `radius` is how close the pointer has to be to that node's
/// marker, in screen points, and it is what the radius field of the status bar edits.
/// `middle` makes **both** creation tools capture the middle of a member within that same
/// radius, so a node can be placed exactly halfway along it - and a node placed there cuts the
/// member in two (`model node add` / `model beam add`).
/// `beam` makes both creation tools capture **any point along** a member within that radius: the
/// crosshair slides on the member, the block asks for the distance from its start (`From start`)
/// and a validated distance cuts the member where it said (`model beam split`).
/// `tangent` makes the section editor's line tool capture the **tangent point** on a circle or an
/// arc edge of the draft the pointer is near, so the edge being drawn touches it tangentially.
/// `ortho` locks the far end of a member being drawn on the `X`, `Y` or `Z` axis through its
/// first end, so the member is drawn along one of the world axes.
#[derive(Resource, Debug, Clone, Copy, PartialEq)]
pub(crate) struct SnapSettings {
    /// Whether the tools land on the nodes of the ground grid.
    pub(crate) grid: bool,
    /// Whether the beam tool snaps to the node under the pointer.
    pub(crate) node: bool,
    /// Whether the tools snap to the middle of the member under the pointer.
    pub(crate) middle: bool,
    /// Whether the tools snap to a point **along** the member under the pointer.
    pub(crate) beam: bool,
    /// Whether the section editor's line tool snaps to the tangent point of a circle or arc.
    pub(crate) tangent: bool,
    /// Whether the beam tool locks the far end of a member on an axis of the world.
    pub(crate) ortho: bool,
    /// How close the pointer has to be to a node to snap to it, in points, kept inside
    /// [`SNAP_RADIUS_MIN`]..=[`SNAP_RADIUS_MAX`].
    pub(crate) radius: f32,
}

impl SnapSettings {
    /// Every value pulled back into its allowed range.
    ///
    /// A hand-edited project or a mis-parsed argument can hold any number (even `nan`), so
    /// the radius is clamped whenever it is read, set or applied.
    pub(crate) fn clamped(self) -> Self {
        Self {
            radius: clamp_snap_radius(self.radius),
            ..self
        }
    }

    /// How close the pointer has to be to a node to snap to it, in points.
    pub(crate) fn node_radius(self) -> f32 {
        self.clamped().radius
    }
}

impl Default for SnapSettings {
    /// Every mode off, and a capture radius wide enough to aim at a marker without
    /// hunting for it.
    fn default() -> Self {
        Self {
            grid: false,
            node: false,
            middle: false,
            beam: false,
            tangent: false,
            ortho: false,
            radius: SNAP_RADIUS_DEFAULT,
        }
    }
}

/// How the vector fields of a move read the displacement the user aims.
///
/// **Project** state like [`SnapSettings`]: which input mode the user works in describes
/// the session being edited, so it lives in the session and is **not** written to
/// `current.toml`. The four modes are the three manual ones the move gesture has always
/// had - `!` polar, `@` relative, `#` absolute - plus [`Self::Auto`], which lets the
/// geometry that aimed the move pick the layout. The choice is the **default** of every
/// move (the 3D view and the section editor alike): it stays until the user changes it,
/// whatever tool is armed, and `input polar|relative|absolute|auto` - the status bar's
/// group, or the three keys while a move is in flight - is the only way it changes.
#[derive(Resource, Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum InputMode {
    /// Follow the aim geometry: `Dist`/`θ` on the free plane, deltas on a capture, one
    /// axis field under `snap ortho`.
    #[default]
    Auto,
    /// `!`: polar - `Dist` and `θ` relative to the move origin.
    Polar,
    /// `@`: a relative vector - `ΔX`/`ΔY`/`ΔZ` (or `ΔY`/`ΔZ`) from the move origin.
    Relative,
    /// `#`: the new absolute coordinates of the move origin - `X`/`Y`/`Z` (or `Y`/`Z`).
    Absolute,
}

impl InputMode {
    /// Every mode, in the order the status bar's group reads from the left.
    pub(crate) const ALL: [Self; 4] = [Self::Auto, Self::Polar, Self::Relative, Self::Absolute];

    /// The token the command line spells the mode with (`auto`, `polar`, …).
    pub(crate) fn token(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Polar => "polar",
            Self::Relative => "relative",
            Self::Absolute => "absolute",
        }
    }

    /// The mode `word` names, ignoring case; `None` for anything else.
    pub(crate) fn from_token(word: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|mode| mode.token().eq_ignore_ascii_case(word))
    }

    /// The mode `character` selects, if it is one of the three mode keys.
    ///
    /// A geometry-free symbol, like the axis letters: `!`, `@` and `#` are the same in
    /// every language and on every layout. [`Self::Auto`] has no key.
    pub(crate) fn from_key(character: char) -> Option<Self> {
        match character {
            '!' => Some(Self::Polar),
            '@' => Some(Self::Relative),
            '#' => Some(Self::Absolute),
            _ => None,
        }
    }
}

/// Smallest node-snap radius, in points.
pub(crate) const SNAP_RADIUS_MIN: f32 = 1.0;

/// Largest node-snap radius, in points.
pub(crate) const SNAP_RADIUS_MAX: f32 = 60.0;

/// Node-snap radius a session starts with, in points.
pub(crate) const SNAP_RADIUS_DEFAULT: f32 = 12.0;

/// `radius` floored and capped into [`SNAP_RADIUS_MIN`]..=[`SNAP_RADIUS_MAX`].
///
/// A non-finite value falls back to [`SNAP_RADIUS_DEFAULT`] instead of poisoning the
/// snapping mode.
pub(crate) fn clamp_snap_radius(radius: f32) -> f32 {
    if radius.is_finite() {
        radius.clamp(SNAP_RADIUS_MIN, SNAP_RADIUS_MAX)
    } else {
        SNAP_RADIUS_DEFAULT
    }
}

/// Which modelling tool is armed in the 3D view.
///
/// **Project** state like [`SnapSettings`]: which tool is in the user's hand describes
/// the session being edited, so it is not written to `current.toml`. The node tool
/// (`crate::viewport::node_tool`) is what reads it: with it armed, a click on the ground
/// plane creates a node there (`model node tool on|off|toggle`, bound to the `Nodes`
/// frame's first icon).
///
/// Only one tool is ever in the user's hand: arming [`BeamTool`] puts this one down and
/// the other way round, which the command dispatcher - the single writer - enforces.
#[derive(Resource, Debug, Clone, Copy, PartialEq, Default)]
pub(crate) struct NodeTool {
    /// Whether a click on the ground plane creates a node.
    pub(crate) armed: bool,
    /// The point the next click would use, in metres.
    ///
    /// A pointer transient of the viewport, written by the tool every frame and cleared
    /// when the tool is put down - never a command and never persisted. The creation
    /// crosshair (`crate::ui::tool_cursor`) reads it to draw itself where the node would
    /// land and to fill its three coordinate fields.
    pub(crate) cursor: Option<bevy::math::DVec3>,
    /// The middle of the member the pointer captured, in metres, while `snap middle` is on.
    ///
    /// A transient like the point above: the overlay draws a small triangle there, and the
    /// magnet carries the OS pointer onto it. It is live from the moment the tool is armed.
    pub(crate) middle: Option<bevy::math::DVec3>,
    /// The point of the member the pointer captured, while `snap beam` is on.
    ///
    /// A transient like the two above: the overlay draws the snap handle (an hourglass) there,
    /// and it is also the point the next click would use - the crosshair slides along the member.
    /// Live from the moment the tool is armed.
    pub(crate) beam_snap: Option<BeamSnap>,
}

/// The second modelling tool: the one that draws beams between two points.
///
/// Project state like [`NodeTool`], and its sibling resource: `model beam tool
/// on|off|toggle` switches it, the beam tool (`crate::viewport::beam_tool`) reads it and
/// the `Beams` frame's first icon shows it. With it armed, the creation crosshair places the
/// two ends of a member - and a node at any end that has none, so a member always ends on a
/// node.
#[derive(Resource, Debug, Clone, Copy, PartialEq, Default)]
pub(crate) struct BeamTool {
    /// Whether the crosshair places a member's two ends.
    pub(crate) armed: bool,
    /// The point the next validated end would use, in metres.
    ///
    /// Live from the moment the tool is armed: the node under the pointer, or the ground point
    /// under it. Written by the tool every frame and cleared when the tool is put down; the
    /// creation crosshair (`crate::ui::tool_cursor`) reads it to draw itself, to fill its three
    /// coordinate fields and to place the end.
    pub(crate) cursor: Option<bevy::math::DVec3>,
    /// The node the pointer is snapped to, in metres, while `snap node` is on.
    ///
    /// The magnet, and what the overlay rings: it is live as soon as the beam tool is armed - so
    /// the user sees where an end will land - and it follows the pointer until the tool is put
    /// down. A transient like the point above, written by the tool every frame.
    pub(crate) snap: Option<bevy::math::DVec3>,
    /// The middle of the member the pointer captured, in metres, while `snap middle` is on.
    ///
    /// The other capture of the tool, and the sibling of [`Self::snap`]: the overlay draws a
    /// small triangle there and the magnet carries the OS pointer onto it, so the end lands
    /// exactly halfway along the member. A transient, written by the tool every frame.
    pub(crate) middle: Option<bevy::math::DVec3>,
    /// The point of the member the pointer captured, while `snap beam` is on.
    ///
    /// The third capture: the overlay draws the snap handle (an hourglass) there, the crosshair
    /// slides along the member, and the block asks for the distance from its start. A transient,
    /// written by the tool every frame.
    pub(crate) beam_snap: Option<BeamSnap>,
    /// The member the creation crosshair is drawing, in metres.
    ///
    /// Published by the crosshair (`crate::ui::tool_cursor`) while a member is half drawn, so the
    /// beam tool can draw it as a translucent **ghost** between its two ends - the member as it
    /// will look, before it exists. `None` while nothing is being drawn. A transient like the
    /// point above: never persisted, never undoable.
    pub(crate) ghost: Option<GhostMember>,
}

/// The two ends of a member being drawn, in metres.
///
/// The creation crosshair publishes it in [`BeamTool::ghost`]: the first end the user placed and
/// the point the next click would use - or the point the crosshair was frozen on while the pointer
/// was away from the 3D view, so the ghost never blinks out during a pause.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct GhostMember {
    /// The end the user placed, in metres.
    pub(crate) from: bevy::math::DVec3,
    /// The end the next click would use, in metres.
    pub(crate) to: bevy::math::DVec3,
}

/// A point of a member the beam snapping captured, with the member it belongs to.
///
/// The point is the one the crosshair stands on - the point of the member nearest the pointer,
/// clamped to its two ends - so the crosshair slides **along** the member while the capture
/// holds. The two ends are carried too, because the crosshair needs the member's direction to
/// turn a distance typed into the `From start` field back into a point, and the command needs the
/// id to queue the cut. A transient: never persisted, never undoable.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct BeamSnap {
    /// The member the point was captured on.
    pub(crate) beam: BeamId,
    /// The start of the member, in metres - the origin the distance is measured from.
    pub(crate) start: bevy::math::DVec3,
    /// The end of the member, in metres.
    pub(crate) end: bevy::math::DVec3,
    /// The point of the member the pointer captured, in metres.
    pub(crate) point: bevy::math::DVec3,
}

impl BeamSnap {
    /// The length of the member the point was captured on, in metres.
    pub(crate) fn length(self) -> f64 {
        (self.end - self.start).length()
    }

    /// The distance of the captured point from the start of the member, in metres.
    pub(crate) fn distance(self) -> f64 {
        (self.point - self.start).length()
    }

    /// The point of the member `distance` metres from its start; `None` while what was typed is
    /// past either end of the member.
    ///
    /// One implementation for the two halves of the same answer: the block reads the distance it
    /// places with, and the validation tests whether it is inside the member.
    pub(crate) fn point_at(self, distance: f64) -> Option<bevy::math::DVec3> {
        let length = self.length();
        if !(0.0..=length).contains(&distance) || length <= f64::EPSILON {
            return None;
        }
        Beam::point_at(self.start, self.end, distance)
    }
}

/// Length unit the model is displayed and edited in.
///
/// This is **project** state, not a user setting: the unit chosen for a model
/// belongs to that model, so it lives in the session (starting at [`Self::Meter`])
/// and will be written by `io/` with the project file rather than to
/// `current.toml`. The `name` is the SI symbol, identical in every language.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum LengthUnit {
    /// Metre, the default (`m`).
    #[default]
    Meter,
    /// Centimetre (`cm`).
    Centimeter,
    /// Millimetre (`mm`).
    Millimeter,
}

impl LengthUnit {
    /// Every length unit, in the order the dialog lists them.
    pub(crate) const ALL: [Self; 3] = [Self::Meter, Self::Centimeter, Self::Millimeter];

    /// The accepted units, as an `invalid value` error lists them.
    pub(crate) const EXPECTED_NAMES: &str = "m, cm or mm";

    /// SI symbol used on the command line and in the dialog, e.g. `cm`.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Meter => "m",
            Self::Centimeter => "cm",
            Self::Millimeter => "mm",
        }
    }

    /// Parses a [`Self::name`], ignoring case.
    pub(crate) fn from_name(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|unit| unit.name().eq_ignore_ascii_case(name))
    }
}

/// Angle unit the model is displayed and edited in.
///
/// Project state like [`LengthUnit`]: it starts at [`Self::Degree`] and is saved
/// with the project file, never in `current.toml`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum AngleUnit {
    /// Degrees, the default (`deg`).
    #[default]
    Degree,
    /// Radians (`rad`).
    Radian,
}

impl AngleUnit {
    /// Every angle unit, in the order the dialog lists them.
    pub(crate) const ALL: [Self; 2] = [Self::Degree, Self::Radian];

    /// The accepted units, as an `invalid value` error lists them.
    pub(crate) const EXPECTED_NAMES: &str = "deg or rad";

    /// SI-style symbol used on the command line and in the dialog, e.g. `deg`.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Degree => "deg",
            Self::Radian => "rad",
        }
    }

    /// Parses a [`Self::name`], ignoring case.
    pub(crate) fn from_name(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|unit| unit.name().eq_ignore_ascii_case(name))
    }
}

/// Force unit the model is displayed and edited in.
///
/// Project state like [`LengthUnit`]: it starts at [`Self::KiloNewton`] and is
/// saved with the project file, never in `current.toml`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum ForceUnit {
    /// Newton (`N`).
    Newton,
    /// Decanewton (`daN`).
    DecaNewton,
    /// Kilonewton, the default (`kN`).
    #[default]
    KiloNewton,
}

impl ForceUnit {
    /// Every force unit, in the order the dialog lists them.
    pub(crate) const ALL: [Self; 3] = [Self::Newton, Self::DecaNewton, Self::KiloNewton];

    /// The accepted units, as an `invalid value` error lists them.
    pub(crate) const EXPECTED_NAMES: &str = "N, daN or kN";

    /// SI symbol used on the command line and in the dialog, e.g. `daN`.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Newton => "N",
            Self::DecaNewton => "daN",
            Self::KiloNewton => "kN",
        }
    }

    /// Parses a [`Self::name`], ignoring case.
    pub(crate) fn from_name(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|unit| unit.name().eq_ignore_ascii_case(name))
    }
}

/// Display units of the project.
///
/// This is the single owner of the model's units, and it is **project** state,
/// not a user setting: it is not reachable from [`super::persist::SettingsFile`]
/// and is never written to `current.toml`. It starts at the defaults on every
/// launch until `io/` saves it with the project file (the same split
/// [`GridSettings`] uses for its project-level fields). Units are SI internally;
/// these values only choose the display unit at the IO/UI boundaries.
#[derive(Resource, Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct UnitSettings {
    /// Length unit of the model.
    pub(crate) length: LengthUnit,
    /// Angle unit of the model.
    pub(crate) angle: AngleUnit,
    /// Force unit of the model.
    pub(crate) force: ForceUnit,
}

/// Converts an 8-bit sRGB color into a Bevy [`Color`].
///
/// The channels are read unmultiplied, so a translucent colour reaches the renderer with the
/// alpha factor its colour dialog shows.
pub(crate) fn to_color(color: Color32) -> Color {
    let [red, green, blue, alpha] = color.to_srgba_unmultiplied();
    Color::srgba_u8(red, green, blue, alpha)
}

/// Parses a `#rrggbb` or `#rrggbbaa` color; the leading `#` is optional.
///
/// One implementation of the syntax for everything that reads a color: the
/// commands, the `settings.toml` file and the color dialog all accept and print the
/// same text. Six digits are an opaque color; two extra digits carry the alpha factor.
pub(crate) fn parse_hex(text: &str) -> Option<Color32> {
    let digits = text.strip_prefix('#').unwrap_or(text);
    // Checked first so the byte slicing below can never split a character.
    if !(digits.len() == 6 || digits.len() == 8)
        || !digits.chars().all(|digit| digit.is_ascii_hexdigit())
    {
        return None;
    }

    let mut channels = [255u8; 4];
    for (index, channel) in channels.iter_mut().take(digits.len() / 2).enumerate() {
        let start = index * 2;
        *channel = u8::from_str_radix(&digits[start..start + 2], 16).ok()?;
    }
    Some(Color32::from_rgba_unmultiplied(
        channels[0],
        channels[1],
        channels[2],
        channels[3],
    ))
}

/// Formats a color as `#RRGGBB`, or `#RRGGBBAA` while it is translucent - the syntax
/// [`parse_hex`] accepts, in canonical upper case.
pub(crate) fn format_hex(color: Color32) -> String {
    let [red, green, blue, alpha] = color.to_srgba_unmultiplied();
    if alpha == 255 {
        format!("#{red:02X}{green:02X}{blue:02X}")
    } else {
        format!("#{red:02X}{green:02X}{blue:02X}{alpha:02X}")
    }
}

/// `color` with `opacity` (`0 … 1`) as its alpha, the RGB channels kept as they are.
fn with_alpha(color: Color32, opacity: f32) -> Color32 {
    let [red, green, blue, _] = color.to_srgba_unmultiplied();
    let alpha = (opacity * 255.0).round().clamp(0.0, 255.0) as u8;
    Color32::from_rgba_unmultiplied(red, green, blue, alpha)
}

/// `color` painted at the transparency a legacy `opacity` key carried.
///
/// The settings that stored the transparency apart from the colour wrote a six-digit colour and
/// an `opacity` fraction; folding it into the colour here keeps a file written before the alpha
/// factor moved into the colour looking as the user left it. A colour that already carries its
/// own alpha (`#rrggbbaa`) is never touched, so saving and reloading never compounds the two.
fn legacy_alpha(color: Color32, opacity: f32, fallback: f32) -> Color32 {
    if color.a() != 255 {
        return color;
    }
    let opacity = if opacity.is_finite() {
        opacity
    } else {
        fallback
    };
    with_alpha(color, opacity)
}

/// Parses the colour text a settings key holds, naming the value in the error.
fn parse_hex_field<E: serde::de::Error>(text: &str) -> Result<Color32, E> {
    parse_hex(text)
        .ok_or_else(|| E::custom(format!("`{text}` is not a #rrggbb or #rrggbbaa color")))
}

/// The colour a fresh group of the model is painted with - the near-white of
/// `model::group::DEFAULT_GROUP_COLOR`, so the beam ghost of an older settings file can be seeded
/// with it without this module depending on the model.
fn default_group_colour() -> Color32 {
    Color32::from_rgb(250, 250, 250)
}

/// `#RRGGBB` / `#RRGGBBAA` representation of the colors in `settings.toml`.
///
/// `Color32` only implements serde behind an egui feature this build does not
/// enable, and a four-number byte array in the file would not be editable by
/// hand anyway, so the colors are stored with the syntax the commands and the colour
/// dialog print: a value copied out of the console can be pasted into the file.
pub(crate) mod hex_color {
    use bevy_egui::egui::Color32;
    use serde::{Deserialize, Deserializer, Serializer};

    /// Writes `color` as `#RRGGBB`, or `#RRGGBBAA` while it is translucent.
    pub(crate) fn serialize<S: Serializer>(
        color: &Color32,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&super::format_hex(*color))
    }

    /// Reads a `#RRGGBB` or `#RRGGBBAA` color, rejecting anything [`super::parse_hex`] rejects.
    pub(crate) fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Color32, D::Error> {
        let text = String::deserialize(deserializer)?;
        super::parse_hex(&text).ok_or_else(|| {
            serde::de::Error::custom(format!("`{text}` is not a #rrggbb or #rrggbbaa color"))
        })
    }
}

/// Converts an 8-bit sRGB color into the linear RGBA tuple the shaders expect.
fn linear(color: Color32) -> [f32; 4] {
    let linear = to_color(color).to_linear();
    [linear.red, linear.green, linear.blue, 1.0]
}

/// Linear-space midpoint of two linear colors.
fn mix(start: [f32; 4], end: [f32; 4]) -> [f32; 4] {
    let blend = |a: f32, b: f32| (a + b) * 0.5;
    [
        blend(start[0], end[0]),
        blend(start[1], end[1]),
        blend(start[2], end[2]),
        1.0,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A gradient theme running from `start` to `end` along `direction`.
    fn gradient(start: Color32, end: Color32, direction: GradientDirection) -> BackgroundTheme {
        BackgroundTheme {
            mode: BackgroundMode::Gradient,
            color: start,
            gradient: Gradient {
                end_color: end,
                direction,
            },
        }
    }

    #[test]
    fn default_is_a_vertical_sky_to_grey_gradient() {
        let theme = BackgroundTheme::default();
        assert_eq!(theme.mode, BackgroundMode::Gradient);
        assert_eq!(theme.gradient.direction, GradientDirection::Vertical);
        // The design colors, as 8-bit sRGB.
        assert_eq!(theme.color, Color32::from_rgb(91, 158, 232));
        assert_eq!(theme.gradient.end_color, Color32::from_rgb(153, 155, 159));

        let [top_left, top_right, bottom_left, bottom_right] = theme.corners();
        assert_eq!(top_left, linear(theme.color));
        assert_eq!(top_right, linear(theme.color));
        assert_eq!(bottom_left, linear(theme.gradient.end_color));
        assert_eq!(bottom_right, linear(theme.gradient.end_color));
    }

    #[test]
    fn solid_mode_fills_all_four_corners_with_the_same_color() {
        let color = Color32::from_rgb(10, 20, 30);
        let theme = BackgroundTheme {
            mode: BackgroundMode::Solid,
            color,
            ..BackgroundTheme::default()
        };
        let [top_left, top_right, bottom_left, bottom_right] = theme.corners();
        assert_eq!(top_left, top_right);
        assert_eq!(top_left, bottom_left);
        assert_eq!(top_left, bottom_right);
        assert_eq!(top_left, linear(color));
    }

    #[test]
    fn vertical_gradient_runs_from_top_to_bottom() {
        let theme = gradient(Color32::BLACK, Color32::WHITE, GradientDirection::Vertical);
        let [top_left, top_right, bottom_left, bottom_right] = theme.corners();
        assert_eq!(top_left, top_right);
        assert_eq!(bottom_left, bottom_right);
        assert_eq!(top_left, linear(Color32::BLACK));
        assert_eq!(bottom_left, linear(Color32::WHITE));
    }

    #[test]
    fn horizontal_gradient_runs_from_left_to_right() {
        let theme = gradient(
            Color32::BLACK,
            Color32::WHITE,
            GradientDirection::Horizontal,
        );
        let [top_left, top_right, bottom_left, bottom_right] = theme.corners();
        assert_eq!(top_left, bottom_left);
        assert_eq!(top_right, bottom_right);
        assert_eq!(top_left, linear(Color32::BLACK));
        assert_eq!(top_right, linear(Color32::WHITE));
    }

    #[test]
    fn diagonal_down_puts_the_midpoint_on_the_off_corners() {
        let middle = mix(linear(Color32::BLACK), linear(Color32::WHITE));
        let theme = gradient(
            Color32::BLACK,
            Color32::WHITE,
            GradientDirection::DiagonalDown,
        );
        let [top_left, top_right, bottom_left, bottom_right] = theme.corners();
        assert_eq!(top_left, linear(Color32::BLACK));
        assert_eq!(bottom_right, linear(Color32::WHITE));
        assert_eq!(top_right, middle);
        assert_eq!(bottom_left, middle);
    }

    #[test]
    fn diagonal_up_mirrors_diagonal_down() {
        let middle = mix(linear(Color32::BLACK), linear(Color32::WHITE));
        let theme = gradient(
            Color32::BLACK,
            Color32::WHITE,
            GradientDirection::DiagonalUp,
        );
        let [top_left, top_right, bottom_left, bottom_right] = theme.corners();
        // The blend starts at the top-right corner and ends at the bottom-left.
        assert_eq!(top_right, linear(Color32::BLACK));
        assert_eq!(bottom_left, linear(Color32::WHITE));
        assert_eq!(top_left, middle);
        assert_eq!(bottom_right, middle);
    }

    #[test]
    fn linear_conversion_maps_the_srgb_extremes_to_the_unit_range() {
        assert_eq!(linear(Color32::WHITE), [1.0, 1.0, 1.0, 1.0]);
        assert_eq!(linear(Color32::BLACK), [0.0, 0.0, 0.0, 1.0]);
    }

    #[test]
    fn clear_color_follows_the_background_start_color() {
        let color = Color32::from_rgb(1, 2, 3);
        let colors = GuiColors {
            background: BackgroundTheme {
                mode: BackgroundMode::Gradient,
                color,
                ..BackgroundTheme::default()
            },
            ..GuiColors::default()
        };
        assert_eq!(colors.clear_color().0, to_color(color));
    }

    #[test]
    fn gradient_direction_names_round_trip() {
        for direction in GradientDirection::ALL {
            assert_eq!(
                GradientDirection::from_name(direction.name()),
                Some(direction)
            );
        }
        // Parsing ignores case and rejects everything else.
        assert_eq!(
            GradientDirection::from_name("DIAGONAL-DOWN"),
            Some(GradientDirection::DiagonalDown)
        );
        assert_eq!(GradientDirection::from_name("diagonal"), None);
    }

    #[test]
    fn gradient_direction_names_are_unique() {
        for direction in GradientDirection::ALL {
            let duplicates = GradientDirection::ALL
                .iter()
                .filter(|other| other.name() == direction.name())
                .count();
            assert_eq!(duplicates, 1, "name {:?} is not unique", direction);
        }
    }

    #[test]
    fn dock_sides_round_trip_and_cover_both_axes() {
        for side in DockSide::ALL {
            assert_eq!(DockSide::from_name(side.name()), Some(side));
        }
        assert_eq!(DockSide::from_name("LEFT"), Some(DockSide::Left));
        assert_eq!(DockSide::from_name("middle"), None);

        // Top/bottom panels grow vertically, left/right panels horizontally.
        assert_eq!(DockSide::Bottom.axis(), 1);
        assert_eq!(DockSide::Top.axis(), 1);
        assert_eq!(DockSide::Left.axis(), 0);
        assert_eq!(DockSide::Right.axis(), 0);
    }

    #[test]
    fn navigation_styles_round_trip_and_default_to_blender() {
        for style in NavigationStyle::ALL {
            assert_eq!(NavigationStyle::from_name(style.name()), Some(style));
        }
        // Parsing ignores case and rejects everything else.
        assert_eq!(
            NavigationStyle::from_name("BLENDER"),
            Some(NavigationStyle::Blender)
        );
        assert_eq!(
            NavigationStyle::from_name("AUTOCAD"),
            Some(NavigationStyle::AutoCad)
        );
        assert_eq!(NavigationStyle::from_name("blend"), None);

        // Blender is the default: a fresh settings file (or a missing
        // `navigation` key) opens on the Blender chords.
        assert_eq!(NavigationStyle::default(), NavigationStyle::Blender);

        // Same order the `View control` tab lists them in: AutoCAD right after
        // Blender.
        assert_eq!(
            NavigationStyle::ALL.map(NavigationStyle::name),
            ["blender", "autocad", "maya", "viewer"]
        );
    }

    #[test]
    fn navigation_style_names_match_their_persisted_form() {
        /// The one key `settings.toml` stores the style under.
        #[derive(Serialize, Deserialize)]
        struct Wrapper {
            navigation: NavigationStyle,
        }

        for style in NavigationStyle::ALL {
            let text = toml::to_string(&Wrapper { navigation: style })
                .expect("a navigation style is serializable");
            // The file spelling is the command-line name, not a kebab-case one.
            assert!(
                text.contains(&format!("navigation = \"{}\"", style.name())),
                "{style:?} was stored as {text}"
            );

            let read: Wrapper = toml::from_str(&text).expect("the written style is readable");
            assert_eq!(read.navigation, style, "{style:?} did not round trip");
        }
    }

    #[test]
    fn the_expected_names_list_the_styles_in_order() {
        let names = NavigationStyle::ALL.map(NavigationStyle::name);
        let (last, first) = names.split_last().expect("there is at least one style");
        assert_eq!(
            NavigationStyle::EXPECTED_NAMES,
            format!("{} or {last}", first.join(", "))
        );
    }

    #[test]
    fn navigation_style_names_are_unique() {
        for style in NavigationStyle::ALL {
            let duplicates = NavigationStyle::ALL
                .iter()
                .filter(|other| other.name() == style.name())
                .count();
            assert_eq!(duplicates, 1, "name {:?} is not unique", style);
        }
    }

    #[test]
    fn console_edge_is_the_midpoint_of_the_palette() {
        let palette = ConsolePalette {
            background: Color32::from_rgb(0, 100, 200),
            text: Color32::from_rgb(200, 100, 0),
        };
        assert_eq!(palette.edge(), Color32::from_rgb(100, 100, 100));

        // The default palette keeps a dark background and a readable edge.
        let default = ConsolePalette::default();
        assert_eq!(default.background, Color32::from_rgb(18, 18, 20));
        assert_eq!(default.text, Color32::from_rgb(127, 235, 128));
        assert_eq!(default.edge(), Color32::from_rgb(72, 126, 74));
    }

    #[test]
    fn console_layout_starts_visible_at_the_bottom_edge() {
        let layout = ConsoleLayout::default();
        assert!(layout.visible);
        assert_eq!(layout.dock, DockSide::Bottom);
        assert_eq!(layout.size, CONSOLE_DEFAULT_SIZE);
        assert!(layout.size >= CONSOLE_MIN_SIZE);
    }

    #[test]
    fn the_tool_bar_starts_visible_and_docked_right_on_geometry() {
        let layout = SidebarLayout::default();
        assert!(layout.visible);
        assert_eq!(layout.side, SidebarSide::Right);
        assert_eq!(layout.tab, SidebarTab::Geometry);
        assert_eq!(layout.width(), SIDEBAR_WIDTH_DEFAULT);
        // The default width is a usable one, not just a number.
        assert!(layout.width() >= SIDEBAR_WIDTH_MIN);
        assert!(layout.width() <= SIDEBAR_WIDTH_MAX);
    }

    #[test]
    fn the_properties_panel_starts_shown_on_the_nodes_sheet() {
        let layout = PropertiesLayout::default();
        // The panel lists the model the user is building, so it opens with the workspace.
        assert!(layout.visible);
        assert_eq!(layout.tab, PropertiesTab::Nodes);
        assert_eq!(layout.width(), PROPERTIES_WIDTH_DEFAULT);
        assert!(layout.width() >= PROPERTIES_WIDTH_MIN);
        assert!(layout.width() <= PROPERTIES_WIDTH_MAX);
    }

    #[test]
    fn the_properties_width_is_clamped() {
        let width = |width| {
            PropertiesLayout {
                width,
                ..PropertiesLayout::default()
            }
            .width()
        };
        assert_eq!(width(0.0), PROPERTIES_WIDTH_MIN);
        assert_eq!(width(-10.0), PROPERTIES_WIDTH_MIN);
        assert_eq!(width(5_000.0), PROPERTIES_WIDTH_MAX);
        assert_eq!(width(f32::NAN), PROPERTIES_WIDTH_DEFAULT);
        assert_eq!(width(f32::INFINITY), PROPERTIES_WIDTH_DEFAULT);
        // A value inside the range is kept as it is.
        assert_eq!(width(420.0), 420.0);
    }

    #[test]
    fn the_tool_bar_width_is_clamped() {
        let clamp = |width| {
            SidebarLayout {
                width,
                ..SidebarLayout::default()
            }
            .width()
        };
        assert_eq!(clamp(1.0), SIDEBAR_WIDTH_MIN);
        assert_eq!(clamp(10_000.0), SIDEBAR_WIDTH_MAX);
        assert_eq!(clamp(320.0), 320.0);
        // A hand-edited `nan` falls back to the default instead of poisoning the
        // layout (the panel divides by the width).
        assert_eq!(clamp(f32::NAN), SIDEBAR_WIDTH_DEFAULT);
        assert_eq!(clamp(f32::INFINITY), SIDEBAR_WIDTH_DEFAULT);
    }

    #[test]
    fn sidebar_sides_round_trip_and_are_the_two_vertical_edges() {
        for side in SidebarSide::ALL {
            assert_eq!(SidebarSide::from_name(side.name()), Some(side));
        }
        assert_eq!(SidebarSide::from_name("RIGHT"), Some(SidebarSide::Right));
        // The bar is a column, so the horizontal edges are not sides of it.
        assert_eq!(SidebarSide::from_name("top"), None);
        assert_eq!(SidebarSide::from_name("bottom"), None);

        // The error text lists exactly the accepted sides, in order.
        let names = SidebarSide::ALL.map(SidebarSide::name);
        let (last, first) = names.split_last().expect("there is at least one side");
        assert_eq!(
            SidebarSide::EXPECTED_NAMES,
            format!("{} or {last}", first.join(", "))
        );
    }

    #[test]
    fn sidebar_tabs_round_trip_and_are_listed_in_the_bar_order() {
        for tab in SidebarTab::ALL {
            assert_eq!(SidebarTab::from_name(tab.name()), Some(tab));
        }
        assert_eq!(
            SidebarTab::from_name("MATERIALS"),
            Some(SidebarTab::Materials)
        );
        assert_eq!(SidebarTab::from_name("mesh"), None);

        // The order the icons are stacked in is the order the reference lists.
        assert_eq!(
            SidebarTab::ALL.map(SidebarTab::name),
            [
                "geometry",
                "transform",
                "materials",
                "sections",
                "joints",
                "supports",
                "loads"
            ]
        );
        let names = SidebarTab::ALL.map(SidebarTab::name);
        let (last, first) = names.split_last().expect("there is at least one tab");
        assert_eq!(
            SidebarTab::EXPECTED_NAMES,
            format!("{} or {last}", first.join(", "))
        );

        // Every tab has its own name, so a command names exactly one of them.
        for tab in SidebarTab::ALL {
            let duplicates = SidebarTab::ALL
                .iter()
                .filter(|other| other.name() == tab.name())
                .count();
            assert_eq!(duplicates, 1, "name {:?} is not unique", tab);
        }
    }

    #[test]
    fn a_tool_bar_layout_round_trips_through_a_settings_table() {
        let layout = SidebarLayout {
            visible: false,
            side: SidebarSide::Right,
            tab: SidebarTab::Loads,
            width: 360.0,
        };
        let text = toml::to_string(&layout).expect("a layout is serializable");
        // The tab and the side are stored by name, like every other setting.
        assert!(text.contains("side = \"right\""), "{text}");
        assert!(text.contains("tab = \"loads\""), "{text}");

        let read: SidebarLayout = toml::from_str(&text).expect("the written layout is readable");
        assert_eq!(read, layout);
    }

    #[test]
    fn font_settings_default_to_the_body_size_and_clamp() {
        let default = FontSettings::default();
        assert_eq!(default.menu(), FONT_SIZE_DEFAULT);
        assert_eq!(default.console(), FONT_SIZE_DEFAULT);
        assert_eq!(default.menu_scale(), 1.0);

        // The two sizes are independent and share the same limits.
        let custom = FontSettings {
            menu: 26.0,
            console: 9.0,
        };
        assert_eq!(custom.menu(), 26.0);
        assert_eq!(custom.console(), 9.0);
        assert!((custom.menu_scale() - 2.0).abs() < f32::EPSILON);

        // Out-of-range sizes are pulled back into the range, field by field.
        let mixed = FontSettings {
            menu: 1.0,
            console: 999.0,
        };
        assert_eq!(mixed.menu(), FONT_SIZE_MIN);
        assert_eq!(mixed.console(), FONT_SIZE_MAX);

        // A non-finite size falls back to the default without touching the other.
        let broken = FontSettings {
            menu: f32::NAN,
            console: 20.0,
        };
        assert_eq!(
            broken.clamped(),
            FontSettings {
                menu: FONT_SIZE_DEFAULT,
                console: 20.0
            }
        );
        assert_eq!(
            clamp_font_size(f32::INFINITY),
            FONT_SIZE_DEFAULT,
            "a non-finite size falls back to the default"
        );
    }

    #[test]
    fn menu_settings_default_and_clamp_their_numbers() {
        let default = MenuSettings::default();
        assert_eq!(
            default.background,
            Color32::from_rgba_unmultiplied(0x1B, 0x1B, 0x1F, 217)
        );
        assert_eq!(default.background.a(), 217);
        assert_eq!(default.text, Color32::from_gray(235));
        assert_eq!(default.font_size(), FONT_SIZE_DEFAULT);

        // The text size is pulled into its range, with the same limits as every other text.
        assert_eq!(
            MenuSettings {
                font_size: 1.0,
                ..default
            }
            .font_size(),
            FONT_SIZE_MIN
        );
        assert_eq!(
            MenuSettings {
                font_size: 999.0,
                ..default
            }
            .font_size(),
            FONT_SIZE_MAX
        );

        // A non-finite number falls back to the default, the colours survive.
        let broken = MenuSettings {
            background: Color32::from_rgb(1, 2, 3),
            text: Color32::from_rgb(4, 5, 6),
            font_size: f32::NAN,
        };
        assert_eq!(broken.clamped().font_size(), FONT_SIZE_DEFAULT);
        assert_eq!(broken.clamped().background, Color32::from_rgb(1, 2, 3));
        assert_eq!(broken.clamped().text, Color32::from_rgb(4, 5, 6));
    }

    #[test]
    fn a_legacy_menu_opacity_key_fades_the_background_colour() {
        // `opacity` was the transparency of the background before the alpha factor moved into
        // the colour: it multiplies into a six-digit colour, and an eight-digit one is kept.
        let legacy: MenuSettings =
            toml::from_str("background = \"#102030\"\nopacity = 0.5\n").unwrap();
        assert_eq!(
            legacy.background,
            Color32::from_rgba_unmultiplied(0x10, 0x20, 0x30, 128)
        );
        assert_eq!(
            legacy.background.to_srgba_unmultiplied()[..3],
            [0x10, 0x20, 0x30]
        );
        let explicit: MenuSettings =
            toml::from_str("background = \"#10203040\"\nopacity = 0.5\n").unwrap();
        assert_eq!(
            explicit.background,
            Color32::from_rgba_unmultiplied(0x10, 0x20, 0x30, 0x40)
        );
        // A non-finite legacy opacity falls back to the default transparency.
        let broken: MenuSettings =
            toml::from_str("background = \"#102030\"\nopacity = nan\n").unwrap();
        assert_eq!(broken.background.a(), 217);
    }

    #[test]
    fn gizmo_corners_round_trip_and_name_their_edges() {
        for corner in GizmoCorner::ALL {
            assert_eq!(GizmoCorner::from_name(corner.name()), Some(corner));
        }
        assert_eq!(
            GizmoCorner::from_name("BOTTOM-LEFT"),
            Some(GizmoCorner::BottomLeft)
        );
        assert_eq!(GizmoCorner::from_name("middle"), None);

        // The tab lays the corners out in a 2x2 grid, so the edges must agree.
        assert!(GizmoCorner::TopLeft.is_left() && GizmoCorner::TopLeft.is_top());
        assert!(GizmoCorner::TopRight.is_top() && !GizmoCorner::TopRight.is_left());
        assert!(GizmoCorner::BottomLeft.is_left() && !GizmoCorner::BottomLeft.is_top());
        assert!(!GizmoCorner::BottomRight.is_left() && !GizmoCorner::BottomRight.is_top());
        assert_eq!(GizmoCorner::ALL.iter().filter(|c| c.is_left()).count(), 2);
        assert_eq!(GizmoCorner::ALL.iter().filter(|c| c.is_top()).count(), 2);

        // The default keeps the gizmo in the top-right corner.
        assert_eq!(GizmoCorner::default(), GizmoCorner::TopRight);
    }

    #[test]
    fn gizmo_corner_names_are_unique_and_listed_in_order() {
        for corner in GizmoCorner::ALL {
            let duplicates = GizmoCorner::ALL
                .iter()
                .filter(|other| other.name() == corner.name())
                .count();
            assert_eq!(duplicates, 1, "name {:?} is not unique", corner);
        }

        let names = GizmoCorner::ALL.map(GizmoCorner::name);
        let (last, first) = names.split_last().expect("there is at least one corner");
        assert_eq!(
            GizmoCorner::EXPECTED_NAMES,
            format!("{} or {last}", first.join(", "))
        );
    }

    #[test]
    fn gizmo_settings_default_to_the_top_right_and_clamp_their_size() {
        let default = GizmoSettings::default();
        assert_eq!(default.corner, GizmoCorner::TopRight);
        assert_eq!(default.size(), GIZMO_SIZE_DEFAULT);

        // Out-of-range sizes are pulled back into the range.
        assert_eq!(
            GizmoSettings {
                size: 1.0,
                ..default
            }
            .size(),
            GIZMO_SIZE_MIN
        );
        assert_eq!(
            GizmoSettings {
                size: 9999.0,
                ..default
            }
            .size(),
            GIZMO_SIZE_MAX
        );
        // A non-finite size falls back to the default instead of poisoning it.
        assert_eq!(
            GizmoSettings {
                size: f32::NAN,
                ..default
            }
            .clamped(),
            GizmoSettings::default()
        );
        // The corner is never touched by a size clamp.
        let cornered = GizmoSettings {
            corner: GizmoCorner::BottomLeft,
            size: 10_000.0,
        };
        assert_eq!(cornered.clamped().corner, GizmoCorner::BottomLeft);
    }

    #[test]
    fn the_section_editor_draws_red_points_and_keeps_its_line_look() {
        let default = SectionDisplay::default();
        // A 2 mm red point marker, the near-white 1.6 pt line the editor has always drawn and
        // a thin red ring 8 pt beyond a point that is still open.
        assert_eq!(default.point_size(), SECTION_POINT_SIZE_DEFAULT);
        assert_eq!(default.point_size(), 2.0);
        assert_eq!(default.point_color(), Color32::from_rgb(0xE1, 0x55, 0x55));
        assert_eq!(default.line_width(), SECTION_LINE_WIDTH_DEFAULT);
        assert_eq!(default.line_width(), 1.6);
        assert_eq!(default.line_color(), Color32::from_rgb(0xFA, 0xFA, 0xFA));
        assert_eq!(default.ring_diameter(), SECTION_RING_DIAMETER_DEFAULT);
        assert_eq!(default.ring_diameter(), 8.0);
        assert_eq!(default.ring_color(), Color32::from_rgb(0xE1, 0x55, 0x55));
        assert_eq!(default.fill_color(), SECTION_FILL_COLOR_DEFAULT);
        // The highlight is the bright green at the 0.40 alpha it has always been filled with.
        assert_eq!(default.fill_color().a(), 102);
        assert_eq!(default.mesh_color(), SECTION_MESH_COLOR_DEFAULT);
        assert_eq!(default.mesh_color(), Color32::from_rgb(0x4C, 0xF0, 0x50));
        // A construction object starts lighter than the outline: thinner, a muted grey, dashed.
        assert_eq!(
            default.construction_width(),
            SECTION_CONSTRUCTION_WIDTH_DEFAULT
        );
        assert!(default.construction_width() < default.line_width());
        assert_eq!(
            default.construction_color(),
            SECTION_CONSTRUCTION_COLOR_DEFAULT
        );
        assert_eq!(default.construction_style(), ConstructionStyle::Dashed);
        // Its thickness follows the same clamp rule as the line's.
        let built = |construction_width: f32| SectionDisplay {
            construction_width,
            ..default
        };
        assert_eq!(
            built(-4.0).construction_width(),
            SECTION_CONSTRUCTION_WIDTH_MIN
        );
        assert_eq!(
            built(400.0).construction_width(),
            SECTION_CONSTRUCTION_WIDTH_MAX
        );
        assert_eq!(
            built(f32::NAN).construction_width(),
            SECTION_CONSTRUCTION_WIDTH_DEFAULT
        );
        // Every line type names itself back, in the order the combo shares: solid, dashed, dotted.
        assert_eq!(
            ConstructionStyle::ALL.map(ConstructionStyle::name),
            ["solid", "dashed", "dotted"]
        );
        for style in ConstructionStyle::ALL {
            assert_eq!(ConstructionStyle::from_name(style.name()), Some(style));
        }
        assert_eq!(ConstructionStyle::from_name("wavy"), None);

        // Out-of-range values are pulled back in; `0` is allowed - that is how a user hides
        // the point markers or the ring without losing the geometry.
        let sized = |point_size: f32, line_width: f32, ring_diameter: f32| SectionDisplay {
            point_size,
            line_width,
            ring_diameter,
            ..default
        };
        assert_eq!(sized(-4.0, -4.0, -4.0).clamped().point_size(), 0.0);
        assert_eq!(sized(-4.0, -4.0, -4.0).clamped().line_width(), 0.0);
        assert_eq!(sized(-4.0, -4.0, -4.0).clamped().ring_diameter(), 0.0);
        assert_eq!(
            sized(400.0, 400.0, 400.0).point_size(),
            SECTION_POINT_SIZE_MAX
        );
        assert_eq!(
            sized(400.0, 400.0, 400.0).line_width(),
            SECTION_LINE_WIDTH_MAX
        );
        assert_eq!(
            sized(400.0, 400.0, 400.0).ring_diameter(),
            HIGHLIGHT_DIAMETER_MAX
        );

        // A non-finite value falls back instead of poisoning the setting; a colour is never
        // touched by a size clamp. The ring reuses the node rings' rule, so a `nan` diameter
        // falls back to no ring at all.
        let corrupt = sized(f32::NAN, f32::NAN, f32::NAN).clamped();
        assert_eq!(corrupt.point_size(), SECTION_POINT_SIZE_DEFAULT);
        assert_eq!(corrupt.line_width(), SECTION_LINE_WIDTH_DEFAULT);
        assert_eq!(corrupt.ring_diameter(), HIGHLIGHT_DIAMETER_MIN);
        let green = SectionDisplay {
            point_size: f32::INFINITY,
            line_color: Color32::from_rgb(0x00, 0xFF, 0x00),
            ..default
        };
        assert_eq!(green.point_size(), SECTION_POINT_SIZE_DEFAULT);
        assert_eq!(green.line_color(), Color32::from_rgb(0x00, 0xFF, 0x00));

        // A colour is never touched by a size clamp - the fill's transparency is its alpha
        // factor, so it survives a non-finite size too.
        let tinted = SectionDisplay {
            fill_color: Color32::from_rgba_unmultiplied(0x00, 0xFF, 0x00, 0x40),
            point_size: f32::INFINITY,
            ..default
        };
        assert_eq!(
            tinted.fill_color(),
            Color32::from_rgba_unmultiplied(0x00, 0xFF, 0x00, 0x40)
        );
        assert_eq!(tinted.fill_color().a(), 0x40);
    }

    #[test]
    fn node_markers_default_to_a_small_red_brand_and_clamp_their_size() {
        let default = NodeDisplay::default();
        assert_eq!(default.size(), NODE_SIZE_DEFAULT);
        // A 2.5 cm brand is a 1.25 cm-radius sphere: a point on the model, in the soft
        // red the markers are painted with.
        assert!((default.radius() - 0.0125).abs() < 1e-6);
        assert_eq!(default.color(), NODE_COLOR_DEFAULT);

        // Out-of-range sizes are pulled back into the range; `0` is allowed - that is
        // how the markers are hidden.
        let sized = |size: f32| NodeDisplay { size, ..default };
        assert_eq!(
            sized(-3.0).size(),
            NODE_SIZE_MIN,
            "a negative size is a hidden marker, not a mirror image"
        );
        assert_eq!(sized(0.0).radius(), 0.0);
        assert_eq!(sized(40.0).size(), NODE_SIZE_MAX);
        assert_eq!(sized(4.0).radius(), 0.02);

        // A non-finite size falls back to the default instead of poisoning it.
        assert_eq!(sized(f32::NAN).clamped(), NodeDisplay::default());
        assert_eq!(sized(f32::INFINITY).size(), NODE_SIZE_DEFAULT);

        // The colour is never touched by the size clamp: one colour is every marker's.
        let green = NodeDisplay {
            size: 10_000.0,
            color: Color32::from_rgb(0x00, 0xFF, 0x00),
            ..default
        };
        assert_eq!(green.clamped().color(), Color32::from_rgb(0x00, 0xFF, 0x00));
    }

    #[test]
    fn the_creation_crosshair_defaults_and_clamps_its_two_sizes() {
        let default = CursorDisplay::default();
        assert_eq!(default.size(), CURSOR_SIZE_DEFAULT);
        assert_eq!(default.half_span(), 12.0);
        assert_eq!(default.color(), CURSOR_COLOR_DEFAULT);
        assert_eq!(default.text_size(), CURSOR_TEXT_SIZE_DEFAULT);
        assert_eq!(default.text_color(), CURSOR_TEXT_COLOR_DEFAULT);

        // Out-of-range sizes are pulled back into their ranges.
        let sized = |size: f32, text_size: f32| CursorDisplay {
            size,
            text_size,
            ..default
        };
        assert_eq!(sized(1.0, 1.0).size(), CURSOR_SIZE_MIN);
        assert_eq!(sized(1.0, 1.0).text_size(), CURSOR_TEXT_SIZE_MIN);
        assert_eq!(sized(9_999.0, 9_999.0).size(), CURSOR_SIZE_MAX);
        assert_eq!(sized(9_999.0, 9_999.0).text_size(), CURSOR_TEXT_SIZE_MAX);

        // A non-finite value falls back to the default instead of poisoning it.
        assert_eq!(
            sized(f32::NAN, f32::NAN).clamped(),
            CursorDisplay::default()
        );
        assert_eq!(
            sized(f32::INFINITY, f32::INFINITY).size(),
            CURSOR_SIZE_DEFAULT
        );

        // The colours are never touched by the size clamps.
        let painted = CursorDisplay {
            size: 10_000.0,
            color: Color32::from_rgb(0x00, 0xFF, 0x00),
            text_size: 0.0,
            text_color: Color32::from_rgb(0x00, 0x00, 0xFF),
            ..default
        };
        assert_eq!(
            painted.clamped().color(),
            Color32::from_rgb(0x00, 0xFF, 0x00)
        );
        assert_eq!(
            painted.clamped().text_color(),
            Color32::from_rgb(0x00, 0x00, 0xFF)
        );
    }

    #[test]
    fn the_field_plates_carry_their_own_alpha_factors() {
        let default = CursorDisplay::default();
        assert_eq!(default.field_color(), CURSOR_FIELD_COLOR_DEFAULT);
        assert_eq!(default.locked_color(), CURSOR_LOCKED_COLOR_DEFAULT);
        // Green marks the field taking the keystrokes, red the ones already locked - each at
        // the three-quarter alpha the plates have always been drawn with.
        assert_eq!(default.field_color().a(), 191);
        assert_eq!(default.locked_color().a(), 191);
        assert_eq!(
            default.field_color().to_srgba_unmultiplied(),
            [0x00, 0xFF, 0x00, 191]
        );
        assert_eq!(
            default.locked_color().to_srgba_unmultiplied(),
            [0xFF, 0x00, 0x00, 191]
        );

        // A plate can be made fully opaque - the alpha is part of the colour.
        let opaque = CursorDisplay {
            field_color: Color32::from_rgb(0x00, 0xFF, 0x00),
            ..default
        };
        assert_eq!(opaque.field_color().a(), 255);
    }

    #[test]
    fn a_settings_table_without_the_crosshair_keys_keeps_the_default_colours() {
        // A file written before the crosshair existed: the numbers fall back to the defaults and
        // the colours must not come back transparent - that would draw an invisible crosshair.
        let display: CursorDisplay = toml::from_str("").expect("the defaults cover every key");
        assert_eq!(display, CursorDisplay::default());
        assert_eq!(display.color().a(), 255);
        assert_eq!(display.text_color().a(), 255);
        assert_eq!(display.field_color().a(), 191);
        assert_eq!(display.locked_color().a(), 191);
    }

    #[test]
    fn the_selection_window_defaults_to_green_and_blue_at_a_fifth_opacity() {
        let default = SelectionWindowDisplay::default();
        assert_eq!(
            default.crossing_color(),
            SELECTION_WINDOW_CROSSING_COLOR_DEFAULT
        );
        assert_eq!(default.window_color(), SELECTION_WINDOW_COLOR_DEFAULT);
        // The pointer moving left is the crossing selection: light green.
        assert_eq!(
            default.crossing_color(),
            Color32::from_rgb(0x90, 0xEE, 0x90)
        );
        // ... and moving right is the enclosing one: light blue.
        assert_eq!(default.window_color(), Color32::from_rgb(0xAD, 0xD8, 0xE6));
        // Each fill is its outline's colour at a fifth alpha (0.2 -> 51).
        assert_eq!(
            default.crossing_fill(),
            Color32::from_rgba_unmultiplied(0x90, 0xEE, 0x90, 51)
        );
        assert_eq!(
            default.window_fill(),
            Color32::from_rgba_unmultiplied(0xAD, 0xD8, 0xE6, 51)
        );
        assert_eq!(default.crossing_fill().a(), 51);
        assert_eq!(default.window_fill().a(), 51);
    }

    #[test]
    fn a_settings_table_without_the_selection_window_keys_keeps_the_default_colours() {
        // A file written before the selection window existed: the colours must not come back
        // transparent, or the box would be drawn invisible.
        let display: SelectionWindowDisplay =
            toml::from_str("").expect("the defaults cover every key");
        assert_eq!(display, SelectionWindowDisplay::default());
        assert_eq!(display.crossing_color().a(), 255);
        assert_eq!(display.window_color().a(), 255);
        assert_eq!(display.crossing_fill().a(), 51);
        assert_eq!(display.window_fill().a(), 51);
    }

    #[test]
    fn a_legacy_fill_opacity_key_fades_both_selection_window_fills() {
        let legacy: SelectionWindowDisplay =
            toml::from_str("crossing-color = \"#90EE90\"\nfill-opacity = 0.5\n").unwrap();
        assert_eq!(legacy.crossing_fill().a(), 128);
        assert_eq!(legacy.window_fill().a(), 128);
        // The fill is the outline's colour, not a grey of its own.
        assert_ne!(legacy.crossing_fill().r(), legacy.crossing_fill().g());
    }

    #[test]
    fn the_highlight_rings_default_and_clamp_their_extra_diameter() {
        let default = NodeDisplay::default();
        assert_eq!(default.hover_diameter(), HOVER_DIAMETER_DEFAULT);
        assert_eq!(default.hover_color(), HOVER_COLOR_DEFAULT);
        assert_eq!(default.selection_diameter(), SELECTION_DIAMETER_DEFAULT);
        assert_eq!(default.selection_color(), SELECTION_COLOR_DEFAULT);
        // A sand-gold hover ring (RGB 250/200/130) and a near-white selection ring, wider
        // than the hover one; the band drawn is half the extra diameter.
        assert_eq!(default.hover_color(), Color32::from_rgb(250, 200, 130));
        assert_eq!(
            default.selection_color(),
            Color32::from_rgb(0xFA, 0xFA, 0xFA)
        );
        assert_ne!(default.hover_color(), default.color());
        assert!(default.hover_diameter() < default.selection_diameter());

        // Out-of-range diameters are pulled back into the range, and `0` is allowed: no
        // ring band is drawn then.
        let rings = |hover: f32, selection: f32| NodeDisplay {
            hover_diameter: hover,
            selection_diameter: selection,
            ..default
        };
        assert_eq!(rings(-8.0, -8.0).hover_diameter(), HIGHLIGHT_DIAMETER_MIN);
        assert_eq!(
            rings(-8.0, -8.0).selection_diameter(),
            HIGHLIGHT_DIAMETER_MIN
        );
        assert_eq!(rings(0.0, 0.0).selection_diameter(), 0.0);
        assert_eq!(rings(999.0, 999.0).hover_diameter(), HIGHLIGHT_DIAMETER_MAX);
        assert_eq!(
            rings(999.0, 999.0).selection_diameter(),
            HIGHLIGHT_DIAMETER_MAX
        );

        // A non-finite value falls back to the minimum instead of poisoning the setting:
        // no band is drawn, which is a legal state.
        let corrupt = rings(f32::NAN, f32::NAN).clamped();
        assert_eq!(corrupt.hover_diameter(), HIGHLIGHT_DIAMETER_MIN);
        assert_eq!(corrupt.selection_diameter(), HIGHLIGHT_DIAMETER_MIN);
        assert_eq!(corrupt.size(), NODE_SIZE_DEFAULT);
        assert_eq!(
            rings(f32::INFINITY, 0.0).hover_diameter(),
            HIGHLIGHT_DIAMETER_MIN
        );
    }

    #[test]
    fn grid_color_targets_round_trip_and_are_unique() {
        for target in GridColorTarget::ALL {
            assert_eq!(GridColorTarget::from_name(target.name()), Some(target));
        }
        assert_eq!(
            GridColorTarget::from_name("MAJOR"),
            Some(GridColorTarget::Major)
        );
        assert_eq!(GridColorTarget::from_name("majorx"), None);
        assert_eq!(GridColorTarget::from_name(""), None);

        // The axis lines are fixed red/green, so they are not colour targets.
        assert_eq!(GridColorTarget::from_name("axis-x"), None);
        assert_eq!(GridColorTarget::from_name("x"), None);

        // One name per colour, so `grid color <name>` can never be ambiguous.
        for target in GridColorTarget::ALL {
            let duplicates = GridColorTarget::ALL
                .iter()
                .filter(|other| other.name() == target.name())
                .count();
            assert_eq!(duplicates, 1, "name {:?} is not unique", target);
        }

        // The error text lists exactly the names, in the same order.
        let names = GridColorTarget::ALL.map(GridColorTarget::name);
        let (last, first) = names.split_last().expect("there is at least one colour");
        assert_eq!(
            GridColorTarget::EXPECTED_NAMES,
            format!("{} or {last}", first.join(", "))
        );
    }

    #[test]
    fn grid_colors_start_with_two_distinct_greys() {
        let colors = GridColors::default();
        // The two grey levels are told apart, so the structure reads; each carries the alpha
        // factor the shader used to hold (0.35 for the minor lines, 0.6 for the major ones).
        assert_eq!(
            colors.minor,
            Color32::from_rgba_unmultiplied(100, 100, 100, 89)
        );
        assert_eq!(
            colors.major,
            Color32::from_rgba_unmultiplied(90, 90, 90, 153)
        );
        assert_eq!(colors.minor.a(), 89);
        assert_eq!(colors.major.a(), 153);
        assert_ne!(colors.minor, colors.major);
        for target in GridColorTarget::ALL {
            let color = colors.get(target);
            let duplicates = GridColorTarget::ALL
                .iter()
                .filter(|other| colors.get(**other) == color)
                .count();
            assert_eq!(duplicates, 1, "{target:?} shares its colour with another");
        }

        // Reading and writing go through the same two names.
        let mut edited = colors;
        for target in GridColorTarget::ALL {
            edited.set(target, Color32::from_rgb(1, 2, 3));
            assert_eq!(edited.get(target), Color32::from_rgb(1, 2, 3));
        }
    }

    #[test]
    fn grid_settings_default_to_one_unit_and_ten_subdivisions() {
        let default = GridSettings::default();
        assert!(default.visible);
        assert_eq!(default.scale(), GRID_SCALE_DEFAULT);
        assert_eq!(default.scale(), 1.0, "one cell is one model unit");
        assert_eq!(default.subdivision(), GRID_SUBDIVISION_DEFAULT);
        assert_eq!(default.subdivision(), 10);
        assert_eq!(default.fade(), GRID_FADE_DEFAULT);
        assert_eq!(default.fade(), 200.0);
        assert_eq!(default.colors, GridColors::default());
        // The user settings round-trip through `GridLook`.
        assert_eq!(
            default.look(),
            GridLook {
                fade: GRID_FADE_DEFAULT,
                colors: GridColors::default()
            }
        );

        // Out-of-range numbers are pulled back into their range, field by field.
        let tiny = GridSettings {
            scale: 0.0,
            subdivision: 0,
            fade: 0.0,
            ..default
        };
        assert_eq!(tiny.scale(), GRID_SCALE_MIN);
        assert_eq!(tiny.subdivision(), GRID_SUBDIVISION_MIN);
        assert_eq!(tiny.fade(), GRID_FADE_MIN);

        let huge = GridSettings {
            scale: 1.0e9,
            subdivision: 10_000,
            fade: 1.0e9,
            ..default
        };
        assert_eq!(huge.scale(), GRID_SCALE_MAX);
        assert_eq!(huge.subdivision(), GRID_SUBDIVISION_MAX);
        assert_eq!(huge.fade(), GRID_FADE_MAX);

        // A non-finite cell size or fading distance falls back to the defaults;
        // the colours and the visibility survive the clamp.
        let broken = GridSettings {
            visible: false,
            scale: f32::NAN,
            subdivision: 4,
            fade: f32::NAN,
            colors: GridColors {
                minor: Color32::from_rgb(9, 9, 9),
                ..GridColors::default()
            },
        };
        assert_eq!(broken.clamped().scale, GRID_SCALE_DEFAULT);
        assert_eq!(broken.clamped().subdivision, 4);
        assert_eq!(broken.clamped().fade, GRID_FADE_DEFAULT);
        assert_eq!(broken.clamped().colors.minor, Color32::from_rgb(9, 9, 9));
        assert!(!broken.clamped().visible);
        assert_eq!(clamp_grid_scale(f32::INFINITY), GRID_SCALE_DEFAULT);
        assert_eq!(clamp_grid_fade(f32::INFINITY), GRID_FADE_DEFAULT);
    }

    #[test]
    fn hex_colors_round_trip_in_the_command_syntax() {
        let color = Color32::from_rgb(0x12, 0xAB, 0xEF);
        assert_eq!(format_hex(color), "#12ABEF");
        assert_eq!(parse_hex(&format_hex(color)), Some(color));
        // The `#` is optional, and nothing else is accepted.
        assert_eq!(parse_hex("12abEF"), Some(color));
        for text in ["#12345", "#1234567", "#GGGGGG", "#12 456", "blue", ""] {
            assert_eq!(parse_hex(text), None, "{text} was accepted");
        }
    }

    #[test]
    fn length_units_round_trip_and_reject_junk() {
        for unit in LengthUnit::ALL {
            assert_eq!(LengthUnit::from_name(unit.name()), Some(unit));
        }
        assert_eq!(LengthUnit::from_name("CM"), Some(LengthUnit::Centimeter));
        assert_eq!(LengthUnit::from_name("metre"), None);
        assert_eq!(LengthUnit::from_name(""), None);

        // Unique symbols, so `units length <name>` is never ambiguous.
        for unit in LengthUnit::ALL {
            let duplicates = LengthUnit::ALL
                .iter()
                .filter(|other| other.name() == unit.name())
                .count();
            assert_eq!(duplicates, 1, "symbol {:?} is not unique", unit);
        }
        // The error text lists exactly the symbols, in order.
        let names = LengthUnit::ALL.map(LengthUnit::name);
        let (last, first) = names.split_last().expect("there is at least one unit");
        assert_eq!(
            LengthUnit::EXPECTED_NAMES,
            format!("{} or {last}", first.join(", "))
        );

        assert_eq!(LengthUnit::default(), LengthUnit::Meter);
    }

    #[test]
    fn angle_units_round_trip_and_reject_junk() {
        for unit in AngleUnit::ALL {
            assert_eq!(AngleUnit::from_name(unit.name()), Some(unit));
        }
        assert_eq!(AngleUnit::from_name("DEG"), Some(AngleUnit::Degree));
        assert_eq!(AngleUnit::from_name("radians"), None);

        let names = AngleUnit::ALL.map(AngleUnit::name);
        let (last, first) = names.split_last().expect("there is at least one unit");
        assert_eq!(
            AngleUnit::EXPECTED_NAMES,
            format!("{} or {last}", first.join(", "))
        );

        assert_eq!(AngleUnit::default(), AngleUnit::Degree);
    }

    #[test]
    fn force_units_round_trip_and_reject_junk() {
        for unit in ForceUnit::ALL {
            assert_eq!(ForceUnit::from_name(unit.name()), Some(unit));
        }
        // The SI spelling is kept, and the match ignores case.
        assert_eq!(ForceUnit::from_name("dan"), Some(ForceUnit::DecaNewton));
        assert_eq!(ForceUnit::from_name("KN"), Some(ForceUnit::KiloNewton));
        assert_eq!(ForceUnit::from_name("newton"), None);

        let names = ForceUnit::ALL.map(ForceUnit::name);
        let (last, first) = names.split_last().expect("there is at least one unit");
        assert_eq!(
            ForceUnit::EXPECTED_NAMES,
            format!("{} or {last}", first.join(", "))
        );

        assert_eq!(ForceUnit::default(), ForceUnit::KiloNewton);
    }

    #[test]
    fn unit_settings_default_to_m_deg_and_kn() {
        let units = UnitSettings::default();
        assert_eq!(units.length, LengthUnit::Meter);
        assert_eq!(units.angle, AngleUnit::Degree);
        assert_eq!(units.force, ForceUnit::KiloNewton);
    }

    #[test]
    fn the_snap_radius_is_kept_inside_its_band() {
        // Both modes start off, with a radius that reaches a marker without hunting for it.
        let snap = SnapSettings::default();
        assert!(!snap.grid);
        assert!(!snap.node);
        assert_eq!(snap.node_radius(), SNAP_RADIUS_DEFAULT);

        // The band is closed at both ends, and a value inside it is left alone.
        assert_eq!(clamp_snap_radius(0.0), SNAP_RADIUS_MIN);
        assert_eq!(clamp_snap_radius(1_000.0), SNAP_RADIUS_MAX);
        assert_eq!(clamp_snap_radius(12.5), 12.5);
        // A value that is not a number at all falls back to the default instead of
        // poisoning the mode.
        assert_eq!(clamp_snap_radius(f32::NAN), SNAP_RADIUS_DEFAULT);
        assert_eq!(clamp_snap_radius(f32::INFINITY), SNAP_RADIUS_DEFAULT);

        // `clamped` floors and caps a hand-edited value, and leaves the modes as they are.
        let skewed = SnapSettings {
            grid: true,
            node: true,
            ortho: true,
            radius: -4.0,
            ..SnapSettings::default()
        }
        .clamped();
        assert!(skewed.grid && skewed.node && skewed.ortho);
        assert_eq!(skewed.radius, SNAP_RADIUS_MIN);
        // Reading the radius never hands out an out-of-range number either.
        assert_eq!(skewed.node_radius(), SNAP_RADIUS_MIN);
    }

    #[test]
    fn the_middle_marker_keeps_its_size_inside_the_band() {
        // The mid handle the middle snapping draws starts at 16 points.
        let beams = BeamDisplay::default();
        assert_eq!(beams.middle_size(), BEAM_MIDDLE_SIZE_DEFAULT);
        assert_eq!(BEAM_MIDDLE_SIZE_DEFAULT, 16.0);

        // The band is closed at both ends, and a value inside it is left alone.
        let sized = |size: f32| {
            BeamDisplay {
                middle_size: size,
                ..beams
            }
            .middle_size()
        };
        assert_eq!(sized(-4.0), BEAM_MIDDLE_SIZE_MIN);
        assert_eq!(sized(1_000.0), BEAM_MIDDLE_SIZE_MAX);
        assert_eq!(sized(18.5), 18.5);
        // `0` is a size: it draws nothing, which is how the mark is turned off.
        assert_eq!(sized(0.0), 0.0);
        // A value that is not a number falls back to the default instead of poisoning the
        // drawn triangle.
        assert_eq!(sized(f32::NAN), BEAM_MIDDLE_SIZE_DEFAULT);
    }

    #[test]
    fn the_snap_handle_keeps_its_size_inside_the_band() {
        // The hourglass of the beam snapping starts at the mid handle's 16 points.
        let beams = BeamDisplay::default();
        assert_eq!(beams.snap_size(), BEAM_SNAP_SIZE_DEFAULT);
        assert_eq!(BEAM_SNAP_SIZE_DEFAULT, BEAM_MIDDLE_SIZE_DEFAULT);

        // The band is closed at both ends, and a value inside it is left alone.
        let sized = |size: f32| {
            BeamDisplay {
                snap_size: size,
                ..beams
            }
            .snap_size()
        };
        assert_eq!(sized(-4.0), BEAM_SNAP_SIZE_MIN);
        assert_eq!(sized(1_000.0), BEAM_SNAP_SIZE_MAX);
        assert_eq!(sized(18.5), 18.5);
        // `0` is a size: it draws nothing, which is how the mark is turned off.
        assert_eq!(sized(0.0), 0.0);
        // A value that is not a number falls back to the default instead of poisoning the
        // drawn hourglass.
        assert_eq!(sized(f32::NAN), BEAM_SNAP_SIZE_DEFAULT);
    }

    #[test]
    fn a_captured_member_answers_its_length_and_the_point_at_a_distance() {
        use bevy::math::DVec3;

        let snap = BeamSnap {
            beam: BeamId::new(1),
            start: DVec3::new(0.0, 0.0, 0.0),
            end: DVec3::new(4.0, 0.0, 0.0),
            point: DVec3::new(1.0, 0.0, 0.0),
        };
        assert_eq!(snap.length(), 4.0);
        assert_eq!(snap.distance(), 1.0);
        // The two ends are on the member - the command names the node that is already there - and
        // a distance past either of them is not.
        assert_eq!(snap.point_at(0.0), Some(DVec3::ZERO));
        assert_eq!(snap.point_at(4.0), Some(DVec3::new(4.0, 0.0, 0.0)));
        assert_eq!(snap.point_at(2.5), Some(DVec3::new(2.5, 0.0, 0.0)));
        assert_eq!(snap.point_at(-0.5), None);
        assert_eq!(snap.point_at(4.5), None);
        // A member collapsed to a point has no distance to walk.
        let degenerate = BeamSnap {
            end: DVec3::ZERO,
            ..snap
        };
        assert_eq!(degenerate.point_at(0.0), None);
    }

    #[test]
    fn the_two_ghosts_carry_their_own_colour_and_alpha() {
        // Neither ghost is a full object: each has a translucent colour of its own, the marker
        // red and the default group's near-white at a quarter alpha (0.25 -> 64).
        let nodes = NodeDisplay::default();
        assert_eq!(nodes.ghost_color(), NODE_GHOST_COLOR_DEFAULT);
        assert_eq!(nodes.ghost_color().a(), 64);
        let beams = BeamDisplay::default();
        assert_eq!(beams.ghost_color(), BEAM_GHOST_COLOR_DEFAULT);
        assert_eq!(beams.ghost_color().a(), 64);

        // A legacy `ghost_opacity` key is folded into a ghost that takes the marker colour - or
        // the default group colour - the way the ghosts used to be drawn.
        let legacy: NodeDisplay = toml::from_str("ghost_opacity = 0.5\n").unwrap();
        assert_eq!(
            legacy.ghost_color(),
            Color32::from_rgba_unmultiplied(0xE1, 0x55, 0x55, 128)
        );
        let legacy: BeamDisplay = toml::from_str("ghost_opacity = 0.5\n").unwrap();
        assert_eq!(
            legacy.ghost_color(),
            Color32::from_rgba_unmultiplied(0xFA, 0xFA, 0xFA, 128)
        );
        // A ghost colour written out keeps its own alpha, legacy key or not.
        let explicit: NodeDisplay =
            toml::from_str("ghost_color = \"#10203040\"\nghost_opacity = 0.5\n").unwrap();
        assert_eq!(
            explicit.ghost_color(),
            Color32::from_rgba_unmultiplied(0x10, 0x20, 0x30, 0x40)
        );
    }
}
