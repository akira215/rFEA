//! `Help ▸ Keyboard Shortcuts…`: a modal that binds a key to an action.
//!
//! The dialog edits a **draft** of the binding table and queues one command per
//! changed row on `OK` (`shortcut set …`, or `shortcut reset …` when the row goes
//! back to its default), so the bus stays the only writer and the console records
//! exactly what changed. `Cancel`, `Esc` and the backdrop discard the draft.
//!
//! The rows carry no prose: an action is named by its translated label, and its
//! commands are shown as the values they are. Which key an action has is edited by
//! clicking its `Keys` cell and pressing the new chord - the press is written into
//! the draft, never into the binding table.

use bevy::prelude::*;
use bevy::window::RequestRedraw;
use bevy_egui::{EguiContexts, egui};

use crate::app::settings::GuiColors;
use crate::command::CommandRequest;
use crate::i18n::Language;
use crate::shortcut::{ShortcutAction, ShortcutBindings, ShortcutChord};

use super::chrome;
use super::modal_drag;

/// Width of the dialog contents, in egui points.
const DIALOG_WIDTH: f32 = 600.0;

/// Id of the modal, used by egui to key the dialog area.
const MODAL_ID: &str = "rfea_shortcuts_modal";

/// Id of the table, so egui keeps its column widths across passes.
const GRID_ID: &str = "rfea_shortcuts_grid";

/// One line of the table: the action and what the draft says about it.
///
/// The texts are prepared when the dialog opens or the draft changes, never in the
/// per-frame layout, so drawing the table allocates nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
struct ShortcutRow {
    /// The action this line binds.
    action: ShortcutAction,
    /// The chord the draft holds, as the files spell it.
    keys: String,
    /// The chord the action starts on.
    default: String,
    /// The command line(s) the action queues.
    commands: String,
}

/// Open state, the pending edit and the key capture of the Keyboard Shortcuts
/// dialog.
#[derive(Resource, Debug)]
pub(crate) struct ShortcutsDialog {
    /// Whether the dialog is currently shown.
    open: bool,
    /// Where the dialog sits, as a displacement from the centre of the view.
    ///
    /// Widget-owned transient state: the title-bar drag writes it and [`Self::open`]
    /// puts it back to `ZERO`, so the dialog always opens centred. Never persisted.
    offset: egui::Vec2,
    /// Where the pointer grabbed the title bar; `None` unless a drag is running.
    grab: Option<egui::Vec2>,
    /// The bindings being edited; sent to the bus as commands on `OK`.
    draft: ShortcutBindings,
    /// The action whose next key press is captured, if the dialog is listening.
    listening: Option<ShortcutAction>,
    /// The table as drawn, rebuilt only when the draft changes.
    rows: Vec<ShortcutRow>,
}

impl Default for ShortcutsDialog {
    /// Closed, holding the defaults.
    fn default() -> Self {
        Self {
            open: false,
            offset: egui::Vec2::ZERO,
            grab: None,
            draft: ShortcutBindings::defaults(),
            listening: None,
            rows: Vec::new(),
        }
    }
}

impl ShortcutsDialog {
    /// Opens the dialog on a copy of the bindings currently applied.
    pub(crate) fn open(&mut self, bindings: ShortcutBindings) {
        self.open = true;
        self.offset = egui::Vec2::ZERO;
        self.grab = None;
        self.draft = bindings;
        self.listening = None;
        self.refresh_rows();
    }

    /// Whether the dialog is currently shown.
    pub(crate) fn is_open(&self) -> bool {
        self.open
    }

    /// Puts the draft back to the defaults of this build.
    fn reset_draft(&mut self) {
        self.draft = ShortcutBindings::defaults();
        self.listening = None;
        self.refresh_rows();
    }

    /// Captures `chord` for the action the dialog is listening for.
    ///
    /// A chord another action already holds is ignored - the dialog keeps listening,
    /// so the user can press another key instead of accepting a conflict.
    fn capture(&mut self, chord: ShortcutChord) {
        let Some(action) = self.listening else {
            return;
        };
        if let Ok(next) = self.draft.with(action, chord) {
            self.draft = next;
            self.listening = None;
            self.refresh_rows();
        }
    }

    /// Stops listening without changing the draft - what `Esc` does while a key is
    /// being captured.
    fn cancel_capture(&mut self) {
        self.listening = None;
    }

    /// Rebuilds the table for the current draft.
    fn refresh_rows(&mut self) {
        self.rows = self
            .draft
            .entries()
            .map(|(action, chord)| ShortcutRow {
                action,
                keys: chord.to_text(),
                default: action.default_chord().to_text(),
                commands: action.commands().join("; "),
            })
            .collect();
    }

    /// The offset that places the dialog in this frame.
    fn placement(&self, pointer: Option<egui::Pos2>, view_centre: egui::Pos2) -> egui::Vec2 {
        modal_drag::placement(self.offset, self.grab, pointer, view_centre)
    }

    /// Records where the frame put the dialog and re-anchors a running drag on it.
    fn follow(&mut self, centre: egui::Pos2, view_centre: egui::Pos2, pointer: Option<egui::Pos2>) {
        modal_drag::follow(
            &mut self.offset,
            &mut self.grab,
            centre,
            view_centre,
            pointer,
        );
    }
}

/// The commands `OK` queues to turn `applied` into `draft`.
///
/// One line per action that really changed, in the order the table lists them: the
/// action's default comes back as `shortcut reset <action>`, any other chord as
/// `shortcut set <action> <chord>`. An action whose row did not change sends
/// nothing, and an untouched dialog sends nothing at all.
pub(crate) fn changed_commands(applied: ShortcutBindings, draft: ShortcutBindings) -> Vec<String> {
    let mut lines = Vec::new();
    for action in ShortcutAction::ALL {
        let chord = draft.chord(action);
        if chord == applied.chord(action) {
            continue;
        }
        if chord == action.default_chord() {
            lines.push(format!("shortcut reset {}", action.id()));
        } else {
            lines.push(format!("shortcut set {} {}", action.id(), chord.to_text()));
        }
    }
    lines
}

/// Draws the Keyboard Shortcuts dialog while it is open.
///
/// The key capture is read *before* the table is laid out, so the chord the user
/// pressed is already in the row it was pressed for on the frame it arrives. Only a
/// draft is edited here: the bindings themselves change when `OK` queues its lines.
#[allow(clippy::too_many_arguments)]
pub(crate) fn shortcuts_dialog(
    mut contexts: EguiContexts,
    mut dialog: ResMut<ShortcutsDialog>,
    bindings: Res<ShortcutBindings>,
    language: Res<Language>,
    colors: Res<GuiColors>,
    keys: Res<ButtonInput<KeyCode>>,
    mut requests: MessageWriter<CommandRequest>,
    mut redraw: MessageWriter<RequestRedraw>,
) {
    if !dialog.open {
        return;
    }
    let Ok(ctx) = contexts.ctx_mut() else {
        return;
    };
    let t = language.translations();

    // `Esc` while a key is being captured only stops the capture; it must not close
    // the dialog on its way out.
    let mut ate_escape = false;
    if dialog.listening.is_some()
        && let Some(chord) = ShortcutChord::pressed(&keys)
    {
        if chord.key == KeyCode::Escape {
            dialog.cancel_capture();
            ate_escape = true;
        } else {
            dialog.capture(chord);
        }
        redraw.write(RequestRedraw);
    }

    // Button presses are collected instead of acted on inside the closure, so the
    // resource is only mutated once the egui pass is over.
    let mut accept = false;
    let mut cancel = false;
    let mut reset = false;
    let mut listen = None;

    // The title bar is the move handle; a running drag is read before the layout,
    // so the dialog follows the pointer in the same frame.
    let handle_id = modal_drag::drag_handle_id(egui::Id::new(MODAL_ID));
    let dragging = ctx.is_being_dragged(handle_id);
    let gesture_changed = dragging != dialog.grab.is_some();
    if !dragging {
        dialog.grab = None;
    }
    let pointer = ctx.input(|input| input.pointer.latest_pos());
    let view_centre = ctx.content_rect().center();
    let placement = dialog.placement(pointer, view_centre);
    let before = dialog.offset;

    let modal = egui::Modal::new(MODAL_ID.into())
        .area(modal_drag::modal_area(egui::Id::new(MODAL_ID), placement))
        .frame(modal_drag::modal_frame(ctx, *colors))
        .show(ctx, |ui| {
            ui.set_width(DIALOG_WIDTH);
            ui.visuals_mut().override_text_color =
                Some(chrome::foregrounds(colors.background_frame).strong);
            modal_drag::drag_title(ui, handle_id, t.shortcuts_title);
            ui.separator();

            chrome::body(ui, *colors, |ui| {
                egui::Grid::new(GRID_ID)
                    .num_columns(4)
                    .spacing([12.0, 4.0])
                    .striped(true)
                    .show(ui, |ui| {
                        ui.label(t.shortcuts_column_action);
                        ui.label(t.shortcuts_column_keys);
                        ui.label(t.shortcuts_column_default);
                        ui.label(t.shortcuts_column_commands);
                        ui.end_row();

                        for row in &dialog.rows {
                            ui.label(t.shortcut_action(row.action));
                            // The keys cell is the control: a click arms the capture.
                            let text = if dialog.listening == Some(row.action) {
                                t.shortcuts_press_key
                            } else {
                                row.keys.as_str()
                            };
                            if ui.button(text).clicked() {
                                listen = Some(row.action);
                            }
                            ui.monospace(row.default.as_str());
                            ui.monospace(row.commands.as_str());
                            ui.end_row();
                        }
                    });

                ui.separator();
                ui.horizontal(|ui| {
                    reset = ui.button(t.shortcuts_reset_defaults).clicked();
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        accept = ui.button(t.button_ok).clicked();
                        cancel = ui.button(t.button_cancel).clicked();
                    });
                });
            });
        });

    if dragging {
        dialog.follow(modal.response.rect.center(), view_centre, pointer);
    }
    // Only a move - or the start/end of the gesture - needs a repaint.
    if gesture_changed || dialog.offset != before {
        redraw.write(RequestRedraw);
    }

    // `Esc` and a click on the backdrop close the modal without applying - unless the
    // key was the one that ended a capture.
    if modal.should_close() && !ate_escape {
        cancel = true;
    }

    if let Some(action) = listen {
        dialog.listening = Some(action);
        redraw.write(RequestRedraw);
    }
    if reset {
        dialog.reset_draft();
        redraw.write(RequestRedraw);
    }

    if accept {
        // One line per changed row: the console holds exactly what the dialog did.
        for command in changed_commands(*bindings, dialog.draft) {
            requests.write(CommandRequest::new(command));
        }
        dialog.open = false;
        redraw.write(RequestRedraw);
    } else if cancel {
        dialog.open = false;
        redraw.write(RequestRedraw);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A chord used by the tests that is not a default.
    fn f9() -> ShortcutChord {
        ShortcutChord::parse("Ctrl+F9").expect("a named chord")
    }

    /// The row the dialog shows for `action`.
    ///
    /// The rows follow [`ShortcutAction::ALL`], so a test names the action it means instead of
    /// relying on where it sits in the table.
    fn row_of(dialog: &ShortcutsDialog, action: ShortcutAction) -> &ShortcutRow {
        dialog
            .rows
            .iter()
            .find(|row| row.action == action)
            .expect("every action has a row")
    }

    #[test]
    fn open_copies_the_applied_bindings_and_centres_the_dialog() {
        let mut dialog = ShortcutsDialog::default();
        assert!(!dialog.is_open());

        let applied = ShortcutBindings::defaults()
            .with(ShortcutAction::ToggleOrtho, f9())
            .expect("the chord is free");
        dialog.open(applied);

        assert!(dialog.is_open());
        // It edits a copy: the draft starts from what is applied ...
        assert_eq!(dialog.draft, applied);
        // ... nothing is being captured, and the dialog is centred and not held.
        assert_eq!(dialog.listening, None);
        assert_eq!(dialog.offset, egui::Vec2::ZERO);
        assert_eq!(dialog.grab, None);
    }

    #[test]
    fn the_table_names_every_action_with_its_chord_its_default_and_its_commands() {
        let mut dialog = ShortcutsDialog::default();
        dialog.open(ShortcutBindings::defaults());

        assert_eq!(dialog.rows.len(), ShortcutAction::COUNT);
        let row = row_of(&dialog, ShortcutAction::ToggleOrtho);
        assert_eq!(row.action, ShortcutAction::ToggleOrtho);
        assert_eq!(row.keys, "F8");
        assert_eq!(row.default, "F8");
        assert_eq!(row.commands, "snap ortho toggle");

        // A rebound draft shows the new chord while the default column keeps the old.
        dialog.draft = dialog
            .draft
            .with(ShortcutAction::ToggleOrtho, f9())
            .unwrap();
        dialog.refresh_rows();
        assert_eq!(row_of(&dialog, ShortcutAction::ToggleOrtho).keys, "Ctrl+F9");
        assert_eq!(row_of(&dialog, ShortcutAction::ToggleOrtho).default, "F8");
        // The two history actions come first, on the keys the Edit menu names.
        assert_eq!(dialog.rows[0].action, ShortcutAction::Undo);
        assert_eq!(row_of(&dialog, ShortcutAction::Undo).keys, "Ctrl+Z");
        assert_eq!(row_of(&dialog, ShortcutAction::Redo).keys, "Ctrl+Y");
    }

    #[test]
    fn capturing_a_key_edits_only_the_draft() {
        let mut dialog = ShortcutsDialog::default();
        let applied = ShortcutBindings::defaults();
        dialog.open(applied);

        dialog.listening = Some(ShortcutAction::ToggleOrtho);
        dialog.capture(f9());

        assert_eq!(dialog.draft.chord(ShortcutAction::ToggleOrtho), f9());
        assert_eq!(dialog.listening, None, "the capture is over");
        assert_eq!(row_of(&dialog, ShortcutAction::ToggleOrtho).keys, "Ctrl+F9");
    }

    #[test]
    fn escaping_a_capture_leaves_the_draft_alone() {
        let mut dialog = ShortcutsDialog::default();
        dialog.open(ShortcutBindings::defaults());

        dialog.listening = Some(ShortcutAction::ToggleOrtho);
        dialog.cancel_capture();

        assert_eq!(dialog.listening, None);
        assert_eq!(dialog.draft, ShortcutBindings::defaults());
    }

    #[test]
    fn reset_puts_the_draft_back_on_the_defaults_of_the_build() {
        let mut dialog = ShortcutsDialog::default();
        dialog.open(
            ShortcutBindings::defaults()
                .with(ShortcutAction::ToggleOrtho, f9())
                .expect("the chord is free"),
        );

        dialog.reset_draft();

        assert_eq!(dialog.draft, ShortcutBindings::defaults());
        assert_eq!(
            row_of(&dialog, ShortcutAction::ToggleOrtho).keys,
            ShortcutAction::ToggleOrtho.default_chord().to_text()
        );
        assert_eq!(dialog.listening, None);
    }

    #[test]
    fn an_untouched_dialog_sends_nothing() {
        assert_eq!(
            changed_commands(ShortcutBindings::defaults(), ShortcutBindings::defaults()),
            Vec::<String>::new()
        );
    }

    #[test]
    fn a_rebound_row_sends_one_set_line_per_changed_action() {
        let applied = ShortcutBindings::defaults();
        let draft = applied.with(ShortcutAction::ToggleOrtho, f9()).unwrap();

        assert_eq!(
            changed_commands(applied, draft),
            ["shortcut set toggle-ortho Ctrl+F9"]
        );
    }

    #[test]
    fn going_back_to_the_default_asks_for_a_reset_instead_of_setting_it() {
        let applied = ShortcutBindings::defaults()
            .with(ShortcutAction::ToggleOrtho, f9())
            .expect("the chord is free");

        assert_eq!(
            changed_commands(applied, ShortcutBindings::defaults()),
            ["shortcut reset toggle-ortho"]
        );
    }
}
