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

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use bevy_egui::input::EguiWantsInput;
use bevy_egui::{EguiPlugin, EguiPostUpdateSet, EguiPrimaryContextPass};

use crate::app::input::{TilesView, UiPointerCapture};
use crate::app::settings::{BeamTool, NodeTool};
use crate::command::CommandRequest;
use crate::viewport::Selection;

mod app_bar;
pub(crate) mod beam_orientation_dialog;
pub(crate) mod beam_table;
pub(crate) mod chrome;
pub(crate) mod console;
mod fonts;
pub(crate) mod gizmo;
pub(crate) mod help;
pub(crate) mod modal_drag;
pub(crate) mod move_nodes_dialog;
pub(crate) mod node_table;
pub(crate) mod properties;
pub(crate) mod selection_menu;
pub(crate) mod selection_overlay;
pub(crate) mod settings_file_dialog;
pub(crate) mod shortcuts_dialog;
pub(crate) mod sidebar;
pub(crate) mod status_bar;
pub(crate) mod tiles;
pub(crate) mod tool_cursor;
pub(crate) mod ui_settings;
pub(crate) mod units_dialog;

use app_bar::app_bar;
use beam_orientation_dialog::{BeamOrientationDialog, beam_orientation_dialog};
use beam_table::{BeamTablePanel, beam_table_panel};
use console::{ConsolePanel, console_panel};
use fonts::apply_font_size;
use gizmo::{ViewportGizmo, orientation_gizmo};
use help::{HelpDialog, help_dialog};
use move_nodes_dialog::{MoveNodesDialog, move_nodes_dialog};
use node_table::{NodeTablePanel, node_table_panel};
use properties::{PropertiesPanel, properties_panel};
use selection_menu::{SelectionMenu, selection_menu};
use selection_overlay::selection_overlay;
use settings_file_dialog::{SettingsFileDialog, settings_file_dialog};
use shortcuts_dialog::{ShortcutsDialog, shortcuts_dialog};
use sidebar::{SidebarPanel, sidebar_panel};
use status_bar::{SnapPopup, status_bar};
use tiles::{TilesState, apply_viewport_to_camera, tiles_panel};
use tool_cursor::{ToolCursor, tool_cursor};
use ui_settings::{UiSettingsDialog, ui_settings_dialog};
use units_dialog::{UnitsDialog, units_dialog};

/// Composes the egui user interface.
pub struct UiPlugin;

impl Plugin for UiPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(EguiPlugin::default());
        // The egui context is hosted by a dedicated full-window camera ordered after
        // the 3D view (`viewport::spawn_scene`), never by the first camera the plugin
        // happens to find: the 3D camera renders into the 3D pane only, and the
        // clearing camera runs before it.
        app.world_mut()
            .resource_mut::<bevy_egui::EguiGlobalSettings>()
            .auto_create_primary_context = false;
        app.init_resource::<UiSettingsDialog>()
            .init_resource::<HelpDialog>()
            .init_resource::<SettingsFileDialog>()
            .init_resource::<UnitsDialog>()
            .init_resource::<MoveNodesDialog>()
            .init_resource::<BeamOrientationDialog>()
            .init_resource::<ShortcutsDialog>()
            .init_resource::<SelectionMenu>()
            .init_resource::<SnapPopup>()
            .init_resource::<ToolCursor>()
            .init_resource::<ConsolePanel>()
            .init_resource::<SidebarPanel>()
            .init_resource::<NodeTablePanel>()
            .init_resource::<BeamTablePanel>()
            .init_resource::<PropertiesPanel>()
            .init_resource::<ViewportGizmo>()
            // The tile tree and the rectangle the 3D view takes. The tree is laid
            // out first in the pass below; the panels are then drawn into the
            // rectangles it published.
            .init_resource::<TilesState>()
            .init_resource::<TilesView>()
            // The menu font size is applied first, so every panel below is laid
            // out with the size the user chose (the console reads its own size
            // from `FontSettings` directly). The bar runs next, so a click on its
            // menu opens the dialog or toggles the console without waiting for a
            // second frame. The status bar follows: it owns the bottom strip of the
            // window, which the tool bar and the console have to stay clear of. The
            // tool bar is a docked panel too, so the node table hugs the left edge of
            // the room it leaves, and the console is laid out in what the bar, the
            // status bar, the tool bar and the table leave over. The dialogs come
            // after the panels so they cover them, and the gizmo is drawn last on the
            // background layer: it is an overlay that must sit above the 3D view but
            // below any modal.
            .add_systems(
                EguiPrimaryContextPass,
                (
                    (
                        apply_font_size,
                        reset_pointer_capture,
                        // A modal owns the whole viewport, so the pointer capture is published
                        // before anything is drawn: an overlay that draws after the panels reads
                        // it in the same frame it captured, instead of one frame late.
                        capture_modal_pointer,
                        escape_tool,
                        // The workspace layout comes first: the tile tree decides where
                        // every pane sits and the camera viewport is the 3D pane, before
                        // any panel body is drawn or any pointer capture is published.
                        tiles_panel,
                        apply_viewport_to_camera,
                        app_bar,
                        status_bar,
                        sidebar_panel,
                        // The properties panel comes first of the three: its tab strip
                        // decides the body rectangle the open sheet draws into.
                        properties_panel,
                        node_table_panel,
                        beam_table_panel,
                        console_panel,
                        // The rings, the ids and the highlight lines of the selection: an
                        // overlay on the 3D view, drawn after the panels so it knows the
                        // band they left and before the dialogs, which must cover it.
                        selection_overlay,
                        // The creation crosshair, drawn last of the overlays: it stands where
                        // the armed tool would create something, writes the tool's name
                        // against it and lets the point be typed instead of clicked.
                        tool_cursor,
                    )
                        .chain(),
                    (
                        ui_settings_dialog,
                        units_dialog,
                        shortcuts_dialog,
                        move_nodes_dialog,
                        beam_orientation_dialog,
                        help_dialog,
                        settings_file_dialog,
                        orientation_gizmo,
                        // The selection context menu is drawn last: it must see the pointer
                        // the panels and the gizmo already claimed, so a right-click on any
                        // of them never opens it.
                        selection_menu,
                    )
                        .chain(),
                )
                    .chain(),
            )
            // The tile layout decides whether the 3D camera is active and which
            // rectangle it renders, and Bevy derives the directional light's shadow
            // cascades from exactly that camera state: `build_directional_light_cascades`
            // skips an inactive camera, while `prepare_lights` unwraps the cascade
            // entry of every extracted `Camera3d` view. This pass therefore has to run
            // first - otherwise the frame that activates the camera (the 3D pane gets
            // its rectangle one frame after the window opens) panics in the renderer.
            .configure_sets(
                PostUpdate,
                EguiPostUpdateSet::EndPass
                    .before(bevy::light::SimulationLightSystems::UpdateDirectionalLightCascades),
            );
    }
}

/// Drops the pointer capture the panels published last frame.
fn reset_pointer_capture(mut capture: ResMut<UiPointerCapture>) {
    capture.reset();
}

/// The command that puts the node tool down - what `Esc` queues.
///
/// Each editing tool has one of these, so putting a tool down is always an action the
/// user can type as well (`.clinerules/20-bevy.md`, *Editing tools*).
const NODE_TOOL_ESCAPE: &str = "model node tool off";

/// The command that puts the beam tool down.
const BEAM_TOOL_ESCAPE: &str = "model beam tool off";

/// The command that empties the selection, which `Esc` queues while no tool is armed.
const SELECTION_CLEAR: &str = "select clear";

/// Puts the armed editing tool down when the user presses `Esc`.
///
/// **Every editing tool is escapable**, and escaping is a command: the shortcut queues
/// the tool's own `… off` line, so the console records it like any other action and
/// nothing writes the tool state behind the command bus. The shortcut is inert while the
/// UI owns the keyboard - a dialog, a popup or a focused text field - where `Esc`
/// already means "close" or "release"; that is what stops it from disarming a tool on
/// the way out of a dialog.
fn escape_tool(
    keys: Res<ButtonInput<KeyCode>>,
    egui_wants: Res<EguiWantsInput>,
    modals: Modals,
    tool: Res<NodeTool>,
    beam_tool: Res<BeamTool>,
    selection: Res<Selection>,
    mut requests: MessageWriter<CommandRequest>,
) {
    if !keys.just_pressed(KeyCode::Escape) {
        return;
    }
    if modals.ui_owns_keyboard(&egui_wants) {
        return;
    }

    for line in escape_commands(*tool, *beam_tool, &selection) {
        requests.write(CommandRequest::new(line));
    }
}

/// The dialog, the context menu and the snap popup, which answer keys themselves.
///
/// One owner for the question every keyboard shortcut asks - "does the UI own the
/// keyboard right now?" - so `Esc` and the shortcuts of `crate::shortcut` cannot
/// disagree about what is open, and a new dialog is added here instead of in each of
/// them. The dialogs also publish the pointer capture while they are up (see
/// [`capture_modal_pointer`]).
#[derive(SystemParam)]
pub(crate) struct Modals<'w> {
    /// The `UI Settings…` dialog.
    settings: Res<'w, UiSettingsDialog>,
    /// The `Units` dialog.
    units: Res<'w, UnitsDialog>,
    /// The settings file picker.
    picker: Res<'w, SettingsFileDialog>,
    /// The command reference.
    help: Res<'w, HelpDialog>,
    /// The `Move nodes` dialog.
    move_nodes: Res<'w, MoveNodesDialog>,
    /// The `Beam orientation` dialog.
    orientation: Res<'w, BeamOrientationDialog>,
    /// The keyboard shortcuts dialog.
    shortcuts: Res<'w, ShortcutsDialog>,
    /// The selection context menu.
    menu: Res<'w, SelectionMenu>,
    /// The node-snap radius popup.
    popup: Res<'w, SnapPopup>,
}

impl Modals<'_> {
    /// Whether a modal dialog is on screen.
    pub(crate) fn any_open(&self) -> bool {
        self.settings.is_open()
            || self.units.is_open()
            || self.picker.is_open()
            || self.help.is_open()
            || self.move_nodes.is_open()
            || self.orientation.is_open()
            || self.shortcuts.is_open()
    }

    /// Whether the UI owns the keyboard, so `Esc` means "close" or "release" and a
    /// keyboard shortcut means nothing.
    ///
    /// The context menu and the snap popup answer `Esc` themselves, so they own the
    /// key for the same reason a dialog does.
    pub(crate) fn ui_owns_keyboard(&self, egui_wants: &EguiWantsInput) -> bool {
        ui_owns_keyboard(
            egui_wants,
            self.any_open() || self.menu.is_open() || self.popup.is_open(),
        )
    }
}

/// Whether the UI owns the keyboard, so `Esc` means "close" or "release" instead of
/// "put the tool down".
fn ui_owns_keyboard(egui_wants: &EguiWantsInput, dialog_open: bool) -> bool {
    dialog_open || egui_wants.wants_any_keyboard_input()
}

/// The lines `Esc` queues: the armed editing tool's own `… off` form - one per tool, so a
/// new tool adds its line here and its icon to the tool pane - or, while nothing is in
/// hand, the line that empties the selection.
///
/// The tool wins: `Esc` is "put down what I am holding", and what the user holds is the
/// tool, then the selection.
fn escape_commands(
    tool: NodeTool,
    beam_tool: BeamTool,
    selection: &Selection,
) -> impl Iterator<Item = &'static str> {
    let node = tool.armed.then_some(NODE_TOOL_ESCAPE);
    let beam = beam_tool.armed.then_some(BEAM_TOOL_ESCAPE);
    let nothing_in_hand = !tool.armed && !beam_tool.armed;
    let clear = (nothing_in_hand && !selection.is_empty()).then_some(SELECTION_CLEAR);
    node.into_iter().chain(beam).chain(clear)
}

/// A modal owns the whole viewport: the camera must not orbit, pan or zoom behind
/// it.
///
/// The dialogs draw an egui backdrop over the 3D view, but they are not panels, so
/// they have to publish the panels' hit test themselves - like the bar, the console
/// and the gizmo do - for the viewport to ignore the pointer on the very frame a
/// dialog opens instead of one frame later.
fn capture_modal_pointer(modals: Modals, mut capture: ResMut<UiPointerCapture>) {
    capture.capture(modals.any_open());
}

#[cfg(test)]
mod tests {
    use bevy::ecs::message::Messages;

    use super::*;

    #[test]
    fn an_open_modal_captures_the_pointer() {
        let mut app = App::new();
        app.init_resource::<UiSettingsDialog>()
            .init_resource::<UnitsDialog>()
            .init_resource::<SettingsFileDialog>()
            .init_resource::<HelpDialog>()
            .init_resource::<MoveNodesDialog>()
            .init_resource::<BeamOrientationDialog>()
            .init_resource::<ShortcutsDialog>()
            .init_resource::<SelectionMenu>()
            .init_resource::<SnapPopup>()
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

    /// An app with the escape shortcut and the resources it reads.
    fn escape_app(tool: NodeTool, beam_tool: BeamTool) -> App {
        let mut app = App::new();
        app.init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<EguiWantsInput>()
            .init_resource::<UiSettingsDialog>()
            .init_resource::<UnitsDialog>()
            .init_resource::<SettingsFileDialog>()
            .init_resource::<HelpDialog>()
            .init_resource::<MoveNodesDialog>()
            .init_resource::<BeamOrientationDialog>()
            .init_resource::<ShortcutsDialog>()
            .init_resource::<SelectionMenu>()
            .init_resource::<SnapPopup>()
            .init_resource::<Selection>()
            .insert_resource(tool)
            .insert_resource(beam_tool)
            .add_message::<CommandRequest>()
            .add_systems(Update, escape_tool);
        app.update();
        app
    }

    /// The command lines `app` queued since the last call.
    fn queued(app: &mut App) -> Vec<String> {
        app.world_mut()
            .resource_mut::<Messages<CommandRequest>>()
            .drain()
            .map(|request| request.line)
            .collect()
    }

    /// Presses `Esc` and runs one frame.
    fn press_escape(app: &mut App) {
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::Escape);
        app.update();
    }

    #[test]
    fn escape_puts_the_armed_tool_down_through_its_own_command() {
        let mut app = escape_app(
            NodeTool {
                armed: true,
                ..NodeTool::default()
            },
            BeamTool::default(),
        );
        // Nothing is queued until the key is pressed.
        assert!(queued(&mut app).is_empty());

        press_escape(&mut app);
        assert_eq!(queued(&mut app), [NODE_TOOL_ESCAPE]);
        // The shortcut is not a hidden path: the line is the tool's own `off` form.
        assert_eq!(NODE_TOOL_ESCAPE, "model node tool off");
    }

    #[test]
    fn escape_puts_the_beam_tool_down_through_its_own_command() {
        let mut app = escape_app(
            NodeTool::default(),
            BeamTool {
                armed: true,
                ..BeamTool::default()
            },
        );
        press_escape(&mut app);
        assert_eq!(queued(&mut app), [BEAM_TOOL_ESCAPE]);
        assert_eq!(BEAM_TOOL_ESCAPE, "model beam tool off");
    }

    #[test]
    fn escape_does_nothing_while_no_tool_is_armed() {
        let mut app = escape_app(NodeTool::default(), BeamTool::default());
        press_escape(&mut app);
        assert!(queued(&mut app).is_empty());
    }

    #[test]
    fn escape_is_inert_while_a_dialog_owns_the_keyboard() {
        let mut app = escape_app(
            NodeTool {
                armed: true,
                ..NodeTool::default()
            },
            BeamTool::default(),
        );
        app.world_mut().resource_mut::<HelpDialog>().open();

        // `Esc` closes the dialog; it must not put the tool down on the way out.
        press_escape(&mut app);
        assert!(queued(&mut app).is_empty());
    }

    #[test]
    fn the_ui_owns_the_keyboard_while_a_dialog_is_open_or_egui_wants_it() {
        let egui = EguiWantsInput::default();
        assert!(!ui_owns_keyboard(&egui, false));
        assert!(ui_owns_keyboard(&egui, true));
    }

    #[test]
    fn every_armed_tool_has_one_escape_line() {
        assert_eq!(
            escape_commands(
                NodeTool {
                    armed: true,
                    ..NodeTool::default()
                },
                BeamTool::default(),
                &Selection::default()
            )
            .collect::<Vec<_>>(),
            [NODE_TOOL_ESCAPE]
        );
        assert_eq!(
            escape_commands(
                NodeTool::default(),
                BeamTool {
                    armed: true,
                    ..BeamTool::default()
                },
                &Selection::default()
            )
            .collect::<Vec<_>>(),
            [BEAM_TOOL_ESCAPE]
        );
        assert_eq!(
            escape_commands(
                NodeTool::default(),
                BeamTool::default(),
                &Selection::default()
            )
            .count(),
            0,
            "a tool that is not armed and a selection that is empty have nothing to escape"
        );
    }

    #[test]
    fn escape_clears_the_selection_while_no_tool_is_armed() {
        let mut app = escape_app(NodeTool::default(), BeamTool::default());
        let mut selection = Selection::default();
        selection.replace(
            [crate::model::NodeId::new(1)].into_iter().collect(),
            Default::default(),
        );
        *app.world_mut().resource_mut::<Selection>() = selection;

        // The shortcut is the command, so the console records the clear like any action.
        press_escape(&mut app);
        assert_eq!(queued(&mut app), [SELECTION_CLEAR]);
        assert_eq!(SELECTION_CLEAR, "select clear");
    }

    #[test]
    fn a_tool_in_hand_escapes_before_the_selection_does() {
        let mut app = escape_app(
            NodeTool {
                armed: true,
                ..NodeTool::default()
            },
            BeamTool::default(),
        );
        let mut selection = Selection::default();
        selection.replace(
            [crate::model::NodeId::new(1)].into_iter().collect(),
            Default::default(),
        );
        *app.world_mut().resource_mut::<Selection>() = selection;

        // One press puts the tool down; the selection is left for the next one.
        press_escape(&mut app);
        assert_eq!(queued(&mut app), [NODE_TOOL_ESCAPE]);
    }
}
