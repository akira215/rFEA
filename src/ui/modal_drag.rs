//! Title-bar dragging for the egui modals.
//!
//! An `egui::Modal` is anchored `CENTER_CENTER` and has no move handle, so a dialog
//! that can be carried around owns an `offset` (where it sits, as a displacement
//! from the centre of the view) and a `grab` (where the pointer caught the title
//! bar, as a displacement from the dialog centre).
//!
//! Both live here with the handle itself, so `ui settings` and the settings file
//! picker move the same way: the placement is derived from the pointer *before* the
//! modal is laid out, which is what makes a dialog keep up with the cursor instead
//! of trailing it by a frame.

use bevy_egui::egui;

use crate::app::settings::GuiColors;

/// The offset that places the modal in this frame, as a displacement from the
/// centre of the view.
///
/// While the title bar is held the position comes from the pointer, not from a
/// delta accumulated over frames: the press grabbed the handle at `grab` (pointer
/// minus the dialog centre), so wherever the pointer is now is where the dialog
/// belongs.
pub(crate) fn placement(
    offset: egui::Vec2,
    grab: Option<egui::Vec2>,
    pointer: Option<egui::Pos2>,
    view_centre: egui::Pos2,
) -> egui::Vec2 {
    match (grab, pointer) {
        (Some(grab), Some(pointer)) => pointer.to_vec2() - grab - view_centre.to_vec2(),
        // No drag running (or the pointer position is unknown): stay where the modal
        // was left.
        _ => offset,
    }
}

/// Records where the frame actually put the modal, and re-anchors a running drag on
/// it.
///
/// `centre` is the rect the area reached, which egui clamps to the window: the
/// offset follows it, so the dialog opens where it was left and cannot be left
/// outside the window; and because the grab is re-anchored on the position the
/// clamp allowed, pushing the title bar past the edge leaves no dead zone to drag
/// back through.
pub(crate) fn follow(
    offset: &mut egui::Vec2,
    grab: &mut Option<egui::Vec2>,
    centre: egui::Pos2,
    view_centre: egui::Pos2,
    pointer: Option<egui::Pos2>,
) {
    *offset = centre - view_centre;
    *grab = pointer.map(|pointer| pointer - centre);
}

/// The area of the modal, moved by `offset` from the centred position.
///
/// A modal is centred by egui, so the drag is expressed as this displacement:
/// `ZERO` is the centre of the view, which is where a dialog opens. Egui still
/// constrains the area to the window, so a dialog cannot be dragged out of sight.
pub(crate) fn modal_area(modal_id: egui::Id, offset: egui::Vec2) -> egui::Area {
    egui::Modal::default_area(modal_id).anchor(egui::Align2::CENTER_CENTER, offset)
}

/// Id of the title-bar move handle of the modal `modal_id`.
///
/// The id is fixed per modal instead of being the id egui gives the title row,
/// because the running drag is read back *before* the modal is laid out - that is
/// what lets the dialog be placed from the pointer in the same frame it moves.
pub(crate) fn drag_handle_id(modal_id: egui::Id) -> egui::Id {
    egui::Id::new((modal_id, "title_drag"))
}

/// Draws the title row of a modal and makes it the move handle.
///
/// The whole row - not just the text - is the handle, and it only senses *drags*,
/// so the controls below keep their own gestures. The cursor turns into a grab hand
/// while the pointer is over it, so the handle is discoverable.
pub(crate) fn drag_title(ui: &mut egui::Ui, handle_id: egui::Id, title: &str) {
    let width = ui.available_width();
    let row = ui
        .horizontal(|ui| {
            // Span the dialog, so the handle is as wide as its title bar.
            ui.set_width(width);
            ui.heading(title);
        })
        .response;
    // The row itself senses nothing; the drag is registered on top of the labels it
    // contains, which only sense hovers.
    let handle = ui.interact(row.rect, handle_id, egui::Sense::drag());

    if handle.dragged() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
    } else if handle.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
    }
}

/// Shadow the modals are drawn with: one point down and barely blurred - the flat
/// shadow of a desktop dialog instead of egui's deep popup halo.
///
/// egui re-tessellates the shadow around the whole dialog on every pass, so its
/// width is added translucent overdraw wherever a dialog is on screen - most
/// visible on a high-DPI viewport while a large dialog is being carried around.
const MODAL_SHADOW: egui::Shadow = egui::Shadow {
    offset: [0, 2],
    blur: 4,
    spread: 0,
    color: egui::Color32::from_black_alpha(64),
};

/// The frame a modal is drawn with.
///
/// It keeps the whole popup look - stroke, corner radius and margins - and
/// replaces the fill with the chrome surface (`GuiColors::background_frame`) and
/// the shadow with a shallow one, so every dialog reads as the same surface as the
/// bars around it while the band of alpha blending around it stays narrow.
pub(crate) fn modal_frame(ctx: &egui::Context, colors: GuiColors) -> egui::Frame {
    egui::Frame::popup(&ctx.global_style())
        .fill(colors.background_frame)
        .shadow(MODAL_SHADOW)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Centre of a 1280x720 view.
    fn view_centre() -> egui::Pos2 {
        egui::pos2(640.0, 360.0)
    }

    #[test]
    fn a_modal_without_a_running_drag_stays_where_it_was_left() {
        let offset = egui::vec2(-120.0, 40.0);

        // Nothing grabbed: the stored offset places it.
        assert_eq!(
            placement(offset, None, Some(egui::pos2(10.0, 700.0)), view_centre()),
            offset
        );
        // ... and an unknown pointer position does not move it either.
        assert_eq!(
            placement(offset, Some(egui::vec2(5.0, 5.0)), None, view_centre()),
            offset
        );
    }

    #[test]
    fn the_grab_keeps_the_point_of_the_title_bar_under_the_pointer() {
        let mut offset = egui::Vec2::ZERO;
        let mut grab = None;
        // Carried by the title bar, 60 points left and 50 above the centre.
        let press = view_centre() + egui::vec2(-60.0, -50.0);
        follow(
            &mut offset,
            &mut grab,
            view_centre(),
            view_centre(),
            Some(press),
        );
        assert_eq!(offset, egui::Vec2::ZERO);
        assert_eq!(grab, Some(press - view_centre()));

        // Wherever the pointer goes, the grabbed point stays under it: the dialog
        // centre is the pointer minus the grab.
        let moved = egui::pos2(900.0, 500.0);
        let place = placement(offset, grab, Some(moved), view_centre());
        assert_eq!(view_centre() + place, moved - grab.unwrap());
    }

    #[test]
    fn a_clamped_modal_re_anchors_its_grab_so_nothing_is_left_to_drag_through() {
        let mut offset = egui::Vec2::ZERO;
        let mut grab = Some(egui::vec2(-60.0, -50.0));
        // Egui stopped the area at the window edge, away from where the user pushed.
        let clamped = egui::pos2(1100.0, 700.0);
        let pointer = egui::pos2(1400.0, 900.0);

        follow(
            &mut offset,
            &mut grab,
            clamped,
            view_centre(),
            Some(pointer),
        );
        assert_eq!(offset, clamped - view_centre());
        assert_eq!(grab, Some(pointer - clamped));
        // The modal sits exactly under the pointer now, so pulling back moves it at
        // once instead of through a dead zone.
        assert_eq!(
            view_centre() + placement(offset, grab, Some(pointer), view_centre()),
            clamped
        );
    }

    #[test]
    fn every_modal_has_its_own_handle() {
        assert_eq!(
            drag_handle_id(egui::Id::new("one")),
            drag_handle_id(egui::Id::new("one"))
        );
        assert_ne!(
            drag_handle_id(egui::Id::new("one")),
            drag_handle_id(egui::Id::new("two"))
        );
    }

    #[test]
    fn the_modal_frame_is_the_chrome_surface_with_a_shallow_shadow() {
        let ctx = egui::Context::default();
        let colors = GuiColors::default();
        let frame = modal_frame(&ctx, colors);
        let popup = egui::Frame::popup(&ctx.global_style());

        // The fill is the frame colour of the chrome, so a dialog is the same
        // surface as the bars around it ...
        assert_eq!(frame.fill, colors.background_frame);
        assert_ne!(
            frame.fill, popup.fill,
            "the popup fill is still the old one"
        );
        // ... and the rest of the popup look is kept.
        assert_eq!(frame.stroke, popup.stroke);
        assert_eq!(frame.corner_radius, popup.corner_radius);
        assert_eq!(frame.inner_margin, popup.inner_margin);
        // ... with less of the screen blended on every pass.
        assert!(
            frame.shadow.blur < popup.shadow.blur,
            "blur {} is not shallower than {}",
            frame.shadow.blur,
            popup.shadow.blur
        );
        assert!(frame.shadow.spread <= popup.shadow.spread);
        assert!(frame.shadow.color.a() <= popup.shadow.color.a());
    }
}
