//! The node record: one vertex of the structure.

use bevy::math::DVec3;
use bevy_egui::egui::Color32;

/// Colour a node is created with when the command does not name one.
///
/// Amber: it reads against the grey ground grid and the default background
/// gradient without competing with the red `X` / green `Y` axis lines.
pub(crate) const NODE_COLOR: Color32 = Color32::from_rgb(0xF2, 0xA0, 0x1E);

/// Identifier of a node.
///
/// Ids are attributed by the model itself ([`super::Model::next_id`]) and are
/// **never reused**: deleting a node leaves its number unused for the rest of the
/// project, so a member, support or load can never end up pointing at a node that
/// was deleted while another one was created under the same name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) struct NodeId(u64);

impl NodeId {
    /// The id `value` stands for.
    pub(crate) fn new(value: u64) -> Self {
        Self(value)
    }

    /// The number, exactly as it is typed on the command line.
    pub(crate) fn get(self) -> u64 {
        self.0
    }

    /// Parses the bare integer a command names a node with.
    ///
    /// Ids start at one, so `0`, an empty argument and anything that is not a run
    /// of digits are rejected.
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

impl std::fmt::Display for NodeId {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{}", self.0)
    }
}

/// One node of the model: a vertex of the structure.
///
/// The position is SI metres in `f64`, like every length the model stores; the
/// display unit of the project is applied at the command line and in the tool bar
/// only (see [`super::units`]). The colour is the node's own - the derived scene
/// paints the node marker with it - and it uses the same `#rrggbb` syntax as every
/// other colour of the application.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Node {
    /// Unique id of the node.
    pub(crate) id: NodeId,
    /// Coordinates of the node, in metres.
    pub(crate) position: DVec3,
    /// Colour the node is drawn with.
    pub(crate) color: Color32,
}

impl Node {
    /// A node with the given id, position and colour.
    pub(crate) fn new(id: NodeId, position: DVec3, color: Color32) -> Self {
        Self {
            id,
            position,
            color,
        }
    }

    /// A node at `position`, in the default colour.
    ///
    /// Only the tests create a node directly: the application always goes through
    /// the command bus, which builds the record the model hands out an id for.
    #[cfg(test)]
    pub(crate) fn at(id: NodeId, position: DVec3) -> Self {
        Self::new(id, position, NODE_COLOR)
    }

    /// The same node, moved to `position`.
    pub(crate) fn moved(&self, position: DVec3) -> Self {
        Self {
            position,
            ..self.clone()
        }
    }

    /// The same node, painted `color`.
    pub(crate) fn painted(&self, color: Color32) -> Self {
        Self {
            color,
            ..self.clone()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_id_is_the_bare_integer_the_command_line_uses() {
        let id = NodeId::new(12);
        assert_eq!(id.to_string(), "12");
        assert_eq!(id.get(), 12);
        assert_eq!(NodeId::parse("12"), Some(id));
        assert_eq!(NodeId::parse(" 7 "), Some(NodeId::new(7)));
    }

    #[test]
    fn ids_start_at_one_and_are_digits_only() {
        for text in ["0", "", " ", "-1", "1.5", "1a", "one", "1 2"] {
            assert_eq!(NodeId::parse(text), None, "{text:?} was accepted");
        }
    }

    #[test]
    fn ids_order_by_their_number() {
        let mut ids = [NodeId::new(10), NodeId::new(2), NodeId::new(1)];
        ids.sort();
        assert_eq!(ids, [NodeId::new(1), NodeId::new(2), NodeId::new(10)]);
    }

    #[test]
    fn a_new_node_takes_the_default_colour() {
        let node = Node::at(NodeId::new(1), DVec3::new(1.0, 2.0, 3.0));
        assert_eq!(node.color, NODE_COLOR);
        assert_eq!(node.position, DVec3::new(1.0, 2.0, 3.0));
    }

    #[test]
    fn moving_and_painting_keep_the_identity_of_the_node() {
        let node = Node::at(NodeId::new(3), DVec3::ZERO);
        let moved = node.moved(DVec3::new(0.0, 0.0, 4.5));
        assert_eq!(moved.id, node.id);
        assert_eq!(moved.color, node.color);
        assert_eq!(moved.position, DVec3::new(0.0, 0.0, 4.5));

        let painted = node.painted(Color32::from_rgb(0x11, 0x22, 0x33));
        assert_eq!(painted.id, node.id);
        assert_eq!(painted.position, node.position);
        assert_eq!(painted.color, Color32::from_rgb(0x11, 0x22, 0x33));
    }
}
