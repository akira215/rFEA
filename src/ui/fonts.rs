//! Applies the persisted menu font size to egui.
//!
//! [`FontSettings`] is the single owner of the two chosen sizes.
//! [`FontSettings::menu`] drives the text styles egui uses for menus, buttons,
//! labels and dialogs; they are *derived* from it here, the same way the clear
//! color is derived from [`GuiColors`](crate::app::settings::GuiColors), so a size
//! change has exactly one write site. The console draws itself at
//! [`FontSettings::console`] instead, and the command reference scales from the
//! menu size.

use bevy::prelude::*;
use bevy::window::RequestRedraw;
use bevy_egui::{EguiContexts, egui};

use crate::app::settings::FontSettings;

/// Rebuilds egui's text styles when the chosen menu font size changes.
///
/// Every style is recomputed from egui's own defaults, so dragging the size
/// slider back and forth can never compound rounding, and the scale is applied to
/// all of them (`Small`, `Body`, `Button`, `Heading`, `Monospace`) to keep the
/// interface proportional.
pub(crate) fn apply_font_size(
    mut contexts: EguiContexts,
    fonts: Res<FontSettings>,
    mut applied: Local<Option<f32>>,
    mut redraw: MessageWriter<RequestRedraw>,
) {
    let Ok(ctx) = contexts.ctx_mut() else {
        // The egui context is not there yet; try again on the next pass.
        return;
    };

    let size = fonts.menu();
    if applied.is_some_and(|last| last == size) {
        return;
    }
    *applied = Some(size);

    // Built before taking the style lock, so no allocation happens inside
    // `all_styles_mut` (this only runs when the size actually changes).
    let scale = fonts.menu_scale();
    let styles: Vec<(egui::TextStyle, egui::FontId)> = egui::style::default_text_styles()
        .into_iter()
        .map(|(text_style, mut font_id)| {
            font_id.size *= scale;
            (text_style, font_id)
        })
        .collect();

    ctx.all_styles_mut(|style| {
        for (text_style, font_id) in &styles {
            style
                .text_styles
                .insert(text_style.clone(), font_id.clone());
        }
    });
    redraw.write(RequestRedraw);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::settings::{FONT_SIZE_DEFAULT, FONT_SIZE_MAX};

    /// The text styles a given menu font size produces.
    fn styles_for(fonts: FontSettings) -> Vec<(egui::TextStyle, egui::FontId)> {
        let scale = fonts.menu_scale();
        egui::style::default_text_styles()
            .into_iter()
            .map(|(text_style, mut font_id)| {
                font_id.size *= scale;
                (text_style, font_id)
            })
            .collect()
    }

    #[test]
    fn the_default_size_keeps_egui_text_unchanged() {
        for ((_, applied), (_, default)) in styles_for(FontSettings::default())
            .into_iter()
            .zip(egui::style::default_text_styles())
        {
            assert_eq!(applied.size, default.size);
        }
        assert_eq!(FontSettings::default().menu(), FONT_SIZE_DEFAULT);
    }

    #[test]
    fn every_text_style_scales_with_the_chosen_size() {
        let large = FontSettings {
            menu: 26.0,
            ..FontSettings::default()
        };
        for ((text_style, scaled), (_, default)) in styles_for(large)
            .into_iter()
            .zip(egui::style::default_text_styles())
        {
            // 26 / 13 = 2: every text style is twice its default size.
            assert_eq!(scaled.size, default.size * 2.0, "{text_style:?}");
        }

        // The largest size stays finite and proportional.
        let max = FontSettings {
            menu: FONT_SIZE_MAX,
            ..FontSettings::default()
        };
        for (_, font_id) in styles_for(max) {
            assert!(font_id.size.is_finite() && font_id.size > 0.0);
        }
    }

    #[test]
    fn the_console_size_leaves_the_menu_text_alone() {
        let fonts = FontSettings {
            console: 28.0,
            ..FontSettings::default()
        };
        for ((_, applied), (_, default)) in styles_for(fonts)
            .into_iter()
            .zip(egui::style::default_text_styles())
        {
            assert_eq!(
                applied.size, default.size,
                "the console size must not scale the menu text"
            );
        }
    }
}
