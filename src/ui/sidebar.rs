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
use super::gizmo::context_menu_style;
use super::material_view::MaterialView;
use super::section_view::SectionView;
use super::status_bar::status_height;
use super::tiles::PaneSlot;
use crate::app::input::UiPointerCapture;
use crate::app::settings::{
    BEAM_GIZMO_SIZE_MAX, BEAM_GIZMO_SIZE_MIN, BEAM_MIDDLE_SIZE_MAX, BEAM_MIDDLE_SIZE_MIN,
    BEAM_SIZE_MAX, BEAM_SIZE_MIN, BEAM_SNAP_SIZE_MAX, BEAM_SNAP_SIZE_MIN, BEAM_WIDTH_MAX,
    BEAM_WIDTH_MIN, BeamDisplay, BeamTool, FontSettings, GHOST_OPACITY_MAX, GHOST_OPACITY_MIN,
    GuiColors, HIGHLIGHT_DIAMETER_MAX, HIGHLIGHT_DIAMETER_MIN, MenuSettings, NODE_SIZE_MAX,
    NODE_SIZE_MIN, NodeDisplay, NodeTool, PropertiesLayout, PropertiesTab, SIDEBAR_MAX_FRACTION,
    SIDEBAR_WIDTH_MIN, SidebarLayout, SidebarSide, SidebarTab, clamp_sidebar_width,
};
use crate::command::{
    ArcMethod, BeamHighlight, CircleMethod, CommandRequest, FilletMethod, SectionMethod,
    SectionModifier, SectionTool, beam_ghost_opacity_command, beam_gizmo_size_command,
    beam_highlight_color_command, beam_middle_size_command, beam_size_command,
    beam_snap_size_command, beam_width_command, node_color_command, node_ghost_opacity_command,
    node_hover_color_command, node_hover_diameter_command, node_selection_color_command,
    node_selection_diameter_command, node_size_command, section_mesh_size_command,
    sidebar_tab_command,
};
use crate::i18n::{Language, Translations};
use crate::model::units::{format_grouped, format_number};
use crate::model::{Material, MaterialField, SectionReport, TessellationSummary};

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

/// Unit suffix of the tessellation's target edge length field: millimetres, the section's own
/// unit.
const SECTION_SIZE_UNIT: &str = " mm";

/// The line the `Section Properties` frame's axes icon queues.
const SECTION_AXES_COMMAND: &str = "section axes toggle";

/// The line the `Geometry` frame's `Center on CoG` icon queues.
const SECTION_CENTER_COMMAND: &str = "section center cog";

/// The line the `sections` pane's **save** icon - beside `New Custom` - queues: the draft
/// becomes a section of the model (or updates the one `section edit` opened).
const SECTION_SAVE_COMMAND: &str = "section save";

/// The line the `sections` pane's **save to library** icon - beside `New Custom` - queues: the
/// draft is written into the user section library.
const SECTION_SAVE_LIBRARY_COMMAND: &str = "section user save";

/// The line the `sections` pane's **load from library** icon - beside `New Custom` - queues: the
/// user section library dialog, which lists the saved profiles and adds one to the project.
const SECTION_LIBRARY_COMMAND: &str = "section user";

/// Space between every control of the `sections` pane's header row, in points: the button opens a
/// draft, the library icon opens the user library dialog and the two save icons act on the open
/// draft, so each reads apart from the next.
const SECTIONS_HEADER_GAP: f32 = 12.0;

/// The lines the other modifier icons of the `Geometry` frame's second row queue: one per
/// gesture, the very lines the console understands.
const SECTION_MOVE_COMMAND: &str = "section move";
const SECTION_ROTATE_COMMAND: &str = "section rotate";
const SECTION_ERASE_COMMAND: &str = "section erase";
const SECTION_SYMMETRY_COMMAND: &str = "section symmetry";
const SECTION_SCALE_COMMAND: &str = "section scale";
const SECTION_COPY_COMMAND: &str = "section copy";
/// The line the `Offset` icon of the `Geometry` frame's second row queues.
const SECTION_OFFSET_COMMAND: &str = "section offset";

/// The target edge length the `Size:` field of the `Tessellation` frame accepts, in millimetres.
const SECTION_MESH_SIZE_MIN: f32 = 0.1;
const SECTION_MESH_SIZE_MAX: f32 = 1000.0;

/// The line the `Tessellation` frame's eye icon queues: it shows or hides the mesh.
const SECTION_MESH_SHOW_COMMAND: &str = "section mesh show toggle";

/// The line the `Tessellation` frame's local-density icon queues: it arms or puts down the
/// gesture that densifies the mesh along picked objects.
const SECTION_MESH_DENSITY_COMMAND: &str = "section mesh density toggle";

/// The line the cursor icon of the `Geometry` frame queues: the editor's selection mode.
const SECTION_SELECT_COMMAND: &str = "section tool select";

/// The line the **construction** toggle that closes the `Geometry` frame's tool row queues.
const SECTION_CONSTRUCTION_COMMAND: &str = "section construction toggle";

/// Minimum space between a `Section Properties` label and its number inside one cell, in egui
/// points.
const PROPERTY_LABEL_GAP: f32 = 8.0;

/// Space between the two columns of the `Section Properties` table, in egui points.
const PROPERTY_COLUMN_GAP: f32 = 16.0;

/// Space between the label line and the number line of a `Section Properties` cell that had to
/// stack (a pane narrower than one cell), in egui points.
const PROPERTY_LINE_GAP: f32 = 1.0;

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
    /// The two rows of tools of the editor: the drawing tools, then the modifiers.
    Geometry = 0,
    /// The mesh the finished outline is triangulated into.
    Tessellation = 1,
    /// What the closed contour of the draft measures: the read-only numbers and the axes button.
    Properties = 2,
}

impl SectionFrame {
    /// Every frame, in the order the pane stacks them.
    pub(crate) const ALL: [Self; 3] = [Self::Geometry, Self::Tessellation, Self::Properties];

    /// The translated title of the frame.
    fn label(self, t: &Translations) -> &'static str {
        match self {
            Self::Geometry => t.section_frame_geometry,
            Self::Tessellation => t.section_frame_tessellation,
            Self::Properties => t.section_frame_properties,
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

/// The collapsible frames of the `materials` pane, in the order the pane stacks them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum MaterialFrame {
    /// Loading, creating and saving a material.
    Loading = 0,
    /// The name, the standard and the nine characteristics of the material being edited.
    Characteristics = 1,
}

impl MaterialFrame {
    /// Every frame, in the order the pane stacks them.
    pub(crate) const ALL: [Self; 2] = [Self::Loading, Self::Characteristics];

    /// The translated title of the frame.
    fn label(self, t: &Translations) -> &'static str {
        match self {
            Self::Loading => t.material_frame_loading,
            Self::Characteristics => t.material_frame_characteristics,
        }
    }
}

/// Which frames of the `materials` pane are open, in [`MaterialFrame::ALL`] order.
///
/// The same widget-owned transient as [`GeometryFrames`]: no command sets it, so it is not
/// written to `current.toml` (`.clinerules/40-command-first.md`, *allowed direct writes*).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct MaterialFrames([bool; MaterialFrame::ALL.len()]);

impl MaterialFrames {
    /// Every frame open: the pane starts with the whole tab expanded.
    fn all_open() -> Self {
        Self([true; MaterialFrame::ALL.len()])
    }

    /// Whether `frame` is open.
    pub(crate) fn is_open(self, frame: MaterialFrame) -> bool {
        self.0[frame as usize]
    }

    /// Closes `frame` if it is open and opens it if it is closed.
    pub(crate) fn toggle(&mut self, frame: MaterialFrame) {
        let open = &mut self.0[frame as usize];
        *open = !*open;
    }

    /// Opens `frame` - it is open from here on, whether it was open or closed.
    pub(crate) fn open(&mut self, frame: MaterialFrame) {
        self.0[frame as usize] = true;
    }
}

impl Default for MaterialFrames {
    fn default() -> Self {
        Self::all_open()
    }
}

/// Opens the frame a newly loaded material wants in view: `material custom`, `material load`,
/// `material edit` and `material add` each give the tab a material and bump
/// [`MaterialView::opened`], so a pane that last saw an older count knows a material just arrived
/// and opens the `Material Characteristics` frame with its fields.
///
/// `seen` is the count the pane last acted on; it is taken here so one material opens the frame
/// once - the user may still collapse it until the next material loads. Answers whether the
/// frames changed (the caller asks for the redraw).
fn reveal_loaded_material(frames: &mut MaterialFrames, seen: &mut u64, opened: u64) -> bool {
    if *seen == opened {
        return false;
    }
    *seen = opened;
    frames.open(MaterialFrame::Characteristics);
    true
}

/// The values the `Material Characteristics` fields are editing, kept across the frames of a
/// gesture.
///
/// The same rule as [`NodeDrafts`]: egui writes into a `DragValue` only on the frames it is
/// dragged and a `TextEdit` holds its buffer while it has the focus, so a value in flight lives
/// outside the draft; at rest every entry is `None` and its control follows the material being
/// edited again.
#[derive(Debug, Default)]
struct MaterialDrafts {
    /// The name being typed, while the name field holds the focus.
    name: Option<String>,
    /// The standard being typed, while its field holds the focus.
    standard: Option<String>,
    /// The value of each characteristic in flight, in the engineering unit of the field, by
    /// [`MaterialField::ALL`] index.
    fields: [Option<f64>; MaterialField::ALL.len()],
}

impl MaterialDrafts {
    /// Forgets every value in flight: the fields follow the material again.
    fn clear(&mut self) {
        *self = Self::default();
    }

    /// The index `field` takes in [`Self::fields`].
    fn index(field: MaterialField) -> usize {
        MaterialField::ALL
            .iter()
            .position(|other| *other == field)
            .unwrap_or(0)
    }

    /// The value `field` is showing, in flight while the field is being edited.
    fn value(&self, field: MaterialField) -> Option<f64> {
        self.fields[Self::index(field)]
    }

    /// Keeps `value` in flight for `field`.
    fn set_value(&mut self, field: MaterialField, value: f64) {
        self.fields[Self::index(field)] = Some(value);
    }

    /// Drops the value in flight for `field`.
    fn clear_value(&mut self, field: MaterialField) {
        self.fields[Self::index(field)] = None;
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

/// The value the `Tessellation` frame's `Size:` field is editing while it is being dragged or
/// typed in.
///
/// The same rule as [`NodeDrafts`]: egui writes into a `DragValue` only on the frames it is
/// dragged, so a value in flight lives outside the draft; at rest the field follows the draft's
/// own target edge length again.
#[derive(Debug, Default)]
struct SectionMeshDrafts {
    /// Target edge length of the tessellation in flight, in millimetres - the `Tessellation`
    /// frame's `Size:` field.
    mesh_size: Option<f32>,
}

/// What the `Tessellation` frame draws from: the mesh summary, the draft's target edge length,
/// whether the mesh is painted on the canvas and whether the local-density gesture is in hand.
#[derive(Debug, Clone, Copy)]
struct SectionMeshPanel {
    /// The summary of the mesh, `None` while no mesh exists.
    summary: Option<TessellationSummary>,
    /// The draft's global target edge length, in millimetres.
    size_mm: f32,
    /// Whether the mesh is painted on the canvas (`section mesh show`).
    shown: bool,
    /// Whether the local-density gesture is in hand (`section mesh density`): its icon reads lit.
    density: bool,
}

impl Default for SectionMeshPanel {
    /// The values a fresh draft has: no mesh yet, the default target edge length, the mesh shown
    /// and no local-density gesture in hand.
    fn default() -> Self {
        Self {
            summary: None,
            // The default target edge length of a draft, in millimetres.
            size_mm: (crate::model::DEFAULT_MESH_SIZE * 1000.0) as f32,
            shown: true,
            density: false,
        }
    }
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
    /// The `Tessellation` frame's `Size:` field, while it is being dragged or typed in.
    section_drafts: SectionMeshDrafts,
    /// Frames of the `materials` pane, open or closed.
    material_frames: MaterialFrames,
    /// The [`MaterialView::opened`] count the frames above were last told about: a newer count
    /// is a material just loaded into the tab, whose `Material Characteristics` frame opens.
    material_seen: u64,
    /// Values the `Material Characteristics` fields are editing, while they are editing them.
    material_drafts: MaterialDrafts,
    /// Where the tile workspace put the pane this frame; [`PaneSlot::Unmanaged`]
    /// keeps the bar computing its own docked strip.
    pub(crate) pane: PaneSlot,
    /// Whether one of the `Geometry` frame's **method menus** (the circle's, the arc's or the
    /// fillet's) is open. Mirrored from the pass, so `Modals` (and through it `Esc` and the
    /// keyboard shortcuts) and the pointer capture know a menu is up while it is.
    menu_open: bool,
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

    /// Whether a method menu of the `Geometry` frame is open.
    ///
    /// It answers `Esc` itself, so it owns the key for the same reason a dialog does: the
    /// shortcut and the tool in hand stay put while it is up.
    pub(crate) fn menu_open(&self) -> bool {
        self.menu_open
    }

    /// Marks a method menu open, as the pass that draws the tool row leaves the bar: a headless
    /// test stands where that pass does.
    #[cfg(test)]
    pub(crate) fn open_method_menu(&mut self) {
        self.menu_open = true;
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
    /// The material the `Materials` tab is editing: its draft and whether it is unsaved.
    material: Res<'w, MaterialView>,
    /// The contextual-menu look the circle icon's method menu is drawn with.
    menu: Res<'w, MenuSettings>,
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
        // when the bar comes back - and so does a method menu, which the pass of a hidden
        // bar no longer draws.
        panel.node_style = NodeDrafts::default();
        panel.beam_style = BeamDrafts::default();
        panel.material_drafts.clear();
        panel.menu_open = false;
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
    // A material just given to the tab - `material custom|load|edit|add`, a click on a row of
    // the `Materials` sheet or of the library dialog - opens the `Material Characteristics`
    // frame, so its fields are in view the moment there is a material to show.
    let panel_state = &mut *panel;
    if reveal_loaded_material(
        &mut panel_state.material_frames,
        &mut panel_state.material_seen,
        modes.material.opened(),
    ) {
        redraw.write(RequestRedraw);
    }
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
    let section_drafts = &mut panel.section_drafts;
    let section_frames = &mut panel.section_frames;
    let material_frames = &mut panel.material_frames;
    let material_drafts = &mut panel.material_drafts;
    // The section frames act on the section editor, so they are usable only while it is
    // the view in front: `publish_slots` hid its pane when the 3D view took the workspace.
    let section_active = matches!(modes.section.pane, PaneSlot::At(_));
    let section_pane = match modes.section.pane {
        PaneSlot::At(rect) => Some(rect),
        _ => None,
    };
    // Whether a method menu of the `Geometry` frame is open this pass - filled in by the tool
    // row while it draws, and mirrored below so the pointer capture and `Modals` know.
    let mut menu_open = false;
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
                                section_has_objects: modes.section.has_geometry(),
                                section_savable: modes.section.savable(),
                                section_pane,
                                section_modifier: modes.section.modifier(),
                                section_construction: modes.section.pick_is_construction()
                                    || modes.section.selecting_construction(),
                                section_report: modes.section.report(),
                                section_axes: modes.section.axes_shown(),
                                section_mesh: SectionMeshPanel {
                                    summary: modes.section.mesh_summary(),
                                    size_mm: (modes.section.mesh_size() * 1000.0) as f32,
                                    shown: modes.section.mesh_shown(),
                                    density: modes.section.densifying(),
                                },
                                menu: *modes.menu,
                                tool: *modes.tool,
                                beam_tool: *modes.beam_tool,
                                properties: *modes.properties,
                                nodes: *nodes,
                                beams: *beams,
                                node_style,
                                beam_style,
                                section_drafts,
                                material: modes.material.draft(),
                                material_frames,
                                material_drafts,
                                t,
                                colors: chrome_colors,
                                commands: &mut queued,
                                menu_open: false,
                            };
                            toggled = tab_content(ui, active, *fonts, &mut pane);
                            menu_open = pane.menu_open;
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
            PaneToggle::Material(frame) => panel.material_frames.toggle(frame),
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
    // pointers that land on it - and a **method menu** the bar opened owns the pointer too:
    // the click that dismisses it in the view must close the menu and nothing else (the
    // canvas' own right-click menu keeps the same rule).
    let hovered = ctx
        .input(|input| input.pointer.hover_pos())
        .is_some_and(|pos| outer.contains(pos));
    capture.capture(hovered || menu_open);
    // ... and a menu the bar opened says so on its own, so a view can tell it from a panel
    // that merely sits under the pointer (the section canvas ignores the click that dismisses
    // the menu without stopping to work on its own surface).
    capture.capture_menu(menu_open);
    // Mirror the open menu for `Modals`, so `Esc` closes it instead of putting the tool in
    // hand down behind it and the keyboard shortcuts stay inert while it is up.
    panel.menu_open = menu_open;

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
    /// Whether the section draft holds anything to act on - a point, a line or a circle: the
    /// modifiers are enabled as soon as one object is drawn and inert on an empty draft.
    section_has_objects: bool,
    /// Whether the section draft can be saved - every chain closed, no loose point: the two save
    /// icons beside `New Custom` are enabled by it, and by the editor being the view in front.
    section_savable: bool,
    /// The rectangle of the section editor's canvas while it is the view in front, `None` while
    /// it is hidden or the 3D view took the workspace. A method menu open over a click in that
    /// rectangle takes the menu's **first** method.
    section_pane: Option<egui::Rect>,
    /// The modifier gesture in the section editor's hand, `None` while none is.
    section_modifier: Option<SectionModifier>,
    /// Whether every picked line and circle is a construction object (the pick holds at least
    /// one): the construction toggle icon reads as lit.
    section_construction: bool,
    /// What the section draft measures right now, `None` while no draft is open.
    section_report: Option<SectionReport>,
    /// Whether the section axes gizmo is shown (`section axes on`).
    section_axes: bool,
    /// What the `Tessellation` frame draws from: the mesh summary, the target edge length, the
    /// show flag and the mesh tool in hand.
    section_mesh: SectionMeshPanel,
    /// The material the `Materials` tab is editing, `None` while none is - borrowed from the view
    /// so drawing the pane allocates nothing.
    material: Option<&'a Material>,
    /// Which frames of the `materials` pane are open.
    material_frames: &'a mut MaterialFrames,
    /// Values the `Material Characteristics` fields are editing.
    material_drafts: &'a mut MaterialDrafts,
    /// The contextual-menu look the circle icon's method menu is drawn with.
    menu: MenuSettings,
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
    /// Values the `Nodes` frame's controls are editing, kept across the frames of a gesture.
    node_style: &'a mut NodeDrafts,
    /// Values the `Beams` frame's controls are editing.
    beam_style: &'a mut BeamDrafts,
    /// The `Tessellation` frame's `Size:` field, while it is being dragged or typed in.
    section_drafts: &'a mut SectionMeshDrafts,
    /// Translated chrome.
    t: &'a Translations,
    /// The chrome colours.
    colors: GuiColors,
    /// Lines a control queued during this pass.
    commands: &'a mut Vec<String>,
    /// Whether a method menu of the `Geometry` frame is open this pass - the circle's, the
    /// arc's or the fillet's. The tool row fills it in; the panel mirrors it for `Modals` and
    /// the pointer capture.
    menu_open: bool,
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
    /// A frame of the `materials` pane.
    Material(MaterialFrame),
}

/// Draws the content pane of the highlighted tab and reports the frame whose header
/// was clicked.
///
/// Only the tab's own title and its controls are drawn - no explanation, no
/// placeholder prose: the chrome names the control and nothing else
/// (`.clinerules/20-bevy.md`). The `geometry` and `sections` tabs are the ones with controls
/// today: their panes are columns of collapsible frames.
///
/// Everything under the title scrolls when it is taller than the pane: a vertical slider shows
/// at the pane's edge (only when the content really overflows) and the content also follows the
/// mouse wheel, so no tab ever clips its last control away. The offset is per tab, so switching
/// tabs comes back where the user left off.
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

    egui::ScrollArea::vertical()
        .id_salt(("rfea_sidebar_pane_scroll", tab.name()))
        .auto_shrink([false, false])
        .show(ui, |ui| match tab {
            SidebarTab::Geometry => geometry_frames(ui, pane).map(PaneToggle::Geometry),
            SidebarTab::Sections => sections_frame(ui, pane).map(PaneToggle::Section),
            SidebarTab::Materials => materials_frame(ui, pane).map(PaneToggle::Material),
            _ => None,
        })
        .inner
}

/// Draws the `sections` pane: the `New Custom` button with the two save icons beside it, and the
/// frames of the editor.
///
/// The button opens the custom-section name dialog by queueing the `section custom` line - the
/// very line the `Custom` item of the `Sections` sheet's method menu queues, so a click here and
/// a typed line are the same action. The two saves beside it - a floppy disk (`section save`) and
/// a down arrow into a tray (`section user save`) - queue saving the open draft into the project
/// or into the user library. The editor the dialog opens lives in its own tab beside the
/// 3D view, not in this pane, so the icons and the frames below act on it and are disabled while
/// the 3D view is the one in front.
fn sections_frame(ui: &mut egui::Ui, pane: &mut PaneData<'_>) -> Option<SectionFrame> {
    ui.add_space(FRAME_FIELD_GAP);
    // The button and the two save controls beside it share one row. The label takes the pane
    // surface's own foreground, like the title above it, so a light dialog colour keeps it
    // readable; the save controls are icon-only buttons - their names are the hover text - and
    // are inert while the editor is not the view in front or the draft cannot be saved.
    let save_enabled = pane.section_active && pane.section_savable;
    let t = pane.t;
    let colors = pane.colors;
    // A *wrapped* row: the icons drop under the button on a pane too narrow for all four, so the
    // row never widens the pane (the property table below reads the pane's width).
    ui.horizontal_wrapped(|ui| {
        let label = egui::RichText::new(t.section_new_custom)
            .color(chrome::foregrounds(colors.background_dialog).strong);
        if ui.button(label).clicked() {
            pane.commands.push(SectionMethod::Custom.command());
        }
        // A gap between every control: the library icon opens the user section library dialog at
        // any time, the two save icons act on the open draft.
        ui.add_space(SECTIONS_HEADER_GAP);
        if section_library_icon(ui, t, colors) {
            pane.commands.push(SECTION_LIBRARY_COMMAND.to_owned());
        }
        ui.add_space(SECTIONS_HEADER_GAP);
        ui.add_enabled_ui(save_enabled, |ui| {
            if section_save_icon(ui, t, colors) {
                pane.commands.push(SECTION_SAVE_COMMAND.to_owned());
            }
            ui.add_space(SECTIONS_HEADER_GAP);
            if section_save_library_icon(ui, t, colors) {
                pane.commands.push(SECTION_SAVE_LIBRARY_COMMAND.to_owned());
            }
        });
    });

    let mut toggled = None;
    let frames = *pane.section_frames;
    let colors = pane.colors;
    let active = pane.section_active;
    ui.add_space(FRAMES_TOP_GAP);
    for frame in SectionFrame::ALL {
        let open = frames.is_open(frame);
        let title = frame.label(pane.t);
        if chrome::collapsible(ui, colors, active, open, title, |body| match frame {
            SectionFrame::Geometry => {
                section_tools_row(body, pane);
                section_modifiers_row(body, pane);
            }
            SectionFrame::Tessellation => section_tessellation_group(body, pane),
            SectionFrame::Properties => section_properties_group(body, pane),
        }) {
            toggled = Some(frame);
        }
        ui.add_space(FRAME_GAP);
    }
    toggled
}

/// Draws the `materials` pane: the `Material Loading` frame with its five icons and the
/// `Material Characteristics` frame with the fields of the material being edited.
fn materials_frame(ui: &mut egui::Ui, pane: &mut PaneData<'_>) -> Option<MaterialFrame> {
    let mut toggled = None;
    let frames = *pane.material_frames;
    let colors = pane.colors;
    ui.add_space(FRAMES_TOP_GAP);
    for frame in MaterialFrame::ALL {
        let open = frames.is_open(frame);
        let title = frame.label(pane.t);
        if chrome::collapsible(ui, colors, true, open, title, |body| match frame {
            MaterialFrame::Loading => material_loading_group(body, pane),
            MaterialFrame::Characteristics => material_characteristics_group(body, pane),
        }) {
            toggled = Some(frame);
        }
        ui.add_space(FRAME_GAP);
    }
    toggled
}

/// The command the `load from the default library` icon queues.
const MATERIAL_LIBRARY_DEFAULT_COMMAND: &str = "material library default";

/// The command the `load from the user library` icon queues.
const MATERIAL_LIBRARY_USER_COMMAND: &str = "material library user";

/// The command the `create custom material` icon queues.
const MATERIAL_CUSTOM_COMMAND: &str = "material custom";

/// The command the `save for the project` icon queues.
const MATERIAL_SAVE_COMMAND: &str = "material save";

/// The command the `save in the user library` icon queues.
const MATERIAL_SAVE_USER_COMMAND: &str = "material user save";

/// Draws the `Material Loading` frame: the five icon-only controls that load a material into the
/// tab, start a custom one and save the one being edited.
///
/// The two library icons open the library dialog (`material library default|user`), the plus
/// opens a blank custom material (`material custom`); the two save icons act on the material
/// being edited (the floppy stores it in the project, the tray in the user library) and are
/// inert while the tab edits nothing.
fn material_loading_group(ui: &mut egui::Ui, pane: &mut PaneData<'_>) {
    let t = pane.t;
    let colors = pane.colors;
    let has_draft = pane.material.is_some();
    let commands = &mut *pane.commands;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = FRAME_ICON_SPACING;
        if material_frame_icon(ui, colors, t.material_load_default, paint_load_default_icon) {
            commands.push(MATERIAL_LIBRARY_DEFAULT_COMMAND.to_owned());
        }
        if material_frame_icon(ui, colors, t.material_load_user, paint_library_icon) {
            commands.push(MATERIAL_LIBRARY_USER_COMMAND.to_owned());
        }
        if material_frame_icon(ui, colors, t.material_new, paint_new_material_icon) {
            commands.push(MATERIAL_CUSTOM_COMMAND.to_owned());
        }
        ui.add_enabled_ui(has_draft, |ui| {
            if material_frame_icon(ui, colors, t.material_save_project, paint_save_icon) {
                commands.push(MATERIAL_SAVE_COMMAND.to_owned());
            }
            if material_frame_icon(ui, colors, t.material_save_user, paint_save_library_icon) {
                commands.push(MATERIAL_SAVE_USER_COMMAND.to_owned());
            }
        });
    });
}

/// Draws the `Material Characteristics` frame: the name and the standard of the material being
/// edited and its nine characteristics, every field editable.
///
/// An empty frame body while the tab edits nothing (no prose, no controls to pretend). Each
/// characteristic is a `DragValue` in the engineering unit of the field, kept in flight across
/// the gesture ([`MaterialDrafts`]) and committed as one `material set <field> <value>` line when
/// the drag or the typed edit ends; the two text fields commit `material name "<name>"` and
/// `material standard "<text>"` when they lose the focus. A value that did not change queues
/// nothing.
fn material_characteristics_group(ui: &mut egui::Ui, pane: &mut PaneData<'_>) {
    let Some(material) = pane.material else {
        return;
    };
    let t = pane.t;
    let drafts = &mut *pane.material_drafts;
    let commands = &mut *pane.commands;

    // The name: a text field committed when it loses the focus, as one `material name` line.
    ui.add_space(FRAME_FIELD_GAP);
    ui.horizontal(|ui| {
        ui.label(t.material_name);
        let mut text = drafts.name.clone().unwrap_or_else(|| material.name.clone());
        let response = material_text_field(ui, &mut text);
        if response.has_focus() {
            drafts.name = Some(text);
        } else if response.lost_focus() {
            let typed = text.trim().to_owned();
            drafts.name = None;
            if !typed.is_empty() && typed != material.name {
                commands.push(material_name_command(&typed));
            }
        } else {
            drafts.name = None;
        }
    });

    // The standard: the same field, committed as one `material standard` line.
    ui.add_space(FRAME_FIELD_GAP);
    ui.horizontal(|ui| {
        ui.label(t.material_standard);
        let mut text = drafts
            .standard
            .clone()
            .unwrap_or_else(|| material.standard.clone().unwrap_or_default());
        let response = material_text_field(ui, &mut text);
        if response.has_focus() {
            drafts.standard = Some(text);
        } else if response.lost_focus() {
            let typed = text.trim().to_owned();
            drafts.standard = None;
            let current = material.standard.clone().unwrap_or_default();
            if typed != current {
                commands.push(material_standard_command(&typed));
            }
        } else {
            drafts.standard = None;
        }
    });

    // The nine characteristics, in the order of `MaterialField::ALL`.
    for field in MaterialField::ALL {
        ui.add_space(FRAME_FIELD_GAP);
        ui.horizontal(|ui| {
            ui.label(field_label(field, t));
            let unit = value_unit(field);
            let mut value = drafts
                .value(field)
                .unwrap_or_else(|| field.to_unit(material.value(field)));
            let mut drag = egui::DragValue::new(&mut value)
                .speed(drag_speed(field))
                .max_decimals(2);
            if !unit.is_empty() {
                drag = drag.suffix(format!(" {unit}"));
            }
            let response = ui.add(drag);
            if response.dragged() || response.has_focus() {
                drafts.set_value(field, value);
            } else if response.drag_stopped() || response.lost_focus() {
                drafts.clear_value(field);
                let current = field.to_unit(material.value(field));
                if (value - current).abs() > 1e-9 {
                    commands.push(material_set_command(field, value));
                }
            } else {
                drafts.clear_value(field);
            }
        });
    }
}

/// One single-line text field of the frame: the width the row leaves, small padding.
fn material_text_field(ui: &mut egui::Ui, text: &mut String) -> egui::Response {
    ui.add(
        egui::TextEdit::singleline(text)
            .desired_width(f32::INFINITY)
            .margin(egui::Margin::symmetric(2, 0)),
    )
}

/// The translated name of one characteristic.
fn field_label(field: MaterialField, t: &Translations) -> &'static str {
    match field {
        MaterialField::Young => t.material_young,
        MaterialField::Poisson => t.material_poisson,
        MaterialField::Shear => t.material_shear,
        MaterialField::Density => t.material_density,
        MaterialField::Expansion => t.material_expansion,
        MaterialField::Yield => t.material_yield,
        MaterialField::Tensile => t.material_tensile,
        MaterialField::Conductivity => t.material_conductivity,
        MaterialField::SpecificHeat => t.material_specific_heat,
    }
}

/// The unit symbol a characteristic is shown with; empty for the dimensionless one.
fn value_unit(field: MaterialField) -> &'static str {
    match field {
        MaterialField::Poisson => "",
        other => other.unit(),
    }
}

/// How fast a `DragValue` of `field` moves per point of drag, in the unit of the field.
fn drag_speed(field: MaterialField) -> f64 {
    match field {
        MaterialField::Young | MaterialField::Shear => 1.0,
        MaterialField::Poisson => 0.01,
        MaterialField::Density => 10.0,
        MaterialField::Expansion => 0.1,
        MaterialField::Yield | MaterialField::Tensile => 1.0,
        MaterialField::Conductivity => 0.5,
        MaterialField::SpecificHeat => 5.0,
    }
}

/// The line the name field queues: `material name "<name>"`.
fn material_name_command(name: &str) -> String {
    format!("material name \"{}\"", name.replace('"', ""))
}

/// The line the standard field queues: `material standard "<text>"`.
fn material_standard_command(standard: &str) -> String {
    format!("material standard \"{}\"", standard.replace('"', ""))
}

/// The line a characteristic field queues: `material set <field> <value>`.
fn material_set_command(field: MaterialField, value: f64) -> String {
    let rounded = (value * 1e6).round() / 1e6;
    format!("material set {} {}", field.token(), format_number(rounded))
}

/// Draws one icon-only control of the `Material Loading` frame and returns whether it was
/// clicked.
///
/// Drawn like [`section_frame_icon`]: the top-level shade under the pointer, the glyph painted
/// by `paint`, and the translated name as the hover text. A disabled control takes no click.
fn material_frame_icon(
    ui: &mut egui::Ui,
    colors: GuiColors,
    label: &'static str,
    paint: impl FnOnce(&egui::Painter, egui::Rect, egui::Color32),
) -> bool {
    let (response, enabled) = section_frame_icon(ui, false, colors, paint);
    if !enabled {
        return false;
    }
    response.on_hover_text(label).clicked()
}

/// Draws the `Section Properties` frame: the control that shows the section axes, the read-only
/// numbers the closed contour of the draft measures and the warning while an unclosed contour is
/// being edited.
///
/// The axes control heads the frame, right under its title: an icon-only button (its translated
/// name is the hover text) that queues `section axes toggle`, the line the console understands,
/// and reads lit while the gizmo is shown. It is inert while no closed contour encloses an area
/// and while the frame itself cannot act (the 3D view is in front).
///
/// Every number is a `Label` - a read-out of the draft, never an input - rounded to two decimals
/// with a `,` thousand separator ([`format_grouped`]), in millimetres or centimetres by the size
/// of the section.
fn section_properties_group(ui: &mut egui::Ui, pane: &mut PaneData<'_>) {
    let t = pane.t;
    let report = pane.section_report;
    let measurements = report.and_then(|report| report.measurements);
    let colors = pane.colors;
    let axes = pane.section_axes;
    let commands = &mut *pane.commands;

    // The axes icon is the first control of the frame body, flush under the frame title. It is
    // drawn by `section_frame_icon`, which takes the frame's own foregrounds - so a hovered
    // control never letters itself with the drag-edge colour.
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = FRAME_ICON_SPACING;
        ui.add_enabled_ui(measurements.is_some(), |ui| {
            if section_axes_icon(ui, axes, t, colors) {
                commands.push(SECTION_AXES_COMMAND.to_owned());
            }
        });
    });

    if report.is_some_and(|report| report.open) {
        ui.add_space(FRAME_FIELD_GAP);
        let color = chrome::warning(colors.background_top);
        ui.add(egui::Label::new(
            egui::RichText::new(t.section_properties_warning).color(color),
        ));
    }

    if let Some(measurements) = measurements {
        ui.add_space(FRAME_FIELD_GAP);
        let units = measurements.units();
        let (length, area) = (units.length_unit(), units.area_unit());
        let (third, fourth) = (units.cubic_unit(), units.fourth_unit());
        let centroid = measurements.centroid_mm();
        let value = |number: f64, unit: &str| format!("{} {unit}", format_grouped(number));
        // The centroidal `Y`/`Z` matrix and, beside it, the principal values it resolves to: `Iu`
        // is the larger one (`Iu >= Iv`), about the `u` axis the axes gizmo draws.
        let rows: [(String, String); 14] = [
            (
                t.section_properties_perimeter.to_owned(),
                value(measurements.perimeter(units), length),
            ),
            (
                t.section_properties_area.to_owned(),
                value(measurements.area(units), area),
            ),
            (
                format!("{} y", t.section_properties_cog),
                value(centroid.x, "mm"),
            ),
            (
                format!("{} z", t.section_properties_cog),
                value(centroid.y, "mm"),
            ),
            ("Iy".to_owned(), value(measurements.iy(units), fourth)),
            ("Iz".to_owned(), value(measurements.iz(units), fourth)),
            ("Iyz".to_owned(), value(measurements.iyz(units), fourth)),
            ("α".to_owned(), value(measurements.angle_degrees(), "deg")),
            ("Iu".to_owned(), value(measurements.iu(units), fourth)),
            ("Iv".to_owned(), value(measurements.iv(units), fourth)),
            ("rGu".to_owned(), value(measurements.rgu(units), length)),
            ("rGv".to_owned(), value(measurements.rgv(units), length)),
            ("Wel.u".to_owned(), value(measurements.wel_u(units), third)),
            ("Wel.v".to_owned(), value(measurements.wel_v(units), third)),
        ];
        // The numbers are tabulated: each pair of `rows` is one table line in two columns -
        // labels flush left, numbers flush right, both columns lined up vertically - or two
        // lines in one column when the pane is too narrow for both (`property_table`).
        let table = property_table(ui, &rows);
        property_rows(ui, &rows, table);
    }
}

/// Draws the `Tessellation` frame: the icons that show or hide the mesh and arm the local-density
/// gesture, the target edge length of the mesh and the read-out of what the mesh holds.
///
/// The mesh itself is derived from the draft - the editor builds it the moment a contour closes
/// and rebuilds it for every edit - so the frame holds no button that builds or drops it. Two
/// icon-only controls head the body, flush under the frame title (their translated names are the
/// hover text, both inert while the draft holds no mesh): the **eye**, lit while the mesh is
/// painted, which queues `section mesh show toggle`, then the **local-density** tool, lit while
/// its gesture is in hand, which queues `section mesh density toggle` - the gesture asks for the
/// objects to densify and then for the increase factor. The `Size:` field is a draft across the
/// gesture (like the `Style` fields) and queues one `section mesh size` line when it ends. The
/// read-out below prints the numbers the mesh holds - names and numbers only, no prose.
fn section_tessellation_group(ui: &mut egui::Ui, pane: &mut PaneData<'_>) {
    let t = pane.t;
    let colors = pane.colors;
    let summary = pane.section_mesh.summary;
    let shown = pane.section_mesh.shown;
    let density = pane.section_mesh.density;

    // The eye and the local-density tool are the first controls of the frame body, flush under
    // the frame title, like the axes icon of `Section Properties`. Both are drawn by
    // `section_frame_icon`, which takes the frame's own foregrounds - so a hovered control never
    // letters itself with the drag-edge colour.
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = FRAME_ICON_SPACING;
        ui.add_enabled_ui(summary.is_some(), |ui| {
            if section_mesh_eye_icon(ui, shown, t, colors) {
                pane.commands.push(SECTION_MESH_SHOW_COMMAND.to_owned());
            }
            if section_mesh_density_icon(ui, density, t, colors) {
                pane.commands.push(SECTION_MESH_DENSITY_COMMAND.to_owned());
            }
        });
    });

    // The `Size:` field: the global target edge length in millimetres, one line when it ends.
    ui.add_space(FRAME_FIELD_GAP);
    ui.horizontal(|ui| {
        ui.label(t.section_mesh_size);
        let mut value = pane
            .section_drafts
            .mesh_size
            .unwrap_or(pane.section_mesh.size_mm);
        let response = ui.add(
            egui::DragValue::new(&mut value)
                .speed(0.5)
                .range(SECTION_MESH_SIZE_MIN..=SECTION_MESH_SIZE_MAX)
                .max_decimals(2)
                .suffix(SECTION_SIZE_UNIT),
        );
        if response.dragged() || response.has_focus() {
            pane.section_drafts.mesh_size = Some(value);
        } else if response.drag_stopped() || response.lost_focus() {
            pane.section_drafts.mesh_size = None;
            pane.commands.push(section_mesh_size_command(value));
        } else {
            pane.section_drafts.mesh_size = None;
        }
    });

    // The read-out of the mesh: nodes, triangles and the smallest interior angle.
    if let Some(summary) = summary {
        ui.add_space(FRAME_FIELD_GAP);
        let rows = [
            (t.section_mesh_nodes.to_owned(), summary.nodes.to_string()),
            (
                t.section_mesh_triangles.to_owned(),
                summary.triangles.to_string(),
            ),
            (
                t.section_mesh_min_angle.to_owned(),
                format!(
                    "{} deg",
                    format_grouped((summary.min_angle * 10.0).round() / 10.0)
                ),
            ),
        ];
        let table = property_table(ui, &rows);
        property_rows(ui, &rows, table);
    }
}

/// How the `Section Properties` numbers are tabulated in the pane they are drawn into.
#[derive(Debug, Clone, Copy, PartialEq)]
enum PropertyTable {
    /// Two columns of label/number cells side by side - every label of a column sits on the
    /// column's left edge and every number on its right edge, so the columns line up vertically.
    Pairs {
        /// Width of one label/number cell, in egui points.
        cell: f32,
        /// Gap between the two columns, in egui points.
        gap: f32,
    },
    /// One column, label and number on the same line - the pane is too narrow for two cells.
    Rows {
        /// Width of one label/number cell, in egui points.
        cell: f32,
    },
    /// One column with the number right-aligned under its label - the pane is narrower than one
    /// cell even at its minimum width.
    Stacked,
}

/// Measures `rows` for the pane `ui` gives.
///
/// One cell is as wide as the widest label plus the widest number, so every column lines up
/// whatever the numbers are; two columns are used only when both fit with a clear gap between
/// them, and a single column only when one cell fits at all.
fn property_table(ui: &egui::Ui, rows: &[(String, String)]) -> PropertyTable {
    let label = rows
        .iter()
        .map(|(label, _)| label_width(ui, label))
        .fold(0.0_f32, f32::max);
    let value = rows
        .iter()
        .map(|(_, value)| label_width(ui, value))
        .fold(0.0_f32, f32::max);
    let cell = label + PROPERTY_LABEL_GAP + value;
    let available = ui.available_width();
    if available >= 2.0 * cell + PROPERTY_COLUMN_GAP {
        PropertyTable::Pairs {
            cell,
            gap: PROPERTY_COLUMN_GAP,
        }
    } else if available >= cell {
        PropertyTable::Rows { cell }
    } else {
        PropertyTable::Stacked
    }
}

/// Draws `rows` the way `table` decided: each pair of rows is one line of the two-column table,
/// or two lines of the single-column one.
fn property_rows(ui: &mut egui::Ui, rows: &[(String, String)], table: PropertyTable) {
    for pair in rows.chunks(2) {
        let first = (pair[0].0.as_str(), pair[0].1.as_str());
        let second = pair
            .get(1)
            .map(|(label, value)| (label.as_str(), value.as_str()));
        match table {
            PropertyTable::Pairs { cell, gap } => {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    property_cell(ui, cell, first.0, first.1);
                    if let Some(second) = second {
                        ui.add_space(gap);
                        property_cell(ui, cell, second.0, second.1);
                    }
                });
            }
            PropertyTable::Rows { cell } => {
                for (label, value) in [Some(first), second].into_iter().flatten() {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;
                        property_cell(ui, cell, label, value);
                    });
                }
            }
            PropertyTable::Stacked => {
                for (label, value) in [Some(first), second].into_iter().flatten() {
                    property_stacked(ui, label, value);
                }
            }
        }
    }
}

/// Draws one label/number cell of the `Section Properties` table, `width` points wide: the label
/// flush left, the read-only number flush right, so the numbers of a column end on one line.
fn property_cell(ui: &mut egui::Ui, width: f32, label: &str, value: &str) {
    let height = ui.text_style_height(&egui::TextStyle::Body);
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::hover());
    let font = egui::TextStyle::Body.resolve(ui.style());
    let color = ui.visuals().text_color();
    let painter = ui.painter();
    painter.text(
        rect.left_center(),
        egui::Align2::LEFT_CENTER,
        label,
        font.clone(),
        color,
    );
    painter.text(
        rect.right_center(),
        egui::Align2::RIGHT_CENTER,
        value,
        font,
        color,
    );
}

/// Draws a cell that had to stack: the label on its own line, the number right-aligned on the
/// line below.
fn property_stacked(ui: &mut egui::Ui, label: &str, value: &str) {
    let line = ui.text_style_height(&egui::TextStyle::Body);
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(
        egui::vec2(width, 2.0 * line + PROPERTY_LINE_GAP),
        egui::Sense::hover(),
    );
    let font = egui::TextStyle::Body.resolve(ui.style());
    let color = ui.visuals().text_color();
    let painter = ui.painter();
    painter.text(
        rect.left_top(),
        egui::Align2::LEFT_TOP,
        label,
        font.clone(),
        color,
    );
    painter.text(
        rect.right_bottom(),
        egui::Align2::RIGHT_BOTTOM,
        value,
        font,
        color,
    );
}

/// Draws the row of drawing tools of the `Geometry` frame and queues the tool clicked.
///
/// The selection-mode cursor first, then one icon-only button per creation tool in
/// `SectionTool::ALL` order, each with its translated name as hover text and its icon lit while
/// the tool is in the editor's hand; the circle, the arc and the fillet open their method menus
/// instead of toggling.
///
/// Returns the rectangle the row took, which is where a test aims at an icon.
fn section_tools_row(ui: &mut egui::Ui, pane: &mut PaneData<'_>) -> egui::Rect {
    let colors = pane.colors;
    let t = pane.t;
    let armed = pane.section_tool;
    let construction = pane.section_construction;
    // What the three method menus read and write: their look, the lines they queue, whether one is
    // open this pass (mirrored back onto the pane below) and the canvas a click back on takes the
    // first method from.
    let mut menu = MethodMenu {
        look: pane.menu,
        commands: &mut *pane.commands,
        open: pane.menu_open,
        canvas: pane.section_pane,
    };
    let mut clicked = None;
    let row = ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = FRAME_ICON_SPACING;
        // Selection mode first: the cursor icon is lit while no creation tool is in hand, and a
        // click queues `section tool select`.
        let select_on = ui.is_enabled() && armed.is_none();
        if section_select_icon(ui, select_on, t, colors) {
            menu.commands.push(SECTION_SELECT_COMMAND.to_owned());
        }
        for tool in SectionTool::ALL {
            // Each icon is a read-out of the tool in the editor's hand, and a click flips it:
            // `section tool <name> toggle` - the circle and the arc open their method menus
            // instead, and so does the fillet, whose menu picks the corner it makes.
            let on = ui.is_enabled() && armed == Some(tool);
            if tool == SectionTool::Circle {
                section_circle_icon(ui, on, t, colors, &mut menu);
            } else if tool == SectionTool::Arc {
                section_arc_icon(ui, on, t, colors, &mut menu);
            } else if tool == SectionTool::Fillet {
                section_fillet_icon(ui, on, t, colors, &mut menu);
            } else if section_tool_icon(ui, tool, on, t, colors) {
                clicked = Some(tool);
            }
        }
        // The construction toggle closes the row: an action on the pick (`section construction
        // toggle`), lit while every picked line and circle is a construction object.
        let construction_on = ui.is_enabled() && construction;
        if section_construction_icon(ui, construction_on, t, colors) {
            menu.commands.push(SECTION_CONSTRUCTION_COMMAND.to_owned());
        }
    });
    let open = menu.open;
    if let Some(tool) = clicked {
        menu.commands.push(tool.toggle_command());
    }
    pane.menu_open = open;
    row.response.rect
}

/// Draws the second row of the `Geometry` frame: the **modifiers** of the section editor - the
/// icons that act on the draft's geometry instead of drawing new geometry.
///
/// One button per modifier, on a line of its own directly under the row of drawing tools and on
/// the same left edge, in the order `Move` (`section move`), `Rotate` (`section rotate`), `Delete`
/// (`section erase`), `Center on CoG` (`section center cog`), `Symmetry` (`section symmetry`),
/// `Scale` (`section scale`), `Copy` (`section copy`) and `Offset` (`section offset`) - each
/// icon-only, its translated name the hover text, and lit while the gesture it arms is in hand
/// (its *select items* step included). The seven that act on a pick are enabled **as soon as the
/// draft holds one object** - a point, a line or a circle - and inert on an empty draft; with
/// nothing picked they ask for the items first. `Center on CoG` slides the whole draft and is
/// inert while no closed contour encloses an area. The row is inert while the frame cannot act
/// (the 3D view is in front).
///
/// Returns the rectangle the row took, which is where a test aims at an icon.
fn section_modifiers_row(ui: &mut egui::Ui, pane: &mut PaneData<'_>) -> egui::Rect {
    let colors = pane.colors;
    let t = pane.t;
    let has_objects = pane.section_has_objects;
    let gesture = pane.section_modifier;
    let centrable = pane
        .section_report
        .and_then(|report| report.measurements)
        .is_some();
    let commands = &mut *pane.commands;
    ui.add_space(FRAME_FIELD_GAP);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = FRAME_ICON_SPACING;
        section_modifier_button(
            ui,
            SectionModifier::Move,
            gesture == Some(SectionModifier::Move),
            has_objects,
            SECTION_MOVE_COMMAND,
            t,
            colors,
            commands,
        );
        section_modifier_button(
            ui,
            SectionModifier::Rotate,
            gesture == Some(SectionModifier::Rotate),
            has_objects,
            SECTION_ROTATE_COMMAND,
            t,
            colors,
            commands,
        );
        section_modifier_button(
            ui,
            SectionModifier::Erase,
            gesture == Some(SectionModifier::Erase),
            has_objects,
            SECTION_ERASE_COMMAND,
            t,
            colors,
            commands,
        );
        ui.add_enabled_ui(centrable, |ui| {
            if section_center_icon(ui, t, colors) {
                commands.push(SECTION_CENTER_COMMAND.to_owned());
            }
        });
        section_modifier_button(
            ui,
            SectionModifier::Symmetry,
            gesture == Some(SectionModifier::Symmetry),
            has_objects,
            SECTION_SYMMETRY_COMMAND,
            t,
            colors,
            commands,
        );
        section_modifier_button(
            ui,
            SectionModifier::Scale,
            gesture == Some(SectionModifier::Scale),
            has_objects,
            SECTION_SCALE_COMMAND,
            t,
            colors,
            commands,
        );
        section_modifier_button(
            ui,
            SectionModifier::Copy,
            gesture == Some(SectionModifier::Copy),
            has_objects,
            SECTION_COPY_COMMAND,
            t,
            colors,
            commands,
        );
        section_modifier_button(
            ui,
            SectionModifier::Offset,
            gesture == Some(SectionModifier::Offset),
            has_objects,
            SECTION_OFFSET_COMMAND,
            t,
            colors,
            commands,
        );
    })
    .response
    .rect
}

/// Draws one modifier button of the `Geometry` frame's second row and queues the line it stands
/// for when it is clicked; the button is inert (disabled) while `enabled` is false.
#[allow(clippy::too_many_arguments)]
fn section_modifier_button(
    ui: &mut egui::Ui,
    modifier: SectionModifier,
    on: bool,
    enabled: bool,
    command: &str,
    t: &Translations,
    colors: GuiColors,
    commands: &mut Vec<String>,
) {
    ui.add_enabled_ui(enabled, |ui| {
        if section_modifier_icon(ui, modifier, enabled && on, t, colors) {
            commands.push(command.to_owned());
        }
    });
}

/// Draws the four collapsible frames of the `geometry` pane and returns the frame
/// whose header was clicked.
///
/// The pane's [`tab_content`] scrolls them when the bar is shorter than they are. `Nodes` and
/// `Beams` have a body; `Helpers` and `Settings` are the room their editors will fill.
fn geometry_frames(ui: &mut egui::Ui, pane: &mut PaneData<'_>) -> Option<GeometryFrame> {
    let mut toggled = None;
    let frames = pane.frames;
    let colors = pane.colors;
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

/// Draws the box, the lit/hover surface and the glyph of one icon-only control of a frame of the
/// `sections` pane.
///
/// Drawn like [`frame_icon`] - the raised surface while its mode is on, the
/// top-level shade under the pointer - and dimmed while the frame is disabled, so the control reads
/// as part of the pane on the 3D view without pretending to be usable there. Answers the
/// response and whether the frame is enabled: a disabled control takes no click.
fn section_frame_icon(
    ui: &mut egui::Ui,
    on: bool,
    colors: GuiColors,
    paint: impl FnOnce(&egui::Painter, egui::Rect, egui::Color32),
) -> (egui::Response, bool) {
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
    paint(ui.painter(), glyph, color);
    (response, enabled)
}

/// Draws one creation-tool control of the `Geometry` frame of the `sections` pane and returns
/// whether it was clicked.
fn section_tool_icon(
    ui: &mut egui::Ui,
    tool: SectionTool,
    on: bool,
    t: &Translations,
    colors: GuiColors,
) -> bool {
    let (response, enabled) = section_frame_icon(ui, on, colors, |painter, glyph, color| {
        paint_section_tool_icon(painter, tool, glyph, color);
    });
    if !enabled {
        return false;
    }
    // An icon-only control: the label is the hover text.
    response.on_hover_text(t.section_tool(tool)).clicked()
}

/// Draws the **construction** toggle control that closes the `Geometry` frame's tool row and
/// returns whether it was clicked.
///
/// It is an action on the pick (`section construction toggle`): lit while every picked line and
/// circle is a construction object, and hovering it names it.
fn section_construction_icon(
    ui: &mut egui::Ui,
    on: bool,
    t: &Translations,
    colors: GuiColors,
) -> bool {
    let (response, enabled) = section_frame_icon(ui, on, colors, paint_construction_icon);
    if !enabled {
        return false;
    }
    response.on_hover_text(t.section_construction()).clicked()
}

/// Draws the **select** cursor control of the `Geometry` frame - the first icon of the row - and
/// returns whether it was clicked.
///
/// It is the editor's selection mode (`section tool select`): lit while no creation tool is in
/// hand, and hovering it names the mode.
fn section_select_icon(ui: &mut egui::Ui, on: bool, t: &Translations, colors: GuiColors) -> bool {
    let (response, enabled) = section_frame_icon(ui, on, colors, paint_select_icon);
    if !enabled {
        return false;
    }
    response.on_hover_text(t.section_tool_select).clicked()
}

/// Draws the **axes** control of the `Section Properties` frame and returns whether it was
/// clicked.
///
/// It is the first control under the frame title: an icon-only button - its translated name is the
/// hover text - that shows or hides the section axes gizmo (`section axes toggle`), lit while the
/// gizmo is shown.
fn section_axes_icon(ui: &mut egui::Ui, on: bool, t: &Translations, colors: GuiColors) -> bool {
    let (response, enabled) = section_frame_icon(ui, on, colors, paint_section_axes_icon);
    if !enabled {
        return false;
    }
    response.on_hover_text(t.section_properties_axes).clicked()
}

/// Draws the **mesh eye** control of the `Tessellation` frame and returns whether it was clicked.
///
/// It is the frame's one control: an icon-only button - its translated name is the hover text -
/// that shows or hides the tessellation on the canvas (`section mesh show toggle`), lit while the
/// mesh is painted. The mesh itself follows the draft, so there is no button that builds or drops
/// it.
fn section_mesh_eye_icon(ui: &mut egui::Ui, on: bool, t: &Translations, colors: GuiColors) -> bool {
    let (response, enabled) = section_frame_icon(ui, on, colors, paint_mesh_eye_icon);
    if !enabled {
        return false;
    }
    response.on_hover_text(t.section_mesh_show).clicked()
}

/// Draws the **local-density** control of the `Tessellation` frame and returns whether it was
/// clicked.
///
/// An icon-only button - its translated name is the hover text - that arms or puts down the
/// gesture which densifies the mesh along the picked objects (`section mesh density toggle`), lit
/// while the gesture - its *select items* step or its `Factor` field - is in hand.
fn section_mesh_density_icon(
    ui: &mut egui::Ui,
    on: bool,
    t: &Translations,
    colors: GuiColors,
) -> bool {
    let (response, enabled) = section_frame_icon(ui, on, colors, paint_density_icon);
    if !enabled {
        return false;
    }
    response.on_hover_text(t.section_mesh_density).clicked()
}

/// Draws the **load from library** control beside `New Custom` and returns whether it was
/// clicked.
///
/// An icon-only button - its translated name is the hover text - that queues `section user`: the
/// user section library dialog, which lists the profiles saved in `user_settings/sections/` and
/// adds one to the project. It opens the same dialog at any time, so it is never disabled.
fn section_library_icon(ui: &mut egui::Ui, t: &Translations, colors: GuiColors) -> bool {
    let (response, enabled) = section_frame_icon(ui, false, colors, paint_library_icon);
    if !enabled {
        return false;
    }
    response.on_hover_text(t.section_load_library).clicked()
}

/// Draws the **save** control beside `New Custom` and returns whether it was clicked.
///
/// An icon-only button - its translated name is the hover text - that queues `section save`: the
/// open draft becomes a section of the model (or updates the one `section edit` opened).
fn section_save_icon(ui: &mut egui::Ui, t: &Translations, colors: GuiColors) -> bool {
    let (response, enabled) = section_frame_icon(ui, false, colors, paint_save_icon);
    if !enabled {
        return false;
    }
    response.on_hover_text(t.section_save).clicked()
}

/// Draws the **save to library** control beside `New Custom` and returns whether it was clicked.
///
/// An icon-only button - its translated name is the hover text - that queues `section user
/// save`: the open draft is written into the user section library.
fn section_save_library_icon(ui: &mut egui::Ui, t: &Translations, colors: GuiColors) -> bool {
    let (response, enabled) = section_frame_icon(ui, false, colors, paint_save_library_icon);
    if !enabled {
        return false;
    }
    response.on_hover_text(t.section_save_library).clicked()
}

/// Draws the **`Center on CoG`** control of the `Geometry` frame and returns whether it was
/// clicked.
///
/// An icon-only button on the second row of the frame: its translated name is the hover text, and
/// a click queues `section center cog`.
fn section_center_icon(ui: &mut egui::Ui, t: &Translations, colors: GuiColors) -> bool {
    let (response, enabled) = section_frame_icon(ui, false, colors, paint_center_cog_icon);
    if !enabled {
        return false;
    }
    response.on_hover_text(t.section_center_cog).clicked()
}

/// Draws one **modifier** control of the `Geometry` frame and returns whether it was clicked.
///
/// An icon-only button on the second row of the frame: its translated name is the hover text, it
/// reads lit while the gesture it arms is in hand, and a click queues the modifier's line.
fn section_modifier_icon(
    ui: &mut egui::Ui,
    modifier: SectionModifier,
    on: bool,
    t: &Translations,
    colors: GuiColors,
) -> bool {
    let (response, enabled) = section_frame_icon(ui, on, colors, |painter, glyph, color| {
        paint_section_modifier_icon(painter, modifier, glyph, color);
    });
    if !enabled {
        return false;
    }
    response
        .on_hover_text(t.section_modifier(modifier))
        .clicked()
}

/// What the `Geometry` frame's method menus (the circle's, the arc's, the fillet's) read and
/// write: the contextual-menu look, the lines a picked method queues, whether a menu is open this
/// pass and the canvas a **click back on** takes the first method from.
struct MethodMenu<'a> {
    /// The contextual-menu look: the user's colours, opacity and font size.
    look: MenuSettings,
    /// Lines a picked method queues.
    commands: &'a mut Vec<String>,
    /// Whether a method menu is open this pass. The icon functions read `popup.is_open()` *before*
    /// `show`, so the pass of the click that closes the menu still counts.
    open: bool,
    /// The section editor's canvas while it is the view in front, `None` otherwise.
    canvas: Option<egui::Rect>,
}

/// Whether a click of this pass is a click on the **first method** of an open method menu: the
/// menu was up and the user clicked back on the section canvas - outside the menu itself.
///
/// That is the quick way to take the default method: the click back in the view is read as the
/// click on the menu's first item (the canvas is told the pointer belongs to a menu, so it does
/// not also place a point on it). A click on an item is the item's own, a click on another
/// control is that control's (it only closes the menu) and a click on the icon toggles it shut -
/// none of them lands in the canvas rectangle.
fn click_takes_first_method(
    ctx: &egui::Context,
    menu_was_open: bool,
    canvas: Option<egui::Rect>,
    menu: Option<egui::Rect>,
) -> bool {
    if !menu_was_open {
        return false;
    }
    let Some(canvas) = canvas else {
        return false;
    };
    ctx.input(|input| {
        input.pointer.primary_clicked()
            && input.pointer.interact_pos().is_some_and(|at| {
                canvas.contains(at) && !menu.is_some_and(|rect| rect.contains(at))
            })
    })
}

/// Draws the **circle** control of the `Geometry` frame: a click opens the menu of its three
/// construction methods, each queueing its `section tool circle <method>` line.
///
/// The menu is the same contextual-menu look as the canvas' own menu (the user's colours, opacity
/// and font size), opened by the click like the `Sections` sheet's method menu. A **click back on
/// the canvas** while it is up takes its **first** method (`Center + Radius`): the click is read
/// as the click on the first item, so the circle tool starts straight from the view. Whether the
/// menu is open is reported on `menu`, so the panel can capture the pointer and hand `Esc` to
/// the menu.
fn section_circle_icon(
    ui: &mut egui::Ui,
    on: bool,
    t: &Translations,
    colors: GuiColors,
    menu: &mut MethodMenu<'_>,
) {
    let tool = SectionTool::Circle;
    let (response, enabled) = section_frame_icon(ui, on, colors, |painter, glyph, color| {
        paint_section_tool_icon(painter, tool, glyph, color);
    });
    if !enabled {
        return;
    }
    let response = response.on_hover_text(t.section_tool(tool));
    let style = context_menu_style(&ui.ctx().global_style(), menu.look);
    let popup = egui::Popup::menu(&response)
        .style(style.clone())
        .frame(egui::Frame::menu(&style));
    // Read before `show`: on the frame the click that closes the menu lands the popup is still
    // open here, so that click belongs to the menu for this pass too.
    let was_open = popup.is_open();
    menu.open |= was_open;
    let mut chosen = None;
    let shown = popup.show(|ui| {
        for method in CircleMethod::ALL {
            if ui.button(t.circle_method(method)).clicked() {
                chosen = Some(method);
                ui.close();
            }
        }
    });
    let menu_rect = shown.map(|inner| inner.response.rect);
    if chosen.is_none() && click_takes_first_method(ui.ctx(), was_open, menu.canvas, menu_rect) {
        chosen = CircleMethod::ALL.first().copied();
    }
    if let Some(method) = chosen {
        menu.commands.push(method.command());
    }
}

/// Draws the **arc** control of the `Geometry` frame: a click opens the menu of its three
/// construction methods, each queueing its `section tool arc <method>` line.
///
/// The same menu look and the same click-back-on-the-canvas rule as the circle's: that click
/// takes the **first** method (`3 points`).
fn section_arc_icon(
    ui: &mut egui::Ui,
    on: bool,
    t: &Translations,
    colors: GuiColors,
    menu: &mut MethodMenu<'_>,
) {
    let tool = SectionTool::Arc;
    let (response, enabled) = section_frame_icon(ui, on, colors, |painter, glyph, color| {
        paint_section_tool_icon(painter, tool, glyph, color);
    });
    if !enabled {
        return;
    }
    let response = response.on_hover_text(t.section_tool(tool));
    let style = context_menu_style(&ui.ctx().global_style(), menu.look);
    let popup = egui::Popup::menu(&response)
        .style(style.clone())
        .frame(egui::Frame::menu(&style));
    let was_open = popup.is_open();
    menu.open |= was_open;
    let mut chosen = None;
    let shown = popup.show(|ui| {
        for method in ArcMethod::ALL {
            if ui.button(t.arc_method(method)).clicked() {
                chosen = Some(method);
                ui.close();
            }
        }
    });
    let menu_rect = shown.map(|inner| inner.response.rect);
    if chosen.is_none() && click_takes_first_method(ui.ctx(), was_open, menu.canvas, menu_rect) {
        chosen = ArcMethod::ALL.first().copied();
    }
    if let Some(method) = chosen {
        menu.commands.push(method.command());
    }
}

/// Draws the **fillet** control of the `Geometry` frame: a click opens the menu of the two corners
/// it can make, each queueing its `section tool fillet <corner>` line.
///
/// The same menu look and the same click-back-on-the-canvas rule as the circle's: that click
/// takes the **first** corner (`Fillet`).
fn section_fillet_icon(
    ui: &mut egui::Ui,
    on: bool,
    t: &Translations,
    colors: GuiColors,
    menu: &mut MethodMenu<'_>,
) {
    let tool = SectionTool::Fillet;
    let (response, enabled) = section_frame_icon(ui, on, colors, |painter, glyph, color| {
        paint_section_tool_icon(painter, tool, glyph, color);
    });
    if !enabled {
        return;
    }
    let response = response.on_hover_text(t.section_tool(tool));
    let style = context_menu_style(&ui.ctx().global_style(), menu.look);
    let popup = egui::Popup::menu(&response)
        .style(style.clone())
        .frame(egui::Frame::menu(&style));
    let was_open = popup.is_open();
    menu.open |= was_open;
    let mut chosen = None;
    let shown = popup.show(|ui| {
        for method in FilletMethod::ALL {
            if ui.button(t.fillet_method(method)).clicked() {
                chosen = Some(method);
                ui.close();
            }
        }
    });
    let menu_rect = shown.map(|inner| inner.response.rect);
    if chosen.is_none() && click_takes_first_method(ui.ctx(), was_open, menu.canvas, menu_rect) {
        chosen = FilletMethod::ALL.first().copied();
    }
    if let Some(method) = chosen {
        menu.commands.push(method.command());
    }
}

/// Paints the **select** glyph: the arrow cursor of a pointer at rest.
fn paint_select_icon(painter: &egui::Painter, glyph: egui::Rect, color: egui::Color32) {
    let point = |x: f32, y: f32| glyph.lerp_inside(egui::vec2(x, y));
    let stroke = egui::Stroke::new(FRAME_GLYPH_STROKE, color);
    // The arrow: its tip at the top left, the tail running down into the notch.
    let arrow = [
        point(0.24, 0.08),
        point(0.24, 0.84),
        point(0.44, 0.64),
        point(0.58, 0.94),
        point(0.70, 0.88),
        point(0.56, 0.58),
        point(0.82, 0.58),
    ];
    for index in 0..arrow.len() {
        painter.line_segment([arrow[index], arrow[(index + 1) % arrow.len()]], stroke);
    }
}

/// Paints the glyph of the **construction** toggle that closes the `Geometry` frame's tool row: a
/// dotted segment - the edge of the outline drawn as its guide, lighter than a drawn edge.
fn paint_construction_icon(painter: &egui::Painter, glyph: egui::Rect, color: egui::Color32) {
    let point = |x: f32, y: f32| glyph.lerp_inside(egui::vec2(x, y));
    let stroke = egui::Stroke::new(FRAME_GLYPH_STROKE, color);
    let (start, end) = (point(0.18, 0.82), point(0.82, 0.18));
    for shape in egui::Shape::dashed_line(&[start, end], stroke, 1.4, 2.0) {
        painter.add(shape);
    }
}

/// Paints the glyph of the mesh eye control of the `Tessellation` frame: an open eye - two curved
/// lids meeting at the corners of the box, with the pupil ringed on their crossing and a dot at
/// its centre.
fn paint_mesh_eye_icon(painter: &egui::Painter, glyph: egui::Rect, color: egui::Color32) {
    let point = |x: f32, y: f32| glyph.lerp_inside(egui::vec2(x, y));
    let stroke = egui::Stroke::new(FRAME_GLYPH_STROKE, color);
    // Each lid is a sampled arc through the middle of the box: the upper one bows up to 0.16,
    // the lower one down to 0.84, and both end on the corners at 0.04 and 0.96.
    let steps = 10;
    let mut previous_upper = point(0.04, 0.50);
    let mut previous_lower = previous_upper;
    for step in 1..=steps {
        let across = step as f32 / steps as f32;
        let x = 0.04 + 0.92 * across;
        let bow = (std::f32::consts::PI * across).sin() * 0.34;
        let upper = point(x, 0.50 - bow);
        let lower = point(x, 0.50 + bow);
        painter.line_segment([previous_upper, upper], stroke);
        painter.line_segment([previous_lower, lower], stroke);
        previous_upper = upper;
        previous_lower = lower;
    }
    // The pupil: a ring on the crossing with a dot at its centre.
    painter.circle_stroke(glyph.center(), glyph.width() * 0.17, stroke);
    painter.circle_filled(glyph.center(), glyph.width() * 0.07, color);
}

/// Paints the glyph of the local-density control of the `Tessellation` frame: a square mesh with
/// both diagonals (four triangles meeting at its centre) and one quadrant subdivided again - the
/// mesh made locally denser.
fn paint_density_icon(painter: &egui::Painter, glyph: egui::Rect, color: egui::Color32) {
    let point = |x: f32, y: f32| glyph.lerp_inside(egui::vec2(x, y));
    let stroke = egui::Stroke::new(FRAME_GLYPH_STROKE, color);
    let square = egui::Rect::from_two_pos(point(0.10, 0.10), point(0.90, 0.90));
    painter.rect_stroke(
        square,
        egui::CornerRadius::ZERO,
        stroke,
        egui::StrokeKind::Inside,
    );
    for (from, to) in [
        (point(0.10, 0.10), point(0.90, 0.90)),
        (point(0.10, 0.90), point(0.90, 0.10)),
    ] {
        painter.line_segment([from, to], stroke);
    }
    // The lower-left triangle of the square split again: its two midlines turn it into four finer
    // triangles, so the mesh reads as denser there than on the rest of the square.
    for (from, to) in [
        (point(0.30, 0.10), point(0.30, 0.50)),
        (point(0.10, 0.30), point(0.50, 0.30)),
    ] {
        painter.line_segment([from, to], stroke);
    }
}

/// Paints the glyph of the axes control of the `Section Properties` frame: the two principal axes
/// as perpendicular arrows from one origin, the way the canvas gizmo draws them.
fn paint_section_axes_icon(painter: &egui::Painter, glyph: egui::Rect, color: egui::Color32) {
    let point = |x: f32, y: f32| glyph.lerp_inside(egui::vec2(x, y));
    let stroke = egui::Stroke::new(FRAME_GLYPH_STROKE, color);
    let origin = point(0.16, 0.84);
    let head = glyph.width() * 0.34;
    for tip in [point(0.94, 0.84), point(0.16, 0.06)] {
        painter.line_segment([origin, tip], stroke);
        let back = (origin - tip).normalized() * head;
        for turn in [0.42_f32, -0.42] {
            let (sin, cos) = turn.sin_cos();
            let side = egui::vec2(back.x * cos - back.y * sin, back.x * sin + back.y * cos);
            painter.line_segment([tip, tip + side], stroke);
        }
    }
    painter.circle_filled(origin, glyph.width() * 0.09, color);
}

/// Paints the glyph of the `sections` pane's **load from library** control: an up arrow lifted
/// out of a tray - the mirror of the save-to-library glyph, fetching a saved profile back.
fn paint_library_icon(painter: &egui::Painter, glyph: egui::Rect, color: egui::Color32) {
    let point = |x: f32, y: f32| glyph.lerp_inside(egui::vec2(x, y));
    let stroke = egui::Stroke::new(FRAME_GLYPH_STROKE, color);
    // The arrow: a line up the middle with its head at the top, above the tray's rim.
    painter.line_segment([point(0.50, 0.40), point(0.50, 0.94)], stroke);
    let head = glyph.width() * 0.30;
    for side in [-0.62_f32, 0.62] {
        let (sin, cos) = side.sin_cos();
        let back = egui::vec2(0.0, head);
        let rotated = egui::vec2(back.x * cos - back.y * sin, back.x * sin + back.y * cos);
        painter.line_segment([point(0.50, 0.40), point(0.50, 0.40) + rotated], stroke);
    }
    // The tray: a U that the arrow lifts out of - two sides and a floor.
    painter.line_segment([point(0.10, 0.58), point(0.10, 0.94)], stroke);
    painter.line_segment([point(0.90, 0.58), point(0.90, 0.94)], stroke);
    painter.line_segment([point(0.10, 0.94), point(0.90, 0.94)], stroke);
}

/// Paints the glyph of the `materials` pane's **load from the default library** control: a stack
/// of three plates, the shipped library read-only.
fn paint_load_default_icon(painter: &egui::Painter, glyph: egui::Rect, color: egui::Color32) {
    let point = |x: f32, y: f32| glyph.lerp_inside(egui::vec2(x, y));
    let stroke = egui::Stroke::new(FRAME_GLYPH_STROKE, color);
    for (y, inset) in [(0.74_f32, 0.06_f32), (0.50, 0.20), (0.26, 0.34)] {
        painter.line_segment([point(inset, y), point(1.0 - inset, y)], stroke);
    }
}

/// Paints the glyph of the `materials` pane's **create custom material** control: an outlined
/// sheet with a plus in it.
fn paint_new_material_icon(painter: &egui::Painter, glyph: egui::Rect, color: egui::Color32) {
    let point = |x: f32, y: f32| glyph.lerp_inside(egui::vec2(x, y));
    let stroke = egui::Stroke::new(FRAME_GLYPH_STROKE, color);
    painter.rect_stroke(
        glyph.shrink(glyph.width() * 0.08),
        egui::CornerRadius::same(2),
        stroke,
        egui::StrokeKind::Inside,
    );
    painter.line_segment([point(0.50, 0.28), point(0.50, 0.72)], stroke);
    painter.line_segment([point(0.28, 0.50), point(0.72, 0.50)], stroke);
}

/// Paints the glyph of the `sections` pane's **save** control: a floppy disk - the box with its
/// top-right corner cut, the shutter filled on its top edge and the label outlined below.
fn paint_save_icon(painter: &egui::Painter, glyph: egui::Rect, color: egui::Color32) {
    let point = |x: f32, y: f32| glyph.lerp_inside(egui::vec2(x, y));
    let stroke = egui::Stroke::new(FRAME_GLYPH_STROKE, color);
    painter.add(egui::Shape::closed_line(
        vec![
            point(0.08, 0.08),
            point(0.68, 0.08),
            point(0.92, 0.32),
            point(0.92, 0.92),
            point(0.08, 0.92),
        ],
        stroke,
    ));
    // The shutter - the metal slider the head reads from - filled on the top edge.
    painter.rect_filled(
        egui::Rect::from_min_max(point(0.26, 0.08), point(0.62, 0.34)),
        egui::CornerRadius::ZERO,
        color,
    );
    // The label: the outlined block at the bottom.
    painter.rect_stroke(
        egui::Rect::from_min_max(point(0.24, 0.54), point(0.76, 0.92)),
        egui::CornerRadius::ZERO,
        stroke,
        egui::StrokeKind::Inside,
    );
}

/// Paints the glyph of the `sections` pane's **save to library** control: a down arrow dropping
/// into a tray - the disk's twin, storing the draft in the user's `sections/` folder rather than
/// in the project.
fn paint_save_library_icon(painter: &egui::Painter, glyph: egui::Rect, color: egui::Color32) {
    let point = |x: f32, y: f32| glyph.lerp_inside(egui::vec2(x, y));
    let stroke = egui::Stroke::new(FRAME_GLYPH_STROKE, color);
    // The arrow: a line down the middle with its head above the tray.
    painter.line_segment([point(0.50, 0.06), point(0.50, 0.60)], stroke);
    let head = glyph.width() * 0.30;
    for side in [-0.62_f32, 0.62] {
        let (sin, cos) = side.sin_cos();
        let back = egui::vec2(0.0, -head);
        let rotated = egui::vec2(back.x * cos - back.y * sin, back.x * sin + back.y * cos);
        painter.line_segment([point(0.50, 0.60), point(0.50, 0.60) + rotated], stroke);
    }
    // The tray: a U that takes the arrow - two sides and a floor.
    painter.line_segment([point(0.10, 0.42), point(0.10, 0.92)], stroke);
    painter.line_segment([point(0.90, 0.42), point(0.90, 0.92)], stroke);
    painter.line_segment([point(0.10, 0.92), point(0.90, 0.92)], stroke);
}

/// Paints the glyph of the `Center on CoG` control: the origin mark - a crosshair through the
/// centre of the box - with the centroid (CoG) ringed on its crossing.
fn paint_center_cog_icon(painter: &egui::Painter, glyph: egui::Rect, color: egui::Color32) {
    let point = |x: f32, y: f32| glyph.lerp_inside(egui::vec2(x, y));
    let stroke = egui::Stroke::new(FRAME_GLYPH_STROKE, color);
    // The origin: one tick from each edge, meeting in the centre of the box.
    painter.line_segment([point(0.50, 0.04), point(0.50, 0.96)], stroke);
    painter.line_segment([point(0.04, 0.50), point(0.96, 0.50)], stroke);
    // The CoG: the ring on the crossing, with a dot at its centre.
    painter.circle_stroke(glyph.center(), glyph.width() * 0.22, stroke);
    painter.circle_filled(glyph.center(), glyph.width() * 0.08, color);
}

/// Paints the glyph of one **modifier** of the section editor inside `glyph`, in `color`: the
/// move's four-direction arrow with filled heads, the rotate's arc with its arrowhead, the
/// delete's bin, the symmetry's dashed axis with a shape either side of it, the scale's small
/// square inside a dotted one on a shared bottom-left corner, the copy's two overlapping
/// squares, and the offset's dotted L contour with its offset copy solid inside it - every
/// glyph in the one `color` of the button, like the tools beside them.
fn paint_section_modifier_icon(
    painter: &egui::Painter,
    modifier: SectionModifier,
    glyph: egui::Rect,
    color: egui::Color32,
) {
    let point = |x: f32, y: f32| glyph.lerp_inside(egui::vec2(x, y));
    let stroke = egui::Stroke::new(FRAME_GLYPH_STROKE, color);
    match modifier {
        SectionModifier::Move => {
            // A four-direction arrow: one shaft along each axis, a filled head at each end, the
            // heads reaching nearly edge to edge of the glyph box.
            for (from, to) in [
                (point(0.30, 0.50), point(0.70, 0.50)),
                (point(0.50, 0.30), point(0.50, 0.70)),
            ] {
                painter.line_segment([from, to], stroke);
            }
            for (tip, flank, other) in [
                (point(0.04, 0.50), point(0.30, 0.35), point(0.30, 0.65)),
                (point(0.96, 0.50), point(0.70, 0.35), point(0.70, 0.65)),
                (point(0.50, 0.04), point(0.35, 0.30), point(0.65, 0.30)),
                (point(0.50, 0.96), point(0.35, 0.70), point(0.65, 0.70)),
            ] {
                painter.add(egui::Shape::convex_polygon(
                    vec![tip, flank, other],
                    color,
                    egui::Stroke::NONE,
                ));
            }
        }
        SectionModifier::Rotate => {
            // An arc of a circle - most of a turn - with an arrowhead at its open end.
            let center = point(0.50, 0.54);
            let radius = glyph.width() * 0.36;
            let steps = 12;
            let start = 0.9_f32;
            let sweep = 4.9_f32;
            let mut previous = None;
            let mut end = center;
            let mut before_end = center;
            for step in 0..=steps {
                let angle = start + sweep * step as f32 / steps as f32;
                let at = center + egui::vec2(angle.cos() * radius, angle.sin() * radius);
                if let Some(from) = previous {
                    before_end = from;
                    painter.line_segment([from, at], stroke);
                }
                previous = Some(at);
                end = at;
            }
            let back = -(end - before_end).normalized() * glyph.width() * 0.26;
            for turn in [0.5_f32, -0.5] {
                let (sin, cos) = turn.sin_cos();
                let side = egui::vec2(back.x * cos - back.y * sin, back.x * sin + back.y * cos);
                painter.line_segment([end, end + side], stroke);
            }
        }
        SectionModifier::Erase => {
            // A bin: its lid, a handle over it and the body with its two ribs.
            painter.line_segment([point(0.16, 0.26), point(0.84, 0.26)], stroke);
            painter.line_segment([point(0.38, 0.26), point(0.38, 0.13)], stroke);
            painter.line_segment([point(0.38, 0.13), point(0.62, 0.13)], stroke);
            painter.line_segment([point(0.62, 0.13), point(0.62, 0.26)], stroke);
            let body = [
                point(0.24, 0.26),
                point(0.76, 0.26),
                point(0.70, 0.90),
                point(0.30, 0.90),
                point(0.24, 0.26),
            ];
            for index in 0..body.len() - 1 {
                painter.line_segment([body[index], body[index + 1]], stroke);
            }
            painter.line_segment([point(0.42, 0.42), point(0.42, 0.78)], stroke);
            painter.line_segment([point(0.58, 0.42), point(0.58, 0.78)], stroke);
        }
        SectionModifier::Symmetry => {
            // A dashed axis with a shape either side of it, mirrored across it.
            let axis = [point(0.50, 0.04), point(0.50, 0.96)];
            for shape in egui::Shape::dashed_line(&axis, stroke, 3.0, 3.0) {
                painter.add(shape);
            }
            for side in [-1.0_f32, 1.0] {
                let x = |u: f32| 0.50 + side * u;
                let shape = [
                    point(x(0.10), 0.80),
                    point(x(0.40), 0.80),
                    point(x(0.10), 0.22),
                ];
                for index in 0..shape.len() {
                    painter.line_segment([shape[index], shape[(index + 1) % shape.len()]], stroke);
                }
            }
        }
        SectionModifier::Scale => {
            // A small solid square inside a dotted one: the shape at its new size in its old,
            // shrunk towards the bottom-left corner the two squares share.
            let outer = [
                point(0.08, 0.08),
                point(0.92, 0.08),
                point(0.92, 0.92),
                point(0.08, 0.92),
                point(0.08, 0.08),
            ];
            for shape in egui::Shape::dashed_line(&outer, stroke, 3.0, 3.0) {
                painter.add(shape);
            }
            let inner = [
                point(0.08, 0.42),
                point(0.58, 0.42),
                point(0.58, 0.92),
                point(0.08, 0.92),
                point(0.08, 0.42),
            ];
            for index in 0..inner.len() - 1 {
                painter.line_segment([inner[index], inner[index + 1]], stroke);
            }
        }
        SectionModifier::Copy => {
            // Two overlapping squares: the copy in front of the original.
            let back = [
                point(0.10, 0.10),
                point(0.64, 0.10),
                point(0.64, 0.64),
                point(0.10, 0.64),
                point(0.10, 0.10),
            ];
            for index in 0..back.len() - 1 {
                painter.line_segment([back[index], back[index + 1]], stroke);
            }
            let front = [
                point(0.36, 0.36),
                point(0.90, 0.36),
                point(0.90, 0.90),
                point(0.36, 0.90),
                point(0.36, 0.36),
            ];
            for index in 0..front.len() - 1 {
                painter.line_segment([front[index], front[index + 1]], stroke);
            }
        }
        SectionModifier::Offset => {
            // An L-shaped contour drawn dotted - the geometry there - and the same L offset
            // inwards, solid: the copy `section offset` adds inside it.
            let original = [
                point(0.10, 0.06),
                point(0.42, 0.06),
                point(0.42, 0.50),
                point(0.94, 0.50),
                point(0.94, 0.94),
                point(0.10, 0.94),
                point(0.10, 0.06),
            ];
            for shape in egui::Shape::dashed_line(&original, stroke, 2.0, 2.0) {
                painter.add(shape);
            }
            let offset = [
                point(0.21, 0.17),
                point(0.31, 0.17),
                point(0.31, 0.61),
                point(0.83, 0.61),
                point(0.83, 0.83),
                point(0.21, 0.83),
                point(0.21, 0.17),
            ];
            for index in 0..offset.len() - 1 {
                painter.line_segment([offset[index], offset[index + 1]], stroke);
            }
        }
    }
}

/// Paints the glyph of one drawing tool of the section editor inside `glyph`, in `color`.
///
/// The same plain painter primitives as [`paint_frame_icon`]: a point, an edge, the same edge
/// dashed (it guides without being part of the outline), a rectangle, a circle, an arc and a
/// rounded corner. `point` reads **fractions** of the box (`0`…`1`), never the pixel coordinates
/// it answers - every corner of every glyph is stated as a fraction so the stroke stays inside
/// the icon.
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
        // The mesh tool has no icon of the `Geometry` frame: its two methods are buttons of the
        // `Tessellation` frame, so nothing is painted here.
        SectionTool::Mesh => {}
        SectionTool::Point => {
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
        SectionTool::Rectangle => {
            // A rectangle: its outline, with the two opposite corners it is drawn from marked.
            // Every corner is placed from its fraction of the box - `point` reads fractions, never
            // the pixel coordinates it answers.
            let corners = [
                point(0.14, 0.86),
                point(0.86, 0.86),
                point(0.86, 0.14),
                point(0.14, 0.14),
            ];
            for index in 0..corners.len() {
                painter.line_segment(
                    [corners[index], corners[(index + 1) % corners.len()]],
                    stroke,
                );
            }
            for corner in [corners[0], corners[2]] {
                painter.circle_filled(corner, dot * 1.3, color);
            }
        }
        SectionTool::Circle => {
            // A circle: one closed edge.
            painter.circle_stroke(glyph.center(), glyph.width() * 0.36, stroke);
        }
        SectionTool::Arc => {
            // An arc: a quarter of a circle with its two ends marked - an open circle edge.
            let center = point(0.86, 0.86);
            let radius = glyph.width() * 0.72;
            let steps = 10;
            let mut previous = None;
            for step in 0..=steps {
                let angle =
                    std::f32::consts::PI - std::f32::consts::FRAC_PI_2 * step as f32 / steps as f32;
                let at = center + egui::vec2(angle.cos() * radius, -angle.sin() * radius);
                if let Some(from) = previous {
                    painter.line_segment([from, at], stroke);
                }
                previous = Some(at);
            }
            for end in [point(0.14, 0.86), point(0.86, 0.14)] {
                painter.circle_filled(end, dot * 1.3, color);
            }
        }
        SectionTool::Fillet => {
            // A fillet: an upright edge and a level edge meeting at a rounded corner - the two
            // runs stop where the quarter arc tangent to both takes over.
            let center = point(0.64, 0.36);
            let radius = glyph.width() * 0.40;
            painter.line_segment([point(0.24, 0.06), point(0.24, 0.36)], stroke);
            painter.line_segment([point(0.64, 0.76), point(0.94, 0.76)], stroke);
            let steps = 8;
            let mut previous = point(0.24, 0.36);
            for step in 1..=steps {
                let angle = std::f32::consts::PI
                    - (std::f32::consts::FRAC_PI_2 * step as f32 / steps as f32);
                let at = center + egui::vec2(angle.cos() * radius, angle.sin() * radius);
                painter.line_segment([previous, at], stroke);
                previous = at;
            }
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
    use bevy::math::DVec2;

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
        // Tall enough for the whole `sections` pane: the `Tessellation` frame stacks its fields
        // and buttons above `Section Properties`.
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(280.0, 700.0));
        let input = egui::RawInput {
            screen_rect: Some(screen),
            ..Default::default()
        };
        let t = Language::default().translations();
        let mut commands = Vec::new();
        let mut node_style = NodeDrafts::default();
        let mut beam_style = BeamDrafts::default();
        let mut section_frames = SectionFrames::default();
        let mut material_frames = MaterialFrames::default();
        let mut material_drafts = MaterialDrafts::default();
        let mut section_drafts = SectionMeshDrafts::default();
        let mut output = ctx.run_ui(input, |ui| {
            ui.set_min_width(272.0);
            let mut pane = PaneData {
                frames,
                section_frames: &mut section_frames,
                material_frames: &mut material_frames,
                material_drafts: &mut material_drafts,
                material: None,
                section_active: false,
                section_tool: None,
                section_has_objects: false,
                section_savable: false,
                section_modifier: None,
                section_construction: false,
                section_report: None,
                section_axes: false,
                section_mesh: SectionMeshPanel::default(),

                menu: MenuSettings::default(),

                tool: NodeTool::default(),
                beam_tool: BeamTool::default(),
                properties: PropertiesLayout::default(),
                nodes,
                beams: BeamDisplay::default(),
                node_style: &mut node_style,
                beam_style: &mut beam_style,
                section_drafts: &mut section_drafts,
                t,
                colors: GuiColors::default(),
                commands: &mut commands,
                menu_open: false,
                section_pane: None,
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
        let mut material_frames = MaterialFrames::default();
        let mut material_drafts = MaterialDrafts::default();
        let mut section_drafts = SectionMeshDrafts::default();
        let mut output = ctx.run_ui(input, |ui| {
            ui.set_min_width(width);
            ui.set_max_width(width);
            let mut pane = PaneData {
                frames: GeometryFrames::default(),
                section_frames: &mut section_frames,
                material_frames: &mut material_frames,
                material_drafts: &mut material_drafts,
                material: None,
                section_active: false,
                section_tool: None,
                section_has_objects: false,
                section_savable: false,
                section_modifier: None,
                section_construction: false,
                section_report: None,
                section_axes: false,
                section_mesh: SectionMeshPanel::default(),

                menu: MenuSettings::default(),

                tool: NodeTool::default(),
                beam_tool: BeamTool::default(),
                properties: PropertiesLayout::default(),
                nodes: NodeDisplay::default(),
                beams: BeamDisplay::default(),
                node_style: &mut node_style,
                beam_style: &mut beam_style,
                section_drafts: &mut section_drafts,
                t,
                colors: GuiColors::default(),
                commands: &mut commands,
                menu_open: false,
                section_pane: None,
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
        let mut material_frames = MaterialFrames::default();
        let mut material_drafts = MaterialDrafts::default();
        let mut section_drafts = SectionMeshDrafts::default();
        let mut output = ctx.run_ui(input, |ui| {
            ui.set_min_width(width);
            ui.set_max_width(width);
            let mut pane = PaneData {
                frames: GeometryFrames::default(),
                section_frames: &mut section_frames,
                material_frames: &mut material_frames,
                material_drafts: &mut material_drafts,
                material: None,
                section_active: false,
                section_tool: None,
                section_has_objects: false,
                section_savable: false,
                section_modifier: None,
                section_construction: false,
                section_report: None,
                section_axes: false,
                section_mesh: SectionMeshPanel::default(),

                menu: MenuSettings::default(),

                tool: NodeTool::default(),
                beam_tool: BeamTool::default(),
                properties: PropertiesLayout::default(),
                nodes: NodeDisplay::default(),
                beams,
                node_style: &mut node_style,
                beam_style: &mut beam_style,
                section_drafts: &mut section_drafts,
                t,
                colors: GuiColors::default(),
                commands: &mut commands,
                menu_open: false,
                section_pane: None,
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
            let mut material_frames = MaterialFrames::default();
            let mut material_drafts = MaterialDrafts::default();
            let mut output = self.ctx.run_ui(input, |ui| {
                ui.set_min_width(272.0);
                let mut pane = PaneData {
                    frames: GeometryFrames::default(),
                    section_frames: &mut section_frames,
                    material_frames: &mut material_frames,
                    material_drafts: &mut material_drafts,
                    material: None,
                    section_active: false,
                    section_tool: None,
                    section_has_objects: false,
                    section_savable: false,
                    section_modifier: None,
                    section_construction: false,
                    section_report: None,
                    section_axes: false,
                    section_mesh: SectionMeshPanel::default(),

                    menu: MenuSettings::default(),

                    tool: NodeTool::default(),
                    beam_tool: BeamTool::default(),
                    properties: PropertiesLayout::default(),
                    nodes: NodeDisplay::default(),
                    beams: BeamDisplay::default(),
                    node_style,
                    beam_style: &mut BeamDrafts::default(),
                    section_drafts: &mut SectionMeshDrafts::default(),
                    t,
                    colors: GuiColors::default(),
                    commands,
                    menu_open: false,
                    section_pane: None,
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

        // Every other tab keeps its title alone, except `Sections` and `Materials`, whose panes
        // are the frames of the editor and of the material.
        for tab in SidebarTab::ALL.into_iter().filter(|tab| {
            !matches!(
                tab,
                SidebarTab::Geometry | SidebarTab::Sections | SidebarTab::Materials
            )
        }) {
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
                // The `Geometry` frame is its two rows of icon-only buttons - the drawing tools
                // and the modifiers - and no prose: the appearance settings of the editor live
                // in the `Section view` tab of `UI Settings`.
                t.section_frame_tessellation.to_owned(),
                // The `Tessellation` frame: the target edge length field (value and unit painted
                // apart) and no read-out while it holds none - its one control, the mesh eye, is a
                // glyph, not prose (the mesh itself follows the draft, so no button builds it).
                t.section_mesh_size.to_owned(),
                "5.0".to_owned(),
                SECTION_SIZE_UNIT.to_owned(),
                // The `Section Properties` frame: its title alone - its axes control is a glyph,
                // not prose, and the frame has nothing to read out without a draft.
                t.section_frame_properties.to_owned()
            ],
            "the `Sections` pane is its title, the `New Custom` button, the two save icons (glyphs, \
             no text) and its three frames"
        );
        // The `Materials` pane is its title and its two frames: the five loading icons are
        // glyphs, not prose, and the characteristics frame is empty while no material is being
        // edited.
        assert_eq!(
            pane_captions(SidebarTab::Materials, GeometryFrames::default()),
            [
                t.sidebar_tab(SidebarTab::Materials).to_owned(),
                t.material_frame_loading.to_owned(),
                t.material_frame_characteristics.to_owned()
            ],
            "the `Materials` pane is its title and its two frames"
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
    /// The `New Custom` button and the two save icons beside it, driven headlessly.
    struct NewCustomButton {
        ctx: egui::Context,
        screen: egui::Rect,
        /// Whether the section editor is the view in front.
        section_active: bool,
        /// Whether the open draft can be saved (the two save icons are enabled by it).
        section_savable: bool,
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
                section_savable: false,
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

        /// The same pane with a draft that can be saved, the editor in front.
        fn with_a_savable_draft() -> Self {
            Self {
                section_savable: true,
                ..Self::new()
            }
        }

        /// The same pane with a draft that can be saved, while the 3D view is the one in front.
        fn on_the_3d_view_with_a_savable_draft() -> Self {
            Self {
                section_active: false,
                section_savable: true,
                ..Self::new()
            }
        }

        /// One frame of the `sections` tab, answering every caption it painted with where and
        /// every icon-only control's box.
        fn run(
            &mut self,
            events: Vec<egui::Event>,
        ) -> (Vec<(String, egui::Pos2)>, Vec<egui::Rect>) {
            let input = egui::RawInput {
                screen_rect: Some(self.screen),
                events,
                ..Default::default()
            };
            let t = Language::default().translations();
            let mut node_style = NodeDrafts::default();
            let mut beam_style = BeamDrafts::default();
            let mut section_drafts = SectionMeshDrafts::default();
            let commands = &mut self.commands;
            let section_frames = &mut self.section_frames;
            let section_active = self.section_active;
            let section_savable = self.section_savable;
            let mut output = self.ctx.run_ui(input, |ui| {
                ui.set_min_width(272.0);
                let mut pane = PaneData {
                    frames: GeometryFrames::default(),
                    section_frames,
                    material: None,
                    material_frames: &mut MaterialFrames::default(),
                    material_drafts: &mut MaterialDrafts::default(),

                    section_active,
                    section_tool: None,
                    section_has_objects: false,
                    section_savable,
                    section_modifier: None,
                    section_construction: false,
                    section_report: None,
                    section_axes: false,
                    section_mesh: SectionMeshPanel::default(),

                    menu: MenuSettings::default(),
                    tool: NodeTool::default(),
                    beam_tool: BeamTool::default(),
                    properties: PropertiesLayout::default(),
                    nodes: NodeDisplay::default(),
                    beams: BeamDisplay::default(),
                    node_style: &mut node_style,
                    beam_style: &mut beam_style,
                    section_drafts: &mut section_drafts,
                    t,
                    colors: GuiColors::default(),
                    commands,
                    menu_open: false,
                    section_pane: None,
                };
                let _ = tab_content(ui, SidebarTab::Sections, FontSettings::default(), &mut pane);
            });
            // The delta belongs to a renderer this test does not have.
            output.textures_delta.clear();
            let texts = output
                .shapes
                .iter()
                .filter_map(|clipped| match &clipped.shape {
                    egui::Shape::Text(text) => Some((text.galley.text().to_owned(), text.pos)),
                    _ => None,
                })
                .collect();
            (texts, painted_icon_boxes(&output))
        }

        /// One frame of the `sections` tab, answering every caption it painted with where.
        fn frame(&mut self, events: Vec<egui::Event>) -> Vec<(String, egui::Pos2)> {
            self.run(events).0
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
    fn the_library_and_save_icons_beside_new_custom_queue_their_lines() {
        // The load-from-library icon and the two save icons sit right after `New Custom` in the
        // same row: the first three icon-only boxes the pane paints (the frames' icons come
        // below them).
        let mut pane = NewCustomButton::with_a_savable_draft();
        let (_, icons) = pane.run(Vec::new());
        assert!(
            icons.len() >= HEADER_ICONS,
            "the pane painted {} icons",
            icons.len()
        );
        let load = icons[0].center();
        let save = icons[1].center();
        let library = icons[2].center();

        // A gap between every control of the row: `New Custom`, then the load-from-library icon,
        // the save icon and the save-to-library icon, each `SECTIONS_HEADER_GAP` apart. A click
        // in the middle of each gap hits no control and queues nothing.
        for pair in [(icons[0], icons[1]), (icons[1], icons[2])] {
            assert!(
                pair.1.left() - pair.0.right() >= SECTIONS_HEADER_GAP,
                "two controls touch: {:?} then {:?}",
                pair.0,
                pair.1
            );
        }
        let t = Language::default().translations();
        let painted = pane.frame(Vec::new());
        let caption = caption_at(&painted, t.section_new_custom);
        assert!(
            icons[0].left() - caption.x >= SECTIONS_HEADER_GAP,
            "the load icon sits on the `New Custom` caption: {caption:?}, icon {:?}",
            icons[0]
        );
        for icon in &icons[..HEADER_ICONS] {
            let at = egui::pos2(icon.left() - SECTIONS_HEADER_GAP / 2.0, icon.center().y);
            pane.commands.clear();
            pane.frame(vec![moved(at)]);
            pane.frame(vec![button(at, true)]);
            pane.frame(vec![button(at, false)]);
            assert!(
                pane.commands.is_empty(),
                "a click at {at:?}, inside the gap before {icon:?}, hit a control: {:?}",
                pane.commands
            );
        }
        pane.commands.clear();

        // `Load from library`: the user section library dialog opens.
        pane.frame(vec![moved(load)]);
        pane.frame(vec![button(load, true)]);
        pane.frame(vec![button(load, false)]);
        assert_eq!(pane.commands, ["section user"]);

        // `Save`: the draft becomes a section of the model.
        pane.commands.clear();
        pane.frame(vec![moved(save)]);
        pane.frame(vec![button(save, true)]);
        pane.frame(vec![button(save, false)]);
        assert_eq!(pane.commands, ["section save"]);

        // `Save to library`: the draft is written into the user section library.
        pane.commands.clear();
        pane.frame(vec![moved(library)]);
        pane.frame(vec![button(library, true)]);
        pane.frame(vec![button(library, false)]);
        assert_eq!(pane.commands, ["section user save"]);
    }

    #[test]
    fn the_save_icons_are_inert_while_no_draft_can_be_saved_or_the_editor_is_behind() {
        // No savable draft, and the 3D view in front with one: the two save icons are disabled
        // and a click queues nothing. The load-from-library icon opens the dialog at any time.
        for mut pane in [
            NewCustomButton::new(),
            NewCustomButton::on_the_3d_view(),
            NewCustomButton::on_the_3d_view_with_a_savable_draft(),
        ] {
            let (_, icons) = pane.run(Vec::new());
            assert!(
                icons.len() >= HEADER_ICONS,
                "the pane painted {} icons",
                icons.len()
            );
            for icon in [icons[1].center(), icons[2].center()] {
                pane.frame(vec![moved(icon)]);
                pane.frame(vec![button(icon, true)]);
                pane.frame(vec![button(icon, false)]);
            }
            assert!(pane.commands.is_empty(), "{:?}", pane.commands);
            // The library icon still opens the dialog.
            let load = icons[0].center();
            pane.frame(vec![moved(load)]);
            pane.frame(vec![button(load, true)]);
            pane.frame(vec![button(load, false)]);
            assert_eq!(pane.commands, ["section user"]);
        }
    }

    #[test]
    fn the_section_frames_are_drawn_on_the_3d_view_too() {
        // The frames stay on the pane while the 3D view is in front - only their bodies cannot
        // act there (`the_section_tool_icons_are_inert_outside_the_section_view`), so the pane
        // never changes shape when the user switches view.
        let mut pane = NewCustomButton::on_the_3d_view();
        let painted = pane.frame(Vec::new());
        let t = Language::default().translations();
        for title in [
            t.section_frame_geometry,
            t.section_frame_tessellation,
            t.section_frame_properties,
        ] {
            caption_at(&painted, title);
        }
    }

    /// The `Section Properties` frame, driven headlessly with a draft's report.
    struct SectionPropertiesPane {
        ctx: egui::Context,
        screen: egui::Rect,
        /// Width the pane is given, in egui points.
        width: f32,
        /// What the draft measures, `None` while no draft is open.
        report: Option<SectionReport>,
        /// Whether the axes gizmo is shown.
        axes: bool,
        /// The icon-only control boxes the last frame painted.
        icons: Vec<egui::Rect>,
        /// Lines the pane queued.
        commands: Vec<String>,
    }

    impl SectionPropertiesPane {
        /// The frame alone: `Geometry` and `Tessellation` are closed so the numbers sit at the
        /// top of the screen, where the headless pointer can reach the button.
        fn new(report: Option<SectionReport>) -> Self {
            Self::at(report, 272.0, 800.0)
        }

        /// The same pane `width` x `height` points big.
        fn at(report: Option<SectionReport>, width: f32, height: f32) -> Self {
            Self {
                ctx: egui::Context::default(),
                screen: egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(width + 20.0, height),
                ),
                width,
                report,
                axes: false,
                icons: Vec::new(),
                commands: Vec::new(),
            }
        }

        /// The centre of the axes icon the frame painted: its one icon-only control, whose box is
        /// the square button every icon-only control of the pane takes.
        fn axes_icon(&self) -> egui::Pos2 {
            self.icons
                .get(HEADER_ICONS)
                .copied()
                .expect("the frame painted no axes icon")
                .center()
        }

        /// One frame of the `sections` tab, answering every caption it painted with where.
        fn frame(&mut self, events: Vec<egui::Event>) -> Vec<(String, egui::Pos2)> {
            self.frame_sized(events)
                .into_iter()
                .map(|(text, pos, _)| (text, pos))
                .collect()
        }

        /// One frame of the `sections` tab, answering every caption with where it was painted
        /// and how big it is.
        fn frame_sized(
            &mut self,
            events: Vec<egui::Event>,
        ) -> Vec<(String, egui::Pos2, egui::Vec2)> {
            let input = egui::RawInput {
                screen_rect: Some(self.screen),
                events,
                ..Default::default()
            };
            let t = Language::default().translations();
            let mut node_style = NodeDrafts::default();
            let mut beam_style = BeamDrafts::default();
            let mut section_drafts = SectionMeshDrafts::default();
            let mut section_frames = SectionFrames::default();
            let mut material_frames = MaterialFrames::default();
            let mut material_drafts = MaterialDrafts::default();
            section_frames.toggle(SectionFrame::Geometry);
            section_frames.toggle(SectionFrame::Tessellation);
            let commands = &mut self.commands;
            let report = self.report;
            let axes = self.axes;
            let width = self.width;
            let mut output = self.ctx.run_ui(input, |ui| {
                ui.set_min_width(width);
                ui.set_max_width(width);
                let mut pane = PaneData {
                    frames: GeometryFrames::default(),
                    section_frames: &mut section_frames,
                    material_frames: &mut material_frames,
                    material_drafts: &mut material_drafts,
                    material: None,
                    section_active: true,
                    section_tool: None,
                    section_has_objects: false,
                    section_savable: false,
                    section_modifier: None,
                    section_construction: false,
                    section_report: report,
                    section_axes: axes,
                    section_mesh: SectionMeshPanel::default(),

                    menu: MenuSettings::default(),
                    tool: NodeTool::default(),
                    beam_tool: BeamTool::default(),
                    properties: PropertiesLayout::default(),
                    nodes: NodeDisplay::default(),
                    beams: BeamDisplay::default(),
                    node_style: &mut node_style,
                    beam_style: &mut beam_style,
                    section_drafts: &mut section_drafts,
                    t,
                    colors: GuiColors::default(),
                    commands,
                    menu_open: false,
                    section_pane: None,
                };
                let _ = tab_content(ui, SidebarTab::Sections, FontSettings::default(), &mut pane);
            });
            // The delta belongs to a renderer this test does not have.
            output.textures_delta.clear();
            self.icons = painted_icon_boxes(&output);
            output
                .shapes
                .iter()
                .filter_map(|clipped| match &clipped.shape {
                    egui::Shape::Text(text) => {
                        Some((text.galley.text().to_owned(), text.pos, text.galley.size()))
                    }
                    _ => None,
                })
                .collect()
        }
    }

    /// A draft holding the closed rectangle from `(y0, z0)` to `(y1, z1)` in metres.
    fn closed_rectangle(low: DVec2, high: DVec2) -> SectionReport {
        let mut draft = crate::model::SectionDraft::new("Box".to_owned());
        let corners = [
            DVec2::new(low.x, low.y),
            DVec2::new(high.x, low.y),
            DVec2::new(high.x, high.y),
            DVec2::new(low.x, high.y),
        ];
        for index in 0..4 {
            draft.push_line(corners[index], corners[(index + 1) % 4]);
        }
        SectionReport::of(&draft)
    }

    #[test]
    fn the_section_properties_frame_lists_the_closed_contour() {
        // A 200 mm x 100 mm rectangle: cm read-outs, thousand separators, two decimals.
        let report = closed_rectangle(DVec2::new(0.0, 0.0), DVec2::new(0.2, 0.1));
        let mut pane = SectionPropertiesPane::new(Some(report));
        let painted = pane.frame(Vec::new());
        let t = Language::default().translations();
        let has = |text: &str| painted.iter().any(|(caption, _)| caption == text);
        for caption in [
            t.section_frame_properties,
            t.section_properties_perimeter,
            t.section_properties_area,
            "Iy",
            "Iyz",
            "Iz",
            "Iu",
            "Iv",
            "rGu",
            "rGv",
            "α",
            "Wel.u",
            "Wel.v",
        ] {
            assert!(has(caption), "`{caption}` is not painted: {painted:?}");
        }
        // 200 x 100 mm: perimeter 600 mm = 60 cm, area 200 cm2, centroid (100, 50) mm.
        assert!(has("60.00 cm"), "{painted:?}");
        assert!(has("200.00 cm2"), "{painted:?}");
        assert!(has("100.00 mm"), "{painted:?}");
        assert!(has("50.00 mm"), "{painted:?}");
        // Iy = 20 * 10³ / 12 = 1,666.67 cm4, Iz = 10 * 20³ / 12 = 6,666.67 cm4, and the
        // principal values are the same pair with `Iu` the larger.
        assert!(has("1,666.67 cm4"), "{painted:?}");
        assert!(has("6,666.67 cm4"), "{painted:?}");
        // No warning while every contour is closed.
        assert!(!has(t.section_properties_warning), "{painted:?}");
    }

    #[test]
    fn the_section_properties_frame_warns_about_an_unclosed_contour() {
        // A closed plate and a chain that is still open: the numbers are the plate's, and the
        // warning tells the user the open chain is not in them.
        let mut draft = crate::model::SectionDraft::new("Open".to_owned());
        let corners = [
            DVec2::new(0.0, 0.0),
            DVec2::new(0.1, 0.0),
            DVec2::new(0.1, 0.05),
            DVec2::new(0.0, 0.05),
        ];
        for index in 0..4 {
            draft.push_line(corners[index], corners[(index + 1) % 4]);
        }
        draft.push_line(DVec2::new(0.2, 0.0), DVec2::new(0.25, 0.0));
        let report = SectionReport::of(&draft);
        assert!(report.open);
        let mut pane = SectionPropertiesPane::new(Some(report));
        let painted = pane.frame(Vec::new());
        let t = Language::default().translations();
        let has = |text: &str| painted.iter().any(|(caption, _)| caption == text);
        assert!(has(t.section_properties_warning), "{painted:?}");
        // The closed plate still reports: 100 x 50 mm -> 50 cm2 and 30 cm around.
        assert!(has("50.00 cm2"), "{painted:?}");
        assert!(has("30.00 cm"), "{painted:?}");
    }

    #[test]
    fn the_section_axes_button_queues_its_line() {
        let report = closed_rectangle(DVec2::new(0.0, 0.0), DVec2::new(0.1, 0.1));
        let mut pane = SectionPropertiesPane::new(Some(report));
        let painted = pane.frame(Vec::new());
        let t = Language::default().translations();
        // The icon heads the frame body: below the frame title, above the numbers it measures.
        let at = pane.axes_icon();
        let title = caption_at(&painted, t.section_frame_properties);
        let perimeter = caption_at(&painted, t.section_properties_perimeter);
        assert!(at.y > title.y, "the axes icon is not under its title");
        assert!(
            at.y < perimeter.y,
            "the axes icon is not above the numbers: {at:?} vs {perimeter:?}"
        );
        pane.frame(vec![moved(at)]);
        pane.frame(vec![button(at, true)]);
        pane.frame(vec![button(at, false)]);
        assert_eq!(pane.commands, ["section axes toggle"]);

        // Without a closed contour there is nothing to draw the axes on: the icon is inert.
        let no_contour = SectionReport {
            measurements: None,
            open: true,
        };
        let mut empty = SectionPropertiesPane::new(Some(no_contour));
        empty.frame(Vec::new());
        let at = empty.axes_icon();
        empty.frame(vec![moved(at)]);
        empty.frame(vec![button(at, true)]);
        empty.frame(vec![button(at, false)]);
        assert!(empty.commands.is_empty(), "{:?}", empty.commands);

        // And with no draft open at all.
        let mut closed = SectionPropertiesPane::new(None);
        closed.frame(Vec::new());
        let at = closed.axes_icon();
        closed.frame(vec![moved(at)]);
        closed.frame(vec![button(at, true)]);
        closed.frame(vec![button(at, false)]);
        assert!(closed.commands.is_empty(), "{:?}", closed.commands);
    }

    #[test]
    fn the_section_axes_glyph_stays_inside_its_box() {
        let ctx = egui::Context::default();
        let box_ = egui::Rect::from_min_size(egui::pos2(4.0, 6.0), egui::Vec2::splat(20.0));
        let mut output = ctx.run_ui(Default::default(), |ui| {
            paint_section_axes_icon(ui.painter(), box_, egui::Color32::WHITE);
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
                _ => {}
            }
        }
        assert!(!points.is_empty(), "the axes glyph painted nothing");
        let painted = egui::Rect::from_points(&points);
        assert!(
            box_.contains_rect(painted),
            "the axes glyph paints outside its box: {painted:?} vs {box_:?}"
        );
        // Two arrows fill the box they are given, which is what makes the icon readable at 22 pt.
        assert!(
            painted.width() > box_.width() * 0.6 && painted.height() > box_.height() * 0.6,
            "the axes glyph only paints {painted:?}"
        );
    }

    #[test]
    fn the_mesh_eye_glyph_stays_inside_its_box() {
        let ctx = egui::Context::default();
        let box_ = egui::Rect::from_min_size(egui::pos2(4.0, 6.0), egui::Vec2::splat(20.0));
        let mut output = ctx.run_ui(Default::default(), |ui| {
            paint_mesh_eye_icon(ui.painter(), box_, egui::Color32::WHITE);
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
                _ => {}
            }
        }
        assert!(!points.is_empty(), "the mesh eye glyph painted nothing");
        let painted = egui::Rect::from_points(&points);
        assert!(
            box_.contains_rect(painted),
            "the mesh eye glyph paints outside its box: {painted:?} vs {box_:?}"
        );
        // The eye fills the box it is given, which is what makes the icon readable at 22 pt.
        assert!(
            painted.width() > box_.width() * 0.6 && painted.height() > box_.height() * 0.6,
            "the mesh eye glyph only paints {painted:?}"
        );
    }

    #[test]
    fn the_density_glyph_stays_inside_its_box() {
        let ctx = egui::Context::default();
        let box_ = egui::Rect::from_min_size(egui::pos2(4.0, 6.0), egui::Vec2::splat(20.0));
        let mut output = ctx.run_ui(Default::default(), |ui| {
            paint_density_icon(ui.painter(), box_, egui::Color32::WHITE);
        });
        output.textures_delta.clear();
        let mut points = Vec::new();
        for clipped in &output.shapes {
            match &clipped.shape {
                egui::Shape::LineSegment { points: ends, .. } => points.extend_from_slice(ends),
                egui::Shape::Rect(rect) => {
                    points.push(rect.rect.left_top());
                    points.push(rect.rect.right_bottom());
                }
                _ => {}
            }
        }
        assert!(!points.is_empty(), "the density glyph painted nothing");
        let painted = egui::Rect::from_points(&points);
        assert!(
            box_.contains_rect(painted),
            "the density glyph paints outside its box: {painted:?} vs {box_:?}"
        );
        // The square mesh fills the box it is given, which is what makes the icon readable at
        // 22 pt.
        assert!(
            painted.width() > box_.width() * 0.6 && painted.height() > box_.height() * 0.6,
            "the density glyph only paints {painted:?}"
        );
        // The subdivided corner is painted too: two diagonals and the two midlines of one
        // quadrant - four line segments beside the square outline.
        let strokes = output
            .shapes
            .iter()
            .filter(|clipped| matches!(clipped.shape, egui::Shape::LineSegment { .. }))
            .count();
        assert_eq!(strokes, 4, "the density glyph painted {strokes} lines");
    }

    /// The `Tessellation` frame, driven headlessly with the summary of a mesh.
    struct TessellationPane {
        ctx: egui::Context,
        screen: egui::Rect,
        /// What the mesh holds, `None` while the draft has none.
        summary: Option<TessellationSummary>,
        /// Whether the mesh is painted on the canvas.
        shown: bool,
        /// Whether the local-density gesture is in hand.
        density: bool,
        /// The icon-only control boxes the last frame painted.
        icons: Vec<egui::Rect>,
        /// The fill of each icon-only control box, in the order they were painted.
        icon_fills: Vec<(egui::Rect, egui::Color32)>,
        /// Lines the pane queued.
        commands: Vec<String>,
    }

    impl TessellationPane {
        /// The frame alone: `Geometry` and `Properties` are closed so the icons sit at the top of
        /// the screen, where the headless pointer can reach them.
        fn new(summary: Option<TessellationSummary>) -> Self {
            Self {
                ctx: egui::Context::default(),
                screen: egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(300.0, 500.0)),
                summary,
                shown: true,
                density: false,
                icons: Vec::new(),
                icon_fills: Vec::new(),
                commands: Vec::new(),
            }
        }

        /// The centre of the mesh eye: the first icon-only control of the frame, after the two
        /// save icons of the pane's header row.
        fn eye_icon(&self) -> egui::Pos2 {
            self.icons
                .get(HEADER_ICONS)
                .copied()
                .expect("the frame painted no mesh eye")
                .center()
        }

        /// The centre of the local-density tool: the second icon-only control of the frame.
        fn density_icon(&self) -> egui::Pos2 {
            self.icons
                .get(HEADER_ICONS + 1)
                .copied()
                .expect("the frame painted no local-density icon")
                .center()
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
            let mut section_drafts = SectionMeshDrafts::default();
            let mut section_frames = SectionFrames::default();
            let mut material_frames = MaterialFrames::default();
            let mut material_drafts = MaterialDrafts::default();
            section_frames.toggle(SectionFrame::Geometry);
            section_frames.toggle(SectionFrame::Properties);
            let commands = &mut self.commands;
            let summary = self.summary;
            let shown = self.shown;
            let density = self.density;
            let mut output = self.ctx.run_ui(input, |ui| {
                ui.set_min_width(272.0);
                ui.set_max_width(272.0);
                let mut pane = PaneData {
                    frames: GeometryFrames::default(),
                    section_frames: &mut section_frames,
                    material_frames: &mut material_frames,
                    material_drafts: &mut material_drafts,
                    material: None,
                    section_active: true,
                    section_tool: None,
                    section_has_objects: false,
                    section_savable: false,
                    section_modifier: None,
                    section_construction: false,
                    section_report: None,
                    section_axes: false,
                    section_mesh: SectionMeshPanel {
                        summary,
                        size_mm: 5.0,
                        shown,
                        density,
                    },
                    menu: MenuSettings::default(),
                    tool: NodeTool::default(),
                    beam_tool: BeamTool::default(),
                    properties: PropertiesLayout::default(),
                    nodes: NodeDisplay::default(),
                    beams: BeamDisplay::default(),
                    node_style: &mut node_style,
                    beam_style: &mut beam_style,
                    section_drafts: &mut section_drafts,
                    t,
                    colors: GuiColors::default(),
                    commands,
                    menu_open: false,
                    section_pane: None,
                };
                let _ = tab_content(ui, SidebarTab::Sections, FontSettings::default(), &mut pane);
            });
            // The delta belongs to a renderer this test does not have.
            output.textures_delta.clear();
            self.icons = painted_icon_boxes(&output);
            self.icon_fills = painted_icon_fills(&output);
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

    /// The rectangle and the fill of every icon-only control box of a frame an output painted.
    fn painted_icon_fills(output: &egui::FullOutput) -> Vec<(egui::Rect, egui::Color32)> {
        fn walk(shape: &egui::Shape, out: &mut Vec<(egui::Rect, egui::Color32)>) {
            match shape {
                egui::Shape::Rect(rect)
                    if (rect.rect.width() - FRAME_ICON_BUTTON).abs() < 0.01
                        && (rect.rect.height() - FRAME_ICON_BUTTON).abs() < 0.01 =>
                {
                    out.push((rect.rect, rect.fill));
                }
                egui::Shape::Vec(shapes) => {
                    for shape in shapes {
                        walk(shape, out);
                    }
                }
                _ => {}
            }
        }
        let mut out = Vec::new();
        for clipped in &output.shapes {
            walk(&clipped.shape, &mut out);
        }
        out
    }

    #[test]
    fn the_section_mesh_eye_button_queues_its_line() {
        let summary = TessellationSummary {
            nodes: 120,
            triangles: 200,
            min_angle: 24.6,
        };
        let mut pane = TessellationPane::new(Some(summary));
        let painted = pane.frame(Vec::new());
        let t = Language::default().translations();
        // The eye heads the frame body: below the frame title, above the target edge length.
        let at = pane.eye_icon();
        let title = caption_at(&painted, t.section_frame_tessellation);
        let size = caption_at(&painted, t.section_mesh_size);
        assert!(at.y > title.y, "the mesh eye is not under its title");
        assert!(
            at.y < size.y,
            "the mesh eye is not above the size field: {at:?} vs {size:?}"
        );
        // The frame holds those two controls and the read-out of the mesh: no button builds or
        // drops the tessellation - it follows the draft.
        caption_at(&painted, t.section_mesh_nodes);
        assert_eq!(
            pane.icons.len(),
            HEADER_ICONS + 2,
            "the frame painted {:?}",
            pane.icons
        );
        for gone in ["Generate", "Clear", "Refine", "Add Node"] {
            assert!(
                !painted.iter().any(|(text, _)| text == gone),
                "the frame still paints a `{gone}` button: {painted:?}"
            );
        }
        // The eye is the first of the two, left of the local-density tool.
        let density = pane.density_icon();
        assert!(
            at.x < density.x,
            "the eye is not left of the density tool: {at:?} vs {density:?}"
        );
        pane.frame(vec![moved(at)]);
        pane.frame(vec![button(at, true)]);
        pane.frame(vec![button(at, false)]);
        assert_eq!(pane.commands, ["section mesh show toggle"]);

        // Without a mesh there is nothing to show and nothing to densify: the eye is inert.
        let mut empty = TessellationPane::new(None);
        empty.frame(Vec::new());
        let at = empty.eye_icon();
        empty.frame(vec![moved(at)]);
        empty.frame(vec![button(at, true)]);
        empty.frame(vec![button(at, false)]);
        assert!(empty.commands.is_empty(), "{:?}", empty.commands);
    }

    #[test]
    fn the_section_mesh_density_button_queues_its_line() {
        let summary = TessellationSummary {
            nodes: 120,
            triangles: 200,
            min_angle: 24.6,
        };
        let mut pane = TessellationPane::new(Some(summary));
        pane.frame(Vec::new());
        let at = pane.density_icon();
        pane.frame(vec![moved(at)]);
        pane.frame(vec![button(at, true)]);
        pane.frame(vec![button(at, false)]);
        assert_eq!(pane.commands, ["section mesh density toggle"]);

        // Without a mesh there is nothing to densify: the tool is inert.
        let mut empty = TessellationPane::new(None);
        empty.frame(Vec::new());
        let at = empty.density_icon();
        empty.frame(vec![moved(at)]);
        empty.frame(vec![button(at, true)]);
        empty.frame(vec![button(at, false)]);
        assert!(empty.commands.is_empty(), "{:?}", empty.commands);

        // The tool reads lit while its gesture is in hand: its box takes the raised surface the
        // `section_frame_icon` paints a lit control with.
        let lit_fill = |density: bool| {
            let mut state = TessellationPane::new(Some(summary));
            state.density = density;
            state.frame(Vec::new());
            state
                .icon_fills
                .get(HEADER_ICONS + 1)
                .map(|(_, fill)| *fill)
                .expect("the density icon painted no box")
        };
        let colors = GuiColors::default();
        assert_eq!(lit_fill(true), chrome::tab_fill(true, false, colors));
        assert_eq!(lit_fill(false), chrome::tab_fill(false, false, colors));
    }

    #[test]
    fn the_section_properties_numbers_are_tabulated_in_columns() {
        let t = Language::default().translations();
        let report = closed_rectangle(DVec2::new(0.0, 0.0), DVec2::new(0.2, 0.1));

        // A wide pane: every pair of numbers is one line of a two-column table - the labels sit
        // flush left at each column's edge, the numbers flush right at each column's edge.
        let mut wide = SectionPropertiesPane::at(Some(report), 480.0, 800.0);
        let painted = wide.frame_sized(Vec::new());
        let find = |text: &str| -> (f32, f32, f32) {
            let (pos, size) = painted
                .iter()
                .find(|(caption, ..)| caption == text)
                .map(|(_, pos, size)| (*pos, *size))
                .unwrap_or_else(|| panic!("`{text}` is not painted: {painted:?}"));
            (pos.x, pos.x + size.x, pos.y)
        };

        // Column 1 labels share one left edge; column 2 labels share another, right of the whole
        // first column.
        let left_labels = [
            t.section_properties_perimeter,
            "CoG y",
            "Iy",
            "Iyz",
            "Iu",
            "rGu",
            "Wel.u",
        ];
        let right_labels = [
            t.section_properties_area,
            "CoG z",
            "Iz",
            "α",
            "Iv",
            "rGv",
            "Wel.v",
        ];
        let left_x = find(left_labels[0]).0;
        for label in left_labels {
            let x = find(label).0;
            assert!(
                (x - left_x).abs() < 0.5,
                "`{label}` is not flush left with the first column: {x} vs {left_x}"
            );
        }
        let right_x = find(right_labels[0]).0;
        for label in right_labels {
            let x = find(label).0;
            assert!(
                (x - right_x).abs() < 0.5,
                "`{label}` is not flush left with the second column: {x} vs {right_x}"
            );
        }
        assert!(
            right_x > left_x + 100.0,
            "the two columns are not clearly separated: {left_x} vs {right_x}"
        );

        // The numbers of each column end on one right edge.
        let column = |values: &[&str], label_x: f32| -> f32 {
            let mut edge = None;
            for value in values {
                let (start, end, _) = find(value);
                let expected = *edge.get_or_insert(end);
                assert!(
                    (end - expected).abs() < 0.5,
                    "`{value}` does not end on its column's right edge: {end} vs {expected}"
                );
                assert!(start > label_x, "`{value}` starts before its label");
            }
            edge.unwrap_or_default()
        };
        let left_edge = column(
            &["60.00 cm", "100.00 mm", "0.00 cm4", "5.77 cm", "666.67 cm3"],
            left_x,
        );
        let right_edge = column(
            &["200.00 cm2", "50.00 mm", "2.89 cm", "333.33 cm3"],
            right_x,
        );
        assert!(
            right_edge > left_edge && right_x - left_edge >= 10.0,
            "the columns are not separated: {left_edge} vs {right_x}"
        );

        // A pair is one table line: `Perimeter` and `Area` share the row, so do `Iy` and `Iz`.
        for (first, second) in [
            (t.section_properties_perimeter, t.section_properties_area),
            ("Iy", "Iz"),
            ("Wel.u", "Wel.v"),
        ] {
            let first_y = find(first).2;
            let second_y = find(second).2;
            assert!(
                (first_y - second_y).abs() < 1.0,
                "`{first}` and `{second}` are not on the same table line: {first_y} vs {second_y}"
            );
        }

        // A narrower pane keeps one column: the pair stacks, labels still flush left and the
        // numbers still end on one right edge.
        let mut narrow = SectionPropertiesPane::at(Some(report), 230.0, 800.0);
        let painted = narrow.frame_sized(Vec::new());
        let find_narrow = |text: &str| -> (f32, f32, f32) {
            painted
                .iter()
                .find(|(caption, ..)| caption == text)
                .map(|(_, pos, size)| (pos.x, pos.x + size.x, pos.y))
                .unwrap_or_else(|| panic!("`{text}` is not painted: {painted:?}"))
        };
        let perimeter = find_narrow(t.section_properties_perimeter);
        let area = find_narrow(t.section_properties_area);
        assert!(
            area.2 > perimeter.2 + 2.0,
            "the second pair did not stack in a one-column pane: {perimeter:?} vs {area:?}"
        );
        let first = find_narrow("60.00 cm");
        let second = find_narrow("0.00 cm4");
        assert!(
            (first.1 - second.1).abs() < 0.5,
            "the single-column numbers do not share a right edge: {first:?} vs {second:?}"
        );
        assert!(
            (perimeter.0 - area.0).abs() < 0.5,
            "the labels are not flush left"
        );
        assert!(first.0 > perimeter.0);

        // A pane narrower than one cell stacks each number under its label.
        let mut tiny = SectionPropertiesPane::at(Some(report), 120.0, 800.0);
        let painted = tiny.frame(Vec::new());
        let perimeter = caption_at(&painted, t.section_properties_perimeter);
        let perimeter_value = caption_at(&painted, "60.00 cm");
        let area = caption_at(&painted, t.section_properties_area);
        assert!(
            perimeter_value.y > perimeter.y + 2.0,
            "the number did not go under its label: {perimeter:?} vs {perimeter_value:?}"
        );
        assert!(
            area.y > perimeter_value.y + 2.0,
            "the second cell is not under the first: {area:?} vs {perimeter_value:?}"
        );
    }

    #[test]
    fn a_tall_tab_scrolls_with_the_mouse_wheel() {
        // A pane shorter than its content: the wheel scrolls the frame up under the fixed title,
        // and a wheel away from the pane changes nothing.
        let report = closed_rectangle(DVec2::new(0.0, 0.0), DVec2::new(0.2, 0.1));
        let mut pane = SectionPropertiesPane::at(Some(report), 272.0, 220.0);
        let t = Language::default().translations();
        let painted = pane.frame(Vec::new());
        let before = caption_at(&painted, t.section_properties_perimeter).y;

        // The wheel while the pointer rests on the pane: the slider follows it and the numbers
        // move up (a negative delta scrolls down the content).
        let wheel = egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0.0, -6.0),
            phase: egui::TouchPhase::Move,
            modifiers: egui::Modifiers::NONE,
        };
        let over = egui::pos2(120.0, 120.0);
        let mut painted = pane.frame(vec![moved(over)]);
        for _ in 0..6 {
            painted = pane.frame(vec![wheel.clone()]);
        }
        let after = caption_at(&painted, t.section_properties_perimeter).y;
        assert!(
            after < before - 5.0,
            "the pane did not scroll: {before} -> {after}"
        );

        // Scrolling back up returns the row towards where it started.
        let upward = egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0.0, 6.0),
            phase: egui::TouchPhase::Move,
            modifiers: egui::Modifiers::NONE,
        };
        for _ in 0..12 {
            painted = pane.frame(vec![upward.clone()]);
        }
        let back = caption_at(&painted, t.section_properties_perimeter).y;
        assert!(
            (back - before).abs() < 2.0,
            "the pane did not scroll back to the top: {before} -> {back}"
        );
    }

    /// The rows of the `Geometry` frame, driven headlessly.
    ///
    /// The icons paint no text, so the rows report the rectangles they took and the test aims at
    /// one button of them by the constants the rows themselves lay them out with. The text a frame
    /// painted is kept too, so a test can aim at an item of the circle's method menu.
    struct SectionToolRow {
        ctx: egui::Context,
        screen: egui::Rect,
        /// Whether the frame is enabled - false while the 3D view is the one in front.
        enabled: bool,
        /// What the draft measures, `None` while no closed contour encloses an area.
        report: Option<SectionReport>,
        /// Whether the draft holds anything to act on: the modifiers are enabled with one object.
        has_objects: bool,
        /// The modifier gesture in the editor's hand.
        modifier: Option<SectionModifier>,
        /// Rectangle the row of drawing tools took in the last frame.
        row: egui::Rect,
        /// Rectangle the second row - the modifier icons - took in the last frame.
        modifiers: egui::Rect,
        /// Lines the rows queued.
        commands: Vec<String>,
        /// Every string the last frame painted, with the rectangle it took.
        texts: Vec<(String, egui::Rect)>,
        /// Whether a method menu of the row was open in the last frame - the mirror the panel
        /// publishes for `Modals` and the pointer capture.
        menu_open: bool,
        /// Clicks the stand-in view took in the last frame while a method menu owned the
        /// pointer (`owned_view_clicks`), and where - a click the view took while no menu did
        /// would be a click that reached the canvas behind a menu.
        owned_view_clicks: Vec<egui::Pos2>,
        /// View clicks the last frame gave to the view while no method menu was open.
        unowned_view_clicks: Vec<egui::Pos2>,
    }

    /// The rectangle the harness' stand-in **view** takes: below the rows, where the method
    /// menus never reach - the section canvas the rows open their menus over.
    fn view_rect() -> egui::Rect {
        egui::Rect::from_min_max(egui::pos2(4.0, 320.0), egui::pos2(276.0, 596.0))
    }

    impl SectionToolRow {
        fn new(enabled: bool) -> Self {
            Self {
                ctx: egui::Context::default(),
                screen: egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(280.0, 600.0)),
                enabled,
                report: None,
                has_objects: false,
                modifier: None,
                row: egui::Rect::NOTHING,
                modifiers: egui::Rect::NOTHING,
                commands: Vec::new(),
                texts: Vec::new(),
                menu_open: false,
                owned_view_clicks: Vec::new(),
                unowned_view_clicks: Vec::new(),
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

        /// Centre of the `index`-th icon of the second row (the modifiers).
        fn modifier_icon_centre(&self, index: usize) -> egui::Pos2 {
            egui::pos2(
                self.modifiers.min.x
                    + index as f32 * (FRAME_ICON_BUTTON + FRAME_ICON_SPACING)
                    + FRAME_ICON_BUTTON * 0.5,
                self.modifiers.center().y,
            )
        }

        /// Hovers, presses and releases the point `at`.
        fn click_at(&mut self, at: egui::Pos2) {
            self.frame(vec![moved(at)]);
            self.frame(vec![button(at, true)]);
            self.frame(vec![button(at, false)]);
        }

        /// Hovers, presses and releases the `index`-th icon.
        fn click(&mut self, index: usize) {
            self.click_at(self.icon_centre(index));
        }

        /// Hovers, presses and releases a point of the stand-in view below the rows - the
        /// click the user makes back in the section canvas while a method menu is open.
        fn click_in_view(&mut self) {
            self.click_at(view_rect().center());
        }

        /// The centre of the rectangle the text `label` took in the last frame.
        fn text_centre(&self, label: &str) -> Option<egui::Pos2> {
            self.texts
                .iter()
                .find(|(text, _)| text == label)
                .map(|(_, rect)| rect.center())
        }

        /// Draws frames until the text `label` is painted, answering its centre.
        fn settle_text(&mut self, label: &str) -> Option<egui::Pos2> {
            for _ in 0..6 {
                self.frame(Vec::new());
                if let Some(at) = self.text_centre(label) {
                    return Some(at);
                }
            }
            None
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
            let mut material_frames = MaterialFrames::default();
            let mut material_drafts = MaterialDrafts::default();
            let mut section_drafts = SectionMeshDrafts::default();
            let commands = &mut self.commands;
            let enabled = self.enabled;
            let report = self.report;
            let has_objects = self.has_objects;
            let modifier = self.modifier;
            let row = &mut self.row;
            let modifiers = &mut self.modifiers;
            let menu_open = &mut self.menu_open;
            let owned = &mut self.owned_view_clicks;
            let unowned = &mut self.unowned_view_clicks;
            let mut output = self.ctx.run_ui(input, |ui| {
                ui.set_min_width(272.0);
                let mut pane = PaneData {
                    frames: GeometryFrames::default(),
                    section_frames: &mut section_frames,
                    material_frames: &mut material_frames,
                    material_drafts: &mut material_drafts,
                    material: None,
                    section_active: enabled,
                    section_tool: None,
                    section_has_objects: has_objects,
                    section_savable: false,
                    section_modifier: modifier,
                    section_construction: false,
                    section_report: report,
                    section_axes: false,
                    section_mesh: SectionMeshPanel::default(),

                    menu: MenuSettings::default(),
                    tool: NodeTool::default(),
                    beam_tool: BeamTool::default(),
                    properties: PropertiesLayout::default(),
                    nodes: NodeDisplay::default(),
                    beams: BeamDisplay::default(),
                    node_style: &mut node_style,
                    beam_style: &mut beam_style,
                    section_drafts: &mut section_drafts,
                    t,
                    colors: GuiColors::default(),
                    commands,
                    menu_open: false,
                    section_pane: Some(view_rect()),
                };
                let (tools, second) = ui
                    .add_enabled_ui(enabled, |ui| {
                        let tools = section_tools_row(ui, &mut pane);
                        let second = section_modifiers_row(ui, &mut pane);
                        (tools, second)
                    })
                    .inner;
                *row = tools;
                *modifiers = second;
                // The rows run before the view, exactly as `sidebar_panel` runs before
                // `section_view`: a click the view takes here is one the chrome did not own.
                let view = ui.interact(
                    view_rect(),
                    egui::Id::new("test_sidebar_view"),
                    egui::Sense::click_and_drag(),
                );
                *menu_open = pane.menu_open;
                owned.clear();
                unowned.clear();
                if view.clicked() {
                    let at = view.interact_pointer_pos().unwrap_or(view_rect().center());
                    if pane.menu_open {
                        owned.push(at);
                    } else {
                        unowned.push(at);
                    }
                }
            });
            self.texts = painted_texts(&output);
            // The delta belongs to a renderer this test does not have.
            output.textures_delta.clear();
        }
    }

    /// The icon-only controls the header row of the `sections` pane paints before any frame icon:
    /// the load-from-library, save and save-to-library buttons beside `New Custom`. A harness
    /// that measures a frame's icons skips them.
    const HEADER_ICONS: usize = 3;

    /// The boxes of the icon-only controls a frame painted: the square buttons every
    /// `section_frame_icon` allocates, nested shape lists included.
    fn painted_icon_boxes(output: &egui::FullOutput) -> Vec<egui::Rect> {
        fn walk(shape: &egui::Shape, out: &mut Vec<egui::Rect>) {
            match shape {
                egui::Shape::Rect(rect)
                    if (rect.rect.width() - FRAME_ICON_BUTTON).abs() < 0.01
                        && (rect.rect.height() - FRAME_ICON_BUTTON).abs() < 0.01 =>
                {
                    out.push(rect.rect);
                }
                egui::Shape::Vec(shapes) => {
                    for shape in shapes {
                        walk(shape, out);
                    }
                }
                _ => {}
            }
        }
        let mut out = Vec::new();
        for clipped in &output.shapes {
            walk(&clipped.shape, &mut out);
        }
        out
    }

    /// Every string a frame painted and the rectangle it took - popups included.
    fn painted_texts(output: &egui::FullOutput) -> Vec<(String, egui::Rect)> {
        fn walk(shape: &egui::Shape, out: &mut Vec<(String, egui::Rect)>) {
            match shape {
                egui::Shape::Text(text) => {
                    let rect = egui::Rect::from_min_size(text.pos, text.galley.rect.size());
                    out.push((text.galley.text().to_owned(), rect));
                }
                egui::Shape::Vec(shapes) => {
                    for shape in shapes {
                        walk(shape, out);
                    }
                }
                _ => {}
            }
        }
        let mut out = Vec::new();
        for clipped in &output.shapes {
            walk(&clipped.shape, &mut out);
        }
        out
    }

    #[test]
    fn a_section_tool_icon_queues_its_line() {
        let mut row = SectionToolRow::new(true);
        row.frame(Vec::new());
        // Eight icons on one row: the select cursor first, then the six creation tools in
        // `SectionTool::ALL` order, then the construction toggle that closes the row.
        let icons = 1 + SectionTool::ALL.len() + 1;
        assert!(
            (row.row.width()
                - (icons as f32 * FRAME_ICON_BUTTON + (icons - 1) as f32 * FRAME_ICON_SPACING))
                .abs()
                < 0.5,
            "the row is {:?} wide",
            row.row.width()
        );

        // The first icon is the selection mode.
        row.commands.clear();
        row.click(0);
        assert_eq!(row.commands, ["section tool select"]);

        // Every other icon flips the tool it stands for; the circle, the arc and the fillet open
        // their menus instead.
        for (offset, tool) in SectionTool::ALL.into_iter().enumerate() {
            if matches!(
                tool,
                SectionTool::Circle | SectionTool::Arc | SectionTool::Fillet
            ) {
                continue;
            }
            row.commands.clear();
            row.click(offset + 1);
            assert_eq!(row.commands, [tool.toggle_command()], "{tool:?}");
        }

        // The last icon is the construction toggle: an action on the pick, not a tool in hand.
        row.commands.clear();

        row.click(1 + SectionTool::ALL.len());
        assert_eq!(row.commands, ["section construction toggle"]);
    }

    #[test]
    fn the_circle_icon_opens_the_menu_of_its_three_methods() {
        let mut row = SectionToolRow::new(true);
        row.frame(Vec::new());
        let circle = 1 + SectionTool::ALL
            .iter()
            .position(|tool| *tool == SectionTool::Circle)
            .expect("the circle is a tool");
        let t = Language::default().translations();
        row.click(circle);
        for method in CircleMethod::ALL {
            // A click on the circle icon opens the menu and queues nothing by itself; the frame
            // after it paints the three method labels of the menu.
            let item = row
                .settle_text(t.circle_method(method))
                .unwrap_or_else(|| panic!("{method:?} is not on the menu: {:?}", row.texts));
            row.commands.clear();
            row.click_at(item);
            row.frame(Vec::new());
            assert_eq!(row.commands, [method.command()], "{method:?}");
            // The menu closed with the pick; open it again for the next method.
            row.click(circle);
        }
    }

    #[test]
    fn the_arc_icon_opens_the_menu_of_its_three_methods() {
        let mut row = SectionToolRow::new(true);
        row.frame(Vec::new());
        let arc = 1 + SectionTool::ALL
            .iter()
            .position(|tool| *tool == SectionTool::Arc)
            .expect("the arc is a tool");
        let t = Language::default().translations();
        row.click(arc);
        for method in ArcMethod::ALL {
            // A click on the arc icon opens the menu and queues nothing by itself; the frame
            // after it paints the three method labels of the menu.
            let item = row
                .settle_text(t.arc_method(method))
                .unwrap_or_else(|| panic!("{method:?} is not on the menu: {:?}", row.texts));
            row.commands.clear();
            row.click_at(item);
            row.frame(Vec::new());
            assert_eq!(row.commands, [method.command()], "{method:?}");
            // The menu closed with the pick; open it again for the next method.
            row.click(arc);
        }
    }

    #[test]
    fn a_click_in_the_view_takes_the_first_method_of_a_tool_menu() {
        // With a method menu up, a click back in the canvas is the click on its **first** item:
        // the first method is queued, the menu closes, and the canvas never takes that click for
        // itself (so it places no point on it). A click on the icon toggles the menu shut and a
        // click outside the canvas only closes it - neither takes a method.
        let t = Language::default().translations();
        let cases = [
            (
                SectionTool::Circle,
                t.circle_method(CircleMethod::ALL[0]),
                CircleMethod::ALL[0].command(),
            ),
            (
                SectionTool::Arc,
                t.arc_method(ArcMethod::ALL[0]),
                ArcMethod::ALL[0].command(),
            ),
            (
                SectionTool::Fillet,
                t.fillet_method(FilletMethod::ALL[0]),
                FilletMethod::ALL[0].command(),
            ),
        ];
        for (tool, first, first_command) in cases {
            let mut row = SectionToolRow::new(true);
            row.frame(Vec::new());
            let icon = 1 + SectionTool::ALL
                .iter()
                .position(|candidate| *candidate == tool)
                .expect("the tool is on the row");
            row.click(icon);
            // The menu is up - the first method is on it - and it owns the pointer.
            assert!(
                row.settle_text(first).is_some(),
                "{tool:?}: the menu is not up: {:?}",
                row.texts
            );
            assert!(row.menu_open, "{tool:?}: the open menu is not mirrored");
            assert!(row.commands.is_empty(), "{tool:?}: opening took a method");

            // A click down in the view: it is the click on the first method. The menu closes and
            // the click the view took was owned by the menu, so the canvas placed nothing on it.
            row.click_in_view();
            assert_eq!(
                row.commands,
                [first_command],
                "{tool:?}: the click in the view did not take the first method"
            );
            assert!(
                row.unowned_view_clicks.is_empty(),
                "{tool:?}: the view saw a click no menu owned: {:?}",
                row.unowned_view_clicks
            );
            assert_eq!(
                row.owned_view_clicks.len(),
                1,
                "{tool:?}: the click that took the method was not the menu's"
            );
            row.frame(Vec::new());
            assert!(!row.menu_open, "{tool:?}: the menu did not close");
            assert!(
                row.text_centre(first).is_none(),
                "{tool:?}: the menu is still painted: {:?}",
                row.texts
            );

            // A second click on the icon toggles the menu shut: it takes no method.
            row.commands.clear();
            row.click(icon);
            row.settle_text(first);
            row.commands.clear();
            row.click(icon);
            row.frame(Vec::new());
            assert!(
                row.commands.is_empty(),
                "{tool:?}: closing the menu on its icon took a method: {:?}",
                row.commands
            );
            assert!(
                !row.menu_open,
                "{tool:?}: the menu did not close on its icon"
            );

            // A click outside the canvas only closes the menu: no method is taken.
            row.click(icon);
            row.settle_text(first);
            row.commands.clear();
            row.click_at(egui::pos2(278.0, 250.0));
            assert!(
                row.commands.is_empty(),
                "{tool:?}: a click outside the canvas took a method: {:?}",
                row.commands
            );
            row.frame(Vec::new());
            assert!(!row.menu_open, "{tool:?}: the menu did not close outside");
        }
    }

    #[test]
    fn every_section_tool_glyph_is_painted_inside_its_box() {
        // A glyph lives inside the icon's square: a stroke outside it lands on the neighbouring
        // icons (the rectangle's corners once went far out because they were run through
        // `point()` as if they were fractions).
        let ctx = egui::Context::default();
        let glyph = egui::Rect::from_min_size(egui::pos2(40.0, 40.0), egui::vec2(24.0, 24.0));
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(200.0, 200.0),
            )),
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |ui| {
            let painter = ui.painter().clone();
            for tool in SectionTool::ALL {
                paint_section_tool_icon(&painter, tool, glyph, egui::Color32::WHITE);
            }
        });
        let bounds = glyph.expand(1.0);
        fn check(shape: &egui::Shape, bounds: egui::Rect, outside: &mut Vec<String>) {
            match shape {
                egui::Shape::LineSegment { points, .. } => {
                    for point in points {
                        if !bounds.contains(*point) {
                            outside.push(format!("a stroke point {point:?} is outside {bounds:?}"));
                        }
                    }
                }
                egui::Shape::Circle(circle) => {
                    let reach = circle.radius + circle.stroke.width;
                    let corner = egui::vec2(reach, reach);
                    if !(bounds.contains(circle.center + corner)
                        && bounds.contains(circle.center - corner))
                    {
                        outside.push(format!(
                            "a circle at {:?} reaches outside {bounds:?}",
                            circle.center
                        ));
                    }
                }
                egui::Shape::Vec(shapes) => {
                    for shape in shapes {
                        check(shape, bounds, outside);
                    }
                }
                _ => {}
            }
        }
        let mut outside = Vec::new();
        for clipped in &output.shapes {
            check(&clipped.shape, bounds, &mut outside);
        }
        // The frame's texture delta is cleared before the output is dropped (a dropped delta is
        // a debug assertion in `epaint`), and the output goes before the assertion so a failure
        // is a plain test failure rather than a crash while unwinding.
        output.textures_delta.clear();
        drop(output);
        assert!(outside.is_empty(), "{outside:#?}");
    }

    #[test]
    fn every_modifier_glyph_is_painted_inside_its_box() {
        // The twin of the tool-glyph test: an offset copy or a filled arrowhead that reaches past
        // the icon's square would land on its neighbour.
        let ctx = egui::Context::default();
        let glyph = egui::Rect::from_min_size(egui::pos2(40.0, 40.0), egui::vec2(24.0, 24.0));
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(200.0, 200.0),
            )),
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |ui| {
            let painter = ui.painter().clone();
            for modifier in SectionModifier::ALL {
                paint_section_modifier_icon(&painter, modifier, glyph, egui::Color32::WHITE);
            }
        });
        let bounds = glyph.expand(1.0);
        fn check(shape: &egui::Shape, bounds: egui::Rect, outside: &mut Vec<String>) {
            match shape {
                egui::Shape::LineSegment { points, .. } => {
                    for point in points {
                        if !bounds.contains(*point) {
                            outside.push(format!("a stroke point {point:?} is outside {bounds:?}"));
                        }
                    }
                }
                egui::Shape::Path(path) => {
                    for &point in &path.points {
                        if !bounds.contains(point) {
                            outside.push(format!("a fill point {point:?} is outside {bounds:?}"));
                        }
                    }
                }
                egui::Shape::Circle(circle) => {
                    let reach = circle.radius + circle.stroke.width;
                    let corner = egui::vec2(reach, reach);
                    if !(bounds.contains(circle.center + corner)
                        && bounds.contains(circle.center - corner))
                    {
                        outside.push(format!(
                            "a circle at {:?} reaches outside {bounds:?}",
                            circle.center
                        ));
                    }
                }
                egui::Shape::Vec(shapes) => {
                    for shape in shapes {
                        check(shape, bounds, outside);
                    }
                }
                _ => {}
            }
        }
        let mut outside = Vec::new();
        for clipped in &output.shapes {
            check(&clipped.shape, bounds, &mut outside);
        }
        output.textures_delta.clear();
        drop(output);
        assert!(outside.is_empty(), "{outside:#?}");
    }

    #[test]
    fn the_fillet_icon_opens_the_menu_of_its_two_corners() {
        let mut row = SectionToolRow::new(true);
        row.frame(Vec::new());
        let fillet = 1 + SectionTool::ALL
            .iter()
            .position(|tool| *tool == SectionTool::Fillet)
            .expect("the fillet is a tool");
        let t = Language::default().translations();
        row.click(fillet);
        for method in FilletMethod::ALL {
            // A click on the fillet icon opens the menu and queues nothing by itself; the frame
            // after it paints the two corner labels of the menu.
            let item = row
                .settle_text(t.fillet_method(method))
                .unwrap_or_else(|| panic!("{method:?} is not on the menu: {:?}", row.texts));
            row.commands.clear();
            row.click_at(item);
            row.frame(Vec::new());
            assert_eq!(row.commands, [method.command()], "{method:?}");
            // The menu closed with the pick; open it again for the next corner.
            row.click(fillet);
        }
    }

    #[test]
    fn the_modifier_icons_sit_under_the_tools_and_queue_their_lines() {
        let report = closed_rectangle(DVec2::new(0.0, 0.0), DVec2::new(0.2, 0.1));
        let mut row = SectionToolRow::new(true);
        row.report = Some(report);
        row.has_objects = true;
        row.frame(Vec::new());
        // The eight modifiers are a second row: under the drawing tools, on their left edge.
        assert!(
            row.modifiers.min.y > row.row.max.y,
            "the modifier icons are not on a second row: {:?} vs {:?}",
            row.modifiers,
            row.row
        );
        assert!(
            (row.modifiers.min.x - row.row.min.x).abs() < 0.5,
            "the two rows do not share their left edge: {:?} vs {:?}",
            row.modifiers,
            row.row
        );
        let icons = 8;
        assert!(
            (row.modifiers.width()
                - (icons as f32 * FRAME_ICON_BUTTON + (icons - 1) as f32 * FRAME_ICON_SPACING))
                .abs()
                < 0.5,
            "the modifier row is {:?} wide",
            row.modifiers.width()
        );
        // Each icon queues the line of its modifier, in the order Move, Rotate, Delete, Center on
        // CoG, Symmetry, Scale, Copy, Offset - enabled as soon as the draft holds one object,
        // without a pick.
        for (index, expected) in [
            "section move",
            "section rotate",
            "section erase",
            "section center cog",
            "section symmetry",
            "section scale",
            "section copy",
            "section offset",
        ]
        .into_iter()
        .enumerate()
        {
            row.commands.clear();
            row.click_at(row.modifier_icon_centre(index));
            assert_eq!(row.commands, [expected], "icon {index}");
        }

        // On an empty draft every modifier is inert - Delete included.
        row.commands.clear();
        row.has_objects = false;
        row.report = None;
        row.frame(Vec::new());
        for index in 0..icons {
            row.click_at(row.modifier_icon_centre(index));
            assert!(
                row.commands.is_empty(),
                "icon {index} queued {:?}",
                row.commands
            );
        }
        // With one object drawn the seven answer, but Center on CoG still needs a closed contour.
        row.has_objects = true;
        row.frame(Vec::new());
        row.click_at(row.modifier_icon_centre(3));
        assert!(row.commands.is_empty(), "{:?}", row.commands);

        // And while the 3D view is the one in front.
        let mut off = SectionToolRow::new(false);
        off.report = Some(report);
        off.has_objects = true;
        off.frame(Vec::new());
        for index in 0..icons {
            off.click_at(off.modifier_icon_centre(index));
        }
        assert!(off.commands.is_empty(), "{:?}", off.commands);
    }

    #[test]
    fn the_section_tool_icons_are_inert_outside_the_section_view() {
        let mut row = SectionToolRow::new(false);
        row.frame(Vec::new());
        for index in 0..=SectionTool::ALL.len() {
            row.commands.clear();
            row.click(index);
            assert!(
                row.commands.is_empty(),
                "icon {index} queued {:?} on the 3D view",
                row.commands
            );
        }
    }

    #[test]
    fn the_material_loading_icons_queue_their_lines() {
        let mut sheet = MaterialSheet::new();
        sheet.material = Some(pane_material());
        for (index, line) in [
            MATERIAL_LIBRARY_DEFAULT_COMMAND,
            MATERIAL_LIBRARY_USER_COMMAND,
            MATERIAL_CUSTOM_COMMAND,
            MATERIAL_SAVE_COMMAND,
            MATERIAL_SAVE_USER_COMMAND,
        ]
        .into_iter()
        .enumerate()
        {
            sheet.click(index);
            assert_eq!(sheet.commands, [line], "icon {index}");
        }

        // With nothing being edited the two save icons are inert: the loading icons still open
        // the library dialog and start a custom material.
        sheet.material = None;
        for index in [0, 1, 2] {
            sheet.click(index);
            assert_eq!(sheet.commands.len(), 1, "icon {index}");
        }
        for index in [3, 4] {
            sheet.click(index);
            assert!(
                sheet.commands.is_empty(),
                "save icon {index} queued {:?} with no material",
                sheet.commands
            );
        }
    }

    #[test]
    fn the_characteristics_frame_puts_the_strengths_first() {
        let mut sheet = MaterialSheet::new();
        sheet.material = Some(pane_material());
        sheet.frame(Vec::new());
        let t = Language::default().translations();
        let y = |label: &str| {
            sheet
                .texts
                .iter()
                .find(|(text, _)| text == label)
                .map(|(_, rect)| rect.min.y)
                .unwrap_or_else(|| panic!("`{label}` is not painted: {:?}", sheet.texts))
        };
        // Yield strength is the first field, the tensile strength the second, then the
        // characteristics after them.
        assert!(
            y(t.material_yield) < y(t.material_tensile),
            "yield strength is not above the tensile strength"
        );
        assert!(
            y(t.material_tensile) < y(t.material_young),
            "the tensile strength is not above Young's modulus"
        );
        assert!(
            y(t.material_young) < y(t.material_poisson),
            "the elastic constants are out of order"
        );
    }

    #[test]
    fn loading_a_material_opens_the_characteristics_frame_with_its_fields() {
        let t = Language::default().translations();
        let mut sheet = MaterialSheet::new();
        let mut view = MaterialView::default();
        // The count of the view a pane starts from: no material was ever given to the tab.
        let mut seen = view.opened();
        // The user collapsed the frame; with no material loaded the pane leaves it as it is.
        sheet.frames.toggle(MaterialFrame::Characteristics);
        assert!(!reveal_loaded_material(
            &mut sheet.frames,
            &mut seen,
            view.opened()
        ));
        sheet.frame(Vec::new());
        assert!(
            !sheet.texts.iter().any(|(text, _)| text == t.material_yield),
            "a collapsed frame paints no field: {:?}",
            sheet.texts
        );

        // `material load` gives the tab a material: the frame opens with its fields in it.
        view.load(&pane_material());
        assert!(reveal_loaded_material(
            &mut sheet.frames,
            &mut seen,
            view.opened()
        ));
        assert!(sheet.frames.is_open(MaterialFrame::Characteristics));
        sheet.material = view.draft().cloned();
        sheet.frame(Vec::new());
        for label in [t.material_yield, t.material_tensile, t.material_young] {
            assert!(
                sheet.texts.iter().any(|(text, _)| text == label),
                "`{label}` is not painted: {:?}",
                sheet.texts
            );
        }
        assert!(
            sheet.texts.iter().any(|(text, _)| text == "235"),
            "the loaded yield strength is not painted: {:?}",
            sheet.texts
        );

        // One material opens the frame once: collapsing it again holds until the next material
        // arrives - a click in the `Materials` sheet (`material edit`), a load, a custom one.
        sheet.frames.toggle(MaterialFrame::Characteristics);
        assert!(!reveal_loaded_material(
            &mut sheet.frames,
            &mut seen,
            view.opened()
        ));
        assert!(!sheet.frames.is_open(MaterialFrame::Characteristics));
        view.open_existing(&pane_material());
        assert!(reveal_loaded_material(
            &mut sheet.frames,
            &mut seen,
            view.opened()
        ));
        assert!(sheet.frames.is_open(MaterialFrame::Characteristics));
        sheet.frames.toggle(MaterialFrame::Characteristics);
        view.open_new();
        assert!(reveal_loaded_material(
            &mut sheet.frames,
            &mut seen,
            view.opened()
        ));
        assert!(sheet.frames.is_open(MaterialFrame::Characteristics));
    }

    #[test]
    fn dragging_a_material_field_queues_one_material_set_line() {
        let mut sheet = MaterialSheet::new();
        sheet.material = Some(pane_material());
        sheet.frame(Vec::new());
        // The Young's modulus field shows `210` (GPa) beside its label.
        let t = Language::default().translations();
        assert!(
            sheet.texts.iter().any(|(text, _)| text == t.material_young),
            "the frame names the characteristic: {:?}",
            sheet.texts
        );
        let centre = sheet.text_at("210").expect("the field paints its value");

        // Hover, press, drag 10 points to the right: one GPa per point.
        sheet.frame(vec![moved(centre)]);
        sheet.frame(vec![button(centre, true)]);
        sheet.frame(vec![moved(centre + egui::vec2(10.0, 0.0))]);
        assert!(
            sheet.commands.is_empty(),
            "a drag must not commit while it is running: {:?}",
            sheet.commands
        );
        sheet.frame(vec![button(centre + egui::vec2(10.0, 0.0), false)]);
        assert_eq!(sheet.commands.len(), 1, "{:?}", sheet.commands);
        let line = &sheet.commands[0];
        let value: f64 = line
            .strip_prefix("material set young ")
            .unwrap_or_else(|| panic!("the field queues a `material set young` line, not {line}"))
            .parse()
            .expect("the line carries a number");
        assert!(
            value > 210.0,
            "the field committed the value it was seeded with: {line}"
        );
        assert!(
            (value - 220.0).abs() < 1.0,
            "the drag queued {line}, not ~220 GPa"
        );
    }

    #[test]
    fn the_material_icons_paint_inside_their_box() {
        let ctx = egui::Context::default();
        let glyph = egui::Rect::from_min_size(egui::pos2(40.0, 40.0), egui::vec2(24.0, 24.0));
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(200.0, 200.0),
            )),
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |ui| {
            let painter = ui.painter().clone();
            paint_load_default_icon(&painter, glyph, egui::Color32::WHITE);
            paint_new_material_icon(&painter, glyph, egui::Color32::WHITE);
        });
        output.textures_delta.clear();
        let bounds = glyph.expand(1.0);
        for clipped in &output.shapes {
            match &clipped.shape {
                egui::Shape::LineSegment { points, .. } => {
                    for point in points {
                        assert!(
                            bounds.contains(*point),
                            "a stroke point {point:?} is outside {bounds:?}"
                        );
                    }
                }
                egui::Shape::Rect(rect) => {
                    assert!(
                        bounds.contains(rect.rect.min) && bounds.contains(rect.rect.max),
                        "a rect {:?} reaches outside {bounds:?}",
                        rect.rect
                    );
                }
                _ => {}
            }
        }
    }

    /// A steel-like material for the `materials` pane tests.
    fn pane_material() -> Material {
        Material::new(crate::model::MaterialId::new(1), "S235".to_owned())
            .with_standard(Some("EN 10025-2".to_owned()))
            .with_field(MaterialField::Young, 210e9)
            .with_field(MaterialField::Poisson, 0.3)
            .with_field(MaterialField::Shear, 81e9)
            .with_field(MaterialField::Density, 7850.0)
            .with_field(MaterialField::Expansion, 12e-6)
            .with_field(MaterialField::Yield, 235e6)
            .with_field(MaterialField::Tensile, 360e6)
            .with_field(MaterialField::Conductivity, 50.0)
            .with_field(MaterialField::SpecificHeat, 450.0)
    }

    /// The `materials` pane driven headlessly, pass after pass.
    struct MaterialSheet {
        ctx: egui::Context,
        input: egui::RawInput,
        frames: MaterialFrames,
        drafts: MaterialDrafts,
        material: Option<Material>,
        commands: Vec<String>,
        texts: Vec<(String, egui::Rect)>,
        icons: Vec<egui::Rect>,
    }

    impl MaterialSheet {
        fn new() -> Self {
            let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(280.0, 700.0));
            Self {
                ctx: egui::Context::default(),
                input: egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                frames: MaterialFrames::default(),
                drafts: MaterialDrafts::default(),
                material: None,
                commands: Vec::new(),
                texts: Vec::new(),
                icons: Vec::new(),
            }
        }

        /// One pass of the `materials` pane, with `events` feeding the pointer.
        fn frame(&mut self, events: Vec<egui::Event>) {
            self.input.events = events;
            self.commands.clear();
            let t = Language::default().translations();
            let frames = &mut self.frames;
            let drafts = &mut self.drafts;
            let commands = &mut self.commands;
            let material = self.material.as_ref();
            let mut section_frames = SectionFrames::default();
            let mut node_style = NodeDrafts::default();
            let mut beam_style = BeamDrafts::default();
            let mut section_drafts = SectionMeshDrafts::default();
            let mut output = self.ctx.run_ui(self.input.clone(), |ui| {
                ui.set_min_width(272.0);
                let mut pane = PaneData {
                    frames: GeometryFrames::default(),
                    section_frames: &mut section_frames,
                    section_active: false,
                    section_tool: None,
                    section_has_objects: false,
                    section_savable: false,
                    section_modifier: None,
                    section_construction: false,
                    section_report: None,
                    section_axes: false,
                    section_mesh: SectionMeshPanel::default(),
                    material,
                    material_frames: frames,
                    material_drafts: drafts,
                    menu: MenuSettings::default(),
                    tool: NodeTool::default(),
                    beam_tool: BeamTool::default(),
                    properties: PropertiesLayout::default(),
                    nodes: NodeDisplay::default(),
                    beams: BeamDisplay::default(),
                    node_style: &mut node_style,
                    beam_style: &mut beam_style,
                    section_drafts: &mut section_drafts,
                    t,
                    colors: GuiColors::default(),
                    commands,
                    menu_open: false,
                    section_pane: None,
                };
                let _ = materials_frame(ui, &mut pane);
            });
            output.textures_delta.clear();
            self.icons = painted_icon_boxes(&output);
            self.texts = output
                .shapes
                .iter()
                .filter_map(|clipped| match &clipped.shape {
                    egui::Shape::Text(text) => Some((
                        text.galley.text().to_owned(),
                        egui::Rect::from_min_size(text.pos, text.galley.size()),
                    )),
                    _ => None,
                })
                .collect();
        }

        /// Hovers, presses and releases the `index`-th icon-only control.
        fn click(&mut self, index: usize) {
            self.frame(Vec::new());
            let centre = self.icons[index].center();
            self.frame(vec![moved(centre)]);
            self.frame(vec![button(centre, true)]);
            self.frame(vec![button(centre, false)]);
        }

        /// The centre of the text painted starting with `prefix`, if any.
        fn text_at(&self, prefix: &str) -> Option<egui::Pos2> {
            self.texts
                .iter()
                .find(|(text, _)| text.starts_with(prefix))
                .map(|(_, rect)| rect.center())
        }
    }
}
