//! Domain model of the structure: the single source of truth of the geometry.
//!
//! The model lives in one resource ([`Model`]) and the scene is *derived* from it
//! (`crate::viewport::nodes`), never the other way round: no ECS transform is
//! authoritative geometry. Every change goes through [`Model::apply`], which takes a
//! [`ModelEdit`] - the reversible vocabulary the command bus records on the undo
//! history (`crate::command::history`), so one model change is one stack entry and
//! `undo` always has an exact inverse to apply.
//!
//! Coordinates are SI metres in `f64` ([`DVec3`]): the solver that will consume this
//! model needs the precision, and the project's display unit is applied at the
//! command line and in the tool bar only (see [`units`]).
//!
//! Only nodes exist so far. Members, materials, sections, supports and loads arrive
//! as new [`ModelEdit`] variants beside the node ones and as new maps beside
//! [`Model::nodes`].

mod edit;
mod node;
pub(crate) mod units;

use std::collections::BTreeMap;

use bevy::prelude::*;

pub(crate) use edit::ModelEdit;
pub(crate) use node::{NODE_COLOR, Node, NodeId};

/// The structure being edited.
///
/// The model is **project** state: it is never written to the user settings file and
/// `io/` will save it with the project document. It starts empty on every launch
/// until that file exists.
#[derive(Resource, Debug)]
pub(crate) struct Model {
    /// Every node, ordered by id - the command list, the tool pane and the derived
    /// scene therefore iterate in the same, stable order.
    nodes: BTreeMap<NodeId, Node>,
    /// Id the next node created by the user gets. Ids are never reused, so this only
    /// ever grows.
    next_id: u64,
}

impl Default for Model {
    fn default() -> Self {
        Self {
            nodes: BTreeMap::new(),
            next_id: 1,
        }
    }
}

impl Model {
    /// Every node, in id order.
    pub(crate) fn nodes(&self) -> impl Iterator<Item = &Node> {
        self.nodes.values()
    }

    /// The node `id`, or `None` when the model has no such node.
    pub(crate) fn node(&self, id: NodeId) -> Option<&Node> {
        self.nodes.get(&id)
    }

    /// Whether the model holds no node at all.
    pub(crate) fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    /// The id the next node created by the user takes.
    pub(crate) fn next_id(&self) -> NodeId {
        NodeId::new(self.next_id)
    }

    /// Applies `edit` to the model.
    ///
    /// This is the only way the model changes: the command handlers describe their
    /// change, the dispatcher applies it here and records the same edit on the undo
    /// history.
    ///
    /// # Errors
    ///
    /// [`ModelError`] when the edit names a node the model does not hold (or one it
    /// already holds, for an addition). A command validates against its own snapshot
    /// first, so an error reaching the user means the history and the model disagree;
    /// it is reported as a console line, never as a panic.
    pub(crate) fn apply(&mut self, edit: &ModelEdit) -> Result<(), ModelError> {
        match edit {
            ModelEdit::Add(node) => {
                if self.nodes.contains_key(&node.id) {
                    return Err(ModelError::AlreadyExists(node.id));
                }
                // A replayed addition keeps the id it was created with, and the
                // counter only moves forward: an undone addition leaves its number
                // unused for good.
                self.next_id = self.next_id.max(node.id.get() + 1);
                self.nodes.insert(node.id, node.clone());
            }
            ModelEdit::Remove(node) => {
                if self.nodes.remove(&node.id).is_none() {
                    return Err(ModelError::NotFound(node.id));
                }
            }
            ModelEdit::Update { before, after } => {
                if before.id != after.id {
                    return Err(ModelError::Renamed(before.id));
                }
                if !self.nodes.contains_key(&before.id) {
                    return Err(ModelError::NotFound(before.id));
                }
                self.nodes.insert(after.id, after.clone());
            }
        }
        Ok(())
    }
}

/// Why a [`ModelEdit`] could not be applied.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub(crate) enum ModelError {
    /// The edit names a node the model does not hold.
    #[error("node {0} does not exist")]
    NotFound(NodeId),
    /// The edit adds a node under an id that is already taken.
    #[error("node {0} already exists")]
    AlreadyExists(NodeId),
    /// The edit would move a node to a different id.
    #[error("the edit renames node {0}")]
    Renamed(NodeId),
}

/// Registers the domain model.
///
/// One resource and no systems: the scene derived from it belongs to the viewport,
/// and the changes belong to the command bus.
pub struct ModelPlugin;

impl Plugin for ModelPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Model>();
    }
}

#[cfg(test)]
mod tests {
    use bevy::math::DVec3;
    use bevy_egui::egui::Color32;

    use super::*;

    fn position(x: f64) -> DVec3 {
        DVec3::new(x, 0.0, 0.0)
    }

    #[test]
    fn an_empty_model_hands_out_the_first_id_and_holds_nothing() {
        let model = Model::default();
        assert!(model.is_empty());
        assert_eq!(model.next_id(), NodeId::new(1));
        assert_eq!(model.nodes().count(), 0);
        assert_eq!(model.node(NodeId::new(1)), None);
    }

    #[test]
    fn adding_a_node_takes_the_next_id_and_moves_it_on() {
        let mut model = Model::default();
        let first = Node::at(model.next_id(), position(1.0));
        model.apply(&ModelEdit::Add(first.clone())).unwrap();
        assert_eq!(model.next_id(), NodeId::new(2));
        assert_eq!(model.node(NodeId::new(1)), Some(&first));

        let second = Node::at(model.next_id(), position(2.0));
        model.apply(&ModelEdit::Add(second.clone())).unwrap();
        assert_eq!(model.nodes().count(), 2);
        assert_eq!(model.next_id(), NodeId::new(3));
    }

    #[test]
    fn nodes_come_out_in_id_order() {
        let mut model = Model::default();
        for id in [3, 1, 2] {
            model
                .apply(&ModelEdit::Add(Node::at(
                    NodeId::new(id),
                    position(id as f64),
                )))
                .unwrap();
        }
        let ids: Vec<u64> = model.nodes().map(|node| node.id.get()).collect();
        assert_eq!(ids, [1, 2, 3]);
    }

    #[test]
    fn an_edit_and_its_inverse_restore_the_model_exactly() {
        let mut model = Model::default();
        let node = Node::at(NodeId::new(1), position(1.0));
        model.apply(&ModelEdit::Add(node.clone())).unwrap();
        let moved = node
            .moved(position(4.0))
            .painted(Color32::from_rgb(9, 8, 7));

        for edit in [
            ModelEdit::Update {
                before: node.clone(),
                after: moved.clone(),
            },
            ModelEdit::Add(Node::at(NodeId::new(2), position(2.0))),
            ModelEdit::Remove(node.clone()),
        ] {
            let before: Vec<Node> = model.nodes().cloned().collect();
            model.apply(&edit).unwrap();
            model.apply(&edit.inverted()).unwrap();
            let after: Vec<Node> = model.nodes().cloned().collect();
            assert_eq!(before, after, "{edit:?} was not undone exactly");
        }
    }

    #[test]
    fn a_replayed_addition_keeps_its_id_and_never_rewinds_the_counter() {
        let mut model = Model::default();
        let node = Node::at(NodeId::new(1), position(1.0));
        model.apply(&ModelEdit::Add(node.clone())).unwrap();
        // Undo the addition, then create a node: the id that was used is gone for
        // good, so a replayed addition keeps its own number instead of taking the
        // one the new node got.
        model.apply(&ModelEdit::Remove(node.clone())).unwrap();
        let fresh = Node::at(model.next_id(), position(2.0));
        model.apply(&ModelEdit::Add(fresh)).unwrap();
        assert_eq!(model.next_id(), NodeId::new(3));
        model.apply(&ModelEdit::Add(node.clone())).unwrap();
        assert_eq!(model.node(NodeId::new(1)), Some(&node));
        assert_eq!(model.next_id(), NodeId::new(3));
    }

    #[test]
    fn edits_that_do_not_match_the_model_are_refused() {
        let mut model = Model::default();
        let node = Node::at(NodeId::new(1), position(1.0));
        assert_eq!(
            model.apply(&ModelEdit::Remove(node.clone())),
            Err(ModelError::NotFound(NodeId::new(1)))
        );
        assert_eq!(
            model.apply(&ModelEdit::Update {
                before: node.clone(),
                after: node.moved(position(2.0)),
            }),
            Err(ModelError::NotFound(NodeId::new(1)))
        );
        model.apply(&ModelEdit::Add(node.clone())).unwrap();
        assert_eq!(
            model.apply(&ModelEdit::Add(node.clone())),
            Err(ModelError::AlreadyExists(NodeId::new(1)))
        );
        // An update cannot move a node to another id.
        assert_eq!(
            model.apply(&ModelEdit::Update {
                before: node.clone(),
                after: Node::at(NodeId::new(2), position(2.0)),
            }),
            Err(ModelError::Renamed(NodeId::new(1)))
        );
    }
}
