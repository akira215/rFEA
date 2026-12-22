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
use bevy_egui::{EguiInput, EguiPlugin, EguiPostUpdateSet, EguiPrimaryContextPass};

use crate::app::input::{TilesView, UiPointerCapture};
use crate::app::settings::{BeamTool, NodeTool};
use crate::command::CommandRequest;
use crate::viewport::{MoveTool, Selection, SelectionWindow};

mod app_bar;
pub(crate) mod beam_orientation_dialog;
pub(crate) mod beam_table;
pub(crate) mod chrome;
pub(crate) mod color_dialog;
pub(crate) mod console;
pub(crate) mod eye_glyph;

mod fonts;
pub(crate) mod gizmo;
pub(crate) mod group_table;
pub(crate) mod help;
pub(crate) mod material_library_dialog;
pub(crate) mod material_table;
pub(crate) mod material_unsaved_dialog;
pub(crate) mod material_view;
pub(crate) mod modal_drag;
pub(crate) mod move_block;
pub(crate) mod native_file_dialog;
pub(crate) mod node_table;
pub(crate) mod properties;
pub(crate) mod section_dialog;
pub(crate) mod section_name_dialog;
pub(crate) mod section_table;
pub(crate) mod section_unsaved_dialog;
pub(crate) mod section_user_dialog;
pub(crate) mod section_view;
pub(crate) mod selection_menu;
pub(crate) mod selection_overlay;
pub(crate) mod shortcuts_dialog;
pub(crate) mod sidebar;
pub(crate) mod snap_glyph;
pub(crate) mod status_bar;
pub(crate) mod tiles;
pub(crate) mod tool_cursor;
pub(crate) mod ui_settings;
pub(crate) mod units_dialog;
pub(crate) mod unsaved_dialog;

use app_bar::app_bar;
use beam_orientation_dialog::{BeamOrientationDialog, beam_orientation_dialog};
use beam_table::{BeamTablePanel, beam_table_panel};
use console::{ConsolePanel, console_panel};
use fonts::apply_font_size;
use gizmo::{ViewportGizmo, orientation_gizmo};
use group_table::{GroupTablePanel, group_table_panel};
use help::{HelpDialog, help_dialog};
use material_library_dialog::{MaterialLibraryDialog, material_library_dialog};
use material_table::{MaterialTablePanel, material_table_panel};
use material_unsaved_dialog::{MaterialUnsavedDialog, material_unsaved_dialog};
use material_view::MaterialView;
use move_block::{MoveBlock, move_block};
use native_file_dialog::{open_drawing_dialog, open_project_dialog, open_settings_dialog};
use node_table::{NodeTablePanel, node_table_panel};
use properties::{PropertiesPanel, properties_panel};
use section_dialog::{SectionDialog, section_dialog};
use section_name_dialog::{SectionNameDialog, section_name_dialog};
use section_table::{SectionTablePanel, section_table_panel};
use section_unsaved_dialog::{SectionUnsavedDialog, section_unsaved_dialog};
use section_user_dialog::{SectionUserDialog, section_user_dialog};
use section_view::{SectionView, section_view};
use selection_menu::{SelectionMenu, selection_menu};
use selection_overlay::selection_overlay;
use shortcuts_dialog::{ShortcutsDialog, shortcuts_dialog};
use sidebar::{SidebarPanel, sidebar_panel};
use status_bar::{GroupPicker, SnapPopup, status_bar};
use tiles::{PaneSlot, TabRename, TilesState, apply_viewport_to_camera, tiles_panel};
use tool_cursor::{ToolCursor, tool_cursor};
use ui_settings::{UiSettingsDialog, ui_settings_dialog};
use units_dialog::{UnitsDialog, units_dialog};
use unsaved_dialog::{UnsavedDialog, unsaved_dialog};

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
            .init_resource::<UnitsDialog>()
            .init_resource::<BeamOrientationDialog>()
            .init_resource::<ShortcutsDialog>()
            .init_resource::<UnsavedDialog>()
            .init_resource::<SelectionMenu>()
            .init_resource::<SnapPopup>()
            .init_resource::<GroupPicker>()
            .init_resource::<ToolCursor>()
            .init_resource::<MoveBlock>()
            .init_resource::<ConsolePanel>()
            .init_resource::<SidebarPanel>()
            .init_resource::<NodeTablePanel>()
            .init_resource::<BeamTablePanel>()
            .init_resource::<GroupTablePanel>()
            .init_resource::<SectionTablePanel>()
            .init_resource::<MaterialTablePanel>()
            .init_resource::<SectionDialog>()
            .init_resource::<SectionNameDialog>()
            .init_resource::<SectionUserDialog>()
            .init_resource::<SectionUnsavedDialog>()
            .init_resource::<SectionView>()
            .init_resource::<MaterialLibraryDialog>()
            .init_resource::<MaterialUnsavedDialog>()
            .init_resource::<MaterialView>()
            .init_resource::<PropertiesPanel>()
            .init_resource::<ViewportGizmo>()
            // The tile tree and the rectangle the 3D view takes. The tree is laid
            // out first in the pass below; the panels are then drawn into the
            // rectangles it published.
            .init_resource::<TilesState>()
            .init_resource::<TilesView>()
            .init_resource::<TabRename>()
            // `Tab` is a field block's key while one is in hand, so egui must not read it as focus
            // navigation; the filter runs in `Update`, after `bevy_egui` has translated the keys and
            // before its pass reads them back.
            .add_systems(Update, keep_tab_for_the_blocks)
            // The OS file dialog runs in `Update`, after the command that asked for it, so
            // a menu click opens it in the frame the request was dispatched.
            .add_systems(
                Update,
                (
                    open_drawing_dialog.after(crate::command::dispatch_commands),
                    open_settings_dialog.after(crate::command::dispatch_commands),
                    open_project_dialog.after(crate::command::dispatch_commands),
                ),
            )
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
                        group_table_panel,
                        section_table_panel,
                        material_table_panel,
                        console_panel,
                        // The rings, the ids and the highlight lines of the selection: an
                        // overlay on the 3D view, drawn after the panels so it knows the
                        // band they left and before the dialogs, which must cover it.
                        selection_overlay,
                    )
                        .chain(),
                    (
                        // The custom-section canvas is a pane body like the tables: it draws
                        // into the rectangle the tile workspace published for it.
                        section_view,
                        // The creation crosshair: it stands where the armed tool would create
                        // something, writes the tool's name against it and lets the point be
                        // typed instead of clicked.
                        tool_cursor,
                        // The move's crosshair and fields: the move reads the keys, and while
                        // its origin pick is armed its field locks publish the `AimConstraint`
                        // after the creation crosshair published its own (no tool is armed then).
                        move_block,
                    )
                        .chain(),
                    (
                        ui_settings_dialog,
                        units_dialog,
                        shortcuts_dialog,
                        beam_orientation_dialog,
                        section_dialog,
                        section_name_dialog,
                        section_user_dialog,
                        section_unsaved_dialog,
                        material_library_dialog,
                        material_unsaved_dialog,
                        // The "Unsaved changes" prompt sits above the dialogs a command
                        // opened and below the help viewer: it is a question about a file,
                        // not a working surface.
                        unsaved_dialog,
                        help_dialog,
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
/// **Every editing tool is escapable**, and escaping a *tool* is a command: the shortcut queues
/// the tool's own `… off` line, so the console records it like any other action and
/// nothing writes the tool state behind the command bus. A **live move** is the one gesture with
/// nothing to queue: it never changed the model, so `Esc` only drops the grab and the selection it
/// was moving stays picked. A **selection window** is the same kind of gesture: it never changed
/// the selection, so `Esc` drops it and queues nothing either. The section editor answers the same
/// way - its own move and box are dropped first, then the line its `SectionView::escape_command`
/// names: the tool, modifier or radius edit in hand goes down through its `… off` line, and with
/// nothing in hand the pick is cleared with `section select clear` (the twin of the 3D view's
/// `select clear`), so a first `Esc` leaves the tool and a second empties the selection. The
/// shortcut is inert while the UI owns the keyboard - a
/// dialog, a popup or a focused text field - where `Esc` already means "close" or "release"; that
/// is what stops it from disarming a tool on the way out of a dialog.
#[allow(clippy::too_many_arguments)]
fn escape_tool(
    keys: Res<ButtonInput<KeyCode>>,
    egui_wants: Res<EguiWantsInput>,
    modals: Modals,
    tool: Res<NodeTool>,
    beam_tool: Res<BeamTool>,
    selection: Res<Selection>,
    mut move_tool: ResMut<MoveTool>,
    mut window: ResMut<SelectionWindow>,
    mut section: ResMut<SectionView>,
    mut requests: MessageWriter<CommandRequest>,
) {
    if !keys.just_pressed(KeyCode::Escape) {
        return;
    }
    // The section canvas' right-click menu owns the key while it is up: `Esc` closes it, and it
    // never drops the edge in hand behind the menu's back.
    if section.menu_open() || modals.ui_owns_keyboard(&egui_wants) {
        return;
    }
    // The move in flight goes first: it is a gesture, not an armed tool, and the selection it was
    // about must survive the escape. Nothing bridges: the geometry it hid comes back at once.
    // A pending origin pick is the same kind of gesture: `Esc` drops it and queues nothing.
    if move_tool.cancel_origin() || move_tool.cancel() {
        return;
    }
    // ... and a selection window too: dropping the rubber band changes no selection.
    if window.cancel() {
        return;
    }
    // The section editor's own gestures are the same kind: a live move, then a box or a lasso.
    if section.cancel_gesture() {
        return;
    }
    // The tool in the hand of the **view in front** goes down through its own `… off` line. The
    // section editor's line or point in hand is part of its tool, so `section tool … off` puts
    // both down and leaves the editor in its selection mode; with nothing in hand its pick goes
    // next (`section select clear`), the same fallback the 3D view keeps for `select clear`.
    if matches!(section.pane, PaneSlot::At(_)) {
        if let Some(line) = section.escape_command() {
            requests.write(CommandRequest::new(line));
        }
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
    /// The command reference.
    help: Res<'w, HelpDialog>,
    /// The `Beam orientation` dialog.
    orientation: Res<'w, BeamOrientationDialog>,
    /// The keyboard shortcuts dialog.
    shortcuts: Res<'w, ShortcutsDialog>,
    /// The "Unsaved changes" prompt.
    unsaved: Res<'w, UnsavedDialog>,
    /// The selection context menu.
    menu: Res<'w, SelectionMenu>,
    /// The node-snap radius popup.
    popup: Res<'w, SnapPopup>,
    /// The list of the model's groups the status bar opens.
    groups: Res<'w, GroupPicker>,
    /// The group sheet, only for the open state of its row context menu.
    group_table: Res<'w, GroupTablePanel>,
    /// The section sheet, only for the open state of its method menu.
    section_table: Res<'w, SectionTablePanel>,
    /// The tool sidedock, only for the open state of the `Geometry` frame's method menus.
    sidebar: Res<'w, SidebarPanel>,
    /// The dialog that builds a parametric section.
    section: Res<'w, SectionDialog>,
    /// The dialog that asks for a custom section's name.
    section_name: Res<'w, SectionNameDialog>,
    /// The user section library dialog.
    section_user: Res<'w, SectionUserDialog>,
    /// The "Unsaved section" prompt.
    section_unsaved: Res<'w, SectionUnsavedDialog>,
    /// The material library dialog.
    material_library: Res<'w, MaterialLibraryDialog>,
    /// The "Unsaved material" prompt.
    material_unsaved: Res<'w, MaterialUnsavedDialog>,
}

impl Modals<'_> {
    /// Whether a modal dialog is on screen.
    pub(crate) fn any_open(&self) -> bool {
        self.settings.is_open()
            || self.units.is_open()
            || self.help.is_open()
            || self.orientation.is_open()
            || self.shortcuts.is_open()
            || self.unsaved.is_open()
            || self.section.is_open()
            || self.section_name.is_open()
            || self.section_user.is_open()
            || self.section_unsaved.is_open()
            || self.material_library.is_open()
            || self.material_unsaved.is_open()
    }

    /// Whether the UI owns the keyboard, so `Esc` means "close" or "release" and a
    /// keyboard shortcut means nothing.
    ///
    /// The context menu, the snap popup, the group picker, the group sheet's row menu, the
    /// section sheet's method menu and the tool sidedock's method menus answer `Esc`
    /// themselves, so they own the key for the same reason a dialog does.
    pub(crate) fn ui_owns_keyboard(&self, egui_wants: &EguiWantsInput) -> bool {
        ui_owns_keyboard(
            egui_wants,
            self.any_open()
                || self.menu.is_open()
                || self.popup.is_open()
                || self.groups.is_open()
                || self.group_table.menu_open()
                || self.section_table.menu_open()
                || self.sidebar.menu_open(),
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

/// Keeps `Tab` away from egui's focus navigation while a block of fields could take it.
///
/// `Tab` is the comma's twin in the creation crosshair and in the move block - both read it as
/// `Stroke::Next`, "lock this field and hand over to the next one" - but egui reads the same key as
/// "move the keyboard focus" and would hand it to the first focusable widget: a focus ring would
/// appear on a menu button and, worse, the block would stop taking keystrokes because
/// `EguiWantsInput::wants_any_keyboard_input()` would then be true. The event is removed from the
/// **egui input** only; the blocks read Bevy's `KeyboardInput` messages, which are untouched.
fn keep_tab_for_the_blocks(
    tool: Res<NodeTool>,
    beam_tool: Res<BeamTool>,
    move_tool: Res<MoveTool>,
    egui_wants: Res<EguiWantsInput>,
    modals: Modals,
    mut inputs: Query<&mut EguiInput>,
) {
    if !keeps_tab(
        tool.armed || beam_tool.armed,
        move_tool.is_grab() || move_tool.is_origin(),
        modals.any_open() || egui_wants.wants_any_keyboard_input(),
    ) {
        return;
    }
    for mut input in &mut inputs {
        // Only write when there is a `Tab` to take, so an idle frame does not mark the input changed.
        if input.0.events.iter().any(is_tab) {
            input.0.events.retain(|event| !is_tab(event));
        }
    }
}

/// Whether a field block may take `Tab` this frame, which is exactly when egui must not.
///
/// It may while one of them is in the user's hand - a creation tool armed or a move in flight - and
/// only while the UI is not using the keyboard itself: a dialog's widgets and the console prompt
/// keep their own `Tab`, because that is where the focus should move then.
fn keeps_tab(in_hand: bool, moving: bool, ui_owns_keyboard: bool) -> bool {
    (in_hand || moving) && !ui_owns_keyboard
}

/// Whether `event` is the `Tab` key, which the field blocks read as `,`.
fn is_tab(event: &bevy_egui::egui::Event) -> bool {
    matches!(
        event,
        bevy_egui::egui::Event::Key {
            key: bevy_egui::egui::Key::Tab,
            ..
        }
    )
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
            .init_resource::<HelpDialog>()
            .init_resource::<BeamOrientationDialog>()
            .init_resource::<ShortcutsDialog>()
            .init_resource::<UnsavedDialog>()
            .init_resource::<SelectionMenu>()
            .init_resource::<SnapPopup>()
            .init_resource::<GroupPicker>()
            .init_resource::<GroupTablePanel>()
            .init_resource::<SectionTablePanel>()
            .init_resource::<MaterialTablePanel>()
            .init_resource::<SectionDialog>()
            .init_resource::<SectionNameDialog>()
            .init_resource::<SectionUserDialog>()
            .init_resource::<SectionUnsavedDialog>()
            .init_resource::<SectionView>()
            .init_resource::<MaterialLibraryDialog>()
            .init_resource::<MaterialUnsavedDialog>()
            .init_resource::<MaterialView>()
            .init_resource::<SidebarPanel>()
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
            .init_resource::<HelpDialog>()
            .init_resource::<BeamOrientationDialog>()
            .init_resource::<ShortcutsDialog>()
            .init_resource::<UnsavedDialog>()
            .init_resource::<SelectionMenu>()
            .init_resource::<SnapPopup>()
            .init_resource::<GroupPicker>()
            .init_resource::<GroupTablePanel>()
            .init_resource::<SectionTablePanel>()
            .init_resource::<MaterialTablePanel>()
            .init_resource::<SectionDialog>()
            .init_resource::<SectionNameDialog>()
            .init_resource::<SectionUserDialog>()
            .init_resource::<SectionUnsavedDialog>()
            .init_resource::<SectionView>()
            .init_resource::<MaterialLibraryDialog>()
            .init_resource::<MaterialUnsavedDialog>()
            .init_resource::<MaterialView>()
            .init_resource::<SidebarPanel>()
            .init_resource::<Selection>()
            .init_resource::<SelectionWindow>()
            .init_resource::<MoveTool>()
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
    fn escape_puts_the_section_tool_down_through_its_own_command() {
        let mut app = escape_app(NodeTool::default(), BeamTool::default());
        // The section editor is the view in front, with its line tool in hand - the state a fresh
        // draft opens in.
        {
            let mut section = app.world_mut().resource_mut::<SectionView>();
            section.pane = PaneSlot::At(bevy_egui::egui::Rect::from_min_size(
                bevy_egui::egui::Pos2::ZERO,
                bevy_egui::egui::vec2(400.0, 300.0),
            ));
        }
        assert_eq!(
            app.world().resource::<SectionView>().armed(),
            Some(crate::command::SectionTool::Line)
        );

        press_escape(&mut app);
        assert_eq!(queued(&mut app), ["section tool line off"]);

        // The effect the line carries takes the tool - and the line in hand with it - down; the
        // editor is then in its selection mode, where `Esc` has nothing left to put down.
        app.world_mut().resource_mut::<SectionView>().set_tool(None);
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
    fn escape_is_inert_while_a_method_menu_of_the_tool_bar_is_open() {
        let mut app = escape_app(
            NodeTool {
                armed: true,
                ..NodeTool::default()
            },
            BeamTool::default(),
        );
        app.world_mut()
            .resource_mut::<SidebarPanel>()
            .open_method_menu();

        // `Esc` closes the menu the bar owns; it must not put the tool down on the way out.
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

    #[test]
    fn a_live_move_escapes_without_touching_the_selection() {
        let mut app = escape_app(NodeTool::default(), BeamTool::default());
        let mut selection = Selection::default();
        selection.replace(
            [crate::model::NodeId::new(1)].into_iter().collect(),
            Default::default(),
        );
        *app.world_mut().resource_mut::<Selection>() = selection;
        // A move is in flight: the gesture never changed the model, so `Esc` only drops it.
        let mut model = crate::model::Model::default();
        model
            .apply(&crate::model::ModelEdit::Add(crate::model::Node::at(
                crate::model::NodeId::new(1),
                bevy::math::DVec3::ZERO,
            )))
            .unwrap();
        assert!(
            app.world_mut()
                .resource_mut::<MoveTool>()
                .grab(crate::model::NodeId::new(1), &model)
        );

        press_escape(&mut app);

        assert!(queued(&mut app).is_empty(), "a move queues no command");
        assert!(!app.world().resource::<MoveTool>().is_grab());
        // The selection it was about survives: escaping a gesture is not clearing the set.
        assert!(!app.world().resource::<Selection>().is_empty());
    }

    #[test]
    fn a_selection_window_escapes_without_queueing() {
        let mut app = escape_app(NodeTool::default(), BeamTool::default());
        *app.world_mut().resource_mut::<SelectionWindow>() =
            SelectionWindow::armed(bevy::math::Vec2::ZERO);
        let mut selection = Selection::default();
        selection.replace(
            [crate::model::NodeId::new(1)].into_iter().collect(),
            Default::default(),
        );
        *app.world_mut().resource_mut::<Selection>() = selection;

        // A box is a gesture, like a live move: dropping it changes nothing, so `Esc` queues
        // nothing and the selection it was about survives.
        press_escape(&mut app);
        assert!(queued(&mut app).is_empty(), "a box queues no command");
        assert!(!app.world().resource::<SelectionWindow>().is_active());
        assert!(!app.world().resource::<Selection>().is_empty());
    }

    #[test]
    fn tab_is_a_block_key_only_while_a_block_can_take_it() {
        // A creation tool armed, or a move in flight, hands `Tab` to the block ...
        assert!(keeps_tab(true, false, false));
        assert!(keeps_tab(false, true, false));
        assert!(keeps_tab(true, true, false));
        // ... while a dialog or the console prompt keeps its own focus navigation,
        assert!(!keeps_tab(true, true, true));
        assert!(!keeps_tab(false, true, true));
        // ... and no block in hand means `Tab` is egui's.
        assert!(!keeps_tab(false, false, false));
    }

    /// A key-press event for the egui input of a test.
    fn key_event(key: bevy_egui::egui::Key) -> bevy_egui::egui::Event {
        bevy_egui::egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: bevy_egui::egui::Modifiers::NONE,
        }
    }

    /// The egui events of `entity`, as the pass will read them.
    fn events_of(app: &App, entity: Entity) -> Vec<bevy_egui::egui::Event> {
        app.world()
            .entity(entity)
            .get::<EguiInput>()
            .expect("the context input")
            .0
            .events
            .clone()
    }

    #[test]
    fn the_tab_filter_takes_tab_out_of_the_egui_input_while_a_block_is_in_hand() {
        let mut app = App::new();
        app.init_resource::<NodeTool>()
            .init_resource::<BeamTool>()
            .init_resource::<MoveTool>()
            .init_resource::<EguiWantsInput>()
            .init_resource::<UiSettingsDialog>()
            .init_resource::<UnitsDialog>()
            .init_resource::<HelpDialog>()
            .init_resource::<BeamOrientationDialog>()
            .init_resource::<ShortcutsDialog>()
            .init_resource::<UnsavedDialog>()
            .init_resource::<SelectionMenu>()
            .init_resource::<SnapPopup>()
            .init_resource::<GroupPicker>()
            .init_resource::<GroupTablePanel>()
            .init_resource::<SectionTablePanel>()
            .init_resource::<MaterialTablePanel>()
            .init_resource::<SectionDialog>()
            .init_resource::<SectionNameDialog>()
            .init_resource::<SectionUserDialog>()
            .init_resource::<SectionUnsavedDialog>()
            .init_resource::<SectionView>()
            .init_resource::<MaterialLibraryDialog>()
            .init_resource::<MaterialUnsavedDialog>()
            .init_resource::<MaterialView>()
            .init_resource::<SidebarPanel>()
            .add_systems(Update, keep_tab_for_the_blocks);
        let entity = app
            .world_mut()
            .spawn(EguiInput(bevy_egui::egui::RawInput {
                events: vec![
                    key_event(bevy_egui::egui::Key::Tab),
                    key_event(bevy_egui::egui::Key::Space),
                ],
                ..Default::default()
            }))
            .id();

        // Nothing in hand: `Tab` stays egui's, so its own focus navigation keeps working.
        app.update();
        assert_eq!(events_of(&app, entity).len(), 2);
        assert!(events_of(&app, entity).iter().any(is_tab));

        // A tool in hand: the block's `Tab` is kept back and every other key is left alone.
        *app.world_mut().resource_mut::<NodeTool>() = NodeTool {
            armed: true,
            ..NodeTool::default()
        };
        app.update();
        let events = events_of(&app, entity);
        assert!(!events.iter().any(is_tab), "{events:?}");
        assert!(
            events.iter().any(|event| matches!(
                event,
                bevy_egui::egui::Event::Key {
                    key: bevy_egui::egui::Key::Space,
                    ..
                }
            )),
            "{events:?}"
        );
    }
}
