//! The **material library dialog** (`material library [default|user]`): the entries of one of
//! the two libraries as a spreadsheet-like table, and a click on a row that **adds the entry to
//! the project**.
//!
//! The dialog draws the entries from [`DefaultMaterials`] or [`UserMaterials`] - read from
//! memory, the libraries are read at startup and by the dispatcher, never in this pass. The
//! table has one column per characteristic (name, standard, then the nine characteristics with
//! their engineering units, yield strength and tensile strength first - the order of
//! [`MaterialField::ALL`]) and a **filter field under every header**: typing in one narrows the
//! rows to those whose cell contains the text (ignoring case), live on every pass. A **click on
//! a header sorts its column** - ascending first, a second click the other way round, the
//! sorted header carrying `▲` or `▼`; numbers sort by value, not as text. The row under the
//! pointer is highlighted.
//!
//! A click on a row queues `material add default|user "<name>"` - the entry becomes a material
//! of the project at once (one undo entry, the groups can name it without a `material save`) -
//! and the dialog closes, as any row act does (`Esc` and a backdrop click close as well). On the
//! user library the last column carries a `×` that queues `material user delete "<name>"`; the
//! default library ships with the software and is read-only, so its column is empty.

use bevy::prelude::*;
use bevy::window::RequestRedraw;
use bevy_egui::{EguiContexts, egui};
use egui_extras::{Column, TableBuilder, TableRow};

use crate::app::settings::GuiColors;
use crate::command::{CommandRequest, material_add_command, material_user_delete_command};
use crate::i18n::Translations;
use crate::io::material_file::{DefaultMaterials, MaterialEntry, MaterialLibrary, UserMaterials};
use crate::model::MaterialField;
use crate::model::units::format_number;

use super::chrome;
use super::material_table::{short_symbol, value_unit};
use super::modal_drag;
use super::section_user_dialog::DialogLook;

/// Horizontal gap between two cells of the table, in egui points (it is set on the table's ui
/// so the width arithmetic below holds whatever the global style says).
const CELL_SPACING: f32 = 6.0;

/// Margin the dialog body keeps on each side (`chrome::body`), in egui points.
const BODY_MARGIN: f32 = 8.0;

/// Width the columns and the gaps between them take, in egui points: the name, the standard, the
/// nine characteristics and the action column.
const TABLE_WIDTH: f32 = NAME_WIDTH
    + STANDARD_WIDTH
    + VALUE_WIDTH * MaterialField::ALL.len() as f32
    + ACTION_WIDTH
    + (COLUMN_COUNT + 1) as f32 * CELL_SPACING;

/// Width the dialog asks for at most, in egui points: the table and the body margins around it.
const DIALOG_WIDTH: f32 = TABLE_WIDTH + 2.0 * BODY_MARGIN;

/// Width kept clear of the viewport edges, in egui points.
const VIEW_MARGIN: f32 = 120.0;

/// Narrowest the dialog is drawn, in egui points.
const DIALOG_WIDTH_MIN: f32 = 420.0;

/// Tallest the table is drawn before it scrolls, in egui points.
const TABLE_HEIGHT: f32 = 320.0;

/// Id of the modal, used by egui to key the dialog area.
const MODAL_ID: &str = "rfea_material_library_modal";

/// Id of the table, so egui keeps its column widths and its scroll offset across frames.
const TABLE_ID: &str = "rfea_material_library_table";

/// Height of the header, filter and data rows, in egui points.
const ROW_HEIGHT: f32 = 22.0;

/// Width the name column starts with, in egui points.
const NAME_WIDTH: f32 = 150.0;

/// Width the standard column starts with, in egui points.
const STANDARD_WIDTH: f32 = 128.0;

/// Width of a characteristic column, in egui points.
const VALUE_WIDTH: f32 = 72.0;

/// Width of the action column - the delete button of a row.
const ACTION_WIDTH: f32 = 30.0;

/// Range the two text columns can be dragged to, in egui points.
const TEXT_RANGE: std::ops::RangeInclusive<f32> = 70.0..=300.0;

/// Alpha of the shade that stripes every other row, multiplied into a foreground grey.
const STRIPE_ALPHA: f32 = 0.06;

/// Alpha the **highlighted** surface is laid over the well with to light the row under the
/// pointer.
const HOVER_ALPHA: f32 = 0.55;

/// Number of columns of the table.
const COLUMN_COUNT: usize = LibraryColumn::ALL.len();

/// One column of the library table: the name, the standard or one of the nine characteristics.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LibraryColumn {
    /// The entry's name.
    Name,
    /// The standard it refers to.
    Standard,
    /// One characteristic, shown in its engineering unit.
    Field(MaterialField),
}

impl LibraryColumn {
    /// Every column, in the order the table shows them: the name and the standard, then **yield
    /// strength and tensile strength first**, then the elastic, mass and thermal constants - the
    /// order of [`MaterialField::ALL`].
    const ALL: [Self; 11] = [
        Self::Name,
        Self::Standard,
        Self::Field(MaterialField::Yield),
        Self::Field(MaterialField::Tensile),
        Self::Field(MaterialField::Young),
        Self::Field(MaterialField::Poisson),
        Self::Field(MaterialField::Shear),
        Self::Field(MaterialField::Density),
        Self::Field(MaterialField::Expansion),
        Self::Field(MaterialField::Conductivity),
        Self::Field(MaterialField::SpecificHeat),
    ];

    /// The header text of the column: the translated name, or the symbol and unit symbol of a
    /// characteristic (`E GPa`, `fy MPa`, …; Poisson's ratio carries no unit).
    fn title(self, t: &Translations) -> String {
        match self {
            Self::Name => t.material_name.to_owned(),
            Self::Standard => t.material_standard.to_owned(),
            Self::Field(field) => {
                let unit = value_unit(field);
                if unit.is_empty() {
                    short_symbol(field).to_owned()
                } else {
                    format!("{} {unit}", short_symbol(field))
                }
            }
        }
    }

    /// The cell text of `entry` - what the table shows and what the column's filter matches
    /// against.
    fn text(self, entry: &MaterialEntry) -> String {
        match self {
            Self::Name => entry.name.clone(),
            Self::Standard => entry.standard.clone().unwrap_or_default(),
            Self::Field(field) => format_number(entry.value(field)),
        }
    }

    /// The value the column sorts by when it is numeric - the characteristic in its engineering
    /// unit, so `10` sorts after `9`; `None` for the two text columns.
    fn number(self, entry: &MaterialEntry) -> Option<f64> {
        match self {
            Self::Name | Self::Standard => None,
            Self::Field(field) => Some(entry.value(field)),
        }
    }
}

/// How the table is sorted: the column (by [`LibraryColumn::ALL`] index) and whether it runs
/// descending.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Sort {
    /// Index of the sorted column.
    column: usize,
    /// Whether the column runs descending.
    descending: bool,
}

/// The sort a click on the header of `column` gives: ascending first, a second click reverses it,
/// and a click on another column sorts that one ascending.
fn toggled_sort(current: Option<Sort>, column: usize) -> Sort {
    match current {
        Some(sort) if sort.column == column => Sort {
            column,
            descending: !sort.descending,
        },
        _ => Sort {
            column,
            descending: false,
        },
    }
}

/// The entries the table shows: every row whose every cell contains its column's filter text
/// (ignoring case and surrounding spaces), sorted by the column the header click chose - by
/// value for a characteristic, by text for the name and the standard, ties by name.
fn visible_rows<'a>(
    entries: &'a [MaterialEntry],
    filters: &[String; COLUMN_COUNT],
    sort: Option<Sort>,
) -> Vec<&'a MaterialEntry> {
    let needles: Vec<String> = filters
        .iter()
        .map(|filter| filter.trim().to_lowercase())
        .collect();
    let mut rows: Vec<&MaterialEntry> = entries
        .iter()
        .filter(|entry| {
            LibraryColumn::ALL
                .iter()
                .enumerate()
                .all(|(index, column)| {
                    let needle = &needles[index];
                    needle.is_empty() || column.text(entry).to_lowercase().contains(needle)
                })
        })
        .collect();
    if let Some(sort) = sort
        && let Some(column) = LibraryColumn::ALL.get(sort.column).copied()
    {
        rows.sort_by(|a, b| {
            let primary = match (column.number(a), column.number(b)) {
                (Some(left), Some(right)) => left
                    .partial_cmp(&right)
                    .unwrap_or(std::cmp::Ordering::Equal),
                _ => column
                    .text(a)
                    .to_lowercase()
                    .cmp(&column.text(b).to_lowercase()),
            };
            let order = primary
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
                .then_with(|| a.name.cmp(&b.name));
            if sort.descending {
                order.reverse()
            } else {
                order
            }
        });
    }
    rows
}

/// The table's live state: one filter per column, the sort and the row under the pointer.
struct LibraryTableState<'a> {
    /// The filter text of every column, by [`LibraryColumn::ALL`] index.
    filters: &'a mut [String; COLUMN_COUNT],
    /// How the rows are sorted, `None` in file order.
    sort: &'a mut Option<Sort>,
    /// The entry whose row the pointer was over in the last pass, by name.
    hovered: &'a mut Option<String>,
}

/// Open state of the material library dialog and where it sits.
#[derive(Resource, Debug)]
pub(crate) struct MaterialLibraryDialog {
    /// Whether the dialog is currently shown.
    open: bool,
    /// The library the dialog lists.
    source: MaterialLibrary,
    /// The filter text of every column, while the dialog is open.
    filters: [String; COLUMN_COUNT],
    /// How the rows are sorted, `None` in file order.
    sort: Option<Sort>,
    /// The entry whose row the pointer was over in the last pass, by name.
    hovered: Option<String>,
    /// Where the dialog sits, as a displacement from the centre of the view.
    offset: egui::Vec2,
    /// Where the pointer grabbed the title bar, as a displacement from the centre of the
    /// dialog; `None` unless a drag is running.
    grab: Option<egui::Vec2>,
}

impl Default for MaterialLibraryDialog {
    fn default() -> Self {
        Self {
            open: false,
            source: MaterialLibrary::default(),
            filters: std::array::from_fn(|_| String::new()),
            sort: None,
            hovered: None,
            offset: egui::Vec2::ZERO,
            grab: None,
        }
    }
}

impl MaterialLibraryDialog {
    /// Opens the dialog on `source`, centred, with every filter empty and no sort in force.
    pub(crate) fn open(&mut self, source: MaterialLibrary) {
        self.open = true;
        self.source = source;
        self.filters = std::array::from_fn(|_| String::new());
        self.sort = None;
        self.hovered = None;
        self.offset = egui::Vec2::ZERO;
        self.grab = None;
    }

    /// Closes the dialog.
    pub(crate) fn close(&mut self) {
        self.open = false;
    }

    /// Whether the dialog is currently shown.
    pub(crate) fn is_open(&self) -> bool {
        self.open
    }

    /// Records where the frame put the dialog and re-anchors a running drag on it.
    fn follow(&mut self, centre: egui::Pos2, view_centre: egui::Pos2, pointer: Option<egui::Pos2>) {
        modal_drag::follow(
            &mut self.offset,
            &mut self.grab,
            centre,
            view_centre,
            pointer,
        );
    }
}

/// The columns of the table: the name, the standard, the nine characteristics and the action
/// column.
fn columns() -> [Column; COLUMN_COUNT + 1] {
    [
        Column::initial(NAME_WIDTH)
            .resizable(true)
            .range(TEXT_RANGE)
            .clip(true),
        Column::initial(STANDARD_WIDTH)
            .resizable(true)
            .range(TEXT_RANGE)
            .clip(true),
        Column::exact(VALUE_WIDTH).resizable(false).clip(true),
        Column::exact(VALUE_WIDTH).resizable(false).clip(true),
        Column::exact(VALUE_WIDTH).resizable(false).clip(true),
        Column::exact(VALUE_WIDTH).resizable(false).clip(true),
        Column::exact(VALUE_WIDTH).resizable(false).clip(true),
        Column::exact(VALUE_WIDTH).resizable(false).clip(true),
        Column::exact(VALUE_WIDTH).resizable(false).clip(true),
        Column::exact(VALUE_WIDTH).resizable(false).clip(true),
        Column::exact(VALUE_WIDTH).resizable(false).clip(true),
        Column::exact(ACTION_WIDTH).resizable(false).clip(true),
    ]
}

/// The width the dialog takes in a viewport `view_width` points wide: [`DIALOG_WIDTH`] when the
/// window is wide enough, the viewport less [`VIEW_MARGIN`] when it is narrower, never below
/// [`DIALOG_WIDTH_MIN`].
fn dialog_width(view_width: f32) -> f32 {
    DIALOG_WIDTH
        .min(view_width - VIEW_MARGIN)
        .max(DIALOG_WIDTH_MIN)
}

/// What one pass of the dialog's body asked for: the command lines to queue and `Close`.
#[derive(Debug, Default, PartialEq, Eq)]
struct LibraryDialogAnswer {
    /// The lines the controls queued, in the order they were pressed.
    commands: Vec<String>,
    /// `Close` pressed, or the dialog dismissed.
    close: bool,
}

/// Draws the dialog's body: the library name, the table and the `Close` button, answering what
/// the pass asked for.
fn library_dialog_body(
    ui: &mut egui::Ui,
    source: MaterialLibrary,
    entries: &[MaterialEntry],
    state: LibraryTableState<'_>,
    t: &Translations,
    colors: GuiColors,
) -> LibraryDialogAnswer {
    let mut answer = LibraryDialogAnswer::default();
    chrome::body(ui, colors, |ui| {
        let library = match source {
            MaterialLibrary::Default => t.material_library_default,
            MaterialLibrary::User => t.material_library_user,
        };
        ui.label(library);
        // The table is as wide as its columns: a window narrower than the dialog scrolls it
        // sideways instead of clipping the last columns away.
        egui::ScrollArea::horizontal()
            .id_salt((TABLE_ID, "scroll"))
            .auto_shrink([false, true])
            .show(ui, |ui| {
                library_table(
                    ui,
                    source,
                    entries,
                    state,
                    t,
                    colors,
                    &mut answer.commands,
                    &mut answer.close,
                );
            });

        ui.separator();
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.button(t.button_close).clicked() {
                answer.close = true;
            }
        });
    });
    answer
}

/// Draws the table: the header row (a click sorts its column), one filter field per column and
/// one row per visible entry.
#[allow(clippy::too_many_arguments)]
fn library_table(
    ui: &mut egui::Ui,
    source: MaterialLibrary,
    entries: &[MaterialEntry],
    state: LibraryTableState<'_>,
    t: &Translations,
    colors: GuiColors,
    commands: &mut Vec<String>,
    close: &mut bool,
) {
    let sort = *state.sort;
    let hovered = state.hovered.clone();
    let rows = visible_rows(entries, state.filters, sort);
    let filters = &mut *state.filters;
    let mut new_sort = sort;
    let mut new_hovered: Option<String> = None;

    ui.spacing_mut().item_spacing.x = CELL_SPACING;
    let visuals = ui.visuals_mut();
    visuals.faint_bg_color = chrome::foregrounds(colors.background_intermediate)
        .idle
        .gamma_multiply(STRIPE_ALPHA);
    visuals.widgets.hovered.bg_fill = colors.background_highlighted.gamma_multiply(HOVER_ALPHA);
    // Hovering lights a background and never repaints the lettering (the dialog may install the
    // drag edge colour on the widget strokes).
    let resting = visuals.widgets.inactive.fg_stroke;
    visuals.widgets.hovered.fg_stroke = resting;
    visuals.widgets.active.fg_stroke = resting;

    let mut builder = TableBuilder::new(ui)
        .id_salt(TABLE_ID)
        .striped(true)
        .sense(egui::Sense::click())
        .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
        .auto_shrink([true, false])
        .max_scroll_height(TABLE_HEIGHT);
    for column in columns() {
        builder = builder.column(column);
    }

    builder
        .header(ROW_HEIGHT, |mut header| {
            header_cells(&mut header, sort, t, &mut new_sort);
        })
        .body(|mut body| {
            body.row(ROW_HEIGHT, |mut row| {
                filter_row(&mut row, filters, t);
            });
            for entry in rows {
                body.row(ROW_HEIGHT, |mut row| {
                    library_row(
                        &mut row,
                        source,
                        entry,
                        hovered.as_deref(),
                        t,
                        commands,
                        close,
                        &mut new_hovered,
                    );
                });
            }
        });

    *state.sort = new_sort;
    *state.hovered = new_hovered;
}

/// The header row: one clickable title per column; a click sorts that column and a sorted
/// title carries `▲` (ascending) or `▼` (descending).
fn header_cells(
    row: &mut TableRow<'_, '_>,
    sort: Option<Sort>,
    t: &Translations,
    new_sort: &mut Option<Sort>,
) {
    for (index, column) in LibraryColumn::ALL.iter().enumerate() {
        let title = match sort.filter(|sort| sort.column == index) {
            Some(sort) if sort.descending => format!("{} {}", column.title(t), "▼"),
            Some(_) => format!("{} {}", column.title(t), "▲"),
            None => column.title(t),
        };
        row.col(|ui| {
            let response = ui
                .centered_and_justified(|ui| {
                    ui.add(egui::Label::new(title).sense(egui::Sense::click()))
                })
                .inner;
            if response.clicked() {
                *new_sort = Some(toggled_sort(sort, index));
            }
            response.on_hover_cursor(egui::CursorIcon::PointingHand);
        });
    }
    // The action column header is empty.
    row.col(|_ui| {});
}

/// The filter row: one text field per column - typing in it narrows the rows to those whose cell
/// contains the text, live on the next pass.
fn filter_row(row: &mut TableRow<'_, '_>, filters: &mut [String; COLUMN_COUNT], t: &Translations) {
    for (index, filter) in filters.iter_mut().enumerate() {
        row.col(|ui| {
            let field = egui::TextEdit::singleline(filter)
                .desired_width(f32::INFINITY)
                .margin(egui::Margin::symmetric(2, 0));
            let response = ui.add(field);
            // The field's tooltip names the column it filters (the column's name, no prose).
            response.on_hover_text(LibraryColumn::ALL[index].title(t));
        });
    }
    row.col(|_ui| {});
}

/// One entry row: the name, the standard, the nine characteristics and - on the user library -
/// a `×` that deletes the entry. A click anywhere else on the row adds the entry to the project
/// (`material add …`) and closes the dialog.
#[allow(clippy::too_many_arguments)]
fn library_row(
    row: &mut TableRow<'_, '_>,
    source: MaterialLibrary,
    entry: &MaterialEntry,
    hovered: Option<&str>,
    t: &Translations,
    commands: &mut Vec<String>,
    close: &mut bool,
    next_hovered: &mut Option<String>,
) {
    row.set_hovered(hovered == Some(entry.name.as_str()));
    let mut is_hovered = false;
    let mut clicked_delete = false;

    for column in LibraryColumn::ALL {
        let text = column.text(entry);
        row.col(|ui| {
            ui.centered_and_justified(|ui| {
                ui.add(egui::Label::new(text).selectable(false));
            });
        });
    }

    let (_, delete_cell) = row.col(|ui| {
        // The default library ships with the software and is read-only: only the user's own
        // file can lose an entry.
        if source == MaterialLibrary::User {
            let delete = ui.add(egui::Button::new("×").small());
            is_hovered |= delete.hovered();
            if delete.clicked() {
                clicked_delete = true;
                commands.push(material_user_delete_command(&entry.name));
            }
            delete.on_hover_text(t.button_delete);
        }
    });
    is_hovered |= delete_cell.hovered();

    // `row.response()` is only valid once a cell exists, so it is taken here, at the end of the
    // row; the row is hovered over any of its cells.
    let response = row.response();
    is_hovered |= response.hovered();
    if response.clicked() && !clicked_delete {
        commands.push(material_add_command(source, &entry.name));
        *close = true;
    }

    if is_hovered {
        *next_hovered = Some(entry.name.clone());
    }
}

/// Draws the material library dialog while it is open.
pub(crate) fn material_library_dialog(
    mut contexts: EguiContexts,
    mut dialog: ResMut<MaterialLibraryDialog>,
    default: Res<DefaultMaterials>,
    user: Res<UserMaterials>,
    look: DialogLook,
    mut requests: MessageWriter<CommandRequest>,
    mut redraw: MessageWriter<RequestRedraw>,
) {
    if !dialog.open {
        return;
    }
    let Ok(ctx) = contexts.ctx_mut() else {
        return;
    };
    let t = look.language.translations();
    let colors = *look.colors;
    let source = dialog.source;
    let entries: &[MaterialEntry] = match source {
        MaterialLibrary::Default => default.records(),
        MaterialLibrary::User => user.records(),
    };
    let width = dialog_width(ctx.content_rect().width());

    let mut answer = LibraryDialogAnswer::default();

    let handle_id = modal_drag::drag_handle_id(egui::Id::new(MODAL_ID));
    let dragging = ctx.is_being_dragged(handle_id);
    let gesture_changed = dragging != dialog.grab.is_some();
    if !dragging {
        dialog.grab = None;
    }
    let pointer = ctx.input(|i| i.pointer.latest_pos());
    let view_centre = ctx.content_rect().center();
    let placement = modal_drag::placement(dialog.offset, dialog.grab, pointer, view_centre);
    let before = dialog.offset;

    // Borrowed field by field, which `ResMut`'s deref cannot hand out separately.
    let dialog = &mut *dialog;
    let state = LibraryTableState {
        filters: &mut dialog.filters,
        sort: &mut dialog.sort,
        hovered: &mut dialog.hovered,
    };
    let modal = egui::Modal::new(MODAL_ID.into())
        .area(modal_drag::modal_area(egui::Id::new(MODAL_ID), placement))
        .frame(modal_drag::modal_frame(ctx, colors))
        .show(ctx, |ui| {
            ui.set_width(width);
            ui.visuals_mut().override_text_color =
                Some(chrome::foregrounds(colors.background_frame).strong);
            modal_drag::drag_title(ui, handle_id, t.material_library_title);
            ui.separator();
            answer = library_dialog_body(ui, source, entries, state, t, colors);
        });

    // `Esc` and a click on the backdrop both close the dialog.
    if modal.should_close() {
        answer.close = true;
    }

    if dragging {
        dialog.follow(modal.response.rect.center(), view_centre, pointer);
    }

    // A row act adds to the project (or deletes from the user library): the dialog is done with
    // it and closes.
    let acted = !answer.commands.is_empty();
    for line in answer.commands {
        requests.write(CommandRequest::new(line));
    }
    if answer.close || acted {
        dialog.close();
    }
    if gesture_changed || dialog.offset != before || answer.close || acted {
        redraw.write(RequestRedraw);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::Language;

    /// A steel-like library entry: `name` and `standard`, Young's modulus in GPa, yield and
    /// tensile strength in MPa and density in kg/m3; the other characteristics are the usual
    /// steel values.
    fn entry(
        name: &str,
        standard: Option<&str>,
        young: f64,
        yield_strength: f64,
        tensile_strength: f64,
        density: f64,
    ) -> MaterialEntry {
        MaterialEntry {
            name: name.to_owned(),
            standard: standard.map(str::to_owned),
            young,
            poisson: 0.3,
            shear: 81.0,
            density,
            expansion: 12.0,
            yield_strength,
            tensile_strength,
            conductivity: 50.0,
            specific_heat: 450.0,
        }
    }

    /// Four steel entries in file order.
    fn steel_entries() -> Vec<MaterialEntry> {
        vec![
            entry("S235", Some("EN 10025-2"), 210.0, 235.0, 360.0, 7850.0),
            entry("S355", Some("EN 10025-2"), 210.0, 355.0, 510.0, 7850.0),
            entry("S460", Some("EN 10025-3"), 210.0, 460.0, 540.0, 7850.0),
            entry(
                "A572 Gr 50",
                Some("ASTM A572/A572M"),
                200.0,
                345.0,
                450.0,
                7850.0,
            ),
        ]
    }

    /// The column index of `field`.
    fn field_column(field: MaterialField) -> usize {
        LibraryColumn::ALL
            .iter()
            .position(|column| *column == LibraryColumn::Field(field))
            .expect("every characteristic is a column")
    }

    /// No filter in force.
    fn no_filters() -> [String; COLUMN_COUNT] {
        std::array::from_fn(|_| String::new())
    }

    #[test]
    fn opening_centres_the_dialog_on_a_library_and_resets_the_table() {
        let mut dialog = MaterialLibraryDialog::default();
        dialog.filters[0] = "s2".to_owned();
        dialog.sort = Some(Sort {
            column: 2,
            descending: true,
        });
        dialog.hovered = Some("S235".to_owned());
        dialog.offset = egui::vec2(-40.0, 12.0);
        dialog.grab = Some(egui::vec2(1.0, 2.0));

        dialog.open(MaterialLibrary::User);
        assert!(dialog.is_open());
        assert_eq!(dialog.source, MaterialLibrary::User);
        assert_eq!(dialog.offset, egui::Vec2::ZERO);
        assert_eq!(dialog.grab, None);
        assert_eq!(dialog.filters, no_filters(), "a fresh open filters nothing");
        assert_eq!(dialog.sort, None);
        assert_eq!(dialog.hovered, None);
        dialog.close();
        assert!(!dialog.is_open());
    }

    #[test]
    fn typing_in_a_column_filters_the_rows_to_those_whose_cell_contains_the_text() {
        let entries = steel_entries();
        let names = |filters: &[String; COLUMN_COUNT]| -> Vec<String> {
            visible_rows(&entries, filters, None)
                .iter()
                .map(|entry| entry.name.clone())
                .collect()
        };

        // Name column: `s4` keeps only `S460` (surrounding spaces and case are ignored).
        let mut filters = no_filters();
        filters[0] = " s4 ".to_owned();
        assert_eq!(names(&filters), ["S460"]);

        // Standard column: `10025-3` keeps only the standard that carries it.
        let mut filters = no_filters();
        filters[1] = "10025-3".to_owned();
        assert_eq!(names(&filters), ["S460"]);

        // Yield column: `34` matches the cell text `345`.
        let mut filters = no_filters();
        filters[field_column(MaterialField::Yield)] = "34".to_owned();
        assert_eq!(names(&filters), ["A572 Gr 50"]);

        // Two filters narrow together: `s3` in the name and `10025-2` in the standard.
        let mut filters = no_filters();
        filters[0] = "s3".to_owned();
        filters[1] = "10025-2".to_owned();
        assert_eq!(names(&filters), ["S355"]);

        // A filter nothing matches leaves no row.
        let mut filters = no_filters();
        filters[0] = "titanium".to_owned();
        assert!(names(&filters).is_empty());
    }

    #[test]
    fn a_column_sorts_by_value_and_reverses_on_the_second_click() {
        let filters = no_filters();
        let mut samples = steel_entries();
        samples.push(entry("Light", None, 90.0, 100.0, 120.0, 2700.0));
        let column = field_column(MaterialField::Young);
        let names = |sort: Option<Sort>| -> Vec<String> {
            visible_rows(&samples, &filters, sort)
                .iter()
                .map(|entry| entry.name.clone())
                .collect()
        };

        // Young's modulus sorts by value (`90` before `200`, not after it as text would), and
        // the ties keep the name order.
        assert_eq!(
            names(Some(Sort {
                column,
                descending: false
            })),
            ["Light", "A572 Gr 50", "S235", "S355", "S460"]
        );
        assert_eq!(
            names(Some(Sort {
                column,
                descending: true
            })),
            ["S460", "S355", "S235", "A572 Gr 50", "Light"]
        );

        // No sort keeps the file order.
        assert_eq!(names(None), ["S235", "S355", "S460", "A572 Gr 50", "Light"]);

        // The sort key of a column: numeric for a characteristic, none for the two text ones.
        let entries = steel_entries();
        assert_eq!(LibraryColumn::Name.number(&entries[0]), None);
        assert_eq!(LibraryColumn::Standard.number(&entries[0]), None);
        assert_eq!(
            LibraryColumn::Field(MaterialField::Density).number(&entries[0]),
            Some(7850.0)
        );

        // A header click sorts ascending first, a second click reverses it, and another column
        // starts ascending again.
        assert_eq!(
            toggled_sort(None, 0),
            Sort {
                column: 0,
                descending: false
            }
        );
        let first = toggled_sort(None, 2);
        assert!(!first.descending);
        assert!(toggled_sort(Some(first), 2).descending);
        assert_eq!(
            toggled_sort(Some(first), 3),
            Sort {
                column: 3,
                descending: false
            }
        );
    }

    #[test]
    fn the_dialog_width_fits_the_columns_and_the_viewport() {
        // The dialog is wide enough for every column, the action column included.
        const { assert!(DIALOG_WIDTH >= TABLE_WIDTH + 2.0 * BODY_MARGIN) };
        assert_eq!(dialog_width(1600.0), DIALOG_WIDTH);
        assert_eq!(dialog_width(1280.0), DIALOG_WIDTH);
        // A narrow window: the viewport less the margin, never below the minimum.
        assert_eq!(dialog_width(700.0), 700.0 - VIEW_MARGIN);
        assert_eq!(dialog_width(300.0), DIALOG_WIDTH_MIN);
    }

    /// What one headless pass of the table painted and asked for.
    struct Pass {
        /// The text painted, each with the rectangle it took.
        labels: Vec<(String, egui::Rect)>,
        /// Every filled rectangle painted, with its fill colour.
        fills: Vec<(egui::Rect, egui::Color32)>,
        /// What the pass queued.
        answer: LibraryDialogAnswer,
    }

    /// The dialog's table driven headlessly, pass after pass: the filters, the sort and the
    /// hovered row survive between passes.
    struct Sheet {
        ctx: egui::Context,
        input: egui::RawInput,
        filters: [String; COLUMN_COUNT],
        sort: Option<Sort>,
        hovered: Option<String>,
    }

    impl Sheet {
        fn new() -> Self {
            let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1200.0, 520.0));
            Self {
                ctx: egui::Context::default(),
                input: egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                filters: no_filters(),
                sort: None,
                hovered: None,
            }
        }

        /// One pass of the dialog's body with `events` feeding the pointer.
        fn pass(
            &mut self,
            source: MaterialLibrary,
            entries: &[MaterialEntry],
            events: Vec<egui::Event>,
        ) -> Pass {
            self.input.events = events;
            let t = Language::English.translations();
            let Sheet {
                ctx,
                input,
                filters,
                sort,
                hovered,
            } = self;
            let mut answer = LibraryDialogAnswer::default();
            let mut output = ctx.run_ui(input.clone(), |ui| {
                ui.set_width(DIALOG_WIDTH);
                answer = library_dialog_body(
                    ui,
                    source,
                    entries,
                    LibraryTableState {
                        filters,
                        sort,
                        hovered,
                    },
                    t,
                    GuiColors::default(),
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
                answer,
            }
        }
    }

    /// Hovers, presses and releases the point `at`, answering what the last pass queued.
    fn click_at(
        sheet: &mut Sheet,
        source: MaterialLibrary,
        entries: &[MaterialEntry],
        at: egui::Pos2,
    ) -> LibraryDialogAnswer {
        let modifiers = egui::Modifiers::default();
        let button = |pos: egui::Pos2, pressed: bool| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers,
        };
        let _ = sheet.pass(source, entries, vec![egui::Event::PointerMoved(at)]);
        let _ = sheet.pass(source, entries, vec![button(at, true)]);
        sheet.pass(source, entries, vec![button(at, false)]).answer
    }

    /// The centre of the text painted as `text` in `pass`.
    fn text_centre(pass: &Pass, text: &str) -> egui::Pos2 {
        pass.labels
            .iter()
            .find(|(painted, _)| painted == text)
            .map(|(_, rect)| rect.center())
            .unwrap_or_else(|| {
                panic!(
                    "`{text}` is not painted: {:?}",
                    pass.labels
                        .iter()
                        .map(|(painted, _)| painted.as_str())
                        .collect::<Vec<_>>()
                )
            })
    }

    #[test]
    fn the_table_lists_the_entries_with_their_characteristics_and_queues_nothing_without_a_click() {
        let entries = steel_entries();
        let mut sheet = Sheet::new();
        let pass = sheet.pass(MaterialLibrary::Default, &entries, Vec::new());
        let painted: Vec<&str> = pass.labels.iter().map(|(text, _)| text.as_str()).collect();
        for expected in ["S235", "S355", "EN 10025-2", "210", "235", "360", "7850"] {
            assert!(
                painted.contains(&expected),
                "`{expected}` is missing: {painted:?}"
            );
        }
        // The headers carry the symbols and units of the characteristics.
        for header in ["E GPa", "fy MPa", "fu MPa", "ρ kg/m3", "nu"] {
            assert!(
                painted.contains(&header),
                "the header `{header}` is missing: {painted:?}"
            );
        }
        // Yield strength is the first characteristic column, the tensile strength the second:
        // the header line paints them right after the name and the standard.
        assert_eq!(
            &LibraryColumn::ALL[2..4],
            &[
                LibraryColumn::Field(MaterialField::Yield),
                LibraryColumn::Field(MaterialField::Tensile)
            ]
        );
        let x = |header: &str| {
            pass.labels
                .iter()
                .find(|(text, _)| text == header)
                .map(|(_, rect)| rect.min.x)
                .unwrap_or_else(|| panic!("the header `{header}` is not painted"))
        };
        assert!(
            x("fy MPa") < x("fu MPa") && x("fu MPa") < x("E GPa"),
            "the strengths come first: {:?}",
            pass.labels
                .iter()
                .filter(|(text, _)| text.ends_with("MPa") || text.ends_with("GPa"))
                .collect::<Vec<_>>()
        );
        assert_eq!(pass.answer, LibraryDialogAnswer::default());
        // The default library is read-only: no delete button is painted.
        assert!(!painted.contains(&"×"), "{painted:?}");
    }

    #[test]
    fn a_click_on_a_row_adds_the_entry_to_the_project_and_closes_the_dialog() {
        let entries = steel_entries();
        let mut sheet = Sheet::new();
        let first = sheet.pass(MaterialLibrary::Default, &entries, Vec::new());
        let row = text_centre(&first, "S355");
        let answer = click_at(&mut sheet, MaterialLibrary::Default, &entries, row);
        assert_eq!(answer.commands, ["material add default \"S355\""]);
        assert!(answer.close, "the row act closes the dialog");

        // The user library queues its own library name.
        let mut sheet = Sheet::new();
        let first = sheet.pass(MaterialLibrary::User, &entries, Vec::new());
        let row = text_centre(&first, "S235");
        let answer = click_at(&mut sheet, MaterialLibrary::User, &entries, row);
        assert_eq!(answer.commands, ["material add user \"S235\""]);
        assert!(answer.close);
    }

    #[test]
    fn the_cross_of_the_user_library_deletes_the_entry_without_adding_it() {
        let entries = steel_entries();
        let mut sheet = Sheet::new();
        let first = sheet.pass(MaterialLibrary::User, &entries, Vec::new());
        let cross = text_centre(&first, "×");
        let answer = click_at(&mut sheet, MaterialLibrary::User, &entries, cross);
        assert_eq!(answer.commands, ["material user delete \"S235\""]);
    }

    #[test]
    fn clicking_a_filter_field_and_typing_narrows_the_rows() {
        let entries = steel_entries();
        let name_header = Language::English.translations().material_name;
        let mut sheet = Sheet::new();
        let first = sheet.pass(MaterialLibrary::Default, &entries, Vec::new());
        let header = text_centre(&first, name_header);
        // The filter row sits right under the header row: the name column's box is the widest
        // field of that line (the narrow boxes to its right are the characteristic filters).
        let field = first
            .fills
            .iter()
            .filter(|(rect, _)| {
                rect.min.y > header.y && rect.width() > 100.0 && rect.height() < ROW_HEIGHT
            })
            .min_by(|a, b| a.0.min.y.partial_cmp(&b.0.min.y).unwrap())
            .map(|(rect, _)| rect.center())
            .unwrap_or_else(|| panic!("no filter field is painted: {:?}", first.fills));

        // A click on the field focuses it (the table's row click does not steal the click), then
        // typing filters the rows.
        let modifiers = egui::Modifiers::default();
        let button = |pos: egui::Pos2, pressed: bool| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers,
        };
        let _ = sheet.pass(
            MaterialLibrary::Default,
            &entries,
            vec![egui::Event::PointerMoved(field)],
        );
        let _ = sheet.pass(
            MaterialLibrary::Default,
            &entries,
            vec![button(field, true)],
        );
        let _ = sheet.pass(
            MaterialLibrary::Default,
            &entries,
            vec![button(field, false)],
        );
        let _ = sheet.pass(
            MaterialLibrary::Default,
            &entries,
            vec![egui::Event::Text("s4".to_owned())],
        );
        assert_eq!(sheet.filters[0], "s4", "the click focused the name filter");

        let narrowed = sheet.pass(MaterialLibrary::Default, &entries, Vec::new());
        let painted: Vec<&str> = narrowed
            .labels
            .iter()
            .map(|(text, _)| text.as_str())
            .collect();
        assert!(painted.contains(&"S460"), "{painted:?}");
        assert!(!painted.contains(&"S235"), "{painted:?}");
        assert!(!painted.contains(&"S355"), "{painted:?}");
    }

    #[test]
    fn a_header_click_sorts_its_column_and_a_filter_narrows_the_rows_painted() {
        let entries = steel_entries();
        let name_header = Language::English.translations().material_name;
        let mut sheet = Sheet::new();
        let first = sheet.pass(MaterialLibrary::Default, &entries, Vec::new());
        let header = text_centre(&first, name_header);
        let _ = click_at(&mut sheet, MaterialLibrary::Default, &entries, header);
        assert_eq!(
            sheet.sort,
            Some(Sort {
                column: 0,
                descending: false
            }),
            "a click on the Name header sorts the name column"
        );
        // The sorted header carries the ascending mark.
        let sorted = sheet.pass(MaterialLibrary::Default, &entries, Vec::new());
        let ascending = format!("{name_header} ▲");
        assert!(
            sorted.labels.iter().any(|(text, _)| *text == ascending),
            "{:?}",
            sorted.labels
        );
        // A second click reverses it.
        let header = text_centre(&sorted, &ascending);
        let _ = click_at(&mut sheet, MaterialLibrary::Default, &entries, header);
        assert_eq!(
            sheet.sort,
            Some(Sort {
                column: 0,
                descending: true
            })
        );

        // A filter typed in the name column hides the rows that do not match.
        sheet.filters[0] = "s4".to_owned();
        let filtered = sheet.pass(MaterialLibrary::Default, &entries, Vec::new());
        let painted: Vec<&str> = filtered
            .labels
            .iter()
            .map(|(text, _)| text.as_str())
            .collect();
        assert!(painted.contains(&"S460"), "{painted:?}");
        assert!(!painted.contains(&"S235"), "{painted:?}");
        assert!(!painted.contains(&"S355"), "{painted:?}");
    }

    #[test]
    fn hovering_a_row_lights_its_band() {
        let entries = steel_entries();
        let band = GuiColors::default()
            .background_highlighted
            .gamma_multiply(HOVER_ALPHA);
        let mut sheet = Sheet::new();
        let first = sheet.pass(MaterialLibrary::Default, &entries, Vec::new());
        let row = text_centre(&first, "S355");
        // Two passes: the row mirrors its hover state from the pass before.
        let _ = sheet.pass(
            MaterialLibrary::Default,
            &entries,
            vec![egui::Event::PointerMoved(row)],
        );
        let hovered = sheet.pass(
            MaterialLibrary::Default,
            &entries,
            vec![egui::Event::PointerMoved(row)],
        );
        assert_eq!(sheet.hovered.as_deref(), Some("S355"));
        assert!(
            hovered.fills.iter().any(|(_, fill)| *fill == band),
            "the hovered row paints the highlighted band: {:?}",
            hovered.fills
        );
    }
}
