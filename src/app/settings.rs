//! Application settings: the colors the GUI and the viewport are drawn with.
//!
//! [`GuiColors`] is the single owner of that state. The egui layer edits it
//! through the `Settings ▸ GUI Colors…` dialog, and both the frame clear color
//! and the viewport background material are derived from it, so a color change
//! never has to be propagated to several places by hand.

use bevy::prelude::*;
use bevy_egui::egui::Color32;

/// Default start color of the gradient background: a sky blue, as an 8-bit sRGB
/// color.
const DEFAULT_GRADIENT_START: Color32 = Color32::from_rgb(91, 158, 232);

/// Default end color of the gradient background: a neutral grey.
const DEFAULT_GRADIENT_END: Color32 = Color32::from_rgb(153, 155, 159);

/// How the viewport background is filled.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BackgroundMode {
    /// A single flat color, [`BackgroundTheme::color`].
    Solid,
    /// Two colors blended across the viewport.
    Gradient,
}

/// Axis a [`BackgroundMode::Gradient`] runs along.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum GradientDirection {
    /// [`BackgroundTheme::color`] on the top edge, [`Gradient::end_color`] on the bottom.
    #[default]
    Vertical,
    /// Start color on the left edge, end color on the right edge.
    Horizontal,
    /// Start color in the top-left corner, end color in the bottom-right corner.
    DiagonalDown,
    /// Start color in the top-right corner, end color in the bottom-left corner.
    DiagonalUp,
}

impl GradientDirection {
    /// Every direction, in the order the settings dialog lists them.
    pub(crate) const ALL: [Self; 4] = [
        Self::Vertical,
        Self::Horizontal,
        Self::DiagonalDown,
        Self::DiagonalUp,
    ];

    /// Display name used by the settings dialog.
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Vertical => "Vertical",
            Self::Horizontal => "Horizontal",
            Self::DiagonalDown => "Diagonal top-left to bottom-right",
            Self::DiagonalUp => "Diagonal bottom-left to top-right",
        }
    }
}

/// Second color and direction of a gradient background.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Gradient {
    /// Color reached at the far edge or corner selected by `direction`.
    pub(crate) end_color: Color32,
    /// Axis the blend runs along.
    pub(crate) direction: GradientDirection,
}

/// How the viewport background is painted.
///
/// Both colors are kept even in [`BackgroundMode::Solid`] mode, so switching
/// between the two modes never loses an edit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct BackgroundTheme {
    /// Solid or gradient fill.
    pub(crate) mode: BackgroundMode,
    /// Fill color, or the start color of the gradient.
    pub(crate) color: Color32,
    /// Second color and direction, only used by [`BackgroundMode::Gradient`].
    pub(crate) gradient: Gradient,
}

impl BackgroundTheme {
    /// Background colors at the four viewport corners, in linear space, ordered
    /// top-left, top-right, bottom-left, bottom-right.
    ///
    /// Solid mode returns the same color four times, so one shader and one
    /// uniform cover both modes.
    pub(crate) fn corners(self) -> [[f32; 4]; 4] {
        let start = linear(self.color);
        let end = linear(self.gradient.end_color);
        match self.mode {
            BackgroundMode::Solid => [start; 4],
            BackgroundMode::Gradient => match self.gradient.direction {
                GradientDirection::Vertical => [start, start, end, end],
                GradientDirection::Horizontal => [start, end, start, end],
                // The two off corners sit exactly halfway so the blend stays a
                // clean diagonal instead of a bilinear "diamond".
                GradientDirection::DiagonalDown => {
                    let middle = mix(start, end);
                    [start, middle, middle, end]
                }
                GradientDirection::DiagonalUp => {
                    let middle = mix(start, end);
                    [middle, start, end, middle]
                }
            },
        }
    }
}

impl Default for BackgroundTheme {
    /// A vertical sky-to-grey gradient: the viewport looks like a horizon, which
    /// gives the 3D scene a readable backdrop without tinting the geometry.
    fn default() -> Self {
        Self {
            mode: BackgroundMode::Gradient,
            color: DEFAULT_GRADIENT_START,
            gradient: Gradient {
                end_color: DEFAULT_GRADIENT_END,
                direction: GradientDirection::Vertical,
            },
        }
    }
}

/// Editable GUI colors, owned by the app shell and edited by the settings dialog.
#[derive(Resource, Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct GuiColors {
    /// How the 3D viewport background is painted.
    pub(crate) background: BackgroundTheme,
}

impl GuiColors {
    /// Color the frame is cleared to.
    ///
    /// The background start color doubles as the clear color, so a frame never
    /// flashes a color the viewport background does not start with.
    pub(crate) fn clear_color(self) -> ClearColor {
        ClearColor(to_color(self.background.color))
    }
}

/// Converts an 8-bit sRGB color into a Bevy [`Color`].
pub(crate) fn to_color(color: Color32) -> Color {
    Color::srgba_u8(color.r(), color.g(), color.b(), color.a())
}

/// Converts an 8-bit sRGB color into the linear RGBA tuple the shaders expect.
fn linear(color: Color32) -> [f32; 4] {
    let linear = to_color(color).to_linear();
    [linear.red, linear.green, linear.blue, 1.0]
}

/// Linear-space midpoint of two linear colors.
fn mix(start: [f32; 4], end: [f32; 4]) -> [f32; 4] {
    let blend = |a: f32, b: f32| (a + b) * 0.5;
    [
        blend(start[0], end[0]),
        blend(start[1], end[1]),
        blend(start[2], end[2]),
        1.0,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A gradient theme running from `start` to `end` along `direction`.
    fn gradient(start: Color32, end: Color32, direction: GradientDirection) -> BackgroundTheme {
        BackgroundTheme {
            mode: BackgroundMode::Gradient,
            color: start,
            gradient: Gradient {
                end_color: end,
                direction,
            },
        }
    }

    #[test]
    fn default_is_a_vertical_sky_to_grey_gradient() {
        let theme = BackgroundTheme::default();
        assert_eq!(theme.mode, BackgroundMode::Gradient);
        assert_eq!(theme.gradient.direction, GradientDirection::Vertical);
        // The design colors, as 8-bit sRGB.
        assert_eq!(theme.color, Color32::from_rgb(91, 158, 232));
        assert_eq!(theme.gradient.end_color, Color32::from_rgb(153, 155, 159));

        let [top_left, top_right, bottom_left, bottom_right] = theme.corners();
        assert_eq!(top_left, linear(theme.color));
        assert_eq!(top_right, linear(theme.color));
        assert_eq!(bottom_left, linear(theme.gradient.end_color));
        assert_eq!(bottom_right, linear(theme.gradient.end_color));
    }

    #[test]
    fn solid_mode_fills_all_four_corners_with_the_same_color() {
        let color = Color32::from_rgb(10, 20, 30);
        let theme = BackgroundTheme {
            mode: BackgroundMode::Solid,
            color,
            ..BackgroundTheme::default()
        };
        let [top_left, top_right, bottom_left, bottom_right] = theme.corners();
        assert_eq!(top_left, top_right);
        assert_eq!(top_left, bottom_left);
        assert_eq!(top_left, bottom_right);
        assert_eq!(top_left, linear(color));
    }

    #[test]
    fn vertical_gradient_runs_from_top_to_bottom() {
        let theme = gradient(Color32::BLACK, Color32::WHITE, GradientDirection::Vertical);
        let [top_left, top_right, bottom_left, bottom_right] = theme.corners();
        assert_eq!(top_left, top_right);
        assert_eq!(bottom_left, bottom_right);
        assert_eq!(top_left, linear(Color32::BLACK));
        assert_eq!(bottom_left, linear(Color32::WHITE));
    }

    #[test]
    fn horizontal_gradient_runs_from_left_to_right() {
        let theme = gradient(
            Color32::BLACK,
            Color32::WHITE,
            GradientDirection::Horizontal,
        );
        let [top_left, top_right, bottom_left, bottom_right] = theme.corners();
        assert_eq!(top_left, bottom_left);
        assert_eq!(top_right, bottom_right);
        assert_eq!(top_left, linear(Color32::BLACK));
        assert_eq!(top_right, linear(Color32::WHITE));
    }

    #[test]
    fn diagonal_down_puts_the_midpoint_on_the_off_corners() {
        let middle = mix(linear(Color32::BLACK), linear(Color32::WHITE));
        let theme = gradient(
            Color32::BLACK,
            Color32::WHITE,
            GradientDirection::DiagonalDown,
        );
        let [top_left, top_right, bottom_left, bottom_right] = theme.corners();
        assert_eq!(top_left, linear(Color32::BLACK));
        assert_eq!(bottom_right, linear(Color32::WHITE));
        assert_eq!(top_right, middle);
        assert_eq!(bottom_left, middle);
    }

    #[test]
    fn diagonal_up_mirrors_diagonal_down() {
        let middle = mix(linear(Color32::BLACK), linear(Color32::WHITE));
        let theme = gradient(
            Color32::BLACK,
            Color32::WHITE,
            GradientDirection::DiagonalUp,
        );
        let [top_left, top_right, bottom_left, bottom_right] = theme.corners();
        // The blend starts at the top-right corner and ends at the bottom-left.
        assert_eq!(top_right, linear(Color32::BLACK));
        assert_eq!(bottom_left, linear(Color32::WHITE));
        assert_eq!(top_left, middle);
        assert_eq!(bottom_right, middle);
    }

    #[test]
    fn gradient_direction_labels_are_unique() {
        for direction in GradientDirection::ALL {
            let duplicates = GradientDirection::ALL
                .iter()
                .filter(|other| other.label() == direction.label())
                .count();
            assert_eq!(duplicates, 1, "label {:?} is not unique", direction);
        }
    }

    #[test]
    fn linear_conversion_maps_the_srgb_extremes_to_the_unit_range() {
        assert_eq!(linear(Color32::WHITE), [1.0, 1.0, 1.0, 1.0]);
        assert_eq!(linear(Color32::BLACK), [0.0, 0.0, 0.0, 1.0]);
    }

    #[test]
    fn clear_color_follows_the_background_start_color() {
        let color = Color32::from_rgb(1, 2, 3);
        let colors = GuiColors {
            background: BackgroundTheme {
                mode: BackgroundMode::Gradient,
                color,
                ..BackgroundTheme::default()
            },
        };
        assert_eq!(colors.clear_color().0, to_color(color));
    }
}
