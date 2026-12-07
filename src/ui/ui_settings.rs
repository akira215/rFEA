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
use crate::command::{CommandRequest, color_commands, font_command, language_command};
use crate::i18n::{Language, Translations};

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
    /// Interface language.
    Language,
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
    /// Language being edited, previewed live into [`Language`].
    draft_language: Language,
    /// Language as applied when the dialog opened, restored on cancel.
    applied_language: Language,
}

impl UiSettingsDialog {
    /// Opens the dialog on a copy of the currently applied colors, fonts and language.
    pub(crate) fn open(&mut self, colors: GuiColors, fonts: FontSettings, language: Language) {
        self.open = true;
        self.draft = colors;
        self.applied = colors;
        self.draft_fonts = fonts;
        self.applied_fonts = fonts;
        self.draft_language = language;
        self.applied_language = language;
    }

    /// Closes the dialog and keeps the edited values.
    fn accept(&mut self) {
        self.open = false;
    }

    /// Closes the dialog and puts the values back to what they were on open.
    fn cancel(
        &mut self,
        colors: &mut GuiColors,
        fonts: &mut FontSettings,
        language: &mut Language,
    ) {
        *colors = self.applied;
        *fonts = self.applied_fonts;
        *language = self.applied_language;
        self.open = false;
    }
}

/// Draws the UI settings dialog and previews the drafts while the user edits them.
#[allow(clippy::too_many_arguments)]
pub(crate) fn ui_settings_dialog(
    mut contexts: EguiContexts,
    mut dialog: ResMut<UiSettingsDialog>,
    mut colors: ResMut<GuiColors>,
    mut fonts: ResMut<FontSettings>,
    mut language: ResMut<Language>,
    mut requests: MessageWriter<CommandRequest>,
    mut redraw: MessageWriter<RequestRedraw>,
) {
    if !dialog.open {
        return;
    }
    let Ok(ctx) = contexts.ctx_mut() else {
        return;
    };
    // The dialog draws itself in the language being previewed.
    let t = (*language).translations();

    // Button presses are collected instead of acted on inside the closure, so the
    // resources are only mutated once the egui pass is over.
    let mut reset = false;
    let mut accept = false;
    let mut cancel = false;

    let modal = egui::Modal::new(MODAL_ID.into()).show(ctx, |ui| {
        ui.set_width(DIALOG_WIDTH);
        ui.heading(t.ui_settings_title);
        ui.separator();

        ui.horizontal(|ui| {
            ui.selectable_value(&mut dialog.tab, SettingsTab::Colors, t.tab_colors);
            ui.selectable_value(&mut dialog.tab, SettingsTab::Fonts, t.tab_fonts);
            ui.selectable_value(&mut dialog.tab, SettingsTab::Language, t.tab_language);
        });
        ui.separator();

        // Read once, so the panes never borrow the field the tab row mutated.
        let tab = dialog.tab;
        match tab {
            SettingsTab::Colors => colors_tab(ui, &mut dialog.draft, t),
            SettingsTab::Fonts => fonts_tab(ui, &mut dialog.draft_fonts, t),
            SettingsTab::Language => language_tab(ui, &mut dialog.draft_language, t),
        }

        ui.separator();

        ui.horizontal(|ui| {
            reset = ui.button(t.button_reset).clicked();
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                accept = ui.button(t.button_ok).clicked();
                cancel = ui.button(t.button_cancel).clicked();
            });
        });
    });

    if reset {
        // Reset only what the visible tab edits, so a font reset cannot silently
        // discard a color edit the user is still working on.
        match dialog.tab {
            SettingsTab::Colors => dialog.draft = GuiColors::default(),
            SettingsTab::Fonts => dialog.draft_fonts = FontSettings::default(),
            SettingsTab::Language => dialog.draft_language = Language::default(),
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
    if dialog.draft_language != *language {
        // A language change repaints the whole dialog, so it previews itself.
        *language = dialog.draft_language;
        redraw.write(RequestRedraw);
    }

    if accept {
        // The accepted values are recorded as commands, so the log always holds
        // the exact lines that reproduce the current UI settings.
        for command in color_commands(dialog.draft) {
            requests.write(CommandRequest::new(command));
        }
        requests.write(CommandRequest::new(font_command(dialog.draft_fonts)));
        requests.write(CommandRequest::new(language_command(dialog.draft_language)));
        dialog.accept();
    } else if cancel {
        dialog.cancel(&mut colors, &mut fonts, &mut language);
        redraw.write(RequestRedraw);
    }
}

/// Draws the `Colors` tab, editing `colors` in place.
fn colors_tab(ui: &mut egui::Ui, colors: &mut GuiColors, t: &Translations) {
    let background = &mut colors.background;

    ui.horizontal(|ui| {
        ui.label(t.label_background);
        ui.radio_value(
            &mut background.mode,
            BackgroundMode::Solid,
            t.background_solid,
        );
        ui.radio_value(
            &mut background.mode,
            BackgroundMode::Gradient,
            t.background_gradient,
        );
    });

    ui.horizontal(|ui| {
        ui.label(match background.mode {
            BackgroundMode::Solid => t.label_color,
            BackgroundMode::Gradient => t.label_start_color,
        });
        color_edit_button_srgba(ui, &mut background.color, Alpha::Opaque);
    });

    if background.mode == BackgroundMode::Gradient {
        ui.horizontal(|ui| {
            ui.label(t.label_end_color);
            color_edit_button_srgba(ui, &mut background.gradient.end_color, Alpha::Opaque);
        });
        ui.horizontal(|ui| {
            ui.label(t.label_direction);
            egui::ComboBox::from_id_salt(DIRECTION_COMBO_ID)
                .selected_text(t.gradient_direction(background.gradient.direction))
                .show_ui(ui, |ui| {
                    for direction in GradientDirection::ALL {
                        ui.selectable_value(
                            &mut background.gradient.direction,
                            direction,
                            t.gradient_direction(direction),
                        );
                    }
                });
        });
    }

    ui.separator();

    ui.label(t.label_command_line);
    ui.horizontal(|ui| {
        ui.label(t.label_background);
        color_edit_button_srgba(ui, &mut colors.console.background, Alpha::Opaque);
        ui.label(t.label_text);
        color_edit_button_srgba(ui, &mut colors.console.text, Alpha::Opaque);
    });
}

/// Draws the `Fonts` tab, editing `fonts` in place.
fn fonts_tab(ui: &mut egui::Ui, fonts: &mut FontSettings, t: &Translations) {
    ui.label(t.fonts_description);
    ui.horizontal(|ui| {
        ui.label(t.label_font_size);
        ui.add(
            egui::Slider::new(&mut fonts.size, FONT_SIZE_MIN..=FONT_SIZE_MAX)
                .suffix(" pt")
                .step_by(1.0),
        );
    });

    ui.separator();

    // The sample uses the draft directly, so it follows the slider in the same
    // frame the value changes.
    ui.label(t.label_preview);
    ui.label(egui::RichText::new(t.preview_sample).font(egui::FontId::monospace(fonts.size())));
}

/// Draws the `Language` tab, selecting the interface language in place.
///
/// Each language is listed in its own tongue, so a user can find their language
/// even while the interface is in another one. The note under the choices spells
/// out that commands are never translated.
fn language_tab(ui: &mut egui::Ui, language: &mut Language, t: &Translations) {
    ui.label(t.language_description);
    ui.add_space(4.0);
    for choice in Language::ALL {
        ui.radio_value(language, choice, choice.label());
    }
    ui.separator();
    ui.label(t.commands_english_note);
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

    /// A language that differs from the default.
    fn sample_language() -> Language {
        Language::French
    }

    #[test]
    fn open_starts_from_the_applied_values() {
        let mut dialog = UiSettingsDialog::default();
        let colors = sample_colors();
        let fonts = sample_fonts();
        let language = sample_language();

        dialog.open(colors, fonts, language);

        assert!(dialog.open);
        assert_eq!(dialog.draft, colors);
        assert_eq!(dialog.applied, colors);
        assert_eq!(dialog.draft_fonts, fonts);
        assert_eq!(dialog.applied_fonts, fonts);
        assert_eq!(dialog.draft_language, language);
        assert_eq!(dialog.applied_language, language);
        // The dialog opens on the first tab.
        assert_eq!(dialog.tab, SettingsTab::Colors);
    }

    #[test]
    fn accept_keeps_the_draft() {
        let mut dialog = UiSettingsDialog::default();
        let mut colors = GuiColors::default();
        let mut fonts = FontSettings::default();
        let mut language = Language::default();
        dialog.open(colors, fonts, language);

        dialog.draft = sample_colors();
        dialog.draft_fonts = sample_fonts();
        dialog.draft_language = sample_language();
        colors = dialog.draft;
        fonts = dialog.draft_fonts;
        language = dialog.draft_language;
        dialog.accept();

        assert!(!dialog.open);
        assert_eq!(colors, sample_colors());
        assert_eq!(fonts, sample_fonts());
        assert_eq!(language, sample_language());
    }

    #[test]
    fn cancel_restores_the_values_from_when_the_dialog_opened() {
        let original_colors = GuiColors::default();
        let original_fonts = FontSettings::default();
        let original_language = Language::default();
        let mut dialog = UiSettingsDialog::default();
        let mut colors = original_colors;
        let mut fonts = original_fonts;
        let mut language = original_language;
        dialog.open(colors, fonts, language);

        // Simulate a live preview of edits that the user then abandons.
        dialog.draft = sample_colors();
        dialog.draft_fonts = sample_fonts();
        dialog.draft_language = sample_language();
        colors = dialog.draft;
        fonts = dialog.draft_fonts;
        language = dialog.draft_language;
        dialog.cancel(&mut colors, &mut fonts, &mut language);

        assert!(!dialog.open);
        assert_eq!(colors, original_colors);
        assert_eq!(fonts, original_fonts);
        assert_eq!(language, original_language);
    }

    #[test]
    fn the_tab_survives_closing_and_reopening_the_dialog() {
        let mut dialog = UiSettingsDialog::default();
        dialog.open(
            GuiColors::default(),
            FontSettings::default(),
            Language::default(),
        );
        dialog.tab = SettingsTab::Fonts;
        dialog.accept();

        dialog.open(
            GuiColors::default(),
            FontSettings::default(),
            Language::default(),
        );
        assert_eq!(dialog.tab, SettingsTab::Fonts);
    }
}
