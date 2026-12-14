//! The section table: the `Sections` sheet of the properties panel.
//!
//! It lists one row per section - id, name, profile family and the values the model measured
//! from the outline (area in cm², the two second moments and the torsion constant in cm⁴, the
//! two shear factors) - and lets the user rename or delete one; the `+` row opens the Section
//! dialog, which is where a profile is built. Every control only queues the line the user
//! could have typed, so a click and a command are the same action.
//!
//! A group is made of a section (`model group section`), so this sheet is the profile list of
//! the `Groups` sheet beside it.

use std::collections::HashMap;

use bevy::prelude::*;
use bevy::window::RequestRedraw;
use bevy_egui::{EguiContexts, egui};
use egui_extras::{Column, TableBuilder, TableRow};

use super::app_bar::bar_height;
use super::chrome;
use super::gizmo::context_menu_style;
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
    CommandRequest, SectionMethod, section_delete_command, section_rename_command,
};
use crate::i18n::{Language, Translations};
use crate::model::{Model, Section, SectionId};

/// Id of the root ui the panel is built in.
const ROOT_UI_ID: &str = "rfea_section_table_root";

/// Id of the panel itself, used by egui to persist its layout state.
const PANEL_ID: &str = "rfea_section_table";

/// Id of the table, so egui keeps its column widths and its scroll offset across frames.
const TABLE_ID: &str = "rfea_section_table_body";

/// Width of the drag edge line, in egui points.
const EDGE_WIDTH: f32 = 1.0;

/// Radius of the grab band around the edge, in egui points.
const GRAB_WIDTH: f32 = 8.0;

/// Inner margin of the panel, in egui points.
const MARGIN: i8 = 8;

/// Width of the id column, in egui points.
const ID_WIDTH: f32 = 34.0;

/// Width the name column starts with, in egui points.
const NAME_WIDTH: f32 = 130.0;

/// Narrowest the name column can be dragged to, in egui points.
const NAME_MIN: f32 = 60.0;

/// Widest the name column can be dragged to, in egui points.
const NAME_MAX: f32 = 260.0;

/// Width of the profile column, in egui points.
const PROFILE_WIDTH: f32 = 96.0;

/// Width of a measured-value column (area, moments, shear factors), in egui points.
const VALUE_WIDTH: f32 = 66.0;

/// Width of the action column - the delete button of a row, the add button of the last one.
const ACTION_WIDTH: f32 = 40.0;

/// Height of the header and of one row, in egui points.
const ROW_HEIGHT: f32 = 21.0;

/// Alpha of the shade that stripes every other row, multiplied into a foreground grey.
const STRIPE_ALPHA: f32 = 0.06;

/// Alpha the **highlighted** surface is laid over the well with to light the row under the
/// pointer.
const HOVER_ALPHA: f32 = 0.55;

/// Width at which the panel is put down, in egui points.
const PROPERTIES_COLLAPSE_WIDTH: f32 = 80.0;

/// The command the collapse gesture queues.
const PROPERTIES_HIDE: &str = "properties hide";

/// The pending rename of one section row.
#[derive(Debug, Clone, PartialEq)]
struct SectionDraft {
    /// The section as the model had it when the draft was taken.
    source: Section,
    /// The name being edited.
    name: String,
}

impl SectionDraft {
    /// A draft that starts from `section`.
    fn of(section: &Section) -> Self {
        Self {
            source: section.clone(),
            name: section.name.clone(),
        }
    }

    /// Whether the row holds an edit the model has not taken yet.
    fn is_dirty(&self) -> bool {
        self.name != self.source.name
    }
}

/// Transient widget state of the panel: the rows a rename is in flight for and the row the
/// pointer was over.
#[derive(Resource, Debug, Default)]
pub(crate) struct SectionTablePanel {
    /// The rows an edit is in flight for, keyed by section.
    drafts: HashMap<SectionId, SectionDraft>,
    /// The section whose row the pointer was over in the last pass.
    hovered_row: Option<SectionId>,
    /// Whether the section-method menu is open, mirrored from egui so `Esc` closes that menu
    /// instead of clearing the selection (`Modals`).
    menu_open: bool,
}

impl SectionTablePanel {
    /// Whether the `+` row's method menu is on screen.
    ///
    /// The menu itself lives in egui's popup memory; this mirror is what `Modals` reads, so
    /// `Esc` gives the key to the menu instead of acting on the viewport.
    pub(crate) fn menu_open(&self) -> bool {
        self.menu_open
    }
}

/// What the table draws from: the model, the rows in flight and the commands a commit queues.
struct TableData<'a> {
    /// The model the rows list.
    model: &'a Model,
    /// The row the pointer was over in the last pass - and where this pass records the row it
    /// is over now.
    hovered_row: &'a mut Option<SectionId>,
    /// The rows an edit is in flight for.
    drafts: &'a mut HashMap<SectionId, SectionDraft>,
    /// Translated chrome.
    t: &'a Translations,
    /// The chrome colours.
    colors: GuiColors,
    /// The contextual-menu look the `+` row's method menu is drawn with.
    menu: MenuSettings,
    /// Where this pass records that the method menu is open.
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

/// Draws the section table into the body of the properties panel's `Sections` tab.
///
/// A sheet drawn on its own (a headless test) keeps the docked layout: it takes the strip
/// between the two shell bars, clear of a left-docked tool bar, and mirrors the width the user
/// drags back into [`PropertiesLayout`]. Inside the tiled workspace the properties panel hands
/// it the body rectangle instead.
#[allow(clippy::too_many_arguments)]
pub(crate) fn section_table_panel(
    mut contexts: EguiContexts,
    colors: Res<GuiColors>,
    fonts: Res<FontSettings>,
    language: Res<Language>,
    mut layout: ResMut<PropertiesLayout>,
    mut properties: ResMut<PropertiesPanel>,
    model: Res<Model>,
    sidebar_layout: Res<SidebarLayout>,
    sidebar: Res<SidebarPanel>,
    menu: Res<MenuSettings>,
    mut panel: ResMut<SectionTablePanel>,
    mut requests: MessageWriter<CommandRequest>,
    mut redraw: MessageWriter<RequestRedraw>,
    mut capture: ResMut<UiPointerCapture>,
) {
    // The menu mirror is rebuilt from this pass: a panel that is not drawn cannot keep the menu
    // open, and `Esc` must never be swallowed by a menu that is gone.
    panel.menu_open = false;
    // The sheet is one tab of the properties panel: it draws while that tab is open, and a body
    // drawn on its own (no tree) is always open.
    let tiled = properties.sheet.is_tiled();
    if !layout.visible
        || properties.sheet == PaneSlot::Hidden
        || (tiled && layout.tab != PropertiesTab::Sections)
    {
        return;
    }
    let Ok(ctx) = contexts.ctx_mut() else {
        return;
    };
    let ctx = ctx.clone();
    let t = language.translations();

    let apply_width = properties.apply_width.take();
    let strip = match properties.sheet {
        PaneSlot::At(rect) => rect,
        _ => {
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
    if strip.width() <= PROPERTIES_WIDTH_MIN && !tiled {
        return;
    }
    if tiled && (strip.width() <= 1.0 || strip.height() <= 1.0) {
        return;
    }

    let mut commands = Vec::new();
    let mut menu_open = false;
    let SectionTablePanel {
        drafts,
        hovered_row,
        ..
    } = &mut *panel;
    let mut data = TableData {
        model: &model,
        hovered_row,
        drafts,
        t,
        colors: *colors,
        menu: *menu,
        menu_open: &mut menu_open,
        commands: &mut commands,
    };
    let rect = draw_section_table(&ctx, *layout, apply_width, strip, tiled, &mut data);
    panel.menu_open = menu_open;

    for line in commands {
        requests.write(CommandRequest::new(line));
    }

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

    let hovered = ctx
        .input(|input| input.pointer.hover_pos())
        .is_some_and(|pos| rect.contains(pos));
    capture.capture(hovered);
}

/// Draws the panel into `ctx` and returns the rectangle it took.
fn draw_section_table(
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
    .frame(egui::Frame::NONE.fill(colors.background_dialog));
    if let Some(width) = apply_width.filter(|_| !tiled) {
        builder = builder.exact_size(width.clamp(PROPERTIES_COLLAPSE_WIDTH, max_width));
    }

    let response = builder.show(&mut root, |ui| {
        ui.set_min_size(ui.available_size());
        egui::Frame::NONE
            .inner_margin(egui::Margin::same(MARGIN))
            .show(ui, |ui| {
                ui.visuals_mut().override_text_color =
                    Some(chrome::foregrounds(colors.background_dialog).strong);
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

/// The columns of the sheet: id, name, profile, the five measured values and the action.
fn columns() -> [Column; COLUMNS] {
    [
        Column::exact(ID_WIDTH).resizable(false),
        Column::initial(NAME_WIDTH)
            .resizable(true)
            .range(NAME_MIN..=NAME_MAX)
            .clip(true),
        Column::exact(PROFILE_WIDTH).resizable(false).clip(true),
        Column::exact(VALUE_WIDTH).resizable(false),
        Column::exact(VALUE_WIDTH).resizable(false),
        Column::exact(VALUE_WIDTH).resizable(false),
        Column::exact(VALUE_WIDTH).resizable(false),
        Column::exact(VALUE_WIDTH).resizable(false),
        Column::exact(VALUE_WIDTH).resizable(false),
        Column::exact(ACTION_WIDTH).resizable(false),
    ]
}

/// Number of columns.
const COLUMNS: usize = 10;

/// What a row draws from and reports to.
struct RowContext<'a> {
    /// The rows a rename is in flight for.
    drafts: &'a mut HashMap<SectionId, SectionDraft>,
    /// The row the pointer was over in the last pass.
    hovered: Option<SectionId>,
    /// Where this pass records the row the pointer is over now.
    next_hovered: &'a mut Option<SectionId>,
    /// Lines a control queued during this pass.
    commands: &'a mut Vec<String>,
    /// Translated chrome.
    t: &'a Translations,
    /// The contextual-menu look the `+` row's method menu is drawn with.
    menu: MenuSettings,
    /// Where this pass records that the method menu is open.
    menu_open: &'a mut bool,
}

/// Draws the sheet: the sticky header, one row per section, then the row that opens the method
/// menu.
fn table(ui: &mut egui::Ui, data: &mut TableData<'_>) {
    let model = data.model;
    let t = data.t;
    let colors = data.colors;
    let menu = data.menu;
    let menu_open = &mut *data.menu_open;
    let commands = &mut *data.commands;
    let drafts = &mut *data.drafts;
    let hovered = *data.hovered_row;
    *data.hovered_row = None;

    let visuals = ui.visuals_mut();
    visuals.faint_bg_color = chrome::foregrounds(colors.background_intermediate)
        .idle
        .gamma_multiply(STRIPE_ALPHA);
    visuals.widgets.hovered.bg_fill = colors.background_highlighted.gamma_multiply(HOVER_ALPHA);
    // The panel installs the drag edge colour on `widgets.hovered/active.fg_stroke`; inside the
    // table hovering lights a background and never repaints lettering.
    let resting = visuals.widgets.inactive.fg_stroke;
    visuals.widgets.hovered.fg_stroke = resting;
    visuals.widgets.active.fg_stroke = resting;

    let mut builder = TableBuilder::new(ui)
        .id_salt(TABLE_ID)
        .striped(true)
        .sense(egui::Sense::click())
        .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
        .auto_shrink([true, false]);
    for column in columns() {
        builder = builder.column(column);
    }

    let mut context = RowContext {
        drafts,
        hovered,
        next_hovered: &mut *data.hovered_row,
        commands,
        t,
        menu,
        menu_open,
    };
    builder
        .header(ROW_HEIGHT, |mut header| header_cells(&mut header, t))
        .body(|mut body| {
            for section in model.sections() {
                body.row(ROW_HEIGHT, |mut row| {
                    section_row(&mut row, section, &mut context);
                });
            }
            body.row(ROW_HEIGHT, |mut row| {
                add_row(
                    &mut row,
                    context.t,
                    context.menu,
                    context.menu_open,
                    context.commands,
                );
            });
        });

    // A section that is gone takes its draft with it.
    drafts.retain(|id, _| model.section(*id).is_some());
}

/// The header labels: id, name, profile, the measured values and the action column.
fn header_cells(row: &mut TableRow<'_, '_>, t: &Translations) {
    for text in [
        "#",
        t.section_table_name,
        t.section_table_shape,
        t.section_table_area,
        t.section_table_iy,
        t.section_table_iz,
        t.section_table_j,
        t.section_table_ky,
        t.section_table_kz,
        "",
    ] {
        row.col(|ui| {
            ui.centered_and_justified(|ui| {
                ui.label(text);
            });
        });
    }
}

/// One section row: id, name (editable), profile, the measured values and delete.
///
/// The id and the profile come from the model and are read-only; the name reaches the model
/// when the field loses the focus, as one `section rename` line. The measured values are the
/// section's own - the console prints the same numbers (`section list`).
fn section_row(row: &mut TableRow<'_, '_>, section: &Section, context: &mut RowContext<'_>) {
    let id = section.id;
    row.set_hovered(context.hovered == Some(id));
    let mut hovered = false;

    row.col(|ui| {
        ui.centered_and_justified(|ui| {
            ui.label(id.to_string());
        });
    });

    // A row follows the model unless it holds an edit the model has not taken yet.
    {
        let draft = context
            .drafts
            .entry(id)
            .or_insert_with(|| SectionDraft::of(section));
        refreshed(draft, section);
    }

    let mut renamed = None;
    {
        let draft = context
            .drafts
            .entry(id)
            .or_insert_with(|| SectionDraft::of(section));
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
                context.commands.push(section_rename_command(id, &trimmed));
            }
        }
    }

    row.col(|ui| {
        ui.centered_and_justified(|ui| {
            ui.label(context.t.section_shape(section.shape));
        });
    });

    let properties = section.properties;
    for text in [
        number(properties.area_cm2()),
        number(crate::model::SectionProperties::cm4(properties.iy)),
        number(crate::model::SectionProperties::cm4(properties.iz)),
        number(crate::model::SectionProperties::cm4(properties.j)),
        number(properties.ky),
        number(properties.kz),
    ] {
        row.col(|ui| {
            ui.centered_and_justified(|ui| {
                ui.label(text);
            });
        });
    }

    let (_, delete_response) = row.col(|ui| {
        let delete = ui.add(egui::Button::new("×").small());
        hovered |= delete.hovered();
        if delete.clicked() {
            context.commands.push(section_delete_command(id));
        }
        delete.on_hover_text(context.t.button_delete);
    });
    hovered |= delete_response.hovered();

    if hovered {
        *context.next_hovered = Some(id);
    }
}

/// The last row of the sheet: the button that opens the **section-method menu**.
///
/// A profile cannot be collected in a row the way the group table's `+` row collects a name:
/// the button opens a menu of the five ways a section can be described (parametric, variable,
/// library, user library, custom), and each item queues the `section …` line the user could
/// have typed. Only the parametric dialog exists in this build; the other four lines answer
/// what they will open, so the menu and the console never disagree.
fn add_row(
    row: &mut TableRow<'_, '_>,
    t: &Translations,
    menu: MenuSettings,
    menu_open: &mut bool,
    commands: &mut Vec<String>,
) {
    row.col(|ui| {
        ui.label("+");
    });
    row.col(|ui| {
        let response = ui.button(t.section_dialog_title);
        // The same contextual-menu look as the 3D view's menu (the user's colours, opacity and
        // font size), opened by the click rather than by the second button.
        let style = context_menu_style(&response.ctx.global_style(), menu);
        let popup = egui::Popup::menu(&response)
            .style(style.clone())
            .frame(egui::Frame::menu(&style));
        // Mirror the open state for `Modals`, so `Esc` closes this menu instead of acting on
        // the viewport; the menu itself handles the key and the click outside it.
        let was_open = popup.is_open();
        popup.show(|ui| {
            for method in SectionMethod::ALL {
                if ui.button(t.section_method(method)).clicked() {
                    commands.push(method.command());
                    ui.close();
                }
            }
        });
        if was_open {
            *menu_open = true;
        }
    });
    for _ in 0..COLUMNS - 2 {
        row.col(|_ui| {});
    }
}

/// The draft a row shows: the one it holds while it carries an edit, or a copy of the model when
/// it is clean - and a fresh copy when something else moved the section on (an undo, another
/// command).
fn refreshed(draft: &mut SectionDraft, section: &Section) {
    if !draft.is_dirty() || draft.source != *section {
        *draft = SectionDraft::of(section);
    }
}

/// `value` with three decimals at most, no trailing zeros.
fn number(value: f64) -> String {
    crate::model::units::format_number((value * 1e3).round() / 1e3)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Dimensions, Shape};

    /// A round section named `name`.
    fn section(name: &str) -> Section {
        Section::new(
            SectionId::new(1),
            name.to_owned(),
            Shape::Round,
            Dimensions::of(Shape::Round, [("d", 0.02)]).expect("the round dimensions fit"),
        )
        .expect("a round bar is a section")
    }

    #[test]
    fn a_clean_draft_follows_the_model() {
        let mut draft = SectionDraft::of(&section("Bar"));
        assert!(!draft.is_dirty());
        refreshed(&mut draft, &section("Renamed elsewhere"));
        assert_eq!(draft.name, "Renamed elsewhere");
        assert_eq!(draft.source.name, "Renamed elsewhere");
    }

    #[test]
    fn a_draft_in_flight_survives_the_model_and_is_dropped_when_it_moves() {
        let mut draft = SectionDraft::of(&section("Bar"));
        draft.name = "Being typed".to_owned();
        assert!(draft.is_dirty());
        // The model has not taken the edit yet: the row keeps what is being typed.
        refreshed(&mut draft, &section("Bar"));
        assert_eq!(draft.name, "Being typed");
        // Something else changed the section (an undo, another command): the row follows.
        refreshed(&mut draft, &section("Moved on"));
        assert_eq!(draft.name, "Moved on");
        assert_eq!(draft.source.name, "Moved on");
    }

    #[test]
    fn the_measured_values_read_in_centimetres() {
        let section = section("Bar");
        // A 2 cm bar: pi cm² and pi d^4 / 64 cm⁴.
        assert_eq!(number(section.properties.area_cm2()), "3.142");
        assert_eq!(
            number(crate::model::SectionProperties::cm4(section.properties.iy)),
            "0.785"
        );
    }
}
