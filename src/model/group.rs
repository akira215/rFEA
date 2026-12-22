//! The group record: a named, coloured bucket of members.
//!
//! Every beam belongs to exactly one group ([`super::Beam::group`]), and the group is what
//! paints it in the 3D view: a member carries no colour of its own, the group does. The model
//! therefore always holds at least one group - the one a new member joins
//! ([`super::Model::default_group`]) - and refuses to remove the last one.
//!
//! The **name** is user-defined and unique: the model refuses a group under a name another one
//! already holds ([`super::ModelError::GroupNameTaken`]), which is why the `model group add`
//! command makes the typed name unique before it becomes an edit (see
//! [`super::Model`]'s group rules).
//!
//! A group is **project** state: it lives in the model, so `io/` saves it with the project
//! document and it is never written to the user settings file.

use super::{MaterialId, SectionId};

/// Identifier of a group.
///
/// Like [`super::NodeId`] and [`super::BeamId`], the number is attributed by the model
/// ([`super::Model::next_group_id`]) and is **never reused**: deleting a group leaves its number
/// unused for the rest of the project.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) struct GroupId(u64);

impl GroupId {
    /// The id `value` stands for.
    pub(crate) fn new(value: u64) -> Self {
        Self(value)
    }

    /// The number, exactly as it is typed on the command line.
    pub(crate) fn get(self) -> u64 {
        self.0
    }

    /// Parses the bare integer a command names a group with.
    ///
    /// Ids start at one, so `0`, an empty argument and anything that is not a run of digits are
    /// rejected.
    pub(crate) fn parse(text: &str) -> Option<Self> {
        let text = text.trim();
        if text.is_empty() || !text.chars().all(|digit| digit.is_ascii_digit()) {
            return None;
        }
        text.parse::<u64>()
            .ok()
            .filter(|value| *value > 0)
            .map(Self)
    }
}

impl std::fmt::Display for GroupId {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{}", self.0)
    }
}

/// Name of the group a fresh model holds.
pub(crate) const DEFAULT_GROUP_NAME: &str = "Default";

/// Colour of a fresh group, RGBA 250/250/250/255 - a near-white member against the grey ground
/// grid.
pub(crate) const DEFAULT_GROUP_COLOR: [u8; 4] = [250, 250, 250, 255];

/// One group of the model: a name, a colour and the members that belong to it.
///
/// The record carries the colour as four bytes rather than an `egui::Color32`, so the domain
/// stays independent of the GUI library and the record stays trivially serializable for `io/`;
/// the viewport and the sheets turn it into a `Color32` where they draw it. The fourth byte is
/// the alpha factor, so a group paints its members as see-through as the user asked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Group {
    /// Unique id of the group.
    pub(crate) id: GroupId,
    /// Name the user gave it - unique in the model.
    pub(crate) name: String,
    /// Colour every member of the group is painted with, as `[r, g, b, a]`.
    pub(crate) color: [u8; 4],
    /// The section the members of the group are made of, or `None` while it has none.
    ///
    /// The section is a **model record** ([`super::Section`]), so a group keeps an id
    /// rather than a profile: editing or renaming a section reaches every group made of it,
    /// and the model refuses a group naming a section it does not hold.
    pub(crate) section: Option<SectionId>,
    /// The material the members of the group are made of, or `None` while it has none.
    ///
    /// A **model record** ([`super::Material`]) named by id for the same reason the section
    /// is: editing a material reaches every group made of it, and the model refuses a group
    /// naming a material it does not hold.
    pub(crate) material: Option<MaterialId>,
}

impl Group {
    /// A group with the given id, name and colour, with no section and no material yet.
    pub(crate) fn new(id: GroupId, name: String, color: [u8; 4]) -> Self {
        Self {
            id,
            name,
            color,
            section: None,
            material: None,
        }
    }

    /// The same group, made of `section` (or of none, when it is `None`).
    pub(crate) fn with_section(&self, section: Option<SectionId>) -> Self {
        Self {
            section,
            ..self.clone()
        }
    }

    /// The same group, made of `material` (or of none, when it is `None`).
    pub(crate) fn with_material(&self, material: Option<MaterialId>) -> Self {
        Self {
            material,
            ..self.clone()
        }
    }

    /// The same group, painted `color`.
    pub(crate) fn with_color(&self, color: [u8; 4]) -> Self {
        Self {
            color,
            ..self.clone()
        }
    }

    /// The same group, named `name`.
    pub(crate) fn with_name(&self, name: String) -> Self {
        Self {
            name,
            ..self.clone()
        }
    }

    /// Whether the group is named `name`.
    pub(crate) fn is_named(&self, name: &str) -> bool {
        self.name == name
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_id_is_the_bare_integer_the_command_line_uses() {
        let id = GroupId::new(12);
        assert_eq!(id.to_string(), "12");
        assert_eq!(id.get(), 12);
        assert_eq!(GroupId::parse("12"), Some(id));
        assert_eq!(GroupId::parse(" 4 "), Some(GroupId::new(4)));
    }

    #[test]
    fn ids_start_at_one_and_are_digits_only() {
        for text in ["0", "", " ", "-1", "1.5", "1a", "group", "1 2"] {
            assert_eq!(GroupId::parse(text), None, "{text:?} was accepted");
        }
    }

    #[test]
    fn a_group_holds_its_name_and_its_colour() {
        let group = Group::new(GroupId::new(2), "Walls".to_owned(), [1, 2, 3, 255]);
        assert_eq!(group.id, GroupId::new(2));
        assert_eq!(group.name, "Walls");
        assert_eq!(group.color, [1, 2, 3, 255]);
        assert!(group.is_named("Walls"));
        assert!(!group.is_named("walls"));
        // The default colour is the near-white one.
        assert_eq!(DEFAULT_GROUP_COLOR, [250, 250, 250, 255]);
        assert_eq!(DEFAULT_GROUP_NAME, "Default");
    }

    #[test]
    fn a_recolour_or_a_rename_keeps_the_identity() {
        let group = Group::new(GroupId::new(1), "Default".to_owned(), DEFAULT_GROUP_COLOR);
        let painted = group.with_color([0, 255, 0, 128]);
        assert_eq!(painted.id, group.id);
        assert_eq!(painted.name, group.name);
        assert_eq!(painted.color, [0, 255, 0, 128]);

        let renamed = painted.with_name("Ground".to_owned());
        assert_eq!(renamed.id, group.id);
        assert_eq!(renamed.name, "Ground");
        assert_eq!(renamed.color, [0, 255, 0, 128]);
    }
}
