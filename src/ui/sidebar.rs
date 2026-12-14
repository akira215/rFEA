//! Docked tool bar: a vertical strip of icon-only tabs with a content pane.
//!
//! Blender-style, the bar is a column of square icon buttons on one vertical edge
//! of the 3D view, and the pane beside the strip shows the tool the highlighted
//! tab stands for. A tab is identified by its icon alone: the translated tab name
//! is the hover text and a click only queues `sidebar tab <name>`, so the bar has
//! no behaviour of its own.
//!
//! The glyphs are painted with egui primitives instead of being loaded from
//! `res/icons/gui/`: they have to stay crisp at any DPI and at any menu font size,
//! follow the theme colour, and cost no asset loading inside the UI pass.

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use bevy::window::RequestRedraw;
use bevy_egui::{EguiContexts, egui};

use super::app_bar::bar_height;
use super::chrome;
use super::section_view::SectionView;
use super::status_bar::status_height;
use super::tiles::PaneSlot;
use crate::app::input::UiPointerCapture;
use crate::app::settings::{
    BEAM_GIZMO_SIZE_MAX, BEAM_GIZMO_SIZE_MIN, BEAM_MIDDLE_SIZE_MAX, BEAM_MIDDLE_SIZE_MIN,
    BEAM_SIZE_MAX, BEAM_SIZE_MIN, BEAM_SNAP_SIZE_MAX, BEAM_SNAP_SIZE_MIN, BEAM_WIDTH_MAX,
    BEAM_WIDTH_MIN, BeamDisplay, BeamTool, FontSettings, GHOST_OPACITY_MAX, GHOST_OPACITY_MIN,
    GuiColors, HIGHLIGHT_DIAMETER_MAX, HIGHLIGHT_DIAMETER_MIN, NODE_SIZE_MAX, NODE_SIZE_MIN,
    NodeDisplay, NodeTool, PropertiesLayout, PropertiesTab, SECTION_LINE_WIDTH_MAX,
    SECTION_LINE_WIDTH_MIN, SECTION_POINT_SIZE_MAX, SECTION_POINT_SIZE_MIN, SIDEBAR_MAX_FRACTION,
    SIDEBAR_WIDTH_MIN, SectionDisplay, SidebarLayout, SidebarSide, SidebarTab, clamp_sidebar_width,
};
use crate::command::{
    BeamHighlight, CommandRequest, SectionMethod, SectionTool, beam_ghost_opacity_command,
    beam_gizmo_size_command, beam_highlight_color_command, beam_middle_size_command,
    beam_size_command, beam_snap_size_command, beam_width_command, node_color_command,
    node_ghost_opacity_command, node_hover_color_command, node_hover_diameter_command,
    node_selection_color_command, node_selection_diameter_command, node_size_command,
    section_line_color_command, section_line_width_command, section_point_color_command,
    section_point_size_command, section_ring_color_command, section_ring_diameter_command,
    sidebar_tab_command,
};
use crate::i18n::{Language, Translations};

/// Id of the root ui the bar is built in.
const ROOT_UI_ID: &str = "rfea_sidebar_root";

/// Space between the icons and the edges of the strip, in egui points.
const STRIP_PADDING: f32 = 3.0;

/// Space between two icons, in egui points.
const ICON_SPACING: f32 = 2.0;

/// Smallest icon box, in egui points.
const ICON_MIN: f32 = 20.0;

/// Side of the square a glyph is painted in, as a fraction of its button.
///
/// The inset keeps a margin between the glyph and the highlight of the button.
const GLYPH_FRACTION: f32 = 0.66;

/// Stroke width of the glyphs, in egui points.
const GLYPH_STROKE: f32 = 1.3;

/// Width of the drag edge line, in egui points.
const EDGE_WIDTH: f32 = 1.0;

/// Size of a tab title, as a multiple of the menu font size.
///
/// Smaller than egui's `Heading` style (1.38x the body size): a tab title labels a
/// panel, it does not title a page.
const TITLE_SCALE: f32 = 1.15;

/// Corner radius of an icon button, in egui points.
const ICON_ROUNDING: u8 = 4;

/// Space above the title of the content pane, in egui points.
const CONTENT_TOP_SPACE: f32 = 8.0;

/// Horizontal margin of the content pane, in egui points.
///
/// Keeps the pane text off the tab strip, which is flush against it so the
/// selected tab can run into the pane.
const PANE_MARGIN: i8 = 8;

/// Space between the tab title and the first frame of the `geometry` pane, in egui
/// points.
const FRAMES_TOP_GAP: f32 = 6.0;

/// Space between two frames of the `geometry` pane, in egui points.
///
/// None: the frames are one flush column, kept apart by their own 1 pt border instead of
/// by a gutter.
const FRAME_GAP: f32 = 0.0;

/// Id of the scroll area that holds the frames of the `geometry` pane.
const FRAMES_AREA_ID: &str = "rfea_sidebar_geometry_frames";

/// Side of one icon button of a tool-pane frame, in egui points.
const FRAME_ICON_BUTTON: f32 = 22.0;

/// Space between two icon buttons of a frame, in egui points.
const FRAME_ICON_SPACING: f32 = 4.0;

/// Space between the icon buttons of a frame and the fields below them, in egui points.
const FRAME_FIELD_GAP: f32 = 6.0;

/// Centimetres a drag of the size field adds or removes per point, in cm per point.
///
/// One point per tenth of a centimetre: the whole `0 … 10` range is a short drag, and
/// `Shift` gives the finer control egui already offers.
const NODE_SIZE_STEP: f64 = 0.1;

/// Unit suffix of the size field: the value it holds is in centimetres.
const NODE_SIZE_UNIT: &str = " cm";

/// The widest marker size the size field ever shows, with its unit.
///
/// The row that holds it is measured from this, so stacking it early is never wrong.
const WIDEST_SIZE: &str = "10.0 cm";

/// Points a drag of a ring-diameter field adds or removes per point.
const NODE_DIAMETER_STEP: f64 = 0.1;

/// Unit suffix of a ring-diameter field: the value it holds is in points.
const NODE_DIAMETER_UNIT: &str = " pt";

/// The widest ring diameter a field ever shows, with its unit.
const WIDEST_DIAMETER: &str = "40.0 pt";

/// The widest extra width a beam line field ever shows, with its unit.
const WIDEST_BEAM_WIDTH: &str = "20.0 pt";

/// The widest local-gizmo axis a field ever shows, with its unit.
const WIDEST_BEAM_GIZMO_SIZE: &str = "120.0 pt";

/// The widest mid handle a field ever shows, with its unit.
const WIDEST_BEAM_MIDDLE_SIZE: &str = "40.0 pt";

/// The widest snap handle a field ever shows, with its unit.
const WIDEST_BEAM_SNAP_SIZE: &str = "40.0 pt";

/// The widest opacity a ghost field ever shows: the range is `0.1 … 1`, in hundredths.
const WIDEST_OPACITY: &str = "1.00";

/// Millimetres a drag of the section point marker's `Size:` field adds or removes per point.
const SECTION_SIZE_STEP: f64 = 0.1;

/// Unit suffix of the section point marker's `Size:` field: millimetres, the section's own unit.
const SECTION_SIZE_UNIT: &str = " mm";

/// The widest section point marker the field ever shows, with its unit.
const WIDEST_SECTION_SIZE: &str = "20.0 mm";

/// The widest thickness a section line field ever shows, with its unit.
const WIDEST_SECTION_WIDTH: &str = "8.0 pt";

/// Corner radius of an icon button of a frame, in egui points.
const FRAME_ICON_ROUNDING: u8 = 4;

/// Side of the box a frame glyph is painted in, as a fraction of its button.
const FRAME_GLYPH_FRACTION: f32 = 0.68;

/// Stroke width of a frame glyph, in egui points.
const FRAME_GLYPH_STROKE: f32 = 1.3;

/// Brightness a disabled frame control's glyph keeps, as a fraction of its idle foreground.
///
/// The frames of the `sections` pane are drawn on the 3D view too, so they read as frames of
/// the pane there; only the tool that cannot act on it steps back.
const FRAME_GLYPH_DISABLED: f32 = 0.4;

/// Side of one icon box for `fonts`, in egui points.
///
/// The strip scales with the menu font size, like the application bar: a user who
/// enlarges the interface gets a bar that still reads instead of a row of dots.
pub(super) fn icon_size(fonts: FontSettings) -> f32 {
    (fonts.menu() * 1.7).max(ICON_MIN)
}

/// Width of the icon strip for `fonts`, in egui points.
///
/// Kept deliberately narrow - a column of icons, not a pane: the tab strip hugs
/// the edge of the 3D view and the content pane does the talking.
pub(super) fn strip_width(fonts: FontSettings) -> f32 {
    icon_size(fonts) + 2.0 * STRIP_PADDING
}

/// One collapsible frame of the `geometry` pane.
///
/// The frames group the editor of the tab - the nodes of the model, its members, the
/// drawing helpers and the settings of the tab - and each one is opened and closed on
/// its own. [`Self::ALL`] is the order the pane stacks them in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum GeometryFrame {
    /// The nodes of the model.
    Nodes = 0,
    /// The members of the model.
    Beams = 1,
    /// Drawing helpers of the tab.
    Helpers = 2,
    /// Settings of the tab.
    Settings = 3,
}

impl GeometryFrame {
    /// Every frame, in the order the pane stacks them.
    pub(crate) const ALL: [Self; 4] = [Self::Nodes, Self::Beams, Self::Helpers, Self::Settings];
}

/// Which frames of the `geometry` pane are open, in [`GeometryFrame::ALL`] order.
///
/// Widget-owned transient state: the frames of a tool pane are view state of the
/// panel itself, so no command sets them and they are not written to `current.toml`
/// (`.clinerules/40-command-first.md`, *allowed direct writes*).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct GeometryFrames([bool; GeometryFrame::ALL.len()]);

impl GeometryFrames {
    /// Every frame open: the pane starts with the whole tab expanded.
    fn all_open() -> Self {
        Self([true; GeometryFrame::ALL.len()])
    }

    /// Whether `frame` is open.
    pub(crate) fn is_open(self, frame: GeometryFrame) -> bool {
        self.0[frame as usize]
    }

    /// Closes `frame` if it is open and opens it if it is closed.
    pub(crate) fn toggle(&mut self, frame: GeometryFrame) {
        let open = &mut self.0[frame as usize];
        *open = !*open;
    }
}

impl Default for GeometryFrames {
    fn default() -> Self {
        Self::all_open()
    }
}

/// The collapsible frames of the `sections` pane, in the order the pane stacks them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum SectionFrame {
    /// The drawing tools of the editor's outline.
    Geometry = 0,
    /// The mesh the finished outline is triangulated into.
    Tessellation = 1,
}

impl SectionFrame {
    /// Every frame, in the order the pane stacks them.
    pub(crate) const ALL: [Self; 2] = [Self::Geometry, Self::Tessellation];

    /// The translated title of the frame.
    fn label(self, t: &Translations) -> &'static str {
        match self {
            Self::Geometry => t.section_frame_geometry,
            Self::Tessellation => t.section_frame_tessellation,
        }
    }
}

/// Which frames of the `sections` pane are open, in [`SectionFrame::ALL`] order.
///
/// The same widget-owned transient as [`GeometryFrames`]: no command sets it, so it is not
/// written to `current.toml` (`.clinerules/40-command-first.md`, *allowed direct writes*).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct SectionFrames([bool; SectionFrame::ALL.len()]);

impl SectionFrames {
    /// Every frame open: the pane starts with the whole tab expanded.
    fn all_open() -> Self {
        Self([true; SectionFrame::ALL.len()])
    }

    /// Whether `frame` is open.
    pub(crate) fn is_open(self, frame: SectionFrame) -> bool {
        self.0[frame as usize]
    }

    /// Closes `frame` if it is open and opens it if it is closed.
    pub(crate) fn toggle(&mut self, frame: SectionFrame) {
        let open = &mut self.0[frame as usize];
        *open = !*open;
    }
}

impl Default for SectionFrames {
    fn default() -> Self {
        Self::all_open()
    }
}

/// The icon-only controls of a frame of the `geometry` pane.
///
/// Each control is a mode: whether a modelling tool is armed, which sheet the properties
/// panel lists. Each is lit while its mode is on, its translated name is the hover text and a
/// click only queues the command the user could type - a frame has no behaviour of its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FrameIcon {
    /// Arms or disarms the node tool.
    NodeTool,
    /// Opens the properties panel on its `Nodes` tab.
    NodeTable,
    /// Arms or disarms the beam tool.
    BeamTool,
    /// Opens the properties panel on its `Beams` tab.
    BeamTable,
}

impl FrameIcon {
    /// The controls of the `Nodes` frame, in the order it draws them.
    pub(crate) const NODES: [Self; 2] = [Self::NodeTool, Self::NodeTable];

    /// The controls of the `Beams` frame, in the order it draws them.
    pub(crate) const BEAMS: [Self; 2] = [Self::BeamTool, Self::BeamTable];

    /// The command a click queues.
    pub(crate) fn command(self) -> &'static str {
        match self {
            Self::NodeTool => "model node tool toggle",
            Self::NodeTable => "properties tab nodes",
            Self::BeamTool => "model beam tool toggle",
            Self::BeamTable => "properties tab beams",
        }
    }

    /// The translated name of the control, drawn as its hover text.
    fn label(self, t: &Translations) -> &'static str {
        match self {
            Self::NodeTool => t.nodes_frame_tool,
            Self::NodeTable => t.nodes_frame_table,
            Self::BeamTool => t.beams_frame_tool,
            Self::BeamTable => t.beams_frame_table,
        }
    }

    /// Whether the mode this icon stands for is on.
    fn is_on(self, modes: FrameModes) -> bool {
        match self {
            Self::NodeTool => modes.node_tool,
            Self::NodeTable => {
                modes.properties.visible && modes.properties.tab == PropertiesTab::Nodes
            }
            Self::BeamTool => modes.beam_tool,
            Self::BeamTable => {
                modes.properties.visible && modes.properties.tab == PropertiesTab::Beams
            }
        }
    }
}

/// The state of the modes a frame shows.
///
/// A frame is a read-out: it draws the mode each control stands for and queues the command that
/// flips it, never the mode itself.
#[derive(Debug, Clone, Copy, Default)]
struct FrameModes {
    /// Whether the node tool is armed in the 3D view.
    node_tool: bool,
    /// Whether the beam tool is armed in the 3D view.
    beam_tool: bool,
    /// Which sheet the properties panel lists, and whether it is shown at all.
    properties: PropertiesLayout,
}

/// The values the `Nodes` frame is editing, kept across the frames of a gesture.
///
/// egui writes into a `DragValue` only on the frames it is dragged and a colour picker
/// only while it is open, so a value in flight has to live outside the resource: at rest
/// every draft is `None` and its control follows the applied value again - which is how a
/// `nodes …` line typed in the console reaches a field.
#[derive(Debug, Default)]
struct NodeDrafts {
    /// Marker diameter, in centimetres.
    size: Option<f32>,
    /// Colour every marker is painted with.
    color: Option<egui::Color32>,
    /// Extra diameter of the hover ring, in points.
    hover_diameter: Option<f32>,
    /// Colour of the hover ring.
    hover_color: Option<egui::Color32>,
    /// Extra diameter of the selection ring, in points.
    selection_diameter: Option<f32>,
    /// Colour of the selection ring and of the id beside a selected node.
    selection_color: Option<egui::Color32>,
    /// Opacity of the ghost marker the node tool previews.
    ghost_opacity: Option<f32>,
}

/// The values the `Beams` frame is editing, kept across the frames of a gesture.
///
/// The same rule as [`NodeDrafts`]: egui writes into a `DragValue` only on the frames it is
/// dragged and a colour picker only while it is open, so a value in flight lives outside the
/// resource; at rest every draft is `None` and its control follows the applied value again.
#[derive(Debug, Default)]
struct BeamDrafts {
    /// Diameter of a beam, in centimetres.
    size: Option<f32>,
    /// Extra width of the hover line, in points.
    hover_width: Option<f32>,
    /// Colour of the hover line.
    hover_color: Option<egui::Color32>,
    /// Extra width of the selection line, in points.
    selection_width: Option<f32>,
    /// Colour of the selection line and of the id beside a selected beam.
    selection_color: Option<egui::Color32>,
    /// Length of one axis of a selected beam's local gizmo, in points.
    gizmo_size: Option<f32>,
    /// Size of the mid handle the middle snapping marks a captured middle with, in points.
    middle_size: Option<f32>,
    /// Size of the snap handle the beam snapping marks a captured point with, in points.
    snap_size: Option<f32>,
    /// Opacity of the ghost member the creation crosshair previews.
    ghost_opacity: Option<f32>,
}

/// The values the `Style` group of the `sections` pane's `Geometry` frame is editing.
///
/// The same rule as [`NodeDrafts`]: egui writes into a `DragValue` only on the frames it is
/// dragged and a colour picker only while it is open, so a value in flight lives outside the
/// resource; at rest every draft is `None` and its control follows the applied `SectionDisplay`.
#[derive(Debug, Default)]
struct SectionStyleDrafts {
    /// Diameter of a draft point's marker, in millimetres.
    point_size: Option<f32>,
    /// Colour every draft point's marker is painted with.
    point_color: Option<egui::Color32>,
    /// Thickness of a drawn line, in points.
    line_width: Option<f32>,
    /// Colour every drawn line is painted with.
    line_color: Option<egui::Color32>,
    /// Extra diameter of the ring around an open point, in points.
    ring_diameter: Option<f32>,
    /// Colour of the ring around an open point.
    ring_color: Option<egui::Color32>,
}

/// Transient widget state of the bar: the width a command asked for, the rectangle
/// the last layout pass reported, which frames of the `geometry` pane are open and the
/// values the `Nodes` and `Beams` frames are editing.
#[derive(Resource, Debug, Default)]
pub(crate) struct SidebarPanel {
    /// Width the bar should enforce on the next layout pass.
    apply_width: Option<f32>,
    /// Outer rectangle the bar occupied in the last layout pass, `None` while it
    /// is hidden. The console and the orientation gizmo stay clear of it.
    rect: Option<egui::Rect>,
    /// Frames of the `geometry` pane, open or closed.
    frames: GeometryFrames,
    /// Frames of the `sections` pane, open or closed.
    section_frames: SectionFrames,
    /// Values the `Nodes` frame's controls are editing, while they are editing them.
    node_style: NodeDrafts,
    /// Values the `Beams` frame's controls are editing, while they are editing them.
    beam_style: BeamDrafts,
    /// Values the `Style` group of the `sections` pane is editing, while it is editing them.
    section_style: SectionStyleDrafts,
    /// Where the tile workspace put the pane this frame; [`PaneSlot::Unmanaged`]
    /// keeps the bar computing its own docked strip.
    pub(crate) pane: PaneSlot,
}

impl SidebarPanel {
    /// Asks the bar to take exactly `width` points on the next layout pass.
    pub(crate) fn request_width(&mut self, width: f32) {
        self.apply_width = Some(width);
    }

    /// Outer rectangle the bar took in the last layout pass.
    ///
    /// `None` while the bar is hidden, so an overlay that wants to stay clear of
    /// it knows the whole view is free.
    pub(crate) fn rect(&self) -> Option<egui::Rect> {
        self.rect
    }
}

/// The part of `area` the tool bar leaves free.
///
/// One implementation shared by the console and the orientation gizmo, so neither
/// of them ever draws under the bar. `band` is the rectangle the bar reported in
/// this pass, and it is ignored while the bar is hidden.
pub(crate) fn clear_of(
    side: SidebarSide,
    visible: bool,
    band: Option<egui::Rect>,
    area: egui::Rect,
) -> egui::Rect {
    let Some(band) = band.filter(|_| visible) else {
        return area;
    };
    let mut area = area;
    match side {
        SidebarSide::Left => area.min.x = area.min.x.max(band.max.x),
        SidebarSide::Right => area.max.x = area.max.x.min(band.min.x),
    }
    area
}

/// What the tool pane reads besides its own state: the modes its frames stand for.
///
/// Grouped into one [`SystemParam`] so the system keeps a handful of parameters - a Bevy system
/// holds at most sixteen - and the pane gains a new mode without a new argument.
#[derive(SystemParam)]
pub(crate) struct PaneModes<'w> {
    /// Whether the node tool is armed.
    tool: Res<'w, NodeTool>,
    /// Whether the beam tool is armed.
    beam_tool: Res<'w, BeamTool>,
    /// Which sheet the properties panel lists, and whether it is shown at all.
    properties: Res<'w, PropertiesLayout>,
    /// Where the tile workspace put the section editor; the section frames act only while it
    /// is the view in front (`PaneSlot::At`), never on the 3D view.
    section: Res<'w, SectionView>,
    /// How the section editor draws the draft: its points, its lines and the ring of an open
    /// point - the values the `Style` group of the `Geometry` frame edits.
    display: Res<'w, SectionDisplay>,
}

/// Draws the tool bar: the icon strip and the content pane of the highlighted tab.
///
/// The bar is built inside its own root [`egui::Ui`] on the background layer,
/// below the application bar, so it can be docked to either vertical edge without
/// fighting the menu strip for the top row.
#[allow(clippy::too_many_arguments)]
pub(crate) fn sidebar_panel(
    mut contexts: EguiContexts,
    mut layout: ResMut<SidebarLayout>,
    colors: Res<GuiColors>,
    fonts: Res<FontSettings>,
    language: Res<Language>,
    modes: PaneModes,
    nodes: Res<NodeDisplay>,
    beams: Res<BeamDisplay>,
    mut panel: ResMut<SidebarPanel>,
    mut requests: MessageWriter<CommandRequest>,
    mut redraw: MessageWriter<RequestRedraw>,
    mut capture: ResMut<UiPointerCapture>,
) {
    if !layout.visible || panel.pane == PaneSlot::Hidden {
        panel.rect = None;
        // A gesture cannot outlive the bar: the fields start from the applied values
        // when the bar comes back.
        panel.node_style = NodeDrafts::default();
        panel.beam_style = BeamDrafts::default();
        return;
    }
    let Ok(ctx) = contexts.ctx_mut() else {
        return;
    };
    let ctx = ctx.clone();
    // Only the chrome is translated; the command a click queues stays English.
    let t = language.translations();

    // The tile workspace owns the rectangle when it is running; only a bar drawn on
    // its own (a headless test, the old dock) computes the strip itself.
    let tiled = panel.pane.is_tiled();
    let strip = match panel.pane {
        PaneSlot::At(rect) => rect,
        _ => {
            // The app bar owns the top strip and the status bar the bottom one; the
            // tool bar is built in the rest of the window.
            let viewport = ctx.viewport_rect();
            egui::Rect::from_min_max(
                egui::pos2(viewport.min.x, viewport.min.y + bar_height(*fonts)),
                egui::pos2(viewport.max.x, viewport.max.y - status_height(*fonts)),
            )
        }
    };
    let columns = strip_width(*fonts);
    // A window too narrow to hold the bar is left to the 3D viewport instead of
    // squeezing a clipped strip into it.
    if strip.width() <= columns && !tiled {
        panel.rect = None;
        return;
    }
    if tiled && (strip.width() <= 1.0 || strip.height() <= 1.0) {
        panel.rect = None;
        return;
    }

    let side = layout.side;
    let active = layout.tab;
    // The panel id is per dock side: egui remembers the outer rect per id, and a
    // width from one edge is a nonsensical one for the other.
    let panel_id = egui::Id::new(("rfea_sidebar_panel", side.name()));
    let max_width = (strip.width() * SIDEBAR_MAX_FRACTION).max(SIDEBAR_WIDTH_MIN);

    let mut root = egui::Ui::new(
        ctx.clone(),
        ROOT_UI_ID.into(),
        egui::UiBuilder::new()
            .layer_id(egui::LayerId::background())
            .max_rect(strip),
    );

    // The bar paints its own surfaces - the strip is the chrome frame colour, the
    // tabs and the pane are the dialog colour - so the panel frame is only asked for
    // the pane fill, with no margin: the strip has to reach the edges of the bar. The
    // resize edge lights up to the drag edge colour, which `Panel` reads from the
    // style of the ui it is shown in.
    let chrome_colors = *colors;
    let edge = egui::Stroke::new(EDGE_WIDTH, chrome_colors.drag_edge);
    let style = root.style_mut();
    style.visuals.widgets.hovered.fg_stroke = edge;
    style.visuals.widgets.active.fg_stroke = edge;

    let mut builder = if tiled {
        // The pane rectangle is the whole bar: a left panel sized to the whole
        // width fills it, and the tile separators own resizing.
        egui::Panel::left(panel_id)
            .exact_size(strip.width())
            .resizable(false)
    } else {
        match side {
            SidebarSide::Left => egui::Panel::left(panel_id),
            SidebarSide::Right => egui::Panel::right(panel_id),
        }
        .resizable(true)
        .default_size(layout.width())
        .size_range(SIDEBAR_WIDTH_MIN..=max_width)
    }
    .frame(
        egui::Frame::NONE
            .fill(chrome_colors.background_dialog)
            .inner_margin(egui::Margin::ZERO),
    );
    if let Some(width) = panel.apply_width.take() {
        // A tiled pane takes its size from the tree, not from the bar request.
        if !tiled {
            // A width command can name more than a narrow window can hold.
            builder = builder.exact_size(width.min(max_width));
        }
    }

    // Filled inside the closure; sent once the egui pass is over, so the bar only
    // ever queues the command the user could have typed.
    let mut clicked: Option<SidebarTab> = None;
    // A frame of the pane is view state of the panel, so the click is applied to
    // `SidebarPanel` below instead of queueing a command.
    let mut toggled: Option<PaneToggle> = None;
    // The lines the controls of the pane queue: a commit is one command, so they are
    // collected here and sent after the pass.
    let mut queued: Vec<String> = Vec::new();
    // One mutable view of the panel for this pass: the drafts of the `Nodes` frame are
    // borrowed field by field, which `ResMut`'s deref cannot hand out separately.
    let panel = &mut *panel;
    let frames = panel.frames;
    let node_style = &mut panel.node_style;
    let beam_style = &mut panel.beam_style;
    let section_style = &mut panel.section_style;
    let section_frames = &mut panel.section_frames;
    // The section frames act on the section editor, so they are usable only while it is
    // the view in front: `publish_slots` hid its pane when the 3D view took the workspace.
    let section_active = matches!(modes.section.pane, PaneSlot::At(_));
    let response = builder.show(&mut root, |ui| {
        // `Frame::show` returns the rect of what it *contains*, so a bar whose
        // content is narrower than the panel reports a smaller rect than it
        // occupies - and the width written back below would shrink the panel to
        // its minimum, one frame after every drag. Filling the panel first makes
        // the reported rect the panel's own (and lets the pane use its width).
        ui.set_min_size(ui.available_size());
        // No gutter between the two columns: the selected tab has to run straight
        // into the pane.
        ui.spacing_mut().item_spacing.x = 0.0;
        ui.horizontal_top(|ui| {
            ui.allocate_ui_with_layout(
                egui::vec2(columns, ui.available_height()),
                egui::Layout::top_down(egui::Align::Center),
                |ui| {
                    // The strip is the chrome frame surface; the tabs and the pane
                    // next to it are the dialog colour.
                    ui.painter().rect_filled(
                        ui.max_rect(),
                        egui::CornerRadius::ZERO,
                        chrome_colors.background_frame,
                    );
                    clicked = icon_strip(ui, *fonts, active, t, chrome_colors);
                },
            );
            // The pane is a column of its own: it takes the room the strip left, so
            // the title stays inside the bar, with a margin that keeps it off the
            // tab strip.
            ui.allocate_ui_with_layout(
                ui.available_size(),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    egui::Frame::NONE
                        .inner_margin(egui::Margin::symmetric(PANE_MARGIN, 0))
                        .show(ui, |ui| {
                            let mut pane = PaneData {
                                frames,
                                section_frames,
                                section_active,
                                section_tool: modes.section.armed(),
                                tool: *modes.tool,
                                beam_tool: *modes.beam_tool,
                                properties: *modes.properties,
                                nodes: *nodes,
                                beams: *beams,
                                section_display: *modes.display,
                                node_style,
                                beam_style,
                                section_style,
                                t,
                                colors: chrome_colors,
                                commands: &mut queued,
                            };
                            toggled = tab_content(ui, active, *fonts, &mut pane);
                        });
                },
            );
        });
    });

    if let Some(tab) = clicked {
        requests.write(CommandRequest::new(sidebar_tab_command(tab)));
    }

    // One commit in the pane is one command, so the log and the undo history record
    // the edit once - exactly as if the line had been typed.
    for line in queued {
        requests.write(CommandRequest::new(line));
    }

    // Opening or closing a frame is a widget-owned transient: the panel writes it
    // itself and asks for the redraw that shows it, one frame later at most.
    if let Some(toggle) = toggled {
        match toggle {
            PaneToggle::Geometry(frame) => panel.frames.toggle(frame),
            PaneToggle::Section(frame) => panel.section_frames.toggle(frame),
        }
        redraw.write(RequestRedraw);
    }

    // Mirror the width the user dragged back into the layout, so a later
    // `sidebar width` command and a redock both start from the real value.
    //
    // Only a gesture writes it: `Panel::default_size` is laid out slightly wider
    // than the rect `show` reports, so mirroring the measured width on every pass
    // would shrink the bar by that margin per frame - and the width is persisted,
    // which would make the shrinkage permanent.
    let outer = response.response.rect;
    let actual = outer.width();
    let dragging = ctx.input(|input| input.pointer.any_down());
    // A drag on a tile separator writes the same width a `sidebar width` command
    // writes; the panel's own edge drag does not exist while the tree is running.
    if dragging && (layout.width() - actual).abs() > 0.5 {
        layout.width = clamp_sidebar_width(actual);
        redraw.write(RequestRedraw);
    }

    // The bar sits on top of the 3D viewport, so the camera must not react to
    // pointers that land on it.
    let hovered = ctx
        .input(|input| input.pointer.hover_pos())
        .is_some_and(|pos| outer.contains(pos));
    capture.capture(hovered);

    panel.rect = Some(outer);
}

/// Draws the icon strip and returns the tab whose icon was clicked.
///
/// The highlighted button is the tab whose pane is shown, which is the layout the
/// last command produced - the strip never decides that itself. It is filled with
/// the dialog colour and reaches the edge of the strip, so it merges with the pane
/// beside it; a hovered tab takes the same fill, and the idle glyphs step back.
fn icon_strip(
    ui: &mut egui::Ui,
    fonts: FontSettings,
    active: SidebarTab,
    t: &Translations,
    colors: GuiColors,
) -> Option<SidebarTab> {
    let size = icon_size(fonts);
    let on_frame = chrome::foregrounds(colors.background_frame);
    let on_tab = chrome::foregrounds(colors.background_dialog);
    let mut clicked = None;
    ui.spacing_mut().item_spacing.y = ICON_SPACING;
    ui.add_space(STRIP_PADDING);
    for tab in SidebarTab::ALL {
        let (rect, response) =
            ui.allocate_exact_size(egui::Vec2::splat(size), egui::Sense::click());
        let selected = tab == active;
        // The open tab is drawn as the pane it belongs to: same fill, square
        // corners on the pane side, bright glyph. Everything else steps back.
        let (fill_rect, rounding) = if selected {
            let edge = ui.max_rect().max.x;
            (
                egui::Rect::from_min_max(rect.min, egui::pos2(edge, rect.max.y)),
                egui::CornerRadius {
                    nw: ICON_ROUNDING,
                    sw: ICON_ROUNDING,
                    ne: 0,
                    se: 0,
                },
            )
        } else {
            (rect, egui::CornerRadius::same(ICON_ROUNDING))
        };
        let fill = chrome::tab_fill(selected, response.hovered(), colors);
        let color = if selected {
            on_tab.strong
        } else if response.hovered() {
            on_frame.hovered
        } else {
            on_frame.idle
        };
        ui.painter().rect_filled(fill_rect, rounding, fill);
        let glyph =
            egui::Rect::from_center_size(rect.center(), egui::Vec2::splat(size * GLYPH_FRACTION));
        paint_icon(ui.painter(), tab, glyph, color);
        if response.clicked() {
            clicked = Some(tab);
        }
        // A tab is identified by its icon alone, so the label is the tooltip.
        response.on_hover_text(t.sidebar_tab(tab));
    }
    clicked
}

/// What the tool pane draws from.
///
/// One value instead of a long argument list, and the place the pane queues the
/// commands its controls stand for: they are sent once the egui pass is over, so a
/// widget only ever asks for the line the user could have typed.
struct PaneData<'a> {
    /// Which frames of the `geometry` pane are open.
    frames: GeometryFrames,
    /// Which frames of the `sections` pane are open.
    section_frames: &'a mut SectionFrames,
    /// Whether the section editor is the view in front, so its frames can be used.
    section_active: bool,
    /// The creation tool in the section editor's hand, `None` in its selection mode.
    section_tool: Option<SectionTool>,
    /// Whether the node tool is armed.
    tool: NodeTool,
    /// Whether the beam tool is armed.
    beam_tool: BeamTool,
    /// Which sheet the properties panel lists, and whether it is shown at all.
    properties: PropertiesLayout,
    /// How the node markers and their highlight rings are drawn.
    nodes: NodeDisplay,
    /// How the beams and their highlight lines are drawn.
    beams: BeamDisplay,
    /// How the section editor draws the draft: its points, its lines and the ring of an open
    /// point.
    section_display: SectionDisplay,
    /// Values the `Nodes` frame's controls are editing, kept across the frames of a gesture.
    node_style: &'a mut NodeDrafts,
    /// Values the `Beams` frame's controls are editing.
    beam_style: &'a mut BeamDrafts,
    /// Values the `Style` group of the `sections` pane is editing.
    section_style: &'a mut SectionStyleDrafts,
    /// Translated chrome.
    t: &'a Translations,
    /// The chrome colours.
    colors: GuiColors,
    /// Lines a control queued during this pass.
    commands: &'a mut Vec<String>,
}

/// The frame of a tool pane whose header was clicked this pass.
///
/// One value instead of two paths out of [`tab_content`]: whichever pane the click came from,
/// the panel applies it to its own frame set after the pass.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PaneToggle {
    /// A frame of the `geometry` pane.
    Geometry(GeometryFrame),
    /// A frame of the `sections` pane.
    Section(SectionFrame),
}

/// Draws the content pane of the highlighted tab and reports the frame whose header
/// was clicked.
///
/// Only the tab's own title and its controls are drawn - no explanation, no
/// placeholder prose: the chrome names the control and nothing else
/// (`.clinerules/20-bevy.md`). The `geometry` and `sections` tabs are the ones with controls
/// today: their panes are columns of collapsible frames.
fn tab_content(
    ui: &mut egui::Ui,
    tab: SidebarTab,
    fonts: FontSettings,
    pane: &mut PaneData<'_>,
) -> Option<PaneToggle> {
    ui.add_space(CONTENT_TOP_SPACE);
    ui.add(egui::Label::new(
        egui::RichText::new(pane.t.sidebar_tab(tab))
            .font(egui::FontId::proportional(fonts.menu() * TITLE_SCALE))
            .color(chrome::foregrounds(pane.colors.background_dialog).strong),
    ));

    match tab {
        SidebarTab::Geometry => geometry_frames(ui, pane).map(PaneToggle::Geometry),
        SidebarTab::Sections => sections_frame(ui, pane).map(PaneToggle::Section),
        _ => None,
    }
}

/// Draws the `sections` pane: the `New Custom` button and the two frames of the editor.
///
/// The button opens the custom-section name dialog by queueing the `section custom` line - the
/// very line the `Custom` item of the `Sections` sheet's method menu queues, so a click here and
/// a typed line are the same action. The editor the dialog opens lives in its own tab beside the
/// 3D view, not in this pane, so both frames below the button act on it and are disabled while
/// the 3D view is the one in front.
fn sections_frame(ui: &mut egui::Ui, pane: &mut PaneData<'_>) -> Option<SectionFrame> {
    ui.add_space(FRAME_FIELD_GAP);
    // The label takes the pane surface's own foreground, like the title above it, so a light
    // dialog colour keeps it readable.
    let label = egui::RichText::new(pane.t.section_new_custom)
        .color(chrome::foregrounds(pane.colors.background_dialog).strong);
    if ui.button(label).clicked() {
        pane.commands.push(SectionMethod::Custom.command());
    }

    let mut toggled = None;
    let frames = *pane.section_frames;
    let colors = pane.colors;
    let active = pane.section_active;
    ui.add_space(FRAMES_TOP_GAP);
    for frame in SectionFrame::ALL {
        let open = frames.is_open(frame);
        let title = frame.label(pane.t);
        if chrome::collapsible(ui, colors, active, open, title, |body| {
            if frame == SectionFrame::Geometry {
                section_tools_row(body, pane);
                section_style_group(body, pane);
            }
        }) {
            toggled = Some(frame);
        }
        ui.add_space(FRAME_GAP);
    }
    toggled
}

/// Draws the row of drawing tools of the `Geometry` frame and queues the tool clicked.
///
/// Five icon-only buttons on one row, each with its translated name as hover text. The line
/// tool is the gesture the editor draws with, so its icon reads as lit while the frame is
/// enabled; the other four queue their line and the console answers what they will draw.
///
/// Returns the rectangle the row took, which is where a test aims at an icon.
fn section_tools_row(ui: &mut egui::Ui, pane: &mut PaneData<'_>) -> egui::Rect {
    let colors = pane.colors;
    let t = pane.t;
    let armed = pane.section_tool;
    let mut clicked = None;
    let row = ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = FRAME_ICON_SPACING;
        for tool in SectionTool::ALL {
            // Each icon is a read-out of the tool in the editor's hand, and a click flips it:
            // `section tool <name> toggle`.
            let on = ui.is_enabled() && armed == Some(tool);
            if section_tool_icon(ui, tool, on, t, colors) {
                clicked = Some(tool);
            }
        }
    });
    if let Some(tool) = clicked {
        pane.commands.push(tool.toggle_command());
    }
    row.response.rect
}

/// Draws the `Style` group of the `Geometry` frame: the point marker, the drawn line and the ring
/// around an open point, each with its size and its colour.
///
/// A field edits its draft across the frames of a gesture and queues one `sections …` line when it
/// ends, so a drag, a typed edit and a hand-typed line are one command and one log entry - the very
/// lines the user could have typed.
fn section_style_group(ui: &mut egui::Ui, pane: &mut PaneData<'_>) {
    let display = pane.section_display;
    let t = pane.t;
    ui.add_space(FRAME_FIELD_GAP);
    ui.label(t.sections_frame_style);
    ui.add_space(FRAME_FIELD_GAP);

    // The marker of every point: its diameter in millimetres and its colour.
    let size_width = row_width(
        ui,
        [t.sections_frame_size, t.sections_frame_color],
        [field_width(ui, WIDEST_SECTION_SIZE), swatch_width(ui)],
    );
    ui.label(t.sections_frame_point);
    ui.add_space(FRAME_FIELD_GAP);
    style_row(
        ui,
        size_width,
        |ui, commands| {
            number_control(
                ui,
                &mut pane.section_style.point_size,
                display.point_size(),
                section_point_size_control(t.sections_frame_size),
                commands,
            );
        },
        |ui, commands| {
            color_control(
                ui,
                &mut pane.section_style.point_color,
                display.point_color(),
                t.sections_frame_color,
                section_point_color_command,
                commands,
            );
        },
        pane.commands,
    );

    // The line between two points: its thickness in points and its colour.
    let width_width = row_width(
        ui,
        [t.sections_frame_width, t.sections_frame_color],
        [field_width(ui, WIDEST_SECTION_WIDTH), swatch_width(ui)],
    );
    ui.add_space(FRAME_FIELD_GAP);
    ui.label(t.sections_frame_line);
    ui.add_space(FRAME_FIELD_GAP);
    style_row(
        ui,
        width_width,
        |ui, commands| {
            number_control(
                ui,
                &mut pane.section_style.line_width,
                display.line_width(),
                section_line_width_control(t.sections_frame_width),
                commands,
            );
        },
        |ui, commands| {
            color_control(
                ui,
                &mut pane.section_style.line_color,
                display.line_color(),
                t.sections_frame_color,
                section_line_color_command,
                commands,
            );
        },
        pane.commands,
    );

    // The ring around a point that fewer than two lines meet: how far it is drawn beyond the
    // marker, and its colour.
    let ring_width = row_width(
        ui,
        [t.sections_frame_over_diameter, t.sections_frame_color],
        [field_width(ui, WIDEST_DIAMETER), swatch_width(ui)],
    );
    ui.add_space(FRAME_FIELD_GAP);
    ui.label(t.sections_frame_ring);
    ui.add_space(FRAME_FIELD_GAP);
    style_row(
        ui,
        ring_width,
        |ui, commands| {
            number_control(
                ui,
                &mut pane.section_style.ring_diameter,
                display.ring_diameter(),
                ring_diameter_control(
                    t.sections_frame_over_diameter,
                    section_ring_diameter_command,
                ),
                commands,
            );
        },
        |ui, commands| {
            color_control(
                ui,
                &mut pane.section_style.ring_color,
                display.ring_color(),
                t.sections_frame_color,
                section_ring_color_command,
                commands,
            );
        },
        pane.commands,
    );
}

/// The `Size:` field of the section point row: millimetres, `0 … 20`.
fn section_point_size_control(label: &'static str) -> NumberControl<'static> {
    NumberControl {
        label,
        suffix: SECTION_SIZE_UNIT,
        step: SECTION_SIZE_STEP,
        min: SECTION_POINT_SIZE_MIN,
        max: SECTION_POINT_SIZE_MAX,
        decimals: 1,
        command: section_point_size_command,
    }
}

/// The `Width:` field of the section line row: points, `0 … 8`.
fn section_line_width_control(label: &'static str) -> NumberControl<'static> {
    NumberControl {
        label,
        suffix: NODE_DIAMETER_UNIT,
        step: NODE_DIAMETER_STEP,
        min: SECTION_LINE_WIDTH_MIN,
        max: SECTION_LINE_WIDTH_MAX,
        decimals: 1,
        command: section_line_width_command,
    }
}

/// Draws the four collapsible frames of the `geometry` pane and returns the frame
/// whose header was clicked.
///
/// The frames scroll when the bar is shorter than they are. `Nodes` and `Beams` have a body;
/// `Helpers` and `Settings` are the room their editors will fill.
fn geometry_frames(ui: &mut egui::Ui, pane: &mut PaneData<'_>) -> Option<GeometryFrame> {
    let mut toggled = None;
    let frames = pane.frames;
    let colors = pane.colors;
    egui::ScrollArea::vertical()
        .id_salt(FRAMES_AREA_ID)
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.add_space(FRAMES_TOP_GAP);
            for frame in GeometryFrame::ALL {
                let title = pane.t.geometry_frame(frame);
                let open = frames.is_open(frame);
                if chrome::collapsible(ui, colors, true, open, title, |body| {
                    if frame == GeometryFrame::Nodes {
                        nodes_frame(body, pane);
                    } else if frame == GeometryFrame::Beams {
                        beams_frame(body, pane);
                    }
                }) {
                    toggled = Some(frame);
                }
                ui.add_space(FRAME_GAP);
            }
        });
    toggled
}

/// Draws the controls of the `Nodes` frame and queues the command one stands for.
///
/// The frame holds its two icon buttons - mode read-outs, lit while their mode is on, with
/// their translated name as hover text - and one `Style` group of three rows: the marker
/// every node is drawn as (its diameter and its colour), the disc drawn over the node
/// under the pointer, and the disc drawn over a selected node (each with its extra
/// diameter and its colour). A click, a committed field or a released pick only queues the
/// command the user could have typed.
fn nodes_frame(ui: &mut egui::Ui, pane: &mut PaneData<'_>) {
    let modes = FrameModes {
        node_tool: pane.tool.armed,
        properties: pane.properties,
        ..FrameModes::default()
    };
    let colors = pane.colors;
    let t = pane.t;
    let nodes = pane.nodes;

    let mut clicked = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = FRAME_ICON_SPACING;
        for icon in FrameIcon::NODES {
            if frame_icon(ui, icon, icon.is_on(modes), t, colors) {
                clicked = Some(icon);
            }
        }
    });

    if let Some(icon) = clicked {
        pane.commands.push(icon.command().to_owned());
    }

    // One `Style` group, one title, four rows - the marker, the hover ring, the selection
    // ring and the ghost marker. Every row is measured before it is drawn, so a bar too narrow
    // to hold both controls of a row stacks them instead of clipping one away behind the frame
    // edge. The title takes the frame body's text colour (`chrome::collapsible` sets it),
    // never `RichText::strong()`, which would paint the drag edge colour.
    ui.add_space(FRAME_FIELD_GAP);
    ui.label(t.nodes_frame_style);
    ui.add_space(FRAME_FIELD_GAP);

    // The marker every node is drawn as.
    let marker_width = row_width(
        ui,
        [t.nodes_frame_size, t.nodes_frame_color],
        [field_width(ui, WIDEST_SIZE), swatch_width(ui)],
    );
    style_row(
        ui,
        marker_width,
        |ui, commands| {
            number_control(
                ui,
                &mut pane.node_style.size,
                nodes.size(),
                marker_size_control(t.nodes_frame_size),
                commands,
            );
        },
        |ui, commands| {
            color_control(
                ui,
                &mut pane.node_style.color,
                nodes.color(),
                t.nodes_frame_color,
                node_color_command,
                commands,
            );
        },
        pane.commands,
    );

    // The disc drawn over the node under the pointer, then the one over a selected node:
    // both read `Over diameter:` and `Color:`, so the group reads down as marker, hover,
    // selection.
    let ring_width = row_width(
        ui,
        [t.nodes_frame_over_diameter, t.nodes_frame_color],
        [field_width(ui, WIDEST_DIAMETER), swatch_width(ui)],
    );
    ui.add_space(FRAME_FIELD_GAP);
    ui.label(t.nodes_frame_hover);
    ui.add_space(FRAME_FIELD_GAP);
    style_row(
        ui,
        ring_width,
        |ui, commands| {
            number_control(
                ui,
                &mut pane.node_style.hover_diameter,
                nodes.hover_diameter(),
                ring_diameter_control(t.nodes_frame_over_diameter, node_hover_diameter_command),
                commands,
            );
        },
        |ui, commands| {
            color_control(
                ui,
                &mut pane.node_style.hover_color,
                nodes.hover_color(),
                t.nodes_frame_color,
                node_hover_color_command,
                commands,
            );
        },
        pane.commands,
    );

    ui.add_space(FRAME_FIELD_GAP);
    ui.label(t.nodes_frame_selected);
    ui.add_space(FRAME_FIELD_GAP);
    style_row(
        ui,
        ring_width,
        |ui, commands| {
            number_control(
                ui,
                &mut pane.node_style.selection_diameter,
                nodes.selection_diameter(),
                ring_diameter_control(t.nodes_frame_over_diameter, node_selection_diameter_command),
                commands,
            );
        },
        |ui, commands| {
            color_control(
                ui,
                &mut pane.node_style.selection_color,
                nodes.selection_color(),
                t.nodes_frame_color,
                node_selection_color_command,
                commands,
            );
        },
        pane.commands,
    );

    // The ghost marker the node tool previews on the point the next click would use, at the
    // transparency it is drawn with.
    let ghost_width = row_width(
        ui,
        [t.nodes_frame_ghost, t.nodes_frame_opacity],
        [0.0, field_width(ui, WIDEST_OPACITY)],
    );
    ui.add_space(FRAME_FIELD_GAP);
    style_row(
        ui,
        ghost_width,
        |ui, _commands| {
            ui.label(t.nodes_frame_ghost);
        },
        |ui, commands| {
            number_control(
                ui,
                &mut pane.node_style.ghost_opacity,
                nodes.ghost_opacity(),
                ghost_opacity_control(t.nodes_frame_opacity, node_ghost_opacity_command),
                commands,
            );
        },
        pane.commands,
    );
}

/// Draws the controls of the `Beams` frame and queues the command one stands for.
///
/// Two icon buttons - the beam tool and the beam table, each a mode read-out - and one `Style`
/// group of six rows: the member every beam is drawn as (its diameter; the colour belongs to the
/// member's **group**, so it is the group table's, not this frame's), the local gizmo of a selected
/// beam (how long its axes are drawn), the mid handle the middle snapping marks a captured middle
/// with and the snap handle the beam snapping marks a captured point with (their sizes), the line
/// drawn over the beam under the pointer, the line drawn over a selected beam (each with its extra
/// width and its colour), and the ghost member the creation crosshair previews (its transparency).
/// A click, a committed field or a released pick only queues the command the user could have typed.
fn beams_frame(ui: &mut egui::Ui, pane: &mut PaneData<'_>) {
    let modes = FrameModes {
        beam_tool: pane.beam_tool.armed,
        properties: pane.properties,
        ..FrameModes::default()
    };
    let colors = pane.colors;
    let t = pane.t;
    let beams = pane.beams;

    let mut clicked = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = FRAME_ICON_SPACING;
        for icon in FrameIcon::BEAMS {
            if frame_icon(ui, icon, icon.is_on(modes), t, colors) {
                clicked = Some(icon);
            }
        }
    });
    if let Some(icon) = clicked {
        pane.commands.push(icon.command().to_owned());
    }

    // One `Style` group, six rows - the member, the local gizmo, the middle marker, the hover
    // line, the selection line and the ghost member.
    ui.add_space(FRAME_FIELD_GAP);
    ui.label(t.beams_frame_style);
    ui.add_space(FRAME_FIELD_GAP);

    // The member every beam is drawn as: its diameter, in centimetres. The colour is the one of
    // the group the member belongs to, so it is edited in the group table (`properties tab
    // groups`, `model group color`), never here.
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = FRAME_ICON_SPACING;
        number_control(
            ui,
            &mut pane.beam_style.size,
            beams.size(),
            beam_size_control(t.beams_frame_size),
            pane.commands,
        );
    });

    // The local gizmo every selected beam carries: how long each of its three axes is drawn,
    // in points. Its colours are the fixed x/y/z palette, so the row holds the one field.
    let gizmo_width = row_width(
        ui,
        [t.beams_frame_gizmo, t.beams_frame_size],
        [0.0, field_width(ui, WIDEST_BEAM_GIZMO_SIZE)],
    );
    ui.add_space(FRAME_FIELD_GAP);
    style_row(
        ui,
        gizmo_width,
        |ui, _commands| {
            ui.label(t.beams_frame_gizmo);
        },
        |ui, commands| {
            number_control(
                ui,
                &mut pane.beam_style.gizmo_size,
                beams.gizmo_size(),
                beam_gizmo_size_control(t.beams_frame_size),
                commands,
            );
        },
        pane.commands,
    );

    // The mid handle the middle snapping draws on the middle of the member it captured: its size
    // in points, so the mark keeps its size at any zoom. Its colour is the node hover colour, so
    // it reads like a hover.
    let middle_width = row_width(
        ui,
        [t.beams_frame_middle, t.beams_frame_size],
        [0.0, field_width(ui, WIDEST_BEAM_MIDDLE_SIZE)],
    );
    ui.add_space(FRAME_FIELD_GAP);
    style_row(
        ui,
        middle_width,
        |ui, _commands| {
            ui.label(t.beams_frame_middle);
        },
        |ui, commands| {
            number_control(
                ui,
                &mut pane.beam_style.middle_size,
                beams.middle_size(),
                beam_middle_size_control(t.beams_frame_size),
                commands,
            );
        },
        pane.commands,
    );

    // The snap handle the beam snapping draws on the point of the member it captured - the
    // hourglass that slides along the member - in the same colour and with the same kind of size.
    let snap_width = row_width(
        ui,
        [t.beams_frame_snap, t.beams_frame_size],
        [0.0, field_width(ui, WIDEST_BEAM_SNAP_SIZE)],
    );
    ui.add_space(FRAME_FIELD_GAP);
    style_row(
        ui,
        snap_width,
        |ui, _commands| {
            ui.label(t.beams_frame_snap);
        },
        |ui, commands| {
            number_control(
                ui,
                &mut pane.beam_style.snap_size,
                beams.snap_size(),
                beam_snap_size_control(t.beams_frame_size),
                commands,
            );
        },
        pane.commands,
    );

    // The line over the beam under the pointer, then the one over a selected beam: both read
    // `Over width:` and `Color:`, so the group reads down as member, gizmo, middle, hover,
    // selection.
    let line_width = row_width(
        ui,
        [t.beams_frame_over_width, t.beams_frame_color],
        [field_width(ui, WIDEST_BEAM_WIDTH), swatch_width(ui)],
    );
    ui.add_space(FRAME_FIELD_GAP);
    ui.label(t.beams_frame_hover);
    ui.add_space(FRAME_FIELD_GAP);
    style_row(
        ui,
        line_width,
        |ui, commands| {
            number_control(
                ui,
                &mut pane.beam_style.hover_width,
                beams.hover_width(),
                beam_width_control(t.beams_frame_over_width, beam_hover_width_command),
                commands,
            );
        },
        |ui, commands| {
            color_control(
                ui,
                &mut pane.beam_style.hover_color,
                beams.hover_color(),
                t.beams_frame_color,
                beam_hover_color_command,
                commands,
            );
        },
        pane.commands,
    );

    ui.add_space(FRAME_FIELD_GAP);
    ui.label(t.beams_frame_selected);
    ui.add_space(FRAME_FIELD_GAP);
    style_row(
        ui,
        line_width,
        |ui, commands| {
            number_control(
                ui,
                &mut pane.beam_style.selection_width,
                beams.selection_width(),
                beam_width_control(t.beams_frame_over_width, beam_selection_width_command),
                commands,
            );
        },
        |ui, commands| {
            color_control(
                ui,
                &mut pane.beam_style.selection_color,
                beams.selection_color(),
                t.beams_frame_color,
                beam_selection_color_command,
                commands,
            );
        },
        pane.commands,
    );

    // The ghost member the creation crosshair previews while a beam is drawn, at the transparency
    // it is drawn with.
    let ghost_width = row_width(
        ui,
        [t.beams_frame_ghost, t.beams_frame_opacity],
        [0.0, field_width(ui, WIDEST_OPACITY)],
    );
    ui.add_space(FRAME_FIELD_GAP);
    style_row(
        ui,
        ghost_width,
        |ui, _commands| {
            ui.label(t.beams_frame_ghost);
        },
        |ui, commands| {
            number_control(
                ui,
                &mut pane.beam_style.ghost_opacity,
                beams.ghost_opacity(),
                ghost_opacity_control(t.beams_frame_opacity, beam_ghost_opacity_command),
                commands,
            );
        },
        pane.commands,
    );
}

/// The beam diameter field: centimetres, `0 … 50`.
fn beam_size_control(label: &'static str) -> NumberControl<'static> {
    NumberControl {
        label,
        suffix: NODE_SIZE_UNIT,
        step: NODE_SIZE_STEP,
        min: BEAM_SIZE_MIN,
        max: BEAM_SIZE_MAX,
        decimals: 1,
        command: beam_size_command,
    }
}

/// The `Over width:` field of a beam line row: points, `0 … 20`.
fn beam_width_control(label: &'static str, command: fn(f32) -> String) -> NumberControl<'static> {
    NumberControl {
        label,
        suffix: NODE_DIAMETER_UNIT,
        step: NODE_DIAMETER_STEP,
        min: BEAM_WIDTH_MIN,
        max: BEAM_WIDTH_MAX,
        decimals: 1,
        command,
    }
}

/// The `Size:` field of the local-gizmo row: points, `8 … 120`.
fn beam_gizmo_size_control(label: &'static str) -> NumberControl<'static> {
    NumberControl {
        label,
        suffix: NODE_DIAMETER_UNIT,
        step: NODE_DIAMETER_STEP,
        min: BEAM_GIZMO_SIZE_MIN,
        max: BEAM_GIZMO_SIZE_MAX,
        decimals: 1,
        command: beam_gizmo_size_command,
    }
}

/// The `Size:` field of the mid-handle row: points, `0 … 40`.
fn beam_middle_size_control(label: &'static str) -> NumberControl<'static> {
    NumberControl {
        label,
        suffix: NODE_DIAMETER_UNIT,
        step: NODE_DIAMETER_STEP,
        min: BEAM_MIDDLE_SIZE_MIN,
        max: BEAM_MIDDLE_SIZE_MAX,
        decimals: 1,
        command: beam_middle_size_command,
    }
}

/// The `Size:` field of the snap-handle row: points, `0 … 40`.
fn beam_snap_size_control(label: &'static str) -> NumberControl<'static> {
    NumberControl {
        label,
        suffix: NODE_DIAMETER_UNIT,
        step: NODE_DIAMETER_STEP,
        min: BEAM_SNAP_SIZE_MIN,
        max: BEAM_SNAP_SIZE_MAX,
        decimals: 1,
        command: beam_snap_size_command,
    }
}

/// The extra width of the line over a hovered beam, as a command.
fn beam_hover_width_command(width: f32) -> String {
    beam_width_command(BeamHighlight::Hover, width)
}

/// The extra width of the line over a selected beam, as a command.
fn beam_selection_width_command(width: f32) -> String {
    beam_width_command(BeamHighlight::Selection, width)
}

/// The colour of the line over a hovered beam, as a command.
fn beam_hover_color_command(color: egui::Color32) -> String {
    beam_highlight_color_command(BeamHighlight::Hover, color)
}

/// The colour of the line over a selected beam, as a command.
fn beam_selection_color_command(color: egui::Color32) -> String {
    beam_highlight_color_command(BeamHighlight::Selection, color)
}

#[derive(Debug, Clone, Copy)]
struct NumberControl<'a> {
    /// Label drawn in front of the field.
    label: &'a str,
    /// Unit printed after the value.
    suffix: &'a str,
    /// Units added or removed per point of drag.
    step: f64,
    /// Smallest value the field accepts.
    min: f32,
    /// Largest value the field accepts.
    max: f32,
    /// Most decimals the field shows: tenths for a size or a width, hundredths for an opacity.
    decimals: usize,
    /// The line a committed value queues.
    command: fn(f32) -> String,
}

/// The marker diameter field: centimetres, `0 … 10`.
fn marker_size_control(label: &'static str) -> NumberControl<'static> {
    NumberControl {
        label,
        suffix: NODE_SIZE_UNIT,
        step: NODE_SIZE_STEP,
        min: NODE_SIZE_MIN,
        max: NODE_SIZE_MAX,
        decimals: 1,
        command: node_size_command,
    }
}

/// The `Over diameter:` field of a ring row: points, `0 … 40`.
fn ring_diameter_control(
    label: &'static str,
    command: fn(f32) -> String,
) -> NumberControl<'static> {
    NumberControl {
        label,
        suffix: NODE_DIAMETER_UNIT,
        step: NODE_DIAMETER_STEP,
        min: HIGHLIGHT_DIAMETER_MIN,
        max: HIGHLIGHT_DIAMETER_MAX,
        decimals: 1,
        command,
    }
}

/// The `Opacity:` field of a ghost row: `0.1 … 1`, in hundredths, with no unit.
fn ghost_opacity_control(
    label: &'static str,
    command: fn(f32) -> String,
) -> NumberControl<'static> {
    NumberControl {
        label,
        suffix: "",
        step: 0.01,
        min: GHOST_OPACITY_MIN,
        max: GHOST_OPACITY_MAX,
        decimals: 2,
        command,
    }
}

/// Draws the label and the field of a numeric control.
///
/// The field edits a draft, not the applied value: `DragValue` writes into its value only on
/// the frames it is dragged, so the release frame - the one that commits - would otherwise
/// carry the value the field was seeded with. One gesture is one command: a dragged or typed
/// value reaches the display when the gesture ends, so the console records a single
/// `nodes …` line.
fn number_control(
    ui: &mut egui::Ui,
    draft: &mut Option<f32>,
    applied: f32,
    control: NumberControl<'_>,
    commands: &mut Vec<String>,
) {
    ui.label(control.label);
    let mut value = draft.unwrap_or(applied);
    let response = ui.add(
        egui::DragValue::new(&mut value)
            .speed(control.step)
            .range(control.min..=control.max)
            .max_decimals(control.decimals)
            .suffix(control.suffix),
    );
    if response.dragged() || response.has_focus() {
        *draft = Some(value);
    } else if response.drag_stopped() || response.lost_focus() {
        *draft = None;
        commands.push((control.command)(value));
    } else {
        // At rest the field follows the applied value again.
        *draft = None;
    }
}

/// Draws a labelled colour swatch of the `Style` group.
///
/// The picker edits a draft too - it writes the colour while it is open - and the colour only
/// becomes a command once the pointer is up (`color_commit`), so a whole pick is one line.
fn color_control(
    ui: &mut egui::Ui,
    draft: &mut Option<egui::Color32>,
    applied: egui::Color32,
    label: &str,
    command: fn(egui::Color32) -> String,
    commands: &mut Vec<String>,
) {
    ui.label(label);
    let mut color = draft.unwrap_or(applied);
    let response = egui::widgets::color_picker::color_edit_button_srgba(
        ui,
        &mut color,
        egui::widgets::color_picker::Alpha::Opaque,
    );
    if response.changed() {
        *draft = Some(color);
    }
    let pointer_down = ui.ctx().input(|input| input.pointer.any_down());
    if let Some(line) = color_commit(draft, pointer_down, command) {
        commands.push(line);
    }
}

/// Draws one row of the `Style` group: two controls on a single line, or one under the
/// other when the bar is too narrow for both.
///
/// `first` and `second` each draw a label and its control and receive the queue of lines to
/// push into; `needed` is what the two of them take on one line ([`row_width`]).
fn style_row(
    ui: &mut egui::Ui,
    needed: f32,
    mut first: impl FnMut(&mut egui::Ui, &mut Vec<String>),
    mut second: impl FnMut(&mut egui::Ui, &mut Vec<String>),
    commands: &mut Vec<String>,
) {
    if ui.available_width() < needed {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = FRAME_ICON_SPACING;
            first(ui, commands);
        });
        ui.add_space(FRAME_FIELD_GAP);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = FRAME_ICON_SPACING;
            second(ui, commands);
        });
    } else {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = FRAME_ICON_SPACING;
            first(ui, commands);
            ui.add_space(FRAME_FIELD_GAP);
            second(ui, commands);
        });
    }
}

/// Width the two labelled controls of a row need on one line, in egui points.
///
/// Measured from the font in use, not guessed: a larger menu font needs a wider bar before
/// the controls share a line, and a bar narrower than this stacks them rather than clipping
/// the second one away behind the frame edge. A field is taken at its widest reading, which
/// over-estimates a little - stacking early is harmless.
fn row_width(ui: &egui::Ui, labels: [&str; 2], fields: [f32; 2]) -> f32 {
    label_width(ui, labels[0])
        + label_width(ui, labels[1])
        + fields[0]
        + fields[1]
        // One gap between each label and its control, plus the gap between the two groups.
        + 3.0 * FRAME_ICON_SPACING
        + FRAME_FIELD_GAP
}

/// Width `text` takes at the body font size, in egui points.
fn label_width(ui: &egui::Ui, text: &str) -> f32 {
    let font = egui::TextStyle::Body.resolve(ui.style());
    ui.painter()
        .layout_no_wrap(text.to_owned(), font, egui::Color32::WHITE)
        .size()
        .x
}

/// Width a value field needs, taken at its widest reading.
fn field_width(ui: &egui::Ui, widest: &str) -> f32 {
    label_width(ui, widest).max(ui.spacing().interact_size.x)
}

/// Side of a colour swatch, in egui points.
fn swatch_width(ui: &egui::Ui) -> f32 {
    ui.spacing().interact_size.y
}

/// The line a colour pick queues, or `None` while the picker's gesture is still running.
///
/// A picker is a drag of its own: the colour reaches the display when the pointer is up, so
/// a whole pick is one command and one log line. `draft` holds the colour across the frames
/// of the gesture - the same rule as a number field, which cannot be seeded from the
/// resource on the release frame either.
fn color_commit(
    draft: &mut Option<egui::Color32>,
    pointer_down: bool,
    command: fn(egui::Color32) -> String,
) -> Option<String> {
    if pointer_down {
        return None;
    }
    draft.take().map(command)
}

/// Draws one icon-only control of a frame and returns whether it was clicked.
///
/// Drawn like the status bar's controls - the raised surface while its mode is on, the
/// top-level shade under the pointer - so a lit button reads at a glance.
fn frame_icon(
    ui: &mut egui::Ui,
    icon: FrameIcon,
    on: bool,
    t: &Translations,
    colors: GuiColors,
) -> bool {
    let (rect, response) =
        ui.allocate_exact_size(egui::Vec2::splat(FRAME_ICON_BUTTON), egui::Sense::click());
    let on_top = chrome::foregrounds(colors.background_top);
    let on_raised = chrome::foregrounds(colors.background_dialog);
    let fill = chrome::tab_fill(on, response.hovered(), colors);
    let color = if on {
        on_raised.strong
    } else if response.hovered() {
        on_top.hovered
    } else {
        on_top.idle
    };
    ui.painter()
        .rect_filled(rect, egui::CornerRadius::same(FRAME_ICON_ROUNDING), fill);

    let glyph = rect.shrink(FRAME_ICON_BUTTON * (1.0 - FRAME_GLYPH_FRACTION) * 0.5);
    paint_frame_icon(ui.painter(), icon, glyph, color);
    // An icon-only control: the label is the hover text.
    response.on_hover_text(icon.label(t)).clicked()
}

/// Paints the glyph of `icon` inside `glyph`, in `color`.
///
/// Plain painter primitives and fractions of the box, like the tab glyphs: crisp at any
/// DPI and at any menu font size.
fn paint_frame_icon(
    painter: &egui::Painter,
    icon: FrameIcon,
    glyph: egui::Rect,
    color: egui::Color32,
) {
    let point = |x: f32, y: f32| glyph.lerp_inside(egui::vec2(x, y));
    let stroke = egui::Stroke::new(FRAME_GLYPH_STROKE, color);
    let dot = glyph.width() * 0.09;
    match icon {
        FrameIcon::NodeTool => {
            // A node being placed: a filled point with four ticks aiming at it.
            painter.circle_filled(point(0.50, 0.50), dot * 2.0, color);
            for (from, to) in [
                (point(0.50, 0.04), point(0.50, 0.26)),
                (point(0.50, 0.74), point(0.50, 0.96)),
                (point(0.04, 0.50), point(0.26, 0.50)),
                (point(0.74, 0.50), point(0.96, 0.50)),
            ] {
                painter.line_segment([from, to], stroke);
            }
        }
        FrameIcon::NodeTable => {
            // A spreadsheet: an outlined table with a header row and two columns.
            painter.rect_stroke(
                glyph.shrink(glyph.width() * 0.04),
                egui::CornerRadius::ZERO,
                stroke,
                egui::StrokeKind::Inside,
            );
            painter.line_segment([point(0.04, 0.30), point(0.96, 0.30)], stroke);
            for x in [0.34_f32, 0.66] {
                painter.line_segment([point(x, 0.04), point(x, 0.96)], stroke);
            }
        }
        FrameIcon::BeamTool => {
            // A member being drawn: a line between two points, with the second one open.
            painter.line_segment([point(0.20, 0.78), point(0.76, 0.24)], stroke);
            painter.circle_filled(point(0.20, 0.78), dot * 1.5, color);
            painter.circle_stroke(point(0.78, 0.22), dot * 1.4, stroke);
        }
        FrameIcon::BeamTable => {
            // The beam sheet: an outlined table with a header row and three columns.
            painter.rect_stroke(
                glyph.shrink(glyph.width() * 0.04),
                egui::CornerRadius::ZERO,
                stroke,
                egui::StrokeKind::Inside,
            );
            painter.line_segment([point(0.04, 0.30), point(0.96, 0.30)], stroke);
            for x in [0.30_f32, 0.55, 0.80] {
                painter.line_segment([point(x, 0.04), point(x, 0.96)], stroke);
            }
        }
    }
}

/// Draws one icon-only control of the `Geometry` frame of the `sections` pane and returns
/// whether it was clicked.
///
/// Drawn like [`frame_icon`] - the raised surface while its tool is the one in hand, the
/// top-level shade under the pointer - and dimmed while the frame is disabled, so the row reads
/// as part of the pane on the 3D view without pretending to be usable there.
fn section_tool_icon(
    ui: &mut egui::Ui,
    tool: SectionTool,
    on: bool,
    t: &Translations,
    colors: GuiColors,
) -> bool {
    let enabled = ui.is_enabled();
    let (rect, response) = ui.allocate_exact_size(
        egui::Vec2::splat(FRAME_ICON_BUTTON),
        if enabled {
            egui::Sense::click()
        } else {
            egui::Sense::hover()
        },
    );
    let on_top = chrome::foregrounds(colors.background_top);
    let on_raised = chrome::foregrounds(colors.background_dialog);
    let fill = if enabled {
        chrome::tab_fill(on, response.hovered(), colors)
    } else {
        egui::Color32::TRANSPARENT
    };
    let color = if !enabled {
        on_top.idle.gamma_multiply(FRAME_GLYPH_DISABLED)
    } else if on {
        on_raised.strong
    } else if response.hovered() {
        on_top.hovered
    } else {
        on_top.idle
    };
    ui.painter()
        .rect_filled(rect, egui::CornerRadius::same(FRAME_ICON_ROUNDING), fill);

    let glyph = rect.shrink(FRAME_ICON_BUTTON * (1.0 - FRAME_GLYPH_FRACTION) * 0.5);
    paint_section_tool_icon(ui.painter(), tool, glyph, color);
    if !enabled {
        return false;
    }
    // An icon-only control: the label is the hover text.
    response.on_hover_text(t.section_tool(tool)).clicked()
}

/// Paints the glyph of one drawing tool of the section editor inside `glyph`, in `color`.
///
/// The same plain painter primitives as [`paint_frame_icon`]: a point, an edge, the same edge
/// dashed (it guides without being part of the outline), a circle, and the ray that measures one.
fn paint_section_tool_icon(
    painter: &egui::Painter,
    tool: SectionTool,
    glyph: egui::Rect,
    color: egui::Color32,
) {
    let point = |x: f32, y: f32| glyph.lerp_inside(egui::vec2(x, y));
    let stroke = egui::Stroke::new(FRAME_GLYPH_STROKE, color);
    let dot = glyph.width() * 0.09;
    match tool {
        SectionTool::Node => {
            // A point being placed: a filled dot with four ticks aiming at it.
            painter.circle_filled(point(0.50, 0.50), dot * 2.0, color);
            for (from, to) in [
                (point(0.50, 0.04), point(0.50, 0.26)),
                (point(0.50, 0.74), point(0.50, 0.96)),
                (point(0.04, 0.50), point(0.26, 0.50)),
                (point(0.74, 0.50), point(0.96, 0.50)),
            ] {
                painter.line_segment([from, to], stroke);
            }
        }
        SectionTool::Line => {
            // An edge: a segment between two points of the outline.
            let (start, end) = (point(0.18, 0.82), point(0.82, 0.18));
            painter.line_segment([start, end], stroke);
            painter.circle_filled(start, dot * 1.3, color);
            painter.circle_filled(end, dot * 1.3, color);
        }
        SectionTool::Construction => {
            // A construction line: the same edge, dashed.
            let (start, end) = (point(0.18, 0.82), point(0.82, 0.18));
            let at = |t: f32| {
                egui::pos2(
                    start.x + (end.x - start.x) * t,
                    start.y + (end.y - start.y) * t,
                )
            };
            for (from, to) in [(0.0_f32, 0.28), (0.36, 0.64), (0.72, 1.0)] {
                painter.line_segment([at(from), at(to)], stroke);
            }
        }
        SectionTool::Circle => {
            // A circle: one closed edge.
            painter.circle_stroke(glyph.center(), glyph.width() * 0.36, stroke);
        }
        SectionTool::Radius => {
            // A radius: a circle with the ray that measures it, from the centre out.
            let center = glyph.center();
            let radius = glyph.width() * 0.36;
            painter.circle_stroke(center, radius, stroke);
            painter.line_segment(
                [
                    center,
                    egui::pos2(center.x + radius * 0.82, center.y - radius * 0.57),
                ],
                stroke,
            );
            painter.circle_filled(center, dot * 0.9, color);
        }
    }
}

/// Paints the icon of `tab` inside `glyph`, in `color`.
///
/// The glyphs are plain painter primitives - no textures - so they stay crisp at
/// any DPI and follow the theme and the highlight. Every coordinate is a fraction
/// of the box, which is why one implementation serves a 24-point and a 60-point
/// bar.
fn paint_icon(painter: &egui::Painter, tab: SidebarTab, glyph: egui::Rect, color: egui::Color32) {
    let point = |x: f32, y: f32| glyph.lerp_inside(egui::vec2(x, y));
    let stroke = egui::Stroke::new(GLYPH_STROKE, color);
    let dot = glyph.width() * 0.09;
    match tab {
        SidebarTab::Geometry => {
            // A frame: three nodes joined by two members.
            let (left, apex, right) = (point(0.16, 0.84), point(0.50, 0.16), point(0.84, 0.84));
            painter.line_segment([left, apex], stroke);
            painter.line_segment([apex, right], stroke);
            painter.line_segment([left, right], stroke);
            for node in [left, apex, right] {
                painter.circle_filled(node, dot, color);
            }
        }
        SidebarTab::Transform => {
            // A move handle: one arrow along each axis, hub in the middle.
            for (from, to) in [
                (point(0.14, 0.50), point(0.86, 0.50)),
                (point(0.50, 0.14), point(0.50, 0.86)),
            ] {
                painter.line_segment([from, to], stroke);
            }
            // Arrow heads, drawn as two short segments each.
            for (tip, back) in [
                (point(0.14, 0.50), point(0.30, 0.36)),
                (point(0.14, 0.50), point(0.30, 0.64)),
                (point(0.86, 0.50), point(0.70, 0.36)),
                (point(0.86, 0.50), point(0.70, 0.64)),
                (point(0.50, 0.14), point(0.36, 0.30)),
                (point(0.50, 0.14), point(0.64, 0.30)),
                (point(0.50, 0.86), point(0.36, 0.70)),
                (point(0.50, 0.86), point(0.64, 0.70)),
            ] {
                painter.line_segment([tip, back], stroke);
            }
            painter.circle_filled(point(0.50, 0.50), dot * 0.6, color);
        }
        SidebarTab::Materials => {
            // Three stacked plates: the isometric "layers" symbol.
            for index in 0..3 {
                let y = 0.18 + 0.26 * index as f32;
                painter.add(egui::Shape::convex_polygon(
                    vec![
                        point(0.50, y),
                        point(0.88, y + 0.12),
                        point(0.50, y + 0.24),
                        point(0.12, y + 0.12),
                    ],
                    egui::Color32::TRANSPARENT,
                    stroke,
                ));
            }
        }
        SidebarTab::Sections => {
            // An I-beam profile: two flanges and the web between them.
            for (min, max) in [
                (point(0.16, 0.14), point(0.84, 0.30)),
                (point(0.42, 0.30), point(0.58, 0.70)),
                (point(0.16, 0.70), point(0.84, 0.86)),
            ] {
                painter.rect_filled(
                    egui::Rect::from_min_max(min, max),
                    egui::CornerRadius::ZERO,
                    color,
                );
            }
        }
        SidebarTab::Joints => {
            // Two members meeting at a pin.
            painter.line_segment([point(0.12, 0.50), point(0.88, 0.50)], stroke);
            painter.line_segment([point(0.50, 0.50), point(0.50, 0.88)], stroke);
            painter.circle_filled(point(0.50, 0.50), dot * 1.4, color);
            painter.circle_stroke(point(0.50, 0.50), dot * 2.8, stroke);
        }
        SidebarTab::Supports => {
            // A pinned support standing on hatched ground.
            painter.line_segment([point(0.10, 0.84), point(0.90, 0.84)], stroke);
            painter.line_segment([point(0.50, 0.18), point(0.22, 0.84)], stroke);
            painter.line_segment([point(0.50, 0.18), point(0.78, 0.84)], stroke);
            painter.circle_filled(point(0.50, 0.18), dot, color);
            for x in [0.24_f32, 0.44, 0.64] {
                painter.line_segment([point(x, 0.94), point(x + 0.10, 0.84)], stroke);
            }
        }
        SidebarTab::Loads => {
            // A member carrying a distributed load: three parallel arrows.
            painter.line_segment([point(0.10, 0.84), point(0.90, 0.84)], stroke);
            for x in [0.24_f32, 0.50, 0.76] {
                painter.line_segment([point(x, 0.14), point(x, 0.72)], stroke);
                painter.line_segment([point(x, 0.72), point(x - 0.10, 0.58)], stroke);
                painter.line_segment([point(x, 0.72), point(x + 0.10, 0.58)], stroke);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// State of the headless drag simulation below.
    struct Harness {
        ctx: egui::Context,
        viewport: egui::Rect,
        panel_id: egui::Id,
        /// Width the layout asks for, mirrored back while the pointer is down -
        /// exactly what `sidebar_panel` does with `SidebarLayout::width`.
        layout_width: f32,
        /// Width the panel really took in the last pass.
        measured: f32,
    }

    impl Harness {
        fn new(width: f32) -> Self {
            Self {
                ctx: egui::Context::default(),
                viewport: egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1000.0, 600.0)),
                panel_id: egui::Id::new("test_sidebar_panel"),
                layout_width: width,
                measured: width,
            }
        }

        /// One frame of the app's sidebar pass (panel + width write-back).
        fn frame(&mut self, events: Vec<egui::Event>, pointer_down: bool) {
            let input = egui::RawInput {
                screen_rect: Some(self.viewport),
                events,
                ..Default::default()
            };
            let mut measured = self.layout_width;
            let panel_id = self.panel_id;
            let layout_width = self.layout_width;
            let mut output = self.ctx.run_ui(input, |root| {
                let response = egui::Panel::right(panel_id)
                    .resizable(true)
                    .default_size(layout_width)
                    .size_range(160.0..=600.0)
                    .frame(
                        egui::Frame::NONE
                            .fill(egui::Color32::DARK_GRAY)
                            .inner_margin(egui::Margin::ZERO),
                    )
                    .show(root, |ui| {
                        let columns = 28.0;
                        // The app fills the panel first (see `sidebar_panel`).
                        ui.set_min_size(ui.available_size());
                        ui.horizontal_top(|ui| {
                            ui.spacing_mut().item_spacing.x = 0.0;
                            ui.allocate_ui_with_layout(
                                egui::vec2(columns, ui.available_height()),
                                egui::Layout::top_down(egui::Align::Center),
                                |ui| {
                                    ui.add_space(3.0);
                                    let (rect, response) = ui.allocate_exact_size(
                                        egui::Vec2::splat(22.0),
                                        egui::Sense::click(),
                                    );
                                    ui.painter().rect_filled(rect, 4, egui::Color32::RED);
                                    response.on_hover_text("tab");
                                },
                            );
                            ui.allocate_ui_with_layout(
                                ui.available_size(),
                                egui::Layout::top_down(egui::Align::Min),
                                |ui| {
                                    ui.label("pane");
                                },
                            );
                        });
                    });
                measured = response.response.rect.width();
            });
            output.textures_delta.clear();

            self.measured = measured;
            if pointer_down {
                self.layout_width = measured.clamp(160.0, 600.0);
            }
        }
    }

    /// A pointer move event to `pos`.
    fn moved(pos: egui::Pos2) -> egui::Event {
        egui::Event::PointerMoved(pos)
    }

    /// A primary-button event at `pos`.
    fn button(pos: egui::Pos2, pressed: bool) -> egui::Event {
        egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::default(),
        }
    }

    #[test]
    fn dragging_the_inner_edge_resizes_the_panel() {
        let mut harness = Harness::new(300.0);
        let edge = egui::pos2(700.0, 300.0);

        // Warm-up, then hover the inner edge and press on it.
        harness.frame(Vec::new(), false);
        harness.frame(vec![moved(edge)], false);
        harness.frame(vec![button(edge, true)], true);

        // Drag 150 points to the left: the panel must grow, the 3D view shrink.
        for x in [680.0, 640.0, 600.0, 560.0, 550.0] {
            harness.frame(vec![moved(egui::pos2(x, 300.0))], true);
        }
        assert!(
            harness.measured > 380.0,
            "the panel did not grow while dragging: {}",
            harness.measured
        );

        // Release: the width stays where the drag left it, and the value written
        // back has to be the panel's own - a smaller one would resize it again.
        harness.frame(vec![button(egui::pos2(550.0, 300.0), false)], false);
        harness.frame(Vec::new(), false);
        assert!(
            (harness.measured - 450.0).abs() < 6.0,
            "the panel should be ~450 wide, it is {}",
            harness.measured
        );
        assert!(
            (harness.layout_width - harness.measured).abs() < 1.0,
            "the width written back ({}) does not match the panel ({})",
            harness.layout_width,
            harness.measured
        );

        // Dragging back to the right shrinks it again.
        let inner = egui::pos2(550.0, 300.0);
        harness.frame(vec![moved(inner)], false);
        harness.frame(vec![button(inner, true)], true);
        for x in [580.0, 650.0, 700.0, 780.0] {
            harness.frame(vec![moved(egui::pos2(x, 300.0))], true);
        }
        harness.frame(vec![button(egui::pos2(780.0, 300.0), false)], false);
        harness.frame(Vec::new(), false);
        assert!(
            (harness.measured - 220.0).abs() < 8.0,
            "the panel should have shrunk to ~220, it is {}",
            harness.measured
        );
    }

    /// The box the glyph of `tab` is painted in, and every point it paints.
    fn glyph(tab: SidebarTab) -> (egui::Rect, Vec<egui::Pos2>) {
        // A headless paint pass: what the painter records is what the user sees.
        let ctx = egui::Context::default();
        let box_ = egui::Rect::from_min_size(egui::pos2(4.0, 6.0), egui::Vec2::splat(28.0));
        let mut output = ctx.run_ui(Default::default(), |ui| {
            paint_icon(ui.painter(), tab, box_, egui::Color32::WHITE);
        });
        // The delta belongs to a renderer this test does not have; dropping it
        // without clearing it trips epaint's debug assertion.
        output.textures_delta.clear();

        let mut points = Vec::new();
        for clipped in &output.shapes {
            match &clipped.shape {
                egui::Shape::LineSegment { points: ends, .. } => points.extend_from_slice(ends),
                egui::Shape::Circle(circle) => {
                    // A circle is bounded by its four extreme points.
                    let radius = egui::vec2(circle.radius, circle.radius);
                    points.push(circle.center - radius);
                    points.push(circle.center + radius);
                }
                egui::Shape::Rect(rect) => {
                    points.push(rect.rect.min);
                    points.push(rect.rect.max);
                }
                egui::Shape::Path(path) => points.extend_from_slice(&path.points),
                _ => {}
            }
        }
        (box_, points)
    }

    #[test]
    fn the_icon_and_strip_grow_with_the_menu_font() {
        let small = FontSettings {
            menu: 8.0,
            console: 13.0,
        };
        let body = FontSettings::default();
        let large = FontSettings {
            menu: 32.0,
            console: 13.0,
        };

        // The strip scales with the interface, but never under the minimum box.
        assert_eq!(icon_size(small), ICON_MIN);
        assert!(icon_size(body) > ICON_MIN);
        assert!(icon_size(large) > icon_size(body));
        // The strip is the icon plus its padding on both sides, so the icons never
        // touch the edge of the bar.
        for fonts in [small, body, large] {
            assert_eq!(strip_width(fonts), icon_size(fonts) + 2.0 * STRIP_PADDING);
        }
        // The console font size does not move the bar.
        assert_eq!(
            icon_size(FontSettings {
                menu: 13.0,
                console: 30.0
            }),
            icon_size(FontSettings::default())
        );
    }

    #[test]
    fn the_bar_is_a_dark_strip_beside_lighter_tabs() {
        let fonts = FontSettings::default();
        // Narrow on purpose: a column of icons, not a second pane.
        assert!(
            strip_width(fonts) <= 30.0,
            "the strip is {} points wide",
            strip_width(fonts)
        );

        // The two surfaces come from the settings, with the designed defaults: a
        // near-black frame and a lighter dialog surface that the open tab shares
        // with the pane.
        let colors = GuiColors::default();
        assert_eq!(
            colors.background_frame,
            egui::Color32::from_rgb(0x18, 0x18, 0x18)
        );
        assert_eq!(
            colors.background_dialog,
            egui::Color32::from_rgb(0x30, 0x30, 0x30)
        );
        assert!(colors.background_frame.r() < colors.background_dialog.r());
        assert_eq!(colors.drag_edge, egui::Color32::from_rgb(0xCC, 0xCC, 0xCC));

        // The foregrounds read on those surfaces, and step back when idle.
        let on_frame = chrome::foregrounds(colors.background_frame);
        let on_tab = chrome::foregrounds(colors.background_dialog);
        assert!(on_tab.strong.r() > colors.background_dialog.r());
        assert!(on_frame.hovered.r() < on_tab.strong.r());
        assert!(on_frame.idle.r() < on_frame.hovered.r());
        assert!(on_frame.idle.r() > colors.background_frame.r());
    }

    #[test]
    fn the_bar_only_takes_room_from_its_own_edge() {
        let area = egui::Rect::from_min_max(egui::pos2(0.0, 24.0), egui::pos2(1000.0, 600.0));
        let band = egui::Rect::from_min_max(egui::pos2(0.0, 24.0), egui::pos2(280.0, 600.0));

        let left_free = clear_of(SidebarSide::Left, true, Some(band), area);
        assert!((left_free.min.x - 280.0).abs() < f32::EPSILON);
        assert!((left_free.max.x - 1000.0).abs() < f32::EPSILON);

        // The same band on the right edge cuts the other side.
        let right_band =
            egui::Rect::from_min_max(egui::pos2(720.0, 24.0), egui::pos2(1000.0, 600.0));
        let right_free = clear_of(SidebarSide::Right, true, Some(right_band), area);
        assert!((right_free.min.x - 0.0).abs() < f32::EPSILON);
        assert!((right_free.max.x - 720.0).abs() < f32::EPSILON);

        // A hidden bar - or one that has not been drawn yet - takes nothing.
        assert_eq!(clear_of(SidebarSide::Left, false, Some(band), area), area);
        assert_eq!(clear_of(SidebarSide::Left, true, None, area), area);
    }

    /// The captions the content pane paints for `tab`, headlessly.
    fn pane_captions(tab: SidebarTab, frames: GeometryFrames) -> Vec<String> {
        pane_captions_of(tab, frames, NodeDisplay::default())
    }

    /// The captions the content pane paints for `tab`, with `nodes` drawn too.
    fn pane_captions_of(
        tab: SidebarTab,
        frames: GeometryFrames,
        nodes: NodeDisplay,
    ) -> Vec<String> {
        let ctx = egui::Context::default();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(280.0, 600.0));
        let input = egui::RawInput {
            screen_rect: Some(screen),
            ..Default::default()
        };
        let t = Language::default().translations();
        let mut commands = Vec::new();
        let mut node_style = NodeDrafts::default();
        let mut beam_style = BeamDrafts::default();
        let mut section_frames = SectionFrames::default();
        let mut section_style = SectionStyleDrafts::default();
        let mut output = ctx.run_ui(input, |ui| {
            ui.set_min_width(272.0);
            let mut pane = PaneData {
                frames,
                section_frames: &mut section_frames,
                section_active: false,
                section_tool: None,

                tool: NodeTool::default(),
                beam_tool: BeamTool::default(),
                properties: PropertiesLayout::default(),
                nodes,
                beams: BeamDisplay::default(),
                section_display: SectionDisplay::default(),
                node_style: &mut node_style,
                beam_style: &mut beam_style,
                section_style: &mut section_style,
                t,
                colors: GuiColors::default(),
                commands: &mut commands,
            };
            let _ = tab_content(ui, tab, FontSettings::default(), &mut pane);
        });
        // The delta belongs to a renderer this test does not have.
        output.textures_delta.clear();
        output
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text) => Some(text.galley.text().to_owned()),
                _ => None,
            })
            .collect()
    }

    /// Every caption the `Nodes` frame paints at `width`, with where it was painted.
    fn nodes_frame_captions(width: f32) -> Vec<(String, egui::Pos2)> {
        let ctx = egui::Context::default();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(280.0, 600.0));
        let input = egui::RawInput {
            screen_rect: Some(screen),
            ..Default::default()
        };
        let t = Language::default().translations();
        let mut commands = Vec::new();
        let mut node_style = NodeDrafts::default();
        let mut beam_style = BeamDrafts::default();
        let mut section_frames = SectionFrames::default();
        let mut section_style = SectionStyleDrafts::default();
        let mut output = ctx.run_ui(input, |ui| {
            ui.set_min_width(width);
            ui.set_max_width(width);
            let mut pane = PaneData {
                frames: GeometryFrames::default(),
                section_frames: &mut section_frames,
                section_active: false,
                section_tool: None,

                tool: NodeTool::default(),
                beam_tool: BeamTool::default(),
                properties: PropertiesLayout::default(),
                nodes: NodeDisplay::default(),
                beams: BeamDisplay::default(),
                section_display: SectionDisplay::default(),
                node_style: &mut node_style,
                beam_style: &mut beam_style,
                section_style: &mut section_style,
                t,
                colors: GuiColors::default(),
                commands: &mut commands,
            };
            nodes_frame(ui, &mut pane);
        });
        // The delta belongs to a renderer this test does not have.
        output.textures_delta.clear();
        output
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text) => Some((text.galley.text().to_owned(), text.pos)),
                _ => None,
            })
            .collect()
    }

    /// Where the `Nodes` frame painted `text`, or a panic naming what it did paint.
    fn caption_at(painted: &[(String, egui::Pos2)], text: &str) -> egui::Pos2 {
        painted
            .iter()
            .find(|(caption, _)| caption == text)
            .map(|(_, pos)| *pos)
            .unwrap_or_else(|| panic!("`{text}` is not painted: {painted:?}"))
    }

    /// Every caption the `Beams` frame paints at `width`, with where it was painted.
    fn beams_frame_captions(width: f32, beams: BeamDisplay) -> Vec<(String, egui::Pos2)> {
        let ctx = egui::Context::default();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(280.0, 600.0));
        let input = egui::RawInput {
            screen_rect: Some(screen),
            ..Default::default()
        };
        let t = Language::default().translations();
        let mut commands = Vec::new();
        let mut node_style = NodeDrafts::default();
        let mut beam_style = BeamDrafts::default();
        let mut section_frames = SectionFrames::default();
        let mut section_style = SectionStyleDrafts::default();
        let mut output = ctx.run_ui(input, |ui| {
            ui.set_min_width(width);
            ui.set_max_width(width);
            let mut pane = PaneData {
                frames: GeometryFrames::default(),
                section_frames: &mut section_frames,
                section_active: false,
                section_tool: None,

                tool: NodeTool::default(),
                beam_tool: BeamTool::default(),
                properties: PropertiesLayout::default(),
                nodes: NodeDisplay::default(),
                beams,
                section_display: SectionDisplay::default(),
                node_style: &mut node_style,
                beam_style: &mut beam_style,
                section_style: &mut section_style,
                t,
                colors: GuiColors::default(),
                commands: &mut commands,
            };
            beams_frame(ui, &mut pane);
        });
        // The delta belongs to a renderer this test does not have.
        output.textures_delta.clear();
        assert!(commands.is_empty(), "drawing the frame queued {commands:?}");
        output
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text) => Some((text.galley.text().to_owned(), text.pos)),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn the_beams_frame_shows_the_local_gizmo_size_of_the_display() {
        let t = Language::default().translations();
        let painted = beams_frame_captions(
            272.0,
            BeamDisplay {
                gizmo_size: 60.0,
                ..BeamDisplay::default()
            },
        );

        // The row sits between the member's row and the hover row, and its field is a read-out
        // of the length the display draws a selected beam's local gizmo with.
        let gizmo = caption_at(&painted, t.beams_frame_gizmo);
        let size = caption_at(&painted, t.beams_frame_size);
        let hover = caption_at(&painted, t.beams_frame_hover);
        assert!(size.y < gizmo.y, "{painted:?}");
        assert!(gizmo.y < hover.y, "{painted:?}");
        // The field reads the length the display draws with, on the row of its own label.
        assert!(
            painted
                .iter()
                .any(|(text, pos)| text == "60.0" && (pos.y - gizmo.y).abs() < 1.0),
            "the field does not show 60: {painted:?}"
        );
    }

    #[test]
    fn the_beams_frame_shows_the_mid_handle_size_of_the_display() {
        let t = Language::default().translations();
        let painted = beams_frame_captions(
            272.0,
            BeamDisplay {
                middle_size: 24.0,
                ..BeamDisplay::default()
            },
        );

        // The row sits under the local gizmo and above the hover line, and its field is a
        // read-out of the mid handle the middle snapping draws with.
        let gizmo = caption_at(&painted, t.beams_frame_gizmo);
        let middle = caption_at(&painted, t.beams_frame_middle);
        let hover = caption_at(&painted, t.beams_frame_hover);
        assert!(gizmo.y < middle.y, "{painted:?}");
        assert!(middle.y < hover.y, "{painted:?}");
        assert!(
            painted
                .iter()
                .any(|(text, pos)| text == "24.0" && (pos.y - middle.y).abs() < 1.0),
            "the field does not show 24: {painted:?}"
        );
    }

    #[test]
    fn the_beams_frame_shows_the_snap_handle_size_of_the_display() {
        let t = Language::default().translations();
        let painted = beams_frame_captions(
            272.0,
            BeamDisplay {
                snap_size: 22.0,
                ..BeamDisplay::default()
            },
        );

        // The row sits under the mid handle and above the hover line, and its field is a read-out
        // of the hourglass the beam snapping draws with.
        let middle = caption_at(&painted, t.beams_frame_middle);
        let snap = caption_at(&painted, t.beams_frame_snap);
        let hover = caption_at(&painted, t.beams_frame_hover);
        assert!(middle.y < snap.y, "{painted:?}");
        assert!(snap.y < hover.y, "{painted:?}");
        assert!(
            painted
                .iter()
                .any(|(text, pos)| text == "22.0" && (pos.y - snap.y).abs() < 1.0),
            "the field does not show 22: {painted:?}"
        );
    }

    #[test]
    fn the_nodes_frame_shows_the_applied_marker_size() {
        // The field is a read-out of the preference: the size the viewport draws with,
        // in centimetres, with the unit beside it - and drawing it queues nothing.
        let captions = pane_captions_of(
            SidebarTab::Geometry,
            GeometryFrames::default(),
            NodeDisplay {
                size: 4.5,
                ..NodeDisplay::default()
            },
        );
        assert!(
            captions.iter().any(|text| text.contains("4.5")),
            "the size field does not show 4.5: {captions:?}"
        );
        assert!(
            captions.iter().any(|text| text.contains("cm")),
            "the size field has no unit: {captions:?}"
        );

        // The whole range is offered: `0` hides the markers, `10` is the largest.
        assert_eq!(NODE_SIZE_MIN, 0.0);
        assert_eq!(NODE_SIZE_MAX, 10.0);
    }

    #[test]
    fn the_nodes_frame_names_its_style_group_and_controls() {
        // The group is titled, and every control of its three rows is named: the marker
        // size in centimetres, the colour every marker is drawn with, and the extra
        // diameter and colour of each highlight ring.
        let t = Language::default().translations();
        let labels = [
            t.nodes_frame_style,
            t.nodes_frame_size,
            t.nodes_frame_color,
            t.nodes_frame_hover,
            t.nodes_frame_selected,
            t.nodes_frame_over_diameter,
        ];
        for label in labels {
            assert!(!label.is_empty(), "a style control has no name: {labels:?}");
            assert_eq!(
                labels.iter().filter(|other| **other == label).count(),
                1,
                "`{label}` names two controls: {labels:?}"
            );
        }

        let captions = pane_captions(SidebarTab::Geometry, GeometryFrames::default());
        for label in labels {
            assert!(
                captions.iter().any(|text| text == label),
                "the frame does not paint `{label}`: {captions:?}"
            );
        }

        // ... and they are told apart in every language.
        for language in Language::ALL {
            let t = language.translations();
            for label in [
                t.nodes_frame_style,
                t.nodes_frame_size,
                t.nodes_frame_color,
                t.nodes_frame_hover,
                t.nodes_frame_selected,
                t.nodes_frame_over_diameter,
            ] {
                assert!(!label.is_empty(), "{language:?}");
            }
            assert_ne!(t.nodes_frame_style, t.nodes_frame_size, "{language:?}");
            assert_ne!(t.nodes_frame_style, t.nodes_frame_color, "{language:?}");
            assert_ne!(t.nodes_frame_hover, t.nodes_frame_selected, "{language:?}");
        }
    }

    #[test]
    fn the_style_group_reads_marker_then_hover_then_selection() {
        let t = Language::default().translations();
        let painted = nodes_frame_captions(272.0);

        // The three rows follow one another: the marker, the ring around the hovered
        // node, the ring around a selected one - each with its own title.
        let style = caption_at(&painted, t.nodes_frame_style);
        let size = caption_at(&painted, t.nodes_frame_size);
        let hover = caption_at(&painted, t.nodes_frame_hover);
        let selected = caption_at(&painted, t.nodes_frame_selected);
        assert!(style.y < size.y, "the marker row is not under the title");
        assert!(size.y < hover.y, "the hover row is not under the marker");
        assert!(hover.y < selected.y, "the selection row is not last");
    }

    #[test]
    fn the_style_title_heads_one_row_that_holds_both_controls() {
        let t = Language::default().translations();
        let painted = nodes_frame_captions(272.0);

        // The title sits above the row it names ...
        let style = caption_at(&painted, t.nodes_frame_style);
        let size = caption_at(&painted, t.nodes_frame_size);
        let color = caption_at(&painted, t.nodes_frame_color);
        assert!(
            style.y < size.y,
            "the title is not above its controls: {style:?} vs {size:?}"
        );
        // ... and both controls share that one row, the colour right of the size.
        assert!(
            (size.y - color.y).abs() < 1.0,
            "size and colour are not on the same row: {size:?} vs {color:?}"
        );
        assert!(
            color.x > size.x,
            "the colour control is not right of the size field: {color:?} vs {size:?}"
        );
    }

    #[test]
    fn a_narrow_bar_drops_the_colour_under_the_size_instead_of_clipping_it() {
        // A bar too narrow for the row keeps both controls: the colour group wraps under
        // the size one rather than being clipped away behind the frame's edge.
        let t = Language::default().translations();
        let painted = nodes_frame_captions(120.0);

        let style = caption_at(&painted, t.nodes_frame_style);
        let size = caption_at(&painted, t.nodes_frame_size);
        let color = caption_at(&painted, t.nodes_frame_color);
        assert!(
            style.y < size.y,
            "the title is not above its controls: {style:?} vs {size:?}"
        );
        assert!(
            color.y > size.y,
            "the colour control did not wrap under the size: {color:?} vs {size:?}"
        );
        // ... and it is still inside the width it was given, not clipped by it.
        assert!(color.x < 120.0, "the colour control was clipped: {color:?}");
    }

    #[test]
    fn a_colour_pick_reaches_the_display_once_the_pointer_is_up() {
        // Nothing picked: nothing queued.
        let mut draft = None;
        assert_eq!(color_commit(&mut draft, false, node_color_command), None);

        // The picker writes its colour on the frames it is dragged, and that is not yet
        // a command - one pick is one line, sent on the release.
        let green = egui::Color32::from_rgb(0x00, 0xFF, 0x00);
        draft = Some(green);
        assert_eq!(
            color_commit(&mut draft, true, node_color_command),
            None,
            "a running gesture is not a command"
        );
        assert_eq!(
            draft,
            Some(green),
            "the draft holds the colour across the gesture"
        );

        // The release queues the very line the user could have typed.
        assert_eq!(
            color_commit(&mut draft, false, node_color_command),
            Some("nodes color #00FF00".to_owned())
        );
        // The draft is spent, so the frames after the pick queue nothing more.
        assert_eq!(draft, None);
        assert_eq!(color_commit(&mut draft, false, node_color_command), None);

        // Each swatch of the group queues the line of the thing it paints.
        let mut draft = Some(egui::Color32::from_rgb(0x12, 0x34, 0x56));
        assert_eq!(
            color_commit(&mut draft, false, node_hover_color_command),
            Some("nodes hover color #123456".to_owned())
        );
        let mut draft = Some(egui::Color32::from_rgb(0x12, 0x34, 0x56));
        assert_eq!(
            color_commit(&mut draft, false, node_selection_color_command),
            Some("nodes selection color #123456".to_owned())
        );
    }

    /// State of the headless drag simulation of one number field of the `Nodes` frame.
    struct SizeField {
        ctx: egui::Context,
        screen: egui::Rect,
        /// The drafts the pane keeps while a control is in a gesture.
        node_style: NodeDrafts,
        /// Lines the frame queued.
        commands: Vec<String>,
        /// Which number of the group is driven: `0` the marker size, `1` the hover
        /// diameter, `2` the selection diameter.
        which: usize,
        /// Centre of that field, taken from the number it paints.
        centre: Option<egui::Pos2>,
    }

    impl SizeField {
        fn new(which: usize) -> Self {
            Self {
                ctx: egui::Context::default(),
                screen: egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(280.0, 600.0)),
                node_style: NodeDrafts::default(),
                commands: Vec::new(),
                which,
                centre: None,
            }
        }

        /// One frame of the `Nodes` frame, with `events` as its input.
        fn frame(&mut self, events: Vec<egui::Event>) {
            let input = egui::RawInput {
                screen_rect: Some(self.screen),
                events,
                ..Default::default()
            };
            let t = Language::default().translations();
            let node_style = &mut self.node_style;
            let commands = &mut self.commands;
            let mut section_frames = SectionFrames::default();
            let mut output = self.ctx.run_ui(input, |ui| {
                ui.set_min_width(272.0);
                let mut pane = PaneData {
                    frames: GeometryFrames::default(),
                    section_frames: &mut section_frames,
                    section_active: false,
                    section_tool: None,

                    tool: NodeTool::default(),
                    beam_tool: BeamTool::default(),
                    properties: PropertiesLayout::default(),
                    nodes: NodeDisplay::default(),
                    beams: BeamDisplay::default(),
                    section_display: SectionDisplay::default(),
                    node_style,
                    beam_style: &mut BeamDrafts::default(),
                    section_style: &mut SectionStyleDrafts::default(),
                    t,
                    colors: GuiColors::default(),
                    commands,
                };
                nodes_frame(ui, &mut pane);
            });
            // The delta belongs to a renderer this test does not have.
            output.textures_delta.clear();
            // Every field writes its number as text, so the `which`-th one is where that
            // field is on screen.
            let mut seen = 0;
            for clipped in &output.shapes {
                if let egui::Shape::Text(text) = &clipped.shape
                    && text.galley.text().trim().parse::<f32>().is_ok()
                {
                    if seen == self.which {
                        self.centre = Some(text.pos + text.galley.size() * 0.5);
                        break;
                    }
                    seen += 1;
                }
            }
        }
    }

    #[test]
    fn dragging_the_size_field_queues_the_dragged_value_once() {
        let mut field = SizeField::new(0);
        field.frame(Vec::new());
        let centre = field.centre.expect("the field painted no value");
        let start = NodeDisplay::default().size();

        // Hover it, press, then drag 10 points to the left - a tenth of a centimetre per
        // point, so the field should end one centimetre below the default.
        field.frame(vec![moved(centre)]);
        field.frame(vec![button(centre, true)]);
        field.frame(vec![moved(centre - egui::vec2(10.0, 0.0))]);
        assert!(
            field.commands.is_empty(),
            "a drag must not commit while it is running: {:?}",
            field.commands
        );

        let end = centre - egui::vec2(10.0, 0.0);
        field.frame(vec![button(end, false)]);
        assert_eq!(
            field.commands.len(),
            1,
            "the release queues one line: {:?}",
            field.commands
        );
        let line = &field.commands[0];
        let size: f32 = line
            .strip_prefix("nodes size ")
            .unwrap_or_else(|| panic!("the field queues a `nodes size` line, not {line}"))
            .parse()
            .expect("the line carries a number");
        assert!(
            size < start,
            "the field committed the value it was seeded with: {line}"
        );
        assert!(
            (size - (start - 1.0)).abs() < 0.6,
            "the drag queued {line}, not ~{} cm",
            start - 1.0
        );
    }

    #[test]
    fn dragging_a_ring_field_queues_the_line_of_its_own_ring() {
        // The second and third numbers of the group are the extra diameters of the hover
        // and the selection ring: each field commits its own line, in points.
        for (which, prefix) in [
            (1, "nodes hover diameter "),
            (2, "nodes selection diameter "),
        ] {
            let mut field = SizeField::new(which);
            field.frame(Vec::new());
            let centre = field
                .centre
                .unwrap_or_else(|| panic!("field {which} painted no value"));
            let start = if which == 1 {
                NodeDisplay::default().hover_diameter()
            } else {
                NodeDisplay::default().selection_diameter()
            };

            // Drag 30 points to the right: a tenth of a point per point.
            field.frame(vec![moved(centre)]);
            field.frame(vec![button(centre, true)]);
            let end = centre + egui::vec2(30.0, 0.0);
            for step in 1..=3 {
                field.frame(vec![moved(centre + egui::vec2(10.0 * step as f32, 0.0))]);
            }
            field.frame(vec![button(end, false)]);

            assert_eq!(
                field.commands.len(),
                1,
                "the release queues one line: {:?}",
                field.commands
            );
            let line = &field.commands[0];
            let diameter: f32 = line
                .strip_prefix(prefix)
                .unwrap_or_else(|| panic!("field {which} queues `{prefix}`, not {line}"))
                .parse()
                .expect("the line carries a number");
            // The field starts on its default, and the drag adds 3 pt to it.
            assert!(
                (diameter - (start + 3.0)).abs() < 0.6,
                "the drag queued {line}, not ~{} pt",
                start + 3.0
            );
        }
    }

    #[test]
    fn the_geometry_pane_draws_its_four_frames_and_the_other_tabs_do_not() {
        let t = Language::default().translations();
        let captions = pane_captions(SidebarTab::Geometry, GeometryFrames::default());
        // The tab's own title comes first, then the frames, in the order they stack -
        // and nothing else: the frame controls are glyphs, not prose.
        assert_eq!(captions[0], t.sidebar_tab(SidebarTab::Geometry));
        let mut captions = captions.iter();
        for frame in GeometryFrame::ALL {
            let title = t.geometry_frame(frame);
            assert!(
                captions.any(|text| text == title),
                "{frame:?} is missing or out of order"
            );
        }

        // Every other tab keeps its title alone, except `Sections`, whose pane is the `New
        // Custom` button and the two frames of the editor.
        for tab in SidebarTab::ALL
            .into_iter()
            .filter(|tab| !matches!(tab, SidebarTab::Geometry | SidebarTab::Sections))
        {
            assert_eq!(
                pane_captions(tab, GeometryFrames::default()),
                [t.sidebar_tab(tab).to_owned()],
                "{tab:?}"
            );
        }
        assert_eq!(
            pane_captions(SidebarTab::Sections, GeometryFrames::default()),
            [
                t.sidebar_tab(SidebarTab::Sections).to_owned(),
                t.section_new_custom.to_owned(),
                t.section_frame_geometry.to_owned(),
                // The `Geometry` frame's one `Style` group: the point marker, the line and the
                // ring of an open point, each with its field (value and unit painted apart) and
                // its colour.
                t.sections_frame_style.to_owned(),
                t.sections_frame_point.to_owned(),
                t.sections_frame_size.to_owned(),
                "2.0".to_owned(),
                SECTION_SIZE_UNIT.to_owned(),
                t.sections_frame_color.to_owned(),
                t.sections_frame_line.to_owned(),
                t.sections_frame_width.to_owned(),
                "1.6".to_owned(),
                NODE_DIAMETER_UNIT.to_owned(),
                t.sections_frame_color.to_owned(),
                t.sections_frame_ring.to_owned(),
                t.sections_frame_over_diameter.to_owned(),
                "8.0".to_owned(),
                NODE_DIAMETER_UNIT.to_owned(),
                t.sections_frame_color.to_owned(),
                t.section_frame_tessellation.to_owned()
            ],
            "the `Sections` pane is its title, the `New Custom` button and its two frames"
        );
    }

    #[test]
    fn a_frame_controls_queue_commands_the_user_could_type() {
        assert_eq!(
            FrameIcon::NODES,
            [FrameIcon::NodeTool, FrameIcon::NodeTable]
        );
        assert_eq!(
            FrameIcon::BEAMS,
            [FrameIcon::BeamTool, FrameIcon::BeamTable]
        );
        // A control, not an implementation: it sends the line the user can type, and
        // that line is the one the command reference documents.
        assert_eq!(FrameIcon::NodeTool.command(), "model node tool toggle");
        assert_eq!(FrameIcon::NodeTable.command(), "properties tab nodes");
        assert_eq!(FrameIcon::BeamTool.command(), "model beam tool toggle");
        assert_eq!(FrameIcon::BeamTable.command(), "properties tab beams");

        // Each shows one mode, and only its own. The frames are built from a panel that is
        // put down, so no sheet icon is lit.
        let off = FrameModes {
            properties: PropertiesLayout {
                visible: false,
                ..PropertiesLayout::default()
            },
            ..FrameModes::default()
        };
        assert!(!FrameIcon::NodeTool.is_on(off));
        assert!(!FrameIcon::NodeTable.is_on(off));
        assert!(!FrameIcon::BeamTool.is_on(off));
        assert!(!FrameIcon::BeamTable.is_on(off));
        let tools = FrameModes {
            node_tool: true,
            beam_tool: true,
            properties: off.properties,
        };
        assert!(FrameIcon::NodeTool.is_on(tools));
        assert!(FrameIcon::BeamTool.is_on(tools));
        assert!(!FrameIcon::NodeTable.is_on(tools));
        assert!(!FrameIcon::BeamTable.is_on(tools));
        // The two sheet icons read the panel's tab: one of them is lit, never both.
        let nodes_sheet = FrameModes {
            properties: PropertiesLayout::default(),
            ..FrameModes::default()
        };
        assert!(FrameIcon::NodeTable.is_on(nodes_sheet));
        assert!(!FrameIcon::BeamTable.is_on(nodes_sheet));
        let beams_sheet = FrameModes {
            properties: PropertiesLayout {
                tab: PropertiesTab::Beams,
                ..PropertiesLayout::default()
            },
            ..FrameModes::default()
        };
        assert!(FrameIcon::BeamTable.is_on(beams_sheet));
        assert!(!FrameIcon::NodeTable.is_on(beams_sheet));
        // A panel put down lights neither of them.
        let hidden = FrameModes {
            properties: PropertiesLayout {
                visible: false,
                ..PropertiesLayout::default()
            },
            ..FrameModes::default()
        };
        assert!(!FrameIcon::NodeTable.is_on(hidden));
        assert!(!FrameIcon::BeamTable.is_on(hidden));
        assert!(!FrameIcon::NodeTool.is_on(nodes_sheet));
        assert!(!FrameIcon::BeamTool.is_on(beams_sheet));
    }

    #[test]
    fn every_frame_control_is_named_in_every_language() {
        for icon in FrameIcon::NODES.into_iter().chain(FrameIcon::BEAMS) {
            for language in Language::ALL {
                let label = icon.label(language.translations());
                assert!(!label.is_empty(), "{icon:?} has no name in {language:?}");
            }
        }
        // The names are translated chrome, and the two frames are told apart.
        let t = Language::default().translations();
        assert_ne!(t.nodes_frame_tool, t.nodes_frame_table);
        assert_ne!(t.beams_frame_tool, t.beams_frame_table);
    }

    /// The points a frame glyph paints, in a headless paint pass.
    fn frame_glyph(icon: FrameIcon) -> (egui::Rect, Vec<egui::Pos2>) {
        let ctx = egui::Context::default();
        let box_ = egui::Rect::from_min_size(egui::pos2(4.0, 6.0), egui::Vec2::splat(20.0));
        let mut output = ctx.run_ui(Default::default(), |ui| {
            paint_frame_icon(ui.painter(), icon, box_, egui::Color32::WHITE);
        });
        output.textures_delta.clear();

        let mut points = Vec::new();
        for clipped in &output.shapes {
            match &clipped.shape {
                egui::Shape::Circle(circle) => {
                    let radius = egui::vec2(circle.radius, circle.radius);
                    points.push(circle.center - radius);
                    points.push(circle.center + radius);
                }
                egui::Shape::LineSegment { points: ends, .. } => points.extend_from_slice(ends),
                egui::Shape::Rect(rect) => {
                    // A rectangle is bounded by its four corners.
                    let (min, max) = (rect.rect.min, rect.rect.max);
                    points.extend_from_slice(&[
                        min,
                        max,
                        egui::pos2(min.x, max.y),
                        egui::pos2(max.x, min.y),
                    ]);
                }
                _ => {}
            }
        }
        (box_, points)
    }

    #[test]
    fn every_frame_glyph_stays_inside_its_box() {
        for icon in FrameIcon::NODES.into_iter().chain(FrameIcon::BEAMS) {
            let (box_, points) = frame_glyph(icon);
            assert!(!points.is_empty(), "{icon:?} painted nothing");
            let painted = egui::Rect::from_points(&points);
            assert!(
                box_.contains_rect(painted),
                "{icon:?} paints outside its box: {painted:?} vs {box_:?}"
            );
            // ... and it is a glyph, not a dot: it fills most of the box it is given,
            // which is what makes it readable at 22 points.
            assert!(
                painted.width() > box_.width() * 0.6,
                "{icon:?} only paints {painted:?}"
            );
        }
    }

    #[test]
    fn every_frame_starts_open_and_toggles_on_its_own() {
        let mut frames = GeometryFrames::default();
        for frame in GeometryFrame::ALL {
            assert!(frames.is_open(frame), "{frame:?} does not start open");
        }

        frames.toggle(GeometryFrame::Helpers);
        assert!(!frames.is_open(GeometryFrame::Helpers));
        for frame in [
            GeometryFrame::Nodes,
            GeometryFrame::Beams,
            GeometryFrame::Settings,
        ] {
            assert!(frames.is_open(frame), "closing one frame closed {frame:?}");
        }

        frames.toggle(GeometryFrame::Helpers);
        assert!(frames.is_open(GeometryFrame::Helpers));
    }

    #[test]
    fn a_width_request_is_one_shot() {
        let mut panel = SidebarPanel::default();
        assert_eq!(panel.rect(), None);
        panel.request_width(320.0);
        assert_eq!(panel.apply_width, Some(320.0));
        // The layout pass takes it, so it is not re-applied on the next one.
        assert_eq!(panel.apply_width.take(), Some(320.0));
        assert_eq!(panel.apply_width, None);
    }

    #[test]
    fn every_tab_paints_a_glyph_inside_its_own_box() {
        for tab in SidebarTab::ALL {
            let (box_, points) = glyph(tab);
            assert!(!points.is_empty(), "{tab:?} painted nothing");
            let painted = egui::Rect::from_points(&points);
            assert!(
                box_.expand(0.01).contains_rect(painted),
                "{tab:?} paints outside its box: {painted:?} vs {box_:?}"
            );
            // ... and it is a glyph, not a dot: it fills most of the box it is
            // given, which is what makes it readable at 24 points.
            assert!(
                painted.width() > box_.width() * 0.5,
                "{tab:?} only paints {painted:?}"
            );
            assert!(
                painted.height() > box_.height() * 0.5,
                "{tab:?} only paints {painted:?}"
            );
        }
    }

    #[test]
    fn the_seven_icons_are_told_apart() {
        let painted: Vec<Vec<egui::Pos2>> =
            SidebarTab::ALL.iter().map(|tab| glyph(*tab).1).collect();
        for (index, points) in painted.iter().enumerate() {
            for other in &painted[index + 1..] {
                // An icon-only tab is only identifiable if its glyph is its own.
                assert_ne!(points, other, "two tabs paint the same glyph (tab {index})");
            }
        }
    }
    /// The `New Custom` button of the `sections` pane, driven headlessly.
    struct NewCustomButton {
        ctx: egui::Context,
        screen: egui::Rect,
        /// Whether the section editor is the view in front.
        section_active: bool,
        /// Which frames of the `sections` pane are open, as the panel keeps them.
        section_frames: SectionFrames,
        /// Lines the pane queued.
        commands: Vec<String>,
    }

    impl NewCustomButton {
        fn new() -> Self {
            Self {
                ctx: egui::Context::default(),
                screen: egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(280.0, 600.0)),
                section_active: true,
                section_frames: SectionFrames::default(),
                commands: Vec::new(),
            }
        }

        /// The same pane drawn while the 3D view is the one in front.
        fn on_the_3d_view() -> Self {
            Self {
                section_active: false,
                ..Self::new()
            }
        }

        /// One frame of the `sections` tab, answering every caption it painted with where.
        fn frame(&mut self, events: Vec<egui::Event>) -> Vec<(String, egui::Pos2)> {
            let input = egui::RawInput {
                screen_rect: Some(self.screen),
                events,
                ..Default::default()
            };
            let t = Language::default().translations();
            let mut node_style = NodeDrafts::default();
            let mut beam_style = BeamDrafts::default();
            let mut section_style = SectionStyleDrafts::default();
            let commands = &mut self.commands;
            let section_frames = &mut self.section_frames;
            let section_active = self.section_active;
            let mut output = self.ctx.run_ui(input, |ui| {
                ui.set_min_width(272.0);
                let mut pane = PaneData {
                    frames: GeometryFrames::default(),
                    section_frames,
                    section_active,
                    section_tool: None,
                    tool: NodeTool::default(),
                    beam_tool: BeamTool::default(),
                    properties: PropertiesLayout::default(),
                    nodes: NodeDisplay::default(),
                    beams: BeamDisplay::default(),
                    section_display: SectionDisplay::default(),
                    node_style: &mut node_style,
                    beam_style: &mut beam_style,
                    section_style: &mut section_style,
                    t,
                    colors: GuiColors::default(),
                    commands,
                };
                let _ = tab_content(ui, SidebarTab::Sections, FontSettings::default(), &mut pane);
            });
            // The delta belongs to a renderer this test does not have.
            output.textures_delta.clear();
            output
                .shapes
                .iter()
                .filter_map(|clipped| match &clipped.shape {
                    egui::Shape::Text(text) => Some((text.galley.text().to_owned(), text.pos)),
                    _ => None,
                })
                .collect()
        }
    }

    #[test]
    fn the_new_custom_button_queues_the_name_dialog_line() {
        let mut pane = NewCustomButton::new();
        let painted = pane.frame(Vec::new());
        // A button paints its label inside itself, so the caption is where to aim.
        let t = Language::default().translations();
        let at = caption_at(&painted, t.section_new_custom) + egui::vec2(3.0, 4.0);

        pane.frame(vec![moved(at)]);
        pane.frame(vec![button(at, true)]);
        pane.frame(vec![button(at, false)]);

        // One click is one line, and it is the line a user could have typed - the same one the
        // `Custom` item of the method menu sends.
        assert_eq!(pane.commands, ["section custom"]);
    }

    #[test]
    fn the_section_frames_are_drawn_on_the_3d_view_too() {
        // The frames stay on the pane while the 3D view is in front - only their bodies cannot
        // act there (`the_section_tool_icons_are_inert_outside_the_section_view`), so the pane
        // never changes shape when the user switches view.
        let mut pane = NewCustomButton::on_the_3d_view();
        let painted = pane.frame(Vec::new());
        let t = Language::default().translations();
        for title in [t.section_frame_geometry, t.section_frame_tessellation] {
            caption_at(&painted, title);
        }
    }

    /// The row of drawing tools of the `Geometry` frame, driven headlessly.
    ///
    /// The icons paint no text, so the row reports the rectangle it took and the test aims at
    /// one button of it by the constants the row itself lays them out with.
    struct SectionToolRow {
        ctx: egui::Context,
        screen: egui::Rect,
        /// Whether the frame is enabled - false while the 3D view is the one in front.
        enabled: bool,
        /// Rectangle the row took in the last frame.
        row: egui::Rect,
        /// Lines the row queued.
        commands: Vec<String>,
    }

    impl SectionToolRow {
        fn new(enabled: bool) -> Self {
            Self {
                ctx: egui::Context::default(),
                screen: egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(280.0, 600.0)),
                enabled,
                row: egui::Rect::NOTHING,
                commands: Vec::new(),
            }
        }

        /// Centre of the `index`-th icon of the row, in the frame the last call drew.
        fn icon_centre(&self, index: usize) -> egui::Pos2 {
            egui::pos2(
                self.row.min.x
                    + index as f32 * (FRAME_ICON_BUTTON + FRAME_ICON_SPACING)
                    + FRAME_ICON_BUTTON * 0.5,
                self.row.center().y,
            )
        }

        /// Hovers, presses and releases the `index`-th icon.
        fn click(&mut self, index: usize) {
            let at = self.icon_centre(index);
            self.frame(vec![moved(at)]);
            self.frame(vec![button(at, true)]);
            self.frame(vec![button(at, false)]);
        }

        /// Draws the row once with `events` as its input.
        fn frame(&mut self, events: Vec<egui::Event>) {
            let input = egui::RawInput {
                screen_rect: Some(self.screen),
                events,
                ..Default::default()
            };
            let t = Language::default().translations();
            let mut node_style = NodeDrafts::default();
            let mut beam_style = BeamDrafts::default();
            let mut section_frames = SectionFrames::default();
            let mut section_style = SectionStyleDrafts::default();
            let commands = &mut self.commands;
            let enabled = self.enabled;
            let row = &mut self.row;
            let mut output = self.ctx.run_ui(input, |ui| {
                ui.set_min_width(272.0);
                let mut pane = PaneData {
                    frames: GeometryFrames::default(),
                    section_frames: &mut section_frames,
                    section_active: enabled,
                    section_tool: None,
                    tool: NodeTool::default(),
                    beam_tool: BeamTool::default(),
                    properties: PropertiesLayout::default(),
                    nodes: NodeDisplay::default(),
                    beams: BeamDisplay::default(),
                    section_display: SectionDisplay::default(),
                    node_style: &mut node_style,
                    beam_style: &mut beam_style,
                    section_style: &mut section_style,
                    t,
                    colors: GuiColors::default(),
                    commands,
                };
                *row = ui
                    .add_enabled_ui(enabled, |ui| section_tools_row(ui, &mut pane))
                    .inner;
            });
            // The delta belongs to a renderer this test does not have.
            output.textures_delta.clear();
        }
    }

    #[test]
    fn a_section_tool_icon_queues_its_line() {
        let mut row = SectionToolRow::new(true);
        row.frame(Vec::new());
        // Five icons on one row, laid out in `SectionTool::ALL` order.
        assert!(
            (row.row.width() - (5.0 * FRAME_ICON_BUTTON + 4.0 * FRAME_ICON_SPACING)).abs() < 0.5,
            "the row is {:?} wide",
            row.row.width()
        );

        // Every icon flips the tool it stands for.
        for (index, tool) in SectionTool::ALL.into_iter().enumerate() {
            row.commands.clear();
            row.click(index);
            assert_eq!(row.commands, [tool.toggle_command()], "{tool:?}");
        }
    }

    #[test]
    fn the_section_tool_icons_are_inert_outside_the_section_view() {
        let mut row = SectionToolRow::new(false);
        row.frame(Vec::new());
        for index in 0..SectionTool::ALL.len() {
            row.commands.clear();
            row.click(index);
            assert!(
                row.commands.is_empty(),
                "icon {index} queued {:?} on the 3D view",
                row.commands
            );
        }
    }
}
