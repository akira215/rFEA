//! Compile-time UI translations (English, French).
//!
//! The strings live in one TOML file per language (`res/i18n/<language>.toml`);
//! `build.rs` parses them at build time and writes `$OUT_DIR/translations.rs`,
//! which is `include!`d below. The running binary therefore only holds
//! `&'static str` values: choosing a language is a single `match`, and reading a
//! string is a struct-field load - no file is read, nothing is parsed and no
//! lookup table is searched at runtime.
//!
//! Only the user-interface chrome is translated. Command names, arguments, usage
//! lines and console log output are always English (see
//! `.clinerules/50-localization.md`).

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use crate::app::settings::{
    GizmoCorner, GradientDirection, NavigationStyle, PropertiesTab, SidebarTab,
};
use crate::command::{
    ArcMethod, CircleMethod, FilletMethod, SectionMethod, SectionModifier, SectionTool,
};
use crate::model::Shape;
use crate::shortcut::ShortcutAction;
use crate::ui::section_view::SectionWarning;
use crate::ui::sidebar::GeometryFrame;

include!(concat!(env!("OUT_DIR"), "/translations.rs"));

/// Language the user interface is drawn in.
///
/// Stored in `settings.toml` as `language = "english"` / `language = "french"`;
/// a missing or unknown value falls back to English through the
/// `#[serde(default)]` on [`crate::app::persist::SettingsFile`].
#[derive(Resource, Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum Language {
    /// English (the default).
    #[default]
    English,
    /// French.
    French,
}

impl Language {
    /// Every language, in the order the settings dialog lists them.
    pub(crate) const ALL: [Self; 2] = [Self::English, Self::French];

    /// Short code used on the command line, e.g. `language fr`.
    pub(crate) fn code(self) -> &'static str {
        match self {
            Self::English => "en",
            Self::French => "fr",
        }
    }

    /// Name shown in the `Language` tab: each language in its own tongue.
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::English => "English",
            Self::French => "Français",
        }
    }

    /// Parses a [`Self::code`] or an English name, ignoring case.
    pub(crate) fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|language| {
            language.code().eq_ignore_ascii_case(name)
                || language.english_name().eq_ignore_ascii_case(name)
        })
    }

    /// English name of the language, also accepted by [`Self::from_name`].
    fn english_name(self) -> &'static str {
        match self {
            Self::English => "english",
            Self::French => "french",
        }
    }

    /// The compiled string table for this language.
    pub(crate) fn translations(self) -> &'static Translations {
        match self {
            Self::English => &EN,
            Self::French => &FR,
        }
    }
}

impl Translations {
    /// Display name of a gradient direction, translated.
    pub(crate) fn gradient_direction(&self, direction: GradientDirection) -> &'static str {
        match direction {
            GradientDirection::Vertical => self.direction_vertical,
            GradientDirection::Horizontal => self.direction_horizontal,
            GradientDirection::DiagonalDown => self.direction_diagonal_down,
            GradientDirection::DiagonalUp => self.direction_diagonal_up,
        }
    }

    /// Display name of a 3D navigation style, translated.
    pub(crate) fn navigation_style(&self, style: NavigationStyle) -> &'static str {
        match style {
            NavigationStyle::Blender => self.navigation_blender,
            NavigationStyle::AutoCad => self.navigation_autocad,
            NavigationStyle::Maya => self.navigation_maya,
            NavigationStyle::Viewer => self.navigation_viewer,
        }
    }

    /// Display name of a keyboard-shortcut action, translated.
    ///
    /// The `Keyboard Shortcuts` dialog labels its rows with it; the action ids in
    /// `shortcuts.toml` and on the command line (`toggle-ortho`) stay English.
    pub(crate) fn shortcut_action(&self, action: ShortcutAction) -> &'static str {
        match action {
            ShortcutAction::Undo => self.shortcut_undo,
            ShortcutAction::Redo => self.shortcut_redo,
            ShortcutAction::ToggleOrtho => self.shortcut_toggle_ortho,
            ShortcutAction::ToggleGridSnap => self.shortcut_toggle_grid_snap,
            ShortcutAction::ToggleNodeSnap => self.shortcut_toggle_node_snap,
            ShortcutAction::ToggleMiddleSnap => self.shortcut_toggle_middle_snap,
            ShortcutAction::ToggleBeamSnap => self.shortcut_toggle_beam_snap,
            ShortcutAction::ToggleTangentSnap => self.shortcut_toggle_tangent_snap,
            ShortcutAction::NodeTool => self.shortcut_node_tool,
            ShortcutAction::BeamTool => self.shortcut_beam_tool,
            ShortcutAction::DeleteSelection => self.shortcut_delete_selection,
        }
    }

    /// Display name of a corner of the 3D view, translated.
    ///
    /// The `Gizmo` tab uses it for its corner picker; the corner names on the
    /// command line (`gizmo corner top-right`) stay English.
    pub(crate) fn gizmo_corner(&self, corner: GizmoCorner) -> &'static str {
        match corner {
            GizmoCorner::TopRight => self.gizmo_corner_top_right,
            GizmoCorner::TopLeft => self.gizmo_corner_top_left,
            GizmoCorner::BottomRight => self.gizmo_corner_bottom_right,
            GizmoCorner::BottomLeft => self.gizmo_corner_bottom_left,
        }
    }

    /// Display name of a tab of the tool bar, translated.
    ///
    /// The icon strip draws its labels from this (as the hover text) and the pane
    /// shows it as the tab's title; the tab names on the command line
    /// (`sidebar tab materials`) stay English.
    pub(crate) fn sidebar_tab(&self, tab: SidebarTab) -> &'static str {
        match tab {
            SidebarTab::Geometry => self.sidebar_tab_geometry,
            SidebarTab::Transform => self.sidebar_tab_transform,
            SidebarTab::Materials => self.sidebar_tab_materials,
            SidebarTab::Sections => self.sidebar_tab_sections,
            SidebarTab::Joints => self.sidebar_tab_joints,
            SidebarTab::Supports => self.sidebar_tab_supports,
            SidebarTab::Loads => self.sidebar_tab_loads,
        }
    }

    /// Display name of a collapsible frame of the `geometry` pane, translated.
    ///
    /// The pane draws it as the caption of the frame; the frames themselves have no
    /// command, because opening one is view state of the panel.
    pub(crate) fn geometry_frame(&self, frame: GeometryFrame) -> &'static str {
        match frame {
            GeometryFrame::Nodes => self.sidebar_frame_nodes,
            GeometryFrame::Beams => self.sidebar_frame_beams,
            GeometryFrame::Helpers => self.sidebar_frame_helpers,
            GeometryFrame::Settings => self.sidebar_frame_settings,
        }
    }

    /// Display name of one of the properties panel's tabs, translated.
    ///
    /// The strip draws it, and it is the same name the `Nodes`/`Beams` icons of the tool
    /// sidedock carry; the tab names on the command line (`properties tab beams`) stay
    /// English.
    pub(crate) fn properties_tab(&self, tab: PropertiesTab) -> &'static str {
        match tab {
            PropertiesTab::Nodes => self.sidebar_frame_nodes,
            PropertiesTab::Beams => self.sidebar_frame_beams,
            PropertiesTab::Groups => self.properties_tab_groups,
            PropertiesTab::Sections => self.sidebar_tab_sections,
            PropertiesTab::Materials => self.properties_tab_materials,
        }
    }

    /// Display name of a parametric profile family, translated.
    ///
    /// The Section dialog and the `Sections` sheet carry it; the profile tokens on the
    /// command line (`round`, `pipe`, `rect`) stay English.
    pub(crate) fn section_shape(&self, shape: Shape) -> &'static str {
        match shape {
            Shape::Round => self.section_shape_round,
            Shape::Pipe => self.section_shape_pipe,
            Shape::Rect => self.section_shape_rect,
            Shape::Custom => self.section_method_custom,
        }
    }

    /// Display name of a way a section can be described, translated.
    ///
    /// The `Sections` sheet's `+` row lists them; the line a pick queues stays English
    /// (`section dialog`, `section library`, …).
    pub(crate) fn section_method(&self, method: SectionMethod) -> &'static str {
        match method {
            SectionMethod::Parametric => self.section_method_parametric,
            SectionMethod::Variable => self.section_method_variable,
            SectionMethod::Library => self.section_method_library,
            SectionMethod::User => self.section_method_user,
            SectionMethod::Custom => self.section_method_custom,
        }
    }

    /// Display name of one drawing tool of the section editor, translated.
    ///
    /// The `Geometry` frame of the `Sections` pane draws it as the hover text of the tool's
    /// icon; the line a click queues stays English (`section tool point`, …).
    pub(crate) fn section_tool(&self, tool: SectionTool) -> &'static str {
        match tool {
            SectionTool::Point => self.section_tool_point,
            SectionTool::Line => self.section_tool_line,
            SectionTool::Rectangle => self.section_tool_rectangle,
            SectionTool::Circle => self.section_tool_circle,
            SectionTool::Arc => self.section_tool_arc,
            SectionTool::Fillet => self.section_tool_fillet,
            SectionTool::Mesh => self.section_tool_mesh,
        }
    }

    /// Display name of the **construction** toggle that closes the `Geometry` row, translated.
    ///
    /// The line the icon queues stays English (`section construction toggle`).
    pub(crate) fn section_construction(&self) -> &'static str {
        self.section_tool_construction
    }

    /// Display name of one **modifier** of the section editor, translated.
    ///
    /// The `Geometry` frame's second row draws one icon per modifier - the delete icon is the
    /// erase gesture - and its translated name is the hover text; the line a click queues stays
    /// English (`section rotate`, `section erase`, …).
    pub(crate) fn section_modifier(&self, modifier: SectionModifier) -> &'static str {
        match modifier {
            SectionModifier::Move => self.section_move,
            SectionModifier::Rotate => self.section_rotate,
            SectionModifier::Scale => self.section_scale,
            SectionModifier::Symmetry => self.section_symmetry,
            SectionModifier::Copy => self.section_copy,
            SectionModifier::Offset => self.section_offset,
            SectionModifier::Erase => self.section_delete,
        }
    }

    /// Display name of one construction method of the circle tool, translated.
    ///
    /// The `Circle` icon's menu lists them; the line a pick queues stays English
    /// (`section tool circle center`, …).
    pub(crate) fn circle_method(&self, method: CircleMethod) -> &'static str {
        match method {
            CircleMethod::CenterRadius => self.section_circle_center_radius,
            CircleMethod::Diameter => self.section_circle_diameter,
            CircleMethod::ThreePoints => self.section_circle_three_points,
        }
    }

    /// Display name of one construction method of the arc tool, translated.
    ///
    /// The `Arc` icon's menu lists them; the line a pick queues stays English
    /// (`section tool arc 3points`, …).
    pub(crate) fn arc_method(&self, method: ArcMethod) -> &'static str {
        match method {
            ArcMethod::ThreePoints => self.section_arc_three_points,
            ArcMethod::StartCenterEnd => self.section_arc_start_center_end,
            ArcMethod::StartCenterAngle => self.section_arc_start_center_angle,
        }
    }

    /// Display name of one corner of the fillet tool, translated.
    ///
    /// The `Fillet` icon's menu lists them; the line a pick queues stays English
    /// (`section tool fillet fillet`, `section tool fillet chamfer`).
    pub(crate) fn fillet_method(&self, method: FilletMethod) -> &'static str {
        match method {
            FilletMethod::Fillet => self.section_tool_fillet,
            FilletMethod::Chamfer => self.section_tool_chamfer,
        }
    }

    /// The warning the section editor raises on the status bar, translated.
    pub(crate) fn section_warning(&self, warning: SectionWarning) -> &'static str {
        match warning {
            SectionWarning::NoIntersection => self.section_warning_no_intersection,
            SectionWarning::NotStraight => self.section_warning_not_straight,
            SectionWarning::NoCorner => self.section_warning_no_corner,
            SectionWarning::NotPositive => self.section_warning_not_positive,
            SectionWarning::TooLarge => self.section_warning_too_large,
        }
    }

    /// Mouse chords of a navigation style, in the order the table prints them:
    /// orbit, pan, zoom.
    ///
    /// One row of the table the `View control` tab shows; the bindings themselves
    /// are `viewport::orbit::drag_gesture`.
    pub(crate) fn navigation_gestures(&self, style: NavigationStyle) -> [&'static str; 3] {
        match style {
            NavigationStyle::Blender => [self.blender_orbit, self.blender_pan, self.blender_zoom],
            NavigationStyle::AutoCad => [self.autocad_orbit, self.autocad_pan, self.autocad_zoom],
            NavigationStyle::Maya => [self.maya_orbit, self.maya_pan, self.maya_zoom],
            NavigationStyle::Viewer => [self.viewer_orbit, self.viewer_pan, self.viewer_zoom],
        }
    }
}

/// Panics if any translation string is empty; runs in debug builds only.
///
/// A blank value in a `res/i18n/*.toml` file would otherwise only show up as a
/// missing label in the UI, far from the file that caused it.
#[cfg(debug_assertions)]
pub(crate) fn validate() {
    for language in Language::ALL {
        for text in language.translations().all() {
            debug_assert!(!text.is_empty(), "empty {language:?} translation");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_languages_with_distinct_codes_and_labels() {
        assert_eq!(Language::ALL.len(), 2);
        for (index, language) in Language::ALL.iter().copied().enumerate() {
            for other in &Language::ALL[index + 1..] {
                assert_ne!(other.code(), language.code(), "duplicate code {language:?}");
                assert_ne!(
                    other.label(),
                    language.label(),
                    "duplicate label {language:?}"
                );
            }
        }
    }

    #[test]
    fn codes_and_names_round_trip_and_reject_junk() {
        for language in Language::ALL {
            assert_eq!(Language::from_name(language.code()), Some(language));
            assert_eq!(Language::from_name(language.english_name()), Some(language));
        }
        assert_eq!(Language::from_name("FR"), Some(Language::French));
        assert_eq!(Language::from_name("English"), Some(Language::English));
        assert_eq!(Language::from_name("german"), None);
        assert_eq!(Language::from_name("de"), None);
    }

    #[test]
    fn the_translation_tables_are_complete_and_translated() {
        for language in Language::ALL {
            assert!(
                language
                    .translations()
                    .all()
                    .iter()
                    .all(|text| !text.is_empty()),
                "{language:?} has an empty string"
            );
        }
        // French must actually differ from English; a spot check pins the table.
        assert_ne!(
            Language::English.translations().all(),
            Language::French.translations().all()
        );
        assert_eq!(Language::English.translations().menu_view, "View");
        assert_eq!(Language::French.translations().menu_view, "Affichage");
    }

    #[test]
    fn direction_labels_are_translated_and_distinct() {
        for language in Language::ALL {
            let table = language.translations();
            let labels = [
                table.gradient_direction(GradientDirection::Vertical),
                table.gradient_direction(GradientDirection::Horizontal),
                table.gradient_direction(GradientDirection::DiagonalDown),
                table.gradient_direction(GradientDirection::DiagonalUp),
            ];
            for (index, label) in labels.iter().enumerate() {
                assert!(
                    !label.is_empty(),
                    "{language:?} has an empty direction label"
                );
                let duplicates = labels.iter().filter(|other| *other == label).count();
                assert_eq!(
                    duplicates, 1,
                    "{language:?} direction {index} label {label:?} is not unique"
                );
            }
        }
    }

    #[test]
    fn navigation_labels_are_translated_and_distinct() {
        for language in Language::ALL {
            let table = language.translations();
            let labels = NavigationStyle::ALL.map(|style| table.navigation_style(style));
            for label in labels {
                assert!(!label.is_empty(), "{language:?} has an empty style label");
            }
            // Blender, AutoCAD, Maya and the viewer must be told apart in the listbox.
            for (index, label) in labels.iter().enumerate() {
                let duplicates = labels.iter().filter(|other| *other == label).count();
                assert_eq!(
                    duplicates, 1,
                    "{language:?} navigation style {index} label {label:?} is not unique"
                );
            }

            // Every row of the table has a chord for orbit, pan and zoom.
            for style in NavigationStyle::ALL {
                for (column, cell) in ["orbit", "pan", "zoom"]
                    .into_iter()
                    .zip(table.navigation_gestures(style))
                {
                    assert!(
                        !cell.is_empty(),
                        "{language:?} has no {column} chord for {style:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn section_method_labels_are_translated_and_distinct() {
        for language in Language::ALL {
            let table = language.translations();
            let labels = SectionMethod::ALL.map(|method| table.section_method(method));
            for label in labels {
                assert!(!label.is_empty(), "{language:?} has an empty method label");
            }
            for (index, label) in labels.iter().enumerate() {
                let duplicates = labels.iter().filter(|other| *other == label).count();
                assert_eq!(
                    duplicates, 1,
                    "{language:?} method {index} label {label:?} is not unique"
                );
            }
        }
        // A spot check pins the table: the names are translated, not copied.
        assert_eq!(
            Language::English
                .translations()
                .section_method(SectionMethod::User),
            "User library"
        );
        assert_eq!(
            Language::French
                .translations()
                .section_method(SectionMethod::Custom),
            "Personnalisée"
        );
    }

    #[test]
    fn section_tool_labels_are_translated_and_distinct() {
        for language in Language::ALL {
            let table = language.translations();
            let labels = SectionTool::ALL.map(|tool| table.section_tool(tool));
            for label in labels {
                assert!(
                    !label.is_empty(),
                    "{language:?} has an empty section tool label"
                );
            }
            // Five icons, five names: a hover text has to identify its own button.
            for (index, label) in labels.iter().enumerate() {
                let duplicates = labels.iter().filter(|other| *other == label).count();
                assert_eq!(
                    duplicates, 1,
                    "{language:?} tool {index} label {label:?} is not unique"
                );
            }
            for frame in [
                table.section_frame_geometry,
                table.section_frame_tessellation,
                table.section_frame_properties,
            ] {
                assert!(!frame.is_empty(), "{language:?} has an empty frame title");
            }
        }
        // A spot check pins the table: the names are translated, not copied.
        assert_eq!(
            Language::English.translations().section_construction(),
            "Construction"
        );
        assert_eq!(
            Language::French
                .translations()
                .section_tool(SectionTool::Fillet),
            "Congé"
        );
    }

    #[test]
    fn section_modifier_labels_are_translated_and_distinct() {
        for language in Language::ALL {
            let table = language.translations();
            let labels = SectionModifier::ALL.map(|modifier| table.section_modifier(modifier));
            for label in labels {
                assert!(
                    !label.is_empty(),
                    "{language:?} has an empty section modifier label"
                );
            }
            // Six icons, six names: a hover text has to identify its own button.
            for (index, label) in labels.iter().enumerate() {
                let duplicates = labels.iter().filter(|other| *other == label).count();
                assert_eq!(
                    duplicates, 1,
                    "{language:?} modifier {index} label {label:?} is not unique"
                );
            }
        }
        assert_eq!(
            Language::English
                .translations()
                .section_modifier(SectionModifier::Rotate),
            "Rotate"
        );
        assert_eq!(
            Language::French
                .translations()
                .section_modifier(SectionModifier::Erase),
            "Supprimer"
        );
    }

    #[test]
    fn gizmo_corner_labels_are_translated_and_distinct() {
        for language in Language::ALL {
            let table = language.translations();
            let labels = GizmoCorner::ALL.map(|corner| table.gizmo_corner(corner));
            for label in labels {
                assert!(!label.is_empty(), "{language:?} has an empty corner label");
            }
            // The four corners of the picker must be told apart.
            for (index, label) in labels.iter().enumerate() {
                let duplicates = labels.iter().filter(|other| *other == label).count();
                assert_eq!(
                    duplicates, 1,
                    "{language:?} corner {index} label {label:?} is not unique"
                );
            }
        }
    }

    #[test]
    fn tool_bar_labels_are_translated_and_distinct() {
        for language in Language::ALL {
            let table = language.translations();
            let labels = SidebarTab::ALL.map(|tab| table.sidebar_tab(tab));
            for label in labels {
                assert!(!label.is_empty(), "{language:?} has an empty tab label");
            }
            // Seven icon-only tabs: the label is the only thing that names one, so
            // no two tabs may share it.
            for (index, label) in labels.iter().enumerate() {
                let duplicates = labels.iter().filter(|other| *other == label).count();
                assert_eq!(
                    duplicates, 1,
                    "{language:?} tab {index} label {label:?} is not unique"
                );
            }
        }

        // A spot check pins the table: the labels are translated, not copied.
        assert_eq!(
            Language::English
                .translations()
                .sidebar_tab(SidebarTab::Loads),
            "Loads"
        );
        assert_eq!(
            Language::French
                .translations()
                .sidebar_tab(SidebarTab::Loads),
            "Charges"
        );
    }

    #[test]
    fn the_default_language_is_english() {
        assert_eq!(Language::default(), Language::English);
        assert_eq!(Language::default().code(), "en");
    }
}
