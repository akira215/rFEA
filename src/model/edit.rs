//! The reversible change vocabulary of the model.
//!
//! Every change a command makes is described as a [`ModelEdit`] instead of being
//! written into the model directly: [`super::Model::apply`] applies it, and
//! [`ModelEdit::inverted`] produces the edit that undoes it. That is what makes the
//! undo history exact - one model change is one entry carrying the change itself, so
//! `undo` and `redo` replay edits instead of trying to reconstruct state.

use super::Node;

/// One reversible change to the model.
///
/// The variants carry the whole record they touch rather than just its id, so an
/// edit can be replayed from any state: undoing an addition removes the node it
/// added, undoing a deletion puts the node back exactly as it was, and undoing an
/// update swaps its two ends.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum ModelEdit {
    /// A node was created.
    Add(Node),
    /// A node was deleted.
    Remove(Node),
    /// A node was moved or painted.
    Update {
        /// The node as it was before the change.
        before: Node,
        /// The node as it is after the change.
        after: Node,
    },
}

impl ModelEdit {
    /// The change that takes this edit back.
    ///
    /// Inverting twice returns an edit equal to the original one, which is what
    /// keeps `undo` and `redo` stepping through the same history.
    pub(crate) fn inverted(&self) -> Self {
        match self {
            Self::Add(node) => Self::Remove(node.clone()),
            Self::Remove(node) => Self::Add(node.clone()),
            Self::Update { before, after } => Self::Update {
                before: after.clone(),
                after: before.clone(),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use bevy::math::DVec3;
    use bevy_egui::egui::Color32;

    use super::super::NodeId;
    use super::*;

    fn node(id: u64) -> Node {
        Node::at(NodeId::new(id), DVec3::new(1.0, 2.0, 0.0))
    }

    #[test]
    fn inverting_twice_returns_the_original_edit() {
        let before = node(1);
        let after = before.moved(DVec3::new(3.0, 3.0, 0.0));
        let edits = [
            ModelEdit::Add(node(1)),
            ModelEdit::Remove(node(2)),
            ModelEdit::Update { before, after },
        ];
        for edit in edits {
            let twice = edit.inverted().inverted();
            // For the update variant the two ends are swapped, so the round trip is
            // name-for-name equal - `PartialEq` compares the contents.
            assert_eq!(twice, edit);
        }
        // ... and one inversion swaps the two ends of an update.
        let before = node(4);
        let after = before.painted(Color32::from_rgb(1, 2, 3));
        match (ModelEdit::Update {
            before: before.clone(),
            after: after.clone(),
        })
        .inverted()
        {
            ModelEdit::Update {
                before: first,
                after: second,
            } => {
                assert_eq!(first, after);
                assert_eq!(second, before);
            }
            other => panic!("unexpected inverse {other:?}"),
        }
    }

    #[test]
    fn an_addition_inverts_to_a_deletion_of_the_same_node() {
        let node = node(5);
        assert_eq!(
            ModelEdit::Add(node.clone()).inverted(),
            ModelEdit::Remove(node.clone())
        );
        assert_eq!(
            ModelEdit::Remove(node.clone()).inverted(),
            ModelEdit::Add(node)
        );
    }
}
