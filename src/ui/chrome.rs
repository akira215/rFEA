//! Shared chrome colours: the two surfaces of the interface and the foregrounds
//! that read on them.
//!
//! The scheme has exactly two surfaces, both user settings in `[colors]`
//! (`GuiColors::background_frame` / `GuiColors::background_dialog`):
//!
//! - **frame** - everything a bar or a dialog is *drawn on*: the application bar,
//!   the status bar along the bottom edge, the tool sidedock strip, the dialog
//!   frames and the tabs of a dialog that are not open;
//! - **dialog** - the raised surface that an open tab and its content share: the
//!   tool sidedock pane and every dialog body.
//!
//! A tab is drawn as part of the surface it opens: the open one takes the dialog
//! colour and runs into the content, the others stay flat on the frame colour.
//! Foregrounds are derived from the surface they sit on, so a user who picks a light
//! frame colour still gets readable icons and labels.

use bevy_egui::{egui, egui::Color32};

/// Foreground colours that read on a chrome surface.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Foregrounds {
    /// Glyph or label of a control that is neither open nor hovered.
    pub(crate) idle: Color32,
    /// ... of a control under the pointer.
    pub(crate) hovered: Color32,
    /// ... of the open tab, and of a title.
    pub(crate) strong: Color32,
}

/// Whether `color` is a dark surface.
///
/// Perceived brightness (ITU-R BT.601 weights), which is what decides whether white
/// or black chrome reads better on top of it.
pub(crate) fn is_dark(color: Color32) -> bool {
    let brightness =
        299 * u32::from(color.r()) + 587 * u32::from(color.g()) + 114 * u32::from(color.b());
    brightness < 128 * 1000
}

/// The foregrounds that read on `background`.
pub(crate) fn foregrounds(background: Color32) -> Foregrounds {
    if is_dark(background) {
        Foregrounds {
            idle: Color32::from_gray(0x86),
            hovered: Color32::from_gray(0xC0),
            strong: Color32::from_gray(0xE6),
        }
    } else {
        Foregrounds {
            idle: Color32::from_gray(0x6E),
            hovered: Color32::from_gray(0x4A),
            strong: Color32::from_gray(0x20),
        }
    }
}

/// The fill of a tab: the raised surface when it is open or hovered, otherwise the
/// frame it sits on (nothing is painted, so the frame shows through).
pub(crate) fn tab_fill(
    selected: bool,
    hovered: bool,
    colors: crate::app::settings::GuiColors,
) -> Color32 {
    if selected || hovered {
        colors.background_dialog
    } else {
        colors.background_frame
    }
}

/// Corner radius of a tab in a horizontal tab row: square on the bottom edge when
/// it is open, so it runs into the body below it.
pub(crate) fn tab_rounding(selected: bool, radius: u8) -> egui::CornerRadius {
    if selected {
        // The tab is attached to the surface below/next to it.
        egui::CornerRadius {
            nw: radius,
            ne: radius,
            sw: 0,
            se: 0,
        }
    } else {
        egui::CornerRadius::same(radius)
    }
}

/// Margin inside a dialog body, in egui points.
const BODY_MARGIN: i8 = 8;

/// The frame a dialog body (or a tool pane) is drawn on: the dialog surface, filled
/// edge to edge.
pub(crate) fn body_frame(colors: crate::app::settings::GuiColors) -> egui::Frame {
    egui::Frame::NONE
        .fill(colors.background_dialog)
        .inner_margin(egui::Margin::symmetric(BODY_MARGIN, BODY_MARGIN))
}

/// Draws `add_contents` on the dialog surface: the body of a dialog, filled to the
/// full width of the space it is given, with text that reads on that surface.
///
/// Every dialog body goes through here, so the two-surface scheme (frame around,
/// dialog inside) cannot drift between dialogs.
pub(crate) fn body<R>(
    ui: &mut egui::Ui,
    colors: crate::app::settings::GuiColors,
    add_contents: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    body_frame(colors)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.visuals_mut().override_text_color =
                Some(foregrounds(colors.background_dialog).strong);
            add_contents(ui)
        })
        .inner
}

/// Corner radius of a section inside a dialog body, in egui points.
const SECTION_ROUNDING: u8 = 4;

/// Margin inside a section, in egui points.
const SECTION_MARGIN: i8 = 8;

/// The frame a section or a collapsible frame is drawn on: the top-level surface,
/// a border derived from it and the given inner margin.
///
/// The border is derived from that surface (never a literal), and stays subtle, so it
/// also separates the two when the user picks the same colour for both.
fn surface_frame(colors: crate::app::settings::GuiColors, margin: egui::Margin) -> egui::Frame {
    let surface = colors.background_top;
    egui::Frame::NONE
        .fill(surface)
        .stroke(egui::Stroke::new(
            1.0,
            foregrounds(surface).idle.gamma_multiply(0.5),
        ))
        .corner_radius(egui::CornerRadius::same(SECTION_ROUNDING))
        .inner_margin(margin)
}

/// The frame a titled section of a dialog body is drawn on: the top-level surface, so
/// a group of controls reads as a card on the dialog body it sits in.
pub(crate) fn section_frame(colors: crate::app::settings::GuiColors) -> egui::Frame {
    surface_frame(colors, egui::Margin::same(SECTION_MARGIN))
}

/// Draws `add_contents` as a titled section of a dialog body.
///
/// The section is the top-level surface, so the surface scheme stays visible inside a
/// body; its title and its text take the foregrounds of *that* surface, which is what
/// keeps them readable when the user picks a light surface.
pub(crate) fn section<R>(
    ui: &mut egui::Ui,
    colors: crate::app::settings::GuiColors,
    title: &str,
    add_contents: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    section_frame(colors)
        .show(ui, |ui| {
            // `Frame::show` reports the rect of its *content*: without filling the
            // width first the section would shrink to the width of its title.
            ui.set_width(ui.available_width());
            ui.visuals_mut().override_text_color = Some(foregrounds(colors.background_top).strong);
            ui.label(egui::RichText::new(title).strong());
            ui.add_space(4.0);
            add_contents(ui)
        })
        .inner
}

/// Draws `add_contents` on the intermediate surface: the recessed area inside a
/// section, e.g. the text preview of the `Fonts` tab.
///
/// It sets its own text colour for the same reason [`section`] does: the foregrounds
/// of the section it sits in belong to a different surface.
pub(crate) fn intermediate<R>(
    ui: &mut egui::Ui,
    colors: crate::app::settings::GuiColors,
    add_contents: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    let surface = colors.background_intermediate;
    egui::Frame::NONE
        .fill(surface)
        .corner_radius(egui::CornerRadius::same(3))
        .inner_margin(egui::Margin::symmetric(8, 6))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.visuals_mut().override_text_color = Some(foregrounds(surface).strong);
            add_contents(ui)
        })
        .inner
}

/// Padding above and below the title of a collapsible frame, in egui points.
///
/// Small on purpose: a tool pane stacks several frames, so each one is a compact row
/// rather than the card a dialog section is.
const HEADER_PADDING: f32 = 1.0;

/// Horizontal inner margin of a collapsible frame, in egui points.
///
/// Tighter than [`SECTION_MARGIN`], because the pane already keeps its own margin
/// between the frames and the edges of the bar.
const COLLAPSIBLE_MARGIN_X: i8 = 6;

/// Vertical inner margin of a collapsible frame, in egui points.
const COLLAPSIBLE_MARGIN_Y: i8 = 3;

/// Space between the header of a collapsible frame and its body, in egui points.
const BODY_GAP: f32 = 2.0;

/// Smallest height of the body of an open collapsible frame, in egui points.
///
/// The frames of a tool pane are filled by editors that are still being written, so
/// the body reserves the room one will take: an open frame never looks closed.
const BODY_MIN_HEIGHT: f32 = 6.0;

/// Side of the disclosure chevron, as a fraction of the line height of the header.
const CHEVRON_FRACTION: f32 = 0.55;

/// Smallest side of the disclosure chevron, in egui points.
const CHEVRON_MIN: f32 = 7.0;

/// Width of the chevron, as a fraction of its length.
///
/// The box is squashed *across* the opening - the narrow side faces out - so the ratio
/// is what fixes the angle, and the same ratio gives the same angle whichever way the
/// chevron points.
const CHEVRON_WIDTH: f32 = 0.62;

/// Stroke width of the disclosure chevron, in egui points.
const CHEVRON_STROKE: f32 = 1.4;

/// Space between the disclosure chevron and the title, in egui points.
const CHEVRON_GAP: f32 = 6.0;

/// Brightness a disabled frame's title keeps, as a fraction of its idle foreground.
///
/// A frame whose tool needs a view that is not in front (`sections` on the 3D view) still
/// reads as a frame of the pane; only its title and body step back.
const DISABLED_FRACTION: f32 = 0.45;

/// Draws `add_body` as a collapsible frame of a tool pane, headed by a disclosure
/// chevron and `title`.
///
/// The frame is the top-level surface, like [`section`], and its header - the whole
/// row, not just the words - is the click target. The chevron is an open `>` while the
/// frame is closed and an open `v` while it is open, the way VS Code and Blender draw a
/// disclosure.
///
/// A frame that `enabled` is false for is drawn in the same place with a dimmed title,
/// cannot be collapsed and hands its body a disabled [`egui::Ui`] - so a tool pane can
/// show its frames on a view they cannot act on without hiding them.
///
/// Returns whether the header was clicked and leaves the state alone: the flag
/// belongs to the panel that owns the frame.
pub(crate) fn collapsible(
    ui: &mut egui::Ui,
    colors: crate::app::settings::GuiColors,
    enabled: bool,
    open: bool,
    title: &str,
    add_body: impl FnOnce(&mut egui::Ui),
) -> bool {
    let surface = colors.background_top;
    let foregrounds = foregrounds(surface);
    let mut clicked = false;

    let margin = egui::Margin::symmetric(COLLAPSIBLE_MARGIN_X, COLLAPSIBLE_MARGIN_Y);
    surface_frame(colors, margin).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.visuals_mut().override_text_color = Some(foregrounds.strong);

        let font_id = egui::TextStyle::Body.resolve(ui.style());
        let text_height = ui.text_style_height(&egui::TextStyle::Body);
        let (header, response) = ui.allocate_exact_size(
            egui::vec2(ui.available_width(), text_height + 2.0 * HEADER_PADDING),
            if enabled {
                egui::Sense::click()
            } else {
                egui::Sense::hover()
            },
        );
        clicked = enabled && response.clicked();

        let color = if !enabled {
            // A frame that cannot be used keeps the top-level fill and only dims its
            // title, so it still reads as a frame of the pane.
            foregrounds.idle.gamma_multiply(DISABLED_FRACTION)
        } else if response.hovered() {
            // The header lifts under the pointer in a shade derived from the
            // surface, so the frame keeps the top-level fill.
            ui.painter().rect_filled(
                header,
                egui::CornerRadius::same(2),
                foregrounds.idle.gamma_multiply(0.12),
            );
            foregrounds.hovered
        } else {
            foregrounds.strong
        };

        let side = (text_height * CHEVRON_FRACTION).max(CHEVRON_MIN);
        // A square slot the chevron is laid out in, so turning it a quarter turn does
        // not move the title beside it.
        let slot = egui::Rect::from_min_size(
            egui::pos2(header.min.x, header.center().y - side * 0.5),
            egui::Vec2::splat(side),
        );
        paint_chevron(ui.painter(), slot, open, color);
        ui.painter().text(
            egui::pos2(slot.max.x + CHEVRON_GAP, header.center().y),
            egui::Align2::LEFT_CENTER,
            title,
            font_id,
            color,
        );

        if open {
            // Measuring the body is what makes the reserved room a minimum: once an
            // editor fills it, the reservation disappears.
            let start = ui.cursor().top();
            ui.add_space(BODY_GAP);
            // A disabled frame draws its body inside a disabled scope: a widget in it is
            // inert and a painted control reads `Ui::is_enabled` to dim itself.
            ui.add_enabled_ui(enabled, add_body);
            let taken = ui.cursor().top() - start;
            if taken < BODY_MIN_HEIGHT {
                ui.add_space(BODY_MIN_HEIGHT - taken);
            }
        }
    });

    clicked
}

/// The colour a warning reads in on `background`: an amber that stays legible on the surface it
/// sits on - light on a dark surface, burnt on a light one.
///
/// Derived from the surface like [`foregrounds`], so a user who picks a light top-level colour
/// keeps the warning readable instead of painted in a fixed colour.
pub(crate) fn warning(background: Color32) -> Color32 {
    if is_dark(background) {
        Color32::from_rgb(0xF0, 0xB4, 0x4C)
    } else {
        Color32::from_rgb(0x8A, 0x4B, 0x00)
    }
}

/// Paints the disclosure chevron of a collapsible frame: an open `>` while the frame is
/// closed and the very same chevron a quarter turn later - an open `v` - while it is
/// open.
///
/// Both states live in the same square `slot`: the box is squashed to [`CHEVRON_WIDTH`]
/// *across* its opening and centred in the slot, so the two angles are identical and
/// only the direction changes (a wider box would close the down angle up). Two stroked
/// segments, no fill and no texture: the chevron stays crisp at any DPI and at any menu
/// font size, and follows the foregrounds of the surface.
fn paint_chevron(painter: &egui::Painter, slot: egui::Rect, open: bool, color: Color32) {
    let size = if open {
        egui::vec2(slot.width(), slot.height() * CHEVRON_WIDTH)
    } else {
        egui::vec2(slot.width() * CHEVRON_WIDTH, slot.height())
    };
    let box_ = egui::Rect::from_center_size(slot.center(), size);
    let (min, max, center) = (box_.min, box_.max, box_.center());
    let points = if open {
        vec![min, egui::pos2(center.x, max.y), egui::pos2(max.x, min.y)]
    } else {
        vec![min, egui::pos2(max.x, center.y), egui::pos2(min.x, max.y)]
    };
    painter.add(egui::Shape::line(
        points,
        egui::Stroke::new(CHEVRON_STROKE, color),
    ));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_surface_is_dark_or_light_by_its_brightness() {
        assert!(is_dark(Color32::from_rgb(0x18, 0x18, 0x18)));
        assert!(is_dark(Color32::from_rgb(0x30, 0x30, 0x30)));
        assert!(is_dark(Color32::from_rgb(0x00, 0x40, 0x00)));
        assert!(!is_dark(Color32::from_rgb(0xE0, 0xE0, 0xE0)));
        assert!(!is_dark(Color32::WHITE));
        assert!(!is_dark(Color32::from_rgb(0x80, 0x80, 0x80)));
    }

    #[test]
    fn light_chrome_gets_dark_foregrounds_and_dark_chrome_light_ones() {
        let on_frame = foregrounds(Color32::from_rgb(0x18, 0x18, 0x18));
        // The defaults keep the icon greys the bar was designed with.
        assert_eq!(on_frame.idle, Color32::from_gray(0x86));
        assert_eq!(on_frame.hovered, Color32::from_gray(0xC0));
        assert_eq!(on_frame.strong, Color32::from_gray(0xE6));

        let on_light = foregrounds(Color32::WHITE);
        assert!(
            on_light.strong.r() < 0x80,
            "a light surface needs a dark foreground"
        );
        assert!(on_light.idle.r() > on_light.strong.r());
        assert!(on_light.hovered.r() < on_light.idle.r());
    }

    #[test]
    fn a_warning_is_light_on_a_dark_surface_and_dark_on_a_light_one() {
        let on_dark = warning(Color32::from_rgb(0x24, 0x24, 0x24));
        let on_light = warning(Color32::from_rgb(0xE0, 0xE0, 0xE0));
        assert!(on_dark.r() > 0xC0 && on_dark.g() > 0x80, "{on_dark:?}");
        assert!(on_light.r() < 0xA0 && on_light.g() < 0x80, "{on_light:?}");
        assert_ne!(on_dark, on_light);
    }

    #[test]
    fn a_section_is_the_top_level_surface_with_its_own_foregrounds() {
        let ctx = egui::Context::default();
        let colors = crate::app::settings::GuiColors {
            background_top: Color32::from_rgb(0xE0, 0xE0, 0xE0),
            ..crate::app::settings::GuiColors::default()
        };

        let mut ran = false;
        let mut inner_color = None;
        let mut output = ctx.run_ui(Default::default(), |ui| {
            let value = section(ui, colors, "Title", |ui| {
                ran = true;
                inner_color = ui.visuals().override_text_color;
                ui.label("content");
                7
            });
            assert_eq!(value, 7, "the section dropped its contents' value");
        });

        // The section fills itself with the top-level surface ...
        assert!(
            output.shapes.iter().any(|clipped| match &clipped.shape {
                egui::Shape::Rect(rect) => rect.fill == colors.background_top,
                _ => false,
            }),
            "the section is not drawn on the top-level surface"
        );
        assert!(ran, "the contents of the section never ran");
        // ... and takes the foregrounds of that surface, not of the body below it.
        assert_eq!(inner_color, Some(foregrounds(colors.background_top).strong));
        // A headless test has no renderer to upload the font atlas to.
        output.textures_delta.clear();
    }

    #[test]
    fn an_intermediate_area_is_the_recessed_surface_with_its_own_foregrounds() {
        let ctx = egui::Context::default();
        let colors = crate::app::settings::GuiColors {
            background_intermediate: Color32::from_rgb(0x10, 0x18, 0x20),
            ..crate::app::settings::GuiColors::default()
        };

        let mut inner_color = None;
        let mut output = ctx.run_ui(Default::default(), |ui| {
            intermediate(ui, colors, |ui| {
                inner_color = ui.visuals().override_text_color;
                ui.label("preview");
            });
        });

        assert!(
            output.shapes.iter().any(|clipped| match &clipped.shape {
                egui::Shape::Rect(rect) => rect.fill == colors.background_intermediate,
                _ => false,
            }),
            "the intermediate area is not drawn on its own surface"
        );
        assert_eq!(
            inner_color,
            Some(foregrounds(colors.background_intermediate).strong)
        );
        output.textures_delta.clear();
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

    /// The points of the disclosure chevron of one collapsible frame, and whether its
    /// body ran.
    fn collapsible_frame(open: bool) -> (Vec<egui::Pos2>, bool) {
        let ctx = egui::Context::default();
        let mut ran = false;
        let mut output = ctx.run_ui(Default::default(), |ui| {
            collapsible(
                ui,
                crate::app::settings::GuiColors::default(),
                true,
                open,
                "Frame",
                |_| ran = true,
            );
        });
        // The delta belongs to a renderer this test does not have.
        output.textures_delta.clear();

        let mut points = Vec::new();
        for clipped in &output.shapes {
            if let egui::Shape::Path(path) = &clipped.shape {
                points.extend_from_slice(&path.points);
            }
        }
        assert_eq!(points.len(), 3, "the frame painted no chevron: {points:?}");
        (points, ran)
    }

    /// How many of `points` share `value` on the axis read by `edge`.
    ///
    /// A chevron has two of its three points on one edge of its box.
    fn corners_at(points: &[egui::Pos2], edge: fn(&egui::Pos2) -> f32, value: f32) -> usize {
        points
            .iter()
            .filter(|point| (edge(point) - value).abs() < 0.01)
            .count()
    }

    #[test]
    fn a_collapsible_frame_is_the_top_level_surface() {
        let colors = crate::app::settings::GuiColors::default();
        let ctx = egui::Context::default();
        let mut ran = false;
        let mut output = ctx.run_ui(Default::default(), |ui| {
            let clicked = collapsible(ui, colors, true, false, "Frame", |_| ran = true);
            assert!(!clicked, "an untouched frame reports a click");
        });

        assert!(
            output.shapes.iter().any(|clipped| match &clipped.shape {
                egui::Shape::Rect(rect) => rect.fill == colors.background_top,
                _ => false,
            }),
            "the frame is not drawn on the top-level surface"
        );
        assert!(!ran, "the body of a closed frame ran");
        output.textures_delta.clear();
    }

    #[test]
    fn the_chevron_points_right_while_closed_and_down_once_open() {
        let (closed, closed_body) = collapsible_frame(false);
        let shut = egui::Rect::from_points(&closed);
        // Two points on the left edge and the apex on the right edge, half way up:
        // an open `>`.
        assert_eq!(corners_at(&closed, |point| point.x, shut.min.x), 2);
        assert_eq!(corners_at(&closed, |point| point.x, shut.max.x), 1);
        let apex = closed
            .iter()
            .find(|point| (point.x - shut.max.x).abs() < 0.01)
            .copied()
            .expect("the closed chevron has no apex");
        assert!((apex.y - shut.center().y).abs() < 0.01);
        assert!(!closed_body, "the body of a closed frame ran");

        let (open, open_body) = collapsible_frame(true);
        let spread = egui::Rect::from_points(&open);
        // The same chevron a quarter turn later: the box of the `v` is the box of the
        // `>` with its sides swapped, which is exactly what keeps the two angles equal.
        assert!(
            (spread.width() - shut.height()).abs() < 0.01
                && (spread.height() - shut.width()).abs() < 0.01,
            "the open chevron {spread:?} is not the closed one {shut:?} turned"
        );
        assert_eq!(corners_at(&open, |point| point.y, spread.min.y), 2);
        assert_eq!(corners_at(&open, |point| point.y, spread.max.y), 1);
        let apex = open
            .iter()
            .find(|point| (point.y - spread.max.y).abs() < 0.01)
            .copied()
            .expect("the open chevron has no apex");
        assert!((apex.x - spread.center().x).abs() < 0.01);
        assert!(open_body, "the body of an open frame never ran");
    }

    /// Height of the top-level surface rect one of the frame helpers paints.
    fn surface_height(draw: impl FnMut(&mut egui::Ui)) -> f32 {
        let ctx = egui::Context::default();
        let mut output = ctx.run_ui(Default::default(), draw);
        // The delta belongs to a renderer this test does not have.
        output.textures_delta.clear();
        let rect = output
            .shapes
            .iter()
            .find_map(|clipped| match &clipped.shape {
                egui::Shape::Rect(rect)
                    if rect.fill == crate::app::settings::GuiColors::default().background_top =>
                {
                    Some(rect.rect)
                }
                _ => None,
            })
            .expect("the helper painted no surface");
        rect.height()
    }

    #[test]
    fn a_collapsible_frame_packs_tighter_than_a_dialog_section() {
        let colors = crate::app::settings::GuiColors::default();
        let dialog = surface_height(|ui| {
            section(ui, colors, "Frame", |_| {});
        });
        let closed = surface_height(|ui| {
            collapsible(ui, colors, true, false, "Frame", |_| {});
        });
        let open = surface_height(|ui| {
            collapsible(ui, colors, true, true, "Frame", |_| {});
        });

        // A tool pane stacks several frames, so each one is a compact row: it has to
        // stay clearly shorter than the card a dialog section is, and opening it adds
        // only the reserved body.
        assert!(
            closed < dialog - 4.0,
            "a closed frame ({closed}) is not clearly shorter than a dialog section ({dialog})"
        );
        assert!(
            open < dialog - 1.0,
            "an open frame ({open}) is not shorter than a dialog section ({dialog})"
        );
        assert!(open > closed, "opening a frame did not add its body");
    }

    #[test]
    fn clicking_the_header_reports_the_click() {
        let ctx = egui::Context::default();
        let colors = crate::app::settings::GuiColors::default();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(400.0, 600.0));
        // Inside the header row of a frame drawn at the top of the view.
        let pos = egui::pos2(60.0, 18.0);

        let pass = |enabled: bool, events: Vec<egui::Event>| -> bool {
            let input = egui::RawInput {
                screen_rect: Some(screen),
                events,
                ..Default::default()
            };
            let mut clicked = false;
            let mut output = ctx.run_ui(input, |ui| {
                clicked = collapsible(ui, colors, enabled, true, "Frame", |_| {});
            });
            output.textures_delta.clear();
            clicked
        };

        // egui hit-tests against the previous pass, so the pointer path needs a
        // warm-up frame before the press can land.
        assert!(!pass(true, Vec::new()));
        assert!(!pass(true, vec![egui::Event::PointerMoved(pos)]));
        assert!(!pass(true, vec![button(pos, true)]));
        assert!(
            pass(true, vec![button(pos, false)]),
            "the header click was not reported"
        );

        // A disabled frame is drawn in the same place but cannot be collapsed: its controls
        // act on a view that is not in front.
        assert!(!pass(false, Vec::new()));
        assert!(!pass(false, vec![egui::Event::PointerMoved(pos)]));
        assert!(!pass(false, vec![button(pos, true)]));
        assert!(
            !pass(false, vec![button(pos, false)]),
            "a disabled frame reported a click"
        );
    }

    #[test]
    fn a_tab_takes_the_dialog_surface_only_when_it_is_open_or_hovered() {
        let colors = crate::app::settings::GuiColors::default();
        assert_eq!(tab_fill(true, false, colors), colors.background_dialog);
        assert_eq!(tab_fill(false, true, colors), colors.background_dialog);
        assert_eq!(tab_fill(false, false, colors), colors.background_frame);

        // The open tab is square on the side that joins its content.
        let open = tab_rounding(true, 4);
        assert_eq!((open.sw, open.se), (0, 0));
        assert_eq!((open.nw, open.ne), (4, 4));
        let closed = tab_rounding(false, 4);
        assert_eq!((closed.sw, closed.se, closed.nw, closed.ne), (4, 4, 4, 4));
    }
}
