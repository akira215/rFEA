//! Pointer routing between the egui layer and the 3D viewport.
//!
//! egui reports "the pointer is over the UI" through
//! [`egui::Context::is_pointer_over_egui`], which cannot see the panels this app
//! builds on the background layer: bevy_egui hands its egui pass a root ui that
//! the app never consumes, so that ui always spans the whole viewport and the
//! hit test always answers "not over the UI". The panels therefore publish their
//! own hit test here, and the viewport camera ignores the pointer while it is
//! captured - otherwise a scroll over the console would zoom the camera behind
//! it.

use bevy::prelude::*;
use bevy_egui::egui;

/// The part of the window the 3D view takes this frame.
///
/// The tile workspace publishes the 3D pane's body rectangle here after it has laid
/// the window out. The render camera takes that rectangle as its viewport, and the
/// screen-space overlays (the selection rings, the creation crosshair, the
/// orientation gizmo) clip to it - so moving the 3D view to another tile moves
/// everything with it.
#[derive(Resource, Debug, Default, Clone, Copy)]
pub(crate) struct TilesView {
    /// Whether a tile workspace has laid the window out at least once.
    ///
    /// This is what tells "there is no tile tree" (the old docked bands, the
    /// headless overlay tests) from "the tree is running but the 3D pane is on an
    /// inactive tab": the overlays must draw nothing in the second case, not fall
    /// back to the whole window.
    managed: bool,
    /// The 3D pane's body, `None` while it is hidden or another tab is open.
    viewport: Option<egui::Rect>,
}

impl TilesView {
    /// Whether a tile workspace decides the layout.
    pub(crate) fn is_managed(&self) -> bool {
        self.managed
    }

    /// The rectangle the 3D view takes, in window points.
    pub(crate) fn viewport(&self) -> Option<egui::Rect> {
        self.viewport
    }

    /// Whether `pos` is on the 3D view.
    pub(crate) fn contains(&self, pos: egui::Pos2) -> bool {
        self.viewport.is_some_and(|rect| rect.contains(pos))
    }

    /// Publishes the rectangle the layout pass gave the 3D pane.
    pub(crate) fn set_viewport(&mut self, viewport: Option<egui::Rect>) {
        self.managed = true;
        self.viewport = viewport;
    }
}

/// Whether the pointer currently sits on top of an egui panel.
#[derive(Resource, Debug, Clone, Copy, Default)]
pub(crate) struct UiPointerCapture {
    over_ui: bool,
}

impl UiPointerCapture {
    /// Whether a panel currently covers the pointer.
    pub(crate) fn over_ui(&self) -> bool {
        self.over_ui
    }

    /// Captures the pointer when `hovered` is `true`.
    ///
    /// Panels add to the capture instead of overwriting it, so a panel that runs
    /// later in the egui pass cannot clear what an earlier panel just captured.
    pub(crate) fn capture(&mut self, hovered: bool) {
        self.over_ui |= hovered;
    }

    /// Drops the capture; runs once at the start of every egui pass.
    pub(crate) fn reset(&mut self) {
        self.over_ui = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capture_is_sticky_until_the_next_reset() {
        let mut capture = UiPointerCapture::default();
        assert!(!capture.over_ui());

        capture.capture(true);
        // A second panel that is not hovered must not clear the first one.
        capture.capture(false);
        assert!(capture.over_ui());

        capture.reset();
        assert!(!capture.over_ui());
    }
}
