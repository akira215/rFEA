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
