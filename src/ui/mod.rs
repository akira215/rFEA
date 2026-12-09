//! egui layer: the application bar, the docked tool bar, the docked console, the
//! orientation gizmo and the dialogs they open.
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
pub(crate) mod chrome;
pub(crate) mod console;
mod fonts;
pub(crate) mod gizmo;
pub(crate) mod help;
pub(crate) mod modal_drag;
pub(crate) mod settings_file_dialog;
pub(crate) mod sidebar;
pub(crate) mod status_bar;
pub(crate) mod ui_settings;
pub(crate) mod units_dialog;

use app_bar::app_bar;
use console::{ConsolePanel, console_panel};
use fonts::apply_font_size;
use gizmo::{ViewportGizmo, orientation_gizmo};
use help::{HelpDialog, help_dialog};
use settings_file_dialog::{SettingsFileDialog, settings_file_dialog};
use sidebar::{SidebarPanel, sidebar_panel};
use status_bar::status_bar;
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
            .init_resource::<SidebarPanel>()
            .init_resource::<ViewportGizmo>()
            // The menu font size is applied first, so every panel below is laid
            // out with the size the user chose (the console reads its own size
            // from `FontSettings` directly). The bar runs next, so a click on its
            // menu opens the dialog or toggles the console without waiting for a
            // second frame. The status bar follows: it owns the bottom strip of the
            // window, which the tool bar and the console have to stay clear of. The
            // tool bar is a docked panel too, so the console has to be laid out in
            // the room the bar, the status bar and the tool bar leave. The console
            // then draws itself in the space they left over. The dialogs come after
            // the panels so they cover them, and the gizmo is drawn last on the
            // background layer: it is an overlay that must sit above the 3D view but
            // below any modal.
            .add_systems(
                EguiPrimaryContextPass,
                (
                    apply_font_size,
                    reset_pointer_capture,
                    app_bar,
                    status_bar,
                    sidebar_panel,
                    console_panel,
                    ui_settings_dialog,
                    units_dialog,
                    help_dialog,
                    settings_file_dialog,
                    capture_modal_pointer,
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

/// A modal owns the whole viewport: the camera must not orbit, pan or zoom behind
/// it.
///
/// The dialogs draw an egui backdrop over the 3D view, but they are not panels, so
/// they have to publish the panels' hit test themselves - like the bar, the console
/// and the gizmo do - for the viewport to ignore the pointer on the very frame a
/// dialog opens instead of one frame later.
fn capture_modal_pointer(
    settings: Res<UiSettingsDialog>,
    units: Res<UnitsDialog>,
    picker: Res<SettingsFileDialog>,
    help: Res<HelpDialog>,
    mut capture: ResMut<UiPointerCapture>,
) {
    capture.capture(settings.is_open() || units.is_open() || picker.is_open() || help.is_open());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_open_modal_captures_the_pointer() {
        let mut app = App::new();
        app.init_resource::<UiSettingsDialog>()
            .init_resource::<UnitsDialog>()
            .init_resource::<SettingsFileDialog>()
            .init_resource::<HelpDialog>()
            .init_resource::<UiPointerCapture>()
            .add_systems(Update, capture_modal_pointer);

        // No dialog: the viewport keeps the pointer.
        app.update();
        assert!(!app.world().resource::<UiPointerCapture>().over_ui());

        // `help` is the modal with no arguments to open it.
        app.world_mut().resource_mut::<HelpDialog>().open();
        app.update();
        assert!(app.world().resource::<UiPointerCapture>().over_ui());
    }
}
