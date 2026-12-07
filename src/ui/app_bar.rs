//! Top application bar: the window-wide menu strip.
//!
//! The bar is an egui panel rather than a native menu: Bevy 0.20 has no OS menu
//! API, and a panel keeps the menu inside the same input/redraw path as the rest
//! of the UI.
//!
//! Menu items never change the application themselves; they queue a command, so
//! `Settings ▸ UI Settings…` and typing `ui settings` do exactly the same thing.

use bevy::prelude::*;
use bevy_egui::{EguiContexts, egui};

use crate::app::input::UiPointerCapture;
use crate::app::settings::{ConsoleLayout, FontSettings};
use crate::command::CommandRequest;
use crate::i18n::Language;

/// Id of the root [`egui::Ui`] the bar is drawn in.
const ROOT_UI_ID: &str = "rfea_app_bar_root";

/// Id of the top panel itself, used by egui to persist its layout state.
const PANEL_ID: &str = "rfea_app_bar";

/// Space the bar adds around its text, in egui points.
///
/// The default 13-point text gives the 24-point bar the UI was designed with.
const BAR_PADDING: f32 = 11.0;

/// Height of the bar for the chosen `fonts`, in egui points.
///
/// The console panel starts right below the bar, so both derive the height from
/// the same font size instead of hard-coding one.
pub(super) fn bar_height(fonts: FontSettings) -> f32 {
    fonts.size() + BAR_PADDING
}

/// Draws the application bar with its `View`, `Settings` and `Help` menus.
pub(crate) fn app_bar(
    mut contexts: EguiContexts,
    console: Res<ConsoleLayout>,
    fonts: Res<FontSettings>,
    language: Res<Language>,
    mut requests: MessageWriter<CommandRequest>,
    mut capture: ResMut<UiPointerCapture>,
) {
    let Ok(ctx) = contexts.ctx_mut() else {
        return;
    };
    let height = bar_height(*fonts);
    // Menu labels are the only translatable strings here; the command strings the
    // items send stay English.
    let t = language.translations();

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
                egui::vec2(viewport.width(), height),
            )),
    );

    let response = egui::Panel::top(PANEL_ID)
        .exact_size(height)
        .show(&mut root, |ui| {
            egui::MenuBar::new().ui(ui, |ui| {
                ui.menu_button(t.menu_view, |ui| {
                    // The command toggles the panel, so the checkbox only shows
                    // the state this layout pass started from.
                    let mut visible = console.visible;
                    if ui.checkbox(&mut visible, t.command_line).changed() {
                        requests.write(CommandRequest::new("console toggle"));
                    }
                });
                ui.menu_button(t.menu_settings, |ui| {
                    if ui.button(t.ui_settings_item).clicked() {
                        requests.write(CommandRequest::new("ui settings"));
                        ui.close();
                    }
                    // The settings are written on exit anyway; this is the way to
                    // write them now, e.g. before editing the file by hand.
                    if ui.button(t.save_settings_now).clicked() {
                        requests.write(CommandRequest::new("settings save"));
                        ui.close();
                    }
                });
                ui.menu_button(t.menu_help, |ui| {
                    // Same string the user can type: the dialog is the command's
                    // display, not a second implementation of it.
                    if ui.button(t.command_reference).clicked() {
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
