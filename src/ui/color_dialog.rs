//! The colour dialog every colour swatch of the interface opens.
//!
//! One dialog for every colour setting, laid out like Blender's colour picker: a hue/saturation
//! wheel with a value slider beside it, a row of `RGB` / `HSV` / `Hex` mode tabs and the fields of
//! the open mode, followed - for a colour that carries a transparency - by the `A` factor in
//! percent. The hex field parses with [`crate::app::settings::parse_hex`], the one syntax the
//! commands and `current.toml` accept, so a value copied out of the console can be pasted into it.
//! Every mode edits the same colour through one HSV picker state, so a grey colour keeps the hue
//! the user dragged.
//!
//! A colour that must stay opaque - the viewport background, the application surfaces, the
//! command line - opens the same dialog with `alpha: false`: the `A` row is left out and the
//! colour keeps its full alpha through every edit of the other fields.

use bevy_egui::egui;
use egui::ecolor::Hsva;

use crate::app::settings::{format_hex, parse_hex};
use crate::i18n::Translations;

use super::chrome;

/// Width of the dialog, in egui points.
const DIALOG_WIDTH: f32 = 196.0;

/// Diameter of the hue/saturation wheel, in egui points.
const WHEEL_SIZE: f32 = 164.0;

/// Width of the value slider beside the wheel, in egui points.
const VALUE_SLIDER_WIDTH: f32 = 14.0;

/// Space between the wheel and the value slider, in egui points.
const SLIDER_GAP: f32 = 8.0;

/// Width of the ring painted around the wheel, in egui points.
const WHEEL_STROKE: f32 = 1.0;

/// Number of wedges the wheel is painted with.
const WHEEL_SEGMENTS: usize = 96;

/// Number of radial bands the wheel is painted with.
const WHEEL_RINGS: usize = 3;

/// Radius of the ring that marks the picked hue and saturation, in egui points.
const MARKER_RADIUS: f32 = 3.5;

/// Height of one row of the channel fields, in egui points.
const ROW_HEIGHT: f32 = 20.0;

/// Width of one channel field, in egui points: the value is flush right inside it, like a bar.
const FIELD_WIDTH: f32 = 84.0;

/// Space between two mode tabs, in egui points.
const TAB_GAP: f32 = 2.0;

/// One frame of [`color_edit_button`].
pub(crate) struct ColorEdit {
    /// The click target of the swatch, for hover highlighting.
    pub(crate) response: egui::Response,
    /// Whether the dialog is open at the end of this frame.
    pub(crate) open: bool,
}

impl ColorEdit {
    /// Whether this frame wrote a new colour.
    pub(crate) fn changed(&self) -> bool {
        self.response.changed()
    }

    /// Whether the pointer is over the swatch.
    pub(crate) fn hovered(&self) -> bool {
        self.response.hovered()
    }
}

/// The mode of the fields under the wheel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    /// `R`, `G` and `B` as `0 … 255`.
    Rgb,
    /// `H`, `S` and `V` as `0 … 1`.
    Hsv,
    /// The `#RRGGBB` / `#RRGGBBAA` text field.
    Hex,
}

/// The picker the dialog edits: its mode, the HSV it works in and the colour that HSV last
/// produced.
///
/// The HSV is the state and the colour is derived from it - dragging the wheel of a grey colour,
/// where the hue shows nowhere, keeps the hue, so raising the saturation later shows the one that
/// was dragged. `shown` is the colour the picker itself last wrote, so a colour changed from
/// outside it - the hex field, the RGB fields, the caller - refreshes the HSV instead of being
/// overwritten.
#[derive(Clone, Copy)]
struct Picker {
    /// The fields shown under the wheel.
    mode: Mode,
    /// The hue, saturation, value and alpha the wheel and the fields work in.
    hsva: Hsva,
    /// The colour these values last wrote.
    shown: egui::Color32,
}

impl Picker {
    /// A picker on `color`, showing the `RGB` fields.
    fn of(color: egui::Color32) -> Self {
        Self {
            mode: Mode::Rgb,
            hsva: color.into(),
            shown: color,
        }
    }
}

/// A colour swatch that opens the colour dialog when clicked.
///
/// `alpha` tells the dialog whether the colour stores a transparency: the `A` row is offered and
/// any alpha may be typed. `t` names the mode tabs and the channel fields in the interface
/// language.
pub(crate) fn color_edit_button(
    ui: &mut egui::Ui,
    color: &mut egui::Color32,
    alpha: bool,
    t: &Translations,
) -> ColorEdit {
    let popup_id = ui.auto_id_with("color-popup");
    let open_before = egui::Popup::is_id_open(ui.ctx(), popup_id);
    let mut response = swatch(ui, *color, open_before);

    let edited = egui::Popup::menu(&response)
        .id(popup_id)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| dialog(ui, color, alpha, t, popup_id))
        .is_some_and(|shown| shown.inner);
    if edited {
        response.mark_changed();
    }
    let open = egui::Popup::is_id_open(ui.ctx(), popup_id);

    ColorEdit { response, open }
}

/// Draws the swatch button and returns its response.
fn swatch(ui: &mut egui::Ui, color: egui::Color32, open: bool) -> egui::Response {
    let size = ui.spacing().interact_size;
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());

    if ui.is_rect_visible(rect) {
        let visuals = if open {
            &ui.visuals().widgets.open
        } else {
            ui.style().interact(&response)
        };
        let rect = rect.expand(visuals.expansion);
        let stroke_width = 1.0;
        egui::widgets::color_picker::show_color_at(ui.painter(), color, rect.shrink(stroke_width));
        let corner_radius = visuals.corner_radius.at_most(2);
        ui.painter().rect_stroke(
            rect,
            corner_radius,
            (stroke_width, visuals.bg_fill),
            egui::StrokeKind::Inside,
        );
    }

    response
}

/// Draws the body of the dialog and reports whether it wrote `color`.
fn dialog(
    ui: &mut egui::Ui,
    color: &mut egui::Color32,
    alpha: bool,
    t: &Translations,
    popup_id: egui::Id,
) -> bool {
    ui.set_width(DIALOG_WIDTH);
    let state_id = popup_id.with("picker");
    let mut picker = ui
        .data(|data| data.get_temp::<Picker>(state_id))
        .unwrap_or_else(|| Picker::of(*color));
    if picker.shown != *color {
        picker.hsva = (*color).into();
        picker.shown = *color;
    }
    let mut changed = false;

    // The wheel and the value slider edit the HSV state; the colour follows at once, so the fields
    // below show what the wheel picked.
    if wheel(ui, &mut picker.hsva) {
        changed |= write_hsva(&mut picker, color);
    }

    ui.add_space(6.0);
    mode_tabs(ui, &mut picker.mode, t);
    ui.add_space(4.0);

    match picker.mode {
        Mode::Rgb => {
            if rgb_fields(ui, color, t) {
                changed = true;
                picker.hsva = (*color).into();
                picker.shown = *color;
            }
        }
        Mode::Hsv => {
            if hsv_fields(ui, &mut picker.hsva, t) {
                changed |= write_hsva(&mut picker, color);
            }
        }
        Mode::Hex => {
            if hex_field(ui, color, popup_id.with("hex")) {
                changed = true;
                picker.hsva = (*color).into();
                picker.shown = *color;
            }
        }
    }

    // The alpha factor is its own row in every mode, so a colour's transparency is always one
    // field away.
    if alpha && alpha_row(ui, color, t) {
        picker.hsva.a = f32::from(color.a()) / 255.0;
        picker.shown = *color;
        changed = true;
    }

    ui.data_mut(|data| data.insert_temp(state_id, picker));
    changed
}

/// Writes the colour `picker`'s HSV describes into `color`, reporting whether it changed.
fn write_hsva(picker: &mut Picker, color: &mut egui::Color32) -> bool {
    let next: egui::Color32 = picker.hsva.into();
    if next == picker.shown {
        return false;
    }
    picker.shown = next;
    *color = next;
    true
}

/// The `RGB` / `HSV` / `Hex` tabs under the wheel; the open one is lit like a chosen tab.
fn mode_tabs(ui: &mut egui::Ui, mode: &mut Mode, t: &Translations) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = TAB_GAP;
        let width = (DIALOG_WIDTH - 2.0 * TAB_GAP) / 3.0;
        let height = ui.spacing().interact_size.y;
        for (tab, label) in [
            (Mode::Rgb, t.color_mode_rgb),
            (Mode::Hsv, t.color_mode_hsv),
            (Mode::Hex, t.color_mode_hex),
        ] {
            let button = egui::Button::new(label).selected(*mode == tab);
            if ui.add_sized([width, height], button).clicked() {
                *mode = tab;
            }
        }
    });
}

/// One row of the fields: the name flush left, the field flush right inside a bar of its own -
/// the layout Blender's picker uses for its channel rows.
fn field_row(
    ui: &mut egui::Ui,
    name: &str,
    field: impl FnOnce(&mut egui::Ui) -> egui::Response,
) -> egui::Response {
    ui.allocate_ui_with_layout(
        egui::vec2(DIALOG_WIDTH, ROW_HEIGHT),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.label(name);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.allocate_ui_with_layout(
                    egui::vec2(FIELD_WIDTH, ROW_HEIGHT),
                    egui::Layout::right_to_left(egui::Align::Center),
                    |ui| field(ui),
                )
                .inner
            })
            .inner
        },
    )
    .inner
}

/// The `R`, `G` and `B` fields (`0 … 255`), reporting whether one of them changed the colour.
fn rgb_fields(ui: &mut egui::Ui, color: &mut egui::Color32, t: &Translations) -> bool {
    let [red, green, blue, alpha_byte] = color.to_srgba_unmultiplied();
    let (mut r, mut g, mut b) = (red, green, blue);
    field_row(ui, t.color_red, |ui| {
        ui.add(egui::DragValue::new(&mut r).range(0..=255))
    });
    field_row(ui, t.color_green, |ui| {
        ui.add(egui::DragValue::new(&mut g).range(0..=255))
    });
    field_row(ui, t.color_blue, |ui| {
        ui.add(egui::DragValue::new(&mut b).range(0..=255))
    });
    if (r, g, b) == (red, green, blue) {
        return false;
    }
    *color = egui::Color32::from_rgba_unmultiplied(r, g, b, alpha_byte);
    true
}

/// The `H`, `S` and `V` fields (`0 … 1`), reporting whether one of them changed the HSV state.
fn hsv_fields(ui: &mut egui::Ui, hsva: &mut Hsva, t: &Translations) -> bool {
    let (hue, saturation, value) = (hsva.h, hsva.s, hsva.v);
    let (mut h, mut s, mut v) = (hue, saturation, value);
    let edit = |ui: &mut egui::Ui, channel: &mut f32| {
        ui.add(
            egui::DragValue::new(channel)
                .range(0.0..=1.0)
                .speed(0.005)
                .fixed_decimals(3),
        )
    };
    field_row(ui, t.color_hue, |ui| edit(ui, &mut h));
    field_row(ui, t.color_saturation, |ui| edit(ui, &mut s));
    field_row(ui, t.color_value, |ui| edit(ui, &mut v));
    if (h, s, v) == (hue, saturation, value) {
        return false;
    }
    hsva.h = h;
    hsva.s = s;
    hsva.v = v;
    true
}

/// The `A` row: the alpha factor in percent, the RGB channels kept as they are.
fn alpha_row(ui: &mut egui::Ui, color: &mut egui::Color32, t: &Translations) -> bool {
    let mut percent = percent_of(color.a());
    let edit = field_row(ui, t.color_alpha, |ui| {
        ui.add(
            egui::DragValue::new(&mut percent)
                .range(0..=100)
                .suffix("%"),
        )
    });
    if !edit.changed() {
        return false;
    }
    let [red, green, blue, _] = color.to_srgba_unmultiplied();
    let alpha_byte = alpha_of_percent(percent);
    let next = egui::Color32::from_rgba_unmultiplied(red, green, blue, alpha_byte);
    if next == *color {
        return false;
    }
    *color = next;
    true
}

/// Draws the hue/saturation wheel with the value slider beside it, reporting whether an
/// interaction changed `hsva`.
fn wheel(ui: &mut egui::Ui, hsva: &mut Hsva) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = SLIDER_GAP;
        changed |= hue_wheel(ui, hsva);
        changed |= value_slider(ui, hsva);
    });
    changed
}

/// The hue/saturation disc: the hue runs clockwise from red at the bottom and the saturation from
/// the white centre to the rim - the orientation Blender's wheel has.
fn hue_wheel(ui: &mut egui::Ui, hsva: &mut Hsva) -> bool {
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(WHEEL_SIZE, WHEEL_SIZE),
        egui::Sense::click_and_drag(),
    );
    if !ui.is_rect_visible(rect) {
        return false;
    }
    let center = rect.center();
    let radius = rect.width() * 0.5 - WHEEL_STROKE;
    let edge = ui.visuals().widgets.noninteractive.bg_stroke;

    let mut changed = false;
    if let Some(pos) = response.interact_pointer_pos() {
        let offset = pos - center;
        let distance = offset.length();
        // A press in one of the frame's corners picks nothing; a drag that leaves the disc is
        // held on the rim.
        if distance <= radius || response.dragged() {
            let hue = hue_of(offset);
            let saturation = (distance / radius).clamp(0.0, 1.0);
            if hue != hsva.h || saturation != hsva.s {
                hsva.h = hue;
                hsva.s = saturation;
                changed = true;
            }
        }
    }

    let marker = wheel_marker_at(center, radius, hsva.h, hsva.s);
    let painter = ui.painter();
    painter.add(egui::Shape::mesh(wheel_mesh(center, radius)));
    painter.circle_stroke(center, radius, egui::Stroke::new(WHEEL_STROKE, edge.color));
    paint_marker(painter, marker);
    changed
}

/// The value bar beside the wheel: black at the bottom, the picked hue and saturation at full
/// value at the top.
fn value_slider(ui: &mut egui::Ui, hsva: &mut Hsva) -> bool {
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(VALUE_SLIDER_WIDTH, WHEEL_SIZE),
        egui::Sense::click_and_drag(),
    );
    if !ui.is_rect_visible(rect) {
        return false;
    }

    let mut changed = false;
    if let Some(pos) = response.interact_pointer_pos() {
        let value = 1.0 - ((pos.y - rect.top()) / rect.height()).clamp(0.0, 1.0);
        if value != hsva.v {
            hsva.v = value;
            changed = true;
        }
    }

    let edge = ui.visuals().widgets.noninteractive.bg_stroke;
    let painter = ui.painter();
    let top: egui::Color32 = Hsva::new(hsva.h, hsva.s, 1.0, 1.0).into();
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(rect.left_top(), top);
    mesh.colored_vertex(rect.right_top(), top);
    mesh.colored_vertex(rect.right_bottom(), egui::Color32::BLACK);
    mesh.colored_vertex(rect.left_bottom(), egui::Color32::BLACK);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    painter.add(egui::Shape::mesh(mesh));
    painter.rect_stroke(rect, 2.0, edge, egui::StrokeKind::Inside);

    // The handle: a white bar with a dark rim, so it reads on any value.
    let y = rect.top() + (1.0 - hsva.v) * rect.height();
    let handle = egui::Rect::from_min_max(
        egui::pos2(rect.left() - 1.0, y - 1.0),
        egui::pos2(rect.right() + 1.0, y + 1.0),
    );
    painter.rect_filled(
        handle.expand(1.0),
        1.0,
        egui::Color32::from_black_alpha(160),
    );
    painter.rect_filled(handle, 1.0, egui::Color32::WHITE);
    changed
}

/// The hue of a pointer offset from the wheel's centre: red at the bottom (`+y`), the hue growing
/// clockwise - the screen angle of the offset, shifted by a quarter turn.
fn hue_of(offset: egui::Vec2) -> f32 {
    let angle = offset.y.atan2(offset.x) - std::f32::consts::FRAC_PI_2;
    (angle / std::f32::consts::TAU).rem_euclid(1.0)
}

/// Where the marker of `(hue, saturation)` sits on the disc - the inverse of [`hue_of`].
fn wheel_marker_at(center: egui::Pos2, radius: f32, hue: f32, saturation: f32) -> egui::Pos2 {
    let angle = hue * std::f32::consts::TAU + std::f32::consts::FRAC_PI_2;
    center + egui::vec2(angle.cos(), angle.sin()) * (radius * saturation)
}

/// Paints the marker of the picked hue and saturation: a white ring with a dark rim, so it reads
/// on any hue.
fn paint_marker(painter: &egui::Painter, at: egui::Pos2) {
    painter.circle_stroke(
        at,
        MARKER_RADIUS + 0.75,
        egui::Stroke::new(1.5, egui::Color32::from_black_alpha(180)),
    );
    painter.circle_stroke(
        at,
        MARKER_RADIUS,
        egui::Stroke::new(1.25, egui::Color32::WHITE),
    );
}

/// The disc's triangles: `WHEEL_SEGMENTS` wedges of `WHEEL_RINGS` bands, each vertex coloured
/// with the hue and saturation at its angle and radius, at full value.
fn wheel_mesh(center: egui::Pos2, radius: f32) -> egui::Mesh {
    let mut mesh = egui::Mesh::default();
    for ring in 0..=WHEEL_RINGS {
        let saturation = ring as f32 / WHEEL_RINGS as f32;
        for segment in 0..WHEEL_SEGMENTS {
            let hue = segment as f32 / WHEEL_SEGMENTS as f32;
            let pos = wheel_marker_at(center, radius, hue, saturation);
            let color: egui::Color32 = Hsva::new(hue, saturation, 1.0, 1.0).into();
            mesh.vertices.push(egui::epaint::Vertex {
                pos,
                uv: egui::epaint::WHITE_UV,
                color,
            });
        }
    }
    let stride = WHEEL_SEGMENTS as u32;
    for ring in 0..WHEEL_RINGS as u32 {
        for segment in 0..stride {
            let next = (segment + 1) % stride;
            let inner = ring * stride + segment;
            let inner_next = ring * stride + next;
            let outer = (ring + 1) * stride + segment;
            let outer_next = (ring + 1) * stride + next;
            mesh.add_triangle(inner, inner_next, outer_next);
            mesh.add_triangle(inner, outer_next, outer);
        }
    }
    mesh
}

/// The hex text field: accepts `#RRGGBB` / `#RRGGBBAA`, with or without the `#`.
///
/// While the field holds the keyboard its text is kept as typed and a value `parse_hex` refuses
/// is tinted; the moment it loses focus the field shows the canonical text of the colour again.
fn hex_field(ui: &mut egui::Ui, color: &mut egui::Color32, id: egui::Id) -> bool {
    let mut text = ui
        .data(|data| data.get_temp::<String>(id))
        .unwrap_or_else(|| format_hex(*color));
    let valid = parse_hex(&text).is_some();
    let warning = chrome::warning(ui.visuals().window_fill);
    let edit = ui
        .scope(|ui| {
            if !valid {
                ui.visuals_mut().override_text_color = Some(warning);
            }
            ui.add(
                egui::TextEdit::singleline(&mut text)
                    .desired_width(f32::INFINITY)
                    .margin(egui::Margin::symmetric(2, 1)),
            )
        })
        .inner;

    let mut changed = false;
    if edit.changed()
        && let Some(parsed) = parse_hex(&text)
        && parsed != *color
    {
        *color = parsed;
        changed = true;
    }
    if edit.has_focus() {
        ui.data_mut(|data| data.insert_temp(id, text));
    } else {
        ui.data_mut(|data| data.remove::<String>(id));
    }
    changed
}

/// The alpha byte as the whole percent the `A` field shows.
fn percent_of(alpha: u8) -> u8 {
    ((u16::from(alpha) * 100 + 127) / 255) as u8
}

/// The alpha byte a whole percent of the `A` field stands for.
fn alpha_of_percent(percent: u8) -> u8 {
    ((u16::from(percent) * 255 + 50) / 100) as u8
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::Language;

    /// Every string the layout of `output` wrote.
    fn texts(output: &egui::FullOutput) -> Vec<String> {
        let mut texts = Vec::new();
        for clipped in &output.shapes {
            collect_text(&clipped.shape, &mut texts);
        }
        texts
    }

    /// Collects the text of every shape `shape` draws, descending into nested shapes.
    fn collect_text(shape: &egui::Shape, texts: &mut Vec<String>) {
        match shape {
            egui::Shape::Text(text) => texts.push(text.galley.text().to_owned()),
            egui::Shape::Vec(shapes) => {
                for shape in shapes {
                    collect_text(shape, texts);
                }
            }
            _ => {}
        }
    }

    /// Runs one frame of the dialog on `color`, with `mode` open, and returns the texts it wrote.
    fn pass(
        ctx: &egui::Context,
        id: egui::Id,
        mode: Mode,
        color: &mut egui::Color32,
        alpha: bool,
        t: &Translations,
    ) -> Vec<String> {
        let mut picker = Picker::of(*color);
        picker.mode = mode;
        ctx.data_mut(|data| data.insert_temp(id.with("picker"), picker));
        let mut output = ctx.run_ui(Default::default(), |ui| {
            dialog(ui, color, alpha, t, id);
        });
        output.textures_delta.clear();
        texts(&output)
    }

    #[test]
    fn a_percent_is_whole_and_reads_back_within_one_step() {
        assert_eq!(percent_of(255), 100);
        assert_eq!(percent_of(0), 0);
        assert_eq!(percent_of(191), 75);
        assert_eq!(alpha_of_percent(100), 255);
        assert_eq!(alpha_of_percent(0), 0);
        assert_eq!(alpha_of_percent(75), 191);
        // The field offers whole percents, so an alpha it reads back can differ by a step; the
        // alpha the colour carries is never rounded until the user edits the field.
        for alpha in 0..=255u8 {
            let back = alpha_of_percent(percent_of(alpha));
            assert!(
                back.abs_diff(alpha) <= 2,
                "alpha {alpha} read back as {back}"
            );
        }
    }

    #[test]
    fn the_wheel_puts_red_at_the_bottom_and_grows_the_hue_clockwise() {
        // Blender's orientation: red at the bottom, the hue growing clockwise.
        assert!(
            hue_of(egui::vec2(0.0, 1.0)).abs() < 1e-6,
            "the bottom is red"
        );
        assert!(
            (hue_of(egui::vec2(-1.0, 0.0)) - 0.25).abs() < 1e-6,
            "left is lime"
        );
        assert!(
            (hue_of(egui::vec2(0.0, -1.0)) - 0.5).abs() < 1e-6,
            "top is cyan"
        );
        assert!(
            (hue_of(egui::vec2(1.0, 0.0)) - 0.75).abs() < 1e-6,
            "right is violet"
        );

        // The marker's position is the inverse of the hue: it lies on the picked hue at the
        // picked saturation's distance from the centre.
        let center = egui::pos2(50.0, 50.0);
        let radius = 40.0;
        for hue in [0.0, 0.1, 0.25, 0.5, 0.75, 0.9] {
            for saturation in [0.0, 0.5, 1.0] {
                let offset = wheel_marker_at(center, radius, hue, saturation) - center;
                assert!((offset.length() - radius * saturation).abs() < 1e-4);
                if saturation > 0.0 {
                    let back = hue_of(offset);
                    let difference = (back - hue).abs();
                    assert!(
                        difference.min(1.0 - difference) < 1e-5,
                        "hue {hue} read back as {back}"
                    );
                }
            }
        }
    }

    #[test]
    fn the_wheel_is_a_painted_disc_of_the_whole_hue_circle() {
        let center = egui::pos2(50.0, 50.0);
        let mesh = wheel_mesh(center, 40.0);
        assert_eq!(mesh.vertices.len(), (WHEEL_RINGS + 1) * WHEEL_SEGMENTS);
        assert_eq!(mesh.indices.len(), WHEEL_RINGS * WHEEL_SEGMENTS * 6);
        // The centre is the white of zero saturation...
        assert_eq!(mesh.vertices[0].color, egui::Color32::WHITE);
        // ... and the rim runs the hue circle from red.
        let rim = &mesh.vertices[WHEEL_RINGS * WHEEL_SEGMENTS..];
        assert_eq!(rim[0].color.to_srgba_unmultiplied(), [255, 0, 0, 255]);
        assert_ne!(rim[WHEEL_SEGMENTS / 2].color, rim[0].color);
    }

    #[test]
    fn the_picker_derives_the_colour_from_its_hsv() {
        // Red at full saturation and value is hue 0; the colour follows the wheel at once.
        let mut picker = Picker {
            mode: Mode::Hsv,
            hsva: Hsva::new(0.0, 1.0, 1.0, 1.0),
            shown: egui::Color32::BLACK,
        };
        let mut color = egui::Color32::BLACK;
        assert!(write_hsva(&mut picker, &mut color));
        assert_eq!(color.to_srgba_unmultiplied(), [255, 0, 0, 255]);
        // Writing the same values again writes nothing.
        assert!(!write_hsva(&mut picker, &mut color));

        // A grey keeps its hue: raising the saturation later brings the dragged hue back.
        picker.hsva = Hsva::new(0.6, 0.0, 1.0, 1.0);
        assert!(write_hsva(&mut picker, &mut color));
        assert_eq!(color.to_srgba_unmultiplied()[..3], [255, 255, 255]);
        picker.hsva.s = 1.0;
        assert!(write_hsva(&mut picker, &mut color));
        let [red, _, blue, _] = color.to_srgba_unmultiplied();
        assert!(blue > red, "hue 0.6 is no longer the blue side: {color:?}");
    }

    #[test]
    fn the_dialog_offers_rgb_and_adds_the_alpha_field_only_when_it_carries_one() {
        let ctx = egui::Context::default();
        let t = Language::English.translations();
        let id = egui::Id::new("rgba");

        let mut opaque = egui::Color32::from_rgb(0x10, 0x20, 0x30);
        let labels = pass(&ctx, id, Mode::Rgb, &mut opaque, false, t);
        for name in [t.color_red, t.color_green, t.color_blue] {
            assert!(labels.iter().any(|text| text == name), "{name} missing");
        }
        assert!(
            !labels.iter().any(|text| text == t.color_alpha),
            "an opaque colour offered the alpha field"
        );
        assert_eq!(opaque, egui::Color32::from_rgb(0x10, 0x20, 0x30));

        let mut translucent = egui::Color32::from_rgba_unmultiplied(0x10, 0x20, 0x30, 191);
        let labels = pass(&ctx, id, Mode::Rgb, &mut translucent, true, t);
        assert!(
            labels.iter().any(|text| text == t.color_alpha),
            "a translucent colour hid the alpha field"
        );
    }

    #[test]
    fn the_mode_tabs_switch_the_fields_under_the_wheel() {
        let ctx = egui::Context::default();
        let t = Language::English.translations();
        let id = egui::Id::new("modes");
        let mut color = egui::Color32::from_rgb(0x10, 0x20, 0x30);

        // The three tabs are written in every mode, the open one among them.
        for mode in [Mode::Rgb, Mode::Hsv, Mode::Hex] {
            let labels = pass(&ctx, id, mode, &mut color, true, t);
            for name in [t.color_mode_rgb, t.color_mode_hsv, t.color_mode_hex] {
                assert!(
                    labels.iter().any(|text| text == name),
                    "{mode:?}: {name} missing"
                );
            }
        }

        // `HSV` shows `H`, `S` and `V`, the alpha row, and none of the RGB channels.
        let labels = pass(&ctx, id, Mode::Hsv, &mut color, true, t);
        for name in [
            t.color_hue,
            t.color_saturation,
            t.color_value,
            t.color_alpha,
        ] {
            assert!(labels.iter().any(|text| text == name), "{name} missing");
        }
        assert!(!labels.iter().any(|text| text == t.color_red));

        // Laying the dialog out never changes the colour it shows.
        assert_eq!(color, egui::Color32::from_rgb(0x10, 0x20, 0x30));
    }

    #[test]
    fn the_hex_field_shows_the_canonical_text_and_accepts_one_with_an_alpha() {
        let ctx = egui::Context::default();
        let t = Language::English.translations();
        let mut color = egui::Color32::from_rgba_unmultiplied(0x1B, 0x1B, 0x1F, 217);

        let labels = pass(&ctx, egui::Id::new("hex"), Mode::Hex, &mut color, true, t);
        assert!(
            labels.iter().any(|text| text == "#1B1B1FD9"),
            "the hex field did not show the colour: {labels:?}"
        );

        // The hex syntax accepts an alpha factor, and the colour reads back unmultiplied.
        let parsed = parse_hex("#10203080").expect("the hex syntax accepts an alpha");
        assert_eq!(parsed.to_srgba_unmultiplied(), [0x10, 0x20, 0x30, 0x80]);
        assert_eq!(format_hex(parsed), "#10203080");
        // A six-digit value is opaque and prints back in six digits.
        let opaque = parse_hex("#112233").expect("a six-digit colour is opaque");
        assert!(opaque.is_opaque());
        assert_eq!(format_hex(opaque), "#112233");
        assert_eq!(parse_hex("#1122337"), None);
        assert_eq!(parse_hex("#GGHHII"), None);
    }

    #[test]
    fn an_opaque_dialog_keeps_the_colour_opaque() {
        let ctx = egui::Context::default();
        let t = Language::English.translations();
        let mut color = egui::Color32::from_rgb(0x10, 0x20, 0x30);
        let labels = pass(&ctx, egui::Id::new("kept"), Mode::Rgb, &mut color, false, t);
        assert!(!labels.iter().any(|text| text == t.color_alpha));
        assert!(color.is_opaque());
        assert_eq!(color.to_srgba_unmultiplied(), [0x10, 0x20, 0x30, 255]);
    }
}
