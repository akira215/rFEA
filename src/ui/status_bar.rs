//! Status bar: the strip along the bottom edge of the window.
//!
//! It belongs to the chrome - the same frame surface and the same height as the
//! application bar - and holds the display units of the project on its right edge,
//! followed by the icon-only controls that switch a mode on and off, and, on its left
//! edge, the tool in hand, the selection count and the **current group** - the group every
//! member created from now on joins.
//! A control never changes the application itself: it queues the command the user
//! could have typed, so the control and the console prompt are the same action and the
//! log stays the truth. A control with a setting of its own - the node-snap radius - opens a
//! small popup on a **right click**, and the popup queues its line the same way; the
//! `Current Group` section opens the list of the model's groups on a **left click**.
//!
//! The glyphs are painted with egui primitives, like the tool sidedock's: they stay
//! crisp at any DPI, follow the theme colour and cost no asset loading inside the UI
//! pass.

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use bevy::window::RequestRedraw;
use bevy_egui::{EguiContexts, egui};

use super::app_bar::bar_height;
use super::chrome;
use super::gizmo::context_menu_style;
use super::group_table::colour_of;
use crate::app::input::UiPointerCapture;
use crate::app::settings::{
    BeamTool, FontSettings, GuiColors, InputMode, MenuSettings, NodeTool, SNAP_RADIUS_MAX,
    SNAP_RADIUS_MIN, SnapSettings, UnitSettings,
};
use crate::command::{
    CommandRequest, MeshMethod, SectionModifier, SectionTool, group_current_command, input_command,
    snap_node_radius_command,
};
use crate::i18n::{Language, Translations};
use crate::model::Model;
use crate::viewport::{MoveTool, Selection};

use super::section_name_dialog::SectionNameDialog;
use super::section_view::{SectionView, SectionWarning};
use super::tiles::PaneSlot;

/// Id of the root ui the bar is built in.
const ROOT_UI_ID: &str = "rfea_status_bar_root";

/// Id of the bottom panel itself, used by egui to persist its layout state.
const PANEL_ID: &str = "rfea_status_bar";

/// Id of the area the node-snap radius popup is drawn in.
const POPUP_ID: &str = "rfea_snap_node_popup";

/// Id of the area the current-group list is drawn in.
const PICKER_ID: &str = "rfea_group_picker";

/// Smallest width of the current-group list, in egui points.
const GROUP_PICKER_WIDTH: f32 = 140.0;

/// Tallest the current-group list grows before it scrolls, in egui points.
const GROUP_PICKER_MAX_HEIGHT: f32 = 320.0;

/// Side of the colour swatch drawn before a group's name, in egui points.
const SWATCH_SIZE: f32 = 10.0;

/// Smallest side of an icon button, in egui points.
const ICON_MIN: f32 = 8.0;

/// Corner radius of an icon button, in egui points.
const ICON_ROUNDING: u8 = 4;

/// Space between two icons, in egui points.
const ICON_SPACING: f32 = 4.0;

/// Side of the square a glyph is painted in, as a fraction of its button.
///
/// The inset keeps a margin between the glyph and the highlight of the button.
const GLYPH_FRACTION: f32 = 0.7;

/// Stroke width of the glyphs, in egui points.
const GLYPH_STROKE: f32 = 1.2;

/// The command the grid-snap icon queues: the mode it shows, flipped.
const SNAP_GRID_COMMAND: &str = "snap grid toggle";

/// The command the node-snap icon queues: the mode it shows, flipped.
const SNAP_NODE_COMMAND: &str = "snap node toggle";

/// The command the middle-snap icon queues: the mode it shows, flipped.
const SNAP_MIDDLE_COMMAND: &str = "snap middle toggle";

/// The command the beam-snap icon queues: the mode it shows, flipped.
const SNAP_BEAM_COMMAND: &str = "snap beam toggle";

/// The command the tangent-snap icon queues: the mode it shows, flipped.
const SNAP_TANGENT_COMMAND: &str = "snap tangent toggle";

/// The command the ortho icon queues: the lock it shows, flipped.
const SNAP_ORTHO_COMMAND: &str = "snap ortho toggle";

/// The command the display-units section queues: the `Settings ▸ Units…` item, whose
/// `OK` then sends the three `units …` lines.
const UNITS_DIALOG_COMMAND: &str = "units dialog";

/// Space between the text of a section and the edge of its plate, in egui points.
const SECTION_PADDING: f32 = 6.0;

/// Height of the status bar for `fonts`, in egui points.
///
/// The two strips of the shell match - the application bar on top, the status bar at
/// the bottom - and both scale with the menu font size, so the console and the tool
/// sidedock dock above the bar at any text size.
pub(super) fn status_height(fonts: FontSettings) -> f32 {
    bar_height(fonts)
}

/// One icon-only control of the status bar.
///
/// [`Self::ALL`] is the order the icons are placed in, running **in from the right edge** of the
/// window after the display-units section - so it reads backwards on screen: the last entry is the
/// leftmost icon. A new control is added there and painted by [`paint_icon`]. The translated name is
/// its tooltip and [`Self::command`] is the line a click queues - the control has no behaviour of its
/// own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum StatusIcon {
    /// Toggles the grid snapping mode.
    GridSnap,
    /// Toggles the node snapping mode of the beam tool.
    NodeSnap,
    /// Toggles the middle snapping mode of the creation tools.
    MiddleSnap,
    /// Toggles the beam snapping mode of the creation tools.
    BeamSnap,
    /// Toggles the tangent snapping mode of the section editor.
    TangentSnap,
    /// Toggles the ortho lock of the beam tool.
    Ortho,
}

/// The translated name of an input mode, drawn as the hover text of its icon.
///
/// Like the snapping icons, the control is icon-only and its label is its name: no prose.
fn input_mode_label(mode: InputMode, t: &Translations) -> &'static str {
    match mode {
        InputMode::Auto => t.status_input_auto,
        InputMode::Polar => t.status_input_polar,
        InputMode::Relative => t.status_input_relative,
        InputMode::Absolute => t.status_input_absolute,
    }
}

impl StatusIcon {
    /// Every icon, in the order they are placed from the right edge.
    ///
    /// Read left to right on screen it is `Node`, `Middle`, `Beam`, `Tangent`, `Ortho`, `Grid`, then
    /// the units plate: the two capture magnets of the creation tools sit together, the third
    /// capture follows them, the tangent mark sits right of the beam and left of the ortho lock,
    /// and the grid - the mode that is on most of the time - is the outermost one.
    pub(crate) const ALL: [Self; 6] = [
        Self::GridSnap,
        Self::Ortho,
        Self::TangentSnap,
        Self::BeamSnap,
        Self::MiddleSnap,
        Self::NodeSnap,
    ];

    /// The command a click queues.
    pub(crate) fn command(self) -> &'static str {
        match self {
            Self::GridSnap => SNAP_GRID_COMMAND,
            Self::NodeSnap => SNAP_NODE_COMMAND,
            Self::MiddleSnap => SNAP_MIDDLE_COMMAND,
            Self::BeamSnap => SNAP_BEAM_COMMAND,
            Self::TangentSnap => SNAP_TANGENT_COMMAND,
            Self::Ortho => SNAP_ORTHO_COMMAND,
        }
    }

    /// The translated name of the control, drawn as its hover text.
    fn label(self, t: &Translations) -> &'static str {
        match self {
            Self::GridSnap => t.status_snap_grid,
            Self::NodeSnap => t.status_snap_node,
            Self::MiddleSnap => t.status_snap_middle,
            Self::BeamSnap => t.status_snap_beam,
            Self::TangentSnap => t.status_snap_tangent,
            Self::Ortho => t.status_ortho,
        }
    }

    /// Whether the mode this icon stands for is on.
    fn is_on(self, snap: SnapSettings) -> bool {
        match self {
            Self::GridSnap => snap.grid,
            Self::NodeSnap => snap.node,
            Self::MiddleSnap => snap.middle,
            Self::BeamSnap => snap.beam,
            Self::TangentSnap => snap.tangent,
            Self::Ortho => snap.ortho,
        }
    }

    /// Whether the control has a setting of its own, which a right click opens.
    fn has_settings(self) -> bool {
        matches!(self, Self::NodeSnap)
    }
}

/// Where the node-snap radius popup is open, and what its field is editing.
///
/// Widget-owned transient state: the popup's position and the value in flight live here, are
/// never persisted, and the value becomes a `snap node radius` line when the gesture ends - the
/// popup never writes the setting itself.
#[derive(Resource, Debug)]
pub(crate) struct SnapPopup {
    /// Position the popup was opened at; `None` while it is closed.
    at: Option<egui::Pos2>,
    /// The radius being typed, in points, while the field is being edited.
    radius: Option<f32>,
    /// The rectangle the popup took on the last pass, so the camera ignores it.
    rect: egui::Rect,
    /// Whether it was opened this frame: the click that opened it must not close it.
    fresh: bool,
}

impl Default for SnapPopup {
    /// Closed, with no value in flight.
    fn default() -> Self {
        Self {
            at: None,
            radius: None,
            rect: egui::Rect::NOTHING,
            fresh: false,
        }
    }
}

impl SnapPopup {
    /// Whether the popup is on screen.
    pub(crate) fn is_open(&self) -> bool {
        self.at.is_some()
    }

    /// Whether `pos` lands on the popup.
    fn contains(&self, pos: egui::Pos2) -> bool {
        self.is_open() && self.rect.contains(pos)
    }

    /// Opens the popup at `position`.
    fn open(&mut self, position: egui::Pos2) {
        self.at = Some(position);
        self.radius = None;
        self.fresh = true;
    }

    /// Puts the popup away.
    fn close(&mut self) {
        self.at = None;
        self.radius = None;
        self.rect = egui::Rect::NOTHING;
    }
}

/// What a click on a control asked for.
#[derive(Debug, Clone, Copy, PartialEq)]
enum IconAction {
    /// Nothing was clicked.
    None,
    /// A left click: queue this line.
    Command(&'static str),
    /// A right click on a control that has settings: open its popup there.
    Settings(egui::Pos2),
}

/// Where the list of the model's groups is open.
///
/// Widget-owned transient state: the anchor point and the rectangle the list took on the last
/// pass, never persisted. A pick queues `model group current <id>` - the list never writes the
/// model itself.
#[derive(Resource, Debug)]
pub(crate) struct GroupPicker {
    /// Position the list was opened at; `None` while it is closed.
    at: Option<egui::Pos2>,
    /// The rectangle the list took on the last pass, so the camera ignores it.
    rect: egui::Rect,
    /// Whether it was opened this frame: the click that opened it must not close it.
    fresh: bool,
}

impl Default for GroupPicker {
    /// Closed.
    fn default() -> Self {
        Self {
            at: None,
            rect: egui::Rect::NOTHING,
            fresh: false,
        }
    }
}

impl GroupPicker {
    /// Whether the list is on screen.
    pub(crate) fn is_open(&self) -> bool {
        self.at.is_some()
    }

    /// Whether `pos` lands on the list.
    fn contains(&self, pos: egui::Pos2) -> bool {
        self.is_open() && self.rect.contains(pos)
    }

    /// Opens the list at `position`.
    fn open(&mut self, position: egui::Pos2) {
        self.at = Some(position);
        self.fresh = true;
    }

    /// Puts the list away.
    fn close(&mut self) {
        self.at = None;
        self.rect = egui::Rect::NOTHING;
    }
}

/// What the status bar reads: the modes of the editing tools, the selection, the display units and
/// the model of the project (its current group).
///
/// Grouped into one [`SystemParam`] so the system keeps a handful of parameters - a Bevy system
/// holds at most sixteen.
#[derive(SystemParam)]
pub(crate) struct StatusBarData<'w> {
    /// The snapping modes the icon-only controls stand for.
    snap: Res<'w, SnapSettings>,
    /// The input mode of the move's vector fields (`auto`, `polar`, `relative`, `absolute`),
    /// shown by its own group left of the snapping icons.
    input: Res<'w, InputMode>,
    /// The node tool, which names the tool in hand.
    tool: Res<'w, NodeTool>,
    /// The beam tool, which names the tool in hand.
    beam_tool: Res<'w, BeamTool>,
    /// The graphical move, which the left edge reports while it is in flight.
    move_tool: Res<'w, MoveTool>,
    /// The section editor: which tool is in its hand, and whether it is the view in front.
    section: Res<'w, SectionView>,
    /// The Custom section name dialog: the warning its last `OK`/`Enter` raised, if any.
    section_name: Res<'w, SectionNameDialog>,
    /// What is selected, which the left edge counts.
    selection: Res<'w, Selection>,
    /// The display units of the project, printed on the right edge.
    units: Res<'w, UnitSettings>,
    /// The contextual-menu look the popups are drawn with.
    menu: Res<'w, MenuSettings>,
    /// The model, whose **current group** the left edge names.
    model: Res<'w, Model>,
}

/// Draws the status bar: the active tool on its left edge and the display units plus
/// its icon-only controls on the right.
#[allow(clippy::too_many_arguments)]
pub(crate) fn status_bar(
    mut contexts: EguiContexts,
    colors: Res<GuiColors>,
    fonts: Res<FontSettings>,
    language: Res<Language>,
    data: StatusBarData,
    mut popup: ResMut<SnapPopup>,
    mut picker: ResMut<GroupPicker>,
    mut requests: MessageWriter<CommandRequest>,
    mut capture: ResMut<UiPointerCapture>,
    mut redraw: MessageWriter<RequestRedraw>,
) {
    let Ok(ctx) = contexts.ctx_mut() else {
        return;
    };
    let ctx = ctx.clone();
    // Only the tooltip and the words around the unit symbols are translated; the
    // command a click queues stays English.
    let t = language.translations();
    let was_open = popup.is_open();
    let picker_was_open = picker.is_open();

    // The view in front owns the read-out: the section editor names its own tool while it is the
    // one the user works in.
    let section = SectionFront {
        active: matches!(data.section.pane, PaneSlot::At(_)),
        tool: data.section.armed(),
        radius: data.section.editing_radius(),
        modifier: data.section.modifier(),
        construction: data.section.selecting_construction(),
        density: data.section.densifying(),
        mesh_method: data.section.mesh_method(),
        warning: data.section.warning(),
    };
    // A move in flight - in either view, origin pick included - names itself.
    let moving = data.move_tool.is_grab() || data.move_tool.is_origin() || data.section.moving();
    // The name dialog's warning, if it raised one: the dialog is modal, so it reads over whatever
    // view is in front.
    let name_warning = data.section_name.warning(t);

    let (lines, bar) = draw_status_bar(
        &ctx,
        status_height(*fonts),
        *data.snap,
        *data.input,
        *data.tool,
        *data.beam_tool,
        section,
        name_warning,
        moving,
        data.selection.node_count(),
        data.selection.beam_count(),
        *data.units,
        &data.model,
        t,
        *colors,
        *data.menu,
        &mut popup,
        &mut picker,
    );
    for line in lines {
        requests.write(CommandRequest::new(line));
    }
    if popup.is_open() != was_open || picker.is_open() != picker_was_open {
        redraw.write(RequestRedraw);
    }

    // The bar sits on top of the 3D viewport, so the camera must not react to
    // pointers that land on it - or on a popup it opened.
    let hovered = ctx
        .input(|input| input.pointer.hover_pos())
        .is_some_and(|pos| bar.contains(pos) || popup.contains(pos) || picker.contains(pos));
    capture.capture(hovered);
}

/// The warning the bar prints on its left edge: the name dialog's while the dialog raised one -
/// it is modal, so it reads over whatever view is in front - else the section editor's while the
/// editor is the view in front.
fn bar_warning(
    section: SectionFront,
    dialog_warning: Option<&'static str>,
    t: &Translations,
) -> Option<&'static str> {
    dialog_warning.or_else(|| {
        section
            .active
            .then_some(section.warning)
            .flatten()
            .map(|warning| t.section_warning(warning))
    })
}

/// The line the bar shows on its left edge: the tool in the user's hand, the move in flight, or
/// `Select` while neither is - the mode of the pointer when no tool is.
///
/// Every editing tool contributes its own line here, so the strip always answers "what
/// is the next click going to do?" (`.clinerules/20-bevy.md` -> *Editing Tools*). Only one
/// of them is ever in hand, so the flags never disagree. The **view in front** owns the line: the
/// section editor's point and line tools and its selection mode read in the same words as the 3D
/// ones, so the strip cannot disagree with the canvas either.
fn tool_readout(
    tool: NodeTool,
    beam_tool: BeamTool,
    section: SectionFront,
    moving: bool,
    t: &Translations,
) -> &'static str {
    if section.active {
        // The radius edit in hand is a gesture of its own: the creation tool is down while it
        // reads the `Radius` field.
        if section.radius {
            return t.status_editing_radius;
        }
        // The modifier gestures name themselves too: the creation tool is down while one is in
        // hand, and the strip must not say `Select` while a rotate or an erase is waiting.
        if let Some(modifier) = section.modifier {
            return modifier_text(modifier, t);
        }
        // The construction toggle's select items step is no modifier, and names itself as well.
        if section.construction {
            return t.status_construction;
        }
        // So does the local-density gesture: its *select items* step and its `Factor` field are
        // one mode, and it names itself.
        if section.density {
            return t.status_local_density;
        }
        return match section.tool {
            Some(SectionTool::Point) => t.status_creating_point,
            Some(SectionTool::Rectangle) => t.status_creating_rectangle,
            Some(SectionTool::Circle) => t.status_creating_circle,
            Some(SectionTool::Arc) => t.status_creating_arc,
            Some(SectionTool::Fillet) => t.status_creating_fillet,
            Some(SectionTool::Mesh) => match section.mesh_method {
                MeshMethod::Refine => t.status_refining_mesh,
                MeshMethod::Node => t.status_adding_mesh_node,
            },
            Some(_) => t.status_creating_line,
            None if moving => t.status_moving,
            None => t.status_select,
        };
    }
    if tool.armed {
        t.status_creating_node
    } else if beam_tool.armed {
        t.status_creating_beam
    } else if moving {
        t.status_moving
    } else {
        t.status_select
    }
}

/// The line the bar shows for a modifier gesture of the section editor in hand: `Moving`,
/// `Rotating`, `Scaling`, `Symmetry`, `Copying`, `Offsetting` or `Deleting`.
fn modifier_text(modifier: SectionModifier, t: &Translations) -> &'static str {
    match modifier {
        SectionModifier::Move => t.status_moving,
        SectionModifier::Rotate => t.status_rotating,
        SectionModifier::Scale => t.status_scaling,
        SectionModifier::Symmetry => t.status_symmetry,
        SectionModifier::Copy => t.status_copying,
        SectionModifier::Offset => t.status_offsetting,
        SectionModifier::Erase => t.status_deleting,
    }
}

/// The 3D read-out of the tool in hand, with no section editor in front - the tests' entry point.
#[cfg(test)]
fn active_tool_text(
    tool: NodeTool,
    beam_tool: BeamTool,
    moving: bool,
    t: &Translations,
) -> &'static str {
    tool_readout(tool, beam_tool, SectionFront::default(), moving, t)
}

/// What the status bar says about the section editor when it is the view in front.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct SectionFront {
    /// Whether the section editor is the view in front.
    pub(crate) active: bool,
    /// The creation tool in its hand, `None` in its selection mode.
    pub(crate) tool: Option<SectionTool>,
    /// Whether a radius edit is in its hand (`section radius circle|line <id>`).
    pub(crate) radius: bool,
    /// The modifier gesture in its hand, `None` while none is (`section move|rotate|scale|
    /// symmetry|copy|erase`).
    pub(crate) modifier: Option<SectionModifier>,
    /// Whether the construction toggle waits for its *select items* step (`section construction
    /// on|off|toggle` armed with nothing picked).
    pub(crate) construction: bool,
    /// Whether the local-density gesture is in hand (`section mesh density`): its *select items*
    /// step or its `Factor` field.
    pub(crate) density: bool,
    /// What the mesh tool does when it is the tool in hand (`refine` a node or add one).
    pub(crate) mesh_method: MeshMethod,
    /// The warning the editor raised - a fillet corner that cannot be made - shown beside the
    /// tool while the editor is the view in front.
    pub(crate) warning: Option<SectionWarning>,
}

/// The read-out of the selection: how many objects are selected, or `None` while none
/// is.
///
/// A read-out, not a control: it shows what the command bus put in `Selection` and
/// nothing else. It disappears with the selection, so an empty bar stays bare. One kind of
/// object is named and counted (`3 nodes`, `2 beams`); a selection that holds both is
/// reported as the **total** number of `multiple items`, because that is what the context
/// menu then acts on.
fn selection_text(nodes: usize, beams: usize, t: &Translations) -> Option<String> {
    match (nodes, beams) {
        (0, 0) => None,
        (1, 0) => Some(format!("1 {}", t.status_selected_node)),
        (count, 0) => Some(format!("{count} {}", t.status_selected_nodes)),
        (0, 1) => Some(format!("1 {}", t.status_selected_beam)),
        (0, count) => Some(format!("{count} {}", t.status_selected_beams)),
        (nodes, beams) => Some(format!("{} {}", nodes + beams, t.status_selected_items)),
    }
}

/// The read-out of the project's display units: `Unit: m | deg | kN`.
///
/// The word in front belongs to the chrome and is translated; the symbols are SI, so
/// they are the same in every language - like the ones the `units` command takes.
fn units_text(units: UnitSettings, t: &Translations) -> String {
    format!(
        "{} {} | {} | {}",
        t.status_units,
        units.length.name(),
        units.angle.name(),
        units.force.name()
    )
}

/// Draws the bar into `ctx` and returns the commands the user asked for by clicking a
/// control, with the rectangle of the strip it took.
///
/// Split from the system so a headless test can draw it: the bar is the bottom strip
/// of the viewport, filled with the chrome frame surface like the application bar at
/// the top, its read-out on the left edge and, running in from the right edge, the
/// display units of the project followed by the icon-only controls.
#[allow(clippy::too_many_arguments)]
fn draw_status_bar(
    ctx: &egui::Context,
    height: f32,
    snap: SnapSettings,
    input: InputMode,
    tool: NodeTool,
    beam_tool: BeamTool,
    section: SectionFront,
    dialog_warning: Option<&'static str>,
    moving: bool,
    nodes: usize,
    beams: usize,
    units: UnitSettings,
    model: &Model,
    t: &Translations,
    colors: GuiColors,
    menu: MenuSettings,
    popup: &mut SnapPopup,
    picker: &mut GroupPicker,
) -> (Vec<String>, egui::Rect) {
    // The bar is a strip of its own, so it is built in a root ui spanning the window;
    // the bottom panel then reserves its height there, exactly like the application
    // bar does at the top.
    let mut root = egui::Ui::new(
        ctx.clone(),
        ROOT_UI_ID.into(),
        egui::UiBuilder::new()
            .layer_id(egui::LayerId::background())
            .max_rect(ctx.viewport_rect()),
    );

    // Filled inside the closure, so the caller queues one command per gesture.
    let mut lines: Vec<String> = Vec::new();
    let response = egui::Panel::bottom(PANEL_ID)
        .exact_size(height)
        .show_separator_line(false)
        // The same frame as the application bar, so the two strips of the shell are
        // drawn on the chrome frame surface.
        .frame(egui::Frame::side_top_panel(&ctx.global_style()).fill(colors.background_frame))
        .show(&mut root, |ui| {
            ui.visuals_mut().override_text_color =
                Some(chrome::foregrounds(colors.background_frame).strong);
            // The controls sit against the right edge, so the state of the session reads
            // from there; the read-out of the tool in hand runs from the left one.
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = ICON_SPACING;
                // The display units are the outermost element: the frame of reference the
                // whole model is measured in reads at the very edge of the window, and the
                // icon-only controls follow it towards the middle.
                if units_section(ui, units, t, colors) {
                    lines.push(UNITS_DIALOG_COMMAND.to_owned());
                }
                for icon in StatusIcon::ALL {
                    match status_icon(ui, icon, icon.is_on(snap), t, colors) {
                        IconAction::None => {}
                        IconAction::Command(line) => lines.push(line.to_owned()),
                        IconAction::Settings(at) => popup.open(at),
                    }
                }
                // A group of its own, left of the snapping icons: the input mode a move's
                // vector fields read. It is always one of its four modes - the session's,
                // kept across gestures and tools - so exactly one icon is lit. The icons
                // are placed in the reverse of their reading order, like the snap icons.
                ui.add_space(ICON_SPACING * 1.5);
                group_divider(ui, colors);
                ui.add_space(ICON_SPACING * 0.5);
                for mode in InputMode::ALL.into_iter().rev() {
                    if input_icon(ui, mode, mode == input, t, colors) {
                        lines.push(input_command(mode));
                    }
                }
                // In the room the controls left, laid out from the left edge.
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    // Read-outs, not selectable text: dragging them must not take the
                    // pointer from the camera.
                    ui.add(
                        egui::Label::new(tool_readout(tool, beam_tool, section, moving, t))
                            .selectable(false),
                    );
                    // The warning on the bar, beside the tool read-out: the name dialog's while
                    // the dialog raised one (it is modal, so it reads over whatever view is in
                    // front), else the section editor's - a fillet corner that cannot be made -
                    // and only while the editor is the view in front.
                    if let Some(warning) = bar_warning(section, dialog_warning, t) {
                        ui.add_space(ICON_SPACING * 1.5);
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(warning)
                                    .color(chrome::warning(colors.background_frame)),
                            )
                            .selectable(false),
                        );
                    }
                    // How many objects are selected, quieter than the tool in hand, and
                    // absent while the selection is empty.
                    if let Some(count) = selection_text(nodes, beams, t) {
                        ui.add_space(ICON_SPACING * 2.0);
                        let idle = chrome::foregrounds(colors.background_frame).idle;
                        ui.add(
                            egui::Label::new(egui::RichText::new(count).color(idle))
                                .selectable(false),
                        );
                    }
                    // The group every member created from now on joins, and the list to pick
                    // another one from: a control, so the bar and the group table are two doors
                    // to the same command.
                    ui.add_space(ICON_SPACING * 2.0);
                    if let Some(at) = current_group_section(ui, model, t, colors) {
                        picker.open(at);
                    }
                });
            });
        });

    // The radius popup belongs to the node-snap icon and is drawn over the viewport, above the
    // bar, so it never resizes the strip; the list of the groups sits above the bar the same way.
    snap_popup(ctx, popup, snap, t, menu, &mut lines);
    group_popup(ctx, picker, model, menu, &mut lines);

    (lines, response.response.rect)
}

/// Draws the display-units section - the three symbols the project is measured in, e.g.
/// `Unit: m | deg | kN` - and returns whether it was clicked.
///
/// A control, not a read-out: it shows the units the command bus applied and a click
/// queues [`UNITS_DIALOG_COMMAND`], so the section and `Settings ▸ Units…` are the same
/// action. The plate it is painted on reads like a tab: the frame surface at rest, the
/// raised one under the pointer.
fn units_section(
    ui: &mut egui::Ui,
    units: UnitSettings,
    t: &Translations,
    colors: GuiColors,
) -> bool {
    let text = units_text(units, t);
    // Measured first, so the plate hugs the text at any menu font size.
    let font = egui::TextStyle::Body.resolve(ui.style());
    let galley = ui.painter().layout_no_wrap(
        text,
        font,
        chrome::foregrounds(colors.background_frame).strong,
    );
    let height = ui.available_height().max(ICON_MIN);
    let size = egui::vec2(
        galley.size().x + SECTION_PADDING * 2.0,
        height.max(galley.size().y),
    );
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());

    // The plate lights up like a tab under the pointer, and its lettering is derived
    // from the surface it ends up on.
    let fill = chrome::tab_fill(false, response.hovered(), colors);
    let color = chrome::foregrounds(fill).strong;
    ui.painter()
        .rect_filled(rect, egui::CornerRadius::same(ICON_ROUNDING), fill);
    let origin = rect.center() - galley.size() * 0.5;
    ui.painter()
        .galley_with_override_text_color(origin, galley, color);
    response.clicked()
}

/// Draws the current-group section - `Current Group: Walls` - and returns where its list should
/// open when it was clicked.
///
/// A control, not a read-out: a click opens the list of the model's groups ([`group_popup`]), and
/// a pick queues `model group current <id>`. The plate reads like the units section - the frame
/// surface at rest - and its lettering is derived from the surface it sits on.
fn current_group_section(
    ui: &mut egui::Ui,
    model: &Model,
    t: &Translations,
    colors: GuiColors,
) -> Option<egui::Pos2> {
    let name = model
        .group(model.current_group())
        .map_or("?", |group| group.name.as_str());
    let text = format!("{}: {name}", t.status_current_group);
    // Measured first, so the plate hugs the text at any menu font size.
    let font = egui::TextStyle::Body.resolve(ui.style());
    let galley = ui.painter().layout_no_wrap(
        text,
        font,
        chrome::foregrounds(colors.background_frame).strong,
    );
    let height = ui.available_height().max(ICON_MIN);
    let size = egui::vec2(
        galley.size().x + SECTION_PADDING * 2.0,
        height.max(galley.size().y),
    );
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());

    let fill = chrome::tab_fill(false, response.hovered(), colors);
    let color = chrome::foregrounds(fill).strong;
    ui.painter()
        .rect_filled(rect, egui::CornerRadius::same(ICON_ROUNDING), fill);
    let origin = rect.center() - galley.size() * 0.5;
    ui.painter()
        .galley_with_override_text_color(origin, galley, color);
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    response.clicked().then(|| rect.left_top())
}

/// Draws one icon-only control and reports what the user asked for with it.
///
/// A control whose mode is on is drawn the way an open tab is - the raised surface -
/// so the state reads at a glance; everything else stays flat on the frame colour.
///
/// The frame margin of the bar already keeps the button off the edges, so it takes the full
/// height the bar leaves for it. `paint` draws the glyph inside the box with the colour derived
/// from the surface it ended up on, and the translated `label` is the hover text: an icon-only
/// control names itself and says nothing more.
fn icon_button(
    ui: &mut egui::Ui,
    on: bool,
    label: &str,
    colors: GuiColors,
    paint: impl FnOnce(&egui::Painter, egui::Rect, egui::Color32),
) -> egui::Response {
    let side = ui.available_height().max(ICON_MIN);
    let (rect, response) = ui.allocate_exact_size(egui::Vec2::splat(side), egui::Sense::click());

    let fill = chrome::tab_fill(on, response.hovered(), colors);
    let on_frame = chrome::foregrounds(colors.background_frame);
    let on_raised = chrome::foregrounds(colors.background_dialog);
    let color = if on {
        on_raised.strong
    } else if response.hovered() {
        on_frame.hovered
    } else {
        on_frame.idle
    };
    ui.painter()
        .rect_filled(rect, egui::CornerRadius::same(ICON_ROUNDING), fill);

    let glyph = rect.shrink(side * (1.0 - GLYPH_FRACTION) * 0.5);
    paint(ui.painter(), glyph, color);
    response.on_hover_text(label)
}

/// Draws one snapping icon-only control and reports what the user asked for with it.
fn status_icon(
    ui: &mut egui::Ui,
    icon: StatusIcon,
    on: bool,
    t: &Translations,
    colors: GuiColors,
) -> IconAction {
    let response = icon_button(ui, on, icon.label(t), colors, |painter, glyph, color| {
        paint_icon(painter, icon, glyph, color);
    });

    // A control with a setting of its own opens it on a **right click**, at the pointer, so
    // the popup appears where the user aimed.
    if icon.has_settings()
        && response.secondary_clicked()
        && let Some(at) = response.interact_pointer_pos()
    {
        return IconAction::Settings(at);
    }
    if response.clicked() {
        return IconAction::Command(icon.command());
    }
    IconAction::None
}

/// Draws the thin vertical divider that sets the input-mode group apart from the snapping
/// icons, in the derived idle foreground of the frame surface.
fn group_divider(ui: &mut egui::Ui, colors: GuiColors) {
    let side = ui.available_height().max(ICON_MIN);
    let (rect, _) = ui.allocate_exact_size(egui::vec2(1.0, side * 0.55), egui::Sense::hover());
    let centre = rect.center();
    let half = rect.height() * 0.5;
    let color = chrome::foregrounds(colors.background_frame).idle;
    ui.painter().line_segment(
        [
            centre - egui::vec2(0.0, half),
            centre + egui::vec2(0.0, half),
        ],
        egui::Stroke::new(1.0, color),
    );
}

/// Draws one input-mode icon of the status bar and reports whether it was clicked.
///
/// The active mode takes the raised surface - the same look as a snapping mode that is on - and
/// the others stay flat; a click queues `input <mode>`, the very line the `input` command takes.
fn input_icon(
    ui: &mut egui::Ui,
    mode: InputMode,
    active: bool,
    t: &Translations,
    colors: GuiColors,
) -> bool {
    icon_button(
        ui,
        active,
        input_mode_label(mode, t),
        colors,
        |painter, glyph, color| paint_input_glyph(painter, mode, glyph, color),
    )
    .clicked()
}

/// Suffix of the radius field: the value is in points, like every other screen-space number.
const RADIUS_SUFFIX: &str = " pt";

/// Draws the node-snap radius popup, and queues the line its field asks for when the gesture
/// ends.
///
/// A widget-owned transient: the field edits [`SnapPopup::radius`] and the release queues one
/// `snap node radius <points>` line, so the popup and a typed command are the same action.
/// `Esc`, or a click outside it, puts it away without queueing anything.
fn snap_popup(
    ctx: &egui::Context,
    popup: &mut SnapPopup,
    snap: SnapSettings,
    t: &Translations,
    menu: MenuSettings,
    lines: &mut Vec<String>,
) {
    if popup.at.is_none() {
        popup.rect = egui::Rect::NOTHING;
        return;
    }
    // The contextual style is swapped in for the duration of the popup and restored after, so
    // no other egui surface sees it - the same mechanism as the gizmo's menu.
    let previous = ctx.global_style();
    let theme = ctx.theme();
    ctx.set_style_of(theme, context_menu_style(&previous, menu));

    let mut released = None;
    let area = egui::Area::new(POPUP_ID.into())
        .order(egui::Order::Foreground)
        .fixed_pos(popup.at.unwrap_or_default())
        .show(ctx, |ui| {
            egui::Frame::popup(&ctx.global_style()).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(t.label_snap_radius);
                    let mut radius = popup.radius.unwrap_or(snap.node_radius());
                    let response = ui.add(
                        egui::DragValue::new(&mut radius)
                            .speed(0.1)
                            .range(SNAP_RADIUS_MIN..=SNAP_RADIUS_MAX)
                            .max_decimals(1)
                            .suffix(RADIUS_SUFFIX),
                    );
                    if response.dragged() || response.has_focus() {
                        // The value in flight stays in the popup, so the field does not snap
                        // back to the applied one under the pointer.
                        popup.radius = Some(radius);
                    } else if response.drag_stopped() || response.lost_focus() {
                        popup.radius = None;
                        released = Some(radius);
                    }
                });
            });
        });
    ctx.set_style_of(theme, previous);

    popup.rect = area.response.rect;
    if let Some(radius) = released {
        lines.push(snap_node_radius_command(radius));
    }

    // `Esc`, or a click that missed the popup, puts it away - the same rule as every other
    // popup of the shell. The click that opened it is not one of them.
    let outside = ctx
        .input(|i| i.pointer.interact_pos().or(i.pointer.hover_pos()))
        .is_some_and(|pos| !popup.rect.contains(pos));
    let dismissed = ctx.input(|i| i.key_pressed(egui::Key::Escape))
        || (outside && ctx.input(|i| i.pointer.any_click()) && !popup.fresh);
    popup.fresh = false;
    if dismissed {
        popup.close();
    }
}

/// Draws the list of the model's groups that the `Current Group` section opens, and queues the line
/// a pick asks for.
///
/// A widget-owned transient: a pick queues one `model group current <id>` line and closes the
/// list, so the list, the group table and a typed command are one action. `Esc`, or a click
/// outside it, puts it away without queueing anything. The contextual-menu style is swapped in for
/// the pass - the same mechanism as the radius popup - so the user's menu colours apply.
fn group_popup(
    ctx: &egui::Context,
    picker: &mut GroupPicker,
    model: &Model,
    menu: MenuSettings,
    lines: &mut Vec<String>,
) {
    if picker.at.is_none() {
        picker.rect = egui::Rect::NOTHING;
        return;
    }
    let previous = ctx.global_style();
    let theme = ctx.theme();
    ctx.set_style_of(theme, context_menu_style(&previous, menu));

    let current = model.current_group();
    let mut picked = None;
    let area = egui::Area::new(PICKER_ID.into())
        .order(egui::Order::Foreground)
        .fixed_pos(picker.at.unwrap_or_default())
        .show(ctx, |ui| {
            egui::Frame::popup(&ctx.global_style()).show(ui, |ui| {
                ui.set_min_width(GROUP_PICKER_WIDTH);
                // One entry per group, in id order, each with the colour it paints its members
                // with; the group that already is current is the chosen one. A long list scrolls
                // instead of growing past the top of the window.
                egui::ScrollArea::vertical()
                    .max_height(GROUP_PICKER_MAX_HEIGHT)
                    .show(ui, |ui| {
                        for group in model.groups() {
                            ui.horizontal(|ui| {
                                let (swatch, _) = ui.allocate_exact_size(
                                    egui::vec2(SWATCH_SIZE, SWATCH_SIZE),
                                    egui::Sense::hover(),
                                );
                                ui.painter()
                                    .rect_filled(swatch, 2.0, colour_of(group.color));
                                if ui
                                    .selectable_label(group.id == current, &group.name)
                                    .clicked()
                                {
                                    picked = Some(group.id);
                                }
                            });
                        }
                    });
            });
        });
    ctx.set_style_of(theme, previous);

    picker.rect = area.response.rect;
    if let Some(group) = picked {
        lines.push(group_current_command(group));
        picker.close();
        return;
    }

    // `Esc`, or a click that missed the list, puts it away - the same rule as every other popup
    // of the shell. The click that opened it is not one of them.
    let outside = ctx
        .input(|i| i.pointer.interact_pos().or(i.pointer.hover_pos()))
        .is_some_and(|pos| !picker.rect.contains(pos));
    let dismissed = ctx.input(|i| i.key_pressed(egui::Key::Escape))
        || (outside && ctx.input(|i| i.pointer.any_click()) && !picker.fresh);
    picker.fresh = false;
    if dismissed {
        picker.close();
    }
}

/// Paints the glyph of `icon` inside `glyph`, in `color`.
///
/// Every coordinate is a fraction of the box, so one implementation serves any bar
/// height the menu font size produces.
fn paint_icon(painter: &egui::Painter, icon: StatusIcon, glyph: egui::Rect, color: egui::Color32) {
    let point = |x: f32, y: f32| glyph.lerp_inside(egui::vec2(x, y));
    let stroke = egui::Stroke::new(GLYPH_STROKE, color);
    let dot = glyph.width() * 0.06;
    match icon {
        StatusIcon::GridSnap => {
            // A snapped node: a lattice of three by three grid points with the one the
            // tools land on ringed and filled.
            for x in [0.16_f32, 0.50, 0.84] {
                for y in [0.16_f32, 0.50, 0.84] {
                    painter.circle_filled(point(x, y), dot, color);
                }
            }
            painter.circle_stroke(point(0.50, 0.50), dot * 2.6, stroke);
            painter.circle_filled(point(0.50, 0.50), dot * 1.5, color);
        }
        StatusIcon::NodeSnap => {
            // A member ending on a node: a vector with its head on a ringed marker, which is
            // the pair the mode holds together.
            painter.line_segment([point(0.16, 0.84), point(0.62, 0.38)], stroke);
            painter.line_segment([point(0.62, 0.38), point(0.44, 0.40)], stroke);
            painter.line_segment([point(0.62, 0.38), point(0.60, 0.56)], stroke);
            painter.circle_stroke(point(0.68, 0.32), dot * 2.4, stroke);
            painter.circle_filled(point(0.68, 0.32), dot * 1.2, color);
        }
        StatusIcon::MiddleSnap => {
            // A member with the mark the mode captures: a small outlined triangle halfway along
            // the line, which is what the 3D view draws on the middle it snapped to.
            painter.line_segment([point(0.10, 0.90), point(0.90, 0.24)], stroke);
            painter.add(egui::Shape::closed_line(
                vec![point(0.50, 0.38), point(0.34, 0.70), point(0.66, 0.70)],
                stroke,
            ));
        }
        StatusIcon::BeamSnap => {
            // A member with the mark the mode captures: an outlined hourglass - two triangles
            // meeting at the point of the line the crosshair slides along, which is what the 3D view
            // draws there.
            painter.line_segment([point(0.10, 0.88), point(0.90, 0.16)], stroke);
            for side in [-1.0_f32, 1.0] {
                let y = 0.50 + side * 0.22;
                painter.add(egui::Shape::closed_line(
                    vec![point(0.32, y), point(0.68, y), point(0.50, 0.50)],
                    stroke,
                ));
            }
        }
        StatusIcon::TangentSnap => {
            // A circle with the line that touches it at 45 degrees: the mark the section editor
            // paints on the tangent point the line tool captured - one drawing, two sizes, so the
            // icon and the canvas mark share it.
            super::snap_glyph::paint_tangent_glyph(
                painter,
                point(0.44, 0.56),
                glyph.width() * 0.30,
                stroke,
            );
        }
        StatusIcon::Ortho => {
            // The perpendicular-lines symbol: a line standing on another one, which is what the
            // lock does to the member being drawn - one of its three coordinates stays put.
            painter.line_segment([point(0.12, 0.84), point(0.88, 0.84)], stroke);
            painter.line_segment([point(0.50, 0.84), point(0.50, 0.12)], stroke);
        }
    }
}

/// Paints the glyph of an input mode inside `glyph`, in `color`.
///
/// Like [`paint_icon`], every coordinate is a fraction of the box so one drawing serves any bar
/// height, and the glyphs are painted with egui primitives: crisp at any DPI, following the
/// colour of the surface they sit on, no asset loading.
fn paint_input_glyph(
    painter: &egui::Painter,
    mode: InputMode,
    glyph: egui::Rect,
    color: egui::Color32,
) {
    let point = |x: f32, y: f32| glyph.lerp_inside(egui::vec2(x, y));
    let stroke = egui::Stroke::new(GLYPH_STROKE, color);
    let dot = glyph.width() * 0.06;
    match mode {
        InputMode::Auto => {
            // The mode that follows the aim: a circular arrow around a dot.
            let centre = point(0.50, 0.50);
            let radius = glyph.width() * 0.30;
            let steps: usize = 16;
            let arc: Vec<egui::Pos2> = (0..=steps)
                .map(|step| {
                    let t = step as f32 / steps as f32;
                    let angle = -0.9 + t * 4.4;
                    centre + egui::vec2(angle.cos(), angle.sin()) * radius
                })
                .collect();
            if let (Some(&end), Some(&previous)) = (arc.last(), arc.get(steps - 1)) {
                let direction = egui::vec2(end.x - previous.x, end.y - previous.y).normalized();
                let normal = egui::vec2(-direction.y, direction.x);
                let back = end - direction * (radius * 0.70);
                painter.line_segment([end, back + normal * (radius * 0.45)], stroke);
                painter.line_segment([end, back - normal * (radius * 0.45)], stroke);
            }
            painter.add(egui::Shape::line(arc, stroke));
            painter.circle_filled(centre, dot * 1.5, color);
        }
        InputMode::Polar => {
            // Radius and angle from the origin: a ray ending in a dot, and the arc that sweeps
            // to it from the horizontal.
            let origin = point(0.18, 0.82);
            let tip = point(0.82, 0.24);
            painter.line_segment([origin, tip], stroke);
            painter.circle_filled(origin, dot * 1.4, color);
            painter.circle_filled(tip, dot * 1.6, color);
            let angle = -0.75_f32;
            let radius = glyph.width() * 0.32;
            let steps = 8;
            let arc: Vec<egui::Pos2> = (0..=steps)
                .map(|step| {
                    let t = step as f32 / steps as f32;
                    origin + egui::vec2((angle * t).cos(), (angle * t).sin()) * radius
                })
                .collect();
            painter.add(egui::Shape::line(arc, stroke));
        }
        InputMode::Relative => {
            // A displacement from one point to another: an arrow from the start dot to the end
            // dot, with the two axis legs that decompose it.
            let start = point(0.20, 0.80);
            let end = point(0.80, 0.22);
            let corner = point(0.80, 0.80);
            let thin = egui::Stroke::new(GLYPH_STROKE * 0.65, color);
            painter.line_segment([start, corner], thin);
            painter.line_segment([corner, end], thin);
            painter.line_segment([start, end], stroke);
            let direction = egui::vec2(end.x - start.x, end.y - start.y).normalized();
            let normal = egui::vec2(-direction.y, direction.x);
            let arrow = glyph.width() * 0.22;
            painter.line_segment(
                [end, end - direction * arrow + normal * (arrow * 0.55)],
                stroke,
            );
            painter.line_segment(
                [end, end - direction * arrow - normal * (arrow * 0.55)],
                stroke,
            );
            painter.circle_filled(start, dot * 1.5, color);
        }
        InputMode::Absolute => {
            // The absolute position of a point: the axis corner it is measured from and the
            // ringed point it names.
            let corner = point(0.18, 0.82);
            painter.line_segment([corner, point(0.86, 0.82)], stroke);
            painter.line_segment([corner, point(0.18, 0.14)], stroke);
            let at = point(0.64, 0.38);
            painter.circle_stroke(at, dot * 2.6, stroke);
            painter.circle_filled(at, dot * 1.3, color);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::settings::{AngleUnit, ForceUnit, LengthUnit};
    use crate::model::{Group, GroupId, ModelEdit};

    /// The viewport a headless pass draws the bar into.
    const SCREEN: egui::Rect = egui::Rect {
        min: egui::Pos2 { x: 0.0, y: 0.0 },
        max: egui::Pos2 { x: 800.0, y: 600.0 },
    };

    /// One headless pass of the bar: the commands it reported, the strip it took and the
    /// shapes it painted.
    fn pass(
        ctx: &egui::Context,
        events: Vec<egui::Event>,
        snap: SnapSettings,
    ) -> (Vec<String>, egui::Rect, Vec<egui::Shape>) {
        pass_with(ctx, events, snap, NodeTool::default())
    }

    /// One headless pass of the bar with a given tool in hand.
    fn pass_with(
        ctx: &egui::Context,
        events: Vec<egui::Event>,
        snap: SnapSettings,
        tool: NodeTool,
    ) -> (Vec<String>, egui::Rect, Vec<egui::Shape>) {
        pass_selected(ctx, events, snap, tool, 0)
    }

    /// One headless pass of the bar with a given tool in hand and `selected` objects.
    fn pass_selected(
        ctx: &egui::Context,
        events: Vec<egui::Event>,
        snap: SnapSettings,
        tool: NodeTool,
        selected: usize,
    ) -> (Vec<String>, egui::Rect, Vec<egui::Shape>) {
        pass_units(ctx, events, snap, tool, selected, UnitSettings::default())
    }

    /// One headless pass of the bar with the given tool, selection and display units.
    fn pass_units(
        ctx: &egui::Context,
        events: Vec<egui::Event>,
        snap: SnapSettings,
        tool: NodeTool,
        selected: usize,
        units: UnitSettings,
    ) -> (Vec<String>, egui::Rect, Vec<egui::Shape>) {
        pass_popup(
            ctx,
            events,
            snap,
            tool,
            selected,
            units,
            &mut SnapPopup::default(),
        )
    }

    /// One headless pass of the bar whose radius popup outlives the pass, so a test can drive
    /// it across clicks.
    fn pass_popup(
        ctx: &egui::Context,
        events: Vec<egui::Event>,
        snap: SnapSettings,
        tool: NodeTool,
        selected: usize,
        units: UnitSettings,
        popup: &mut SnapPopup,
    ) -> (Vec<String>, egui::Rect, Vec<egui::Shape>) {
        pass_group(
            ctx,
            events,
            snap,
            tool,
            selected,
            units,
            &Model::default(),
            popup,
            &mut GroupPicker::default(),
        )
    }

    /// One headless pass of the bar whose radius popup and group list outlive the pass.
    #[allow(clippy::too_many_arguments)]
    fn pass_group(
        ctx: &egui::Context,
        events: Vec<egui::Event>,
        snap: SnapSettings,
        tool: NodeTool,
        selected: usize,
        units: UnitSettings,
        model: &Model,
        popup: &mut SnapPopup,
        picker: &mut GroupPicker,
    ) -> (Vec<String>, egui::Rect, Vec<egui::Shape>) {
        pass_input(
            ctx,
            events,
            InputMode::default(),
            snap,
            tool,
            selected,
            units,
            model,
            popup,
            picker,
        )
    }

    /// One headless pass of the bar in an explicit input mode, with the radius popup and the
    /// group list outliving the pass.
    #[allow(clippy::too_many_arguments)]
    fn pass_input(
        ctx: &egui::Context,
        events: Vec<egui::Event>,
        mode: InputMode,
        snap: SnapSettings,
        tool: NodeTool,
        selected: usize,
        units: UnitSettings,
        model: &Model,
        popup: &mut SnapPopup,
        picker: &mut GroupPicker,
    ) -> (Vec<String>, egui::Rect, Vec<egui::Shape>) {
        let input = egui::RawInput {
            screen_rect: Some(SCREEN),
            events,
            ..Default::default()
        };
        let colors = GuiColors::default();
        let t = Language::English.translations();
        let height = status_height(FontSettings::default());
        let mut hit = Vec::new();
        let mut strip = egui::Rect::NOTHING;
        let mut output = ctx.run_ui(input, |ui| {
            let (lines, rect) = draw_status_bar(
                ui.ctx(),
                height,
                snap,
                mode,
                tool,
                BeamTool::default(),
                SectionFront::default(),
                None,
                false,
                selected,
                0,
                units,
                model,
                t,
                colors,
                MenuSettings::default(),
                popup,
                picker,
            );
            hit = lines;
            strip = rect;
        });
        // The delta belongs to a renderer this test does not have.
        output.textures_delta.clear();
        let shapes = output
            .shapes
            .into_iter()
            .map(|clipped| clipped.shape)
            .collect();
        (hit, strip, shapes)
    }

    /// One headless pass of the bar with the section editor in front - its tool in hand and the
    /// warning it raised - and the warning the name dialog may have raised.
    fn pass_section(
        ctx: &egui::Context,
        front: SectionFront,
        dialog_warning: Option<&'static str>,
    ) -> Vec<egui::Shape> {
        let input = egui::RawInput {
            screen_rect: Some(SCREEN),
            ..Default::default()
        };
        let t = Language::English.translations();
        let height = status_height(FontSettings::default());
        let mut output = ctx.run_ui(input, |ui| {
            let _ = draw_status_bar(
                ui.ctx(),
                height,
                SnapSettings::default(),
                InputMode::default(),
                NodeTool::default(),
                BeamTool::default(),
                front,
                dialog_warning,
                false,
                0,
                0,
                UnitSettings::default(),
                &Model::default(),
                t,
                GuiColors::default(),
                MenuSettings::default(),
                &mut SnapPopup::default(),
                &mut GroupPicker::default(),
            );
        });
        // The delta belongs to a renderer this test does not have.
        output.textures_delta.clear();
        output
            .shapes
            .into_iter()
            .map(|clipped| clipped.shape)
            .collect()
    }

    #[test]
    fn the_section_warning_is_printed_beside_the_tool_in_front() {
        let ctx = egui::Context::default();
        let t = Language::English.translations();
        let front = |active| SectionFront {
            active,
            tool: Some(SectionTool::Fillet),
            warning: Some(SectionWarning::NoIntersection),
            ..SectionFront::default()
        };
        // The warning sits beside `Creating Fillet` while the editor is the view in front, to the
        // right of the tool it belongs to.
        let shown = captions(&pass_section(&ctx, front(true), None));
        let tool = shown
            .iter()
            .find(|(text, _)| text == "Creating Fillet")
            .map(|(_, at)| *at)
            .unwrap_or_else(|| panic!("the fillet tool is not named: {shown:?}"));
        let warning = shown
            .iter()
            .find(|(text, _)| text == t.section_warning_no_intersection)
            .map(|(_, at)| *at)
            .unwrap_or_else(|| panic!("the warning is not printed: {shown:?}"));
        assert!(warning.x > tool.x, "the warning sits after the tool");

        // Behind the 3D view neither the editor's tool nor its warning is shown.
        let hidden = captions(&pass_section(&ctx, front(false), None));
        assert!(
            !hidden
                .iter()
                .any(|(text, _)| text == t.section_warning_no_intersection),
            "{hidden:?}"
        );
        assert!(!hidden.iter().any(|(text, _)| text == "Creating Fillet"));
    }

    #[test]
    fn the_name_dialog_warning_is_printed_on_the_bar() {
        let ctx = egui::Context::default();
        let t = Language::English.translations();
        let has = |shapes: &[egui::Shape], text: &str| {
            captions(shapes).iter().any(|(shown, _)| shown == text)
        };
        // The name dialog is modal: its warning is shown even with no section editor in front ...
        let shown = pass_section(
            &ctx,
            SectionFront::default(),
            Some(t.section_warning_no_name),
        );
        assert!(
            has(&shown, t.section_warning_no_name),
            "{:?}",
            captions(&shown)
        );
        // ... and not while the dialog raised none.
        let hidden = pass_section(&ctx, SectionFront::default(), None);
        assert!(!has(&hidden, t.section_warning_no_name));

        // The dialog is on top of everything, so its warning wins over the editor's while both
        // are raised.
        let front = SectionFront {
            active: true,
            tool: Some(SectionTool::Fillet),
            warning: Some(SectionWarning::NoIntersection),
            ..SectionFront::default()
        };
        let both = pass_section(&ctx, front, Some(t.section_warning_no_quote));
        assert!(
            has(&both, t.section_warning_no_quote),
            "{:?}",
            captions(&both)
        );
        assert!(!has(&both, t.section_warning_no_intersection));
    }

    /// The text the bar painted, with the position each line starts at.
    fn captions(shapes: &[egui::Shape]) -> Vec<(String, egui::Pos2)> {
        shapes
            .iter()
            .filter_map(|shape| match shape {
                egui::Shape::Text(text) => Some((text.galley.text().to_owned(), text.pos)),
                _ => None,
            })
            .collect()
    }

    /// The rectangle the bar painted `text` in.
    fn text_rect(shapes: &[egui::Shape], text: &str) -> Option<egui::Rect> {
        shapes.iter().find_map(|shape| match shape {
            egui::Shape::Text(written) if written.galley.text() == text => Some(
                egui::Rect::from_min_size(written.pos, written.galley.size()),
            ),
            _ => None,
        })
    }

    /// Every rectangle the bar painted with the raised surface - one per lit control.
    ///
    /// The input-mode group is always one mode, so the bar always holds at least one lit
    /// control; each snapping mode that is on adds its own icon. The snapping icons are painted
    /// before the input-mode group, so the first raised rect is a lit snapping icon while one is
    /// on, and the input mode in session otherwise.
    fn lit_controls(shapes: &[egui::Shape]) -> Vec<egui::Rect> {
        shapes
            .iter()
            .filter_map(|shape| match shape {
                egui::Shape::Rect(rect) if rect.fill == GuiColors::default().background_dialog => {
                    Some(rect.rect)
                }
                _ => None,
            })
            .collect()
    }

    /// The rectangle of the first control the bar painted with the raised surface - the lit
    /// snapping icon while one is on, else the input mode in session.
    fn lit_control(shapes: &[egui::Shape]) -> Option<egui::Rect> {
        lit_controls(shapes).into_iter().next()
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
    fn the_bar_is_the_bottom_strip_on_the_frame_surface() {
        let ctx = egui::Context::default();
        let (clicked, strip, shapes) = pass(&ctx, Vec::new(), SnapSettings::default());

        // The strip is the bottom of the window and as tall as the application bar,
        // so the two shell strips match.
        let height = status_height(FontSettings::default());
        assert!(
            (strip.height() - height).abs() < 0.5,
            "the bar is {} tall, expected {height}",
            strip.height()
        );
        assert!((strip.max.y - SCREEN.max.y).abs() < 0.5, "{strip:?}");
        assert!((strip.min.x - SCREEN.min.x).abs() < 0.5, "{strip:?}");
        assert!((strip.max.x - SCREEN.max.x).abs() < 0.5, "{strip:?}");

        // ... and it is painted on the chrome frame surface, like the app bar.
        let frame = GuiColors::default().background_frame;
        assert!(
            shapes.iter().any(|shape| match shape {
                egui::Shape::Rect(rect) => rect.fill == frame,
                _ => false,
            }),
            "the bar is not drawn on the frame surface"
        );
        // Nothing was clicked, so no command is due.
        assert!(clicked.is_empty());
    }

    #[test]
    fn a_lit_control_takes_the_raised_surface() {
        let ctx = egui::Context::default();
        // With the snapping modes off the only raised control is the input mode in session
        // (`Auto`, the default) ...
        let (_, _, off) = pass(&ctx, Vec::new(), SnapSettings::default());
        assert_eq!(
            lit_controls(&off).len(),
            1,
            "the session's input mode is the one lit control"
        );
        // ... and a snapping mode that is on adds its own icon, painted with the same open-tab
        // look: one more raised control, never a flat one.
        let (_, _, on) = pass(
            &ctx,
            Vec::new(),
            SnapSettings {
                grid: true,
                ..SnapSettings::default()
            },
        );
        assert_eq!(lit_controls(&on).len(), 2);
    }

    #[test]
    fn clicking_the_grid_snap_icon_queues_its_command() {
        let ctx = egui::Context::default();
        // The mode is on, so its button is the only dialog-coloured rect: that is the
        // control a user aims at.
        let on = SnapSettings {
            grid: true,
            ..SnapSettings::default()
        };
        let (_, _, shapes) = pass(&ctx, Vec::new(), on);
        let target = lit_control(&shapes).expect("the bar drew no lit control");
        // The control sits on the right half of the bar.
        assert!(
            target.min.x > SCREEN.center().x,
            "{target:?} is not on the right"
        );
        let pos = target.center();

        // egui hit-tests against the previous pass, so the pointer needs a warm-up
        // before the press can land.
        assert!(pass(&ctx, Vec::new(), on).0.is_empty());
        pass(&ctx, vec![egui::Event::PointerMoved(pos)], on);
        pass(&ctx, vec![button(pos, true)], on);
        let (hit, _, _) = pass(&ctx, vec![button(pos, false)], on);
        // A click is a command line, never a behaviour of its own.
        assert_eq!(
            hit,
            [StatusIcon::GridSnap.command().to_owned()],
            "the click on the first icon was not reported"
        );
        assert_eq!(hit, ["snap grid toggle".to_owned()]);
    }

    #[test]
    fn clicking_the_ortho_icon_queues_its_command() {
        let ctx = egui::Context::default();
        // The lock is on, so its button is the only dialog-coloured rect: that is the control a user
        // aims at, and it is the third one from the right edge.
        let on = SnapSettings {
            ortho: true,
            ..SnapSettings::default()
        };
        let (_, _, shapes) = pass(&ctx, Vec::new(), on);
        let target = lit_control(&shapes).expect("the bar drew no lit control");
        let pos = target.center();

        // egui hit-tests against the previous pass, so the pointer needs a warm-up first.
        assert!(pass(&ctx, Vec::new(), on).0.is_empty());
        pass(&ctx, vec![egui::Event::PointerMoved(pos)], on);
        pass(&ctx, vec![button(pos, true)], on);
        let (hit, _, _) = pass(&ctx, vec![button(pos, false)], on);
        assert_eq!(
            hit,
            [StatusIcon::Ortho.command().to_owned()],
            "the click on the ortho icon was not reported"
        );
        assert_eq!(hit, ["snap ortho toggle".to_owned()]);
    }

    #[test]
    fn clicking_the_tangent_snap_icon_queues_its_command() {
        let ctx = egui::Context::default();
        // The mode is on, so its button is the only dialog-coloured rect: that is the control a
        // user aims at, and it sits between the beam-snap icon and the ortho one.
        let on = SnapSettings {
            tangent: true,
            ..SnapSettings::default()
        };
        let (_, _, shapes) = pass(&ctx, Vec::new(), on);
        let target = lit_control(&shapes).expect("the bar drew no lit control");
        let pos = target.center();

        // egui hit-tests against the previous pass, so the pointer needs a warm-up first.
        assert!(pass(&ctx, Vec::new(), on).0.is_empty());
        pass(&ctx, vec![egui::Event::PointerMoved(pos)], on);
        pass(&ctx, vec![button(pos, true)], on);
        let (hit, _, _) = pass(&ctx, vec![button(pos, false)], on);
        assert_eq!(
            hit,
            [StatusIcon::TangentSnap.command().to_owned()],
            "the click on the tangent-snap icon was not reported"
        );
        assert_eq!(hit, ["snap tangent toggle".to_owned()]);
    }

    #[test]
    fn clicking_the_middle_snap_icon_queues_its_command() {
        let ctx = egui::Context::default();
        // The mode is on, so its button is the only dialog-coloured rect: that is the control a
        // user aims at, and it sits immediately inward of the node-snap icon.
        let on = SnapSettings {
            middle: true,
            ..SnapSettings::default()
        };
        let (_, _, shapes) = pass(&ctx, Vec::new(), on);
        let target = lit_control(&shapes).expect("the bar drew no lit control");
        let pos = target.center();

        // It sits immediately right of the node-snap icon - inward, because the icons are placed
        // from the right edge: the two capture magnets of the editing tools are neighbours.
        let (_, _, node_shapes) = pass(
            &ctx,
            Vec::new(),
            SnapSettings {
                node: true,
                ..SnapSettings::default()
            },
        );
        let node = lit_control(&node_shapes).expect("the node icon is lit");
        assert!(
            target.min.x >= node.max.x,
            "the middle icon is not right of the node icon: {target:?} vs {node:?}"
        );

        // egui hit-tests against the previous pass, so the pointer needs a warm-up first.
        assert!(pass(&ctx, Vec::new(), on).0.is_empty());
        pass(&ctx, vec![egui::Event::PointerMoved(pos)], on);
        pass(&ctx, vec![button(pos, true)], on);
        let (hit, _, _) = pass(&ctx, vec![button(pos, false)], on);
        assert_eq!(
            hit,
            [StatusIcon::MiddleSnap.command().to_owned()],
            "the click on the middle-snap icon was not reported"
        );
        assert_eq!(hit, ["snap middle toggle".to_owned()]);
    }

    #[test]
    fn clicking_the_beam_snap_icon_queues_its_command() {
        let ctx = egui::Context::default();
        // The mode is on, so its button is the only dialog-coloured rect: that is the control a
        // user aims at, and it sits immediately outward of the middle-snap icon.
        let on = SnapSettings {
            beam: true,
            ..SnapSettings::default()
        };
        let (_, _, shapes) = pass(&ctx, Vec::new(), on);
        let target = lit_control(&shapes).expect("the bar drew no lit control");
        let pos = target.center();

        let (_, _, middle_shapes) = pass(
            &ctx,
            Vec::new(),
            SnapSettings {
                middle: true,
                ..SnapSettings::default()
            },
        );
        let middle = lit_control(&middle_shapes).expect("the middle icon is lit");
        assert!(
            target.min.x >= middle.max.x,
            "the beam icon is not right of the middle icon: {target:?} vs {middle:?}"
        );

        // egui hit-tests against the previous pass, so the pointer needs a warm-up first.
        assert!(pass(&ctx, Vec::new(), on).0.is_empty());
        pass(&ctx, vec![egui::Event::PointerMoved(pos)], on);
        pass(&ctx, vec![button(pos, true)], on);
        let (hit, _, _) = pass(&ctx, vec![button(pos, false)], on);
        assert_eq!(
            hit,
            [StatusIcon::BeamSnap.command().to_owned()],
            "the click on the beam-snap icon was not reported"
        );
        assert_eq!(hit, ["snap beam toggle".to_owned()]);
    }

    /// A secondary-button event at `pos`.
    fn right_button(pos: egui::Pos2, pressed: bool) -> egui::Event {
        egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Secondary,
            pressed,
            modifiers: egui::Modifiers::default(),
        }
    }

    #[test]
    fn a_right_click_on_the_node_snap_icon_opens_its_radius_popup() {
        let ctx = egui::Context::default();
        let t = Language::English.translations();
        // The node mode is lit, so its button is the only raised control on the bar.
        let on = SnapSettings {
            node: true,
            ..SnapSettings::default()
        };
        let mut popup = SnapPopup::default();
        let run = |events: Vec<egui::Event>, popup: &mut SnapPopup| {
            pass_popup(
                &ctx,
                events,
                on,
                NodeTool::default(),
                0,
                UnitSettings::default(),
                popup,
            )
        };

        let (_, _, shapes) = run(Vec::new(), &mut popup);
        let icon = lit_control(&shapes).expect("the bar drew no lit control");
        let pos = icon.center();

        // A left click is the mode toggle, and it opens nothing.
        run(Vec::new(), &mut popup);
        run(vec![egui::Event::PointerMoved(pos)], &mut popup);
        run(vec![button(pos, true)], &mut popup);
        let (lines, _, _) = run(vec![button(pos, false)], &mut popup);
        assert_eq!(lines, [StatusIcon::NodeSnap.command().to_owned()]);
        assert!(!popup.is_open(), "a left click opened the radius popup");

        // A right click opens it instead: it holds its one field where the pointer is, and
        // queues nothing of its own. egui only reports an area's rect - and paints it - from
        // its second pass on, so the checks run after the next one.
        run(vec![right_button(pos, true)], &mut popup);
        let (lines, _, _) = run(vec![right_button(pos, false)], &mut popup);
        assert!(popup.is_open(), "the right click did not open the popup");
        assert!(lines.is_empty(), "the right click queued {lines:?}");
        let (_, _, shapes) = run(Vec::new(), &mut popup);
        // It hangs from the pointer on its left edge, and egui keeps it inside the window - the
        // icon sits on the bottom edge, so the popup is pushed up over the bar.
        assert!(
            (popup.rect.left() - pos.x).abs() <= 1.0,
            "the popup does not hang from the pointer: {:?} vs {pos:?}",
            popup.rect
        );
        assert!(
            SCREEN.contains_rect(popup.rect),
            "the popup left the window: {:?}",
            popup.rect
        );
        let written = captions(&shapes);
        assert!(
            written.iter().any(|(text, _)| text == t.label_snap_radius),
            "the popup did not draw its field: {written:?}"
        );

        // `Esc` puts it away, and queues nothing.
        let (lines, _, _) = run(
            vec![egui::Event::Key {
                key: egui::Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::default(),
            }],
            &mut popup,
        );
        assert!(!popup.is_open(), "Esc did not close the popup");
        assert!(lines.is_empty(), "closing the popup queued {lines:?}");
        assert!(
            !popup.contains(pos),
            "a closed popup still holds the pointer"
        );
    }

    #[test]
    fn the_current_group_is_named_on_the_left_edge_and_its_list_picks_another() {
        let ctx = egui::Context::default();
        let t = Language::English.translations();
        let mut model = Model::default();
        model
            .apply(&ModelEdit::AddGroup(Group::new(
                GroupId::new(2),
                "Walls".to_owned(),
                [0x10, 0x20, 0x30, 255],
            )))
            .expect("the id is free");
        let mut popup = SnapPopup::default();
        let mut picker = GroupPicker::default();

        // The bar names the group every member created from now on joins.
        let (_, _, shapes) = pass_group(
            &ctx,
            Vec::new(),
            SnapSettings::default(),
            NodeTool::default(),
            0,
            UnitSettings::default(),
            &model,
            &mut popup,
            &mut picker,
        );
        let caption = format!("{}: Default", t.status_current_group);
        let section =
            text_rect(&shapes, &caption).expect("the bar does not name the current group");
        let pos = section.center();

        // A left click opens the list of the groups, and queues nothing of its own.
        pass_group(
            &ctx,
            vec![egui::Event::PointerMoved(pos)],
            SnapSettings::default(),
            NodeTool::default(),
            0,
            UnitSettings::default(),
            &model,
            &mut popup,
            &mut picker,
        );
        pass_group(
            &ctx,
            vec![button(pos, true)],
            SnapSettings::default(),
            NodeTool::default(),
            0,
            UnitSettings::default(),
            &model,
            &mut popup,
            &mut picker,
        );
        let (lines, _, _) = pass_group(
            &ctx,
            vec![button(pos, false)],
            SnapSettings::default(),
            NodeTool::default(),
            0,
            UnitSettings::default(),
            &model,
            &mut popup,
            &mut picker,
        );
        assert!(lines.is_empty(), "opening the list queued {lines:?}");
        assert!(picker.is_open(), "the section did not open the list");

        // The list is painted from its second pass on, it holds every group, and it stays inside
        // the window - it hangs from the section on the bottom edge.
        let (_, _, shapes) = pass_group(
            &ctx,
            Vec::new(),
            SnapSettings::default(),
            NodeTool::default(),
            0,
            UnitSettings::default(),
            &model,
            &mut popup,
            &mut picker,
        );
        let walls = text_rect(&shapes, "Walls").expect("the list does not hold the groups");
        assert!(
            SCREEN.contains_rect(picker.rect),
            "the list left the window: {:?}",
            picker.rect
        );
        assert!(
            picker.rect.intersects(section),
            "the list does not hang from the section: {:?} vs {section:?}",
            picker.rect
        );

        // Picking a group queues its line and closes the list.
        let walls = walls.center();
        pass_group(
            &ctx,
            vec![egui::Event::PointerMoved(walls)],
            SnapSettings::default(),
            NodeTool::default(),
            0,
            UnitSettings::default(),
            &model,
            &mut popup,
            &mut picker,
        );
        pass_group(
            &ctx,
            vec![button(walls, true)],
            SnapSettings::default(),
            NodeTool::default(),
            0,
            UnitSettings::default(),
            &model,
            &mut popup,
            &mut picker,
        );
        let (lines, _, _) = pass_group(
            &ctx,
            vec![button(walls, false)],
            SnapSettings::default(),
            NodeTool::default(),
            0,
            UnitSettings::default(),
            &model,
            &mut popup,
            &mut picker,
        );
        assert_eq!(lines, ["model group current 2"]);
        assert!(!picker.is_open(), "the pick did not close the list");

        // The section follows the model, so the group the command bus applied is the one it
        // names - and `Esc` closes a list it opened, queueing nothing.
        assert!(model.set_current_group(GroupId::new(2)));
        let (_, _, shapes) = pass_group(
            &ctx,
            Vec::new(),
            SnapSettings::default(),
            NodeTool::default(),
            0,
            UnitSettings::default(),
            &model,
            &mut popup,
            &mut picker,
        );
        let caption = format!("{}: Walls", t.status_current_group);
        let section = text_rect(&shapes, &caption).expect("the bar does not follow the pick");
        picker.open(section.center());
        let (lines, _, _) = pass_group(
            &ctx,
            vec![egui::Event::Key {
                key: egui::Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::default(),
            }],
            SnapSettings::default(),
            NodeTool::default(),
            0,
            UnitSettings::default(),
            &model,
            &mut popup,
            &mut picker,
        );
        assert!(!picker.is_open(), "Esc did not close the list");
        assert!(lines.is_empty(), "closing the list queued {lines:?}");
    }

    #[test]
    fn the_bar_reads_the_display_units_of_the_project() {
        let en = Language::English.translations();
        assert_eq!(
            units_text(UnitSettings::default(), en),
            "Unit: m | deg | kN",
            "the read-out is not the units the project is measured in"
        );

        // Every family follows the resource the command bus writes.
        let millimetres = UnitSettings {
            length: LengthUnit::Millimeter,
            angle: AngleUnit::Degree,
            force: ForceUnit::DecaNewton,
        };
        assert_eq!(units_text(millimetres, en), "Unit: mm | deg | daN");

        // The symbols are SI and identical in every language; only the word in front of
        // them is translated chrome.
        for language in Language::ALL {
            let t = language.translations();
            assert!(!t.status_units.is_empty(), "{language:?}");
            let text = units_text(millimetres, t);
            assert!(text.starts_with(t.status_units), "{language:?}: {text}");
            assert!(text.ends_with("mm | deg | daN"), "{language:?}: {text}");
        }
        assert_ne!(
            Language::English.translations().status_units,
            Language::French.translations().status_units
        );
    }

    #[test]
    fn the_units_section_is_on_the_right_edge_and_opens_the_units_dialog() {
        let ctx = egui::Context::default();
        let t = Language::English.translations();
        // The snapping mode is on, so the icon is the one lit control on the bar.
        let on = SnapSettings {
            grid: true,
            ..SnapSettings::default()
        };

        let (_, _, shapes) = pass(&ctx, Vec::new(), on);
        let section = text_rect(&shapes, &units_text(UnitSettings::default(), t))
            .expect("the bar drew no unit read-out");
        let icon = lit_control(&shapes).expect("the bar drew no lit control");
        // The section is the outermost element: against the right edge of the window,
        // with the icon-only controls to its left.
        assert!(
            SCREEN.max.x - section.max.x < 24.0,
            "{section:?} is not on the right edge"
        );
        assert!(
            icon.max.x < section.min.x,
            "the units section is not the rightmost control: {section:?} vs {icon:?}"
        );
        let pos = section.center();

        // A left click opens the dialog through the command the `Settings ▸ Units…`
        // item queues - the same line the user can type.
        assert!(pass(&ctx, Vec::new(), on).0.is_empty());
        pass(&ctx, vec![egui::Event::PointerMoved(pos)], on);
        pass(&ctx, vec![button(pos, true)], on);
        let (hit, _, _) = pass(&ctx, vec![button(pos, false)], on);
        assert_eq!(hit, [UNITS_DIALOG_COMMAND.to_owned()]);
        assert_eq!(UNITS_DIALOG_COMMAND, "units dialog");
    }

    /// The points a glyph paints, in a headless paint pass.
    fn glyph(icon: StatusIcon) -> (egui::Rect, Vec<egui::Pos2>) {
        let ctx = egui::Context::default();
        let box_ = egui::Rect::from_min_size(egui::pos2(4.0, 6.0), egui::Vec2::splat(20.0));
        let mut output = ctx.run_ui(Default::default(), |ui| {
            paint_icon(ui.painter(), icon, box_, egui::Color32::WHITE);
        });
        // The delta belongs to a renderer this test does not have; dropping it
        // without clearing it trips epaint's debug assertion.
        output.textures_delta.clear();

        let mut points = Vec::new();
        for clipped in &output.shapes {
            match &clipped.shape {
                egui::Shape::Circle(circle) => {
                    // A circle is bounded by its four extreme points.
                    let radius = egui::vec2(circle.radius, circle.radius);
                    points.push(circle.center - radius);
                    points.push(circle.center + radius);
                }
                egui::Shape::LineSegment { points: ends, .. } => points.extend_from_slice(ends),
                egui::Shape::Path(path) => points.extend_from_slice(&path.points),
                _ => {}
            }
        }
        (box_, points)
    }

    #[test]
    fn the_bar_is_the_height_of_the_application_bar() {
        for fonts in [
            FontSettings {
                menu: 8.0,
                console: 13.0,
            },
            FontSettings::default(),
            FontSettings {
                menu: 32.0,
                console: 8.0,
            },
        ] {
            assert_eq!(status_height(fonts), bar_height(fonts));
        }
        // The console font size does not move the bar: the two strips of the shell
        // follow the menu text, like every other chrome surface.
        assert_eq!(
            status_height(FontSettings {
                menu: 13.0,
                console: 30.0
            }),
            status_height(FontSettings::default())
        );
    }

    #[test]
    fn the_input_mode_icons_read_auto_polar_relative_absolute_left_of_the_snaps() {
        // The group sits left of the snapping icons and reads Auto, Polar, Relative, Absolute
        // from the left: the session's mode is the one lit control of the bar when no snapping
        // mode is on.
        let ctx = egui::Context::default();
        let lit = |mode: InputMode| {
            let (_, _, shapes) = pass_input(
                &ctx,
                Vec::new(),
                mode,
                SnapSettings::default(),
                NodeTool::default(),
                0,
                UnitSettings::default(),
                &Model::default(),
                &mut SnapPopup::default(),
                &mut GroupPicker::default(),
            );
            lit_control(&shapes)
                .expect("the input mode in session is lit")
                .center()
                .x
        };
        let auto = lit(InputMode::Auto);
        let polar = lit(InputMode::Polar);
        let relative = lit(InputMode::Relative);
        let absolute = lit(InputMode::Absolute);
        assert!(
            auto < polar && polar < relative && relative < absolute,
            "the input-mode icons do not read Auto, Polar, Relative, Absolute: \
             {auto} {polar} {relative} {absolute}"
        );

        // ... and every one of them is left of the leftmost snapping icon (`Node`).
        let (_, _, shapes) = pass(
            &ctx,
            Vec::new(),
            SnapSettings {
                node: true,
                ..SnapSettings::default()
            },
        );
        let node = lit_control(&shapes)
            .expect("the node icon is lit")
            .center()
            .x;
        assert!(
            absolute < node,
            "the input-mode group is not on the left of the snapping icons: {absolute} vs {node}"
        );
    }

    #[test]
    fn clicking_an_input_mode_icon_queues_its_command() {
        let ctx = egui::Context::default();
        // The mode in session is the one lit control when no snapping mode is on, so a test
        // aims at it and reads the line the click queues.
        for mode in InputMode::ALL {
            let run = |events: Vec<egui::Event>| {
                pass_input(
                    &ctx,
                    events,
                    mode,
                    SnapSettings::default(),
                    NodeTool::default(),
                    0,
                    UnitSettings::default(),
                    &Model::default(),
                    &mut SnapPopup::default(),
                    &mut GroupPicker::default(),
                )
            };
            let (_, _, shapes) = run(Vec::new());
            let target = lit_control(&shapes).expect("the mode in session is lit");
            let pos = target.center();
            // egui hit-tests against the previous pass, so the pointer needs a warm-up.
            assert!(run(Vec::new()).0.is_empty());
            run(vec![egui::Event::PointerMoved(pos)]);
            run(vec![button(pos, true)]);
            let (hit, _, _) = run(vec![button(pos, false)]);
            assert_eq!(
                hit,
                [input_command(mode)],
                "the click on the {mode:?} input-mode icon was not reported"
            );
        }
    }

    #[test]
    fn the_snap_icons_queue_typeable_commands() {
        assert_eq!(
            StatusIcon::ALL,
            [
                StatusIcon::GridSnap,
                StatusIcon::Ortho,
                StatusIcon::TangentSnap,
                StatusIcon::BeamSnap,
                StatusIcon::MiddleSnap,
                StatusIcon::NodeSnap
            ]
        );
        // An icon is a control, not an implementation: it sends the line the user can
        // type, and that line is the one the command reference documents.
        assert_eq!(StatusIcon::GridSnap.command(), "snap grid toggle");
        assert_eq!(StatusIcon::NodeSnap.command(), "snap node toggle");
        assert_eq!(StatusIcon::MiddleSnap.command(), "snap middle toggle");
        assert_eq!(StatusIcon::BeamSnap.command(), "snap beam toggle");
        assert_eq!(StatusIcon::TangentSnap.command(), "snap tangent toggle");
        assert_eq!(StatusIcon::Ortho.command(), "snap ortho toggle");
        for icon in StatusIcon::ALL {
            assert!(icon.command().starts_with("snap"), "{icon:?}");
        }
        // The node-snap icon carries the radius, so it is the one a right click opens;
        // the others have nothing more to say.
        assert!(StatusIcon::NodeSnap.has_settings());
        assert!(!StatusIcon::GridSnap.has_settings());
        assert!(!StatusIcon::MiddleSnap.has_settings());
        assert!(!StatusIcon::BeamSnap.has_settings());
        assert!(!StatusIcon::TangentSnap.has_settings());
        assert!(!StatusIcon::Ortho.has_settings());
    }

    #[test]
    fn the_snap_icons_read_node_middle_beam_tangent_ortho_grid_from_the_left() {
        // The array is the placement order from the right edge, so it is the reverse of the row a
        // user reads: the two capture magnets of the creation tools sit together on the inner side,
        // the third capture follows them, the tangent mark sits between the beam and the ortho,
        // and the grid stays the outermost icon.
        let ctx = egui::Context::default();
        let lit = |snap: SnapSettings| {
            let (_, _, shapes) = pass(&ctx, Vec::new(), snap);
            lit_control(&shapes)
                .expect("an icon of the mode is lit")
                .center()
                .x
        };
        let node = lit(SnapSettings {
            node: true,
            ..SnapSettings::default()
        });
        let middle = lit(SnapSettings {
            middle: true,
            ..SnapSettings::default()
        });
        let beam = lit(SnapSettings {
            beam: true,
            ..SnapSettings::default()
        });
        let tangent = lit(SnapSettings {
            tangent: true,
            ..SnapSettings::default()
        });
        let ortho = lit(SnapSettings {
            ortho: true,
            ..SnapSettings::default()
        });
        let grid = lit(SnapSettings {
            grid: true,
            ..SnapSettings::default()
        });
        assert!(
            node < middle && middle < beam && beam < tangent && tangent < ortho && ortho < grid,
            "the icons do not read Node, Middle, Beam, Tangent, Ortho, Grid: \
             {node} {middle} {beam} {tangent} {ortho} {grid}"
        );
    }

    #[test]
    fn the_icon_shows_the_mode_the_command_toggles() {
        assert!(!StatusIcon::GridSnap.is_on(SnapSettings::default()));
        assert!(!StatusIcon::NodeSnap.is_on(SnapSettings::default()));
        assert!(!StatusIcon::MiddleSnap.is_on(SnapSettings::default()));
        assert!(!StatusIcon::BeamSnap.is_on(SnapSettings::default()));
        assert!(!StatusIcon::TangentSnap.is_on(SnapSettings::default()));
        assert!(!StatusIcon::Ortho.is_on(SnapSettings::default()));
        let grid = SnapSettings {
            grid: true,
            ..SnapSettings::default()
        };
        assert!(StatusIcon::GridSnap.is_on(grid));
        assert!(!StatusIcon::NodeSnap.is_on(grid));
        assert!(!StatusIcon::MiddleSnap.is_on(grid));
        assert!(!StatusIcon::Ortho.is_on(grid));
        let node = SnapSettings {
            node: true,
            ..SnapSettings::default()
        };
        assert!(StatusIcon::NodeSnap.is_on(node));
        assert!(!StatusIcon::GridSnap.is_on(node));
        // The middle snapping is a mode of its own: it lights its icon and nobody else's.
        let middle = SnapSettings {
            middle: true,
            ..SnapSettings::default()
        };
        assert!(StatusIcon::MiddleSnap.is_on(middle));
        assert!(!StatusIcon::GridSnap.is_on(middle));
        assert!(!StatusIcon::NodeSnap.is_on(middle));
        assert!(!StatusIcon::BeamSnap.is_on(middle));
        assert!(!StatusIcon::TangentSnap.is_on(middle));
        assert!(!StatusIcon::Ortho.is_on(middle));
        // ... and so is the beam snapping.
        let beam = SnapSettings {
            beam: true,
            ..SnapSettings::default()
        };
        assert!(StatusIcon::BeamSnap.is_on(beam));
        assert!(!StatusIcon::GridSnap.is_on(beam));
        assert!(!StatusIcon::NodeSnap.is_on(beam));
        assert!(!StatusIcon::MiddleSnap.is_on(beam));
        assert!(!StatusIcon::TangentSnap.is_on(beam));
        assert!(!StatusIcon::Ortho.is_on(beam));
        // The tangent snapping is a mode of its own: it lights its icon and nobody else's.
        let tangent = SnapSettings {
            tangent: true,
            ..SnapSettings::default()
        };
        assert!(StatusIcon::TangentSnap.is_on(tangent));
        assert!(!StatusIcon::GridSnap.is_on(tangent));
        assert!(!StatusIcon::NodeSnap.is_on(tangent));
        assert!(!StatusIcon::MiddleSnap.is_on(tangent));
        assert!(!StatusIcon::BeamSnap.is_on(tangent));
        assert!(!StatusIcon::Ortho.is_on(tangent));
        // The ortho lock is a mode of its own: it lights its icon and nobody else's.
        let ortho = SnapSettings {
            ortho: true,
            ..SnapSettings::default()
        };
        assert!(StatusIcon::Ortho.is_on(ortho));
        assert!(!StatusIcon::GridSnap.is_on(ortho));
        assert!(!StatusIcon::NodeSnap.is_on(ortho));
        assert!(!StatusIcon::MiddleSnap.is_on(ortho));
        assert!(!StatusIcon::BeamSnap.is_on(ortho));
        assert!(!StatusIcon::TangentSnap.is_on(ortho));
    }

    #[test]
    fn every_icon_is_named_in_every_language() {
        for icon in StatusIcon::ALL {
            for language in Language::ALL {
                let label = icon.label(language.translations());
                assert!(!label.is_empty(), "{icon:?} has no name in {language:?}");
            }
        }
        // The name is translated chrome, not a copy of the English one.
        assert_ne!(
            Language::English.translations().status_snap_grid,
            Language::French.translations().status_snap_grid
        );
    }

    #[test]
    fn every_snap_glyph_stays_inside_its_box() {
        for icon in StatusIcon::ALL {
            let (box_, points) = glyph(icon);
            assert!(!points.is_empty(), "{icon:?} painted nothing");
            let painted = egui::Rect::from_points(&points);
            assert!(
                box_.expand(0.01).contains_rect(painted),
                "{icon:?} paints outside its box: {painted:?} vs {box_:?}"
            );
            // ... and it is a glyph, not a dot: it fills most of the box it is given,
            // which is what makes it readable at 20 points.
            assert!(
                painted.width() > box_.width() * 0.6,
                "{icon:?} only paints {painted:?}"
            );
            assert!(
                painted.height() > box_.height() * 0.6,
                "{icon:?} only paints {painted:?}"
            );
        }
    }

    #[test]
    fn the_bar_names_the_tool_in_hand_on_its_left_edge() {
        let ctx = egui::Context::default();
        let t = Language::English.translations();

        // No tool: the strip says the pointer selects.
        let (_, _, shapes) = pass_with(
            &ctx,
            Vec::new(),
            SnapSettings::default(),
            NodeTool::default(),
        );
        let lines = captions(&shapes);
        let (selecting, selecting_at) = lines
            .iter()
            .find(|(text, _)| text == t.status_select)
            .unwrap_or_else(|| panic!("no select line in {lines:?}"));
        assert_eq!(selecting, t.status_select);
        // ... on the left edge of the strip, well clear of the icons on the right.
        assert!(
            selecting_at.x < 120.0 && selecting_at.x > SCREEN.min.x,
            "the read-out is not on the left edge: {selecting_at:?}"
        );

        // The node tool armed: the same place says what the next click will do.
        let armed = NodeTool {
            armed: true,
            ..NodeTool::default()
        };
        let (_, _, shapes) = pass_with(&ctx, Vec::new(), SnapSettings::default(), armed);
        let lines = captions(&shapes);
        let (creating, creating_at) = lines
            .iter()
            .find(|(text, _)| text == t.status_creating_node)
            .unwrap_or_else(|| panic!("no tool line in {lines:?}"));
        assert_eq!(creating, t.status_creating_node);
        assert!(
            creating_at.x < 120.0 && creating_at.x > SCREEN.min.x,
            "the tool line is not on the left edge: {creating_at:?}"
        );
        assert!(
            !lines.iter().any(|(text, _)| text == t.status_select),
            "a tool in hand still says the pointer selects: {lines:?}"
        );
    }

    #[test]
    fn the_read_out_is_translated_for_every_tool_state() {
        for tool in [
            NodeTool::default(),
            NodeTool {
                armed: true,
                ..NodeTool::default()
            },
        ] {
            for language in Language::ALL {
                let text =
                    active_tool_text(tool, BeamTool::default(), false, language.translations());
                assert!(!text.is_empty(), "{tool:?} has no line in {language:?}");
            }
        }
        // The four states are told apart, in every language.
        for language in Language::ALL {
            let t = language.translations();
            let select = active_tool_text(NodeTool::default(), BeamTool::default(), false, t);
            let node = active_tool_text(
                NodeTool {
                    armed: true,
                    ..NodeTool::default()
                },
                BeamTool::default(),
                false,
                t,
            );
            let beam = active_tool_text(
                NodeTool::default(),
                BeamTool {
                    armed: true,
                    ..BeamTool::default()
                },
                false,
                t,
            );
            let moving = active_tool_text(NodeTool::default(), BeamTool::default(), true, t);
            assert_ne!(select, node, "{language:?}");
            assert_ne!(select, beam, "{language:?}");
            assert_ne!(node, beam, "{language:?}");
            assert_ne!(select, moving, "{language:?}");
            assert_ne!(moving, node, "{language:?}");
            assert_ne!(moving, beam, "{language:?}");
        }
        // The English lines are the documented ones.
        let t = Language::English.translations();
        assert_eq!(
            active_tool_text(NodeTool::default(), BeamTool::default(), false, t),
            "Select"
        );
        assert_eq!(
            active_tool_text(
                NodeTool {
                    armed: true,
                    ..NodeTool::default()
                },
                BeamTool::default(),
                false,
                t
            ),
            "Creating Node"
        );
        assert_eq!(
            active_tool_text(
                NodeTool::default(),
                BeamTool {
                    armed: true,
                    ..BeamTool::default()
                },
                false,
                t
            ),
            "Creating Beam"
        );
        // A move in flight names itself: the strip is the read-out of the gesture.
        assert_eq!(
            active_tool_text(NodeTool::default(), BeamTool::default(), true, t),
            "Moving"
        );
    }

    #[test]
    fn the_section_editor_names_its_own_tool() {
        let en = Language::English.translations();
        let front = |tool| SectionFront {
            active: true,
            tool,
            ..SectionFront::default()
        };
        let none = NodeTool::default();
        let empty = BeamTool::default();
        // The tool in the editor's hand, then its selection mode; a move in flight names itself.
        assert_eq!(
            tool_readout(none, empty, front(Some(SectionTool::Point)), false, en),
            "Creating Point"
        );
        assert_eq!(
            tool_readout(none, empty, front(Some(SectionTool::Line)), false, en),
            "Creating Line"
        );
        assert_eq!(
            tool_readout(none, empty, front(Some(SectionTool::Circle)), false, en),
            "Creating Circle"
        );
        assert_eq!(
            tool_readout(none, empty, front(Some(SectionTool::Fillet)), false, en),
            "Creating Fillet"
        );
        assert_eq!(tool_readout(none, empty, front(None), false, en), "Select");
        assert_eq!(tool_readout(none, empty, front(None), true, en), "Moving");
        // A modifier gesture in hand names itself: the strip never says `Select` while a rotate
        // or an erase is waiting.
        for (modifier, expected) in [
            (SectionModifier::Move, "Moving"),
            (SectionModifier::Rotate, "Rotating"),
            (SectionModifier::Scale, "Scaling"),
            (SectionModifier::Symmetry, "Symmetry"),
            (SectionModifier::Copy, "Copying"),
            (SectionModifier::Erase, "Deleting"),
        ] {
            let state = SectionFront {
                modifier: Some(modifier),
                ..front(None)
            };
            assert_eq!(
                tool_readout(none, empty, state, false, en),
                expected,
                "{modifier:?}"
            );
        }
        // The construction toggle's select items step names itself too.
        let waiting = SectionFront {
            construction: true,
            ..front(None)
        };
        assert_eq!(
            tool_readout(none, empty, waiting, false, en),
            "Construction"
        );
        // So does the local-density gesture - its select step and its `Factor` field alike.
        let densifying = SectionFront {
            density: true,
            ..front(None)
        };
        assert_eq!(
            tool_readout(none, empty, densifying, false, en),
            "Local Density"
        );
        // Behind the 3D view it says nothing about the editor, and the 3D tools read as always.
        assert_eq!(
            tool_readout(none, empty, SectionFront::default(), false, en),
            "Select"
        );
        assert_eq!(
            tool_readout(
                NodeTool {
                    armed: true,
                    ..NodeTool::default()
                },
                empty,
                SectionFront::default(),
                false,
                en
            ),
            "Creating Node"
        );
        // Every language tells the four states apart.
        for language in Language::ALL {
            let t = language.translations();
            let states = [
                tool_readout(none, empty, front(Some(SectionTool::Point)), false, t),
                tool_readout(none, empty, front(Some(SectionTool::Line)), false, t),
                tool_readout(none, empty, front(Some(SectionTool::Circle)), false, t),
                tool_readout(none, empty, front(None), true, t),
                tool_readout(none, empty, front(None), false, t),
            ];
            for (index, state) in states.iter().enumerate() {
                assert!(!state.is_empty(), "{language:?}");
                for other in &states[index + 1..] {
                    assert_ne!(state, other, "{language:?}");
                }
            }
        }
    }

    #[test]
    fn the_selection_read_out_counts_the_selected_objects() {
        // Nothing selected: nothing is said about a selection.
        let en = Language::English.translations();
        assert_eq!(selection_text(0, 0, en), None);
        assert_eq!(selection_text(1, 0, en).as_deref(), Some("1 node"));
        assert_eq!(selection_text(7, 0, en).as_deref(), Some("7 nodes"));
        assert_eq!(selection_text(0, 1, en).as_deref(), Some("1 beam"));
        assert_eq!(selection_text(0, 4, en).as_deref(), Some("4 beams"));
        // Nodes and beams together are the multiple-selection read-out: the total count.
        assert_eq!(
            selection_text(2, 3, en).as_deref(),
            Some("5 multiple items")
        );

        // Every word is translated on its own.
        let fr = Language::French.translations();
        assert_eq!(selection_text(1, 0, fr).as_deref(), Some("1 nœud"));
        assert_eq!(selection_text(4, 0, fr).as_deref(), Some("4 nœuds"));
        assert_eq!(
            selection_text(1, 2, fr).as_deref(),
            Some("3 éléments multiples")
        );
        for language in Language::ALL {
            let t = language.translations();
            assert!(!t.status_selected_node.is_empty(), "{language:?}");
            assert!(!t.status_selected_nodes.is_empty(), "{language:?}");
            assert!(!t.status_selected_beam.is_empty(), "{language:?}");
            assert!(!t.status_selected_beams.is_empty(), "{language:?}");
            assert!(!t.status_selected_items.is_empty(), "{language:?}");
        }
    }

    #[test]
    fn the_bar_shows_the_count_right_of_the_tool_in_hand() {
        let ctx = egui::Context::default();
        let t = Language::English.translations();

        // An empty selection paints no count at all.
        let (_, _, shapes) = pass_selected(
            &ctx,
            Vec::new(),
            SnapSettings::default(),
            NodeTool::default(),
            0,
        );
        let lines = captions(&shapes);
        assert!(
            !lines.iter().any(|(text, _)| text.contains("selected")),
            "an empty selection is counted: {lines:?}"
        );

        // One, then several: the count follows the tool read-out on the left edge.
        for (selected, expected) in [(1_usize, "1 node"), (3, "3 nodes")] {
            let expected = expected.to_owned();
            let (_, _, shapes) = pass_selected(
                &ctx,
                Vec::new(),
                SnapSettings::default(),
                NodeTool::default(),
                selected,
            );
            let lines = captions(&shapes);
            let tool_at = lines
                .iter()
                .find(|(text, _)| text == t.status_select)
                .unwrap_or_else(|| panic!("no tool line in {lines:?}"))
                .1;
            let (count, count_at) = lines
                .iter()
                .find(|(text, _)| *text == expected)
                .unwrap_or_else(|| panic!("no `{expected}` line in {lines:?}"));
            assert_eq!(count, &expected);
            assert!(
                count_at.x > tool_at.x && count_at.x < 120.0,
                "the count is not beside the tool read-out: {count_at:?} vs {tool_at:?}"
            );
        }
    }

    #[test]
    fn every_input_mode_glyph_is_painted_inside_its_box() {
        // The four glyphs share the snapping icons' square: a stroke outside it would land on
        // the neighbouring icon.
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
            for mode in InputMode::ALL {
                paint_input_glyph(&painter, mode, glyph, egui::Color32::WHITE);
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
                egui::Shape::Path(path) => {
                    for point in &path.points {
                        if !bounds.contains(*point) {
                            outside.push(format!("a path point {point:?} is outside {bounds:?}"));
                        }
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
    fn the_input_mode_names_are_translated() {
        for language in Language::ALL {
            let t = language.translations();
            for mode in InputMode::ALL {
                assert!(
                    !input_mode_label(mode, t).is_empty(),
                    "{mode:?} has no name in {language:?}"
                );
            }
        }
        // The four names are distinct, so the hover text tells the icons apart.
        let t = Language::English.translations();
        let names: Vec<&str> = InputMode::ALL
            .into_iter()
            .map(|mode| input_mode_label(mode, t))
            .collect();
        for (index, name) in names.iter().enumerate() {
            for other in &names[index + 1..] {
                assert_ne!(name, other);
            }
        }
    }
}
