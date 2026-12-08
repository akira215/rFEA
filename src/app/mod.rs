//! Application shell: window configuration, scheduling mode and global settings.
//!
//! Only windowing + rendering plugins are composed here (no audio, physics or
//! other game-oriented plugins), and the scheduler is put into the event-driven
//! low-power mode so the process idles at ~0% CPU/GPU.
//!
//! The shell also owns the OS-level identity of the app: the window title and
//! class/app id (used by desktop shells to match the icon) and the window icon
//! itself, which lives in the [`icon`] submodule.

use std::time::Duration;

use bevy::asset::AssetPlugin;
use bevy::prelude::*;
use bevy::winit::{UpdateMode, WinitSettings};

use crate::command::CommandPlugin;
use crate::ui::UiPlugin;
use crate::viewport::ViewportPlugin;

mod icon;
pub(crate) mod input;
pub(crate) mod persist;
pub(crate) mod settings;

use icon::AppIconPlugin;
use input::UiPointerCapture;
use persist::{ConfigStore, PersistPlugin};
use settings::{GridSettings, UnitSettings};

/// Folder that holds every runtime resource (icons today, meshes/shaders/fonts
/// later). Setting it explicitly keeps a single `res/` tree instead of a second
/// `assets/` folder; packaged builds ship `res/` next to the executable.
const ASSET_ROOT: &str = "res";

/// Window `name`, reused as the Wayland app id, the X11 `WM_CLASS` and the
/// Windows window class so the desktop shell can match the window to
/// `res/packaging/linux/rfea.desktop` and its icon.
const WINDOW_APP_ID: &str = "rfea";

/// How long an idle application may sleep before being woken for bookkeeping.
///
/// Event-driven apps are woken immediately by input, so this only controls the
/// "nothing has happened for a long time" tick.
const IDLE_SLEEP: Duration = Duration::from_secs(60);

/// Composes the desktop shell: window, idle scheduling and the 3D viewport.
pub struct AppShellPlugin;

impl Plugin for AppShellPlugin {
    fn build(&self, app: &mut App) {
        // The settings are read before the window exists: the platform window has
        // to be created with the saved size, position and maximized state, or it
        // would visibly jump on the first frame.
        let store = ConfigStore::load();
        let window = store.settings().window();
        let colors = store.settings().colors();
        let console = store.settings().console();
        let fonts = store.settings().fonts();
        let language = store.settings().language();
        let navigation = store.settings().navigation();
        let gizmo = store.settings().gizmo();
        let menu = store.settings().menu();
        // Only the fading distance and the greys are stored per user; the rest of
        // the grid is project state and starts from its defaults.
        let grid_look = store.settings().grid();
        let grid = GridSettings {
            fade: grid_look.fade(),
            colors: grid_look.colors,
            ..GridSettings::default()
        };

        // A blank string in a translation file is a development mistake; catch it
        // once at startup instead of leaving a label empty in the UI.
        #[cfg(debug_assertions)]
        crate::i18n::validate();

        // One owner for the editable colors: the clear color is derived from
        // them, so later edits keep the frame and the background in sync.
        app.insert_resource(colors.clear_color())
            .insert_resource(colors)
            // The console sits where the user left it; the pointer capture is
            // filled in by the egui panels every frame.
            .insert_resource(console)
            // The UI text size the egui layer derives its styles from.
            .insert_resource(fonts)
            // Language the UI chrome is drawn in; commands stay English.
            .insert_resource(language)
            // Mouse chords the 3D view is navigated with; the camera reads them.
            .insert_resource(navigation)
            // Corner and size of the orientation gizmo drawn over the 3D view.
            .insert_resource(gizmo)
            // Background colour and opacity of the contextual menus.
            .insert_resource(menu)
            // Ground grid: colours (per user) plus the project-level cell size,
            // subdivision count and visibility the viewport draws with.
            .insert_resource(grid)
            // Display units of the project (length, angle, force). Project state,
            // so they start from their defaults and are never read from the user
            // settings file; `io/` will save them with the project.
            .insert_resource(UnitSettings::default())
            .init_resource::<UiPointerCapture>()
            // Reactive low power for both focus states: the app sleeps until an
            // event arrives, and mutating systems emit `RequestRedraw` when the
            // screen actually needs to be redrawn.
            .insert_resource(WinitSettings {
                focused_mode: UpdateMode::reactive_low_power(IDLE_SLEEP),
                unfocused_mode: UpdateMode::reactive_low_power(IDLE_SLEEP),
            })
            .add_plugins(
                DefaultPlugins
                    // Single `res/` tree for every runtime resource.
                    .set(AssetPlugin {
                        file_path: ASSET_ROOT.to_string(),
                        ..default()
                    })
                    .set(WindowPlugin {
                        primary_window: Some(Window {
                            title: "rFEA".to_string(),
                            name: Some(WINDOW_APP_ID.to_string()),
                            position: window.position(),
                            resolution: window.resolution(),
                            ..default()
                        }),
                        ..default()
                    }),
            )
            .add_plugins((
                ViewportPlugin,
                UiPlugin,
                CommandPlugin,
                AppIconPlugin,
                PersistPlugin,
            ))
            // After the plugins, so `PersistPlugin` finds the console log the
            // status line is reported through.
            .insert_resource(store);
    }
}
