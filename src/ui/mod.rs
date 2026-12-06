//! egui layer: the application bar, the docked console and the dialogs they open.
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
pub(crate) mod gui_colors;
pub(crate) mod help;

use app_bar::app_bar;
use console::{ConsolePanel, console_panel};
use gui_colors::{GuiColorsDialog, gui_colors_dialog};
use help::{HelpDialog, help_dialog};

/// Composes the egui user interface.
pub struct UiPlugin;

impl Plugin for UiPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(EguiPlugin::default())
            .init_resource::<GuiColorsDialog>()
            .init_resource::<HelpDialog>()
            .init_resource::<ConsolePanel>()
            // The bar runs first, so a click on its menu opens the dialog or
            // toggles the console without waiting for a second frame, and the
            // console then draws itself in the space the bar left over. The
            // dialogs come last so they cover the panels below them.
            .add_systems(
                EguiPrimaryContextPass,
                (
                    reset_pointer_capture,
                    app_bar,
                    console_panel,
                    gui_colors_dialog,
                    help_dialog,
                )
                    .chain(),
            );
    }
}

/// Drops the pointer capture the panels published last frame.
fn reset_pointer_capture(mut capture: ResMut<UiPointerCapture>) {
    capture.reset();
}
