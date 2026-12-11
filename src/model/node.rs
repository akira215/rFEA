//! The node record: one vertex of the structure.

use bevy::math::DVec3;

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
/// only (see [`super::units`]). The record carries no colour: every node is drawn
/// with the one colour of the display settings (`NodeDisplay`, `nodes color`), so
/// nodes can never disagree about how they look.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Node {
    /// Unique id of the node.
    pub(crate) id: NodeId,
    /// Coordinates of the node, in metres.
    pub(crate) position: DVec3,
}

impl Node {
    /// A node with the given id and position.
    pub(crate) fn new(id: NodeId, position: DVec3) -> Self {
        Self { id, position }
    }

    /// A node at `position`.
    ///
    /// Only the tests create a node directly: the application always goes through
    /// the command bus, which builds the record the model hands out an id for.
    #[cfg(test)]
    pub(crate) fn at(id: NodeId, position: DVec3) -> Self {
        Self::new(id, position)
    }

    /// The same node, moved to `position`.
    pub(crate) fn moved(&self, position: DVec3) -> Self {
        Self {
            position,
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
    fn a_new_node_holds_its_id_and_its_position() {
        let node = Node::at(NodeId::new(1), DVec3::new(1.0, 2.0, 3.0));
        assert_eq!(node.id, NodeId::new(1));
        assert_eq!(node.position, DVec3::new(1.0, 2.0, 3.0));
    }

    #[test]
    fn moving_a_node_keeps_its_identity() {
        let node = Node::at(NodeId::new(3), DVec3::ZERO);
        let moved = node.moved(DVec3::new(0.0, 0.0, 4.5));
        assert_eq!(moved.id, node.id);
        assert_eq!(moved.position, DVec3::new(0.0, 0.0, 4.5));
    }
}
