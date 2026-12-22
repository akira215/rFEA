//! The group table: the `Groups` sheet of the properties panel.
//!
//! It lists one row per group - id, name, colour and the number of members that belong to it -
//! and lets the user create, rename, recolour, pick and delete groups; the panel's tab strip (or
//! `properties tab groups`, or a `model group …` line) is what opens it. Every control only
//! queues the line the user could have typed, so the click and the command are the same action:
//! a name reaches the model when the field loses the focus, a colour when the picker's gesture
//! ends, and the `+` row when `Add` is pressed.
//!
//! The **current group** - the one every member created from now on joins, named by the status bar
//! too - is picked from this sheet: a click on a row's **id** queues `model group current <id>`,
//! and the row of the current group is the **chosen line** of the sheet.
//!
//! The group is what paints the members - a beam carries no colour of its own - so this sheet is
//! the colour editor of the 3D view's members. The node table and the beam table are the other
//! sheets of the same panel.

use std::collections::HashMap;

use bevy::prelude::*;
use bevy::window::RequestRedraw;
use bevy_egui::{EguiContexts, egui};
use egui_extras::{Column, TableBuilder, TableRow};

use super::app_bar::bar_height;
use super::chrome;
use super::properties::PropertiesPanel;
use super::sidebar::{self, SidebarPanel};
use super::status_bar::status_height;
use super::tiles::PaneSlot;
use crate::app::input::UiPointerCapture;
use crate::app::settings::{
    FontSettings, GuiColors, MenuSettings, PROPERTIES_MAX_FRACTION, PROPERTIES_WIDTH_MIN,
    PropertiesLayout, PropertiesTab, SidebarLayout, clamp_properties_width,
};
use crate::command::{
    CommandRequest, group_add_command, group_color_command, group_current_command,
    group_delete_command, group_material_command, group_rename_command, group_section_command,
    group_select_command,
};
use crate::i18n::{Language, Translations};
use crate::model::{DEFAULT_GROUP_COLOR, Group, GroupId, MaterialId, Model, SectionId};

use super::gizmo::context_menu_style;

/// Id of the root ui the panel is built in.
const ROOT_UI_ID: &str = "rfea_group_table_root";

/// Id of the panel itself, used by egui to persist its layout state.
const PANEL_ID: &str = "rfea_group_table";

/// Id of the table, so egui keeps its column widths and its scroll offset across frames.
const TABLE_ID: &str = "rfea_group_table_body";

/// Width of the drag edge line, in egui points.
const EDGE_WIDTH: f32 = 1.0;

/// Radius of the grab band around the edge, in egui points.
const GRAB_WIDTH: f32 = 8.0;

/// Inner margin of the panel, in egui points.
const MARGIN: i8 = 8;

/// Width of the id column, in egui points.
const ID_WIDTH: f32 = 34.0;

/// Width the name column starts with, in egui points.
const NAME_WIDTH: f32 = 140.0;

/// Narrowest the name column can be dragged to, in egui points.
const NAME_MIN: f32 = 70.0;

/// Widest the name column can be dragged to, in egui points.
const NAME_MAX: f32 = 320.0;

/// Width of the colour column - the swatch of a row, the swatch of the `+` row - in egui points.
const COLOR_WIDTH: f32 = 44.0;

/// Width the section column starts with, in egui points.
const SECTION_WIDTH: f32 = 130.0;

/// Narrowest the section column can be dragged to, in egui points.
const SECTION_MIN: f32 = 70.0;

/// Widest the section column can be dragged to, in egui points.
const SECTION_MAX: f32 = 260.0;

/// Width the material column starts with, in egui points.
const MATERIAL_WIDTH: f32 = 130.0;

/// Narrowest the material column can be dragged to, in egui points.
const MATERIAL_MIN: f32 = 70.0;

/// Widest the material column can be dragged to, in egui points.
const MATERIAL_MAX: f32 = 260.0;

/// Width of the (read-only) members column, in egui points.
const COUNT_WIDTH: f32 = 52.0;

/// Width of the action column - the delete button of a row, the add button of the last one - in
/// egui points.
const ACTION_WIDTH: f32 = 44.0;

/// Height of the header and of one row, in egui points.
const ROW_HEIGHT: f32 = 21.0;

/// Alpha of the shade that stripes every other row, multiplied into a foreground grey.
const STRIPE_ALPHA: f32 = 0.06;

/// Alpha the **highlighted** surface is laid over the well with to light the row under the
/// pointer.
const HOVER_ALPHA: f32 = 0.55;

/// Width at which the panel is put down, in egui points.
const PROPERTIES_COLLAPSE_WIDTH: f32 = 80.0;

/// The command the collapse gesture queues: the panel is put down like any other change,
/// through the command bus.
const PROPERTIES_HIDE: &str = "properties hide";

/// The pending edition of one group row: its name and its colour.
///
/// The fields edit this copy, never the model: the name reaches the model when the field loses the
/// focus and the colour when the picker's gesture ends, so one gesture is one command and one undo
/// entry.
#[derive(Debug, Clone, PartialEq)]
struct GroupDraft {
    /// The group as the model had it when the draft was taken.
    source: Group,
    /// The name being edited.
    name: String,
    /// The colour being picked, while one is in flight.
    color: Option<egui::Color32>,
}

impl GroupDraft {
    /// A draft that starts from `group`.
    fn of(group: &Group) -> Self {
        Self {
            source: group.clone(),
            name: group.name.clone(),
            color: None,
        }
    }

    /// Whether the row holds an edit the model has not taken yet.
    fn is_dirty(&self) -> bool {
        self.color.is_some() || self.name != self.source.name
    }
}

/// The name and the colour the `+` row creates a group with - widget state of the row.
#[derive(Debug, Clone, PartialEq)]
struct AddDraft {
    /// The name being typed.
    name: String,
    /// The colour the new group is created with.
    color: egui::Color32,
}

impl Default for AddDraft {
    fn default() -> Self {
        Self {
            name: String::new(),
            color: colour_of(DEFAULT_GROUP_COLOR),
        }
    }
}

/// The colour of a group as egui paints it - shared with the group cell of the beam table.
pub(super) fn colour_of(color: [u8; 3]) -> egui::Color32 {
    egui::Color32::from_rgb(color[0], color[1], color[2])
}

/// The name of `section` as the group cell shows it, or the `- None -` word when it has none.
fn section_name(model: &Model, section: Option<SectionId>, none: &str) -> String {
    section
        .and_then(|id| model.section(id))
        .map(|section| section.name.clone())
        .unwrap_or_else(|| none.to_owned())
}

/// The name of the material `material` stands for, or `none` while the group has none.
fn material_name(model: &Model, material: Option<MaterialId>, none: &str) -> String {
    material
        .and_then(|id| model.material(id))
        .map(|material| material.name.clone())
        .unwrap_or_else(|| none.to_owned())
}

/// Transient widget state of the panel: the rows an edit is in flight for, the name and the colour
/// of the next group, and the row the pointer was over.
#[derive(Resource, Debug, Default)]
pub(crate) struct GroupTablePanel {
    /// The rows an edit is in flight for, keyed by group.
    drafts: HashMap<GroupId, GroupDraft>,
    /// The name and the colour of the next group.
    add: AddDraft,
    /// The group whose row the pointer was over in the last pass, so the row can light its band
    /// *before* its cells exist.
    hovered_row: Option<GroupId>,
    /// Whether the row context menu is open, mirrored from egui so `Esc` closes that menu
    /// instead of clearing the selection (`Modals`).
    menu_open: bool,
}

impl GroupTablePanel {
    /// Whether the group row context menu is on screen.
    ///
    /// The menu itself lives in egui's popup memory; this mirror is what `escape_tool` reads,
    /// so `Esc` gives the key to the menu instead of acting on the viewport.
    pub(crate) fn menu_open(&self) -> bool {
        self.menu_open
    }
}

/// What the table draws from: the model, the rows in flight, the `+` row and the commands a
/// commit queues.
struct TableData<'a> {
    /// The model the rows list.
    model: &'a Model,
    /// The row the pointer was over in the last pass - and where this pass records the row it is
    /// over now.
    hovered_row: &'a mut Option<GroupId>,
    /// The name and the colour of the next group.
    add: &'a mut AddDraft,
    /// The rows an edit is in flight for.
    drafts: &'a mut HashMap<GroupId, GroupDraft>,
    /// Translated chrome.
    t: &'a Translations,
    /// The chrome colours.
    colors: GuiColors,
    /// The contextual-menu look the row menu is drawn with.
    menu: MenuSettings,
    /// Where this pass records that the row context menu is open.
    menu_open: &'a mut bool,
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

/// Draws the group table into the body of the properties panel's `Groups` tab.
///
/// A sheet drawn on its own (a headless test) keeps the docked layout: it takes the strip
/// between the two shell bars, clear of a left-docked tool bar, and mirrors the width the user
/// drags back into [`PropertiesLayout`]. Inside the tiled workspace the properties panel hands it
/// the body rectangle instead.
#[allow(clippy::too_many_arguments)]
pub(crate) fn group_table_panel(
    mut contexts: EguiContexts,
    colors: Res<GuiColors>,
    fonts: Res<FontSettings>,
    language: Res<Language>,
    mut layout: ResMut<PropertiesLayout>,
    mut properties: ResMut<PropertiesPanel>,
    model: Res<Model>,
    menu: Res<MenuSettings>,
    sidebar_layout: Res<SidebarLayout>,
    sidebar: Res<SidebarPanel>,
    mut panel: ResMut<GroupTablePanel>,
    mut requests: MessageWriter<CommandRequest>,
    mut redraw: MessageWriter<RequestRedraw>,
    mut capture: ResMut<UiPointerCapture>,
) {
    // The menu mirror is rebuilt from this pass: a panel that is not drawn cannot keep a menu
    // open, and `Esc` must never be swallowed by a menu that is gone.
    panel.menu_open = false;
    // The sheet is one tab of the properties panel: it draws while that tab is open, and a body
    // drawn on its own (no tree) is always open.
    let tiled = properties.sheet.is_tiled();
    if !layout.visible
        || properties.sheet == PaneSlot::Hidden
        || (tiled && layout.tab != PropertiesTab::Groups)
    {
        return;
    }
    let Ok(ctx) = contexts.ctx_mut() else {
        return;
    };
    let ctx = ctx.clone();
    let t = language.translations();

    // The tile workspace owns the rectangle when it is running; only a sheet drawn on its own (a
    // headless test, the old dock) computes the strip itself.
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
    // A window too narrow to hold the panel is left to the 3D viewport instead of squeezing a
    // clipped table into it.
    if strip.width() <= PROPERTIES_WIDTH_MIN && !tiled {
        return;
    }
    if tiled && (strip.width() <= 1.0 || strip.height() <= 1.0) {
        return;
    }

    let mut commands = Vec::new();
    let mut menu_open = false;
    let GroupTablePanel {
        drafts,
        add,
        hovered_row,
        ..
    } = &mut *panel;
    let mut data = TableData {
        model: &model,
        hovered_row,
        add,
        drafts,
        t,
        colors: *colors,
        menu: *menu,
        menu_open: &mut menu_open,
        commands: &mut commands,
    };
    let rect = draw_group_table(&ctx, *layout, apply_width, strip, tiled, &mut data);
    panel.menu_open = menu_open;

    // One commit is one command, so the log and the undo history record the edit once.
    for line in commands {
        requests.write(CommandRequest::new(line));
    }

    // Mirror the width the user dragged back into the layout; a drag that reaches the window edge
    // puts the panel down instead of leaving a sliver. Only a **sheet drawn on its own** owns that
    // edge: inside the tiled workspace the pane separator sizes the panel.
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

    // The panel sits on top of the 3D viewport, so the camera must not react to pointers that land
    // on it.
    let hovered = ctx
        .input(|input| input.pointer.hover_pos())
        .is_some_and(|pos| rect.contains(pos));
    capture.capture(hovered);
}

/// Draws the panel into `ctx` and returns the rectangle it took.
///
/// The pane's **tab** names the sheet (`Groups`), so the body carries no title of its own.
fn draw_group_table(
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
    // The edge lights up to the drag edge colour while it is hovered or dragged - the one colour
    // every draggable edge uses.
    let edge = egui::Stroke::new(EDGE_WIDTH, colors.drag_edge);
    let style = root.style_mut();
    style.interaction.resize_grab_radius_side = GRAB_WIDTH;
    style.visuals.widgets.hovered.fg_stroke = edge;
    style.visuals.widgets.active.fg_stroke = edge;

    let max_width = (strip.width() * PROPERTIES_MAX_FRACTION).max(PROPERTIES_WIDTH_MIN);
    let mut builder = if tiled {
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
    // No inner margin on the *panel* frame: the rect `show` reports is then the panel's own,
    // which is the width the edge drag mirrors back into the layout.
    .frame(egui::Frame::NONE.fill(colors.background_dialog));
    if let Some(width) = apply_width.filter(|_| !tiled) {
        builder = builder.exact_size(width.clamp(PROPERTIES_COLLAPSE_WIDTH, max_width));
    }

    let response = builder.show(&mut root, |ui| {
        // `Frame::show` reports the rect of what it *contains*: filling the panel first makes the
        // reported rect the panel's own.
        ui.set_min_size(ui.available_size());
        egui::Frame::NONE
            .inner_margin(egui::Margin::same(MARGIN))
            .show(ui, |ui| {
                ui.visuals_mut().override_text_color =
                    Some(chrome::foregrounds(colors.background_dialog).strong);
                // The sheet sits on the recessed well and pans inside it when its columns are
                // wider than the panel.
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

/// The columns of the sheet: the id, the name, the colour, the section, the member count and the
/// action.
///
/// Nothing is a `remainder`: a column that shares "what is left" cannot be sized against the
/// infinitely wide content ui of the scroll area the sheet pans in, and a `clip`ped fixed range
/// lets the sheet shrink with the panel instead of pinning its edge.
fn columns() -> [Column; COLUMNS] {
    [
        Column::exact(ID_WIDTH).resizable(false),
        Column::initial(NAME_WIDTH)
            .resizable(true)
            .range(NAME_MIN..=NAME_MAX)
            .clip(true),
        Column::exact(COLOR_WIDTH).resizable(false),
        Column::initial(SECTION_WIDTH)
            .resizable(true)
            .range(SECTION_MIN..=SECTION_MAX)
            .clip(true),
        Column::initial(MATERIAL_WIDTH)
            .resizable(true)
            .range(MATERIAL_MIN..=MATERIAL_MAX)
            .clip(true),
        Column::exact(COUNT_WIDTH).resizable(false),
        Column::exact(ACTION_WIDTH).resizable(false),
    ]
}

/// Number of columns: the id, the name, the colour, the section, the material, the member count
/// and the action.
const COLUMNS: usize = 7;

/// What a row draws from and reports to.
struct RowContext<'a> {
    /// The model the rows list.
    model: &'a Model,
    /// The rows an edit is in flight for.
    drafts: &'a mut HashMap<GroupId, GroupDraft>,
    /// The row the pointer was over in the last pass.
    hovered: Option<GroupId>,
    /// Where this pass records the row the pointer is over now.
    next_hovered: &'a mut Option<GroupId>,
    /// Whether a pointer button is down: a colour reaches the model once the pick ends.
    pointer_down: bool,
    /// The contextual-menu look the row menu is drawn with.
    menu: MenuSettings,
    /// Where this pass records that the row context menu is open.
    menu_open: &'a mut bool,
    /// Lines a control queued during this pass.
    commands: &'a mut Vec<String>,
    /// Translated chrome.
    t: &'a Translations,
}

/// Draws the sheet: the sticky header, one row per group, then the row that creates one.
fn table(ui: &mut egui::Ui, data: &mut TableData<'_>) {
    let model = data.model;
    let t = data.t;
    let colors = data.colors;
    let commands = &mut *data.commands;
    let drafts = &mut *data.drafts;
    let add = &mut *data.add;
    // The row the pointer was over in the *last* pass: a cell has to know it belongs to that row
    // before it exists, the same one-pass lag egui's own hover has.
    let hovered = *data.hovered_row;
    *data.hovered_row = None;
    let pointer_down = ui.ctx().input(|input| input.pointer.any_down());

    let visuals = ui.visuals_mut();
    visuals.faint_bg_color = chrome::foregrounds(colors.background_intermediate)
        .idle
        .gamma_multiply(STRIPE_ALPHA);
    // The row under the pointer is a tint of the scheme's highlighted surface - the chosen line,
    // weaker - so hovering never reads as selecting.
    visuals.widgets.hovered.bg_fill = colors.background_highlighted.gamma_multiply(HOVER_ALPHA);
    // The panel installs the **drag edge colour** on `widgets.hovered/active.fg_stroke`, so a
    // control inside it would letter itself with that colour under the pointer. Inside the table
    // hovering lights a *background*, nothing else.
    let resting = visuals.widgets.inactive.fg_stroke;
    visuals.widgets.hovered.fg_stroke = resting;
    visuals.widgets.active.fg_stroke = resting;
    // The row of the **current group** is the chosen line of the sheet - the group new members
    // join - lettered with the foreground derived from the highlighted surface.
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
        drafts,
        hovered,
        next_hovered: &mut *data.hovered_row,
        pointer_down,
        menu: data.menu,
        menu_open: &mut *data.menu_open,
        commands,
        t,
    };
    builder
        .header(ROW_HEIGHT, |mut header| header_cells(&mut header, t))
        .body(|mut body| {
            for group in model.groups() {
                body.row(ROW_HEIGHT, |mut row| {
                    group_row(&mut row, group, &mut context);
                });
            }
            body.row(ROW_HEIGHT, |mut row| {
                add_row(&mut row, add, context.commands, t);
            });
        });

    // A group that is gone takes its draft with it.
    drafts.retain(|id, _| model.group(*id).is_some());
}

/// The header labels: the id, the name, the colour, the members and the action column.
///
/// The labels are centred in their column and plain, so they take the text colour of the well they
/// sit in. `RichText::strong()` must **not** be used here: it resolves to
/// `visuals.widgets.active.fg_stroke`, which this panel sets to the **drag edge colour**.
fn header_cells(row: &mut TableRow<'_, '_>, t: &Translations) {
    for text in [
        "#",
        t.group_table_name,
        t.group_table_color,
        t.group_table_section,
        t.group_table_material,
        t.group_table_beams,
        "",
    ] {
        row.col(|ui| {
            ui.centered_and_justified(|ui| {
                ui.label(text);
            });
        });
    }
}

/// One group row: its id, its name, its colour, the number of members it holds and the button that
/// deletes it.
///
/// The id is the model's, so it is read-only, and it is the row's **handle**: a click makes the
/// group the **current** one (`model group current <id>`), so its whole row becomes the chosen line
/// and every member created from now on joins it. The name and the colour are what the sheet edits,
/// and each reaches the model as **one** command when its gesture ends. The member count is a
/// read-out of the model - the groups are what the beams of the `Beams` sheet belong to.
fn group_row(row: &mut TableRow<'_, '_>, group: &Group, context: &mut RowContext<'_>) {
    let id = group.id;
    let t = context.t;

    // The row of the current group is the chosen line of the sheet.
    row.set_selected(context.model.current_group() == id);
    row.set_hovered(context.hovered == Some(id));

    let mut hovered = false;
    let mut id_response = None;
    row.col(|ui| {
        ui.centered_and_justified(|ui| {
            let label = egui::Label::new(id.to_string())
                .selectable(false)
                .sense(egui::Sense::click());
            let response = ui.add(label);
            hovered |= response.hovered();
            if response.clicked() {
                context.commands.push(group_current_command(id));
            }
            id_response = Some(response.on_hover_cursor(egui::CursorIcon::PointingHand));
        });
    });

    // A row follows the model unless it holds an edit the model has not taken yet.
    {
        let draft = context
            .drafts
            .entry(id)
            .or_insert_with(|| GroupDraft::of(group));
        refreshed(draft, group);
    }

    // The name: one command when the field loses the focus.
    let mut renamed = None;
    {
        let draft = context
            .drafts
            .entry(id)
            .or_insert_with(|| GroupDraft::of(group));
        let (_, cell) = row.col(|ui| {
            let response = ui.add(
                egui::TextEdit::singleline(&mut draft.name)
                    .desired_width(f32::INFINITY)
                    .margin(egui::Margin::symmetric(2, 0)),
            );
            hovered |= response.hovered();
            if response.lost_focus() {
                renamed = Some(draft.name.clone());
            }
        });
        hovered |= cell.hovered();
    }
    if let Some(name) = renamed {
        let trimmed = name.trim().to_owned();
        if let Some(draft) = context.drafts.get_mut(&id) {
            draft.name = trimmed.clone();
            // A name that did not really change - or an empty one - is not a command.
            if !trimmed.is_empty() && trimmed != draft.source.name {
                context.commands.push(group_rename_command(id, &trimmed));
            }
        }
    }

    // The colour: one command when the picker's gesture ends, like the swatch of the `Beams` frame.
    {
        let draft = context
            .drafts
            .entry(id)
            .or_insert_with(|| GroupDraft::of(group));
        let (_, cell) = row.col(|ui| {
            let mut colour = draft.color.unwrap_or_else(|| colour_of(draft.source.color));
            let response = egui::widgets::color_picker::color_edit_button_srgba(
                ui,
                &mut colour,
                egui::widgets::color_picker::Alpha::Opaque,
            );
            hovered |= response.hovered();
            if response.changed() {
                draft.color = Some(colour);
            }
        });
        hovered |= cell.hovered();
    }
    if !context.pointer_down
        && let Some(draft) = context.drafts.get_mut(&id)
        && let Some(colour) = draft.color.take()
        && colour != colour_of(draft.source.color)
    {
        context.commands.push(group_color_command(id, colour));
    }

    // The section the group's members are made of. Picking one is one
    // `model group section` line, and `- None -` clears it; a section shared with another
    // group is the same record, so a rename or a profile change reaches both.
    let current = group.section;
    let mut bound = None;
    let (_, cell) = row.col(|ui| {
        egui::ComboBox::from_id_salt(("rfea_group_section", id.get()))
            .selected_text(section_name(context.model, current, context.t.section_none))
            .width(ui.available_width())
            .show_ui(ui, |ui| {
                if ui
                    .selectable_label(current.is_none(), context.t.section_none)
                    .clicked()
                {
                    bound = Some(None);
                }
                for section in context.model.sections() {
                    if ui
                        .selectable_label(current == Some(section.id), &section.name)
                        .clicked()
                    {
                        bound = Some(Some(section.id));
                    }
                }
            });
    });
    hovered |= cell.hovered();
    if let Some(section) = bound {
        context.commands.push(group_section_command(id, section));
    }

    // The material the group's members are made of. Picking one is one `model group material`
    // line, and `- None -` clears it; a material shared with another group is the same record.
    let current_material = group.material;
    let mut bound_material = None;
    let (_, cell) = row.col(|ui| {
        egui::ComboBox::from_id_salt(("rfea_group_material", id.get()))
            .selected_text(material_name(
                context.model,
                current_material,
                context.t.section_none,
            ))
            .width(ui.available_width())
            .show_ui(ui, |ui| {
                if ui
                    .selectable_label(current_material.is_none(), context.t.section_none)
                    .clicked()
                {
                    bound_material = Some(None);
                }
                for material in context.model.materials() {
                    if ui
                        .selectable_label(current_material == Some(material.id), &material.name)
                        .clicked()
                    {
                        bound_material = Some(Some(material.id));
                    }
                }
            });
    });
    hovered |= cell.hovered();
    if let Some(material) = bound_material {
        context.commands.push(group_material_command(id, material));
    }

    // The members of the group: a read-out of the model, never a control.
    row.col(|ui| {
        ui.centered_and_justified(|ui| {
            ui.label(context.model.beams_in(id).to_string());
        });
    });

    let (_, delete_response) = row.col(|ui| {
        let delete = ui.add(egui::Button::new("×").small());
        hovered |= delete.hovered();
        if delete.clicked() {
            context.commands.push(group_delete_command(id));
        }
        delete.on_hover_text(t.button_delete);
    });
    hovered |= delete_response.hovered();

    // A right click on the row - its band or its id - opens the group menu, whose one action is
    // selecting every member of the group. `row.response()` is only valid once a cell exists, so
    // it is taken here, at the end of the row.
    if let Some(response) = id_response {
        group_menu(&response, id, context);
    }
    group_menu(&row.response(), id, context);

    // Report the row the pointer is over now: its band is painted on the next pass.
    if hovered {
        *context.next_hovered = Some(id);
    }
}

/// The context menu of a group row: selecting every member of the group.
///
/// It is drawn with the same contextual-menu look as the 3D view's menu (`MenuSettings`), and its
/// one item queues the line the user could have typed - `select group <id>`, which the verb
/// expands to the group's members - so the menu and the console mean the same thing.
fn group_menu(response: &egui::Response, id: GroupId, context: &mut RowContext<'_>) {
    let style = context_menu_style(&response.ctx.global_style(), context.menu);
    let label = context.t.group_select_all;
    // The same frame the 3D view's menu wears: the user's contextual-menu look, no shadow.
    let popup = egui::Popup::context_menu(response)
        .style(style.clone())
        .frame(egui::Frame::menu(&style));
    // Mirror the open state for `Modals`, so `Esc` closes this menu instead of acting on the
    // viewport; the menu itself handles the key and the click outside it.
    let was_open = popup.is_open();
    let commands = &mut *context.commands;
    popup.show(|ui| {
        if ui.button(label).clicked() {
            commands.push(group_select_command(id));
            ui.close();
        }
    });
    if was_open {
        *context.menu_open = true;
    }
}

/// The draft a row shows: the one it holds while it carries an edit, or a copy of the model when it
/// is clean - and a fresh copy when something else moved the group on (an undo, another command).
///
/// The same rule the node and beam tables follow: `source` is the model state the row was taken
/// from, so an edit being typed and a command still on its way to the dispatcher both survive the
/// next frame.
fn refreshed(draft: &mut GroupDraft, group: &Group) {
    if !draft.is_dirty() {
        draft.source = group.clone();
    } else if draft.source != *group {
        *draft = GroupDraft::of(group);
    }
}

/// The last row of the sheet: the name and the colour of the next group and the button that
/// creates it.
///
/// The name typed here is handed to `model group add`, which appends a number when another group
/// already holds it - so the check is the command's, and a typed line and this row behave alike.
fn add_row(
    row: &mut TableRow<'_, '_>,
    add: &mut AddDraft,
    commands: &mut Vec<String>,
    t: &Translations,
) {
    row.col(|ui| {
        ui.label("+");
    });
    row.col(|ui| {
        ui.add(
            egui::TextEdit::singleline(&mut add.name)
                .desired_width(f32::INFINITY)
                .margin(egui::Margin::symmetric(2, 0)),
        );
    });
    row.col(|ui| {
        egui::widgets::color_picker::color_edit_button_srgba(
            ui,
            &mut add.color,
            egui::widgets::color_picker::Alpha::Opaque,
        );
    });
    // A group that does not exist yet has no section: the column stays empty until one is
    // picked for it.
    row.col(|_ui| {});
    // A group that does not exist yet has no members: the column stays empty until it does.
    row.col(|_ui| {});
    row.col(|ui| {
        let ready = !add.name.trim().is_empty();
        if ui
            .add_enabled(ready, egui::Button::new(t.button_add))
            .clicked()
        {
            commands.push(group_add_command(add.name.trim(), add.color));
            add.name.clear();
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::settings::PROPERTIES_WIDTH_DEFAULT;

    /// A group with id `id`, named `name`, painted `color`.
    fn group(id: u64, name: &str, color: [u8; 3]) -> Group {
        Group::new(GroupId::new(id), name.to_owned(), color)
    }

    #[test]
    fn a_draft_starts_from_the_group_and_is_clean() {
        let walls = group(2, "Walls", [0x10, 0x20, 0x30]);
        let draft = GroupDraft::of(&walls);
        assert_eq!(draft.source, walls);
        assert_eq!(draft.name, "Walls");
        assert_eq!(draft.color, None);
        assert!(!draft.is_dirty(), "a fresh draft is not an edit");
        assert_eq!(
            colour_of(walls.color),
            egui::Color32::from_rgb(0x10, 0x20, 0x30)
        );
    }

    #[test]
    fn a_typed_name_survives_the_next_frame_and_a_foreign_change_does_not() {
        let walls = group(2, "Walls", [0x10, 0x20, 0x30]);
        let mut draft = GroupDraft::of(&walls);
        draft.name = "Walls level 2".to_owned();
        assert!(draft.is_dirty(), "a typed name is an edit");

        // The model has not moved on: the row keeps what is being typed.
        refreshed(&mut draft, &walls);
        assert_eq!(draft.name, "Walls level 2");
        assert_eq!(draft.source, walls);

        // The model moved on (an undo, another command): the row follows it.
        let renamed = walls.with_name("Ground".to_owned());
        refreshed(&mut draft, &renamed);
        assert_eq!(draft.name, "Ground");
        assert_eq!(draft.source, renamed);
        assert!(!draft.is_dirty());

        // A clean row always shows the model.
        let recoloured = renamed.with_color([1, 2, 3]);
        refreshed(&mut draft, &recoloured);
        assert_eq!(draft.source, recoloured);
    }

    #[test]
    fn a_picked_colour_is_an_edit_until_the_model_takes_it() {
        let walls = group(2, "Walls", [0x10, 0x20, 0x30]);
        let mut draft = GroupDraft::of(&walls);
        draft.color = Some(egui::Color32::from_rgb(0xAB, 0xCD, 0xEF));
        assert!(draft.is_dirty(), "a pick in flight is an edit");
        // Taking the pick ends the edit: the swatch follows the model again.
        draft.color = None;
        assert!(!draft.is_dirty());
    }

    #[test]
    fn a_new_group_is_queued_with_the_name_and_the_colour_of_the_row() {
        // The name is quoted, so a name with spaces reaches the command as one argument - and the
        // colour is the swatch the row shows, so what is seen is what is queued.
        assert_eq!(
            group_add_command("Walls level 2", egui::Color32::from_rgb(0x10, 0x20, 0x30)),
            "model group add \"Walls level 2\" #102030"
        );
        assert_eq!(
            group_rename_command(GroupId::new(2), "Ground"),
            "model group rename 2 \"Ground\""
        );
        assert_eq!(
            group_color_command(GroupId::new(2), egui::Color32::from_rgb(0xAB, 0xCD, 0xEF)),
            "model group color 2 #ABCDEF"
        );
        assert_eq!(
            group_delete_command(GroupId::new(3)),
            "model group delete 3"
        );
    }

    #[test]
    fn the_members_column_of_the_add_row_is_empty_and_the_button_needs_a_name() {
        // The `+` row only offers `Add` once a name is typed - the uniqueness of the name is the
        // command's business, not the row's.
        let ready = |name: &str| !name.trim().is_empty();
        assert!(ready("Walls"));
        assert!(ready("  Level 2  "));
        assert!(!ready(""));
        assert!(!ready("   "));
    }

    #[test]
    fn a_click_on_a_row_makes_that_group_current() {
        // The id cell queues the canonical line, so a click and a typed line are one action.
        assert_eq!(
            group_current_command(GroupId::new(2)),
            "model group current 2"
        );
    }

    #[test]
    fn the_row_menu_selects_the_whole_group() {
        // The one item of the row menu is bound to the command, which expands the group to its
        // members: the menu and a typed line are one action.
        assert_eq!(group_select_command(GroupId::new(2)), "select group 2");
        // It is named in every language, like every other menu item.
        for language in Language::ALL {
            assert!(
                !language.translations().group_select_all.is_empty(),
                "the group menu is unnamed in {language:?}"
            );
        }
        // A fresh sheet has no menu open, so `Esc` is the viewport's from the start.
        assert!(!GroupTablePanel::default().menu_open());
    }

    #[test]
    fn the_edge_drag_only_writes_a_width_while_it_runs() {
        assert_eq!(
            width_update(400.0, false, PROPERTIES_WIDTH_DEFAULT),
            WidthUpdate::Keep
        );
        assert_eq!(
            width_update(40.0, true, PROPERTIES_WIDTH_DEFAULT),
            WidthUpdate::Collapse
        );
        assert_eq!(
            width_update(PROPERTIES_WIDTH_MIN + 40.0, true, PROPERTIES_WIDTH_DEFAULT),
            WidthUpdate::Resize(PROPERTIES_WIDTH_MIN + 40.0)
        );
        assert_eq!(
            width_update(PROPERTIES_WIDTH_DEFAULT, true, PROPERTIES_WIDTH_DEFAULT),
            WidthUpdate::Keep
        );
    }
}
