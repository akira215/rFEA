//! `Help ▸ Command Reference`: a modal that shows the command reference.
//!
//! The dialog is a viewer, not an editor: it draws [`COMMAND_REFERENCE`], the
//! very `docs/commands.md` file that ships inside the binary and that the
//! registry's doc-sync test compares with the registered verbs. Typing `help`
//! therefore cannot show a list that differs from the commands the application
//! actually understands.
//!
//! The reference is a read-only modal, so it owns no application state: it only
//! tracks whether it is open and asks for a redraw when it closes.

use bevy::prelude::*;
use bevy::window::RequestRedraw;
use bevy_egui::{EguiContexts, egui};

use crate::app::settings::{FontSettings, GuiColors};
use crate::command::COMMAND_REFERENCE;
use crate::i18n::Language;

use super::chrome;
use super::modal_drag;

/// Preferred width of the dialog contents, in egui points.
const DIALOG_WIDTH: f32 = 720.0;

/// Preferred height of the scrollable reference area, in egui points.
const CONTENT_HEIGHT: f32 = 460.0;

/// Share of the window the dialog may occupy at most.
///
/// A small window shrinks the dialog instead of pushing the frame off screen.
const MAX_WIDTH_FRACTION: f32 = 0.9;

/// Share of the window height the reference area may occupy at most.
const MAX_HEIGHT_FRACTION: f32 = 0.7;

/// Font size of the reference text, in egui points.
const FONT_SIZE: f32 = 12.0;

/// Id of the modal, used by egui to key the dialog area.
const MODAL_ID: &str = "rfea_help_modal";

/// Id of the reference scroll area, so its offset survives a redraw.
const SCROLL_ID: &str = "rfea_help_scroll";

/// Open state of the command reference dialog.
#[derive(Resource, Debug, Default)]
pub(crate) struct HelpDialog {
    /// Whether the dialog is currently shown.
    open: bool,
}

impl HelpDialog {
    /// Shows the dialog on the next layout pass.
    pub(crate) fn open(&mut self) {
        self.open = true;
    }

    /// Hides the dialog.
    fn close(&mut self) {
        self.open = false;
    }

    /// Whether the dialog is currently shown.
    pub(crate) fn is_open(&self) -> bool {
        self.open
    }
}

/// Draws the command reference dialog while it is open.
pub(crate) fn help_dialog(
    mut contexts: EguiContexts,
    fonts: Res<FontSettings>,
    language: Res<Language>,
    colors: Res<GuiColors>,
    mut dialog: ResMut<HelpDialog>,
    mut redraw: MessageWriter<RequestRedraw>,
) {
    if !dialog.is_open() {
        return;
    }
    let Ok(ctx) = contexts.ctx_mut() else {
        return;
    };
    // The dialog chrome is translated; the embedded reference itself is command
    // documentation and stays English.
    let t = language.translations();

    let viewport = ctx.viewport_rect();
    let width = DIALOG_WIDTH.min(viewport.width() * MAX_WIDTH_FRACTION);
    let height = CONTENT_HEIGHT.min(viewport.height() * MAX_HEIGHT_FRACTION);
    // The reference is monospace and a little smaller than the body text, but it
    // is a dialog, so it follows the menu font size setting.
    let font_size = FONT_SIZE * fonts.menu_scale();

    // The button press is collected instead of acted on inside the closure, so
    // the resource is only mutated once the egui pass is over.
    let mut close = false;

    let modal = egui::Modal::new(MODAL_ID.into())
        .frame(modal_drag::modal_frame(ctx, *colors))
        .show(ctx, |ui| {
            ui.set_width(width);
            ui.visuals_mut().override_text_color =
                Some(chrome::foregrounds(colors.background_frame).strong);
            ui.heading(t.command_reference);
            ui.separator();

            // The reference is the body of the dialog: the raised surface.
            chrome::body(ui, *colors, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt(SCROLL_ID)
                    .auto_shrink([false, false])
                    .max_height(height)
                    .show(ui, |ui| {
                        // The document is Markdown, but a plain monospace view needs
                        // no renderer and keeps every table and code block readable.
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(COMMAND_REFERENCE)
                                    .font(egui::FontId::monospace(font_size)),
                            )
                            .wrap(),
                        );
                    });

                ui.separator();
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    close = ui.button(t.button_close).clicked();
                });
            });
        });

    // `Esc` and a click on the backdrop both close the modal.
    if modal.should_close() {
        close = true;
    }

    if close {
        dialog.close();
        redraw.write(RequestRedraw);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_dialog_opens_and_closes() {
        let mut dialog = HelpDialog::default();
        assert!(!dialog.is_open());

        dialog.open();
        assert!(dialog.is_open());

        dialog.close();
        assert!(!dialog.is_open());
    }

    #[test]
    fn the_reference_is_the_shipped_command_document() {
        assert!(COMMAND_REFERENCE.starts_with("# Command reference"));
        assert!(COMMAND_REFERENCE.contains("### `help`"));
        // Every documented command is a `###` heading - the shape the registry's
        // doc-sync test compares with `CommandRegistry`.
        let documented = COMMAND_REFERENCE
            .lines()
            .filter(|line| line.starts_with("### `"))
            .count();
        assert!(documented > 1, "the reference documents {documented} verbs");
    }
}
