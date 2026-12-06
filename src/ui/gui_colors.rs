//! `Settings ▸ GUI Colors…`: a modal dialog that edits [`GuiColors`].
//!
//! Edits are previewed live: the draft is copied into [`GuiColors`] on every
//! change, so the viewport background, the frame clear color and the console
//! follow the color pickers while the dialog is open. Cancel - or `Esc`, or a
//! click on the backdrop - puts back the colors that were applied when the dialog
//! opened.
//!
//! `OK` does not write the colors itself: it sends the accepted colors to the
//! command bus, so the console log contains the exact lines that reproduce them.

use bevy::prelude::*;
use bevy::window::RequestRedraw;
use bevy_egui::egui::widgets::color_picker::{Alpha, color_edit_button_srgba};
use bevy_egui::{EguiContexts, egui};

use crate::app::settings::{BackgroundMode, GradientDirection, GuiColors};
use crate::command::{CommandRequest, color_commands};

/// Width of the dialog contents in egui points.
const DIALOG_WIDTH: f32 = 360.0;

/// Id of the modal, used by egui to key the dialog area.
const MODAL_ID: &str = "rfea_gui_colors_modal";

/// Id of the gradient direction combo box.
const DIRECTION_COMBO_ID: &str = "rfea_gradient_direction";

/// Open state plus the pending edit of the GUI color dialog.
#[derive(Resource, Debug, Default)]
pub(crate) struct GuiColorsDialog {
    /// Whether the dialog is currently shown.
    open: bool,
    /// Colors being edited, previewed live into [`GuiColors`].
    draft: GuiColors,
    /// Colors as applied when the dialog opened, restored when it is cancelled.
    applied: GuiColors,
}

impl GuiColorsDialog {
    /// Opens the dialog on a copy of the currently applied `current` colors.
    pub(crate) fn open(&mut self, current: GuiColors) {
        self.open = true;
        self.draft = current;
        self.applied = current;
    }

    /// Closes the dialog and keeps the edited colors.
    fn accept(&mut self) {
        self.open = false;
    }

    /// Closes the dialog and puts the colors back to what they were on open.
    fn cancel(&mut self, colors: &mut GuiColors) {
        *colors = self.applied;
        self.open = false;
    }
}

/// Draws the GUI color dialog and previews the draft while the user edits it.
pub(crate) fn gui_colors_dialog(
    mut contexts: EguiContexts,
    mut dialog: ResMut<GuiColorsDialog>,
    mut colors: ResMut<GuiColors>,
    mut requests: MessageWriter<CommandRequest>,
    mut redraw: MessageWriter<RequestRedraw>,
) {
    if !dialog.open {
        return;
    }
    let Ok(ctx) = contexts.ctx_mut() else {
        return;
    };

    // Button presses are collected instead of acted on inside the closure, so the
    // resource is only mutated once the egui pass is over.
    let mut reset = false;
    let mut accept = false;
    let mut cancel = false;

    let modal = egui::Modal::new(MODAL_ID.into()).show(ctx, |ui| {
        let background = &mut dialog.draft.background;

        ui.set_width(DIALOG_WIDTH);
        ui.heading("GUI Colors");
        ui.separator();

        ui.horizontal(|ui| {
            ui.label("Background:");
            ui.radio_value(&mut background.mode, BackgroundMode::Solid, "Solid");
            ui.radio_value(&mut background.mode, BackgroundMode::Gradient, "Gradient");
        });

        ui.horizontal(|ui| {
            ui.label(match background.mode {
                BackgroundMode::Solid => "Color:",
                BackgroundMode::Gradient => "Start color:",
            });
            color_edit_button_srgba(ui, &mut background.color, Alpha::Opaque);
        });

        if background.mode == BackgroundMode::Gradient {
            ui.horizontal(|ui| {
                ui.label("End color:");
                color_edit_button_srgba(ui, &mut background.gradient.end_color, Alpha::Opaque);
            });
            ui.horizontal(|ui| {
                ui.label("Direction:");
                egui::ComboBox::from_id_salt(DIRECTION_COMBO_ID)
                    .selected_text(background.gradient.direction.label())
                    .show_ui(ui, |ui| {
                        for direction in GradientDirection::ALL {
                            ui.selectable_value(
                                &mut background.gradient.direction,
                                direction,
                                direction.label(),
                            );
                        }
                    });
            });
        }

        ui.separator();

        ui.label("Command line:");
        ui.horizontal(|ui| {
            ui.label("Background:");
            color_edit_button_srgba(ui, &mut dialog.draft.console.background, Alpha::Opaque);
            ui.label("Text:");
            color_edit_button_srgba(ui, &mut dialog.draft.console.text, Alpha::Opaque);
        });

        ui.separator();

        ui.horizontal(|ui| {
            reset = ui.button("Reset").clicked();
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                accept = ui.button("OK").clicked();
                cancel = ui.button("Cancel").clicked();
            });
        });
    });

    if reset {
        dialog.draft = GuiColors::default();
    }
    // `Esc` and a click on the backdrop both close the modal.
    if modal.should_close() {
        cancel = true;
    }

    if dialog.draft != *colors {
        *colors = dialog.draft;
        redraw.write(RequestRedraw);
    }

    if accept {
        // The accepted colors are recorded as commands, so the log always holds
        // the exact lines that reproduce the current palette.
        for command in color_commands(dialog.draft) {
            requests.write(CommandRequest::new(command));
        }
        dialog.accept();
    } else if cancel {
        dialog.cancel(&mut colors);
        redraw.write(RequestRedraw);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::settings::{BackgroundTheme, ConsolePalette, Gradient};

    /// Colors that differ from the defaults in every field.
    fn sample_colors() -> GuiColors {
        GuiColors {
            background: BackgroundTheme {
                mode: BackgroundMode::Gradient,
                color: egui::Color32::from_rgb(200, 10, 20),
                gradient: Gradient {
                    end_color: egui::Color32::from_rgb(10, 200, 20),
                    direction: GradientDirection::DiagonalUp,
                },
            },
            console: ConsolePalette {
                background: egui::Color32::from_rgb(5, 6, 7),
                text: egui::Color32::from_rgb(120, 130, 140),
            },
        }
    }

    #[test]
    fn open_starts_from_the_applied_colors() {
        let mut dialog = GuiColorsDialog::default();
        let current = sample_colors();

        dialog.open(current);

        assert!(dialog.open);
        assert_eq!(dialog.draft, current);
        assert_eq!(dialog.applied, current);
    }

    #[test]
    fn accept_keeps_the_draft() {
        let mut dialog = GuiColorsDialog::default();
        let mut colors = GuiColors::default();
        dialog.open(colors);

        dialog.draft = sample_colors();
        colors = dialog.draft;
        dialog.accept();

        assert!(!dialog.open);
        assert_eq!(colors, sample_colors());
    }

    #[test]
    fn cancel_restores_the_colors_from_when_the_dialog_opened() {
        let original = GuiColors::default();
        let mut dialog = GuiColorsDialog::default();
        let mut colors = original;
        dialog.open(colors);

        // Simulate a live preview of an edit that the user then abandons.
        dialog.draft = sample_colors();
        colors = dialog.draft;
        dialog.cancel(&mut colors);

        assert!(!dialog.open);
        assert_eq!(colors, original);
    }
}
