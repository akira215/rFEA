//! Top application bar: the window-wide menu strip.
//!
//! The bar is an egui panel rather than a native menu: Bevy 0.20 has no OS menu
//! API, and a panel keeps the menu inside the same input/redraw path as the rest
//! of the UI.

use bevy::prelude::*;
use bevy_egui::{EguiContexts, egui};

use super::gui_colors::GuiColorsDialog;
use crate::app::settings::GuiColors;

/// Id of the root [`egui::Ui`] the bar is drawn in.
const ROOT_UI_ID: &str = "rfea_app_bar_root";

/// Id of the top panel itself, used by egui to persist its layout state.
const PANEL_ID: &str = "rfea_app_bar";

/// Height of the bar in egui points.
const BAR_HEIGHT: f32 = 24.0;

/// Draws the application bar with its `Settings` menu.
pub(crate) fn app_bar(
    mut contexts: EguiContexts,
    colors: Res<GuiColors>,
    mut dialog: ResMut<GuiColorsDialog>,
) {
    let Ok(ctx) = contexts.ctx_mut() else {
        return;
    };

    // egui 0.36 hosts panels inside a `Ui`, so the bar needs a root one; the panel
    // then reserves its own height at the top of that strip.
    let viewport = ctx.viewport_rect();
    let mut root = egui::Ui::new(
        ctx.clone(),
        ROOT_UI_ID.into(),
        egui::UiBuilder::new()
            .layer_id(egui::LayerId::background())
            // Only the bar strip belongs to egui, so hovering the 3D viewport is
            // never reported as "pointer over UI".
            .max_rect(egui::Rect::from_min_size(
                viewport.min,
                egui::vec2(viewport.width(), BAR_HEIGHT),
            )),
    );

    egui::Panel::top(PANEL_ID)
        .exact_size(BAR_HEIGHT)
        .show(&mut root, |ui| {
            egui::MenuBar::new().ui(ui, |ui| {
                ui.menu_button("Settings", |ui| {
                    if ui.button("GUI Colors…").clicked() {
                        // The dialog starts from the applied colors, so opening it
                        // after a cancelled edit never shows stale values.
                        dialog.open(*colors);
                        ui.close();
                    }
                });
            });
        });
}
