//! egui layer: the application bar, the docked console, the orientation gizmo and
//! the dialogs they open.
//!
//! Every system here is a thin layout pass over plain resources - no simulation
//! or asset work happens inside an egui closure - and each one returns early
//! while its panel is closed, so an idle app draws nothing.
//!
//! Widgets never change the application directly: they queue a
//! [`crate::command::CommandRequest`] and the command bus applies it, so every
//! GUI action also exists as a command the user can type.

use bevy::prelude::*;
use bevy_egui::{EguiPlugin, EguiPrimaryContextPass};

use crate::app::input::UiPointerCapture;

mod app_bar;
pub(crate) mod console;
mod fonts;
pub(crate) mod gizmo;
pub(crate) mod help;
pub(crate) mod modal_drag;
pub(crate) mod settings_file_dialog;
pub(crate) mod ui_settings;
pub(crate) mod units_dialog;

use app_bar::app_bar;
use console::{ConsolePanel, console_panel};
use fonts::apply_font_size;
use gizmo::{ViewportGizmo, orientation_gizmo};
use help::{HelpDialog, help_dialog};
use settings_file_dialog::{SettingsFileDialog, settings_file_dialog};
use ui_settings::{UiSettingsDialog, ui_settings_dialog};
use units_dialog::{UnitsDialog, units_dialog};

/// Composes the egui user interface.
pub struct UiPlugin;

impl Plugin for UiPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(EguiPlugin::default())
            .init_resource::<UiSettingsDialog>()
            .init_resource::<HelpDialog>()
            .init_resource::<SettingsFileDialog>()
            .init_resource::<UnitsDialog>()
            .init_resource::<ConsolePanel>()
            .init_resource::<ViewportGizmo>()
            // The menu font size is applied first, so every panel below is laid
            // out with the size the user chose (the console reads its own size
            // from `FontSettings` directly). The bar runs next, so a click on its
            // menu opens the dialog or toggles the console without waiting for a
            // second frame, and the console then draws itself in the space the bar
            // left over. The dialogs come after the panels so they cover them, and
            // the gizmo is drawn last on the background layer: it is an overlay
            // that must sit above the 3D view but below any modal.
            .add_systems(
                EguiPrimaryContextPass,
                (
                    apply_font_size,
                    reset_pointer_capture,
                    app_bar,
                    console_panel,
                    ui_settings_dialog,
                    units_dialog,
                    help_dialog,
                    settings_file_dialog,
                    orientation_gizmo,
                )
                    .chain(),
            );
    }
}

/// Drops the pointer capture the panels published last frame.
fn reset_pointer_capture(mut capture: ResMut<UiPointerCapture>) {
    capture.reset();
}
