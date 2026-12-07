//! Application settings: the colors the GUI and the viewport are drawn with, and
//! the layout of the docked console.
//!
//! [`GuiColors`] is the single owner of the color state. The egui layer edits it
//! through the `Settings ▸ UI Settings…` dialog and the color commands, and both
//! the frame clear color and the viewport background material are derived from
//! it, so a color change never has to be propagated to several places by hand.
//!
//! [`FontSettings`] owns the size of the UI text the same way: the egui layer
//! derives every text style and the console/reference monospace font from it, so
//! one value changes the whole interface.
//!
//! [`ConsoleLayout`] owns where the command-line console sits and how thick it
//! is; the panel draws itself from it and writes the dragged size back, so a
//! `console size` command and a drag on the panel edge share one value.
//!
//! The structs are serialized as the `[colors]`, `[console]` and `[fonts]` tables
//! of the per-user `settings.toml` (see [`super::persist`]), so a new field on any
//! of them is persisted automatically. A brand-new settings struct only has to be
//! reachable from [`super::persist::SettingsFile`] and appear in that module's
//! round-trip test.

use bevy::prelude::*;
use bevy_egui::egui::Color32;
use serde::{Deserialize, Serialize};

/// Default start color of the gradient background: a sky blue, as an 8-bit sRGB
/// color.
const DEFAULT_GRADIENT_START: Color32 = Color32::from_rgb(91, 158, 232);

/// Default end color of the gradient background: a neutral grey.
const DEFAULT_GRADIENT_END: Color32 = Color32::from_rgb(153, 155, 159);

/// How the viewport background is filled.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum BackgroundMode {
    /// A single flat color, [`BackgroundTheme::color`].
    Solid,
    /// Two colors blended across the viewport.
    #[default]
    Gradient,
}

/// Axis a [`BackgroundMode::Gradient`] runs along.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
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

    /// Name used on the command line, e.g. `diagonal-down`.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Vertical => "vertical",
            Self::Horizontal => "horizontal",
            Self::DiagonalDown => "diagonal-down",
            Self::DiagonalUp => "diagonal-up",
        }
    }

    /// Parses a [`Self::name`], ignoring case.
    pub(crate) fn from_name(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|direction| direction.name().eq_ignore_ascii_case(name))
    }
}

/// Second color and direction of a gradient background.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub(crate) struct Gradient {
    /// Color reached at the far edge or corner selected by `direction`.
    #[serde(with = "hex_color")]
    pub(crate) end_color: Color32,
    /// Axis the blend runs along.
    pub(crate) direction: GradientDirection,
}

impl Default for Gradient {
    /// The gradient the default background uses: sky blue to neutral grey.
    fn default() -> Self {
        Self {
            end_color: DEFAULT_GRADIENT_END,
            direction: GradientDirection::Vertical,
        }
    }
}

/// How the viewport background is painted.
///
/// Both colors are kept even in [`BackgroundMode::Solid`] mode, so switching
/// between the two modes never loses an edit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub(crate) struct BackgroundTheme {
    /// Solid or gradient fill.
    pub(crate) mode: BackgroundMode,
    /// Fill color, or the start color of the gradient.
    #[serde(with = "hex_color")]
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
#[derive(Resource, Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub(crate) struct GuiColors {
    /// How the 3D viewport background is painted.
    pub(crate) background: BackgroundTheme,
    /// Colors the command-line console is painted with.
    pub(crate) console: ConsolePalette,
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

/// Default console background: near black, so the log reads like a terminal.
const DEFAULT_CONSOLE_BACKGROUND: Color32 = Color32::from_rgb(18, 18, 20);

/// Default console text: a terminal green, readable on that background.
const DEFAULT_CONSOLE_TEXT: Color32 = Color32::from_rgb(127, 235, 128);

/// Smallest thickness the console panel can be dragged to, in egui points.
pub(crate) const CONSOLE_MIN_SIZE: f32 = 80.0;

/// Thickness a freshly opened console panel starts with, in egui points.
pub(crate) const CONSOLE_DEFAULT_SIZE: f32 = 220.0;

/// Largest fraction of the viewport the console may take along its axis.
pub(crate) const CONSOLE_MAX_FRACTION: f32 = 0.85;

/// The two colors the command-line console is painted with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub(crate) struct ConsolePalette {
    /// Fill of the console panel.
    #[serde(with = "hex_color")]
    pub(crate) background: Color32,
    /// Color of the log, the prompt and its hint text.
    #[serde(with = "hex_color")]
    pub(crate) text: Color32,
}

impl ConsolePalette {
    /// Color of the console outline and of the line above the prompt.
    ///
    /// A half-way blend keeps the edge a shade of the palette instead of
    /// introducing a third color the settings dialog would have to expose.
    pub(crate) fn edge(self) -> Color32 {
        let blend = |start: u8, end: u8| ((u16::from(start) + u16::from(end)) / 2) as u8;
        Color32::from_rgb(
            blend(self.background.r(), self.text.r()),
            blend(self.background.g(), self.text.g()),
            blend(self.background.b(), self.text.b()),
        )
    }
}

impl Default for ConsolePalette {
    /// A dark terminal palette: readable without competing with the 3D view.
    fn default() -> Self {
        Self {
            background: DEFAULT_CONSOLE_BACKGROUND,
            text: DEFAULT_CONSOLE_TEXT,
        }
    }
}

/// Edge of the window the console panel is docked to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum DockSide {
    /// Along the bottom edge.
    #[default]
    Bottom,
    /// Along the top edge, right below the application bar.
    Top,
    /// Along the left edge.
    Left,
    /// Along the right edge.
    Right,
}

impl DockSide {
    /// Every side, in the order `help` lists them.
    pub(crate) const ALL: [Self; 4] = [Self::Bottom, Self::Top, Self::Left, Self::Right];

    /// Name used on the command line, also used to salt the egui panel id.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Bottom => "bottom",
            Self::Top => "top",
            Self::Left => "left",
            Self::Right => "right",
        }
    }

    /// Parses a [`Self::name`], ignoring case.
    pub(crate) fn from_name(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|side| side.name().eq_ignore_ascii_case(name))
    }

    /// Axis the panel grows along: `1` for top/bottom, `0` for left/right.
    pub(crate) fn axis(self) -> usize {
        match self {
            Self::Top | Self::Bottom => 1,
            Self::Left | Self::Right => 0,
        }
    }
}

/// Where the console panel is docked and how much room it takes.
///
/// `size` is measured along [`DockSide::axis`] and is written back by the panel
/// whenever the user drags its edge, so a `console size` command and a drag
/// never disagree about how thick the panel is.
#[derive(Resource, Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub(crate) struct ConsoleLayout {
    /// Whether the panel is shown.
    pub(crate) visible: bool,
    /// Edge of the window the panel is docked to.
    pub(crate) dock: DockSide,
    /// Thickness of the panel along [`DockSide::axis`], in egui points.
    pub(crate) size: f32,
}

impl Default for ConsoleLayout {
    /// A visible panel docked to the bottom edge.
    fn default() -> Self {
        Self {
            visible: true,
            dock: DockSide::default(),
            size: CONSOLE_DEFAULT_SIZE,
        }
    }
}

/// Smallest UI font size the user can choose, in egui points.
pub(crate) const FONT_SIZE_MIN: f32 = 8.0;

/// Largest UI font size the user can choose, in egui points.
pub(crate) const FONT_SIZE_MAX: f32 = 32.0;

/// UI font size used until the user picks another one, in egui points.
///
/// This is egui's own body text size, so the interface looks unchanged until the
/// setting is edited.
pub(crate) const FONT_SIZE_DEFAULT: f32 = 13.0;

/// Size of the UI text, shared by every egui surface.
///
/// The egui text styles are derived from [`Self::size`] by the UI layer, and the
/// console and the command reference scale their own monospace font from it, so a
/// single value changes the whole interface.
#[derive(Resource, Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub(crate) struct FontSettings {
    /// Font size in egui points, kept inside [`FONT_SIZE_MIN`]..=[`FONT_SIZE_MAX`].
    pub(crate) size: f32,
}

impl FontSettings {
    /// `size` floored and capped into the allowed range.
    ///
    /// A hand-edited `settings.toml` can hold any number (even a TOML `nan`), so
    /// the value is clamped whenever it is read, set or applied: the UI can never
    /// be scaled into something unusable.
    pub(crate) fn clamped(self) -> Self {
        if self.size.is_finite() {
            Self {
                size: self.size.clamp(FONT_SIZE_MIN, FONT_SIZE_MAX),
            }
        } else {
            Self::default()
        }
    }

    /// Font size in egui points, inside the allowed range.
    pub(crate) fn size(self) -> f32 {
        self.clamped().size
    }

    /// Factor that turns egui's default text sizes into the chosen size.
    pub(crate) fn scale(self) -> f32 {
        self.size() / FONT_SIZE_DEFAULT
    }
}

impl Default for FontSettings {
    /// egui's body size: the interface is unchanged until the user edits it.
    fn default() -> Self {
        Self {
            size: FONT_SIZE_DEFAULT,
        }
    }
}

/// Converts an 8-bit sRGB color into a Bevy [`Color`].
pub(crate) fn to_color(color: Color32) -> Color {
    Color::srgba_u8(color.r(), color.g(), color.b(), color.a())
}

/// Parses a `#rrggbb` color; the leading `#` is optional.
///
/// One implementation of the syntax for everything that reads a color: the
/// `colors` commands, the `settings.toml` file and the color dialog all accept
/// and print the same text.
pub(crate) fn parse_hex(text: &str) -> Option<Color32> {
    let digits = text.strip_prefix('#').unwrap_or(text);
    // Checked first so the byte slicing below can never split a character.
    if digits.len() != 6 || !digits.chars().all(|digit| digit.is_ascii_hexdigit()) {
        return None;
    }

    let mut channels = [0u8; 3];
    for (index, channel) in channels.iter_mut().enumerate() {
        let start = index * 2;
        *channel = u8::from_str_radix(&digits[start..start + 2], 16).ok()?;
    }
    Some(Color32::from_rgb(channels[0], channels[1], channels[2]))
}

/// Formats a color as `#rrggbb`, the syntax [`parse_hex`] accepts.
pub(crate) fn format_hex(color: Color32) -> String {
    format!("#{:02X}{:02X}{:02X}", color.r(), color.g(), color.b())
}

/// `#RRGGBB` representation of the colors in `settings.toml`.
///
/// `Color32` only implements serde behind an egui feature this build does not
/// enable, and a four-number byte array in the file would not be editable by
/// hand anyway, so the colors are stored with the syntax the `colors` commands
/// print: a value copied out of the console can be pasted into the file.
pub(crate) mod hex_color {
    use bevy_egui::egui::Color32;
    use serde::{Deserialize, Deserializer, Serializer};

    /// Writes `color` as `#RRGGBB`.
    pub(crate) fn serialize<S: Serializer>(
        color: &Color32,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&super::format_hex(*color))
    }

    /// Reads a `#RRGGBB` color, rejecting anything [`super::parse_hex`] rejects.
    pub(crate) fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Color32, D::Error> {
        let text = String::deserialize(deserializer)?;
        super::parse_hex(&text)
            .ok_or_else(|| serde::de::Error::custom(format!("`{text}` is not a #rrggbb color")))
    }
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
            ..GuiColors::default()
        };
        assert_eq!(colors.clear_color().0, to_color(color));
    }

    #[test]
    fn gradient_direction_names_round_trip() {
        for direction in GradientDirection::ALL {
            assert_eq!(
                GradientDirection::from_name(direction.name()),
                Some(direction)
            );
        }
        // Parsing ignores case and rejects everything else.
        assert_eq!(
            GradientDirection::from_name("DIAGONAL-DOWN"),
            Some(GradientDirection::DiagonalDown)
        );
        assert_eq!(GradientDirection::from_name("diagonal"), None);
    }

    #[test]
    fn gradient_direction_names_are_unique() {
        for direction in GradientDirection::ALL {
            let duplicates = GradientDirection::ALL
                .iter()
                .filter(|other| other.name() == direction.name())
                .count();
            assert_eq!(duplicates, 1, "name {:?} is not unique", direction);
        }
    }

    #[test]
    fn dock_sides_round_trip_and_cover_both_axes() {
        for side in DockSide::ALL {
            assert_eq!(DockSide::from_name(side.name()), Some(side));
        }
        assert_eq!(DockSide::from_name("LEFT"), Some(DockSide::Left));
        assert_eq!(DockSide::from_name("middle"), None);

        // Top/bottom panels grow vertically, left/right panels horizontally.
        assert_eq!(DockSide::Bottom.axis(), 1);
        assert_eq!(DockSide::Top.axis(), 1);
        assert_eq!(DockSide::Left.axis(), 0);
        assert_eq!(DockSide::Right.axis(), 0);
    }

    #[test]
    fn console_edge_is_the_midpoint_of_the_palette() {
        let palette = ConsolePalette {
            background: Color32::from_rgb(0, 100, 200),
            text: Color32::from_rgb(200, 100, 0),
        };
        assert_eq!(palette.edge(), Color32::from_rgb(100, 100, 100));

        // The default palette keeps a dark background and a readable edge.
        let default = ConsolePalette::default();
        assert_eq!(default.background, Color32::from_rgb(18, 18, 20));
        assert_eq!(default.text, Color32::from_rgb(127, 235, 128));
        assert_eq!(default.edge(), Color32::from_rgb(72, 126, 74));
    }

    #[test]
    fn console_layout_starts_visible_at_the_bottom_edge() {
        let layout = ConsoleLayout::default();
        assert!(layout.visible);
        assert_eq!(layout.dock, DockSide::Bottom);
        assert_eq!(layout.size, CONSOLE_DEFAULT_SIZE);
        assert!(layout.size >= CONSOLE_MIN_SIZE);
    }

    #[test]
    fn font_settings_default_to_the_body_size_and_clamp() {
        let default = FontSettings::default();
        assert_eq!(default.size(), FONT_SIZE_DEFAULT);
        assert_eq!(default.scale(), 1.0);

        // A valid size is kept and scales the text.
        let large = FontSettings { size: 26.0 };
        assert_eq!(large.size(), 26.0);
        assert!((large.scale() - 2.0).abs() < f32::EPSILON);

        // Out-of-range and non-finite sizes are pulled back into the range.
        assert_eq!(FontSettings { size: 1.0 }.size(), FONT_SIZE_MIN);
        assert_eq!(FontSettings { size: 999.0 }.size(), FONT_SIZE_MAX);
        assert_eq!(FontSettings { size: f32::NAN }.clamped(), default);
        assert_eq!(
            FontSettings {
                size: f32::INFINITY
            }
            .clamped(),
            default
        );
    }

    #[test]
    fn hex_colors_round_trip_in_the_command_syntax() {
        let color = Color32::from_rgb(0x12, 0xAB, 0xEF);
        assert_eq!(format_hex(color), "#12ABEF");
        assert_eq!(parse_hex(&format_hex(color)), Some(color));
        // The `#` is optional, and nothing else is accepted.
        assert_eq!(parse_hex("12abEF"), Some(color));
        for text in ["#12345", "#1234567", "#GGGGGG", "#12 456", "blue", ""] {
            assert_eq!(parse_hex(text), None, "{text} was accepted");
        }
    }
}
