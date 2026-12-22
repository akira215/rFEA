//! The material table: the `Materials` sheet of the properties panel.
//!
//! It lists one row per material of the project - name, the standard it refers to, the yield
//! strength `fy` and the tensile strength `fu` in MPa, the density `ρ` in kg/m3 and Young's
//! modulus `E` in GPa - with a `×` that deletes a material no group uses. The row under the
//! pointer **lights** (`row.set_hovered`, one pass of lag like the other sheets) and a **click**
//! on a row opens the material in the `Materials` tab of the tool sidedock: it queues `material
//! edit <id>`, the verb that loads the record into the tab and brings that tab to the front.
//! Every control only queues the line the user could have typed, so a click and a command are
//! the same action.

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
    FontSettings, GuiColors, PROPERTIES_MAX_FRACTION, PROPERTIES_WIDTH_MIN, PropertiesLayout,
    PropertiesTab, SidebarLayout, clamp_properties_width,
};
use crate::command::{CommandRequest, material_delete_command, material_edit_command};
use crate::i18n::{Language, Translations};
use crate::model::{Material, MaterialField, MaterialId, Model};

/// Id of the root ui the panel is built in.
const ROOT_UI_ID: &str = "rfea_material_table_root";

/// Id of the panel itself, used by egui to persist its layout state.
const PANEL_ID: &str = "rfea_material_table";

/// Id of the table, so egui keeps its column widths and its scroll offset across frames.
const TABLE_ID: &str = "rfea_material_table_body";

/// Width of the drag edge line, in egui points.
const EDGE_WIDTH: f32 = 1.0;

/// Radius of the grab band around the edge, in egui points.
const GRAB_WIDTH: f32 = 8.0;

/// Inner margin of the panel, in egui points.
const MARGIN: i8 = 8;

/// Width the name column starts with, in egui points.
const NAME_WIDTH: f32 = 120.0;

/// Narrowest the name column can be dragged to, in egui points.
const NAME_MIN: f32 = 60.0;

/// Widest the name column can be dragged to, in egui points.
const NAME_MAX: f32 = 240.0;

/// Width of the standard column, in egui points.
const STANDARD_WIDTH: f32 = 112.0;

/// Width of a characteristic column (fy, fu, ρ, E), in egui points.
const VALUE_WIDTH: f32 = 68.0;

/// Width of the action column - the delete button of a row.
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

/// Number of columns.
const COLUMNS: usize = 7;

/// Transient widget state of the panel: the row the pointer was over.
#[derive(Resource, Debug, Default)]
pub(crate) struct MaterialTablePanel {
    /// The material whose row the pointer was over in the last pass.
    hovered_row: Option<MaterialId>,
}

/// What the table draws from: the model, the row in flight and the commands a click queues.
struct TableData<'a> {
    /// The model the rows list.
    model: &'a Model,
    /// The row the pointer was over in the last pass - and where this pass records the row it
    /// is over now.
    hovered_row: &'a mut Option<MaterialId>,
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

/// Draws the material table into the body of the properties panel's `Materials` tab.
///
/// A sheet drawn on its own (a headless test) keeps the docked layout, like the section sheet.
#[allow(clippy::too_many_arguments)]
pub(crate) fn material_table_panel(
    mut contexts: EguiContexts,
    colors: Res<GuiColors>,
    fonts: Res<FontSettings>,
    language: Res<Language>,
    mut layout: ResMut<PropertiesLayout>,
    mut properties: ResMut<PropertiesPanel>,
    model: Res<Model>,
    sidebar_layout: Res<SidebarLayout>,
    sidebar: Res<SidebarPanel>,
    mut panel: ResMut<MaterialTablePanel>,
    mut requests: MessageWriter<CommandRequest>,
    mut redraw: MessageWriter<RequestRedraw>,
    mut capture: ResMut<UiPointerCapture>,
) {
    // The sheet is one tab of the properties panel: it draws while that tab is open, and a body
    // drawn on its own (no tree) is always open.
    let tiled = properties.sheet.is_tiled();
    if !layout.visible
        || properties.sheet == PaneSlot::Hidden
        || (tiled && layout.tab != PropertiesTab::Materials)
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
    let MaterialTablePanel { hovered_row } = &mut *panel;
    let mut data = TableData {
        model: &model,
        hovered_row,
        t,
        colors: *colors,
        commands: &mut commands,
    };
    let rect = draw_material_table(&ctx, *layout, apply_width, strip, tiled, &mut data);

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
fn draw_material_table(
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

/// The columns of the sheet, in the order the sheet shows them: name, standard, the four
/// read-out values (`fy`, `fu`, `ρ`, `E`) and the action column.
fn columns() -> [Column; COLUMNS] {
    [
        Column::initial(NAME_WIDTH)
            .resizable(true)
            .range(NAME_MIN..=NAME_MAX)
            .clip(true),
        Column::exact(STANDARD_WIDTH).resizable(false).clip(true),
        Column::exact(VALUE_WIDTH).resizable(false).clip(true),
        Column::exact(VALUE_WIDTH).resizable(false).clip(true),
        Column::exact(VALUE_WIDTH).resizable(false).clip(true),
        Column::exact(VALUE_WIDTH).resizable(false).clip(true),
        Column::exact(ACTION_WIDTH).resizable(false).clip(true),
    ]
}

/// Draws the sheet: the sticky header and one row per material of the model.
fn table(ui: &mut egui::Ui, data: &mut TableData<'_>) {
    let model = data.model;
    let t = data.t;
    let colors = data.colors;
    let commands = &mut *data.commands;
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

    let next_hovered = &mut *data.hovered_row;
    builder
        .header(ROW_HEIGHT, |mut header| header_cells(&mut header, t))
        .body(|mut body| {
            for material in model.materials() {
                body.row(ROW_HEIGHT, |mut row| {
                    material_row(&mut row, material, t, hovered, commands, next_hovered);
                });
            }
        });
}

/// The header labels: name, standard, the four read-out values and the action column.
fn header_cells(row: &mut TableRow<'_, '_>, t: &Translations) {
    let heading = |field: MaterialField| {
        let unit = value_unit(field);
        match unit.is_empty() {
            true => short_symbol(field).to_owned(),
            false => format!("{} {unit}", short_symbol(field)),
        }
    };
    for text in [
        t.material_name.to_owned(),
        t.material_standard.to_owned(),
        heading(MaterialField::Yield),
        heading(MaterialField::Tensile),
        heading(MaterialField::Density),
        heading(MaterialField::Young),
        String::new(),
    ] {
        row.col(|ui| {
            ui.centered_and_justified(|ui| {
                ui.label(text);
            });
        });
    }
}

/// The symbol a characteristic is printed under: `E`, `fy`, `fu`, `ρ` and so on.
pub(super) fn short_symbol(field: MaterialField) -> &'static str {
    match field {
        MaterialField::Young => "E",
        MaterialField::Poisson => "nu",
        MaterialField::Shear => "G",
        MaterialField::Density => "ρ",
        MaterialField::Expansion => "alpha",
        MaterialField::Yield => "fy",
        MaterialField::Tensile => "fu",
        MaterialField::Conductivity => "lambda",
        MaterialField::SpecificHeat => "cp",
    }
}

/// The unit symbol a characteristic is printed with; empty for the dimensionless one (which is
/// left off the header and the cell).
pub(super) fn value_unit(field: MaterialField) -> &'static str {
    match field {
        MaterialField::Poisson => "",
        other => other.unit(),
    }
}

/// One material row: name, standard, the four read-out values (`fy`, `fu`, `ρ`, `E`) and delete.
///
/// The read-out cells are `.selectable(false)` labels, so a click anywhere on them reaches the
/// row itself: a click opens the material in the `Materials` tab (`material edit <id>`) and a
/// click on the `×` deletes it (`material delete <id>`) without opening it.
fn material_row(
    row: &mut TableRow<'_, '_>,
    material: &Material,
    t: &Translations,
    hovered_row: Option<MaterialId>,
    commands: &mut Vec<String>,
    next_hovered: &mut Option<MaterialId>,
) {
    let id = material.id;
    row.set_hovered(hovered_row == Some(id));
    let mut hovered = false;
    let mut clicked_delete = false;

    row.col(|ui| {
        ui.centered_and_justified(|ui| {
            ui.add(egui::Label::new(material.name.clone()).selectable(false));
        });
    });
    row.col(|ui| {
        ui.centered_and_justified(|ui| {
            let standard = material.standard.clone().unwrap_or_default();
            ui.add(egui::Label::new(standard).selectable(false));
        });
    });
    for field in [
        MaterialField::Yield,
        MaterialField::Tensile,
        MaterialField::Density,
        MaterialField::Young,
    ] {
        let text = value_text(material, field);
        row.col(|ui| {
            ui.centered_and_justified(|ui| {
                ui.add(egui::Label::new(text).selectable(false));
            });
        });
    }
    let (_, delete_cell) = row.col(|ui| {
        let delete = ui.add(egui::Button::new("×").small());
        hovered |= delete.hovered();
        if delete.clicked() {
            clicked_delete = true;
            commands.push(material_delete_command(id));
        }
        delete.on_hover_text(t.button_delete);
    });
    hovered |= delete_cell.hovered();

    // `row.response()` is only valid once a cell exists, so it is taken here, at the end of the
    // row; the row is hovered over any of its cells.
    let response = row.response();
    hovered |= response.hovered();
    if response.clicked() && !clicked_delete {
        commands.push(material_edit_command(id));
    }

    if hovered {
        *next_hovered = Some(id);
    }
}

/// The read-out text of one characteristic: the engineering-unit value with two decimals at most.
fn value_text(material: &Material, field: MaterialField) -> String {
    let value = field.to_unit(material.value(field));
    crate::model::units::format_number((value * 100.0).round() / 100.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::ModelEdit;

    /// A steel-like material named `name`.
    fn steel(id: u64, name: &str) -> Material {
        Material::new(MaterialId::new(id), name.to_owned())
            .with_standard(Some("EN 10025-2".to_owned()))
            .with_field(MaterialField::Young, 210e9)
            .with_field(MaterialField::Poisson, 0.3)
            .with_field(MaterialField::Shear, 81e9)
            .with_field(MaterialField::Density, 7850.0)
            .with_field(MaterialField::SpecificHeat, 450.0)
            .with_field(MaterialField::Yield, 235e6)
            .with_field(MaterialField::Tensile, 360e6)
    }

    /// A model holding `S235` (id 1) and `S275` (id 2).
    fn model_with_materials() -> Model {
        let mut model = Model::default();
        model
            .apply(&ModelEdit::AddMaterial(steel(1, "S235")))
            .expect("the model takes the material");
        model
            .apply(&ModelEdit::AddMaterial(steel(2, "S275")))
            .expect("the model takes the material");
        model
    }

    /// What one headless pass of the sheet painted and queued.
    struct Pass {
        /// The text painted, each with the rectangle it took.
        labels: Vec<(String, egui::Rect)>,
        /// Every filled rectangle painted, with its fill colour.
        fills: Vec<(egui::Rect, egui::Color32)>,
        /// The lines the controls queued.
        commands: Vec<String>,
    }

    /// The `Materials` sheet driven headlessly, pass after pass: the hovered-row mirror survives
    /// between passes (one pass of lag, like the panel's).
    struct Sheet {
        ctx: egui::Context,
        input: egui::RawInput,
        hovered_row: Option<MaterialId>,
    }

    impl Sheet {
        fn new() -> Self {
            let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900.0, 400.0));
            Self {
                ctx: egui::Context::default(),
                input: egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                hovered_row: None,
            }
        }

        /// One pass of the sheet with `events` feeding the pointer.
        fn pass(&mut self, events: Vec<egui::Event>, model: &Model) -> Pass {
            self.input.events = events;
            let t = Language::English.translations();
            let mut commands = Vec::new();
            let Sheet {
                ctx,
                input,
                hovered_row,
            } = self;
            let mut output = ctx.run_ui(input.clone(), |_ui| {
                let ctx = ctx.clone();
                let mut data = TableData {
                    model,
                    hovered_row,
                    t,
                    colors: GuiColors::default(),
                    commands: &mut commands,
                };
                let strip = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900.0, 400.0));
                let _ = draw_material_table(
                    &ctx,
                    PropertiesLayout::default(),
                    None,
                    strip,
                    true,
                    &mut data,
                );
            });
            output.textures_delta.clear();
            let mut labels = Vec::new();
            let mut fills = Vec::new();
            for clipped in &output.shapes {
                match &clipped.shape {
                    egui::Shape::Text(text) => labels.push((
                        text.galley.text().to_owned(),
                        egui::Rect::from_min_size(text.pos, text.galley.size()),
                    )),
                    egui::Shape::Rect(rect) if rect.fill != egui::Color32::TRANSPARENT => {
                        fills.push((rect.rect, rect.fill));
                    }
                    _ => {}
                }
            }
            Pass {
                labels,
                fills,
                commands,
            }
        }
    }

    #[test]
    fn the_sheet_lists_every_material_under_its_columns_in_order() {
        let model = model_with_materials();
        let mut sheet = Sheet::new();
        let pass = sheet.pass(Vec::new(), &model);
        let painted: Vec<&str> = pass.labels.iter().map(|(text, _)| text.as_str()).collect();
        // One row per material: name, standard, fy, fu, rho and E.
        for expected in ["S235", "S275", "EN 10025-2", "235", "360", "7850", "210"] {
            assert!(
                painted.contains(&expected),
                "`{expected}` is missing: {painted:?}"
            );
        }
        // The columns come in the order asked for: Name, Standard, fy, fu, rho, E - the density
        // under the Greek letter.
        let t = Language::English.translations();
        let x = |text: &str| {
            pass.labels
                .iter()
                .find(|(painted, _)| painted == text)
                .map(|(_, rect)| rect.min.x)
                .unwrap_or_else(|| panic!("`{text}` is not painted: {painted:?}"))
        };
        let headers = [
            t.material_name,
            t.material_standard,
            "fy MPa",
            "fu MPa",
            "ρ kg/m3",
            "E GPa",
        ];
        for pair in headers.windows(2) {
            assert!(
                x(pair[0]) < x(pair[1]),
                "`{}` is not left of `{}`: {painted:?}",
                pair[0],
                pair[1]
            );
        }
        // No id column: the sheet starts at the name.
        assert!(!painted.contains(&"#"), "{painted:?}");
        assert!(!painted.contains(&"1"), "{painted:?}");
        // Drawing alone queues nothing.
        assert!(pass.commands.is_empty(), "{:?}", pass.commands);
    }

    #[test]
    fn a_click_on_a_row_opens_the_material_and_the_cross_deletes_it() {
        let model = model_with_materials();
        let modifiers = egui::Modifiers::default();
        let button = |pos: egui::Pos2, pressed: bool| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers,
        };
        let mut sheet = Sheet::new();
        let first = sheet.pass(Vec::new(), &model);
        let at = |text: &str| -> egui::Pos2 {
            first
                .labels
                .iter()
                .find(|(painted, _)| painted == text)
                .map(|(_, rect)| rect.center())
                .unwrap_or_else(|| panic!("the sheet paints `{text}`"))
        };

        // A click on the `S275` row queues `material edit 2` - the line that opens the material
        // in the `Materials` tab of the tool sidedock.
        let row = at("S275");
        let mut asked = Vec::new();
        for events in [
            vec![egui::Event::PointerMoved(row)],
            vec![button(row, true)],
            vec![button(row, false)],
            Vec::new(),
        ] {
            asked.extend(sheet.pass(events, &model).commands);
        }
        assert_eq!(asked, ["material edit 2"], "{asked:?}");

        // A click on the `×` of a row deletes it without opening it.
        let mut sheet = Sheet::new();
        let first = sheet.pass(Vec::new(), &model);
        let cross = first
            .labels
            .iter()
            .find(|(painted, _)| painted == "×")
            .map(|(_, rect)| rect.center())
            .expect("the sheet paints a delete button per row");
        let mut asked = Vec::new();
        for events in [
            vec![egui::Event::PointerMoved(cross)],
            vec![button(cross, true)],
            vec![button(cross, false)],
            Vec::new(),
        ] {
            asked.extend(sheet.pass(events, &model).commands);
        }
        assert_eq!(asked, ["material delete 1"], "{asked:?}");
    }

    #[test]
    fn hovering_a_row_lights_its_band() {
        let model = model_with_materials();
        let band = GuiColors::default()
            .background_highlighted
            .gamma_multiply(HOVER_ALPHA);
        let mut sheet = Sheet::new();
        let first = sheet.pass(Vec::new(), &model);
        let row_rect = first
            .labels
            .iter()
            .find(|(painted, _)| painted == "S275")
            .map(|(_, rect)| *rect)
            .expect("the sheet paints the material name");
        // Two passes: the row mirrors its hover state from the pass before.
        let _ = sheet.pass(vec![egui::Event::PointerMoved(row_rect.center())], &model);
        let hovered = sheet.pass(vec![egui::Event::PointerMoved(row_rect.center())], &model);
        assert_eq!(sheet.hovered_row, Some(MaterialId::new(2)));
        let banded: Vec<egui::Rect> = hovered
            .fills
            .iter()
            .filter(|(_, fill)| *fill == band)
            .map(|(rect, _)| *rect)
            .collect();
        assert!(
            banded
                .iter()
                .any(|rect| rect.min.y <= row_rect.min.y + 6.0 && rect.max.y >= row_rect.min.y),
            "the hovered row paints the highlighted band on its line: {banded:?} / {row_rect:?}"
        );
    }
}
