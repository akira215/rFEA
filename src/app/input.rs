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
