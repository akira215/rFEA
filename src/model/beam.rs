//! The beam record: one straight member connecting two nodes.
//!
//! A beam is **always** attached: [`Beam::start`] and [`Beam::end`] name nodes the
//! model holds, and the model refuses a beam whose ends are missing
//! ([`super::Model::apply`]), so a member can never float. Deleting a node takes its
//! beams with it, in the same edit, which is what keeps that invariant true without a
//! second place having to remember it.
//!
//! A beam carries a direction (`start` -> `end`, which is what makes its local gizmo
//! meaningful) and an **orientation angle**: the rotation of its local reference axis
//! about its own axis, measured from the horizontal. The sections that will hang off it
//! are positioned by that angle, so the convention is pinned by a test rather than left
//! to a comment.
//!
//! It also names the **group** it belongs to ([`super::group`]), and the group is what
//! paints it: a member carries no colour of its own, so the 3D view and every sheet read the
//! colour of the group.

use bevy::math::{DQuat, DVec3};

use super::{GroupId, NodeId};

/// Identifier of a beam.
///
/// Like [`NodeId`], the number is attributed by the model ([`super::Model::next_beam_id`])
/// and is **never reused**: deleting a beam leaves its number unused for the rest of the
/// project, so a load, a support or a result can never end up pointing at a member that
/// was deleted while another one took its name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) struct BeamId(u64);

impl BeamId {
    /// The id `value` stands for.
    pub(crate) fn new(value: u64) -> Self {
        Self(value)
    }

    /// The number, exactly as it is typed on the command line.
    pub(crate) fn get(self) -> u64 {
        self.0
    }

    /// Parses the bare integer a command names a beam with.
    ///
    /// Ids start at one, so `0`, an empty argument and anything that is not a run of
    /// digits are rejected.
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

impl std::fmt::Display for BeamId {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{}", self.0)
    }
}

/// One beam of the model: a straight member between two nodes.
///
/// The two ends are **ids**, never positions: moving a node moves every beam attached to
/// it, and an end can never drift away from the node it belongs to.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Beam {
    /// Unique id of the beam.
    pub(crate) id: BeamId,
    /// The node the beam starts at - the origin of its local gizmo.
    pub(crate) start: NodeId,
    /// The node the beam ends at.
    pub(crate) end: NodeId,
    /// Rotation of the local reference axis about the beam axis, in radians, measured
    /// from the horizontal and positive looking from [`Self::start`] towards
    /// [`Self::end`].
    pub(crate) orientation: f64,
    /// The group the member belongs to - the record whose colour paints it.
    ///
    /// The model refuses a beam whose group it does not hold, exactly like it refuses one
    /// whose ends are missing, so a member always has a group to take its colour from.
    pub(crate) group: GroupId,
}

impl Beam {
    /// A beam with the given id, ends, orientation and group.
    pub(crate) fn new(
        id: BeamId,
        start: NodeId,
        end: NodeId,
        orientation: f64,
        group: GroupId,
    ) -> Self {
        Self {
            id,
            start,
            end,
            orientation,
            group,
        }
    }

    /// A beam between `start` and `end` with an orientation of zero (its local reference
    /// axis horizontal) in the default group.
    ///
    /// Only the tests build a beam directly: the application goes through the command bus,
    /// which builds the record the model hands out an id for.
    #[cfg(test)]
    pub(crate) fn between(id: BeamId, start: NodeId, end: NodeId) -> Self {
        Self::new(id, start, end, 0.0, GroupId::new(1))
    }

    /// The same beam, turned to `orientation` radians.
    pub(crate) fn with_orientation(&self, orientation: f64) -> Self {
        Self {
            orientation,
            ..self.clone()
        }
    }

    /// The same beam, in `group`.
    pub(crate) fn with_group(&self, group: GroupId) -> Self {
        Self {
            group,
            ..self.clone()
        }
    }

    /// The same beam with the end `from` moved to `to`, keeping its id, its other end and its
    /// orientation.
    ///
    /// This is the record change behind a merge: when a node lands on another one the rejected
    /// node's members are re-hung on the node that keeps the point, so the member keeps its
    /// identity and its angle and only the end that moved changes.
    pub(crate) fn with_end(&self, from: NodeId, to: NodeId) -> Self {
        Self {
            start: if self.start == from { to } else { self.start },
            end: if self.end == from { to } else { self.end },
            ..self.clone()
        }
    }

    /// Whether both ends name the same node, which no beam may do.
    pub(crate) fn is_degenerate(&self) -> bool {
        self.start == self.end
    }

    /// The unit direction from `start` towards `end`, or `None` while the ends coincide.
    pub(crate) fn axis(start: DVec3, end: DVec3) -> Option<DVec3> {
        let axis = end - start;
        let length = axis.length();
        (length > 0.0).then(|| axis / length)
    }

    /// The point of a member running from `start` to `end` that lies `distance` metres from its
    /// start, or `None` while the two ends coincide (a member with no direction has no point).
    ///
    /// A distance past either end is **not** refused here: the middle snapping asks for half the
    /// length, and the beam snapping's `From start` field asks for whatever the user typed - which
    /// [`BeamSnap::point_at`](crate::app::settings::BeamSnap::point_at) validates against the two
    /// ends before it comes here.
    pub(crate) fn point_at(start: DVec3, end: DVec3, distance: f64) -> Option<DVec3> {
        Some(start + Self::axis(start, end)? * distance)
    }

    /// The point halfway between the two ends of a member running from `start` to `end`.
    ///
    /// The special case of [`Self::point_at`] that the middle snapping (`snap middle`) captures:
    /// half the member's length from its start. One implementation for the two halves of the same
    /// answer - the middle snapping captures it and the split test recognises it - so a node the
    /// magnet placed on a member always cuts that member exactly where the magnet said it would.
    pub(crate) fn middle(start: DVec3, end: DVec3) -> DVec3 {
        let half = (end - start).length() * 0.5;
        Self::point_at(start, end, half).unwrap_or(start)
    }

    /// Whether `point` lies **on** the member running from `start` to `end`, strictly between
    /// its two ends - which is what a node created there cuts the member in two at.
    ///
    /// A point within [`ON_BEAM_TOLERANCE`] of either end is not interior: a member already
    /// ends on a node there. A member whose two ends coincide has no inside at all.
    pub(crate) fn is_on_segment(start: DVec3, end: DVec3, point: DVec3) -> bool {
        let along = end - start;
        let length_squared = along.length_squared();
        if length_squared <= f64::EPSILON || !length_squared.is_finite() {
            return false;
        }
        // Strictly between the ends: a point before the start or past the end belongs to that
        // end's node (or to nothing), never to the member's inside.
        let offset = point - start;
        let fraction = offset.dot(along) / length_squared;
        if !(fraction > 0.0 && fraction < 1.0) {
            return false;
        }
        // The distance to the member's line is what is left across it once the projection on
        // the axis is taken away.
        let closest = start + along * fraction;
        if (point - closest).length() > ON_BEAM_TOLERANCE {
            return false;
        }
        // A point sitting on an end belongs to that node, not to the member either.
        (point - start).length() > ON_BEAM_TOLERANCE && (point - end).length() > ON_BEAM_TOLERANCE
    }

    /// The point two members cross at, when their interiors meet and neither end is involved.
    ///
    /// Two straight segments meet in at most one point, and this answers it only when that point is
    /// **strictly inside** both - an end is a node that is already there, and the "a node lies on a
    /// member" rule cuts that member at it - and when the two are not parallel: collinear members
    /// share a whole stretch, which the same node rule resolves piece by piece.
    ///
    /// The answer is halfway between the two points the two lines come closest at, so neither member
    /// is bent by more than half the tolerance they were matched within ([`ON_BEAM_TOLERANCE`]).
    pub(crate) fn crossing(a1: DVec3, a2: DVec3, b1: DVec3, b2: DVec3) -> Option<DVec3> {
        let first = a2 - a1;
        let second = b2 - b1;
        let first_length = first.length();
        let second_length = second.length();
        // A member collapsed to a point has no inside, and one with no direction has no single
        // closest point to its line.
        if first_length <= ON_BEAM_TOLERANCE || second_length <= ON_BEAM_TOLERANCE {
            return None;
        }
        // Parallel lines have no single crossing (they either never meet or share every point).
        if first.cross(second).length() <= CROSSING_SINE * first_length * second_length {
            return None;
        }
        // The parameters of the closest points, from the two-line least-squares solution.
        let offset = a1 - b1;
        let along_first_squared = first.dot(first);
        let mixed = first.dot(second);
        let along_second_squared = second.dot(second);
        let first_offset = first.dot(offset);
        let second_offset = second.dot(offset);
        let denominator = along_first_squared * along_second_squared - mixed * mixed;
        if denominator <= 0.0 || !denominator.is_finite() {
            return None;
        }
        let along_first =
            (mixed * second_offset - along_second_squared * first_offset) / denominator;
        let along_second =
            (along_first_squared * second_offset - mixed * first_offset) / denominator;
        // Strictly inside both, and at least the tolerance away from either end - a crossing on an
        // end is a node that is already there.
        let interior = |along: f64, length: f64| {
            along > 0.0
                && along < 1.0
                && along * length > ON_BEAM_TOLERANCE
                && (1.0 - along) * length > ON_BEAM_TOLERANCE
        };
        if !interior(along_first, first_length) || !interior(along_second, second_length) {
            return None;
        }
        let on_first = a1 + first * along_first;
        let on_second = b1 + second * along_second;
        if (on_first - on_second).length() > ON_BEAM_TOLERANCE {
            return None;
        }
        Some((on_first + on_second) * 0.5)
    }

    /// The direction the section's local reference axis points at, for a beam running
    /// along `axis`.
    ///
    /// The angle is a rotation **about the beam's own axis**, so it turns the section
    /// without moving the member: at zero the reference axis is horizontal, and a quarter
    /// turn puts it along the vertical.
    pub(crate) fn reference_axis(&self, axis: DVec3) -> DVec3 {
        DQuat::from_axis_angle(axis, self.orientation) * horizontal_axis(axis)
    }

    /// The frame a selected member's local gizmo draws, for a beam running along `axis`.
    ///
    /// It returns `(y, z)`: `x` is `axis` itself (start towards end), `y` is
    /// [`Self::reference_axis`] - the line the orientation angle turns - and `z = x × y`
    /// closes the right-handed frame. At zero orientation `y` is horizontal and `z` stands
    /// up, so the frame starts upright and the angle rotates **about x**, which is why a
    /// quarter turn swings `z` down to the horizontal.
    ///
    /// A vertical member has no horizontal normal, so it starts from the same fallback
    /// [`Self::reference_axis`] uses (`y` along `+X`, and therefore `z` along `+Y`).
    pub(crate) fn local_axes(&self, axis: DVec3) -> (DVec3, DVec3) {
        let y = self.reference_axis(axis);
        (y, axis.cross(y))
    }
}

/// The horizontal direction normal to `axis` - the line the orientation angle starts from.
fn horizontal_axis(axis: DVec3) -> DVec3 {
    let horizontal = DVec3::Z.cross(axis);
    if horizontal.length_squared() > 1e-12 {
        return horizontal.normalize();
    }
    // A vertical beam: every horizontal direction is normal to it, so the angle is
    // measured from `+X`.
    DVec3::X
}

/// How far a point may sit off a member's line and still count as lying **on** it, in metres.
///
/// Coordinates are SI metres, and a coordinate travels through the project's display unit
/// with six decimals (the command line and the creation crosshair), so a point aimed at a
/// member can land a fraction of a micrometre beside it. Anything further away is a node of
/// its own - and a point this close to either end belongs to that end's node.
pub(crate) const ON_BEAM_TOLERANCE: f64 = 1e-6;

/// How close to parallel two members may be and still count as crossing, as the sine of the angle
/// between them.
///
/// Below it they are one line (or two lines that never meet): collinear members share a stretch
/// rather than a point, and the "a node lies on a member" rule is what resolves them - piece by
/// piece, at the nodes they touch.
const CROSSING_SINE: f64 = 1e-9;

#[cfg(test)]
mod tests {
    use std::f64::consts::FRAC_PI_2;

    use super::*;

    #[test]
    fn an_id_is_the_bare_integer_the_command_line_uses() {
        let id = BeamId::new(12);
        assert_eq!(id.to_string(), "12");
        assert_eq!(id.get(), 12);
        assert_eq!(BeamId::parse("12"), Some(id));
        assert_eq!(BeamId::parse(" 4 "), Some(BeamId::new(4)));
    }

    #[test]
    fn ids_start_at_one_and_are_digits_only() {
        for text in ["0", "", " ", "-1", "1.5", "1a", "beam", "1 2"] {
            assert_eq!(BeamId::parse(text), None, "{text:?} was accepted");
        }
    }

    #[test]
    fn ids_order_by_their_number() {
        let mut ids = [BeamId::new(10), BeamId::new(2), BeamId::new(1)];
        ids.sort();
        assert_eq!(ids, [BeamId::new(1), BeamId::new(2), BeamId::new(10)]);
    }

    #[test]
    fn a_new_beam_holds_its_id_its_ends_its_angle_and_its_group() {
        let beam = Beam::new(
            BeamId::new(1),
            NodeId::new(2),
            NodeId::new(3),
            0.5,
            GroupId::new(4),
        );
        assert_eq!(beam.id, BeamId::new(1));
        assert_eq!(beam.start, NodeId::new(2));
        assert_eq!(beam.end, NodeId::new(3));
        assert_eq!(beam.orientation, 0.5);
        assert_eq!(beam.group, GroupId::new(4));
        assert!(!beam.is_degenerate());
        // A beam whose two ends are one node is degenerate: the model refuses it.
        assert!(Beam::between(BeamId::new(1), NodeId::new(2), NodeId::new(2)).is_degenerate());
    }

    #[test]
    fn moving_an_end_or_the_angle_keeps_the_identity() {
        let beam = Beam::between(BeamId::new(3), NodeId::new(1), NodeId::new(2));
        let turned = beam.with_orientation(1.25);
        assert_eq!(turned.id, beam.id);
        assert_eq!(turned.orientation, 1.25);
        assert_eq!(turned.start, beam.start);
        assert_eq!(turned.end, beam.end);
        assert_eq!(turned.group, beam.group);
        // A member that changes group keeps everything else.
        let regrouped = turned.with_group(GroupId::new(7));
        assert_eq!(regrouped.id, beam.id);
        assert_eq!(regrouped.group, GroupId::new(7));
        assert_eq!(regrouped.orientation, 1.25);
    }

    #[test]
    fn moving_an_end_keeps_the_identity_and_leaves_the_other_one_alone() {
        let beam = Beam::new(
            BeamId::new(3),
            NodeId::new(1),
            NodeId::new(2),
            0.5,
            GroupId::new(1),
        );
        let rehung = beam.with_end(NodeId::new(2), NodeId::new(9));
        assert_eq!(rehung.id, beam.id);
        assert_eq!(rehung.start, NodeId::new(1));
        assert_eq!(rehung.end, NodeId::new(9));
        assert_eq!(rehung.orientation, 0.5);
        // Either end can be the one that moves ...
        let moved_start = beam.with_end(NodeId::new(1), NodeId::new(7));
        assert_eq!(
            (moved_start.start, moved_start.end),
            (NodeId::new(7), NodeId::new(2))
        );
        // ... and an id that is not one of the ends leaves the member untouched.
        assert_eq!(beam.with_end(NodeId::new(9), NodeId::new(8)), beam);
    }

    #[test]
    fn the_axis_runs_from_the_start_to_the_end_and_is_a_unit_vector() {
        let axis = Beam::axis(DVec3::ZERO, DVec3::new(0.0, 3.0, 4.0)).expect("a direction");
        assert!((axis - DVec3::new(0.0, 0.6, 0.8)).length() < 1e-12);
        // Two ends at the same point have no direction at all.
        assert_eq!(Beam::axis(DVec3::ZERO, DVec3::ZERO), None);
    }

    #[test]
    fn a_zero_orientation_puts_the_reference_axis_horizontal() {
        let beam = Beam::between(BeamId::new(1), NodeId::new(1), NodeId::new(2));
        // A beam along `+X`: the horizontal normal is `+Y`.
        let reference = beam.reference_axis(DVec3::X);
        assert!((reference - DVec3::Y).length() < 1e-12, "{reference:?}");
        // A beam along `+Y`: the horizontal normal is `-X`.
        let reference = beam.reference_axis(DVec3::Y);
        assert!((reference + DVec3::X).length() < 1e-12, "{reference:?}");
    }

    #[test]
    fn a_quarter_turn_puts_the_reference_axis_vertical() {
        // Looking from the start towards the end (along `+X`), a positive rotation turns
        // `+Y` towards `+Z`: the section's reference axis stands up.
        let beam = Beam::between(BeamId::new(1), NodeId::new(1), NodeId::new(2))
            .with_orientation(FRAC_PI_2);
        let reference = beam.reference_axis(DVec3::X);
        assert!((reference - DVec3::Z).length() < 1e-12, "{reference:?}");
    }

    #[test]
    fn a_vertical_beam_measures_its_angle_from_the_x_axis() {
        let beam = Beam::between(BeamId::new(1), NodeId::new(1), NodeId::new(2));
        // Straight up: every horizontal direction is normal to it, so the reference is `+X`.
        let reference = beam.reference_axis(DVec3::Z);
        assert!((reference - DVec3::X).length() < 1e-12, "{reference:?}");
    }

    #[test]
    fn the_local_gizmo_is_right_handed_and_starts_upright() {
        let beam = Beam::between(BeamId::new(1), NodeId::new(1), NodeId::new(2));
        // A member along `+X`: `y` is the horizontal normal and `z` closes the frame, so a
        // zero orientation stands the frame up.
        let (y, z) = beam.local_axes(DVec3::X);
        assert!((y - DVec3::Y).length() < 1e-12, "{y:?}");
        assert!((z - DVec3::Z).length() < 1e-12, "{z:?}");
        // Right-handed: `x × y = z`, and every axis is a unit vector normal to the others.
        assert!((DVec3::X.cross(y) - z).length() < 1e-12);
        assert!((DVec3::X.dot(y)).abs() < 1e-12 && (DVec3::X.dot(z)).abs() < 1e-12);
        assert!((y.dot(z)).abs() < 1e-12);
        // It is the same line the orientation angle turns.
        assert!((y - beam.reference_axis(DVec3::X)).length() < 1e-12);
    }

    #[test]
    fn a_slanted_member_keeps_its_local_gizmo_in_the_vertical_plane() {
        let beam = Beam::between(BeamId::new(1), NodeId::new(1), NodeId::new(2));
        let axis = DVec3::new(0.6, 0.0, 0.8);
        let (y, z) = beam.local_axes(axis);
        // `y` is horizontal (the normal `Z × x`), and `z` is `x × y`: it leans back along the
        // member instead of standing straight up, and it has no `y` component.
        assert!((y - DVec3::Y).length() < 1e-12, "{y:?}");
        assert!(z.y.abs() < 1e-12, "{z:?}");
        assert!(z.z > 0.0, "{z:?}");
        assert!((axis.dot(z)).abs() < 1e-12);
    }

    #[test]
    fn the_middle_is_halfway_between_the_two_ends() {
        assert_eq!(
            Beam::middle(DVec3::ZERO, DVec3::new(0.0, 4.0, 2.0)),
            DVec3::new(0.0, 2.0, 1.0)
        );
        // ... and it is the point the member really runs through.
        let start = DVec3::new(1.0, -2.0, 0.5);
        let end = DVec3::new(3.0, 2.0, 4.5);
        assert!(Beam::is_on_segment(start, end, Beam::middle(start, end)));
        // A member of no length has no middle to speak of, but the arithmetic still answers.
        assert_eq!(Beam::middle(DVec3::ONE, DVec3::ONE), DVec3::ONE);
    }

    #[test]
    fn a_point_inside_a_member_is_the_cut_a_node_there_makes() {
        let start = DVec3::new(0.0, 0.0, 0.0);
        let end = DVec3::new(6.0, 0.0, 0.0);

        // Any point strictly between the two ends lies on the member.
        for x in [0.5, 3.0, 5.5] {
            assert!(
                Beam::is_on_segment(start, end, DVec3::new(x, 0.0, 0.0)),
                "x = {x}"
            );
        }
        // A point off the line does not, and neither does one beyond an end.
        assert!(!Beam::is_on_segment(start, end, DVec3::new(3.0, 0.01, 0.0)));
        assert!(!Beam::is_on_segment(start, end, DVec3::new(-1.0, 0.0, 0.0)));
        assert!(!Beam::is_on_segment(start, end, DVec3::new(7.0, 0.0, 0.0)));
        // An end belongs to its node: a node created there does not cut the member.
        assert!(!Beam::is_on_segment(start, end, start));
        assert!(!Beam::is_on_segment(start, end, end));
        // A member collapsed to a point has no inside at all.
        assert!(!Beam::is_on_segment(start, start, start));
        // The tolerance is what lets a rounded coordinate land on the member.
        let rounded = DVec3::new(3.0, 0.0, 0.0) + DVec3::new(0.0, 0.5 * ON_BEAM_TOLERANCE, 0.0);
        assert!(Beam::is_on_segment(start, end, rounded));
    }

    #[test]
    fn two_members_cross_where_their_interiors_share_a_point() {
        let along_x = (DVec3::ZERO, DVec3::new(4.0, 0.0, 0.0));
        // A member across the middle of the first one, and one across it obliquely.
        let across = (DVec3::new(2.0, -1.0, 0.0), DVec3::new(2.0, 1.0, 0.0));
        assert_eq!(
            Beam::crossing(along_x.0, along_x.1, across.0, across.1),
            Some(DVec3::new(2.0, 0.0, 0.0))
        );
        let diagonal = (DVec3::new(2.0, -1.0, -1.0), DVec3::new(2.0, 1.0, 1.0));
        assert_eq!(
            Beam::crossing(along_x.0, along_x.1, diagonal.0, diagonal.1),
            Some(DVec3::new(2.0, 0.0, 0.0))
        );
        // Two skew members - one above the other, never meeting - are not a crossing.
        let above = (DVec3::new(0.0, -1.0, 2.0), DVec3::new(4.0, 1.0, 2.0));
        assert_eq!(Beam::crossing(along_x.0, along_x.1, above.0, above.1), None);
    }

    #[test]
    fn a_crossing_on_an_end_is_a_node_and_not_a_crossing() {
        let along_x = (DVec3::ZERO, DVec3::new(4.0, 0.0, 0.0));
        // A member ending **on** the first one: its end is a node, which the on-beam rule cuts at.
        let ending = (DVec3::new(2.0, 1.0, 0.0), DVec3::new(2.0, 0.0, 0.0));
        assert_eq!(
            Beam::crossing(along_x.0, along_x.1, ending.0, ending.1),
            None
        );
        // Two members that merely touch end to end do not cross either.
        let chained = (DVec3::new(4.0, 0.0, 0.0), DVec3::new(8.0, 0.0, 0.0));
        assert_eq!(
            Beam::crossing(along_x.0, along_x.1, chained.0, chained.1),
            None
        );
    }

    #[test]
    fn parallel_collinear_and_disjoint_members_never_cross() {
        let along_x = (DVec3::ZERO, DVec3::new(4.0, 0.0, 0.0));
        // Parallel, side by side.
        let beside = (DVec3::new(0.0, 1.0, 0.0), DVec3::new(4.0, 1.0, 0.0));
        assert_eq!(
            Beam::crossing(along_x.0, along_x.1, beside.0, beside.1),
            None
        );
        // Collinear, overlapping: they share a stretch, not a point.
        let inside = (DVec3::new(1.0, 0.0, 0.0), DVec3::new(3.0, 0.0, 0.0));
        assert_eq!(
            Beam::crossing(along_x.0, along_x.1, inside.0, inside.1),
            None
        );
        // Their lines meet, but outside both members.
        let past = (DVec3::new(8.0, -1.0, 0.0), DVec3::new(8.0, 1.0, 0.0));
        assert_eq!(Beam::crossing(along_x.0, along_x.1, past.0, past.1), None);
        // A member collapsed to a point has no inside to cross.
        assert_eq!(
            Beam::crossing(DVec3::ONE, DVec3::ONE, beside.0, beside.1),
            None
        );
    }

    #[test]
    fn a_crossing_is_matched_within_the_on_beam_tolerance() {
        let along_x = (DVec3::ZERO, DVec3::new(4.0, 0.0, 0.0));
        let half = 0.5 * ON_BEAM_TOLERANCE;
        // Two members that pass half a micrometre above each other in plan still cross: the answer
        // is halfway between them, which is where a joint carries both.
        let above = (DVec3::new(2.0, -1.0, half), DVec3::new(2.0, 1.0, half));
        let point = Beam::crossing(along_x.0, along_x.1, above.0, above.1)
            .expect("the two members meet within the tolerance");
        assert!(
            (point - DVec3::new(2.0, 0.0, half * 0.5)).length() < 1e-12,
            "{point:?}"
        );
        // Twice the tolerance away is a miss, not a crossing.
        let clear = (
            DVec3::new(2.0, -1.0, 4.0 * ON_BEAM_TOLERANCE),
            DVec3::new(2.0, 1.0, 4.0 * ON_BEAM_TOLERANCE),
        );
        assert_eq!(Beam::crossing(along_x.0, along_x.1, clear.0, clear.1), None);
    }

    #[test]
    fn the_orientation_angle_turns_the_frame_about_the_member() {
        let beam = Beam::between(BeamId::new(1), NodeId::new(1), NodeId::new(2))
            .with_orientation(FRAC_PI_2);
        // A quarter turn about `+X` swings the upright `z` down to `-Y` - and leaves `x` where
        // it is, because the member does not move.
        let (y, z) = beam.local_axes(DVec3::X);
        assert!((y - DVec3::Z).length() < 1e-12, "{y:?}");
        assert!((z + DVec3::Y).length() < 1e-12, "{z:?}");
        assert!((DVec3::X.cross(y) - z).length() < 1e-12);
    }

    #[test]
    fn a_vertical_member_starts_from_the_fallback_frame() {
        let beam = Beam::between(BeamId::new(1), NodeId::new(1), NodeId::new(2));
        // Straight up there is no horizontal normal: like the reference axis, the frame falls
        // back to `+X`, so `z` is horizontal instead of vertical.
        for axis in [DVec3::Z, DVec3::NEG_Z] {
            let (y, z) = beam.local_axes(axis);
            assert!((y - DVec3::X).length() < 1e-12, "{axis:?}: {y:?}");
            assert!((axis.cross(y) - z).length() < 1e-12, "{axis:?}");
            assert!((z.length() - 1.0).abs() < 1e-12, "{axis:?}: {z:?}");
        }
    }
}
