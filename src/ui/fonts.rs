//! Applies the persisted UI font size to egui.
//!
//! [`FontSettings`] is the single owner of the chosen size. The text styles egui
//! uses for menus, buttons, labels and dialogs are *derived* from it here, the
//! same way the clear color is derived from [`GuiColors`](crate::app::settings::GuiColors),
//! so a size change has exactly one write site. The console and the command
//! reference scale their own monospace font from the same resource.

use bevy::prelude::*;
use bevy::window::RequestRedraw;
use bevy_egui::{EguiContexts, egui};

use crate::app::settings::FontSettings;

/// Rebuilds egui's text styles when the chosen font size changes.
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

    let size = fonts.size();
    if applied.is_some_and(|last| last == size) {
        return;
    }
    *applied = Some(size);

    // Built before taking the style lock, so no allocation happens inside
    // `all_styles_mut` (this only runs when the size actually changes).
    let scale = fonts.scale();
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

    /// The text styles a given font size produces.
    fn styles_for(fonts: FontSettings) -> Vec<(egui::TextStyle, egui::FontId)> {
        let scale = fonts.scale();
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
        assert_eq!(FontSettings::default().size(), FONT_SIZE_DEFAULT);
    }

    #[test]
    fn every_text_style_scales_with_the_chosen_size() {
        let large = FontSettings { size: 26.0 };
        for ((text_style, scaled), (_, default)) in styles_for(large)
            .into_iter()
            .zip(egui::style::default_text_styles())
        {
            // 26 / 13 = 2: every text style is twice its default size.
            assert_eq!(scaled.size, default.size * 2.0, "{text_style:?}");
        }

        // The largest size stays finite and proportional.
        let max = FontSettings {
            size: FONT_SIZE_MAX,
        };
        for (_, font_id) in styles_for(max) {
            assert!(font_id.size.is_finite() && font_id.size > 0.0);
        }
    }
}
