//! `Settings ▸ UI Settings…`: a modal with a `Colors` and a `Fonts` tab.
//!
//! Edits are previewed live: the drafts are copied into [`GuiColors`] and
//! [`FontSettings`] on every change, so the viewport background, the frame clear
//! color, the console and the size of the UI text follow the controls while the
//! dialog is open. Cancel - or `Esc`, or a click on the backdrop - puts back the
//! values that were applied when the dialog opened.
//!
//! `OK` does not write anything itself: it sends the accepted colors and font size
//! to the command bus, so the console log contains the exact lines that reproduce
//! them.

use bevy::prelude::*;
use bevy::window::RequestRedraw;
use bevy_egui::egui::widgets::color_picker::{Alpha, color_edit_button_srgba};
use bevy_egui::{EguiContexts, egui};

use crate::app::settings::{
    BackgroundMode, FONT_SIZE_MAX, FONT_SIZE_MIN, FontSettings, GradientDirection, GuiColors,
};
use crate::command::{CommandRequest, color_commands, font_command};

/// Width of the dialog contents in egui points.
const DIALOG_WIDTH: f32 = 380.0;

/// Id of the modal, used by egui to key the dialog area.
const MODAL_ID: &str = "rfea_ui_settings_modal";

/// Id of the gradient direction combo box.
const DIRECTION_COMBO_ID: &str = "rfea_gradient_direction";

/// Tab selected in the dialog.
///
/// This is widget-owned transient state: it survives closing and reopening the
/// dialog, but it is not a setting and is never persisted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum SettingsTab {
    /// Background and console colors.
    #[default]
    Colors,
    /// Size of the UI text.
    Fonts,
}

/// Open state plus the pending edit of the UI settings dialog.
#[derive(Resource, Debug, Default)]
pub(crate) struct UiSettingsDialog {
    /// Whether the dialog is currently shown.
    open: bool,
    /// Tab shown by the last layout pass.
    tab: SettingsTab,
    /// Colors being edited, previewed live into [`GuiColors`].
    draft: GuiColors,
    /// Colors as applied when the dialog opened, restored when it is cancelled.
    applied: GuiColors,
    /// Font settings being edited, previewed live into [`FontSettings`].
    draft_fonts: FontSettings,
    /// Font settings as applied when the dialog opened, restored on cancel.
    applied_fonts: FontSettings,
}

impl UiSettingsDialog {
    /// Opens the dialog on a copy of the currently applied colors and fonts.
    pub(crate) fn open(&mut self, colors: GuiColors, fonts: FontSettings) {
        self.open = true;
        self.draft = colors;
        self.applied = colors;
        self.draft_fonts = fonts;
        self.applied_fonts = fonts;
    }

    /// Closes the dialog and keeps the edited values.
    fn accept(&mut self) {
        self.open = false;
    }

    /// Closes the dialog and puts the values back to what they were on open.
    fn cancel(&mut self, colors: &mut GuiColors, fonts: &mut FontSettings) {
        *colors = self.applied;
        *fonts = self.applied_fonts;
        self.open = false;
    }
}

/// Draws the UI settings dialog and previews the drafts while the user edits them.
pub(crate) fn ui_settings_dialog(
    mut contexts: EguiContexts,
    mut dialog: ResMut<UiSettingsDialog>,
    mut colors: ResMut<GuiColors>,
    mut fonts: ResMut<FontSettings>,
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
    // resources are only mutated once the egui pass is over.
    let mut reset = false;
    let mut accept = false;
    let mut cancel = false;

    let modal = egui::Modal::new(MODAL_ID.into()).show(ctx, |ui| {
        ui.set_width(DIALOG_WIDTH);
        ui.heading("UI Settings");
        ui.separator();

        ui.horizontal(|ui| {
            ui.selectable_value(&mut dialog.tab, SettingsTab::Colors, "Colors");
            ui.selectable_value(&mut dialog.tab, SettingsTab::Fonts, "Fonts");
        });
        ui.separator();

        // Read once, so the panes never borrow the field the tab row mutated.
        let tab = dialog.tab;
        match tab {
            SettingsTab::Colors => colors_tab(ui, &mut dialog.draft),
            SettingsTab::Fonts => fonts_tab(ui, &mut dialog.draft_fonts),
        }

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
        // Reset only what the visible tab edits, so a font reset cannot silently
        // discard a color edit the user is still working on.
        match dialog.tab {
            SettingsTab::Colors => dialog.draft = GuiColors::default(),
            SettingsTab::Fonts => dialog.draft_fonts = FontSettings::default(),
        }
    }
    // `Esc` and a click on the backdrop both close the modal.
    if modal.should_close() {
        cancel = true;
    }

    if dialog.draft != *colors {
        *colors = dialog.draft;
        redraw.write(RequestRedraw);
    }
    if dialog.draft_fonts != *fonts {
        *fonts = dialog.draft_fonts;
        redraw.write(RequestRedraw);
    }

    if accept {
        // The accepted values are recorded as commands, so the log always holds
        // the exact lines that reproduce the current UI settings.
        for command in color_commands(dialog.draft) {
            requests.write(CommandRequest::new(command));
        }
        requests.write(CommandRequest::new(font_command(dialog.draft_fonts)));
        dialog.accept();
    } else if cancel {
        dialog.cancel(&mut colors, &mut fonts);
        redraw.write(RequestRedraw);
    }
}

/// Draws the `Colors` tab, editing `colors` in place.
fn colors_tab(ui: &mut egui::Ui, colors: &mut GuiColors) {
    let background = &mut colors.background;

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
        color_edit_button_srgba(ui, &mut colors.console.background, Alpha::Opaque);
        ui.label("Text:");
        color_edit_button_srgba(ui, &mut colors.console.text, Alpha::Opaque);
    });
}

/// Draws the `Fonts` tab, editing `fonts` in place.
fn fonts_tab(ui: &mut egui::Ui, fonts: &mut FontSettings) {
    ui.label("Size of the text in menus, dialogs and the command line.");
    ui.horizontal(|ui| {
        ui.label("Font size:");
        ui.add(
            egui::Slider::new(&mut fonts.size, FONT_SIZE_MIN..=FONT_SIZE_MAX)
                .suffix(" pt")
                .step_by(1.0),
        );
    });

    ui.separator();

    // The sample uses the draft directly, so it follows the slider in the same
    // frame the value changes.
    ui.label("Preview:");
    ui.label(
        egui::RichText::new("> console text at the chosen size")
            .font(egui::FontId::monospace(fonts.size())),
    );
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

    /// Font settings that differ from the default.
    fn sample_fonts() -> FontSettings {
        FontSettings { size: 20.0 }
    }

    #[test]
    fn open_starts_from_the_applied_values() {
        let mut dialog = UiSettingsDialog::default();
        let colors = sample_colors();
        let fonts = sample_fonts();

        dialog.open(colors, fonts);

        assert!(dialog.open);
        assert_eq!(dialog.draft, colors);
        assert_eq!(dialog.applied, colors);
        assert_eq!(dialog.draft_fonts, fonts);
        assert_eq!(dialog.applied_fonts, fonts);
        // The dialog opens on the first tab.
        assert_eq!(dialog.tab, SettingsTab::Colors);
    }

    #[test]
    fn accept_keeps_the_draft() {
        let mut dialog = UiSettingsDialog::default();
        let mut colors = GuiColors::default();
        let mut fonts = FontSettings::default();
        dialog.open(colors, fonts);

        dialog.draft = sample_colors();
        dialog.draft_fonts = sample_fonts();
        colors = dialog.draft;
        fonts = dialog.draft_fonts;
        dialog.accept();

        assert!(!dialog.open);
        assert_eq!(colors, sample_colors());
        assert_eq!(fonts, sample_fonts());
    }

    #[test]
    fn cancel_restores_the_values_from_when_the_dialog_opened() {
        let original_colors = GuiColors::default();
        let original_fonts = FontSettings::default();
        let mut dialog = UiSettingsDialog::default();
        let mut colors = original_colors;
        let mut fonts = original_fonts;
        dialog.open(colors, fonts);

        // Simulate a live preview of edits that the user then abandons.
        dialog.draft = sample_colors();
        dialog.draft_fonts = sample_fonts();
        colors = dialog.draft;
        fonts = dialog.draft_fonts;
        dialog.cancel(&mut colors, &mut fonts);

        assert!(!dialog.open);
        assert_eq!(colors, original_colors);
        assert_eq!(fonts, original_fonts);
    }

    #[test]
    fn the_tab_survives_closing_and_reopening_the_dialog() {
        let mut dialog = UiSettingsDialog::default();
        dialog.open(GuiColors::default(), FontSettings::default());
        dialog.tab = SettingsTab::Fonts;
        dialog.accept();

        dialog.open(GuiColors::default(), FontSettings::default());
        assert_eq!(dialog.tab, SettingsTab::Fonts);
    }
}
