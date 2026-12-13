//! The geometry cleaner: the passes that keep the model canonical after every change.
//!
//! The structure has four rules, and this module is their one implementation - a change keeps them
//! because it is *followed* by a run of the cleaner, not because every command remembers them:
//!
//! 1. **Two nodes on one point are one node.** The lower id keeps the point; the other's members are
//!    re-hung on it (`Beam::with_end`), a member that would join that node to itself goes, and the
//!    node is deleted.
//! 2. **Two members on the same pair of nodes are one member.** The ends are compared as a set, so
//!    `a -> b` and `b -> a` are the same member of the structure; the lower beam id stays.
//! 3. **A node that lies on a member is inserted into it.** `Beam::is_on_segment` decides (strictly
//!    inside, within [`ON_BEAM_TOLERANCE`], never on an end), and the member is replaced by its two
//!    halves in the same orientation - `split_member` in `builtin.rs`, the one cut the commands use.
//! 4. **Two members that cross get a node where they meet**, and both are cut there
//!    (`Beam::crossing`). The node is what a solver needs to carry a joint.
//!
//! A pass runs the four in that order and the passes repeat until one of them changes nothing,
//! because one rule can feed another: a merge re-hangs members and can turn them into a duplicate
//! (rule 2) or into a crossing (rule 4), and a crossing's new node can turn a third member into a
//! cut (rule 3). Termination is bounded twice: every cut and every merge consumes a defect without
//! creating one of the same kind, so the passes converge, and `MAX_PASSES` /
//! `MAX_FIXES_PER_PASS` cap the work even for a model that would not - a cap a model a user can
//! build never reaches.
//!
//! **The fixes travel with the change that caused them**: [`fold`] appends them to the command's
//! `ModelEdit` as one `Batch`, so one `undo` takes the action and its repairs back together, and the
//! history never holds a state the cleaner has not finished with.
//!
//! Cases that fall out of the four rules rather than needing one of their own: a collinear overlap is
//! cut at the nodes it touches (3) and the piece both members share then duplicates one of them (2);
//! a T-junction is a member ending on another (3); several members through one point share the node
//! the first crossing creates (4, then 3); a crossing at an end is a node that is already there (3);
//! a member collapsed onto one point by a merge goes with the merge (1).
//!
//! Deliberately **not** cleaned: a node no member uses (a point is a legitimate object of the
//! model), a member's orientation, and the ids - which are never reused.

use bevy::math::DVec3;

use super::builtin::{format_position, split_member};
use crate::app::settings::LengthUnit;
use crate::model::{Beam, BeamId, Model, ModelEdit, Node, NodeId, ON_BEAM_TOLERANCE};

/// How many passes the cleaner makes before it stops on a model that keeps producing defects.
///
/// Every pass spends a defect, so a model a user can build converges long before this; the cap is
/// what makes an endless loop impossible even for one that does not.
const MAX_PASSES: usize = 32;

/// How many fixes one rule may make in one pass.
///
/// A pass that reaches it ends and the next one carries on, so the total work stays bounded by
/// `MAX_PASSES * MAX_FIXES_PER_PASS` - far more than any model the application can hold.
const MAX_FIXES_PER_PASS: usize = 1024;

/// What one run of the cleaner found and fixed.
#[derive(Debug, Default)]
pub(super) struct Cleanup {
    /// The fixes, in the order they were made: the caller appends them to the change that made the
    /// model dirty, so one `undo` takes both back.
    pub(super) edits: Vec<ModelEdit>,
    /// The lines the fixes print, in the same order.
    pub(super) lines: Vec<String>,
    /// How many passes it took to leave the model clean, or `MAX_PASSES` when it gave up.
    pub(super) passes: usize,
}

/// The fixes that make `model` canonical, planned **without touching it**.
///
/// The plan is built on a scratch copy, so every rule sees the result of the one before it: a merge
/// that re-hangs a member can be caught as a duplicate in the same pass, and a node a crossing
/// creates can cut a third member in the same pass.
pub(super) fn clean(model: &Model, unit: LengthUnit) -> Cleanup {
    let mut scratch = model.clone();
    let mut cleanup = Cleanup::default();
    for pass in 1..=MAX_PASSES {
        cleanup.passes = pass;
        let merged = merge_coincident(&mut scratch, &mut cleanup, &mut Vec::new());
        let deduplicated = drop_duplicates(&mut scratch, &mut cleanup);
        let cut = cut_at_nodes(&mut scratch, &mut cleanup);
        let crossed = join_crossings(&mut scratch, &mut cleanup, unit);
        if !(merged || deduplicated || cut || crossed) {
            return cleanup;
        }
    }
    cleanup
        .lines
        .push(format!("geometry check stopped after {MAX_PASSES} passes"));
    cleanup
}

/// Folds the cleaner into one command's change: the fixes as one batch with it, and the lines.
///
/// `edit` is applied to a scratch copy first, because the cleaner must judge the model the command
/// leaves behind. A change the model refuses is handed back untouched - the dispatcher reports that
/// failure itself, and there is nothing to clean.
pub(super) fn fold(model: &Model, edit: ModelEdit, unit: LengthUnit) -> (ModelEdit, Vec<String>) {
    let mut scratch = model.clone();
    if scratch.apply(&edit).is_err() {
        return (edit, Vec::new());
    }
    let cleanup = clean(&scratch, unit);
    let lines = cleanup.lines;
    if cleanup.edits.is_empty() {
        return (edit, lines);
    }
    let mut edits = vec![edit];
    edits.extend(cleanup.edits);
    (ModelEdit::Batch(edits), lines)
}

/// Rule 1, over the whole model: every pair of coincident nodes is merged, `(gone, kept)` per merge.
///
/// The move of a selection runs it too - its label depends on which nodes it merged - so a move and
/// the automatic pass can never disagree about what a merge is.
pub(super) fn merge_coincident(
    model: &mut Model,
    cleanup: &mut Cleanup,
    merged: &mut Vec<(NodeId, NodeId)>,
) -> bool {
    let mut changed = false;
    for _ in 0..MAX_FIXES_PER_PASS {
        let Some((kept, gone)) = coincident_nodes(model) else {
            break;
        };
        let (edits, line) = merge_edits(model, kept, gone);
        if edits.is_empty() || !apply_all(model, cleanup, edits) {
            break;
        }
        cleanup.lines.push(line);
        merged.push((gone, kept));
        changed = true;
    }
    changed
}

/// The edits that merge `gone` into `kept`, with the line the merge prints.
///
/// The members of the node that goes are re-hung on the node that stays, keeping their ids and their
/// angles; one that would join the kept node to itself is deleted with it. The node goes last, so
/// every member naming it is already gone or re-hung when the model refuses a used node.
fn merge_edits(model: &Model, kept: NodeId, gone: NodeId) -> (Vec<ModelEdit>, String) {
    let mut edits = Vec::new();
    if let Some(doomed) = model.node(gone) {
        for beam in model.beams_of(gone) {
            let other = if beam.start == gone {
                beam.end
            } else {
                beam.start
            };
            if other == kept {
                edits.push(ModelEdit::RemoveBeam(beam.clone()));
            } else {
                edits.push(ModelEdit::UpdateBeam {
                    before: beam.clone(),
                    after: beam.with_end(gone, kept),
                });
            }
        }
        edits.push(ModelEdit::Remove(doomed.clone()));
    }
    (edits, format!("node {gone} merged into node {kept}"))
}

/// The first two nodes that stand on one point, the lower id first.
///
/// The model keeps one node per position - an endpoint that resolves to a node already there reuses
/// it - so a pair only appears when a node was **moved** onto another one, which is exactly what a
/// merge answers. The nodes are held in id order, so the first of the pair is the one that keeps the
/// point.
fn coincident_nodes(model: &Model) -> Option<(NodeId, NodeId)> {
    let nodes: Vec<&Node> = model.nodes().collect();
    for (index, first) in nodes.iter().enumerate() {
        for second in &nodes[index + 1..] {
            if first.position == second.position {
                return Some((first.id.min(second.id), first.id.max(second.id)));
            }
        }
    }
    None
}

/// Rule 2, over the whole model: a member on a pair of nodes that another member already joins is
/// deleted, the lower beam id staying.
fn drop_duplicates(model: &mut Model, cleanup: &mut Cleanup) -> bool {
    let mut changed = false;
    for _ in 0..MAX_FIXES_PER_PASS {
        let Some((kept, gone)) = duplicate_beams(model) else {
            break;
        };
        let Some(beam) = model.beam(gone).cloned() else {
            break;
        };
        let edit = ModelEdit::RemoveBeam(beam);
        if model.apply(&edit).is_err() {
            break;
        }
        cleanup.edits.push(edit);
        cleanup
            .lines
            .push(format!("beam {gone} deleted: it duplicates beam {kept}"));
        changed = true;
    }
    changed
}

/// The first pair of members that join the same two nodes, lower beam id first.
fn duplicate_beams(model: &Model) -> Option<(BeamId, BeamId)> {
    let beams: Vec<&Beam> = model.beams().collect();
    for (index, first) in beams.iter().enumerate() {
        for second in &beams[index + 1..] {
            if ends_of(first) == ends_of(second) {
                return Some((first.id, second.id));
            }
        }
    }
    None
}

/// The two ends of a member as one unordered pair - which is what makes `a -> b` and `b -> a` the
/// same member of the structure.
fn ends_of(beam: &Beam) -> (NodeId, NodeId) {
    (beam.start.min(beam.end), beam.start.max(beam.end))
}

/// Rule 3, over the whole model: every node that lies inside a member is inserted into it.
///
/// The scan repeats inside the pass because one cut can leave another node inside one of the halves,
/// and the pass only ends when no member has a node on it.
fn cut_at_nodes(model: &mut Model, cleanup: &mut Cleanup) -> bool {
    let mut changed = false;
    for _ in 0..MAX_FIXES_PER_PASS {
        let Some((beam, node)) = node_on_a_beam(model) else {
            break;
        };
        if !cut(model, cleanup, &beam, &node) {
            break;
        }
        changed = true;
    }
    changed
}

/// The first `(member, node)` pair where the node lies inside the member, in node then beam id order.
fn node_on_a_beam(model: &Model) -> Option<(Beam, Node)> {
    for node in model.nodes() {
        for beam in model.beams() {
            // A member's own ends are never inside it, and asking would only pay the tolerance.
            if beam.start == node.id || beam.end == node.id {
                continue;
            }
            let Some((start, end)) = model.beam_ends(beam) else {
                continue;
            };
            if Beam::is_on_segment(start, end, node.position) {
                return Some((beam.clone(), node.clone()));
            }
        }
    }
    None
}

/// Rule 4, over the whole model: two members that cross get the node where they meet, and are cut
/// there.
fn join_crossings(model: &mut Model, cleanup: &mut Cleanup, unit: LengthUnit) -> bool {
    let mut changed = false;
    for _ in 0..MAX_FIXES_PER_PASS {
        let Some((first, second, point)) = crossing_beams(model) else {
            break;
        };
        let node = Node::new(model.next_id(), point);
        let add = ModelEdit::Add(node.clone());
        if model.apply(&add).is_err() {
            break;
        }
        cleanup.edits.push(add);
        cleanup.lines.push(format!(
            "beams {first} and {second} cross: node {} added at {}",
            node.id,
            format_position(unit, node.position)
        ));
        for id in [first, second] {
            if let Some(beam) = model.beam(id).cloned() {
                cut(model, cleanup, &beam, &node);
            }
        }
        changed = true;
    }
    changed
}

/// The first pair of members that cross with no node at the point they meet, in id order.
fn crossing_beams(model: &Model) -> Option<(BeamId, BeamId, DVec3)> {
    let beams: Vec<&Beam> = model.beams().collect();
    for (index, first) in beams.iter().enumerate() {
        let Some((first_start, first_end)) = model.beam_ends(first) else {
            continue;
        };
        for second in &beams[index + 1..] {
            // Members that already share a node meet there, and that meeting is the node itself.
            if first.start == second.start
                || first.start == second.end
                || first.end == second.start
                || first.end == second.end
            {
                continue;
            }
            let Some((second_start, second_end)) = model.beam_ends(second) else {
                continue;
            };
            let Some(point) = Beam::crossing(first_start, first_end, second_start, second_end)
            else {
                continue;
            };
            // A node already standing there is rule 3's business: it cuts both members, and nothing
            // has to be created.
            if model
                .nodes()
                .any(|node| (node.position - point).length() <= ON_BEAM_TOLERANCE)
            {
                continue;
            }
            return Some((first.id, second.id, point));
        }
    }
    None
}

/// Cuts `beam` at `node`, recording the three edits and the line the cut prints.
///
/// The one cut of the application: a command that creates a node on a member and the cleaner use it,
/// so the two halves, their ids and their orientation are always the same thing.
fn cut(model: &mut Model, cleanup: &mut Cleanup, beam: &Beam, node: &Node) -> bool {
    let mut next_beam = model.next_beam_id().get();
    let (edits, line) = split_member(beam, node, &mut next_beam);
    if !apply_all(model, cleanup, edits) {
        return false;
    }
    cleanup.lines.push(line);
    true
}

/// Applies `edits` to `model` one by one, recording the ones that did - so the plan and the scratch
/// copy stay in step - and reports whether any of them applied.
fn apply_all(model: &mut Model, cleanup: &mut Cleanup, edits: Vec<ModelEdit>) -> bool {
    let mut applied = false;
    for edit in edits {
        if model.apply(&edit).is_ok() {
            cleanup.edits.push(edit);
            applied = true;
        }
    }
    applied
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A model holding one node per `(id, position)` pair.
    fn model_with(nodes: &[(u64, DVec3)]) -> Model {
        let mut model = Model::default();
        for (id, position) in nodes {
            model
                .apply(&ModelEdit::Add(Node::at(NodeId::new(*id), *position)))
                .expect("the id is free");
        }
        model
    }

    /// The same model with one more member, written directly - the commands keep the model
    /// canonical, so a test that wants a dirty one builds the records itself.
    fn with_beam(model: &Model, (id, start, end): (u64, u64, u64)) -> Model {
        let mut model = model.clone();
        model
            .apply(&ModelEdit::AddBeam(Beam::between(
                BeamId::new(id),
                NodeId::new(start),
                NodeId::new(end),
            )))
            .expect("both ends exist and differ");
        model
    }

    /// The cleaner's answer for a model measured in metres.
    fn clean_of(model: &Model) -> Cleanup {
        clean(model, LengthUnit::Meter)
    }

    /// `model` with every fix of `cleanup` applied.
    fn applied(model: &Model, cleanup: &Cleanup) -> Model {
        let mut next = model.clone();
        for edit in &cleanup.edits {
            next.apply(edit)
                .expect("the plan names records of the model");
        }
        next
    }

    /// The `(id, start, end)` of every member, in id order.
    fn ends(model: &Model) -> Vec<(u64, u64, u64)> {
        model
            .beams()
            .map(|beam| (beam.id.get(), beam.start.get(), beam.end.get()))
            .collect()
    }

    #[test]
    fn coincident_nodes_are_merged_into_the_lower_id() {
        // Nodes 2 and 3 stand on the same point, and each carries a member to node 1.
        let model = model_with(&[
            (1, DVec3::ZERO),
            (2, DVec3::new(1.0, 0.0, 0.0)),
            (3, DVec3::new(1.0, 0.0, 0.0)),
        ]);
        let model = with_beam(&with_beam(&model, (1, 1, 2)), (2, 3, 1));

        let cleanup = clean_of(&model);
        // The merge comes first, and it turns the re-hung member into a duplicate - rule 2 then
        // deletes the higher id, in the same run.
        assert_eq!(
            cleanup.lines,
            [
                "node 3 merged into node 2",
                "beam 2 deleted: it duplicates beam 1"
            ]
        );
        let fixed = applied(&model, &cleanup);
        assert!(fixed.node(NodeId::new(3)).is_none());
        assert_eq!(ends(&fixed), [(1, 1, 2)]);
    }

    #[test]
    fn a_member_that_duplicates_another_one_keeps_the_lower_id() {
        let model = model_with(&[(1, DVec3::ZERO), (2, DVec3::new(2.0, 0.0, 0.0))]);
        // The same two nodes, in the two directions: one member of the structure.
        let model = with_beam(&with_beam(&model, (1, 1, 2)), (2, 2, 1));

        let cleanup = clean_of(&model);
        assert_eq!(cleanup.lines, ["beam 2 deleted: it duplicates beam 1"]);
        assert_eq!(ends(&applied(&model, &cleanup)), [(1, 1, 2)]);
    }

    #[test]
    fn a_node_that_lies_on_a_member_is_inserted_into_it() {
        let model = model_with(&[
            (1, DVec3::ZERO),
            (2, DVec3::new(4.0, 0.0, 0.0)),
            (3, DVec3::new(1.0, 0.0, 0.0)),
        ]);
        let mut model = with_beam(&model, (1, 1, 2));
        // A turned member keeps its angle on both halves.
        let before = model.beam(BeamId::new(1)).expect("the member").clone();
        let turned = before.with_orientation(0.5);
        model
            .apply(&ModelEdit::UpdateBeam {
                before,
                after: turned,
            })
            .expect("the member exists");

        let cleanup = clean_of(&model);
        assert_eq!(cleanup.lines, ["beam 1 split into beams 2 and 3"]);
        let fixed = applied(&model, &cleanup);
        assert!(fixed.beam(BeamId::new(1)).is_none());
        assert_eq!(ends(&fixed), [(2, 1, 3), (3, 3, 2)]);
        assert!(
            fixed
                .beams()
                .all(|beam| (beam.orientation - 0.5).abs() < 1e-12)
        );
    }

    #[test]
    fn two_members_that_cross_get_the_node_where_they_meet() {
        let model = model_with(&[
            (1, DVec3::new(0.0, -1.0, 0.0)),
            (2, DVec3::new(0.0, 1.0, 0.0)),
            (3, DVec3::new(-1.0, 0.0, 0.0)),
            (4, DVec3::new(1.0, 0.0, 0.0)),
        ]);
        let model = with_beam(&with_beam(&model, (1, 1, 2)), (2, 3, 4));

        let cleanup = clean_of(&model);
        assert_eq!(
            cleanup.lines,
            [
                "beams 1 and 2 cross: node 5 added at (0, 0, 0)",
                "beam 1 split into beams 3 and 4",
                "beam 2 split into beams 5 and 6",
            ]
        );
        let fixed = applied(&model, &cleanup);
        assert_eq!(
            fixed
                .node(NodeId::new(5))
                .expect("the crossing's node")
                .position,
            DVec3::ZERO
        );
        // Both members end on the new node, on either side of it.
        assert_eq!(ends(&fixed), [(3, 1, 5), (4, 5, 2), (5, 3, 5), (6, 5, 4)]);
    }

    #[test]
    fn a_member_ending_on_another_one_cuts_it_without_a_new_node() {
        // Node 3 lies inside member 1 and is the start of member 2: a T-junction, which needs no
        // node of its own - the one that is there cuts the member it stands on.
        let model = model_with(&[
            (1, DVec3::ZERO),
            (2, DVec3::new(4.0, 0.0, 0.0)),
            (3, DVec3::new(2.0, 0.0, 0.0)),
            (4, DVec3::new(2.0, 2.0, 0.0)),
        ]);
        let model = with_beam(&with_beam(&model, (1, 1, 2)), (2, 3, 4));

        let cleanup = clean_of(&model);
        assert_eq!(cleanup.lines, ["beam 1 split into beams 3 and 4"]);
        let fixed = applied(&model, &cleanup);
        assert!(
            fixed.node(NodeId::new(5)).is_none(),
            "the node was already there"
        );
        assert_eq!(ends(&fixed), [(2, 3, 4), (3, 1, 3), (4, 3, 2)]);
    }

    #[test]
    fn a_collinear_overlap_is_cut_at_its_nodes_and_deduplicated() {
        // Member 1 spans 0..10 and member 2 spans 3..7 of the same line: rules 3 and 2 between them
        // leave three members that share the two nodes and cover the line once.
        let model = model_with(&[
            (1, DVec3::ZERO),
            (2, DVec3::new(10.0, 0.0, 0.0)),
            (3, DVec3::new(3.0, 0.0, 0.0)),
            (4, DVec3::new(7.0, 0.0, 0.0)),
        ]);
        let model = with_beam(&with_beam(&model, (1, 1, 2)), (2, 3, 4));

        let cleanup = clean_of(&model);
        assert_eq!(
            cleanup.lines,
            [
                "beam 1 split into beams 3 and 4",
                "beam 4 split into beams 5 and 6",
                "beam 5 deleted: it duplicates beam 2",
            ]
        );
        let fixed = applied(&model, &cleanup);
        assert_eq!(ends(&fixed), [(2, 3, 4), (3, 1, 3), (6, 4, 2)]);
        assert!(clean_of(&fixed).edits.is_empty());
    }

    #[test]
    fn a_model_already_canonical_needs_no_fix() {
        let model = model_with(&[(1, DVec3::ZERO), (2, DVec3::new(2.0, 0.0, 0.0))]);
        let model = with_beam(&model, (1, 1, 2));

        let cleanup = clean_of(&model);
        assert!(cleanup.edits.is_empty());
        assert!(cleanup.lines.is_empty());
        assert_eq!(cleanup.passes, 1);
        // ... and a cleaned model is clean: the rules add no defect of their own.
        assert!(clean_of(&applied(&model, &cleanup)).edits.is_empty());
    }

    #[test]
    fn several_members_through_one_point_share_the_node_of_the_crossing() {
        // Three members through the origin, and two of them duplicated: one run must leave the point
        // holding exactly one node, with every member cut there.
        let model = model_with(&[
            (1, DVec3::new(0.0, -1.0, 0.0)),
            (2, DVec3::new(0.0, 1.0, 0.0)),
            (3, DVec3::new(-1.0, 0.0, 0.0)),
            (4, DVec3::new(1.0, 0.0, 0.0)),
            (5, DVec3::new(-1.0, -1.0, 0.0)),
            (6, DVec3::new(1.0, 1.0, 0.0)),
        ]);
        let mut model = with_beam(&model, (1, 1, 2));
        for beam in [(2, 3, 4), (3, 5, 6), (4, 3, 4), (5, 1, 2)] {
            model = with_beam(&model, beam);
        }

        let cleanup = clean_of(&model);
        assert!(cleanup.passes < MAX_PASSES, "{} passes", cleanup.passes);
        assert!(
            !cleanup.lines.iter().any(|line| line.contains("stopped")),
            "{:?}",
            cleanup.lines
        );
        let fixed = applied(&model, &cleanup);
        // One node at the crossing, and every member ends on it.
        let crossing = fixed.node(NodeId::new(7)).expect("the crossing's node");
        assert_eq!(crossing.position, DVec3::ZERO);
        assert!(
            fixed
                .beams()
                .all(|beam| beam.start == NodeId::new(7) || beam.end == NodeId::new(7)),
            "{:?}",
            ends(&fixed)
        );
        // Nothing is left for a second run.
        assert!(clean_of(&fixed).edits.is_empty());
    }

    #[test]
    fn the_fixes_are_one_change_and_its_inverse_puts_everything_back() {
        let model = model_with(&[
            (1, DVec3::ZERO),
            (2, DVec3::new(1.0, 0.0, 0.0)),
            (3, DVec3::new(1.0, 0.0, 0.0)),
            (4, DVec3::new(3.0, -1.0, 0.0)),
            (5, DVec3::new(3.0, 1.0, 0.0)),
        ]);
        let mut model = with_beam(&model, (1, 1, 2));
        for beam in [(2, 3, 1), (3, 1, 4), (4, 1, 5)] {
            model = with_beam(&model, beam);
        }
        let cleanup = clean_of(&model);
        assert!(!cleanup.edits.is_empty());

        // The caller folds the plan into one batch: applying it and its inverse restores the model.
        let batch = ModelEdit::Batch(cleanup.edits.clone());
        let mut changed = model.clone();
        changed.apply(&batch).expect("the batch applies");
        assert_ne!(changed.nodes().count(), model.nodes().count());
        changed
            .apply(&batch.inverted())
            .expect("the inverse applies");
        assert_eq!(
            changed.nodes().collect::<Vec<_>>(),
            model.nodes().collect::<Vec<_>>()
        );
        assert_eq!(
            changed.beams().collect::<Vec<_>>(),
            model.beams().collect::<Vec<_>>()
        );
    }

    #[test]
    fn a_change_on_a_clean_model_is_left_exactly_as_it_is() {
        let model = model_with(&[(1, DVec3::ZERO), (2, DVec3::new(2.0, 0.0, 0.0))]);
        let edit = ModelEdit::AddBeam(Beam::between(
            BeamId::new(1),
            NodeId::new(1),
            NodeId::new(2),
        ));

        let (folded, lines) = fold(&model, edit.clone(), LengthUnit::Meter);
        assert_eq!(folded, edit, "a clean model keeps the change as it is");
        assert!(lines.is_empty());
    }

    #[test]
    fn a_change_that_makes_the_geometry_dirty_carries_its_fixes_in_one_batch() {
        // Nodes 2 and 3 stand on one point, and the change adds the member that duplicates the one
        // the merge will re-hang: the cleaner merges, re-hangs and deletes, in the same edit.
        let model = model_with(&[
            (1, DVec3::ZERO),
            (2, DVec3::new(2.0, 0.0, 0.0)),
            (3, DVec3::new(2.0, 0.0, 0.0)),
        ]);
        let model = with_beam(&model, (1, 1, 2));
        let edit = ModelEdit::AddBeam(Beam::between(
            BeamId::new(2),
            NodeId::new(3),
            NodeId::new(1),
        ));

        let (folded, lines) = fold(&model, edit, LengthUnit::Meter);
        let ModelEdit::Batch(edits) = &folded else {
            panic!("the fixes travel with the change: {folded:?}");
        };
        assert_eq!(
            edits.len(),
            1 + 2 + 1,
            "the change, the re-hung member, the removed node and the duplicate"
        );
        assert_eq!(
            lines,
            [
                "node 3 merged into node 2",
                "beam 2 deleted: it duplicates beam 1"
            ]
        );
        // The batch leaves the model canonical.
        let mut changed = model.clone();
        changed.apply(&folded).expect("the batch applies");
        assert!(clean_of(&changed).edits.is_empty());
        assert_eq!(ends(&changed), [(1, 1, 2)]);
    }
}
