//! The "Unsaved material" dialog: what to do before the `Materials` tab leaves a material the
//! project does not have.
//!
//! Editing a characteristic of the material in the tab makes the draft differ from the record it
//! was taken from. The commands that would leave it - another tab of the tool sidedock, another
//! material (`material edit`, `material load`, `material custom`) - do not run while it is
//! unsaved: the dispatcher holds them back and opens this modal instead. Its three answers are
//! commands, the twin of the project's own "Unsaved changes" dialog (`file unsaved …`) and of
//! the section editor's (`section unsaved …`):
//!
//! - **Save** (`material unsaved save`) stores the draft in the project and performs the held
//!   action;
//! - **Discard** (`material unsaved discard`) drops the draft and performs the held action;
//! - **Cancel** (`material unsaved cancel`) leaves the material exactly as it was.
//!
//! `Esc` and a click on the backdrop are the Cancel answer. The open flag is widget-owned state:
//! the dispatcher opens it, the answer closes it, so the dialog never disagrees with the view.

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
const MODAL_ID: &str = "rfea_material_unsaved_modal";

/// The line the Save button queues.
const SAVE_COMMAND: &str = "material unsaved save";

/// The line the Discard button queues.
const DISCARD_COMMAND: &str = "material unsaved discard";

/// The line the Cancel button (and `Esc`) queues.
const CANCEL_COMMAND: &str = "material unsaved cancel";

/// Open state of the "Unsaved material" dialog.
#[derive(Resource, Debug, Default)]
pub(crate) struct MaterialUnsavedDialog {
    /// Whether the dialog is currently shown.
    open: bool,
}

impl MaterialUnsavedDialog {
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

/// Draws the "Unsaved material" dialog while it is open.
pub(crate) fn material_unsaved_dialog(
    mut contexts: EguiContexts,
    mut dialog: ResMut<MaterialUnsavedDialog>,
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
            ui.heading(t.material_unsaved_title);
            ui.separator();

            chrome::body(ui, *colors, |ui| {
                ui.label(t.material_unsaved_message);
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

    // `Esc` and a click on the backdrop are the Cancel answer: the material stays as it was.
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
        let mut dialog = MaterialUnsavedDialog::default();
        assert!(!dialog.is_open());
        dialog.open();
        assert!(dialog.is_open());
        dialog.close();
        assert!(!dialog.is_open());
    }

    #[test]
    fn the_answers_are_the_material_unsaved_lines() {
        assert_eq!(SAVE_COMMAND, "material unsaved save");
        assert_eq!(DISCARD_COMMAND, "material unsaved discard");
        assert_eq!(CANCEL_COMMAND, "material unsaved cancel");
    }
}
