//! egui layer: the in-window application bar and the dialogs it opens.
//!
//! Every system here is a thin layout pass over plain resources - no simulation
//! or asset work happens inside an egui closure - and each one returns early
//! when its panel is closed so an idle app draws nothing.

use bevy::prelude::*;
use bevy_egui::{EguiPlugin, EguiPrimaryContextPass};

mod app_bar;
mod gui_colors;

use app_bar::app_bar;
use gui_colors::{GuiColorsDialog, gui_colors_dialog};

/// Composes the egui user interface.
pub struct UiPlugin;

impl Plugin for UiPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(EguiPlugin::default())
            .init_resource::<GuiColorsDialog>()
            // The bar runs first, so a click on its menu opens the dialog in the
            // very same frame instead of one frame later.
            .add_systems(EguiPrimaryContextPass, (app_bar, gui_colors_dialog).chain());
    }
}
