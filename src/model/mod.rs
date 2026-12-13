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
//! Only nodes and beams exist so far. Materials, sections, supports and loads arrive
//! as new [`ModelEdit`] variants beside the node and beam ones and as new maps beside
//! [`Model::nodes`] and [`Model::beams`].

mod beam;
mod edit;
mod node;
pub(crate) mod units;

use std::collections::BTreeMap;

use bevy::math::DVec3;
use bevy::prelude::*;

pub(crate) use beam::{Beam, BeamId, ON_BEAM_TOLERANCE};
pub(crate) use edit::ModelEdit;
pub(crate) use node::{Node, NodeId};

/// The structure being edited.
///
/// The model is **project** state: it is never written to the user settings file and
/// `io/` will save it with the project document. It starts empty on every launch
/// until that file exists.
#[derive(Resource, Debug, Clone)]
pub(crate) struct Model {
    /// Every node, ordered by id - the command list, the tool pane and the derived
    /// scene therefore iterate in the same, stable order.
    nodes: BTreeMap<NodeId, Node>,
    /// Every beam, ordered by id.
    beams: BTreeMap<BeamId, Beam>,
    /// Id the next node created by the user gets. Ids are never reused, so this only
    /// ever grows.
    next_id: u64,
    /// Id the next beam created by the user gets, under the same rule.
    next_beam_id: u64,
}

impl Default for Model {
    fn default() -> Self {
        Self {
            nodes: BTreeMap::new(),
            beams: BTreeMap::new(),
            next_id: 1,
            next_beam_id: 1,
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

    /// The node that sits exactly at `position`, if the model holds one.
    ///
    /// This is how an endpoint that is not yet a node is resolved: a beam created from
    /// two points reuses a node that is already there instead of stacking a second one
    /// on top of it, which is what keeps the ends truly connected.
    pub(crate) fn node_at(&self, position: DVec3) -> Option<&Node> {
        self.nodes.values().find(|node| node.position == position)
    }

    /// Every beam, in id order.
    pub(crate) fn beams(&self) -> impl Iterator<Item = &Beam> {
        self.beams.values()
    }

    /// The beam `id`, or `None` when the model has no such beam.
    pub(crate) fn beam(&self, id: BeamId) -> Option<&Beam> {
        self.beams.get(&id)
    }

    /// Every beam attached to node `node`, in id order.
    pub(crate) fn beams_of(&self, node: NodeId) -> impl Iterator<Item = &Beam> {
        self.beams
            .values()
            .filter(move |beam| beam.start == node || beam.end == node)
    }

    /// The positions of both ends of `beam`, in metres, or `None` while one is missing.
    ///
    /// The scene, the overlay and the picking all read a beam through this: a member
    /// carries ids, so its geometry is always where its nodes are.
    pub(crate) fn beam_ends(&self, beam: &Beam) -> Option<(DVec3, DVec3)> {
        let start = self.node(beam.start)?.position;
        let end = self.node(beam.end)?.position;
        Some((start, end))
    }

    /// Whether the model holds neither a node nor a beam.
    #[cfg(test)]
    pub(crate) fn is_empty(&self) -> bool {
        self.nodes.is_empty() && self.beams.is_empty()
    }

    /// The id the next node created by the user takes.
    pub(crate) fn next_id(&self) -> NodeId {
        NodeId::new(self.next_id)
    }

    /// The id the next beam created by the user takes.
    pub(crate) fn next_beam_id(&self) -> BeamId {
        BeamId::new(self.next_beam_id)
    }

    /// Applies `edit` to the model.
    ///
    /// This is the only way the model changes: the command handlers describe their
    /// change, the dispatcher applies it here and records the same edit on the undo
    /// history.
    ///
    /// # Errors
    ///
    /// [`ModelError`] when the edit names a record the model does not hold (or one it
    /// already holds, for an addition), when a node edit would rename it, or when a beam
    /// would end up with a missing or a duplicate end. A batch that fails part-way is
    /// rolled back before the error is returned, so the model never keeps half of it.
    /// A command validates against its own snapshot first, so an error reaching the user
    /// means the history and the model disagree; it is reported as a console line, never
    /// as a panic.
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
                // A beam always keeps two ends: a node that is one of them may not go
                // without its beams, so the edit that removes it names them too (the
                // command bus sends one batch).
                if self.beams_of(node.id).next().is_some() {
                    return Err(ModelError::NodeInUse(node.id));
                }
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
            ModelEdit::AddBeam(beam) => {
                if self.beams.contains_key(&beam.id) {
                    return Err(ModelError::BeamAlreadyExists(beam.id));
                }
                self.check_ends(beam)?;
                self.next_beam_id = self.next_beam_id.max(beam.id.get() + 1);
                self.beams.insert(beam.id, beam.clone());
            }
            ModelEdit::RemoveBeam(beam) => {
                if self.beams.remove(&beam.id).is_none() {
                    return Err(ModelError::BeamNotFound(beam.id));
                }
            }
            ModelEdit::UpdateBeam { before, after } => {
                if before.id != after.id {
                    return Err(ModelError::BeamRenamed(before.id));
                }
                if !self.beams.contains_key(&before.id) {
                    return Err(ModelError::BeamNotFound(before.id));
                }
                self.check_ends(after)?;
                self.beams.insert(after.id, after.clone());
            }
            ModelEdit::Batch(edits) => {
                for (index, edit) in edits.iter().enumerate() {
                    if let Err(error) = self.apply(edit) {
                        // All or nothing: the changes already made are taken back, so a
                        // failed batch leaves the model exactly as it found it.
                        for applied in edits.iter().take(index).rev() {
                            // An inverse of an applied edit cannot fail; if it ever did,
                            // the error below is the one the user has to see.
                            let _ = self.apply(&applied.inverted());
                        }
                        return Err(error);
                    }
                }
            }
        }
        Ok(())
    }

    /// Refuses a beam that names a node the model does not hold, or one that ends where
    /// it starts.
    fn check_ends(&self, beam: &Beam) -> Result<(), ModelError> {
        if beam.is_degenerate() {
            return Err(ModelError::DegenerateBeam(beam.id));
        }
        for end in [beam.start, beam.end] {
            if !self.nodes.contains_key(&end) {
                return Err(ModelError::NodeMissing(end));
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
    /// A beam names a node the model does not hold.
    #[error("node {0} does not exist, so the beam would have a loose end")]
    NodeMissing(NodeId),
    /// The edit names a beam the model does not hold.
    #[error("beam {0} does not exist")]
    BeamNotFound(BeamId),
    /// The edit adds a beam under an id that is already taken.
    #[error("beam {0} already exists")]
    BeamAlreadyExists(BeamId),
    /// The edit would move a beam to a different id.
    #[error("the edit renames beam {0}")]
    BeamRenamed(BeamId),
    /// Both ends of a beam name the same node.
    #[error("beam {0} would start and end at the same node")]
    DegenerateBeam(BeamId),
    /// A node is still the end of a beam, so removing it would leave a loose end.
    #[error("node {0} is still the end of a beam - delete the beam with it")]
    NodeInUse(NodeId),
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
        let moved = node.moved(position(4.0));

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

    /// A model holding nodes 1 and 2, at `x = 1` and `x = 2`.
    fn model_with_two_nodes() -> Model {
        let mut model = Model::default();
        for id in [1, 2] {
            model
                .apply(&ModelEdit::Add(Node::at(
                    NodeId::new(id),
                    position(id as f64),
                )))
                .unwrap();
        }
        model
    }

    /// A beam between nodes `start` and `end`, with an orientation of zero.
    fn beam(id: u64, start: u64, end: u64) -> Beam {
        Beam::between(BeamId::new(id), NodeId::new(start), NodeId::new(end))
    }

    #[test]
    fn a_beam_takes_the_next_beam_id_and_keeps_its_ends() {
        let mut model = model_with_two_nodes();
        assert_eq!(model.next_beam_id(), BeamId::new(1));
        let first = beam(1, 1, 2);
        model.apply(&ModelEdit::AddBeam(first.clone())).unwrap();

        assert_eq!(model.beam(BeamId::new(1)), Some(&first));
        assert_eq!(model.next_beam_id(), BeamId::new(2));
        assert_eq!(model.beams().count(), 1);
        // A model with a beam in it is not empty, even before its first node.
        assert!(!model.is_empty());
        assert!(Model::default().is_empty());
    }

    #[test]
    fn a_beam_must_name_two_existing_distinct_nodes() {
        let mut model = model_with_two_nodes();
        assert_eq!(
            model.apply(&ModelEdit::AddBeam(beam(1, 1, 9))),
            Err(ModelError::NodeMissing(NodeId::new(9)))
        );
        // One node cannot be both ends of a member.
        assert_eq!(
            model.apply(&ModelEdit::AddBeam(beam(2, 2, 2))),
            Err(ModelError::DegenerateBeam(BeamId::new(2)))
        );
        // A refused beam leaves no id behind.
        assert_eq!(model.next_beam_id(), BeamId::new(1));

        // An edit may not move a beam to a missing node either.
        model.apply(&ModelEdit::AddBeam(beam(1, 1, 2))).unwrap();
        assert_eq!(
            model.apply(&ModelEdit::UpdateBeam {
                before: beam(1, 1, 2),
                after: beam(1, 1, 9),
            }),
            Err(ModelError::NodeMissing(NodeId::new(9)))
        );
        assert_eq!(
            model.apply(&ModelEdit::UpdateBeam {
                before: beam(1, 1, 2),
                after: beam(3, 1, 2),
            }),
            Err(ModelError::BeamRenamed(BeamId::new(1)))
        );
        assert_eq!(
            model.apply(&ModelEdit::RemoveBeam(beam(5, 1, 2))),
            Err(ModelError::BeamNotFound(BeamId::new(5)))
        );
    }

    #[test]
    fn a_node_that_is_the_end_of_a_beam_may_not_be_removed_alone() {
        let mut model = model_with_two_nodes();
        model.apply(&ModelEdit::AddBeam(beam(1, 1, 2))).unwrap();
        let node = model.node(NodeId::new(1)).unwrap().clone();

        // Removing the node on its own would leave the beam hanging.
        assert_eq!(
            model.apply(&ModelEdit::Remove(node.clone())),
            Err(ModelError::NodeInUse(NodeId::new(1)))
        );
        // With the beam, it goes - as one batch, and one inverse puts both back.
        let edit = ModelEdit::Batch(vec![
            ModelEdit::RemoveBeam(beam(1, 1, 2)),
            ModelEdit::Remove(node.clone()),
        ]);
        model.apply(&edit).unwrap();
        assert_eq!(model.node(NodeId::new(1)), None);
        assert_eq!(model.beams().count(), 0);

        model.apply(&edit.inverted()).unwrap();
        assert_eq!(model.node(NodeId::new(1)), Some(&node));
        assert_eq!(model.beam(BeamId::new(1)), Some(&beam(1, 1, 2)));
    }

    #[test]
    fn a_batch_applies_in_order_and_a_failure_rolls_it_back() {
        let mut model = model_with_two_nodes();
        // One action: a node and the beam that connects it to node 1.
        let edit = ModelEdit::Batch(vec![
            ModelEdit::Add(Node::at(NodeId::new(3), position(3.0))),
            ModelEdit::AddBeam(beam(1, 1, 3)),
        ]);
        model.apply(&edit).unwrap();
        assert_eq!(model.nodes().count(), 3);
        assert_eq!(model.beam(BeamId::new(1)), Some(&beam(1, 1, 3)));

        // A batch that fails part-way changes nothing at all.
        let before: Vec<Node> = model.nodes().cloned().collect();
        let failing = ModelEdit::Batch(vec![
            ModelEdit::Add(Node::at(NodeId::new(4), position(4.0))),
            ModelEdit::AddBeam(beam(2, 4, 9)),
        ]);
        assert_eq!(
            model.apply(&failing),
            Err(ModelError::NodeMissing(NodeId::new(9)))
        );
        let after: Vec<Node> = model.nodes().cloned().collect();
        assert_eq!(before, after, "the failed batch left a node behind");
        assert_eq!(model.beam(BeamId::new(2)), None);
    }

    #[test]
    fn node_at_finds_the_node_that_sits_exactly_there() {
        let model = model_with_two_nodes();
        assert_eq!(
            model.node_at(position(2.0)).map(|node| node.id),
            Some(NodeId::new(2))
        );
        assert_eq!(model.node_at(position(2.5)), None);
    }

    #[test]
    fn beams_of_lists_the_members_of_a_node() {
        let mut model = model_with_two_nodes();
        model.apply(&ModelEdit::AddBeam(beam(1, 1, 2))).unwrap();
        let ids = |node: u64| -> Vec<u64> {
            model
                .beams_of(NodeId::new(node))
                .map(|beam| beam.id.get())
                .collect()
        };
        assert_eq!(ids(1), [1]);
        assert_eq!(ids(2), [1]);
        assert!(ids(7).is_empty());
    }
}
