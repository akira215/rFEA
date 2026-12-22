//! Application shell: window configuration, scheduling mode and global settings.
//!
//! Only windowing + rendering plugins are composed here (no audio, physics or
//! other game-oriented plugins), and the scheduler is put into the event-driven
//! low-power mode so the process idles at ~0% CPU/GPU.
//!
//! The shell also owns the OS-level identity of the app: the window title and
//! class/app id (used by desktop shells to match the icon) and the window icon
//! itself, which lives in the [`icon`] submodule.

use std::num::NonZero;
use std::path::{Path, PathBuf};
use std::time::Duration;

use bevy::asset::AssetPlugin;
use bevy::prelude::*;
use bevy::window::PresentMode;
use bevy::winit::{UpdateMode, WinitSettings};
use bevy_egui::input::EguiWantsInput;

use crate::command::CommandPlugin;
use crate::io::ProjectPlugin;
use crate::io::material_file::{DefaultMaterials, UserMaterials};
use crate::io::section_file::UserSections;
use crate::model::ModelPlugin;
use crate::shortcut::{ShortcutPlugin, ShortcutStore};
use crate::ui::UiPlugin;
use crate::viewport::ViewportPlugin;

mod icon;
pub(crate) mod input;
pub(crate) mod persist;
pub(crate) mod settings;

use icon::AppIconPlugin;
use input::UiPointerCapture;
use persist::{ConfigStore, PersistPlugin};
use settings::{BeamTool, GridSettings, InputMode, NodeTool, SnapSettings, UnitSettings};

/// Folder that holds every runtime resource (icons today, meshes/shaders/fonts
/// later). Setting it explicitly keeps a single `res/` tree instead of a second
/// `assets/` folder; packaged builds ship `res/` next to the executable.
const ASSET_ROOT: &str = "res";

/// `res/`, as an absolute path the asset server can always find.
///
/// Bevy resolves a *relative* `AssetPlugin::file_path` against `CARGO_MANIFEST_DIR`
/// when that variable is set (which `cargo run` does) and against the **executable's
/// folder** otherwise - so a binary launched on its own looked for
/// `target/<profile>/res` and lost its shaders. The folder is resolved here instead:
/// a packaged build keeps `res/` next to the executable, and a development build
/// falls back to the workspace copy it was built from.
pub(crate) fn asset_root() -> PathBuf {
    let packaged = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|dir| dir.join(ASSET_ROOT)))
        .filter(|dir| dir.is_dir());
    if let Some(packaged) = packaged {
        return packaged;
    }
    if cfg!(debug_assertions) {
        return Path::new(env!("CARGO_MANIFEST_DIR")).join(ASSET_ROOT);
    }
    PathBuf::from(ASSET_ROOT)
}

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
        // The keyboard shortcuts live in a file of their own, next to the settings: the
        // mapping is read here, before anything else exists, and only the command bus
        // writes it back.
        let shortcut_store = ShortcutStore::load(store.folder());
        let shortcuts = shortcut_store.bindings();
        // The user section library: the profiles saved with `section user save`, read from the
        // `sections/` folder beside `current.toml` before the command bus exists.
        let user_sections = UserSections::load(store.folder());
        // The two material libraries: the default one shipped in the asset root (`res/`,
        // read-only) and the user's own file beside `current.toml`, both read before the
        // command bus exists.
        let default_materials = DefaultMaterials::load(&asset_root());
        let user_materials = UserMaterials::load(store.folder());
        let window = store.settings().window();
        let colors = store.settings().colors();
        let console = store.settings().console();
        // The tool bar's side, tab and width are user settings, like the console's.
        let sidebar = store.settings().sidebar();
        // ... and so is the properties panel: whether it is open, which sheet it lists and
        // how wide it is.
        let properties = store.settings().properties();
        // How large the node markers are drawn; a display preference, so it is per user
        // like the panel layouts rather than part of the model.
        let nodes = store.settings().nodes();
        // How the beams are drawn and highlighted, for the same reason.
        let beams = store.settings().beams();
        // How the custom-section editor draws its draft: the point marker, the line and the ring
        // of a point that is still open.
        let section_editor = store.settings().section_editor();
        // How the crosshair of an armed creation tool is drawn: its span and colour,
        // and the size and colour of the tool's name and coordinate fields.
        let cursor = store.settings().cursor();
        // How the selection window is drawn: the crossing and enclosing colours and the
        // transparency of its fill.
        let selection_window = store.settings().selection_window();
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
            // The tool bar reopens on the edge and tab the user left it on.
            .insert_resource(sidebar)
            // Whether the node table is open and how wide it is; view state, so it is
            // restored from the settings file like the two panel layouts above.
            .insert_resource(properties)
            // How large the node markers are drawn (a display preference, in
            // centimetres), restored with the panels above.
            .insert_resource(nodes)
            // How large the beams are drawn, in which colour, and how they are highlighted.
            .insert_resource(beams)
            // How the custom-section editor draws its points, its lines and the ring of an open
            // point; a display preference like the two above.
            .insert_resource(section_editor)
            // How the crosshair of an armed creation tool is drawn, with the size and
            // colour of the tool's name and its three coordinate fields.
            .insert_resource(cursor)
            // The two colours of the selection window and the transparency of its fill.
            .insert_resource(selection_window)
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
            // Snapping modes of the editing tools. Project state like the units, so
            // they start switched off and `io/` will save them with the project; the
            // status bar's first icon shows the grid mode.
            .insert_resource(SnapSettings::default())
            // The input mode of a move's vector fields (auto, polar, relative,
            // absolute). Project state like the snapping modes: it starts at `Auto`
            // and stays what the user picked, whatever tool is armed.
            .insert_resource(InputMode::default())
            // Which modelling tool is armed in the 3D view. Project state too: the
            // node tool starts disarmed.
            .insert_resource(NodeTool::default())
            // ... and the beam tool, the only other one: one tool is ever in hand.
            .insert_resource(BeamTool::default())
            // Which key runs which action, and the file that records it.
            .insert_resource(shortcuts)
            .insert_resource(shortcut_store)
            // The profiles the user saved: the `sections/` folder of the settings layout.
            .insert_resource(user_sections)
            // The material libraries: the read-only default one and the user's own file.
            .insert_resource(default_materials)
            .insert_resource(user_materials)
            .init_resource::<UiPointerCapture>()
            // Reactive low power for both focus states: the app sleeps until an
            // event arrives, and mutating systems emit `RequestRedraw` when the
            // screen actually needs to be redrawn. A running gesture is the one
            // exception - see `keep_awake_while_the_pointer_is_down`.
            .insert_resource(WinitSettings {
                focused_mode: UpdateMode::reactive_low_power(IDLE_SLEEP),
                unfocused_mode: UpdateMode::reactive_low_power(IDLE_SLEEP),
            })
            // A held pointer must not be folded into the next update: that is what
            // makes a dialog being dragged trail the cursor.
            .add_systems(Update, keep_awake_while_the_pointer_is_down)
            .add_plugins(
                DefaultPlugins
                    // Single `res/` tree for every runtime resource, resolved to the
                    // folder that exists - beside a packaged executable, or the
                    // workspace copy for a development build (see `asset_root`).
                    .set(AssetPlugin {
                        file_path: asset_root().to_string_lossy().into_owned(),
                        ..default()
                    })
                    .set(WindowPlugin {
                        primary_window: Some(Window {
                            title: "rFEA".to_string(),
                            name: Some(WINDOW_APP_ID.to_string()),
                            position: window.position(),
                            resolution: window.resolution(),
                            // `Fifo` (the default) plus the default maximum frame
                            // latency of two queues every frame two to three vsyncs
                            // deep - the reason a dragged dialog visibly trails the
                            // cursor. Adaptive vsync keeps the pacing (no tearing)
                            // with the shallowest queue the driver offers.
                            present_mode: PresentMode::AutoVsync,
                            desired_maximum_frame_latency: Some(NonZero::<u32>::MIN),
                            ..default()
                        }),
                        ..default()
                    }),
            )
            .add_plugins((
                ModelPlugin,
                // The project document state: the file the session is attached to and the
                // reserved sections an open carried.
                ProjectPlugin,
                ViewportPlugin,
                UiPlugin,
                CommandPlugin,
                // After the command bus and the UI: it orders itself against the
                // dispatcher and reads the dialogs that suspend it.
                ShortcutPlugin,
                AppIconPlugin,
                PersistPlugin,
            ))
            // After the plugins, so `PersistPlugin` finds the console log the
            // status line is reported through.
            .insert_resource(store);
    }
}

/// Runs the event loop flat out while the pointer is doing something.
///
/// `reactive_low_power` is what keeps an idle window at ~0% CPU/GPU, but between
/// events it also pulls the next update behind the pending present (the runner
/// only updates once the previous redraw has been processed), so mouse moves
/// arrive coalesced and a dragged dialog or an orbiting camera stutters. A held
/// button therefore switches the focused mode to [`UpdateMode::Continuous`] - one
/// update and one present per refresh - and the release puts the low-power mode
/// back, so the application still sleeps the moment the gesture ends.
fn keep_awake_while_the_pointer_is_down(
    buttons: Res<ButtonInput<MouseButton>>,
    egui_wants: Res<EguiWantsInput>,
    mut settings: ResMut<WinitSettings>,
) {
    // `ButtonInput` covers the gestures the viewport owns (camera orbit/pan, the
    // console's resize band); `is_using_pointer` covers the ones egui owns while a
    // widget is dragged (a dialog title bar, a slider, a track). `wants_pointer_input`
    // is deliberately not used: it is false whenever a button is down off an area.
    let gesture = buttons.any_pressed([MouseButton::Left, MouseButton::Right, MouseButton::Middle])
        || egui_wants.is_using_pointer();
    let wanted = update_mode_for_pointer(gesture);
    if settings.focused_mode != wanted {
        settings.focused_mode = wanted;
    }
}

/// The scheduling mode that belongs to a pointer gesture.
///
/// Split out so the resting mode stays a one-line, testable rule.
fn update_mode_for_pointer(gesture: bool) -> UpdateMode {
    if gesture {
        UpdateMode::Continuous
    } else {
        UpdateMode::reactive_low_power(IDLE_SLEEP)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_asset_root_is_a_folder_that_really_holds_the_resources() {
        // The test binary lives under `target/…`, where there is no `res/`, so this
        // exercises the development fallback - the one a directly launched binary needs
        // (`cargo run` hides the problem by setting `CARGO_MANIFEST_DIR`).
        let root = asset_root();
        assert!(
            root.is_dir(),
            "the asset root {} does not exist",
            root.display()
        );
        for asset in [
            "shaders/viewport_grid.wgsl",
            "shaders/viewport_background.wgsl",
            "icons/app/rfea.ico",
            "i18n/en.toml",
            "materials/default.toml",
        ] {
            assert!(
                root.join(asset).is_file(),
                "{} is missing from the asset root {}",
                asset,
                root.display()
            );
        }
    }

    #[test]
    fn the_loop_sleeps_between_gestures_and_runs_flat_out_during_one() {
        assert_eq!(
            update_mode_for_pointer(false),
            UpdateMode::reactive_low_power(IDLE_SLEEP)
        );
        assert_eq!(update_mode_for_pointer(true), UpdateMode::Continuous);
    }

    #[test]
    fn a_held_button_switches_the_focused_mode_and_its_release_restores_it() {
        let mut app = App::new();
        app.insert_resource(WinitSettings {
            focused_mode: update_mode_for_pointer(false),
            unfocused_mode: update_mode_for_pointer(false),
        })
        .init_resource::<ButtonInput<MouseButton>>()
        .init_resource::<EguiWantsInput>()
        .add_systems(Update, keep_awake_while_the_pointer_is_down);

        // Nothing held: the app sleeps between events.
        app.update();
        assert_eq!(focused_mode(&app), update_mode_for_pointer(false));

        // Press: the gesture runs the loop flat out.
        app.world_mut()
            .resource_mut::<ButtonInput<MouseButton>>()
            .press(MouseButton::Left);
        app.update();
        assert_eq!(focused_mode(&app), UpdateMode::Continuous);

        // Release: back to the low-power resting mode, unfocused state untouched.
        app.world_mut()
            .resource_mut::<ButtonInput<MouseButton>>()
            .release(MouseButton::Left);
        app.update();
        assert_eq!(focused_mode(&app), update_mode_for_pointer(false));
        assert_eq!(
            app.world().resource::<WinitSettings>().unfocused_mode,
            update_mode_for_pointer(false)
        );
    }

    /// The focused mode the shell currently runs with.
    fn focused_mode(app: &App) -> UpdateMode {
        app.world().resource::<WinitSettings>().focused_mode
    }
}
