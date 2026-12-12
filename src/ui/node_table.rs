//! The node table: the docked spreadsheet of the model's nodes.
//!
//! A left-docked panel, opened from the `Nodes` frame of the tool sidedock (or with
//! `nodetable show`). It lists one row per node - id and coordinates - and lets the user
//! create and delete nodes; every control only queues the line the user could have typed,
//! so the click and the command are the same action.
//!
//! It edits **drafts**, not the model: a coordinate reaches the model when the gesture
//! ends, so one drag is one `model node move` and one entry on the undo history - never
//! one command per frame. The colour is not a row and not a draft: every node is drawn
//! with the one colour of the `Nodes` frame (`nodes color`), which belongs to the
//! display settings rather than to a node.

use std::collections::HashMap;

use bevy::math::DVec3;
use bevy::prelude::*;
use bevy::window::RequestRedraw;
use bevy_egui::{EguiContexts, egui};

use super::app_bar::bar_height;
use super::chrome;
use super::sidebar::{self, SidebarPanel};
use super::status_bar::status_height;
use super::tiles::PaneSlot;
use egui_extras::{Column, TableBuilder, TableRow};

use crate::app::input::UiPointerCapture;
use crate::app::settings::{
    FontSettings, GuiColors, LengthUnit, NODE_TABLE_MAX_FRACTION, NODE_TABLE_WIDTH_MIN,
    NodeTableLayout, SidebarLayout, UnitSettings, clamp_node_table_width,
};
use crate::command::CommandRequest;
use crate::i18n::{Language, Translations};
use crate::model::units::{format_length, from_metres, to_metres};
use crate::model::{Model, Node, NodeId};
use crate::viewport::Selection;

/// Id of the root ui the panel is built in.
const ROOT_UI_ID: &str = "rfea_node_table_root";

/// Id of the panel itself, used by egui to persist its layout state.
const PANEL_ID: &str = "rfea_node_table";

/// Id of the table, so egui keeps its column widths and its scroll offset across frames.
const TABLE_ID: &str = "rfea_node_table_body";

/// Width of the drag edge line, in egui points.
const EDGE_WIDTH: f32 = 1.0;

/// Radius of the grab band around the edge, in egui points.
const GRAB_WIDTH: f32 = 8.0;

/// Inner margin of the panel, in egui points.
const MARGIN: i8 = 8;

/// Space above the title, in egui points.
const TOP_SPACE: f32 = 8.0;

/// Size of the title, as a multiple of the menu font size.
///
/// The same scale the tool sidedock's pane title uses: this panel is its sibling.
const TITLE_SCALE: f32 = 1.15;

/// Space under the title, in egui points.
const TITLE_GAP: f32 = 6.0;

/// Width of the id column, in egui points.
const ID_WIDTH: f32 = 34.0;

/// Width a coordinate column starts with, in egui points.
const COORDINATE_WIDTH: f32 = 58.0;

/// Narrowest a coordinate column can be dragged to, in egui points.
const COORDINATE_MIN: f32 = 40.0;

/// Widest a coordinate column can be dragged to, in egui points.
///
/// A sheet wider than the panel pans: reaching the columns is a scroll, never a pin on
/// the panel edge.
const COORDINATE_MAX: f32 = 240.0;

/// Width of the action column - the delete button of a row, the add button of the last
/// one - in egui points.
const ACTION_WIDTH: f32 = 44.0;

/// Height of the header and of one row, in egui points.
const ROW_HEIGHT: f32 = 21.0;

/// Alpha of the shade that stripes every other row, multiplied into a foreground grey.
///
/// Derived from the surface the table sits on, never a literal colour: the stripes are
/// the well's foreground laid over the well's fill.
const STRIPE_ALPHA: f32 = 0.06;

/// Alpha the **highlighted** surface is laid over the well with to light the row under the
/// pointer.
///
/// The band is purposefully weaker than the chosen line (`selection.bg_fill`, the same surface
/// at full strength), so "the pointer is on this row" never reads as "this row is selected".
const HOVER_ALPHA: f32 = 0.55;

/// The pending edition of one node row.
///
/// The cells edit this copy, never the model: a coordinate reaches the model when the
/// gesture ends, so dragging a value is one command and one undo entry. [`Self::source`]
/// is the model state the copy was taken from, which is how the row follows the model
/// when something else changes it - another command, an undo or a redo.
#[derive(Debug, Clone)]
struct NodeDraft {
    /// The node as the model had it when the draft was taken.
    source: Node,
    /// Position, in metres, as it is being edited.
    position: DVec3,
}

impl NodeDraft {
    /// A draft that starts from `node`.
    fn of(node: &Node) -> Self {
        Self {
            source: node.clone(),
            position: node.position,
        }
    }
}

/// One editable cell of the sheet: a node and which of its coordinates it holds.
///
/// The selection is a list of these, so a click can pick a single cell and `Ctrl`/`Shift`
/// add or drop one - and a value typed into any selected cell fills them all.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
struct Cell {
    /// The node the cell belongs to.
    node: NodeId,
    /// The coordinate axis the cell edits: `0` is `x`, `1` is `y`, `2` is `z`.
    axis: usize,
}

/// What the cells of one row reported during a pass.
#[derive(Debug, Default)]
struct RowEdits {
    /// The coordinate cells that were clicked, in column order.
    clicked: Vec<usize>,
    /// The values the user committed, as `(axis, metres)`.
    committed: Vec<(usize, f64)>,
}

/// Transient widget state of the panel: the width a command asked for, the rectangle
/// the last pass reported, the rows an edit is in flight for, the seed position of the
/// next node and the cells the user picked.
#[derive(Resource, Debug, Default)]
pub(crate) struct NodeTablePanel {
    /// Width the panel should enforce on the next layout pass.
    apply_width: Option<f32>,
    /// Outer rectangle the panel occupied in the last pass, `None` while it is
    /// hidden. The console and the orientation gizmo stay clear of it.
    rect: Option<egui::Rect>,
    /// The rows an edit is in flight for, keyed by node.
    drafts: HashMap<NodeId, NodeDraft>,
    /// Where the `Add` button creates the next node, in metres.
    add_at: DVec3,
    /// The cells the user picked, in the order they were picked.
    selection: Vec<Cell>,
    /// The node whose row the pointer was over in the last pass, so the row can light its
    /// band *before* its cells exist (`egui_extras` dresses the cells added after the flag).
    hovered_row: Option<NodeId>,
    /// Where the tile workspace put the pane this frame; [`PaneSlot::Unmanaged`]
    /// keeps the sheet computing its own docked strip.
    pub(crate) pane: PaneSlot,
}

impl NodeTablePanel {
    /// Asks the panel to take exactly `width` points on the next layout pass.
    pub(crate) fn request_width(&mut self, width: f32) {
        self.apply_width = Some(width);
    }

    /// Outer rectangle the panel took in the last pass.
    ///
    /// `None` while it is hidden, so an overlay that wants to stay clear of it knows
    /// the whole view is free.
    pub(crate) fn rect(&self) -> Option<egui::Rect> {
        self.rect
    }
}

/// What the table draws from: the model, the selection of the 3D view, the display unit, the
/// rows in flight and the commands a commit queues.
struct TableData<'a> {
    /// The model the rows list.
    model: &'a Model,
    /// Display unit of the project.
    units: UnitSettings,
    /// The nodes selected in the 3D view: their rows are the chosen ones.
    selected: &'a Selection,
    /// The row the pointer was over in the last pass - and where this pass records the row it
    /// is over now. The panel keeps it between passes, because a row has to know it is hovered
    /// *before* its cells exist.
    hovered_row: &'a mut Option<NodeId>,
    /// Seed position of the next node, in metres.
    add_at: &'a mut DVec3,
    /// The rows an edit is in flight for.
    drafts: &'a mut HashMap<NodeId, NodeDraft>,
    /// The cells the user picked.
    selection: &'a mut Vec<Cell>,
    /// Translated chrome.
    t: &'a Translations,
    /// The chrome colours.
    colors: GuiColors,
    /// Lines a control queued during this pass.
    commands: &'a mut Vec<String>,
}

/// Draws the node table on the left edge of the window.
///
/// A docked panel like the console and the tool bar: it takes the strip between the two
/// shell bars, clear of a left-docked tool bar, publishes its rectangle so the console
/// and the orientation gizmo stay out of it, and mirrors the width the user drags back
/// into [`NodeTableLayout`].
#[allow(clippy::too_many_arguments)]
pub(crate) fn node_table_panel(
    mut contexts: EguiContexts,
    colors: Res<GuiColors>,
    fonts: Res<FontSettings>,
    language: Res<Language>,
    mut layout: ResMut<NodeTableLayout>,
    model: Res<Model>,
    units: Res<UnitSettings>,
    selected: Res<Selection>,
    sidebar_layout: Res<SidebarLayout>,
    sidebar: Res<SidebarPanel>,
    mut panel: ResMut<NodeTablePanel>,
    mut requests: MessageWriter<CommandRequest>,
    mut redraw: MessageWriter<RequestRedraw>,
    mut capture: ResMut<UiPointerCapture>,
) {
    if !layout.visible || panel.pane == PaneSlot::Hidden {
        panel.rect = None;
        return;
    }
    let Ok(ctx) = contexts.ctx_mut() else {
        return;
    };
    let ctx = ctx.clone();
    let t = language.translations();

    // The tile workspace owns the rectangle when it is running; only a sheet drawn
    // on its own (a headless test, the old dock) computes the strip itself.
    let tiled = panel.pane.is_tiled();
    let strip = match panel.pane {
        PaneSlot::At(rect) => rect,
        _ => {
            // The bar owns the top strip and the status bar the bottom one; the table hugs the
            // left edge of the room that is left once a left-docked tool bar took its column.
            let viewport = ctx.viewport_rect();
            let strip = egui::Rect::from_min_max(
                egui::pos2(viewport.min.x, viewport.min.y + bar_height(*fonts)),
                egui::pos2(viewport.max.x, viewport.max.y - status_height(*fonts)),
            );
            sidebar::clear_of(
                sidebar_layout.side,
                sidebar_layout.visible,
                sidebar.rect(),
                strip,
            )
        }
    };
    // A window too narrow to hold the panel is left to the 3D viewport instead of
    // squeezing a clipped table into it.
    if strip.width() <= NODE_TABLE_WIDTH_MIN && !tiled {
        panel.rect = None;
        return;
    }
    if tiled && (strip.width() <= 1.0 || strip.height() <= 1.0) {
        panel.rect = None;
        return;
    }

    let mut commands = Vec::new();
    let NodeTablePanel {
        drafts,
        add_at,
        apply_width,
        selection,
        hovered_row,
        ..
    } = &mut *panel;
    let mut data = TableData {
        model: &model,
        units: *units,
        selected: &selected,
        hovered_row,
        add_at,
        drafts,
        selection,
        t,
        colors: *colors,
        commands: &mut commands,
    };
    let rect = draw_node_table(
        &ctx,
        *layout,
        *fonts,
        apply_width.take(),
        strip,
        tiled,
        &mut data,
    );

    // One commit is one command, so the log and the undo history record the edit once -
    // exactly as if the line had been typed.
    for line in commands {
        requests.write(CommandRequest::new(line));
    }

    // Mirror the width the user dragged back into the layout, so a later `nodetable
    // width` command starts from the real value; a drag that reaches the window edge
    // puts the panel down instead of leaving a sliver. Only a gesture writes it: the
    // width is persisted, so mirroring on every pass would store a value no gesture
    // produced - and the edge the user holds would never be the edge they see.
    let dragging = ctx.input(|input| input.pointer.any_down());
    match width_update(rect.width(), dragging, layout.width()) {
        WidthUpdate::Keep => {}
        // The gesture is a command like any other: the console records it and the tool
        // sidedock's icon follows, because both read `NodeTableLayout::visible`.
        WidthUpdate::Collapse => {
            requests.write(CommandRequest::new(NODE_TABLE_HIDE));
        }
        WidthUpdate::Resize(width) => {
            layout.width = width;
            redraw.write(RequestRedraw);
        }
    }

    // The panel sits on top of the 3D viewport, so the camera must not react to
    // pointers that land on it.
    let hovered = ctx
        .input(|input| input.pointer.hover_pos())
        .is_some_and(|pos| rect.contains(pos));
    capture.capture(hovered);

    panel.rect = Some(rect);
}

/// Width at which the panel is put down, in egui points.
///
/// The edge may be dragged this far - by then the panel is a strip against the window
/// edge - and dragging it there **hides** the panel instead of leaving a sliver, so the
/// tool sidedock's icon and the command line stay in step with what the user sees.
const NODE_TABLE_COLLAPSE_WIDTH: f32 = 80.0;

/// The command the collapse gesture queues: the panel is put down like any other
/// change, through the command bus.
const NODE_TABLE_HIDE: &str = "nodetable hide";

/// What the width the panel reported means for the layout.
#[derive(Debug, Clone, Copy, PartialEq)]
enum WidthUpdate {
    /// Leave the layout alone: the panel is not being dragged.
    Keep,
    /// The edge was dragged onto the window edge: put the panel down.
    Collapse,
    /// The edge was dragged: store the new width (already clamped into the persisted
    /// range, so a very narrow panel reopens at a usable one).
    Resize(f32),
}

/// Decides what to do with the width the panel took this pass.
///
/// Split out because the decision is the whole behaviour of the edge drag: the panel
/// follows the pointer while it is held, and a drag that reaches the window edge is a
/// `nodetable hide` rather than a one-pixel panel.
fn width_update(measured: f32, dragging: bool, stored: f32) -> WidthUpdate {
    if !dragging {
        return WidthUpdate::Keep;
    }
    if measured <= NODE_TABLE_COLLAPSE_WIDTH + 0.5 {
        return WidthUpdate::Collapse;
    }
    if (stored - measured).abs() <= 0.5 {
        return WidthUpdate::Keep;
    }
    WidthUpdate::Resize(clamp_node_table_width(measured))
}

/// Draws the panel into `ctx` and returns the rectangle it took.
///
/// Split from the system so a headless test can draw it: the panel is the raised
/// surface - the same one the tool bar's pane uses - with its title and, inside a
/// recessed well, the spreadsheet itself.
#[allow(clippy::too_many_arguments)]
fn draw_node_table(
    ctx: &egui::Context,
    layout: NodeTableLayout,
    fonts: FontSettings,
    apply_width: Option<f32>,
    strip: egui::Rect,
    tiled: bool,
    data: &mut TableData<'_>,
) -> egui::Rect {
    let colors = data.colors;
    let mut root = egui::Ui::new(
        ctx.clone(),
        ROOT_UI_ID.into(),
        egui::UiBuilder::new()
            .layer_id(egui::LayerId::background())
            .max_rect(strip),
    );
    // The edge lights up to the drag edge colour while it is hovered or dragged - the
    // one colour every draggable edge uses.
    let edge = egui::Stroke::new(EDGE_WIDTH, colors.drag_edge);
    let style = root.style_mut();
    style.interaction.resize_grab_radius_side = GRAB_WIDTH;
    style.visuals.widgets.hovered.fg_stroke = edge;
    style.visuals.widgets.active.fg_stroke = edge;

    let max_width = (strip.width() * NODE_TABLE_MAX_FRACTION).max(NODE_TABLE_WIDTH_MIN);
    let mut builder = if tiled {
        // The pane rectangle is the whole sheet: a left panel sized to the whole
        // width fills it, and the tile separators own resizing.
        egui::Panel::left(PANEL_ID)
            .exact_size(strip.width())
            .resizable(false)
    } else {
        egui::Panel::left(PANEL_ID)
            .resizable(true)
            .default_size(layout.width())
            // The edge travels almost to the window edge; the panel is put down when it
            // gets there instead of being pinned to a usable width.
            .size_range(NODE_TABLE_COLLAPSE_WIDTH..=max_width)
    }
    .show_separator_line(false)
    // No inner margin on the *panel* frame: the rect `show` reports is then the
    // panel's own, which is the width the edge drag mirrors back into the layout.
    // A margin here would report the content rect - ~16 points narrower - and the
    // panel would shrink a little on every reuse of the stored width.
    .frame(egui::Frame::NONE.fill(colors.background_dialog));
    if let Some(width) = apply_width {
        // A tiled pane takes its size from the tree, not from the sheet request.
        if !tiled {
            builder = builder.exact_size(width.clamp(NODE_TABLE_COLLAPSE_WIDTH, max_width));
        }
    }

    let response = builder.show(&mut root, |ui| {
        // `Frame::show` reports the rect of what it *contains*: filling the panel first
        // makes the reported rect the panel's own.
        ui.set_min_size(ui.available_size());
        egui::Frame::NONE
            .inner_margin(egui::Margin::same(MARGIN))
            .show(ui, |ui| {
                ui.visuals_mut().override_text_color =
                    Some(chrome::foregrounds(colors.background_dialog).strong);
                ui.add_space(TOP_SPACE);
                ui.add(egui::Label::new(
                    egui::RichText::new(data.t.sidebar_frame_nodes)
                        .font(egui::FontId::proportional(fonts.menu() * TITLE_SCALE)),
                ));
                ui.add_space(TITLE_GAP);
                // The sheet is an `egui_extras` table: a header row that stays put while
                // the rows scroll, and one row per node with the row that adds the next
                // one as its last row. The sheet sits on the recessed well and pans
                // inside it when its columns are wider than the panel - panning is what
                // keeps the panel's reported rect its own, so the edge the user drags
                // always follows the pointer (`techContext.md`).
                chrome::intermediate(ui, colors, |ui| {
                    egui::ScrollArea::horizontal()
                        .id_salt(TABLE_ID)
                        .auto_shrink([false, false])
                        // A scroll area keeps its content at least `min_scrolled_size`
                        // wide by default (64 pt); the panel is dragged far narrower than
                        // that on its way to being put down, and a stubborn minimum would
                        // stop the edge before the collapse could fire.
                        .min_scrolled_width(0.0)
                        .show(ui, |ui| table(ui, data));
                });
            });
    });
    response.response.rect
}

/// The columns of the sheet: the id, the three coordinates and the action.
///
/// The id and action columns are fixed; the three coordinate columns can be dragged
/// wider or narrower by their separators. Nothing is a `remainder`: a column that shares
/// "what is left" cannot be sized against the infinitely wide content ui of the scroll
/// area the sheet pans in, and a `clip`ped fixed range lets the sheet shrink with the
/// panel instead of pinning its edge (`techContext.md`).
fn columns() -> [Column; COLUMNS] {
    let coordinate = Column::initial(COORDINATE_WIDTH)
        .resizable(true)
        .range(COORDINATE_MIN..=COORDINATE_MAX)
        .clip(true);
    [
        Column::exact(ID_WIDTH).resizable(false),
        coordinate,
        coordinate,
        coordinate,
        Column::exact(ACTION_WIDTH).resizable(false),
    ]
}

/// Number of columns: the id, the three coordinates and the action.
const COLUMNS: usize = 5;

/// Draws the sheet: the sticky header, one row per node, then the row that adds one.
///
/// The stripes, the text colour and the selection background are derived from the well
/// the table sits in, so a light surface stays readable and no chrome colour is written
/// here.
fn table(ui: &mut egui::Ui, data: &mut TableData<'_>) {
    let model = data.model;
    let unit = data.units.length;
    let t = data.t;
    let colors = data.colors;
    let commands = &mut *data.commands;
    let drafts = &mut *data.drafts;
    let add_at = &mut *data.add_at;
    let selection = &mut *data.selection;
    // The row the pointer was over in the *last* pass: a cell has to know it belongs to that
    // row before it exists (`set_hovered` dresses the cells added after it), so the band is one
    // pass behind the hit test - the same lag egui's own hover has.
    let hovered = *data.hovered_row;
    *data.hovered_row = None;
    // `Ctrl` (or `Shift`) adds a cell to the picked set instead of replacing it, and `Shift`
    // alone is what adds a *node* to the selection - the one the 3D view shares, so both
    // views are picked with the same gesture.
    let modifiers = ui.ctx().input(|input| input.modifiers);
    let additive = modifiers.command || modifiers.shift;
    let shift = modifiers.shift;

    let visuals = ui.visuals_mut();
    visuals.faint_bg_color = chrome::foregrounds(colors.background_intermediate)
        .idle
        .gamma_multiply(STRIPE_ALPHA);
    // The row under the pointer: the sheet reports the row the pointer is over at the end of a
    // pass and `set_hovered` fills its cells with `widgets.hovered.bg_fill` on the next one (a
    // *chosen* row keeps its chosen colour). The theme's own value is a shade of its grey, which
    // disappears into this well, so the band is a tint of the scheme's highlighted surface - the
    // chosen line, weaker.
    visuals.widgets.hovered.bg_fill = colors.background_highlighted.gamma_multiply(HOVER_ALPHA);
    // The panel installs the **drag edge colour** on `widgets.hovered/active.fg_stroke` so egui
    // paints its resizable edge with it - and a control inside the panel would letter itself with
    // that colour while the pointer is on it (a plain `Label`, a `Button`'s text, a `DragValue`'s
    // number). Inside the table the lettering never changes with the pointer: hovering lights a
    // *background*, nothing else.
    let resting = visuals.widgets.inactive.fg_stroke;
    visuals.widgets.hovered.fg_stroke = resting;
    visuals.widgets.active.fg_stroke = resting;
    // The **highlighted** surface of the colour scheme is the background of a chosen thing.
    // A row whose node is selected in the 3D view is chosen with it (`row.set_selected`),
    // which fills every cell of the row with `selection.bg_fill`; a picked **cell** is lit
    // by `picked_cell_style` instead, because the row flag would fill the whole cell and
    // hide the field it is about.
    let chosen = chrome::foregrounds(colors.background_highlighted);
    visuals.selection.bg_fill = colors.background_highlighted;
    visuals.selection.stroke = egui::Stroke::new(1.0, chosen.strong);

    let mut builder = TableBuilder::new(ui)
        .id_salt(TABLE_ID)
        .striped(true)
        // The cells are clickable, which is what picks them for a fill.
        .sense(egui::Sense::click())
        .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
        // As wide as its columns, as tall as the well: the scroll area around it pans.
        .auto_shrink([true, false]);
    for column in columns() {
        builder = builder.column(column);
    }

    let mut context = RowContext {
        model: data.model,
        unit,
        drafts,
        selection,
        selected: data.selected,
        hovered,
        next_hovered: &mut *data.hovered_row,
        commands,
        t,
        additive,
        shift,
        colors,
    };
    builder
        .header(ROW_HEIGHT, |mut header| header_cells(&mut header))
        .body(|mut body| {
            for node in model.nodes() {
                body.row(ROW_HEIGHT, |mut row| {
                    node_row(&mut row, node, &mut context);
                });
            }
            body.row(ROW_HEIGHT, |mut row| {
                add_row(&mut row, add_at, unit, context.commands, t);
            });
        });

    // A node that is gone takes its draft - and its picked cells - with it.
    drafts.retain(|id, _| model.node(*id).is_some());
    selection.retain(|cell| model.node(cell.node).is_some());
}

/// The header labels: the id, the three coordinates and the action column.
///
/// The labels are centred in their column and plain, so they take the text colour of the
/// well they sit in - the same colour as every other label of the panel.
/// `RichText::strong()` must **not** be used here: it resolves to
/// `visuals.widgets.active.fg_stroke`, which this panel sets to the **drag edge colour**
/// so egui paints its resizable edge with it.
fn header_cells(row: &mut TableRow<'_, '_>) {
    for text in ["#", "x", "y", "z", ""] {
        row.col(|ui| {
            ui.centered_and_justified(|ui| {
                ui.label(text);
            });
        });
    }
}

/// What a row draws from and reports to.
struct RowContext<'a> {
    /// The model the rows read, and the positions a fill starts from.
    model: &'a Model,
    /// Display unit of the project.
    unit: LengthUnit,
    /// The rows an edit is in flight for.
    drafts: &'a mut HashMap<NodeId, NodeDraft>,
    /// The cells the user picked.
    selection: &'a mut Vec<Cell>,
    /// The nodes selected in the 3D view: their rows are the chosen ones.
    selected: &'a Selection,
    /// The row the pointer was over in the last pass.
    hovered: Option<NodeId>,
    /// Where this pass records the row the pointer is over now.
    next_hovered: &'a mut Option<NodeId>,
    /// Lines a control queued during this pass.
    commands: &'a mut Vec<String>,
    /// Translated chrome.
    t: &'a Translations,
    /// Whether a click adds to the picked cells (`Ctrl`/`Shift`) instead of replacing them.
    additive: bool,
    /// Whether `Shift` is held: the modifier of the **node** selection, which is the one the
    /// 3D view shares.
    shift: bool,
    /// The chrome colours.
    colors: GuiColors,
}

/// One node row: its id, its three coordinates and the button that deletes it.
///
/// The id is the model's, so it is read-only. A coordinate cell can be clicked (a plain
/// click picks that cell, `Ctrl`/`Shift` adds or drops one), and a value entered in a
/// picked cell fills **every** picked cell of its column - the model is updated with one
/// `model node move` line per node the fill touched. When the edited row is one of the nodes
/// **selected in the 3D view**, the value is also written into that same column of every
/// selected node: the selection is the subject of the edit (`filled_column`). The colour is
/// not a row: every node is drawn with the one colour of the `Nodes` frame (`nodes color`).
fn node_row(row: &mut TableRow<'_, '_>, node: &Node, context: &mut RowContext<'_>) {
    let id = node.id;
    let unit = context.unit;
    let t = context.t;

    // The row of a node the 3D view has selected is the chosen line of the sheet: picking in
    // one view is picking in both, and the table is the precise read-out of that selection.
    row.set_selected(context.selected.contains_node(id));
    // The band of the row under the pointer: like the chosen line it has to be set before the
    // cells exist, so the flag comes from the last pass and this pass reports the current one
    // back at the end of the row.
    row.set_hovered(context.hovered == Some(id));

    let mut hovered = false;
    row.col(|ui| {
        ui.centered_and_justified(|ui| {
            // The id is the row's selection handle: a click selects the node - in the sheet
            // *and* in the 3D view, because both read the one `Selection` - and `Shift`
            // adds it to the selection, or drops it when it is already in. The queued line is
            // the one the user could have typed, so the console records the pick like any
            // other action.
            let label = egui::Label::new(id.to_string())
                .selectable(false)
                .sense(egui::Sense::click());
            let response = ui.add(label);
            // The label is the widget under the pointer here, not the cell around it.
            hovered |= response.hovered();
            if response.clicked() {
                let line = if context.shift {
                    format!("select node {id} toggle")
                } else {
                    format!("select node {id}")
                };
                context.commands.push(line);
            }
            response.on_hover_cursor(egui::CursorIcon::PointingHand);
        });
    });

    let mut edits = RowEdits::default();
    {
        let draft = context
            .drafts
            .entry(id)
            .or_insert_with(|| NodeDraft::of(node));
        if draft.position == node.position {
            // The row shows what the model holds: nothing is in flight, so this is the
            // state the row was taken from, and the next model change is followed.
            draft.source = node.clone();
        } else if draft.source != *node {
            // Something else moved the node - an undo, or another command - and the row
            // is not holding an edit of its own for it: follow the model.
            *draft = NodeDraft::of(node);
        }
        // Otherwise the row holds an edit the model has not taken yet (the gesture being
        // typed or dragged, or a command still on its way to the dispatcher) and it must
        // be left alone - refreshing it here is what used to undo every typed value.

        for axis_index in 0..3 {
            let cell = Cell {
                node: id,
                axis: axis_index,
            };
            let is_picked = context.selection.contains(&cell);
            let colors = context.colors;
            let mut value_response = None;
            let mut written = 0.0;
            let (_, cell_response) = row.col(|ui| {
                if is_picked {
                    picked_cell_style(ui, colors);
                }
                let mut value = from_metres(unit, axis(draft.position, axis_index));
                // The field hugs its value, like the `Size` field of the `Nodes` frame, so
                // a picked cell lights a plate around the number instead of the whole cell.
                // A click anywhere else in the cell still starts the edit: the cell is
                // clickable and focuses the field (`request_focus` below).
                let response = ui.add(number(&mut value));
                // The field is the widget under the pointer over a number; the cell around it
                // is the one under the pointer in its padding (see below).
                hovered |= response.hovered();
                written = to_metres(unit, value);
                set_axis(&mut draft.position, axis_index, written);
                value_response = Some(response);
            });
            hovered |= cell_response.hovered();
            let Some(response) = value_response else {
                continue;
            };
            // A click in the padding of the cell edits it as well, the way a spreadsheet
            // cell does - a drag value only covers its own text.
            if cell_response.clicked() {
                response.request_focus();
            }
            if response.clicked() || cell_response.clicked() {
                edits.clicked.push(axis_index);
            }
            if response.drag_stopped() || response.lost_focus() {
                edits.committed.push((axis_index, written));
            }
        }

        let (_, delete_response) = row.col(|ui| {
            let delete = ui.add(egui::Button::new("×").small());
            hovered |= delete.hovered();
            if delete.clicked() {
                context.commands.push(format!("model node delete {id}"));
            }
            delete.on_hover_text(t.button_delete);
        });
        hovered |= delete_response.hovered();
    }

    for axis_index in edits.clicked {
        let cell = Cell {
            node: id,
            axis: axis_index,
        };
        toggle_cell(context.selection, cell, context.additive);
    }

    for (axis_index, value) in edits.committed {
        let cell = Cell {
            node: id,
            axis: axis_index,
        };
        // A gesture that ends without changing the value - a click that only moves the
        // focus from one cell to the next - is not an edit: nothing to record, and
        // nothing to fill.
        let changed = context.drafts.get(&id).is_some_and(|draft| {
            axis(draft.position, axis_index) != axis(draft.source.position, axis_index)
        });
        if !changed {
            continue;
        }
        let lines = filled_column(
            cell,
            value,
            context.unit,
            context.model,
            context.selection,
            context.selected,
            context.drafts,
        );
        context.commands.extend(lines);
    }

    // Report the row the pointer is over now: its band is painted on the next pass.
    if hovered {
        *context.next_hovered = Some(id);
    }
}

/// The last row of the sheet: the coordinates of the next node and the button that adds
/// it, so the sheet has its "new row" where a spreadsheet keeps one.
fn add_row(
    row: &mut TableRow<'_, '_>,
    add_at: &mut DVec3,
    unit: LengthUnit,
    commands: &mut Vec<String>,
    t: &Translations,
) {
    row.col(|ui| {
        ui.label("+");
    });
    for index in 0..3 {
        row.col(|ui| {
            let mut value = from_metres(unit, axis(*add_at, index));
            ui.add_sized(ui.available_size(), number(&mut value));
            set_axis(add_at, index, to_metres(unit, value));
        });
    }
    row.col(|ui| {
        if ui.button(t.button_add).clicked() {
            commands.push(add_command(*add_at, unit));
        }
    });
}

/// Adds `cell` to the selection, or drops it when it is already picked.
///
/// A click without `Ctrl`/`Shift` replaces the selection - unless it lands on a cell that
/// is already picked, which keeps the picked set so the user can click into one of them to
/// type the fill; with the modifier the click is a toggle.
fn toggle_cell(selection: &mut Vec<Cell>, cell: Cell, additive: bool) {
    match (selection.contains(&cell), additive) {
        // A plain click on a picked cell keeps the selection it belongs to.
        (true, false) => {}
        (true, true) => selection.retain(|other| *other != cell),
        (false, true) => selection.push(cell),
        (false, false) => {
            selection.clear();
            selection.push(cell);
        }
    }
}

/// Writes the value committed in `cell` where it belongs, and returns one `model node move`
/// line per node it moves, in the order the targets were collected.
///
/// Two rules fill a column, and they can name the same node - so every node is written
/// **once**, with one line like a single-cell move:
///
/// - every **picked cell** of the sheet takes the value in *its own* column - the
///   spreadsheet fill, whatever node a row holds;
/// - every node **selected in the 3D view** takes the value of the *edited* column when the
///   edited row is one of them, keeping its own other coordinates: the selection is the
///   subject of the edit, so typing one `x` sets that `x` on all of them.
///
/// The model decides which nodes still have to move: a node it already holds the value of is
/// left alone, so a fill over a mixed selection only touches the nodes it really moves.
fn filled_column(
    cell: Cell,
    value: f64,
    unit: LengthUnit,
    model: &Model,
    picks: &[Cell],
    selected: &Selection,
    drafts: &mut HashMap<NodeId, NodeDraft>,
) -> Vec<String> {
    // The writes the fill asks for: a picked cell names its own column, the 3D selection names
    // the column that was edited.
    let mut orders: Vec<(NodeId, usize, f64)> = Vec::new();
    if picks.contains(&cell) {
        orders.extend(
            picks
                .iter()
                .filter(|picked| picked.axis < 3)
                .map(|picked| (picked.node, picked.axis, value)),
        );
    }
    // One selected node is not a fan-out: its own row carries the edit already.
    if selected.node_count() > 1 && selected.contains_node(cell.node) {
        orders.extend(selected.iter_nodes().map(|node| (node, cell.axis, value)));
    }
    if orders.is_empty() {
        orders.push((cell.node, cell.axis, value));
    }

    // Where every target ends up: a node named twice (a picked cell of one column and the
    // selection of another) still gets one position, so one line.
    let mut targets: Vec<(NodeId, DVec3)> = Vec::new();
    for (node, axis_index, value) in orders {
        let index = match targets.iter().position(|(target, _)| *target == node) {
            Some(index) => index,
            None => {
                let Some(position) = start_of(node, model, drafts) else {
                    // The node was deleted while its row was on the screen.
                    continue;
                };
                targets.push((node, position));
                targets.len().saturating_sub(1)
            }
        };
        if let Some((_, position)) = targets.get_mut(index) {
            set_axis(position, axis_index, value);
        }
    }

    let mut lines = Vec::new();
    for (node, position) in targets {
        // The row shows what its line is about to write, while its source keeps the model's
        // position: that is what stops a row from being refreshed back mid-command.
        if let Some(draft) = drafts.get_mut(&node) {
            draft.position = position;
        }
        let unmoved = model
            .node(node)
            .is_some_and(|current| current.position == position);
        if unmoved {
            continue;
        }
        lines.push(move_command(node, position, unit));
    }
    lines
}

/// The position a fill starts `node` from: the value its row is holding while that edit is on
/// its way to the model, and the model's own position otherwise.
///
/// A draft that is *not* in flight is deliberately ignored - a row scrolled out of view holds
/// a draft that can be any age, and a stale position would undo whatever moved the node
/// meanwhile.
fn start_of(node: NodeId, model: &Model, drafts: &HashMap<NodeId, NodeDraft>) -> Option<DVec3> {
    match drafts.get(&node) {
        Some(draft) if draft.position != draft.source.position => Some(draft.position),
        _ => model.node(node).map(|found| found.position),
    }
}

/// A coordinate cell: a drag value in the project unit, no prefix (the header row names
/// the column).
fn number(value: &mut f64) -> egui::DragValue<'_> {
    egui::DragValue::new(value).speed(0.01).max_decimals(6)
}

/// Dresses the field of a picked cell the way this panel paints a **highlighted** control -
/// the rounded plate, its ring and the content inside it - so picking a cell changes only
/// the look of the field and never its content.
///
/// The plate is the **highlighted** surface colour of the scheme (the background of a
/// chosen thing), ringed and lettered with the foregrounds derived from *that* surface, so
/// it stays readable whatever colour the user picks. `inactive` is dressed as well: a field
/// whose pointer is elsewhere is `inactive`, and the highlight has to stay put.
///
/// The table's own `selected` row flag cannot do this: `egui_extras` paints a flat
/// rectangle over the whole cell and forces its text to `selection.stroke.color`, which is
/// how a picked value used to disappear.
fn picked_cell_style(ui: &mut egui::Ui, colors: GuiColors) {
    let surface = colors.background_highlighted;
    let foregrounds = chrome::foregrounds(surface);
    let mut picked = ui.style().visuals.widgets.hovered;
    picked.weak_bg_fill = surface;
    picked.bg_fill = surface;
    picked.bg_stroke = egui::Stroke::new(1.0, foregrounds.hovered);
    let widgets = &mut ui.style_mut().visuals.widgets;
    widgets.inactive = picked;
    widgets.hovered = picked;
    ui.visuals_mut().override_text_color = Some(foregrounds.strong);
}

/// The line that moves `id` to `position`, in the project unit.
fn move_command(id: NodeId, position: DVec3, unit: LengthUnit) -> String {
    format!(
        "model node move {} {} {} {}",
        id,
        format_length(unit, position.x),
        format_length(unit, position.y),
        format_length(unit, position.z)
    )
}

/// The line that creates a node at `position`, in the project unit.
fn add_command(position: DVec3, unit: LengthUnit) -> String {
    format!(
        "model node add {} {} {}",
        format_length(unit, position.x),
        format_length(unit, position.y),
        format_length(unit, position.z)
    )
}

/// One coordinate of `position`, by index: `x`, `y` then `z`.
fn axis(position: DVec3, index: usize) -> f64 {
    match index {
        0 => position.x,
        1 => position.y,
        _ => position.z,
    }
}

/// Writes one coordinate of `position`, by index.
fn set_axis(position: &mut DVec3, index: usize, value: f64) {
    match index {
        0 => position.x = value,
        1 => position.y = value,
        _ => position.z = value,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::settings::NODE_TABLE_WIDTH_DEFAULT;
    use crate::model::ModelEdit;
    use crate::model::units::from_metres;

    /// A model holding one node per `(id, x)` pair, all on the ground plane.
    fn model_with(nodes: &[(u64, f64)]) -> Model {
        let mut model = Model::default();
        for (id, x) in nodes {
            model
                .apply(&ModelEdit::Add(Node::new(
                    NodeId::new(*id),
                    DVec3::new(*x, 0.0, 0.0),
                )))
                .unwrap();
        }
        model
    }

    /// One headless pass of the panel: the captions it painted and the lines it queued.
    fn pass(model: &Model, units: UnitSettings) -> (Vec<String>, Vec<String>) {
        let ctx = egui::Context::default();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900.0, 600.0));
        let input = egui::RawInput {
            screen_rect: Some(screen),
            ..Default::default()
        };
        let t = Language::default().translations();
        let mut drafts = HashMap::new();
        let mut selection = Vec::new();
        let mut add_at = DVec3::ZERO;
        let mut commands = Vec::new();
        let nothing = Selection::default();
        let mut hovered_row = None;
        let mut output = ctx.run_ui(input, |ui| {
            let mut data = TableData {
                model,
                units,
                selected: &nothing,
                hovered_row: &mut hovered_row,
                add_at: &mut add_at,
                drafts: &mut drafts,
                selection: &mut selection,
                t,
                colors: GuiColors::default(),
                commands: &mut commands,
            };
            let _ = draw_node_table(
                ui.ctx(),
                NodeTableLayout::default(),
                FontSettings::default(),
                None,
                screen,
                false,
                &mut data,
            );
        });
        // The delta belongs to a renderer this test does not have.
        output.textures_delta.clear();
        let captions = output
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text) => Some(text.galley.text().to_owned()),
                _ => None,
            })
            .collect();
        (captions, commands)
    }

    #[test]
    fn the_table_lists_every_node_under_a_header_row() {
        let model = model_with(&[(1, 1.0), (2, 2.5)]);
        let t = Language::default().translations();
        let (captions, commands) = pass(&model, UnitSettings::default());

        // The title, then the columns of the spreadsheet.
        assert!(
            captions.iter().any(|text| text == t.sidebar_frame_nodes),
            "the panel has no title: {captions:?}"
        );
        for header in ["#", "x", "y", "z"] {
            assert!(
                captions.iter().any(|text| text == header),
                "no `{header}` column in {captions:?}"
            );
        }
        // One row per node - the model's own number, with no decoration - and the
        // coordinates of each.
        for id in 1..=2 {
            assert!(
                captions.iter().any(|text| text == &id.to_string()),
                "node {id} is not listed in {captions:?}"
            );
            assert!(
                !captions.iter().any(|text| text == &format!("#{id}")),
                "the id is still decorated in {captions:?}"
            );
        }
        let printed = |expected: f64| {
            captions
                .iter()
                .filter_map(|text| text.parse::<f64>().ok())
                .any(|value| (value - expected).abs() < 1e-9)
        };
        assert!(
            printed(1.0) && printed(2.5),
            "no coordinate cell in {captions:?}"
        );

        // Nothing was clicked, so nothing is queued.
        assert!(commands.is_empty(), "{commands:?}");
    }

    #[test]
    fn the_add_row_is_the_last_row_of_the_sheet() {
        // It used to hang under the well, on the panel surface; it is the sheet's last
        // row now, so its captions are painted *inside* the well, below the node rows.
        let model = model_with(&[(1, 1.0)]);
        let (well, painted) = painted_text(&model);
        let well = well.expect("the well painted no rect");
        let at = |text: &str| {
            painted
                .iter()
                .find(|(caption, _)| caption == text.trim())
                .map(|(_, pos)| *pos)
                .unwrap_or_else(|| panic!("`{text}` is not painted: {painted:?}"))
        };

        let plus = at("+");
        let add = at(Language::default().translations().button_add);
        for (text, pos) in [("+", plus), ("Add", add)] {
            assert!(
                well.contains(pos),
                "`{text}` is painted outside the sheet at {pos:?} (well {well:?})"
            );
        }
        // ... and below the row of the node it adds the next one after.
        let first = at("1");
        assert!(
            plus.y > first.y,
            "the add row is above the node rows: {plus:?} vs {first:?}"
        );
    }

    #[test]
    fn the_header_is_centred_over_its_column() {
        let model = model_with(&[(1, 1.0)]);
        let (_, painted) = painted_text(&model);
        let at = |text: &str| {
            painted
                .iter()
                .find(|(caption, _)| caption == text)
                .map(|(_, pos)| *pos)
                .unwrap_or_else(|| panic!("`{text}` is not painted: {painted:?}"))
        };

        // The id header and the id it heads are both centred, so they share an x.
        assert!(
            (at("#").x - at("1").x).abs() < 1.0,
            "the `#` header is not centred over the ids: {:?} vs {:?}",
            at("#"),
            at("1")
        );
        // A coordinate header is centred too, so it sits right of the value, which starts
        // at the left edge of its cell.
        assert!(
            at("x").x > at("1.00").x,
            "the `x` header is not centred: {:?} vs {:?}",
            at("x"),
            at("1.00")
        );
    }

    /// The well's rect and every caption painted, with where it was painted.
    fn painted_text(model: &Model) -> (Option<egui::Rect>, Vec<(String, egui::Pos2)>) {
        let ctx = egui::Context::default();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900.0, 600.0));
        let input = egui::RawInput {
            screen_rect: Some(screen),
            ..Default::default()
        };
        let t = Language::default().translations();
        let mut drafts = HashMap::new();
        let mut selection = Vec::new();
        let mut add_at = DVec3::ZERO;
        let mut commands = Vec::new();
        let nothing = Selection::default();
        let mut hovered_row = None;
        let mut output = ctx.run_ui(input, |ui| {
            let mut data = TableData {
                model,
                units: UnitSettings::default(),
                selected: &nothing,
                hovered_row: &mut hovered_row,
                add_at: &mut add_at,
                drafts: &mut drafts,
                selection: &mut selection,
                t,
                colors: GuiColors::default(),
                commands: &mut commands,
            };
            let _ = draw_node_table(
                ui.ctx(),
                NodeTableLayout::default(),
                FontSettings::default(),
                None,
                screen,
                false,
                &mut data,
            );
        });
        output.textures_delta.clear();

        let surface = GuiColors::default().background_intermediate;
        let mut well = None;
        let mut painted = Vec::new();
        for clipped in &output.shapes {
            match &clipped.shape {
                egui::Shape::Rect(rect) if rect.fill == surface => {
                    well.get_or_insert(rect.rect);
                }
                egui::Shape::Text(text) => {
                    painted.push((text.galley.text().to_owned(), text.pos));
                }
                _ => {}
            }
        }
        (well, painted)
    }

    #[test]
    fn a_plain_click_replaces_the_selection_and_the_modifier_toggles() {
        let first = Cell {
            node: NodeId::new(1),
            axis: 0,
        };
        let second = Cell {
            node: NodeId::new(2),
            axis: 0,
        };
        let mut selection = Vec::new();

        // A plain click on an unpicked cell picks that cell alone.
        toggle_cell(&mut selection, first, false);
        assert_eq!(selection, [first]);
        toggle_cell(&mut selection, second, false);
        assert_eq!(
            selection,
            [second],
            "a plain click must replace the selection"
        );

        // `Ctrl`/`Shift` adds, and drops what is already picked.
        toggle_cell(&mut selection, first, true);
        assert_eq!(selection, [second, first]);
        toggle_cell(&mut selection, second, true);
        assert_eq!(selection, [first]);
        // A plain click on a picked cell keeps the whole selection, so it can be clicked
        // into to type the fill.
        toggle_cell(&mut selection, second, true);
        assert_eq!(selection, [first, second]);
        toggle_cell(&mut selection, first, false);
        assert_eq!(selection, [first, second]);
    }

    /// State of the headless pointer/keyboard simulation of the sheet.
    struct Sheet {
        ctx: egui::Context,
        viewport: egui::Rect,
        model: Model,
        drafts: HashMap<NodeId, NodeDraft>,
        selection: Vec<Cell>,
        /// The nodes selected in the 3D view, whose rows the sheet chooses.
        selected: Selection,
        /// The node whose row the pointer was over in the last pass.
        hovered_row: Option<NodeId>,
        /// The chrome colours the pass is drawn with.
        colors: GuiColors,
        /// Every line the pass queued, over the whole simulation.
        commands: Vec<String>,
        /// Every caption painted in the last pass, with where it was painted.
        captions: Vec<(String, egui::Pos2)>,
        /// Every glyph painted in the last pass, with the colour it was painted in.
        glyphs: Vec<(String, egui::Color32)>,
        /// The rounded plate of a picked cell, from the last pass.
        pill: Option<(egui::Rect, egui::CornerRadius)>,
        /// The filled bands of the last pass - the chosen rows.
        bands: Vec<egui::Rect>,
        /// The bands of the row under the pointer, from the last pass.
        hover_bands: Vec<egui::Rect>,
    }

    impl Sheet {
        fn new(model: Model) -> Self {
            Self {
                ctx: egui::Context::default(),
                viewport: egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900.0, 600.0)),
                model,
                drafts: HashMap::new(),
                selection: Vec::new(),
                selected: Selection::default(),
                hovered_row: None,
                colors: GuiColors::default(),
                commands: Vec::new(),
                captions: Vec::new(),
                glyphs: Vec::new(),
                pill: None,
                bands: Vec::new(),
                hover_bands: Vec::new(),
            }
        }

        /// One frame of the panel, with `events` as its input.
        fn frame(&mut self, events: Vec<egui::Event>) {
            let input = egui::RawInput {
                screen_rect: Some(self.viewport),
                events,
                focused: true,
                ..Default::default()
            };
            let viewport = self.viewport;
            let model = &self.model;
            let drafts = &mut self.drafts;
            let selection = &mut self.selection;
            let selected = &self.selected;
            let hovered_row = &mut self.hovered_row;
            let colors = self.colors;
            let t = Language::English.translations();
            let mut add_at = DVec3::ZERO;
            let mut commands = Vec::new();
            let mut captions = Vec::new();
            let mut output = self.ctx.run_ui(input, |ui| {
                let mut data = TableData {
                    model,
                    units: UnitSettings::default(),
                    selected,
                    hovered_row,
                    add_at: &mut add_at,
                    drafts,
                    selection,
                    t,
                    colors,
                    commands: &mut commands,
                };
                let _ = draw_node_table(
                    ui.ctx(),
                    NodeTableLayout::default(),
                    FontSettings::default(),
                    None,
                    viewport,
                    false,
                    &mut data,
                );
            });
            output.textures_delta.clear();
            let mut glyphs = Vec::new();
            let mut pill = None;
            let mut bands = Vec::new();
            let mut hover_bands = Vec::new();
            let highlight = colors.background_highlighted;
            let hover = highlight.gamma_multiply(HOVER_ALPHA);
            for clipped in &output.shapes {
                match &clipped.shape {
                    egui::Shape::Text(text) => {
                        captions.push((text.galley.text().to_owned(), text.pos));
                        for section in &text.galley.job.sections {
                            // A galley built by a widget carries `PLACEHOLDER` until it is
                            // painted, and the colour that reaches the screen is the fallback -
                            // so that is the one a test has to read.
                            let explicit = (section.format.color != egui::Color32::PLACEHOLDER)
                                .then_some(section.format.color);
                            let color = text
                                .override_text_color
                                .or(explicit)
                                .unwrap_or(text.fallback_color);
                            glyphs.push((text.galley.text().to_owned(), color));
                        }
                    }
                    egui::Shape::Rect(rect) if rect.fill == highlight => {
                        bands.push(rect.rect);
                        pill.get_or_insert((rect.rect, rect.corner_radius));
                    }
                    egui::Shape::Rect(rect) if rect.fill == hover => hover_bands.push(rect.rect),
                    _ => {}
                }
            }
            self.captions = captions;
            self.glyphs = glyphs;
            self.pill = pill;
            self.bands = bands;
            self.hover_bands = hover_bands;
            self.commands.extend(commands);
        }

        /// A point inside the cell that paints `value`.
        fn cell(&self, value: &str) -> egui::Pos2 {
            let (_, pos) = self
                .captions
                .iter()
                .find(|(text, _)| text == value)
                .unwrap_or_else(|| panic!("`{value}` is not painted: {:?}", self.captions));
            *pos + egui::vec2(6.0, 6.0)
        }

        /// One click, with `Ctrl` held when `ctrl` is set.
        fn click(&mut self, pos: egui::Pos2, ctrl: bool) {
            let modifiers = egui::Modifiers {
                ctrl,
                command: ctrl,
                ..Default::default()
            };
            self.frame(vec![egui::Event::ModifiersChanged(modifiers), moved(pos)]);
            self.frame(vec![click_at(pos, true, modifiers)]);
            self.frame(vec![click_at(pos, false, modifiers)]);
            // The click is resolved on the frame after the release in egui's immediate
            // mode, so the modifier is still held there.
            self.frame(Vec::new());
            self.frame(vec![egui::Event::ModifiersChanged(
                egui::Modifiers::default(),
            )]);
        }

        /// A click on the id cell of `id`, with `Shift` held when `shift` is set.
        fn click_id(&mut self, id: u64, shift: bool) {
            let pos = self.cell(&id.to_string());
            let modifiers = egui::Modifiers {
                shift,
                ..Default::default()
            };
            self.frame(vec![egui::Event::ModifiersChanged(modifiers), moved(pos)]);
            self.frame(vec![click_at(pos, true, modifiers)]);
            self.frame(vec![click_at(pos, false, modifiers)]);
            // The click is resolved on the frame after the release in egui's immediate mode.
            self.frame(Vec::new());
            self.frame(vec![egui::Event::ModifiersChanged(
                egui::Modifiers::default(),
            )]);
        }

        /// Types `text` into the focused cell and commits it with `Enter`.
        fn type_value(&mut self, text: &str) {
            self.frame(vec![egui::Event::Text(text.to_owned())]);
            for pressed in [true, false] {
                self.frame(vec![egui::Event::Key {
                    key: egui::Key::Enter,
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers: egui::Modifiers::default(),
                }]);
            }
            self.frame(Vec::new());
        }

        /// The `x` of `id` as the draft holds it, in metres.
        fn x_of(&self, id: u64) -> Option<f64> {
            self.drafts
                .get(&NodeId::new(id))
                .map(|draft| draft.position.x)
        }
    }

    /// A primary-button event at `pos`, with `modifiers` held.
    fn click_at(pos: egui::Pos2, pressed: bool, modifiers: egui::Modifiers) -> egui::Event {
        egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers,
        }
    }

    #[test]
    fn clicking_a_node_id_selects_it_in_both_views_and_shift_adds_to_the_selection() {
        let mut sheet = Sheet::new(model_with(&[(1, 1.0), (2, 2.5), (3, 4.0)]));
        // The sheet lays itself out on the first pass.
        sheet.frame(Vec::new());

        // A click on the id replaces the selection with that node alone. The line is the one
        // the bus takes, so the ring in the 3D view and the chosen row here follow it together.
        sheet.click_id(2, false);
        assert_eq!(sheet.commands, ["select node 2"]);
        // The id is a selection handle, not an edit: no cell was picked and nothing moved.
        assert!(sheet.selection.is_empty(), "{:?}", sheet.selection);

        // `Shift` adds it - or drops it when it is already in, which is what the toggle says.
        sheet.click_id(3, true);
        assert_eq!(sheet.commands, ["select node 2", "select node 3 toggle"]);
    }

    /// The colour the sheet painted the text `glyph` with.
    fn glyph_colour(sheet: &Sheet, glyph: &str) -> egui::Color32 {
        sheet
            .glyphs
            .iter()
            .find(|(text, _)| text == glyph)
            .map(|(_, color)| *color)
            .unwrap_or_else(|| panic!("`{glyph}` is not painted: {:?}", sheet.glyphs))
    }

    #[test]
    fn hovering_a_row_lights_its_band_and_leaves_the_id_lettering_alone() {
        let colors = GuiColors::default();
        let mut sheet = Sheet::new(model_with(&[(1, 1.0), (2, 2.5)]));
        // The sheet lays itself out on the first pass.
        sheet.frame(Vec::new());
        sheet.frame(Vec::new());

        // At rest no row is lit, and the id carries the panel's own text colour.
        assert!(sheet.hover_bands.is_empty(), "{:?}", sheet.hover_bands);
        let resting = glyph_colour(&sheet, "2");

        // Pointing at the id cell lights the **band** of that row: one fill per column. egui
        // hit-tests against the last pass and the sheet keeps the hovered row for the *next*
        // one, so the band appears two passes after the pointer arrives.
        let at = sheet.cell("2");
        sheet.frame(vec![moved(at)]);
        sheet.frame(Vec::new());
        sheet.frame(Vec::new());
        assert_eq!(sheet.hover_bands.len(), COLUMNS, "{:?}", sheet.hover_bands);
        let mut tops: Vec<i32> = sheet
            .hover_bands
            .iter()
            .map(|band| band.min.y.round() as i32)
            .collect();
        tops.sort_unstable();
        tops.dedup();
        assert_eq!(tops.len(), 1, "the lit cells are not one row");

        // ... and the id keeps its letters. `widgets.hovered/active.fg_stroke` carries the
        // **drag edge colour** (the panel paints its resizable edge with it), and a control
        // that lettered itself with it would flash that colour under the pointer.
        assert_eq!(glyph_colour(&sheet, "2"), resting);
        assert_ne!(glyph_colour(&sheet, "2"), colors.drag_edge);
    }

    #[test]
    fn a_node_selected_in_the_3d_view_is_chosen_in_the_sheet() {
        let mut sheet = Sheet::new(model_with(&[(1, 1.0), (2, 2.5), (3, 4.0)]));
        // The sheet lays itself out on the first pass.
        sheet.frame(Vec::new());

        // Nothing selected in the 3D view: no row is chosen.
        assert!(sheet.bands.is_empty(), "a row is chosen: {:?}", sheet.bands);

        // The viewport selects the first and the last node: their rows take the highlighted
        // surface, and the one the viewport left out keeps the plain sheet.
        sheet.selected.replace(
            [NodeId::new(1), NodeId::new(3)].into_iter().collect(),
            Default::default(),
        );
        sheet.frame(Vec::new());
        assert!(!sheet.bands.is_empty(), "no row was chosen");

        // One band per column of each chosen row - the whole line, cell by cell - so two
        // chosen rows paint twice the columns.
        assert_eq!(sheet.bands.len(), 2 * COLUMNS, "{:?}", sheet.bands);
        let mut tops: Vec<i32> = sheet
            .bands
            .iter()
            .map(|band| band.min.y.round() as i32)
            .collect();
        tops.sort_unstable();
        tops.dedup();
        assert_eq!(tops.len(), 2, "the chosen rows are not two: {tops:?}");
        // ... and they are more than one row apart, so the node between them is the one the
        // viewport left out: had its row been chosen too, a third top would sit between the
        // two.
        let gap = (tops[1] - tops[0]) as f32;
        assert!(
            gap > 1.5 * ROW_HEIGHT,
            "the chosen rows are only {gap} points apart, so they are adjacent"
        );
    }

    #[test]
    fn a_value_typed_into_a_picked_cell_fills_the_picked_cells() {
        let model = model_with(&[(1, 1.0), (2, 2.0)]);
        let mut sheet = Sheet::new(model);
        sheet.frame(Vec::new());
        sheet.frame(Vec::new());
        let first = sheet.cell("1.00");
        let second = sheet.cell("2.00");

        // Pick both `x` cells with `Ctrl`.
        sheet.click(first, true);
        sheet.click(second, true);
        assert_eq!(
            sheet.selection.len(),
            2,
            "the two cells are not picked: {:?}",
            sheet.selection
        );
        assert!(
            sheet.commands.is_empty(),
            "picking a cell must not move anything: {:?}",
            sheet.commands
        );

        // Click one of them again: the selection has to survive so a value can be typed.
        sheet.click(first, false);
        assert_eq!(
            sheet.selection.len(),
            2,
            "a plain click dropped the picked cells"
        );

        sheet.type_value("7");
        assert_eq!(sheet.x_of(1), Some(7.0), "the typed cell is not 7");
        assert_eq!(
            sheet.x_of(2),
            Some(7.0),
            "the picked cell did not take the fill"
        );
        for line in ["model node move 1 7 0 0", "model node move 2 7 0 0"] {
            assert!(
                sheet.commands.iter().any(|queued| queued == line),
                "`{line}` is missing from {:?}",
                sheet.commands
            );
        }
    }

    #[test]
    fn a_value_typed_into_a_selected_row_moves_every_selected_node() {
        let mut sheet = Sheet::new(model_with(&[(1, 1.0), (2, 2.0), (3, 3.0)]));
        // The 3D view selected the first and the last node; node 2 was left out.
        sheet.selected.replace(
            [NodeId::new(1), NodeId::new(3)].into_iter().collect(),
            Default::default(),
        );
        sheet.frame(Vec::new());
        sheet.frame(Vec::new());

        // Type into the `x` of one of the selected rows.
        let first = sheet.cell("1.00");
        sheet.click(first, false);
        sheet.type_value("7");

        assert_eq!(sheet.x_of(1), Some(7.0), "the typed cell is not 7");
        assert_eq!(
            sheet.x_of(3),
            Some(7.0),
            "the rest of the selection did not take the value: {:?}",
            sheet.commands
        );
        assert_eq!(
            sheet.x_of(2),
            Some(2.0),
            "a node that is not selected moved"
        );
        for line in ["model node move 1 7 0 0", "model node move 3 7 0 0"] {
            assert!(
                sheet.commands.iter().any(|queued| queued == line),
                "`{line}` is missing from {:?}",
                sheet.commands
            );
        }
        assert!(
            !sheet
                .commands
                .iter()
                .any(|queued| queued == "model node move 2 7 0 0"),
            "the node outside the selection moved: {:?}",
            sheet.commands
        );
    }

    #[test]
    fn a_picked_cell_lights_up_its_field_and_keeps_its_value() {
        // A light highlighted surface: the plate has to letter itself with a *derived*
        // foreground, or the picked value would be white on white.
        let colors = GuiColors {
            background_highlighted: egui::Color32::from_rgb(0xF0, 0xF0, 0xF0),
            ..GuiColors::default()
        };
        let mut sheet = Sheet::new(model_with(&[(1, 1.0), (2, 2.0)]));
        sheet.colors = colors;
        sheet.frame(Vec::new());
        sheet.frame(Vec::new());
        assert!(
            sheet.pill.is_none(),
            "a cell is lit before anything is picked"
        );

        // Pick the `x` of the first node, then the `x` of the second one: the first cell
        // is left without the focus, so what it paints is the picked look.
        let first = sheet.cell("1.00");
        sheet.click(first, false);
        let second = sheet.cell("2.00");
        sheet.click(second, true);

        // Picking a cell is a look, never a content change: the values stay painted.
        for value in ["1.00", "2.00"] {
            assert!(
                sheet.captions.iter().any(|(text, _)| text == value),
                "the picked value `{value}` disappeared: {:?}",
                sheet.captions
            );
        }
        let (pill, corners) = sheet.pill.expect("the picked cell is not lit");
        assert!(
            pill.contains(first),
            "the plate {pill:?} is not around the field at {first:?}"
        );
        // The plate wraps the field, not the cell itself.
        assert!(
            pill.width() < COORDINATE_WIDTH,
            "the plate covers the whole column: {pill:?}"
        );
        assert!(
            pill.height() <= ROW_HEIGHT,
            "the plate is taller than the row: {pill:?}"
        );
        assert!(
            corners != egui::CornerRadius::ZERO,
            "the plate is square, not rounded"
        );
        // The value keeps its own surface's foreground - a dark one on the light plate.
        let lettering = chrome::foregrounds(colors.background_highlighted).strong;
        assert!(
            sheet.glyphs.contains(&("1.00".to_owned(), lettering)),
            "the picked value is not lettered for its plate ({lettering:?}): {:?}",
            sheet.glyphs
        );

        // A click in the padding of the cell - clear of the plate - edits it as well: the
        // cell itself is clickable and focuses the field.
        // A click in the padding of the cell - clear of the plate - edits it as well: the
        // cell itself is clickable and focuses the field.
        let padding = first + egui::vec2(30.0, 0.0);
        assert!(
            !pill.contains(padding),
            "the padding point {padding:?} is on the plate {pill:?}"
        );
        sheet.click(padding, false);
        assert!(
            sheet.selection.contains(&Cell {
                node: NodeId::new(1),
                axis: 0
            }),
            "a click in the padding of a cell does not pick it: {:?}",
            sheet.selection
        );
        sheet.type_value("9");
        assert_eq!(
            sheet.x_of(1),
            Some(9.0),
            "a click in the padding of a cell does not start its edit"
        );
    }

    #[test]
    fn a_value_entered_in_a_picked_cell_fills_every_picked_cell() {
        let model = model_with(&[(1, 1.0), (2, 2.0)]);
        let mut drafts: HashMap<NodeId, NodeDraft> = HashMap::new();
        for node in model.nodes() {
            drafts.insert(node.id, NodeDraft::of(node));
        }
        let nothing = Selection::default();
        // The `x` cells of both nodes, plus the `y` cell of the first one.
        let first = Cell {
            node: NodeId::new(1),
            axis: 0,
        };
        let picks = [
            first,
            Cell {
                node: NodeId::new(2),
                axis: 0,
            },
            Cell {
                node: NodeId::new(1),
                axis: 1,
            },
        ];
        // The row of the first node carries the value the field wrote, like a live DragValue.
        if let Some(draft) = drafts.get_mut(&NodeId::new(1)) {
            draft.position.x = 5.0;
        }

        let lines = filled_column(
            first,
            5.0,
            LengthUnit::Meter,
            &model,
            &picks,
            &nothing,
            &mut drafts,
        );
        assert_eq!(
            lines,
            ["model node move 1 5 5 0", "model node move 2 5 0 0"],
            "a fill is one line per node it moved"
        );
        // The drafts hold the fill. Their sources keep the model value on purpose: a row
        // that treated its own command as a change of the model would undo the fill on
        // the next frame, which is exactly the bug this rule exists for.
        for id in [1, 2] {
            let draft = &drafts[&NodeId::new(id)];
            assert_eq!(draft.position.x, 5.0);
            assert_eq!(draft.source.position.x, id as f64);
        }
        assert_eq!(drafts[&NodeId::new(1)].position.y, 5.0, "y was picked");
        assert_eq!(drafts[&NodeId::new(2)].position.y, 0.0, "y was not picked");

        // Once the model has taken the fill, the same fill has nothing left to do.
        let mut taken = Model::default();
        for (id, position) in [
            (1, DVec3::new(5.0, 5.0, 0.0)),
            (2, DVec3::new(5.0, 0.0, 0.0)),
        ] {
            taken
                .apply(&ModelEdit::Add(Node::new(NodeId::new(id), position)))
                .expect("the test model takes a node");
        }
        let mut settled = drafts.clone();
        for (id, draft) in settled.iter_mut() {
            draft.source = Node::new(*id, draft.position);
        }
        assert!(
            filled_column(
                first,
                5.0,
                LengthUnit::Meter,
                &taken,
                &picks,
                &nothing,
                &mut settled
            )
            .is_empty()
        );
        // The unit applies: the same metre reads as 1000 in a project in millimetres.
        let mut fresh: HashMap<NodeId, NodeDraft> = model
            .nodes()
            .map(|node| (node.id, NodeDraft::of(node)))
            .collect();
        let lines = filled_column(
            first,
            to_metres(LengthUnit::Millimeter, 1000.0),
            LengthUnit::Millimeter,
            &model,
            &picks,
            &nothing,
            &mut fresh,
        );
        assert_eq!(
            lines,
            [
                "model node move 1 1000 1000 0",
                "model node move 2 1000 0 0"
            ]
        );
    }

    #[test]
    fn every_selected_node_takes_the_value_typed_into_a_selected_row() {
        let mut model = Model::default();
        for (id, position) in [
            (1, DVec3::new(1.0, 0.0, 0.0)),
            (2, DVec3::new(2.0, 2.5, 0.0)),
            (3, DVec3::new(3.0, 0.0, -4.0)),
            (4, DVec3::new(7.0, 9.0, 0.0)),
        ] {
            model
                .apply(&ModelEdit::Add(Node::new(NodeId::new(id), position)))
                .expect("the test model takes a node");
        }
        let fresh = || -> HashMap<NodeId, NodeDraft> {
            model
                .nodes()
                .map(|node| (node.id, NodeDraft::of(node)))
                .collect()
        };
        // Nodes 1, 2 and 4 are selected in the 3D view; node 3 is not.
        let mut selected = Selection::default();
        selected.replace(
            [NodeId::new(1), NodeId::new(2), NodeId::new(4)]
                .into_iter()
                .collect(),
            Default::default(),
        );
        let mut drafts = fresh();
        let edited = Cell {
            node: NodeId::new(1),
            axis: 0,
        };
        // The field of the edited row has already written the value into its draft.
        if let Some(draft) = drafts.get_mut(&NodeId::new(1)) {
            draft.position.x = 7.0;
        }

        let lines = filled_column(
            edited,
            7.0,
            LengthUnit::Meter,
            &model,
            &[],
            &selected,
            &mut drafts,
        );
        // One line per selected node, each keeping its own `y` and `z`; node 4 is left out
        // because it already sits at that `x` - the model decides, not the selection.
        assert_eq!(
            lines,
            ["model node move 1 7 0 0", "model node move 2 7 2.5 0"],
            "the typed `x` did not reach the selection"
        );
        assert_eq!(drafts[&NodeId::new(2)].position.x, 7.0);
        assert_eq!(drafts[&NodeId::new(2)].position.y, 2.5, "`y` moved too");
        assert_eq!(
            drafts[&NodeId::new(3)].position.x,
            3.0,
            "an unselected node moved"
        );
    }

    #[test]
    fn a_row_outside_the_selection_edits_only_itself() {
        let mut model = Model::default();
        for (id, position) in [
            (1, DVec3::new(1.0, 0.0, 0.0)),
            (3, DVec3::new(3.0, 0.0, -4.0)),
        ] {
            model
                .apply(&ModelEdit::Add(Node::new(NodeId::new(id), position)))
                .expect("the test model takes a node");
        }
        let fresh = || -> HashMap<NodeId, NodeDraft> {
            model
                .nodes()
                .map(|node| (node.id, NodeDraft::of(node)))
                .collect()
        };
        let mut selected = Selection::default();
        selected.replace([NodeId::new(1)].into_iter().collect(), Default::default());

        // Node 3 is not selected: its `z` moves (typed into its own row) and node 1 stays put.
        let mut drafts = fresh();
        let alone = Cell {
            node: NodeId::new(3),
            axis: 2,
        };
        if let Some(draft) = drafts.get_mut(&NodeId::new(3)) {
            draft.position.z = -5.0;
        }
        let lines = filled_column(
            alone,
            -5.0,
            LengthUnit::Meter,
            &model,
            &[],
            &selected,
            &mut drafts,
        );
        assert_eq!(lines, ["model node move 3 3 0 -5"]);
        assert_eq!(drafts[&NodeId::new(1)].position.z, 0.0);

        // One selected node is not a fan-out either: its own row carries the edit already.
        let mut drafts = fresh();
        let y_of_one = Cell {
            node: NodeId::new(1),
            axis: 1,
        };
        if let Some(draft) = drafts.get_mut(&NodeId::new(1)) {
            draft.position.y = 1.5;
        }
        let lines = filled_column(
            y_of_one,
            1.5,
            LengthUnit::Meter,
            &model,
            &[],
            &selected,
            &mut drafts,
        );
        assert_eq!(lines, ["model node move 1 1 1.5 0"]);
    }

    #[test]
    fn the_cells_read_the_project_unit_and_offer_the_next_node() {
        // A project in millimetres shows one metre as `1000`.
        let model = model_with(&[(1, 1.0)]);
        let units = UnitSettings {
            length: LengthUnit::Millimeter,
            ..UnitSettings::default()
        };
        let (captions, commands) = pass(&model, units);
        let shown = captions
            .iter()
            .filter_map(|text| text.parse::<f64>().ok())
            .any(|value| (value - from_metres(LengthUnit::Millimeter, 1.0)).abs() < 1e-6);
        assert!(shown, "the row is not in millimetres: {captions:?}");
        // The row that creates the next node is always there, with its button.
        assert!(
            captions
                .iter()
                .any(|text| text == Language::default().translations().button_add),
            "the table offers no way to add a node: {captions:?}"
        );
        assert!(commands.is_empty(), "{commands:?}");
    }

    #[test]
    fn the_rows_queue_the_line_the_user_could_type() {
        assert_eq!(
            move_command(
                NodeId::new(3),
                DVec3::new(1.5, -2.0, 0.0),
                LengthUnit::Meter
            ),
            "model node move 3 1.5 -2 0"
        );
        assert_eq!(
            add_command(DVec3::new(1.0, 2.0, 0.0), LengthUnit::Meter),
            "model node add 1 2 0"
        );
        // ... in the project's unit, so a project in millimetres lands where the user
        // typed.
        assert_eq!(
            add_command(DVec3::new(1.0, 0.5, 0.0), LengthUnit::Millimeter),
            "model node add 1000 500 0"
        );
    }

    #[test]
    fn a_coordinate_is_read_and_written_by_index() {
        let mut position = DVec3::new(1.0, 2.0, 3.0);
        assert_eq!(
            [axis(position, 0), axis(position, 1), axis(position, 2)],
            [1.0, 2.0, 3.0]
        );
        for index in 0..3 {
            set_axis(&mut position, index, 9.0 + index as f64);
        }
        assert_eq!(position, DVec3::new(9.0, 10.0, 11.0));
    }

    /// State of the headless drag simulation below.
    struct Harness {
        ctx: egui::Context,
        viewport: egui::Rect,
        /// The layout the app would hold; the edge drag mirrors into it exactly the way
        /// `node_table_panel` does.
        layout: NodeTableLayout,
        /// Width the panel really took in the last pass.
        measured: f32,
        /// Width of the recessed well the grid is painted in, from the paint pass.
        well: f32,
        /// Every colour a glyph of the panel is painted in, from the paint pass.
        text: Vec<egui::Color32>,
        /// The lines the pass queued.
        commands: Vec<String>,
    }

    impl Harness {
        fn new(width: f32) -> Self {
            Self {
                ctx: egui::Context::default(),
                viewport: egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1000.0, 600.0)),
                layout: NodeTableLayout {
                    visible: true,
                    width,
                },
                measured: width,
                well: width,
                text: Vec::new(),
                commands: Vec::new(),
            }
        }

        /// One frame of the app's node table pass: the panel, then the width update.
        fn frame(&mut self, events: Vec<egui::Event>, pointer_down: bool) {
            let input = egui::RawInput {
                screen_rect: Some(self.viewport),
                events,
                ..Default::default()
            };
            let layout = self.layout;
            let viewport = self.viewport;
            let model = Model::default();
            let mut measured = layout.width;
            let mut drafts = HashMap::new();
            let mut selection = Vec::new();
            let mut add_at = DVec3::ZERO;
            let mut commands = Vec::new();
            let t = Language::English.translations();
            let nothing = Selection::default();
            let mut hovered_row = None;
            let mut output = self.ctx.run_ui(input, |ui| {
                let mut data = TableData {
                    model: &model,
                    units: UnitSettings::default(),
                    selected: &nothing,
                    hovered_row: &mut hovered_row,
                    add_at: &mut add_at,
                    drafts: &mut drafts,
                    selection: &mut selection,
                    t,
                    colors: GuiColors::default(),
                    commands: &mut commands,
                };
                let rect = draw_node_table(
                    ui.ctx(),
                    layout,
                    FontSettings::default(),
                    None,
                    viewport,
                    false,
                    &mut data,
                );
                measured = rect.width();
            });
            output.textures_delta.clear();

            // The well is the recessed surface the spreadsheet sits in: the width that is
            // *visible* - the painted rect against its clip rect, which is what the user
            // sees - says whether the body stays inside the panel. A body told an infinite
            // width inside the scroll area spills out here.
            let surface = GuiColors::default().background_intermediate;
            self.well = output
                .shapes
                .iter()
                .find_map(|clipped| match &clipped.shape {
                    egui::Shape::Rect(rect) if rect.fill == surface => {
                        Some(rect.rect.intersect(clipped.clip_rect).width())
                    }
                    _ => None,
                })
                .unwrap_or_default();

            // Every colour a glyph is painted in: `override_text_color` wins over the
            // galley's own colour, and a placeholder resolves to the fallback.
            self.text.clear();
            for clipped in &output.shapes {
                let egui::Shape::Text(shape) = &clipped.shape else {
                    continue;
                };
                for section in &shape.galley.job.sections {
                    let color = shape.override_text_color.unwrap_or(section.format.color);
                    self.text.push(if color == egui::Color32::PLACEHOLDER {
                        shape.fallback_color
                    } else {
                        color
                    });
                }
            }
            self.measured = measured;
            match width_update(measured, pointer_down, layout.width()) {
                WidthUpdate::Keep => {}
                WidthUpdate::Collapse => commands.push(NODE_TABLE_HIDE.to_owned()),
                WidthUpdate::Resize(width) => self.layout.width = width,
            }
            self.commands = commands;
        }

        /// Warms the pass up and grabs the edge of the panel.
        fn grab_edge(&mut self) {
            self.frame(Vec::new(), false);
            let edge = egui::pos2(self.measured, 300.0);
            self.frame(vec![moved(edge)], false);
            self.frame(vec![button(edge, true)], true);
        }
    }

    #[test]
    fn the_edge_follows_the_pointer_and_keeps_the_released_width() {
        let mut harness = Harness::new(NODE_TABLE_WIDTH_DEFAULT);
        harness.grab_edge();
        let mut harness = Harness::new(NODE_TABLE_WIDTH_DEFAULT);
        harness.grab_edge();

        // Drag 80 points left: the edge follows the pointer instead of staying put.
        for x in [300.0, 280.0, 260.0, 240.0] {
            harness.frame(vec![moved(egui::pos2(x, 300.0))], true);
            assert!(
                (harness.measured - x).abs() < 8.0,
                "the edge did not follow the pointer to {x}: {}",
                harness.measured
            );
        }
        // The released width is the one the drag left, and the layout holds it.
        assert!(
            (harness.layout.width - 240.0).abs() < 8.0,
            "the layout width is {}",
            harness.layout.width
        );
        harness.frame(vec![button(egui::pos2(240.0, 300.0), false)], false);
        harness.frame(Vec::new(), false);
        assert!(
            (harness.measured - 240.0).abs() < 8.0,
            "the panel sprang back to {} after the release",
            harness.measured
        );
    }

    #[test]
    fn dragging_the_edge_onto_the_window_edge_puts_the_panel_down() {
        let mut harness = Harness::new(NODE_TABLE_WIDTH_DEFAULT);
        harness.grab_edge();

        // Drag it all the way onto the window edge.
        for x in [200.0, 150.0, 100.0, 60.0, 40.0] {
            harness.frame(vec![moved(egui::pos2(x, 300.0))], true);
        }
        assert!(
            harness.measured <= NODE_TABLE_COLLAPSE_WIDTH,
            "the panel did not reach the window edge: {}",
            harness.measured
        );
        // The gesture becomes the command that hides the panel - which is what makes the
        // tool sidedock's icon go dark.
        assert_eq!(
            harness.commands,
            [NODE_TABLE_HIDE],
            "the drag onto the window edge did not put the panel down"
        );
    }

    #[test]
    fn no_text_at_rest_is_painted_in_the_drag_edge_colour() {
        // The panel installs the drag edge colour on `widgets.hovered/active.fg_stroke`,
        // because that is the stroke egui paints a resizable edge with - and that same
        // stroke is what a `RichText::strong()` label takes its colour from. Every glyph
        // of the panel therefore has to be a panel foreground, the header included, with
        // one deliberate exception: the value of a **picked** cell is highlighted the way
        // a hovered field of this panel is (`a_picked_cell_lights_up_its_field_and_keeps_its_value`).
        let mut harness = Harness::new(NODE_TABLE_WIDTH_DEFAULT);
        harness.frame(Vec::new(), false);
        assert!(!harness.text.is_empty(), "the panel painted no text at all");

        let colors = GuiColors::default();
        assert!(
            !harness.text.contains(&colors.drag_edge),
            "a label is painted in the drag edge colour"
        );
        let panel = chrome::foregrounds(colors.background_dialog).strong;
        let well = chrome::foregrounds(colors.background_intermediate).strong;
        assert!(
            harness
                .text
                .iter()
                .all(|color| *color == panel || *color == well),
            "the text is painted in {:?}, not the panel foregrounds",
            harness.text
        );
    }

    #[test]
    fn the_body_is_drawn_inside_the_panel_it_belongs_to() {
        let mut harness = Harness::new(NODE_TABLE_WIDTH_DEFAULT);
        harness.frame(Vec::new(), false);
        assert!(
            harness.well > 0.0 && harness.well <= NODE_TABLE_WIDTH_DEFAULT,
            "the body is {} points wide in a {} point panel",
            harness.well,
            NODE_TABLE_WIDTH_DEFAULT
        );

        // Narrowing the panel narrows the body with it - the table pans, it does not
        // overflow its own surface.
        harness.grab_edge();
        for x in [300.0, 280.0, 260.0, 240.0] {
            harness.frame(vec![moved(egui::pos2(x, 300.0))], true);
        }
        assert!(
            harness.well <= harness.measured + 0.5,
            "the body is {} points wide in a {} point panel",
            harness.well,
            harness.measured
        );
    }

    #[test]
    fn the_width_update_only_acts_on_a_real_drag() {
        // Nothing is stored while the edge rests.
        assert_eq!(width_update(240.0, false, 320.0), WidthUpdate::Keep);
        // A drag stores the width the panel took.
        assert_eq!(width_update(240.0, true, 320.0), WidthUpdate::Resize(240.0));
        // ... and does not rewrite the width it already holds.
        assert_eq!(width_update(320.0, true, 320.0), WidthUpdate::Keep);
        // The window edge puts the panel down instead of storing a sliver.
        assert_eq!(
            width_update(NODE_TABLE_COLLAPSE_WIDTH, true, 320.0),
            WidthUpdate::Collapse
        );
        assert_eq!(width_update(20.0, true, 320.0), WidthUpdate::Collapse);
        // A narrow panel that is not collapsed reopens at a usable width.
        assert_eq!(
            width_update(120.0, true, 320.0),
            WidthUpdate::Resize(NODE_TABLE_WIDTH_MIN)
        );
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

    /// A pointer move to `pos`.
    fn moved(pos: egui::Pos2) -> egui::Event {
        egui::Event::PointerMoved(pos)
    }
}
