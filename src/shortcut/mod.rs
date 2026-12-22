//! Keyboard shortcuts: a key press that runs the command line(s) of an action.
//!
//! **The mapping is typed, not textual.** [`ShortcutAction`] is an enum in code:
//! every variant owns its English id, the commands it queues as `&'static str`
//! constants and the chord it starts on. The two files only say *which key* each
//! action has -
//!
//! - `res/shortcuts/default.toml`, shipped with the application and **read-only**;
//!   [`ShortcutAction`] owns the same defaults, and the test in [`file`] keeps the
//!   two equal so the file cannot drift;
//! - `<user settings folder>/shortcuts.toml`, the file the application owns and
//!   rewrites through the command bus ([`file::ShortcutStore`]).
//!
//! Neither file is read on the path a keystroke takes: the user file is read once
//! at startup and turned into a [`ShortcutBindings`] table, and a key press is
//! resolved by comparing typed chords against it - no command text is parsed, no
//! text map is searched and nothing is allocated. A shortcut is an ordinary command
//! too: it queues a [`CommandRequest`], so `F8` and typing `snap ortho toggle` are
//! one action and the console records both.

use bevy::prelude::*;
use bevy_egui::input::EguiWantsInput;

use crate::command::{CommandLog, CommandRequest, dispatch_commands};
use crate::ui::Modals;
use crate::ui::section_view::SectionView;

pub(crate) mod action;
pub(crate) mod chord;
pub(crate) mod file;

pub(crate) use action::{ShortcutAction, ShortcutBindings};
pub(crate) use chord::ShortcutChord;
pub(crate) use file::ShortcutStore;

/// Composes the keyboard-shortcut system.
///
/// Composed after [`crate::command::CommandPlugin`] and [`crate::ui::UiPlugin`]: the
/// dispatcher it orders itself against, the log it reports into and the dialogs
/// whose presence suspends the shortcuts are all theirs.
pub struct ShortcutPlugin;

impl Plugin for ShortcutPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, report_shortcut_files)
            // Before the dispatcher, so a shortcut takes effect in the frame it was
            // pressed instead of the next one.
            .add_systems(Update, apply_shortcuts.before(dispatch_commands));
    }
}

/// Prints what reading the shortcut files found, once, at startup.
fn report_shortcut_files(store: Res<ShortcutStore>, mut log: ResMut<CommandLog>) {
    for line in store.status() {
        log.push(line.clone());
    }
}

/// Queues the commands of the action the pressed key is bound to.
///
/// The whole per-keystroke path: the chord the keyboard is standing on is looked up
/// in the typed bindings, and the commands of the action it names are queued. A key
/// that is bound to nothing does nothing, and so does any key while the UI owns the
/// keyboard - an open dialog, a context menu, the snap popup or a text field, where
/// the key belongs to the widget the user is in.
fn apply_shortcuts(
    keys: Res<ButtonInput<KeyCode>>,
    egui_wants: Res<EguiWantsInput>,
    modals: Modals,
    section: Res<SectionView>,
    bindings: Res<ShortcutBindings>,
    mut requests: MessageWriter<CommandRequest>,
) {
    // The section canvas' right-click menu owns the keyboard while it is up.
    if section.menu_open() || modals.ui_owns_keyboard(&egui_wants) {
        return;
    }
    let Some(chord) = ShortcutChord::pressed(&keys) else {
        return;
    };
    let Some(action) = bindings.action_for(chord) else {
        return;
    };
    for line in action.commands() {
        requests.write(CommandRequest::new(*line));
    }
}

#[cfg(test)]
mod tests {
    use bevy::ecs::message::Messages;

    use super::*;
    use crate::ui::beam_orientation_dialog::BeamOrientationDialog;
    use crate::ui::group_table::GroupTablePanel;
    use crate::ui::help::HelpDialog;
    use crate::ui::section_dialog::SectionDialog;
    use crate::ui::section_name_dialog::SectionNameDialog;
    use crate::ui::section_table::SectionTablePanel;
    use crate::ui::section_unsaved_dialog::SectionUnsavedDialog;
    use crate::ui::section_user_dialog::SectionUserDialog;
    use crate::ui::section_view::SectionView;
    use crate::ui::selection_menu::SelectionMenu;
    use crate::ui::shortcuts_dialog::ShortcutsDialog;
    use crate::ui::sidebar::SidebarPanel;
    use crate::ui::status_bar::{GroupPicker, SnapPopup};
    use crate::ui::ui_settings::UiSettingsDialog;
    use crate::ui::units_dialog::UnitsDialog;
    use crate::ui::unsaved_dialog::UnsavedDialog;

    /// An app with the shortcut system and everything it reads.
    fn shortcut_app(bindings: ShortcutBindings) -> App {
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
            .init_resource::<SectionDialog>()
            .init_resource::<SectionNameDialog>()
            .init_resource::<SectionUserDialog>()
            .init_resource::<SectionUnsavedDialog>()
            .init_resource::<SectionView>()
            .init_resource::<crate::ui::material_library_dialog::MaterialLibraryDialog>()
            .init_resource::<crate::ui::material_unsaved_dialog::MaterialUnsavedDialog>()
            .init_resource::<SidebarPanel>()
            .insert_resource(bindings)
            .add_message::<CommandRequest>()
            .add_systems(Update, apply_shortcuts);
        app.update();
        app
    }

    /// The lines `app` queued since the last call.
    fn queued(app: &mut App) -> Vec<String> {
        app.world_mut()
            .resource_mut::<Messages<CommandRequest>>()
            .drain()
            .map(|request| request.line)
            .collect()
    }

    /// Holds `modifiers`, presses `key` and runs one frame.
    ///
    /// A bare `App` has no input system clearing the buttons between frames, so the
    /// pressed *and* just-pressed sets are reset here: a press is what this frame saw,
    /// nothing more.
    fn press_with(app: &mut App, modifiers: &[KeyCode], key: KeyCode) {
        let mut input = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        input.reset_all();
        for modifier in modifiers {
            input.press(*modifier);
        }
        input.press(key);
        app.update();
    }

    /// Presses `key` with no modifier held and runs one frame.
    fn press(app: &mut App, key: KeyCode) {
        press_with(app, &[], key);
    }

    /// Presses `chord` - its modifiers, then its key - and runs one frame.
    fn press_chord(app: &mut App, chord: ShortcutChord) {
        let mut keys = Vec::with_capacity(4);
        if chord.ctrl {
            keys.push(KeyCode::ControlLeft);
        }
        if chord.shift {
            keys.push(KeyCode::ShiftLeft);
        }
        if chord.alt {
            keys.push(KeyCode::AltLeft);
        }
        keys.push(chord.key);
        let (key, modifiers) = keys.split_last().expect("a chord always has its key");
        press_with(app, modifiers, *key);
    }

    #[test]
    fn the_default_f8_queues_the_ortho_toggle() {
        let mut app = shortcut_app(ShortcutBindings::defaults());
        assert!(queued(&mut app).is_empty(), "nothing is queued while idle");

        press(&mut app, KeyCode::F8);
        assert_eq!(queued(&mut app), ["snap ortho toggle"]);
        // The shortcut is not a hidden path: it queues the line the user can type.
        assert_eq!(
            ShortcutAction::ToggleOrtho.commands(),
            ["snap ortho toggle"]
        );
    }

    #[test]
    fn every_shipped_shortcut_queues_the_commands_of_its_action() {
        for action in ShortcutAction::ALL {
            let mut app = shortcut_app(ShortcutBindings::defaults());
            press_chord(&mut app, action.default_chord());

            let expected: Vec<String> = action
                .commands()
                .iter()
                .map(|line| (*line).to_owned())
                .collect();
            assert_eq!(expected, queued(&mut app), "{}", action.id());
        }
    }

    #[test]
    fn a_rebound_key_runs_the_action_and_the_old_key_runs_nothing() {
        let rebound = ShortcutBindings::defaults()
            .with(
                ShortcutAction::ToggleOrtho,
                ShortcutChord::parse("Ctrl+F2").unwrap(),
            )
            .expect("the chord is free");
        let mut app = shortcut_app(rebound);

        press(&mut app, KeyCode::F8);
        assert!(queued(&mut app).is_empty(), "F8 was rebound away");

        // The chord needs its modifier: the plain key is another chord.
        press(&mut app, KeyCode::F2);
        assert!(queued(&mut app).is_empty());

        press_with(&mut app, &[KeyCode::ControlLeft], KeyCode::F2);
        assert_eq!(queued(&mut app), ["snap ortho toggle"]);
    }

    #[test]
    fn a_shortcut_is_inert_while_a_dialog_owns_the_keyboard() {
        let mut app = shortcut_app(ShortcutBindings::defaults());
        app.world_mut().resource_mut::<HelpDialog>().open();

        press(&mut app, KeyCode::F8);
        assert!(queued(&mut app).is_empty());
    }

    #[test]
    fn a_shortcut_is_inert_while_a_method_menu_of_the_tool_bar_is_open() {
        let mut app = shortcut_app(ShortcutBindings::defaults());
        app.world_mut()
            .resource_mut::<SidebarPanel>()
            .open_method_menu();

        press(&mut app, KeyCode::F8);
        assert!(queued(&mut app).is_empty());
    }

    #[test]
    fn a_key_bound_to_nothing_queues_nothing() {
        let mut app = shortcut_app(ShortcutBindings::defaults());
        press(&mut app, KeyCode::F12);
        assert!(queued(&mut app).is_empty());
    }
}
