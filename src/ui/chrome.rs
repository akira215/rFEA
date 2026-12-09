//! Shared chrome colours: the two surfaces of the interface and the foregrounds
//! that read on them.
//!
//! The scheme has exactly two surfaces, both user settings in `[colors]`
//! (`GuiColors::background_frame` / `GuiColors::background_dialog`):
//!
//! - **frame** - everything a bar or a dialog is *drawn on*: the application bar,
//!   the tool sidedock strip, the dialog frames and the tabs of a dialog that are
//!   not open;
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

/// The frame a titled section is drawn on: the top-level surface, so a group of
/// controls reads as a card on the dialog body it sits in.
///
/// The border is derived from that surface (never a literal), and stays subtle, so it
/// also separates the two when the user picks the same colour for both.
pub(crate) fn section_frame(colors: crate::app::settings::GuiColors) -> egui::Frame {
    let surface = colors.background_top;
    egui::Frame::NONE
        .fill(surface)
        .stroke(egui::Stroke::new(
            1.0,
            foregrounds(surface).idle.gamma_multiply(0.5),
        ))
        .corner_radius(egui::CornerRadius::same(SECTION_ROUNDING))
        .inner_margin(egui::Margin::same(SECTION_MARGIN))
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
