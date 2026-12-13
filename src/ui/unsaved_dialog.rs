//! The "Unsaved changes" dialog: what to do with work that is not on disk.
//!
//! `file new` and a `file open` that would replace a document with unsaved work do not run:
//! the dispatcher holds the request back (`ProjectState::pending`) and opens this modal. Its
//! three answers are commands, like every other control:
//!
//! - **Save** (`file unsaved save`) writes the document first - asking for a file name when the
//!   session has never been saved - and then performs the open/new that was waiting;
//! - **Discard** (`file unsaved discard`) performs it without saving;
//! - **Cancel** (`file unsaved cancel`) leaves the project exactly as it was.
//!
//! `Esc` and a click on the backdrop are the Cancel answer. The open flag is widget-owned
//! state: the dispatcher opens it with the request it holds back and closes it when the
//! answer runs, so the dialog can never disagree with `ProjectState`.

use bevy::prelude::*;
use bevy::window::RequestRedraw;
use bevy_egui::{EguiContexts, egui};

use crate::app::settings::GuiColors;
use crate::command::CommandRequest;
use crate::i18n::Language;

use super::chrome;
use super::modal_drag;

/// Width of the dialog contents, in egui points.
const DIALOG_WIDTH: f32 = 320.0;

/// Id of the modal, used by egui to key the dialog area.
const MODAL_ID: &str = "rfea_unsaved_modal";

/// The line the Save button queues.
const SAVE_COMMAND: &str = "file unsaved save";

/// The line the Discard button queues.
const DISCARD_COMMAND: &str = "file unsaved discard";

/// The line the Cancel button (and `Esc`) queues.
const CANCEL_COMMAND: &str = "file unsaved cancel";

/// Open state of the "Unsaved changes" dialog.
#[derive(Resource, Debug, Default)]
pub(crate) struct UnsavedDialog {
    /// Whether the dialog is currently shown.
    open: bool,
}

impl UnsavedDialog {
    /// Shows the dialog on the next layout pass.
    pub(crate) fn open(&mut self) {
        self.open = true;
    }

    /// Hides the dialog.
    pub(crate) fn close(&mut self) {
        self.open = false;
    }

    /// Whether the dialog is currently shown.
    pub(crate) fn is_open(&self) -> bool {
        self.open
    }
}

/// Draws the "Unsaved changes" dialog while it is open.
pub(crate) fn unsaved_dialog(
    mut contexts: EguiContexts,
    mut dialog: ResMut<UnsavedDialog>,
    language: Res<Language>,
    colors: Res<GuiColors>,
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

    // The answer is collected instead of acted on inside the closure, so the resource is only
    // mutated once the egui pass is over.
    let mut answer: Option<&'static str> = None;

    let modal = egui::Modal::new(MODAL_ID.into())
        .frame(modal_drag::modal_frame(ctx, *colors))
        .show(ctx, |ui| {
            ui.set_width(DIALOG_WIDTH);
            ui.visuals_mut().override_text_color =
                Some(chrome::foregrounds(colors.background_frame).strong);
            ui.heading(t.unsaved_title);
            ui.separator();

            chrome::body(ui, *colors, |ui| {
                // The warning the user asked for, word for word (a translation keeps it in
                // the interface language; the commands behind the buttons stay English).
                ui.label(t.unsaved_message);
                ui.separator();
                ui.horizontal(|ui| {
                    if ui.button(t.file_save).clicked() {
                        answer = Some(SAVE_COMMAND);
                    }
                    if ui.button(t.unsaved_discard).clicked() {
                        answer = Some(DISCARD_COMMAND);
                    }
                    if ui.button(t.button_cancel).clicked() {
                        answer = Some(CANCEL_COMMAND);
                    }
                });
            });
        });

    // `Esc` and a click on the backdrop are the Cancel answer: the project stays as it was.
    if modal.should_close() {
        answer = Some(CANCEL_COMMAND);
    }

    if let Some(line) = answer {
        dialog.close();
        requests.write(CommandRequest::new(line));
        redraw.write(RequestRedraw);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_dialog_opens_and_closes() {
        let mut dialog = UnsavedDialog::default();
        assert!(!dialog.is_open());

        dialog.open();
        assert!(dialog.is_open());

        dialog.close();
        assert!(!dialog.is_open());
    }

    #[test]
    fn the_three_answers_are_the_commands_the_console_understands() {
        assert_eq!(SAVE_COMMAND, "file unsaved save");
        assert_eq!(DISCARD_COMMAND, "file unsaved discard");
        assert_eq!(CANCEL_COMMAND, "file unsaved cancel");
    }

    #[test]
    fn the_dialog_asks_the_question_verbatim() {
        let english = Language::English.translations();
        let french = Language::French.translations();

        // The warning is the text the user asked for, word for word ...
        assert_eq!(
            english.unsaved_message,
            "You have unsaved changes. What would you like to do before leaving?"
        );
        // ... and the interface language translates it.
        assert_ne!(french.unsaved_message, english.unsaved_message);
        assert!(
            french
                .unsaved_message
                .contains("modifications non enregistrées")
        );
    }
}
