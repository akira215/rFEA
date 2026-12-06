//! Top application bar: the window-wide menu strip.
//!
//! The bar is an egui panel rather than a native menu: Bevy 0.20 has no OS menu
//! API, and a panel keeps the menu inside the same input/redraw path as the rest
//! of the UI.
//!
//! Menu items never change the application themselves; they queue a command, so
//! `Settings ▸ GUI Colors…` and typing `gui colors` do exactly the same thing.

use bevy::prelude::*;
use bevy_egui::{EguiContexts, egui};

use crate::app::input::UiPointerCapture;
use crate::app::settings::ConsoleLayout;
use crate::command::CommandRequest;

/// Id of the root [`egui::Ui`] the bar is drawn in.
const ROOT_UI_ID: &str = "rfea_app_bar_root";

/// Id of the top panel itself, used by egui to persist its layout state.
const PANEL_ID: &str = "rfea_app_bar";

/// Height of the bar in egui points.
///
/// The console panel starts right below it, so it needs the same value.
pub(super) const BAR_HEIGHT: f32 = 24.0;

/// Draws the application bar with its `View`, `Settings` and `Help` menus.
pub(crate) fn app_bar(
    mut contexts: EguiContexts,
    console: Res<ConsoleLayout>,
    mut requests: MessageWriter<CommandRequest>,
    mut capture: ResMut<UiPointerCapture>,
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

    let response = egui::Panel::top(PANEL_ID)
        .exact_size(BAR_HEIGHT)
        .show(&mut root, |ui| {
            egui::MenuBar::new().ui(ui, |ui| {
                ui.menu_button("View", |ui| {
                    // The command toggles the panel, so the checkbox only shows
                    // the state this layout pass started from.
                    let mut visible = console.visible;
                    if ui.checkbox(&mut visible, "Command Line").changed() {
                        requests.write(CommandRequest::new("console toggle"));
                    }
                });
                ui.menu_button("Settings", |ui| {
                    if ui.button("GUI Colors…").clicked() {
                        requests.write(CommandRequest::new("gui colors"));
                        ui.close();
                    }
                });
                ui.menu_button("Help", |ui| {
                    // Same string the user can type: the dialog is the command's
                    // display, not a second implementation of it.
                    if ui.button("Command Reference").clicked() {
                        requests.write(CommandRequest::new("help"));
                        ui.close();
                    }
                });
            });
        });

    // The bar sits on top of the 3D viewport, so the camera must not react to
    // pointers that land on it.
    let bar = response.response.rect;
    let hovered = ctx
        .input(|input| input.pointer.hover_pos())
        .is_some_and(|pos| bar.contains(pos));
    capture.capture(hovered);
}
