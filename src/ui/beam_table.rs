//! The beam table: the `Beams` sheet of the properties panel.
//!
//! It lists one row per beam - id, the nodes at its two ends, its group, its orientation - and lets
//! the user create, regroup, turn and delete beams; the panel's tab strip (or `properties tab
//! beams`, or arming the beam tool) opens it, and every control only queues the line the user could
//! have typed, so the click and the command are the same action.
//!
//! The ends are **read-only references**: a beam always has one node at each end, and the
//! way to change one is to draw the member again (or to move the node). What the sheet
//! edits is the **orientation** - a drag of that field is one command when it ends, never one
//! per frame - and the **group**, which is what paints the member in the 3D view. The node table
//! and the group table are the other sheets of the same panel.

use std::collections::HashMap;

use bevy::prelude::*;
use bevy::window::RequestRedraw;
use bevy_egui::{EguiContexts, egui};
use egui_extras::{Column, TableBuilder, TableRow};

use super::app_bar::bar_height;
use super::chrome;
use super::eye_glyph::paint_eye;
use super::group_table::colour_of;
use super::properties::PropertiesPanel;
use super::sidebar::{self, SidebarPanel};
use super::status_bar::status_height;
use super::tiles::PaneSlot;
use crate::app::input::UiPointerCapture;
use crate::app::settings::{
    AngleUnit, FontSettings, GuiColors, PROPERTIES_MAX_FRACTION, PROPERTIES_WIDTH_MIN,
    PropertiesLayout, PropertiesTab, SidebarLayout, UnitSettings, clamp_properties_width,
};
use crate::command::{CommandRequest, beam_group_command, beam_shown_command};
use crate::i18n::{Language, Translations};
use crate::model::units::{SAME_ANGLE, format_number, from_radians, to_radians};
use crate::model::{Beam, BeamId, GroupId, Model};
use crate::viewport::{BeamPart, BeamVisibility, Selection};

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

/// Width one digit of the body font advances, in egui points: the default font gives every digit
/// the same advance, `7.34375` pt at the default 13 pt menu size.
const DIGIT_WIDTH: f32 = 7.34375;

/// Most digits an id column is sized for: five. Every id column - the beam's own `#` and the two
/// ends - holds that many, and no narrower: five digits are 36.7 pt wide.
const ID_DIGITS: usize = 5;

/// Width of the id column, in egui points: [`ID_DIGITS`] digits and a little slack.
const ID_WIDTH: f32 = DIGIT_WIDTH * ID_DIGITS as f32 + 1.3;

/// Width a node-id column starts with, in egui points: the [`ID_DIGITS`] digits of [`ID_WIDTH`].
const END_WIDTH: f32 = ID_WIDTH;

/// Narrowest a node-id column can be dragged to, in egui points: the same five digits.
const END_MIN: f32 = ID_WIDTH;

/// Widest a node-id column can be dragged to, in egui points.
const END_MAX: f32 = 160.0;

/// Width the orientation column starts with, in egui points.
const ANGLE_WIDTH: f32 = 72.0;

/// Narrowest the orientation column can be dragged to, in egui points.
const ANGLE_MIN: f32 = 56.0;

/// Widest the orientation column can be dragged to, in egui points.
const ANGLE_MAX: f32 = 200.0;

/// Width the group column starts with, in egui points.
const GROUP_WIDTH: f32 = 96.0;

/// Narrowest the group column can be dragged to, in egui points.
const GROUP_MIN: f32 = 64.0;

/// Widest the group column can be dragged to, in egui points.
const GROUP_MAX: f32 = 220.0;

/// Width of the action column - the delete button of a row, the add button of the last
/// one - in egui points.
const ACTION_WIDTH: f32 = 44.0;

/// Width of an eye column - the line and the profile of a member - in egui points.
///
/// It holds the column's title (`Line`, `Sect.`) as well as the eye below it, so it is wider than
/// the glyph of the control.
const EYE_WIDTH: f32 = 34.0;

/// Side of the square an eye glyph is painted in, centred in its cell, in egui points.
const EYE_GLYPH: f32 = 14.0;

/// Alpha an eye that has nothing to show - the profile of a beam whose group names no section -
/// is dimmed with, multiplied into the well's idle foreground.
const DISABLED_GLYPH: f32 = 0.35;

/// Height of the header and of one row, in egui points.
const ROW_HEIGHT: f32 = 21.0;

/// Side of the colour swatch drawn before a group's name in the group combo, in egui points.
const SWATCH_SIZE: f32 = 10.0;

/// Alpha of the shade that stripes every other row, multiplied into a foreground grey.
const STRIPE_ALPHA: f32 = 0.06;

/// Alpha the **highlighted** surface is laid over the well with to light the row under the
/// pointer. Weaker than the chosen line, so "the pointer is on this row" never reads as
/// "this row is selected".
const HOVER_ALPHA: f32 = 0.55;

/// Width at which the panel is put down, in egui points.
const PROPERTIES_COLLAPSE_WIDTH: f32 = 80.0;

/// The command the collapse gesture queues: the panel is put down like any other change,
/// through the command bus.
const PROPERTIES_HIDE: &str = "properties hide";

/// Project angle unit a drag of an orientation field adds or removes per point.
const ANGLE_STEP: f64 = 0.01;

/// The pending edition of one beam row: its orientation, in the project angle unit, and the group
/// it is being put in.
///
/// The fields edit this copy, never the model: an angle reaches the model when the gesture ends and
/// a group when another one is picked, so each gesture is one command and one undo entry.
#[derive(Debug, Clone, PartialEq)]
struct BeamDraft {
    /// The beam as the model had it when the draft was taken.
    source: Beam,
    /// The angle being edited, in the project unit.
    angle: f64,
    /// The group the row is being put in.
    group: GroupId,
}

impl BeamDraft {
    /// A draft that starts from `beam`, in `unit`.
    fn of(beam: &Beam, unit: AngleUnit) -> Self {
        Self {
            source: beam.clone(),
            angle: from_radians(unit, beam.orientation),
            group: beam.group,
        }
    }
}

/// Transient widget state of the panel: the rectangle the last pass reported, the angles an
/// edit is in flight for, the two ends of the next beam and the row the pointer was over.
#[derive(Resource, Debug, Default)]
pub(crate) struct BeamTablePanel {
    /// The rows an edit is in flight for, keyed by beam, in the project angle unit.
    drafts: HashMap<BeamId, BeamDraft>,
    /// Start node id typed into the `+` row.
    add_start: u64,
    /// End node id typed into the `+` row.
    add_end: u64,
    /// The beam whose row the pointer was over in the last pass, so the row can light its
    /// band *before* its cells exist.
    hovered_row: Option<BeamId>,
}

/// What the table draws from: the model, the selection, the display units, the rows in
/// flight and the commands a commit queues.
struct TableData<'a> {
    /// The model the rows list.
    model: &'a Model,
    /// Which part of each beam the 3D view draws: the two eyes of every row read it.
    visibility: &'a BeamVisibility,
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
    if measured <= PROPERTIES_COLLAPSE_WIDTH + 0.5 {
        return WidthUpdate::Collapse;
    }
    if (stored - measured).abs() <= 0.5 {
        return WidthUpdate::Keep;
    }
    WidthUpdate::Resize(clamp_properties_width(measured))
}

/// Draws the beam table into the body of the properties panel's `Beams` tab.
///
/// A sheet drawn on its own (a headless test) keeps the docked layout: it takes the strip
/// between the two shell bars, clear of a left-docked tool bar, and mirrors the width the
/// user drags back into [`PropertiesLayout`]. Inside the tiled workspace the properties
/// panel hands it the body rectangle instead.
#[allow(clippy::too_many_arguments)]
pub(crate) fn beam_table_panel(
    mut contexts: EguiContexts,
    colors: Res<GuiColors>,
    fonts: Res<FontSettings>,
    language: Res<Language>,
    mut layout: ResMut<PropertiesLayout>,
    mut properties: ResMut<PropertiesPanel>,
    model: Res<Model>,
    units: Res<UnitSettings>,
    selected: Res<Selection>,
    visibility: Res<BeamVisibility>,
    sidebar_layout: Res<SidebarLayout>,
    sidebar: Res<SidebarPanel>,
    mut panel: ResMut<BeamTablePanel>,
    mut requests: MessageWriter<CommandRequest>,
    mut redraw: MessageWriter<RequestRedraw>,
    mut capture: ResMut<UiPointerCapture>,
) {
    // The sheet is one tab of the properties panel: it draws while that tab is open, and a
    // body drawn on its own (no tree) is always open.
    let tiled = properties.sheet.is_tiled();
    if !layout.visible
        || properties.sheet == PaneSlot::Hidden
        || (tiled && layout.tab != PropertiesTab::Beams)
    {
        return;
    }
    let Ok(ctx) = contexts.ctx_mut() else {
        return;
    };
    let ctx = ctx.clone();
    let t = language.translations();

    // The tile workspace owns the rectangle when it is running; only a sheet drawn
    // on its own (a headless test, the old dock) computes the strip itself.
    let apply_width = properties.apply_width.take();
    let strip = match properties.sheet {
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
    if strip.width() <= PROPERTIES_WIDTH_MIN && !tiled {
        return;
    }
    if tiled && (strip.width() <= 1.0 || strip.height() <= 1.0) {
        return;
    }

    let mut commands = Vec::new();
    let BeamTablePanel {
        drafts,
        add_start,
        add_end,
        hovered_row,
        ..
    } = &mut *panel;
    let mut data = TableData {
        model: &model,
        visibility: &visibility,
        units: *units,
        selected: &selected,
        hovered_row,
        add: &mut (*add_start, *add_end),
        drafts,
        t,
        colors: *colors,
        commands: &mut commands,
    };
    let rect = draw_beam_table(&ctx, *layout, apply_width, strip, tiled, &mut data);

    // One commit is one command, so the log and the undo history record the edit once.
    for line in commands {
        requests.write(CommandRequest::new(line));
    }

    // Mirror the width the user dragged back into the layout; a drag that reaches the
    // window edge puts the panel down instead of leaving a sliver. Only a **sheet drawn on
    // its own** owns that edge: inside the tiled workspace the pane separator sizes the
    // panel, and a pointer down anywhere would otherwise write the pane's width.
    if !tiled {
        let dragging = ctx.input(|input| input.pointer.any_down());
        match width_update(rect.width(), dragging, layout.width()) {
            WidthUpdate::Keep => {}
            WidthUpdate::Collapse => {
                requests.write(CommandRequest::new(PROPERTIES_HIDE));
            }
            WidthUpdate::Resize(width) => {
                layout.width = width;
                redraw.write(RequestRedraw);
            }
        }
    }

    // The panel sits on top of the 3D viewport, so the camera must not react to pointers
    // that land on it.
    let hovered = ctx
        .input(|input| input.pointer.hover_pos())
        .is_some_and(|pos| rect.contains(pos));
    capture.capture(hovered);
}

/// Draws the panel into `ctx` and returns the rectangle it took.
///
/// The pane's **tab** names the sheet (`Beams`), so the body carries no title of its
/// own: the spreadsheet fills it.
fn draw_beam_table(
    ctx: &egui::Context,
    layout: PropertiesLayout,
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

    let max_width = (strip.width() * PROPERTIES_MAX_FRACTION).max(PROPERTIES_WIDTH_MIN);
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
            .size_range(PROPERTIES_COLLAPSE_WIDTH..=max_width)
    }
    .show_separator_line(false)
    // No inner margin on the *panel* frame: the rect `show` reports is then the
    // panel's own, which is the width the edge drag mirrors back into the layout.
    .frame(egui::Frame::NONE.fill(colors.background_dialog));
    if let Some(width) = apply_width {
        // A tiled pane takes its size from the tree, not from the sheet request.
        if !tiled {
            builder = builder.exact_size(width.clamp(PROPERTIES_COLLAPSE_WIDTH, max_width));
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

/// The columns of the sheet: the id, the two ends, the group, the orientation, the two eyes and
/// the action.
///
/// Nothing is a `remainder`: a column that shares "what is left" cannot be sized against the
/// infinitely wide content ui of the scroll area the sheet pans in, and a `clip`ped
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
        Column::initial(GROUP_WIDTH)
            .resizable(true)
            .range(GROUP_MIN..=GROUP_MAX)
            .clip(true),
        Column::initial(ANGLE_WIDTH)
            .resizable(true)
            .range(ANGLE_MIN..=ANGLE_MAX)
            .clip(true),
        Column::exact(EYE_WIDTH).resizable(false),
        Column::exact(EYE_WIDTH).resizable(false),
        Column::exact(ACTION_WIDTH).resizable(false),
    ]
}

/// Number of columns: the id, the two ends, the group, the orientation, the two eyes (the line
/// and the profile) and the action.
const COLUMNS: usize = 8;

/// What a row draws from and reports to.
struct RowContext<'a> {
    /// The model the rows list.
    model: &'a Model,
    /// Which part of each beam the 3D view draws: the two eyes of the row read it.
    visibility: &'a BeamVisibility,
    /// The chrome colours the well is drawn with.
    colors: GuiColors,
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
        visibility: data.visibility,
        colors,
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
                add_row(&mut row, add, model, context.commands, t);
            });
        });

    // A beam that is gone takes its draft with it.
    drafts.retain(|id, _| model.beam(*id).is_some());
}

/// The header labels: the id, the two ends, the group, the orientation, the two eyes (the line
/// and the profile) and the action column.
///
/// The labels are centred in their column and plain, so they take the text colour of the
/// well they sit in. `RichText::strong()` must **not** be used here: it resolves to
/// `visuals.widgets.active.fg_stroke`, which this panel sets to the **drag edge colour**.
fn header_cells(row: &mut TableRow<'_, '_>, t: &Translations) {
    for text in [
        "#",
        t.beam_table_start,
        t.beam_table_end,
        t.beam_table_group,
        t.beam_table_orientation,
        t.beam_table_line_title,
        t.beam_table_profile_title,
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

    // The row follows the model unless it holds an edit the model has not taken yet - the rule
    // the node table follows: `source` is the model state the row was taken from.
    {
        let draft = context
            .drafts
            .entry(id)
            .or_insert_with(|| BeamDraft::of(beam, unit));
        if draft.angle == from_radians(unit, beam.orientation) && draft.group == beam.group {
            // The row shows what the model holds: nothing is in flight.
            draft.source = beam.clone();
        } else if draft.source != *beam {
            // Something else changed the beam - an undo, or another command - and the row
            // holds no edit of its own for it: follow the model.
            *draft = BeamDraft::of(beam, unit);
        }
    }

    // The group the member belongs to - what paints it in the 3D view. Picking another one is one
    // command, and the whole beam selection takes it when the edited row is one of them.
    let current = context
        .drafts
        .get(&id)
        .map_or(beam.group, |draft| draft.group);
    let mut regrouped = None;
    let (_, cell) = row.col(|ui| {
        let mut picked = None;
        egui::ComboBox::from_id_salt(("rfea_beam_group", id.get()))
            .selected_text(group_name(context.model, current))
            .width(ui.available_width())
            .show_ui(ui, |ui| {
                for group in context.model.groups() {
                    ui.horizontal(|ui| {
                        let (swatch, _) = ui.allocate_exact_size(
                            egui::vec2(SWATCH_SIZE, SWATCH_SIZE),
                            egui::Sense::hover(),
                        );
                        ui.painter().rect_filled(swatch, 2, colour_of(group.color));
                        if ui
                            .selectable_label(group.id == current, &group.name)
                            .clicked()
                        {
                            picked = Some(group.id);
                        }
                    });
                }
            });
        regrouped = picked;
    });
    hovered |= cell.hovered();
    if let Some(group) = regrouped {
        let lines = filled_group(id, group, context.model, context.selected, context.drafts);
        context.commands.extend(lines);
    }

    // The orientation, in the project unit. One gesture is one command: a dragged or typed
    // angle reaches the model when the gesture ends.
    let mut committed = None;
    {
        let draft = context
            .drafts
            .entry(id)
            .or_insert_with(|| BeamDraft::of(beam, unit));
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

    // The two eyes: the line of the member and its profile - the section of its group, extruded
    // along it. A click flips one part of the row's beam, or of the whole selection when the row
    // is one of several selected members; the state itself is view state, and the command bus
    // is the one that writes it.
    let mut toggled: Vec<(BeamPart, bool)> = Vec::new();
    for part in [BeamPart::Line, BeamPart::Profile] {
        // A member whose group names no section has no profile to show: the eye is inert.
        let section = context
            .model
            .group(beam.group)
            .is_some_and(|group| group.section.is_some());
        let enabled = part == BeamPart::Line || section;
        let on = context.visibility.shown(part, id);
        let label = match part {
            BeamPart::Line => t.beam_table_line,
            BeamPart::Profile => t.beam_table_profile,
        };
        let colors = context.colors;
        let (_, cell) = row.col(|ui| {
            let response = eye_cell(ui, on, enabled, label, colors);
            hovered |= response.hovered();
            if enabled && response.clicked() {
                toggled.push((part, !on));
            }
        });
        hovered |= cell.hovered();
    }
    for (part, shown) in toggled {
        let lines = filled_visibility(id, part, shown, context.selected, context.visibility);
        context.commands.extend(lines);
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

/// Draws one eye cell of a row: the square of one part of a member, centred in its column.
///
/// An eye whose part is **drawn** reads lit - the raised plate and the strong glyph, like an open
/// tab - and one whose part the user hid stays flat in the well's idle colour. An eye with
/// nothing to show - the profile of a member whose group names no section - is dimmed further and
/// takes no click. The hover text is the control's name, like every icon-only control.
fn eye_cell(
    ui: &mut egui::Ui,
    on: bool,
    enabled: bool,
    label: &str,
    colors: GuiColors,
) -> egui::Response {
    let sense = if enabled {
        egui::Sense::click()
    } else {
        egui::Sense::hover()
    };
    // The whole cell is the target, so a click anywhere in the column flips the eye.
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), ui.available_height()),
        sense,
    );
    let on_well = chrome::foregrounds(colors.background_intermediate);
    let fill = if enabled {
        chrome::tab_fill(on, response.hovered(), colors)
    } else {
        egui::Color32::TRANSPARENT
    };
    let color = if !enabled {
        on_well.idle.gamma_multiply(DISABLED_GLYPH)
    } else if on {
        on_well.strong
    } else if response.hovered() {
        on_well.hovered
    } else {
        on_well.idle
    };
    let glyph = egui::Rect::from_center_size(rect.center(), egui::Vec2::splat(EYE_GLYPH));
    ui.painter()
        .rect_filled(glyph.expand(3.0), egui::CornerRadius::same(3), fill);
    paint_eye(ui.painter(), glyph, color);
    let response = response.on_hover_text(label);
    if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    }
}

/// The last row of the sheet: the two ends of the next beam and the button that adds it.
///
/// A beam created here starts at an orientation of zero and joins the **current group** - the one
/// the status bar names - which is what `model beam add` gives it; the `Orientation` field and the
/// group combo of its row are where it is turned and recoloured afterwards.
fn add_row(
    row: &mut TableRow<'_, '_>,
    add: &mut (u64, u64),
    model: &Model,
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
            // The group a new member joins - the current one - in the column its row will edit.
            ui.label(group_name(model, model.current_group()));
        });
    });
    row.col(|ui| {
        ui.centered_and_justified(|ui| {
            // The angle a new beam starts with, in the field its row will edit.
            ui.label(format_number(0.0));
        });
    });
    // The two eye columns belong to a member that exists: a new one is drawn in both parts.
    row.col(|_ui| {});
    row.col(|_ui| {});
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

/// The name of `group`, or `?` while the model does not hold it (a state it refuses to create).
fn group_name(model: &Model, group: GroupId) -> String {
    model
        .group(group)
        .map_or_else(|| "?".to_owned(), |group| group.name.clone())
}

/// The lines a picked group writes, the same fill a committed orientation does.
///
/// The edited beam always takes the picked group. When its row is part of a **multiple selection**
/// of beams, the whole selection does: the selection is the subject of the edit, so picking a group
/// on any selected row moves all of them at once. Every member is written **once**, and one the
/// model already holds that group of gets no line.
///
/// Nothing here changes the model: the lines go to the command bus, so each moved member is its own
/// log line and its own undo entry. A target's row takes the group through its draft, so the sheet
/// shows it while the line is still on its way to the dispatcher.
fn filled_group(
    edited: BeamId,
    group: GroupId,
    model: &Model,
    selected: &Selection,
    drafts: &mut HashMap<BeamId, BeamDraft>,
) -> Vec<String> {
    // One selected beam is not a fan-out: its own row carries the edit already.
    let targets: Vec<BeamId> = if selected.beam_count() > 1 && selected.contains_beam(edited) {
        selected.iter_beams().collect()
    } else {
        vec![edited]
    };

    let mut lines = Vec::new();
    for id in targets {
        if let Some(draft) = drafts.get_mut(&id) {
            draft.group = group;
        }
        let moved = model.beam(id).is_some_and(|beam| beam.group != group);
        if moved {
            lines.push(beam_group_command(id, group));
        }
    }
    lines
}

/// The lines one eye click writes, the same fill a committed orientation or a picked group does.
///
/// The clicked beam always takes the state the click asks for - the opposite of what it shows.
/// When its row is part of a **multiple selection** of beams, the whole selection does: the
/// selection is the subject of the edit, so one eye flips every selected member. Every member is
/// written **once**, and one the view already draws as asked gets no line - so a click over a
/// mixed selection only touches the members it really flips.
///
/// Nothing here changes the view: the lines go to the command bus, so each flipped member is its
/// own log line. The state is view state, so no line is an undo entry either.
fn filled_visibility(
    edited: BeamId,
    part: BeamPart,
    shown: bool,
    selected: &Selection,
    visibility: &BeamVisibility,
) -> Vec<String> {
    // One selected beam is not a fan-out: its own row carries the flip already.
    let targets: Vec<BeamId> = if selected.beam_count() > 1 && selected.contains_beam(edited) {
        selected.iter_beams().collect()
    } else {
        vec![edited]
    };
    targets
        .into_iter()
        .filter(|id| visibility.shown(part, *id) != shown)
        .map(|id| beam_shown_command(id, part, Some(shown)))
        .collect()
}

#[cfg(test)]
mod tests {
    use bevy::math::DVec3;

    use super::*;
    use crate::app::settings::{PROPERTIES_WIDTH_DEFAULT, PROPERTIES_WIDTH_MIN};
    use crate::model::{Beam, Group, ModelEdit, Node, NodeId};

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
                    GroupId::new(1),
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
            width_update(400.0, false, PROPERTIES_WIDTH_DEFAULT),
            WidthUpdate::Keep
        );
        // A drag that reaches the window edge puts the panel down ...
        assert_eq!(
            width_update(40.0, true, PROPERTIES_WIDTH_DEFAULT),
            WidthUpdate::Collapse
        );
        // ... a drag that moved stores the new width, floored at the usable minimum.
        assert_eq!(
            width_update(PROPERTIES_WIDTH_MIN + 40.0, true, PROPERTIES_WIDTH_DEFAULT),
            WidthUpdate::Resize(PROPERTIES_WIDTH_MIN + 40.0)
        );
        assert_eq!(
            width_update(10.0, true, PROPERTIES_WIDTH_DEFAULT),
            WidthUpdate::Collapse
        );
        // A width it already holds is not written again.
        assert_eq!(
            width_update(PROPERTIES_WIDTH_DEFAULT, true, PROPERTIES_WIDTH_DEFAULT),
            WidthUpdate::Keep
        );
    }

    /// A model of the chain, plus a second group every beam may be put in.
    fn model_with_two_groups() -> Model {
        let mut model = model_with_orientations(&[0.0, 0.0, 0.0]);
        model
            .apply(&ModelEdit::AddGroup(Group::new(
                GroupId::new(2),
                "Walls".to_owned(),
                [0x10, 0x20, 0x30, 255],
            )))
            .expect("the id is free");
        model
    }

    #[test]
    fn a_picked_group_moves_the_whole_selection() {
        let model = model_with_two_groups();
        let mut drafts = drafts_of(&model, AngleUnit::Degree);
        let selection = selected(&[1, 2]);

        let lines = filled_group(
            BeamId::new(1),
            GroupId::new(2),
            &model,
            &selection,
            &mut drafts,
        );

        // The edited row and the other selected member, in id order - never beam 3.
        assert_eq!(lines, ["model beam group 1 2", "model beam group 2 2"]);
        // Both rows show the group the lines are about to write; the model is untouched until the
        // dispatcher runs.
        assert_eq!(drafts[&BeamId::new(2)].group, GroupId::new(2));
        assert_eq!(
            model.beam(BeamId::new(2)).expect("the beam exists").group,
            GroupId::new(1)
        );
    }

    #[test]
    fn a_selected_beam_already_in_the_group_gets_no_line() {
        let mut model = model_with_two_groups();
        model
            .apply(&ModelEdit::UpdateBeam {
                before: Beam::new(
                    BeamId::new(1),
                    NodeId::new(1),
                    NodeId::new(2),
                    0.0,
                    GroupId::new(1),
                ),
                after: Beam::new(
                    BeamId::new(1),
                    NodeId::new(1),
                    NodeId::new(2),
                    0.0,
                    GroupId::new(2),
                ),
            })
            .expect("the group exists");
        let mut drafts = drafts_of(&model, AngleUnit::Degree);
        let selection = selected(&[1, 2]);

        let lines = filled_group(
            BeamId::new(2),
            GroupId::new(2),
            &model,
            &selection,
            &mut drafts,
        );

        // Beam 1 is already in the group, so the fill only moves beam 2.
        assert_eq!(lines, ["model beam group 2 2"]);
    }

    #[test]
    fn a_row_outside_the_selection_regroups_only_itself() {
        let model = model_with_two_groups();
        let mut drafts = drafts_of(&model, AngleUnit::Degree);
        let selection = selected(&[2, 3]);

        let lines = filled_group(
            BeamId::new(1),
            GroupId::new(2),
            &model,
            &selection,
            &mut drafts,
        );

        assert_eq!(lines, ["model beam group 1 2"]);
        assert_eq!(drafts[&BeamId::new(2)].group, GroupId::new(1));
    }

    #[test]
    fn the_group_cell_names_the_groups_of_the_model() {
        let model = model_with_two_groups();
        assert_eq!(group_name(&model, GroupId::new(1)), "Default");
        assert_eq!(group_name(&model, GroupId::new(2)), "Walls");
        // A group the model does not hold is never drawn as its number.
        assert_eq!(group_name(&model, GroupId::new(9)), "?");
        // The `+` row shows the group a new member would join: the current one.
        assert_eq!(
            group_name(&model, model.current_group()),
            "Default",
            "a fresh model creates into its default group"
        );
        let mut picked = model.clone();
        assert!(picked.set_current_group(GroupId::new(2)));
        assert_eq!(group_name(&picked, picked.current_group()), "Walls");
    }

    #[test]
    fn the_id_columns_hold_five_digits() {
        // The id column and the two end columns are sized for an id of up to `ID_DIGITS` digits:
        // a wider id would wrap or be clipped in the 21 pt row. The default font's digits all have
        // the same advance, so the widest id is that many nines.
        const BODY: f32 = 13.0;
        let ctx = egui::Context::default();
        let mut width = 0.0;
        let mut output = ctx.run_ui(Default::default(), |ui| {
            width = ui
                .painter()
                .layout_no_wrap(
                    "9".repeat(ID_DIGITS),
                    egui::FontId::proportional(BODY),
                    egui::Color32::WHITE,
                )
                .size()
                .x;
        });
        output.textures_delta.clear();
        for (column, available) in [
            ("id", ID_WIDTH),
            ("start/end", END_WIDTH),
            ("start/end at its narrowest", END_MIN),
        ] {
            assert!(
                width <= available,
                "a {ID_DIGITS}-digit id is {width} pt wide, wider than the {available} pt {column} column"
            );
        }
    }

    #[test]
    fn the_eye_column_titles_fit_their_columns() {
        // The header of each eye column is centred in the column: a title wider than `EYE_WIDTH`
        // would wrap or be clipped in the 21 pt header row. Measured in the body font at the
        // default menu size (13 pt), for both languages - `Ligne` is the widest of them.
        const BODY: f32 = 13.0;
        let ctx = egui::Context::default();
        let titles = ["Line", "Sect.", "Ligne"];
        let mut widths = Vec::new();
        let mut output = ctx.run_ui(Default::default(), |ui| {
            for title in titles {
                widths.push(
                    ui.painter()
                        .layout_no_wrap(
                            title.to_owned(),
                            egui::FontId::proportional(BODY),
                            egui::Color32::WHITE,
                        )
                        .size()
                        .x,
                );
            }
        });
        // The pass laid the text out; the font atlas it touched is not ours to keep.
        output.textures_delta.clear();
        for (title, width) in titles.iter().zip(widths) {
            assert!(
                width <= EYE_WIDTH,
                "{title:?} is {width} pt wide, wider than the {EYE_WIDTH} pt eye column"
            );
        }
    }

    #[test]
    fn an_eye_flip_fills_the_whole_selection() {
        let selection = selected(&[1, 2]);
        let visibility = BeamVisibility::default();

        // Hiding the line of a selected row hides it for every selected member - never beam 3.
        assert_eq!(
            filled_visibility(
                BeamId::new(1),
                BeamPart::Line,
                false,
                &selection,
                &visibility
            ),
            ["model beam line 1 off", "model beam line 2 off"]
        );

        // A member the view already draws as asked gets no line.
        let mut hidden = BeamVisibility::default();
        hidden.set(BeamPart::Line, BeamId::new(2), false);
        assert_eq!(
            filled_visibility(BeamId::new(1), BeamPart::Line, false, &selection, &hidden),
            ["model beam line 1 off"]
        );
        // Showing the selection again writes only the member that is hidden.
        assert_eq!(
            filled_visibility(BeamId::new(1), BeamPart::Line, true, &selection, &hidden),
            ["model beam line 2 on"]
        );

        // A row outside the selection flips only itself, and the profile is its own eye.
        assert_eq!(
            filled_visibility(
                BeamId::new(3),
                BeamPart::Profile,
                false,
                &selection,
                &visibility
            ),
            ["model beam profile 3 off"]
        );
    }
}
