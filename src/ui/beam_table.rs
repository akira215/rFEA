//! The beam table: the docked spreadsheet of the model's beams.
//!
//! A left-docked panel, opened from the `Beams` frame of the tool sidedock (or with
//! `beamtable show`, or by arming the beam tool). It lists one row per beam - id, the
//! nodes at its two ends, its orientation - and lets the user create, turn and delete
//! beams; every control only queues the line the user could have typed, so the click and
//! the command are the same action.
//!
//! The ends are **read-only references**: a beam always has one node at each end, and the
//! way to change one is to draw the member again (or to move the node). What the sheet
//! edits is the **orientation**, and a drag of that field is one command when it ends,
//! never one per frame.
//!
//! The two sheets of the model - nodes and beams - share the left band of the window, so
//! showing one puts the other down (the dispatcher applies that rule in one place).

use std::collections::HashMap;

use bevy::prelude::*;
use bevy::window::RequestRedraw;
use bevy_egui::{EguiContexts, egui};
use egui_extras::{Column, TableBuilder, TableRow};

use super::app_bar::bar_height;
use super::chrome;
use super::sidebar::{self, SidebarPanel};
use super::status_bar::status_height;
use super::tiles::PaneSlot;
use crate::app::input::UiPointerCapture;
use crate::app::settings::{
    AngleUnit, BEAM_TABLE_MAX_FRACTION, BEAM_TABLE_WIDTH_MIN, BeamTableLayout, FontSettings,
    GuiColors, SidebarLayout, UnitSettings, clamp_beam_table_width,
};
use crate::command::CommandRequest;
use crate::i18n::{Language, Translations};
use crate::model::units::{SAME_ANGLE, format_number, from_radians, to_radians};
use crate::model::{Beam, BeamId, Model};
use crate::viewport::Selection;

/// Id of the root ui the panel is built in.
const ROOT_UI_ID: &str = "rfea_beam_table_root";

/// Id of the panel itself, used by egui to persist its layout state.
const PANEL_ID: &str = "rfea_beam_table";

/// Id of the table, so egui keeps its column widths and its scroll offset across frames.
const TABLE_ID: &str = "rfea_beam_table_body";

/// Width of the drag edge line, in egui points.
const EDGE_WIDTH: f32 = 1.0;

/// Radius of the grab band around the edge, in egui points.
const GRAB_WIDTH: f32 = 8.0;

/// Inner margin of the panel, in egui points.
const MARGIN: i8 = 8;

/// Space above the title, in egui points.
const TOP_SPACE: f32 = 8.0;

/// Size of the title, as a multiple of the menu font size.
const TITLE_SCALE: f32 = 1.15;

/// Space under the title, in egui points.
const TITLE_GAP: f32 = 6.0;

/// Width of the id column, in egui points.
const ID_WIDTH: f32 = 34.0;

/// Width a node-id column starts with, in egui points.
const END_WIDTH: f32 = 44.0;

/// Narrowest a node-id column can be dragged to, in egui points.
const END_MIN: f32 = 34.0;

/// Widest a node-id column can be dragged to, in egui points.
const END_MAX: f32 = 160.0;

/// Width the orientation column starts with, in egui points.
const ANGLE_WIDTH: f32 = 72.0;

/// Narrowest the orientation column can be dragged to, in egui points.
const ANGLE_MIN: f32 = 56.0;

/// Widest the orientation column can be dragged to, in egui points.
const ANGLE_MAX: f32 = 200.0;

/// Width of the action column - the delete button of a row, the add button of the last
/// one - in egui points.
const ACTION_WIDTH: f32 = 44.0;

/// Height of the header and of one row, in egui points.
const ROW_HEIGHT: f32 = 21.0;

/// Alpha of the shade that stripes every other row, multiplied into a foreground grey.
const STRIPE_ALPHA: f32 = 0.06;

/// Alpha the **highlighted** surface is laid over the well with to light the row under the
/// pointer. Weaker than the chosen line, so "the pointer is on this row" never reads as
/// "this row is selected".
const HOVER_ALPHA: f32 = 0.55;

/// Width at which the panel is put down, in egui points.
const BEAM_TABLE_COLLAPSE_WIDTH: f32 = 80.0;

/// The command the collapse gesture queues: the panel is put down like any other change,
/// through the command bus.
const BEAM_TABLE_HIDE: &str = "beamtable hide";

/// Project angle unit a drag of an orientation field adds or removes per point.
const ANGLE_STEP: f64 = 0.01;

/// The pending edition of one beam row: its orientation, in the project angle unit.
///
/// The field edits this copy, never the model: an angle reaches the model when the gesture
/// ends, so dragging the value is one command and one undo entry.
#[derive(Debug, Clone, PartialEq)]
struct BeamDraft {
    /// The beam as the model had it when the draft was taken.
    source: Beam,
    /// The angle being edited, in the project unit.
    angle: f64,
}

impl BeamDraft {
    /// A draft that starts from `beam`, in `unit`.
    fn of(beam: &Beam, unit: AngleUnit) -> Self {
        Self {
            source: beam.clone(),
            angle: from_radians(unit, beam.orientation),
        }
    }
}

/// Transient widget state of the panel: the width a command asked for, the rectangle the
/// last pass reported, the angles an edit is in flight for, the two ends of the next beam
/// and the row the pointer was over.
#[derive(Resource, Debug, Default)]
pub(crate) struct BeamTablePanel {
    /// Width the panel should enforce on the next layout pass.
    apply_width: Option<f32>,
    /// Outer rectangle the panel occupied in the last pass, `None` while it is hidden.
    rect: Option<egui::Rect>,
    /// The rows an edit is in flight for, keyed by beam, in the project angle unit.
    drafts: HashMap<BeamId, BeamDraft>,
    /// Start node id typed into the `+` row.
    add_start: u64,
    /// End node id typed into the `+` row.
    add_end: u64,
    /// The beam whose row the pointer was over in the last pass, so the row can light its
    /// band *before* its cells exist.
    hovered_row: Option<BeamId>,
    /// Where the tile workspace put the pane this frame; [`PaneSlot::Unmanaged`]
    /// keeps the sheet computing its own docked strip.
    pub(crate) pane: PaneSlot,
}

impl BeamTablePanel {
    /// Asks the panel to take exactly `width` points on the next layout pass.
    pub(crate) fn request_width(&mut self, width: f32) {
        self.apply_width = Some(width);
    }

    /// Outer rectangle the panel took in the last pass.
    pub(crate) fn rect(&self) -> Option<egui::Rect> {
        self.rect
    }
}

/// What the table draws from: the model, the selection, the display units, the rows in
/// flight and the commands a commit queues.
struct TableData<'a> {
    /// The model the rows list.
    model: &'a Model,
    /// Display units of the project.
    units: UnitSettings,
    /// The objects selected in the 3D view: the rows of the selected beams are the chosen
    /// ones.
    selected: &'a Selection,
    /// The row the pointer was over in the last pass - and where this pass records the row
    /// it is over now.
    hovered_row: &'a mut Option<BeamId>,
    /// Seed ends of the next beam.
    add: &'a mut (u64, u64),
    /// The rows an edit is in flight for.
    drafts: &'a mut HashMap<BeamId, BeamDraft>,
    /// Translated chrome.
    t: &'a Translations,
    /// The chrome colours.
    colors: GuiColors,
    /// Lines a control queued during this pass.
    commands: &'a mut Vec<String>,
}

/// Width the panel took, and what the edge drag means for the layout.
#[derive(Debug, Clone, Copy, PartialEq)]
enum WidthUpdate {
    /// Leave the layout alone: the panel is not being dragged.
    Keep,
    /// The edge was dragged onto the window edge: put the panel down.
    Collapse,
    /// The edge was dragged: store the new width.
    Resize(f32),
}

/// Decides what to do with the width the panel took this pass.
fn width_update(measured: f32, dragging: bool, stored: f32) -> WidthUpdate {
    if !dragging {
        return WidthUpdate::Keep;
    }
    if measured <= BEAM_TABLE_COLLAPSE_WIDTH + 0.5 {
        return WidthUpdate::Collapse;
    }
    if (stored - measured).abs() <= 0.5 {
        return WidthUpdate::Keep;
    }
    WidthUpdate::Resize(clamp_beam_table_width(measured))
}

/// Draws the beam table on the left edge of the window.
///
/// A docked panel like the node table: it takes the strip between the two shell bars,
/// clear of a left-docked tool bar, publishes its rectangle so the console and the
/// orientation gizmo stay out of it, and mirrors the width the user drags back into
/// [`BeamTableLayout`].
#[allow(clippy::too_many_arguments)]
pub(crate) fn beam_table_panel(
    mut contexts: EguiContexts,
    colors: Res<GuiColors>,
    fonts: Res<FontSettings>,
    language: Res<Language>,
    mut layout: ResMut<BeamTableLayout>,
    model: Res<Model>,
    units: Res<UnitSettings>,
    selected: Res<Selection>,
    sidebar_layout: Res<SidebarLayout>,
    sidebar: Res<SidebarPanel>,
    mut panel: ResMut<BeamTablePanel>,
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
    if strip.width() <= BEAM_TABLE_WIDTH_MIN && !tiled {
        panel.rect = None;
        return;
    }
    if tiled && (strip.width() <= 1.0 || strip.height() <= 1.0) {
        panel.rect = None;
        return;
    }

    let mut commands = Vec::new();
    let BeamTablePanel {
        drafts,
        add_start,
        add_end,
        apply_width,
        hovered_row,
        ..
    } = &mut *panel;
    let mut data = TableData {
        model: &model,
        units: *units,
        selected: &selected,
        hovered_row,
        add: &mut (*add_start, *add_end),
        drafts,
        t,
        colors: *colors,
        commands: &mut commands,
    };
    let rect = draw_beam_table(
        &ctx,
        *layout,
        *fonts,
        apply_width.take(),
        strip,
        tiled,
        &mut data,
    );

    // One commit is one command, so the log and the undo history record the edit once.
    for line in commands {
        requests.write(CommandRequest::new(line));
    }

    // Mirror the width the user dragged back into the layout; a drag that reaches the
    // window edge puts the panel down instead of leaving a sliver.
    let dragging = ctx.input(|input| input.pointer.any_down());
    match width_update(rect.width(), dragging, layout.width()) {
        WidthUpdate::Keep => {}
        WidthUpdate::Collapse => {
            requests.write(CommandRequest::new(BEAM_TABLE_HIDE));
        }
        WidthUpdate::Resize(width) => {
            layout.width = width;
            redraw.write(RequestRedraw);
        }
    }

    // The panel sits on top of the 3D viewport, so the camera must not react to pointers
    // that land on it.
    let hovered = ctx
        .input(|input| input.pointer.hover_pos())
        .is_some_and(|pos| rect.contains(pos));
    capture.capture(hovered);

    panel.rect = Some(rect);
}

/// Draws the panel into `ctx` and returns the rectangle it took.
#[allow(clippy::too_many_arguments)]
fn draw_beam_table(
    ctx: &egui::Context,
    layout: BeamTableLayout,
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
    // The edge lights up to the drag edge colour while it is hovered or dragged - the one
    // colour every draggable edge uses.
    let edge = egui::Stroke::new(EDGE_WIDTH, colors.drag_edge);
    let style = root.style_mut();
    style.interaction.resize_grab_radius_side = GRAB_WIDTH;
    style.visuals.widgets.hovered.fg_stroke = edge;
    style.visuals.widgets.active.fg_stroke = edge;

    let max_width = (strip.width() * BEAM_TABLE_MAX_FRACTION).max(BEAM_TABLE_WIDTH_MIN);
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
            .size_range(BEAM_TABLE_COLLAPSE_WIDTH..=max_width)
    }
    .show_separator_line(false)
    // No inner margin on the *panel* frame: the rect `show` reports is then the
    // panel's own, which is the width the edge drag mirrors back into the layout.
    .frame(egui::Frame::NONE.fill(colors.background_dialog));
    if let Some(width) = apply_width {
        // A tiled pane takes its size from the tree, not from the sheet request.
        if !tiled {
            builder = builder.exact_size(width.clamp(BEAM_TABLE_COLLAPSE_WIDTH, max_width));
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
                    egui::RichText::new(data.t.sidebar_frame_beams)
                        .font(egui::FontId::proportional(fonts.menu() * TITLE_SCALE)),
                ));
                ui.add_space(TITLE_GAP);
                // The sheet sits on the recessed well and pans inside it when its columns
                // are wider than the panel - panning is what keeps the panel's reported
                // rect its own, so the edge the user drags follows the pointer.
                chrome::intermediate(ui, colors, |ui| {
                    egui::ScrollArea::horizontal()
                        .id_salt(TABLE_ID)
                        .auto_shrink([false, false])
                        .min_scrolled_width(0.0)
                        .show(ui, |ui| table(ui, data));
                });
            });
    });
    response.response.rect
}

/// The columns of the sheet: the id, the two ends, the orientation and the action.
///
/// Nothing is a `remainder`: a column that shares "what is left" cannot be sized against
/// the infinitely wide content ui of the scroll area the sheet pans in, and a `clip`ped
/// fixed range lets the sheet shrink with the panel instead of pinning its edge.
fn columns() -> [Column; COLUMNS] {
    let end = Column::initial(END_WIDTH)
        .resizable(true)
        .range(END_MIN..=END_MAX)
        .clip(true);
    [
        Column::exact(ID_WIDTH).resizable(false),
        end,
        end,
        Column::initial(ANGLE_WIDTH)
            .resizable(true)
            .range(ANGLE_MIN..=ANGLE_MAX)
            .clip(true),
        Column::exact(ACTION_WIDTH).resizable(false),
    ]
}

/// Number of columns: the id, the two ends, the orientation and the action.
const COLUMNS: usize = 5;

/// What a row draws from and reports to.
struct RowContext<'a> {
    /// The model the rows list.
    model: &'a Model,
    /// Angle unit of the project.
    unit: AngleUnit,
    /// The rows an edit is in flight for.
    drafts: &'a mut HashMap<BeamId, BeamDraft>,
    /// The objects selected in the 3D view: the rows of the selected beams are chosen.
    selected: &'a Selection,
    /// The row the pointer was over in the last pass.
    hovered: Option<BeamId>,
    /// Where this pass records the row the pointer is over now.
    next_hovered: &'a mut Option<BeamId>,
    /// Lines a control queued during this pass.
    commands: &'a mut Vec<String>,
    /// Translated chrome.
    t: &'a Translations,
    /// Whether `Shift` is held: the modifier of the selection the 3D view shares.
    shift: bool,
}

/// Draws the sheet: the sticky header, one row per beam, then the row that adds one.
///
/// The stripes, the text colour and the selection background are derived from the well the
/// table sits in, so a light surface stays readable and no chrome colour is written here.
fn table(ui: &mut egui::Ui, data: &mut TableData<'_>) {
    let model = data.model;
    let unit = data.units.angle;
    let t = data.t;
    let colors = data.colors;
    let commands = &mut *data.commands;
    let drafts = &mut *data.drafts;
    let add = &mut *data.add;
    // The row the pointer was over in the *last* pass: a cell has to know it belongs to
    // that row before it exists, the same one-pass lag egui's own hover has.
    let hovered = *data.hovered_row;
    *data.hovered_row = None;
    let shift = ui.ctx().input(|input| input.modifiers.shift);

    let visuals = ui.visuals_mut();
    visuals.faint_bg_color = chrome::foregrounds(colors.background_intermediate)
        .idle
        .gamma_multiply(STRIPE_ALPHA);
    // The row under the pointer is a tint of the scheme's highlighted surface - the chosen
    // line, weaker - so hovering never reads as selecting.
    visuals.widgets.hovered.bg_fill = colors.background_highlighted.gamma_multiply(HOVER_ALPHA);
    // The panel installs the **drag edge colour** on `widgets.hovered/active.fg_stroke`, so
    // a control inside it would letter itself with that colour under the pointer. Inside
    // the table hovering lights a *background*, nothing else.
    let resting = visuals.widgets.inactive.fg_stroke;
    visuals.widgets.hovered.fg_stroke = resting;
    visuals.widgets.active.fg_stroke = resting;
    let chosen = chrome::foregrounds(colors.background_highlighted);
    visuals.selection.bg_fill = colors.background_highlighted;
    visuals.selection.stroke = egui::Stroke::new(1.0, chosen.strong);

    let mut builder = TableBuilder::new(ui)
        .id_salt(TABLE_ID)
        .striped(true)
        .sense(egui::Sense::click())
        .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
        // As wide as its columns, as tall as the well: the scroll area around it pans.
        .auto_shrink([true, false]);
    for column in columns() {
        builder = builder.column(column);
    }

    let mut context = RowContext {
        model,
        unit,
        drafts,
        selected: data.selected,
        hovered,
        next_hovered: &mut *data.hovered_row,
        commands,
        t,
        shift,
    };
    builder
        .header(ROW_HEIGHT, |mut header| header_cells(&mut header, t))
        .body(|mut body| {
            for beam in model.beams() {
                body.row(ROW_HEIGHT, |mut row| {
                    beam_row(&mut row, beam, &mut context);
                });
            }
            body.row(ROW_HEIGHT, |mut row| {
                add_row(&mut row, add, context.commands, t);
            });
        });

    // A beam that is gone takes its draft with it.
    drafts.retain(|id, _| model.beam(*id).is_some());
}

/// The header labels: the id, the two ends, the orientation and the action column.
///
/// The labels are centred in their column and plain, so they take the text colour of the
/// well they sit in. `RichText::strong()` must **not** be used here: it resolves to
/// `visuals.widgets.active.fg_stroke`, which this panel sets to the **drag edge colour**.
fn header_cells(row: &mut TableRow<'_, '_>, t: &Translations) {
    for text in [
        "#",
        t.beam_table_start,
        t.beam_table_end,
        t.beam_table_orientation,
        "",
    ] {
        row.col(|ui| {
            ui.centered_and_justified(|ui| {
                ui.label(text);
            });
        });
    }
}

/// One beam row: its id, the nodes at its ends, its orientation and the button that deletes
/// it.
///
/// The id is the model's, so it is read-only, and it is the row's **selection handle**: a
/// click selects the beam - in the sheet *and* in the 3D view, because both read the one
/// selection - and `Shift` adds it, or drops it when it is already selected. The two ends
/// are references too: a beam is attached to its nodes, and changing one means drawing the
/// member again. The orientation is the value the sheet edits.
fn beam_row(row: &mut TableRow<'_, '_>, beam: &Beam, context: &mut RowContext<'_>) {
    let id = beam.id;
    let unit = context.unit;
    let t = context.t;

    // The row of a beam the 3D view has selected is the chosen line of the sheet, and the
    // band of the row under the pointer has to be set before the cells exist.
    row.set_selected(context.selected.contains_beam(id));
    row.set_hovered(context.hovered == Some(id));

    let mut hovered = false;
    row.col(|ui| {
        ui.centered_and_justified(|ui| {
            let label = egui::Label::new(id.to_string())
                .selectable(false)
                .sense(egui::Sense::click());
            let response = ui.add(label);
            hovered |= response.hovered();
            if response.clicked() {
                let line = if context.shift {
                    format!("select beam {id} toggle")
                } else {
                    format!("select beam {id}")
                };
                context.commands.push(line);
            }
            response.on_hover_cursor(egui::CursorIcon::PointingHand);
        });
    });

    // The two ends: node ids the model holds, read-only.
    for node in [beam.start, beam.end] {
        let (_, cell) = row.col(|ui| {
            ui.centered_and_justified(|ui| {
                ui.label(node.to_string());
            });
        });
        hovered |= cell.hovered();
    }

    // The orientation, in the project unit. One gesture is one command: a dragged or typed
    // angle reaches the model when the gesture ends.
    let mut committed = None;
    {
        let draft = context
            .drafts
            .entry(id)
            .or_insert_with(|| BeamDraft::of(beam, unit));
        if draft.angle == from_radians(unit, beam.orientation) {
            // The row shows what the model holds: nothing is in flight.
            draft.source = beam.clone();
        } else if draft.source != *beam {
            // Something else turned the beam - an undo, or another command - and the row
            // holds no edit of its own for it: follow the model.
            *draft = BeamDraft::of(beam, unit);
        }

        let mut value_response = None;
        let (_, cell_response) = row.col(|ui| {
            let response = ui.add(
                egui::DragValue::new(&mut draft.angle)
                    .speed(ANGLE_STEP)
                    .max_decimals(6)
                    .suffix(format!(" {}", unit.name())),
            );
            hovered |= response.hovered();
            value_response = Some(response);
        });
        hovered |= cell_response.hovered();
        if let Some(response) = value_response {
            // A click in the padding of the cell edits it as well, the way a spreadsheet
            // cell does - a drag value only covers its own text.
            if cell_response.clicked() {
                response.request_focus();
            }
            if response.drag_stopped() || response.lost_focus() {
                committed = Some(draft.angle);
            }
        }
    }

    if let Some(angle) = committed {
        // A gesture that ends without changing the value is not an edit.
        let changed = context
            .drafts
            .get(&id)
            .is_some_and(|draft| draft.angle != from_radians(unit, draft.source.orientation));
        if changed {
            let lines = filled_orientation(
                id,
                angle,
                unit,
                context.model,
                context.selected,
                context.drafts,
            );
            context.commands.extend(lines);
        }
    }

    let (_, delete_response) = row.col(|ui| {
        let delete = ui.add(egui::Button::new("×").small());
        hovered |= delete.hovered();
        if delete.clicked() {
            context.commands.push(format!("model beam delete {id}"));
        }
        delete.on_hover_text(t.button_delete);
    });
    hovered |= delete_response.hovered();

    // Report the row the pointer is over now: its band is painted on the next pass.
    if hovered {
        *context.next_hovered = Some(id);
    }
}

/// The last row of the sheet: the two ends of the next beam and the button that adds it.
///
/// A beam created here starts at an orientation of zero, which is what `model beam add`
/// gives it; the `Orientation` field of its row is where it is turned afterwards.
fn add_row(
    row: &mut TableRow<'_, '_>,
    add: &mut (u64, u64),
    commands: &mut Vec<String>,
    t: &Translations,
) {
    row.col(|ui| {
        ui.label("+");
    });
    row.col(|ui| {
        ui.add_sized(ui.available_size(), node_id(&mut add.0));
    });
    row.col(|ui| {
        ui.add_sized(ui.available_size(), node_id(&mut add.1));
    });
    row.col(|ui| {
        ui.centered_and_justified(|ui| {
            // The angle a new beam starts with, in the field its row will edit.
            ui.label(format_number(0.0));
        });
    });
    row.col(|ui| {
        // Two ends that name no node, or the same one, cannot make a beam.
        let ready = add.0 > 0 && add.1 > 0 && add.0 != add.1;
        if ui
            .add_enabled(ready, egui::Button::new(t.button_add))
            .clicked()
        {
            commands.push(add_command(*add));
        }
    });
}

/// A field that holds a node id: a whole number, no decimals.
fn node_id(value: &mut u64) -> egui::DragValue<'_> {
    egui::DragValue::new(value).speed(0.1).range(0..=999_999)
}

/// The line that joins the two nodes of the `+` row.
fn add_command((start, end): (u64, u64)) -> String {
    format!("model beam add {start} {end}")
}

/// The lines a committed orientation writes, the same fill the node table does with a value.
///
/// The edited beam always takes the typed angle. When its row is part of a **multiple
/// selection** of beams, the whole selection does: the selection is the subject of the edit,
/// so typing an angle on any selected row turns all of them at once. Every member is written
/// **once**, and one the model already holds that angle of gets no line - so a fill over a
/// mixed selection only touches the members it really turns.
///
/// Nothing here changes the model: the lines go to the command bus, so each turned member is
/// its own log line and its own undo entry. A target's row takes the value through its draft,
/// so the sheet shows it while the line is still on its way to the dispatcher.
fn filled_orientation(
    edited: BeamId,
    angle: f64,
    unit: AngleUnit,
    model: &Model,
    selected: &Selection,
    drafts: &mut HashMap<BeamId, BeamDraft>,
) -> Vec<String> {
    let radians = to_radians(unit, angle);
    // One selected beam is not a fan-out: its own row carries the edit already.
    let targets: Vec<BeamId> = if selected.beam_count() > 1 && selected.contains_beam(edited) {
        selected.iter_beams().collect()
    } else {
        vec![edited]
    };

    let mut lines = Vec::new();
    for id in targets {
        if let Some(draft) = drafts.get_mut(&id) {
            draft.angle = angle;
        }
        let turned = model
            .beam(id)
            .is_some_and(|beam| (beam.orientation - radians).abs() > SAME_ANGLE);
        if turned {
            lines.push(orientation_command(id, angle));
        }
    }
    lines
}

/// The line that turns `id` to `angle`, typed in the project angle unit.
fn orientation_command(id: BeamId, angle: f64) -> String {
    format!("model beam orientation {} {}", id, format_number(angle))
}

#[cfg(test)]
mod tests {
    use bevy::math::DVec3;

    use super::*;
    use crate::app::settings::{BEAM_TABLE_WIDTH_DEFAULT, BEAM_TABLE_WIDTH_MIN};
    use crate::model::{ModelEdit, Node, NodeId};

    /// A model of one horizontal chain of beams, each with its own orientation in radians:
    /// beam `i` runs from node `i` to node `i + 1`.
    fn model_with_orientations(angles: &[f64]) -> Model {
        let mut model = Model::default();
        let count = angles.len() as u64;
        for id in 1..=count + 1 {
            model
                .apply(&ModelEdit::Add(Node::at(
                    NodeId::new(id),
                    DVec3::new(id as f64, 0.0, 0.0),
                )))
                .expect("the id is free");
        }
        for (index, radians) in angles.iter().enumerate() {
            let id = index as u64 + 1;
            model
                .apply(&ModelEdit::AddBeam(Beam::new(
                    BeamId::new(id),
                    NodeId::new(id),
                    NodeId::new(id + 1),
                    *radians,
                )))
                .expect("both ends exist");
        }
        model
    }

    /// A selection of the given beam ids.
    fn selected(ids: &[u64]) -> Selection {
        let mut selection = Selection::default();
        selection.replace(
            Default::default(),
            ids.iter().copied().map(BeamId::new).collect(),
        );
        selection
    }

    /// The draft every row of `model` starts from, in `unit`.
    fn drafts_of(model: &Model, unit: AngleUnit) -> HashMap<BeamId, BeamDraft> {
        model
            .beams()
            .map(|beam| (beam.id, BeamDraft::of(beam, unit)))
            .collect()
    }

    #[test]
    fn a_committed_orientation_turns_the_whole_selection() {
        let model = model_with_orientations(&[0.0, 0.0, 0.0]);
        let mut drafts = drafts_of(&model, AngleUnit::Degree);
        let selection = selected(&[1, 2]);

        let lines = filled_orientation(
            BeamId::new(1),
            90.0,
            AngleUnit::Degree,
            &model,
            &selection,
            &mut drafts,
        );

        // The edited row and the other selected member, in id order - never beam 3.
        assert_eq!(
            lines,
            ["model beam orientation 1 90", "model beam orientation 2 90"]
        );
        // Both rows show the value the lines are about to write, and the model is untouched
        // until the dispatcher runs.
        assert_eq!(drafts[&BeamId::new(2)].angle, 90.0);
        assert_eq!(
            model
                .beam(BeamId::new(2))
                .expect("the beam exists")
                .orientation,
            0.0
        );
    }

    #[test]
    fn a_selected_beam_already_at_the_angle_gets_no_line() {
        let model = model_with_orientations(&[std::f64::consts::FRAC_PI_2, 0.0]);
        let mut drafts = drafts_of(&model, AngleUnit::Degree);
        let selection = selected(&[1, 2]);

        let lines = filled_orientation(
            BeamId::new(2),
            90.0,
            AngleUnit::Degree,
            &model,
            &selection,
            &mut drafts,
        );

        // Beam 1 is already at the typed angle, so the fill only turns beam 2.
        assert_eq!(lines, ["model beam orientation 2 90"]);
    }

    #[test]
    fn a_row_outside_the_selection_turns_only_itself() {
        let model = model_with_orientations(&[0.0, 0.0, 0.0]);
        let mut drafts = drafts_of(&model, AngleUnit::Degree);
        let selection = selected(&[2, 3]);

        let lines = filled_orientation(
            BeamId::new(1),
            30.0,
            AngleUnit::Degree,
            &model,
            &selection,
            &mut drafts,
        );

        assert_eq!(lines, ["model beam orientation 1 30"]);
    }

    #[test]
    fn one_selected_beam_is_not_a_fan_out() {
        let model = model_with_orientations(&[0.0, 0.0]);
        let mut drafts = drafts_of(&model, AngleUnit::Degree);
        let selection = selected(&[1]);

        let lines = filled_orientation(
            BeamId::new(1),
            45.0,
            AngleUnit::Degree,
            &model,
            &selection,
            &mut drafts,
        );

        assert_eq!(lines, ["model beam orientation 1 45"]);
    }

    #[test]
    fn a_new_beam_is_joined_by_the_two_ends_typed_in_the_last_row() {
        assert_eq!(add_command((2, 5)), "model beam add 2 5");
        // The `+` row only offers `Add` for two different, existing-looking ids.
        let ready = |start, end| start > 0 && end > 0 && start != end;
        assert!(ready(1, 2));
        assert!(!ready(0, 2), "no start node");
        assert!(!ready(2, 0), "no end node");
        assert!(!ready(3, 3), "one node is not a member");
    }

    #[test]
    fn an_orientation_is_typed_in_the_project_unit() {
        assert_eq!(
            orientation_command(BeamId::new(3), 0.5),
            "model beam orientation 3 0.5"
        );
        // In degrees the sheet shows and sends degrees; the command stores radians.
        assert_eq!(
            orientation_command(BeamId::new(1), 90.0),
            "model beam orientation 1 90"
        );
    }

    #[test]
    fn the_edge_drag_only_writes_a_width_while_it_runs() {
        // At rest nothing is stored: the width is persisted, so a pass that is not a
        // gesture must leave it alone.
        assert_eq!(
            width_update(400.0, false, BEAM_TABLE_WIDTH_DEFAULT),
            WidthUpdate::Keep
        );
        // A drag that reaches the window edge puts the panel down ...
        assert_eq!(
            width_update(40.0, true, BEAM_TABLE_WIDTH_DEFAULT),
            WidthUpdate::Collapse
        );
        // ... a drag that moved stores the new width, floored at the usable minimum.
        assert_eq!(
            width_update(BEAM_TABLE_WIDTH_MIN + 40.0, true, BEAM_TABLE_WIDTH_DEFAULT),
            WidthUpdate::Resize(BEAM_TABLE_WIDTH_MIN + 40.0)
        );
        assert_eq!(
            width_update(10.0, true, BEAM_TABLE_WIDTH_DEFAULT),
            WidthUpdate::Collapse
        );
        // A width it already holds is not written again.
        assert_eq!(
            width_update(BEAM_TABLE_WIDTH_DEFAULT, true, BEAM_TABLE_WIDTH_DEFAULT),
            WidthUpdate::Keep
        );
    }
}
