//! A custom section being drawn in the section editor.
//!
//! The editor works in the beam's local **Y–Z plane** (Y horizontal, Z vertical, X along the
//! member) and the user draws straight lines and circles - a circle is an arc loop of its own,
//! carried by its **centre point** and a radius; the model stores SI metres, so the draft does
//! too and the editor converts at its own boundary (it works in millimetres).
//!
//! A draft is **transient**: it is not a model record and it is not on the undo history. It
//! becomes a section when the user saves it (`model section save`, a later phase), which turns
//! its lines into the same closed contours the parametric families build.

use std::collections::{BTreeMap, BTreeSet};

use bevy::math::DVec2;

use super::contour::{Edge, Loop, Outline};
use super::mesh::{MESH_CHORD, MeshError, MeshSummary, SectionMesh};
use super::region::{RegionError, Regions};
use super::tessellation::{DensityShape, DensityTarget, TessellationSettings};

/// The circle an **arc edge** of the draft runs on: its centre, its radius and the way it turns
/// from the edge's start to its end.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct DraftArc {
    /// Centre of the circle the edge runs on, in metres.
    pub(crate) center: DVec2,
    /// Radius of that circle, in metres.
    pub(crate) radius: f64,
    /// Whether the edge runs counter-clockwise from its start to its end.
    pub(crate) ccw: bool,
}

/// One edge of the outline being drawn: the **two points** it runs between, and the arc it runs on
/// when it is a fillet.
///
/// An edge never carries its own coordinates - it names two ids of the draft's points - so two
/// edges that meet share one point instead of a pair of values a nanometre apart, and a point that
/// no edge uses yet is still a point of the draft: the editor draws it, rings it as open, and the
/// next edge can start or end on it. A straight edge has no arc (`arc: None`); a **fillet** edge is
/// the same edge on the circle [`DraftArc`] names, since its two ends are points of the draft like
/// any other.
///
/// A **construction** edge (`construction: true`) is drawn apart (thinner, lighter, dashed or
/// dotted) and never takes part in the contour: it closes no loop, splits no edge and only
/// constrains the tessellation, which no triangle may cross it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct DraftLine {
    /// Id of the point it starts at.
    pub(crate) start: usize,
    /// Id of the point it ends at.
    pub(crate) end: usize,
    /// The circle the edge runs on, or `None` for a straight edge.
    pub(crate) arc: Option<DraftArc>,
    /// Whether the edge is a **construction** object - a guide that guides the tessellation
    /// without being part of the contour.
    pub(crate) construction: bool,
}

impl DraftLine {
    /// The straight edge from point `start` to point `end`.
    #[cfg(test)]
    pub(crate) fn new(start: usize, end: usize) -> Self {
        Self {
            start,
            end,
            arc: None,
            construction: false,
        }
    }
}

/// One circle of the outline being drawn: its **centre point** and its radius.
///
/// Like a line, a circle never carries coordinates of its own: it names one point of the draft as
/// its centre, so the centre is a point like any other - it snaps under `snap node`, it is picked
/// and moved with the points, and moving it carries the circle along - and the circle is always
/// a closed loop of its own, built from two half-turn arcs.
///
/// A **construction** circle (`construction: true`) is a guide like a construction edge: it is
/// drawn apart, never part of the contour, and only constrains the tessellation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct DraftCircle {
    /// Id of the point the circle is centred on.
    pub(crate) center: usize,
    /// Radius of the circle, in metres.
    pub(crate) radius: f64,
    /// Whether the circle is a **construction** object.
    pub(crate) construction: bool,
}

/// What `snap beam` captured: the drawn line, the arc edge of a fillet or the circumference of a
/// circle the pointer is near.
///
/// The distance a `From start` field reads is the distance along the captured curve from its
/// start: from the first point of a line, from the start of an arc edge along the arc, and from
/// the circle's `+Y` point, counter-clockwise, in metres of arc for a circle.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum CurveSnap {
    /// A drawn line, with the point of it closest to the pointer.
    Line {
        /// The line's first point.
        start: DVec2,
        /// The line's second point.
        end: DVec2,
        /// The point of the line closest to the pointer.
        point: DVec2,
    },
    /// A drawn **arc** edge (a fillet), with the point of it closest to the pointer.
    Arc {
        /// The edge's first point.
        start: DVec2,
        /// The edge's second point.
        end: DVec2,
        /// The centre of the circle the edge runs on.
        center: DVec2,
        /// The circle's radius, in metres.
        radius: f64,
        /// Whether the edge runs counter-clockwise from `start` to `end`.
        ccw: bool,
        /// The point of the arc closest to the pointer.
        point: DVec2,
        /// Arc length of `point` from the edge's start, along the edge, in metres.
        along: f64,
    },
    /// The circumference of a circle, with the point of it closest to the pointer.
    Circle {
        /// The circle's centre.
        center: DVec2,
        /// The circle's radius, in metres.
        radius: f64,
        /// The point of the circumference closest to the pointer.
        point: DVec2,
        /// Arc length of `point` from the circle's `+Y` point, counter-clockwise, in metres.
        along: f64,
    },
}

impl CurveSnap {
    /// The point of the captured curve closest to the pointer.
    pub(crate) fn point(&self) -> DVec2 {
        match *self {
            Self::Line { point, .. } | Self::Arc { point, .. } | Self::Circle { point, .. } => {
                point
            }
        }
    }

    /// The distance a `From start` field reads for this capture, in metres.
    pub(crate) fn distance(&self) -> f64 {
        match *self {
            Self::Line { start, point, .. } => start.distance(point),
            Self::Arc { along, .. } | Self::Circle { along, .. } => along,
        }
    }

    /// The point `distance` metres along the captured curve from its start, or `None` when the
    /// distance lies outside the curve.
    pub(crate) fn point_at(&self, distance: f64) -> Option<DVec2> {
        match *self {
            Self::Line { start, end, .. } => {
                let along = end - start;
                let length = along.length();
                if !distance.is_finite() || distance < 0.0 || distance > length {
                    return None;
                }
                if length <= f64::EPSILON {
                    return Some(start);
                }
                Some(start + along * (distance / length))
            }
            Self::Arc {
                start,
                end,
                center,
                radius,
                ccw,
                ..
            } => {
                let arc = DraftArc {
                    center,
                    radius,
                    ccw,
                };
                let turn = arc_turn(arc, start, end);
                let sweep = radius * turn.abs();
                if !distance.is_finite() || distance < 0.0 || distance > sweep + 1e-12 * radius {
                    return None;
                }
                let fraction = if sweep > 0.0 {
                    (distance / sweep).min(1.0)
                } else {
                    0.0
                };
                Some(arc_point(arc, start, end, fraction))
            }
            Self::Circle { center, radius, .. } => {
                let sweep = std::f64::consts::TAU;
                let limit = radius * sweep;
                if !distance.is_finite() || distance < 0.0 || distance > limit + 1e-12 * radius {
                    return None;
                }
                let angle = (distance / radius).min(sweep);
                Some(DVec2::new(
                    center.x + radius * angle.cos(),
                    center.y + radius * angle.sin(),
                ))
            }
        }
    }
}

/// What closing the drawn contour would do.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum ContourClose {
    /// The line that closes the chain: between the two **open ends** of the chain the last line
    /// belongs to - the points that meet one line.
    Line {
        /// Where the closing line starts, in the section plane (SI metres) - the open end the
        /// last line's end leads to.
        start: DVec2,
        /// The open end it closes onto - the one the last line's start leads to.
        end: DVec2,
    },
    /// Every point of the outline meets two lines: the contour is closed already.
    AlreadyClosed,
    /// Nothing to close: no chain, a single line, or a junction where no single contour starts.
    Nothing,
}

/// How a walk along the chain of a line ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ChainWalk {
    /// The point that meets one line - an open end of the chain.
    Open(usize),
    /// The walk came back to the line it started from: a closed loop with no open end.
    Closed,
    /// The walk ran into a point that is no plain corner of one chain (three lines or more).
    Junction,
}

/// How a corner of the draft is rounded off: an arc tangent to both lines, or a straight cut.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CornerKind {
    /// An arc tangent to both lines (`section fillet`).
    Fillet,
    /// A straight cut between two points the same distance from the corner (`section chamfer`).
    Chamfer,
}

/// A fillet or chamfer computed for a corner of the draft, before anything changed: the corner
/// point, where the two lines will end and the edge that replaces the corner.
///
/// The pure plan of an edit - the canvas draws the ghost of exactly this and the command applies
/// it - so the two can never disagree about what the user is about to commit.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Corner {
    /// The two lines that meet at the corner, as indices into the draft's lines.
    pub(crate) lines: [usize; 2],
    /// The point the two lines share - the corner that goes.
    pub(crate) point: usize,
    /// Where the first line ends now, in metres.
    pub(crate) first: DVec2,
    /// Where the second line ends now, in metres.
    pub(crate) second: DVec2,
    /// The arc that replaces the corner (a fillet), or `None` for a chamfer's straight cut.
    pub(crate) arc: Option<DraftArc>,
}

/// Why two lines of the draft cannot be rounded off at their corner.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub(crate) enum CornerError {
    /// One of the two lines is not in the draft, or both name the same line.
    #[error("two different lines of the draft must be picked")]
    NotTwoLines,
    /// The two lines do not share a point: there is no corner to round.
    #[error("the two lines do not meet at a common point - there is no corner to round")]
    NoIntersection,
    /// One of the two lines is an arc edge, not a straight line.
    #[error("only straight lines can be filleted or chamfered")]
    NotStraight,
    /// The two lines are collinear (or double back on each other): there is no corner.
    #[error("the two lines are collinear - there is no corner to round")]
    NoCorner,
    /// The radius or distance is not a positive length.
    #[error("the radius or distance must be greater than zero")]
    NotPositive,
    /// The radius or distance does not fit: a tangent point would pass the far end of a line.
    #[error("the radius or distance is too large for these two lines")]
    TooLarge,
}

/// Why the radius of a circle or an arc edge cannot be set to the value asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub(crate) enum RadiusError {
    /// The draft holds no circle or line with that index.
    #[error("the draft holds no such circle or arc edge")]
    Missing,
    /// The line is no arc edge: a straight line has no radius of its own.
    #[error("the line is not an arc - only a circle or an arc edge has a radius")]
    NotAnArc,
    /// The radius is not a positive length.
    #[error("the radius must be greater than zero")]
    NotPositive,
    /// The two lines the fillet joins are collinear (or double back): there is no corner.
    #[error("the two lines of the fillet are collinear - there is no corner")]
    NoCorner,
    /// The radius does not fit: a tangent point would pass the far end of a line.
    #[error("the radius is too large for the two lines of the fillet")]
    TooLarge,
}

/// Why the picked geometry of the draft cannot be offset by the distance asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub(crate) enum OffsetError {
    /// Nothing picked can be offset: no line and no circle whose centre point is picked.
    #[error("nothing to offset - pick a line, an arc or a circle")]
    Nothing,
    /// The distance is zero: the copy would land on the geometry it was made from.
    #[error("the offset distance is zero - the geometry would not move")]
    Zero,
    /// Three or more picked lines meet at one point, so there is no chain - or closed contour -
    /// to offset.
    #[error("the picked lines branch - pick a chain or a closed contour")]
    Branching,
    /// The offset is too large for the pick: a line would turn inside out, or an arc edge or a
    /// circle would have no radius left.
    #[error("the offset is too large for the picked geometry - it would collapse an edge")]
    Collapsed,
    /// The offset curves of a corner no longer meet: an arc edge's offset left the line beside
    /// it, two arcs drew apart, or two nearly collinear lines would spike away from the corner.
    #[error("the offset curves no longer meet at a corner - the distance is too large for it")]
    NoJoin,
}

/// The two straight lines a fillet arc joins, extended to the corner they meet at.
///
/// A radius measures its tangent points from the corner along the two lines, so the corner and
/// each line's far end are all the geometry a new radius needs.
#[derive(Debug, Clone, Copy, PartialEq)]
struct FilletSides {
    /// The point the two lines meet at when extended - the corner the arc rounds off.
    corner: DVec2,
    /// The far end of the line that ends at the arc's start - the end away from the arc.
    first_far: DVec2,
    /// The far end of the line that ends at the arc's end.
    second_far: DVec2,
}

/// The arc a radius makes of one arc edge: where the arc's two ends go - the tangent points of a
/// fillet re-cut at its corner, or the scaled ends of any other arc - and the arc joining them.
/// What [`SectionDraft::set_arc_radius`] applies and the radius edit in hand previews.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct ArcPlan {
    /// Where the end at the arc's start goes, in metres (the first tangent point of a fillet).
    pub(crate) first: DVec2,
    /// Where the end at the arc's end goes.
    pub(crate) second: DVec2,
    /// The arc joining the two ends.
    pub(crate) arc: DraftArc,
}

/// What translating points of the draft does to its geometry, before anything changed: where
/// every moved point lands and the arc of every arc edge afterwards.
///
/// The pure plan of the move - the canvas draws the ghost of exactly this and the command
/// applies it - so the preview and the committed move can never disagree.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct MovePlan {
    /// The points that move, as ids into the draft, with where each lands in the plane (metres).
    pub(crate) points: Vec<(usize, DVec2)>,
    /// The arc of every arc edge after the move, in line order: its line index and the arc -
    /// `None` when the edge is straightened into its chord (three points in line only).
    pub(crate) arcs: Vec<(usize, Option<DraftArc>)>,
}

impl MovePlan {
    /// The arc of the line with index `line` after the move once a move is applied to `before`:
    /// the planned arc of an arc edge, the edge's own (straight) one otherwise.
    #[cfg(test)]
    pub(crate) fn arc_of(&self, line: usize, before: Option<DraftArc>) -> Option<DraftArc> {
        self.arcs
            .iter()
            .find(|(index, _)| *index == line)
            .map_or(before, |(_, after)| *after)
    }
}

/// A **similarity transform** of the section plane: a turn, a uniform scale and a reflection
/// (and a plain translation) about one point.
///
/// Every modifier of the section editor that moves geometry other than by a translation -
/// `section rotate`, `section scale`, `section symmetry`, and the ghost of `section copy` - is
/// one of these, so the plan of the gesture and the plan of the command are the same
/// arithmetic:
///
/// `p' = about + shift + R(angle) · factor · (p − about)` for a turn or a scale, and
/// `p' = about + R(angle) · M · R(−angle) · (p − about)` for a mirror - `M` negating the local `Z`
/// and `R(angle)` the reflection axis. A translation is `p + shift`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct PlaneTransform {
    /// The point the transform turns, scales or reflects about, in metres.
    about: DVec2,
    /// The translation applied after the linear part, in metres: the whole of a translation and
    /// nothing for the other transforms.
    shift: DVec2,
    /// The angle about `about`, in radians, positive counter-clockwise; a mirror keeps the axis it
    /// reflects across as its own angle.
    angle: f64,
    /// The scale factor: 1 for a rotation, a mirror or a translation.
    factor: f64,
    /// Whether the transform reflects across the axis through `about` at `angle`.
    mirror: bool,
}

impl PlaneTransform {
    /// The identity: nothing moves.
    pub(crate) const IDENTITY: Self = Self {
        about: DVec2::ZERO,
        shift: DVec2::ZERO,
        angle: 0.0,
        factor: 1.0,
        mirror: false,
    };

    /// The turn about `center` by `angle` radians, positive counter-clockwise.
    pub(crate) fn rotate(center: DVec2, angle: f64) -> Self {
        Self {
            about: center,
            angle,
            ..Self::IDENTITY
        }
    }

    /// The uniform scaling about `base` by `factor`.
    pub(crate) fn scale(base: DVec2, factor: f64) -> Self {
        Self {
            about: base,
            factor,
            ..Self::IDENTITY
        }
    }

    /// The reflection across the line through `first` and `second`.
    ///
    /// Two coinciding points name no line - the reflection falls back on the horizontal line
    /// through `first`, which the commands refuse before any geometry is touched.
    pub(crate) fn mirror(first: DVec2, second: DVec2) -> Self {
        let axis = second - first;
        let angle = if axis.length() <= SAME_POINT {
            0.0
        } else {
            axis.y.atan2(axis.x)
        };
        Self {
            about: first,
            angle,
            mirror: true,
            ..Self::IDENTITY
        }
    }

    /// The translation by `by`.
    pub(crate) fn translation(by: DVec2) -> Self {
        Self {
            shift: by,
            ..Self::IDENTITY
        }
    }

    /// Where `point` lands, in metres.
    pub(crate) fn apply(&self, point: DVec2) -> DVec2 {
        let offset = point - self.about;
        let (sin, cos) = self.angle.sin_cos();
        let linear = if self.mirror {
            // Into the axis' own frame, flip across the axis, and back: `R(angle)·M·R(-angle)`.
            let along = offset.x * cos + offset.y * sin;
            let across = -offset.x * sin + offset.y * cos;
            let flipped = DVec2::new(along, -across);
            DVec2::new(
                flipped.x * cos - flipped.y * sin,
                flipped.x * sin + flipped.y * cos,
            )
        } else {
            // The turn itself, scaled: `factor · R(angle)`.
            let turned = DVec2::new(
                offset.x * cos - offset.y * sin,
                offset.x * sin + offset.y * cos,
            );
            turned * self.factor
        };
        self.about + self.shift + linear
    }

    /// How far the transform scales a radius: the absolute factor.
    pub(crate) fn radius_factor(&self) -> f64 {
        self.factor.abs()
    }

    /// Whether the transform reverses the turn of a circle (a mirror does).
    pub(crate) fn reverses_turn(&self) -> bool {
        self.mirror
    }
}

/// What transforming points of the draft does to its geometry, before anything changed: where
/// every moved point lands, the arc of every arc edge afterwards and the radius of every circle
/// whose centre moved.
///
/// The pure plan of a rotate, a scale or a symmetry - the canvas draws the ghost of exactly this
/// and the command applies it - like [`MovePlan`] for a translation.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct TransformPlan {
    /// The points that move, as ids into the draft, with where each lands in the plane (metres).
    pub(crate) points: Vec<(usize, DVec2)>,
    /// The arc of every arc edge after the transform, in line order: its line index and the arc -
    /// `None` when the edge is straightened into its chord (three points in line only).
    pub(crate) arcs: Vec<(usize, Option<DraftArc>)>,
    /// The circles whose centre moved: the circle's index and its radius after the transform.
    pub(crate) circles: Vec<(usize, f64)>,
}

/// What copying points and lines of the draft by an offset adds to it, before anything changed:
/// the new points, the new edges between them and the copies of the circles centred on them.
///
/// The pure plan of `section copy by` - the canvas draws the ghost of exactly this and the
/// command applies it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct CopyPlan {
    /// The new points, in the order they are appended (metres).
    pub(crate) points: Vec<DVec2>,
    /// The new edges, naming the new points by their index in `points`.
    pub(crate) lines: Vec<DraftLine>,
    /// The circle copies, naming their centres by their index in `points`.
    pub(crate) circles: Vec<DraftCircle>,
}

impl TransformPlan {
    /// Where the point `id` lands, given the point it stood on before the transform.
    pub(crate) fn point_at(&self, id: usize, before: DVec2) -> DVec2 {
        self.points
            .iter()
            .find(|(moved, _)| *moved == id)
            .map_or(before, |(_, at)| *at)
    }

    /// The arc of the line with index `line` after the transform, given the arc it had.
    pub(crate) fn arc_of(&self, line: usize, before: Option<DraftArc>) -> Option<DraftArc> {
        self.arcs
            .iter()
            .find(|(index, _)| *index == line)
            .map_or(before, |(_, after)| *after)
    }

    /// The radius of the circle with index `circle` after the transform, given the radius it had.
    pub(crate) fn radius_of(&self, circle: usize, before: f64) -> f64 {
        self.circles
            .iter()
            .find(|(index, _)| *index == circle)
            .map_or(before, |(_, radius)| *radius)
    }
}

/// Which handle of an **arc edge** the user is dragging: the point half way along the arc or
/// the centre of the circle the arc runs on.
///
/// A handle is **derived**, not a point of the draft: it has no id, it is not a vertex of the
/// contour and it is never stored, so a section file and the undo history hold nothing of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ArcHandle {
    /// The point half way along the arc ([`SectionDraft::line_middle`]): moving it makes the edge
    /// the arc through its two ends and that point.
    Middle,
    /// The centre of the circle the arc runs on: moving it translates the whole circle.
    Center,
}

impl ArcHandle {
    /// The word a `section arc line <id> …` command names this handle with.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Middle => "middle",
            Self::Center => "center",
        }
    }
}

/// One handle of the draft: the arc edge it belongs to, which handle it is and where it sits in
/// the section plane (SI metres).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct ArcHandleSpot {
    /// Index of the arc edge in the draft's lines.
    pub(crate) line: usize,
    /// Which handle of that edge.
    pub(crate) handle: ArcHandle,
    /// Where the handle is, in metres.
    pub(crate) at: DVec2,
}

/// What moving one handle of an arc edge does to the draft, before anything changed: where the
/// moved points land and the arc of every affected line afterwards.
///
/// The pure plan of the handle move - the canvas draws the ghost of exactly this and the command
/// applies it - like [`MovePlan`] for the points of the outline.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct ArcHandlePlan {
    /// The points that move, with where each lands (a centre handle moves the points on the
    /// circle; a middle handle moves none).
    pub(crate) points: Vec<(usize, DVec2)>,
    /// The arc of every line the move changes: the refitted (or chorded) edge for a middle
    /// handle, the translated circle and the refitted neighbours for a centre handle.
    pub(crate) arcs: Vec<(usize, Option<DraftArc>)>,
}

/// Why a handle of an arc edge cannot be moved.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub(crate) enum ArcHandleError {
    /// The draft holds no line with that index.
    #[error("the draft holds no such line")]
    Missing,
    /// The line is no arc edge: a straight line has neither a middle handle nor a centre.
    #[error("the line is not an arc - only an arc edge has a middle and a centre")]
    NotAnArc,
}

/// Two points are the same when they are within a nanometre of each other.
///
/// The draft keeps its points in metres; a value that went through a typed millimetre coordinate
/// can move the last bit, and a line drawn onto a point a fraction of a nanometre away still meets
/// it, so the draft resolves a point by this tolerance and never stores two of them.
const SAME_POINT: f64 = 1e-9;

/// How far a point, or a crossing, may miss an edge - a straight line, the arc of a fillet or the
/// circumference of a circle - and still count as touching it, in metres: one micrometre, the
/// draft's twin of the model's [`ON_BEAM_TOLERANCE`]. A point placed by the canvas lands on a
/// snapped coordinate (a click on the line itself when `snap beam` captures it, a typed value
/// that names a coordinate of the line), so the tolerance only has to absorb the rounding of a
/// typed millimetre value.
///
/// It is also the cut-off of a tangency: two curves that meet within it - a line tangent to a
/// circle or to an arc, two circles that touch - share no crossing, so nothing is split.
///
/// [`ON_BEAM_TOLERANCE`]: crate::model::ON_BEAM_TOLERANCE
const ON_LINE_TOLERANCE: f64 = 1e-6;

/// How parallel two straight lines may be and still count as parallel: the sine of the angle
/// between them, the model's `CROSSING_SINE` for the draft's lines. Parallel and collinear lines
/// share no single crossing - a point on one of them cuts it by the point rule.
const CROSSING_SINE: f64 = 1e-9;

/// How far an offset's mitre may reach from the corner it replaces, as a multiple of the offset
/// distance: the join of two offset lines lands on the corner's bisector at `distance / sin(θ/2)`
/// for a corner of interior angle θ, so anything beyond this is a spike - two lines nearly
/// collinear - rather than a corner, and is refused (`OffsetError::NoJoin`).
const OFFSET_MITRE_REACH: f64 = 50.0;

/// How many times [`SectionDraft::resolve_intersections`] repeats its rules before it stops.
///
/// Every split spends a defect without creating one of the same kind, so an outline the editor
/// can draw converges long before this; the cap is what makes an endless loop impossible even for
/// one that does not.
const MAX_SPLIT_PASSES: usize = 16;

/// How many splits one resolution makes before it stops: the second cap, for the same reason -
/// far more than an outline the editor can hold ever needs.
const MAX_SPLITS: usize = 4096;

/// What one split [`SectionDraft::resolve_intersections`] made.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum SplitKind {
    /// A point the draft already held lay on an edge and cut it in two.
    Point,
    /// Two edges crossed and both were split at a new point.
    Crossing,
    /// An edge crossed a circle and was split at its circumference.
    Circle,
    /// Two circles crossed and were cut into arc edges at two new points, the second of which
    /// this carries.
    Circles(DVec2),
    /// A circle was cut into this many arc edges at the points on its circumference - the
    /// crossings of the edges through it, or points of the draft lying on it.
    CircleCut(usize),
}

/// One split [`SectionDraft::resolve_intersections`] made.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Split {
    /// Where the split happened, in the section plane (SI metres): the point an edge was cut at,
    /// the first of the two points two crossing circles were cut at, or the first point on a
    /// circle that was cut into arcs.
    pub(crate) at: DVec2,
    /// What kind of split it was, for the console.
    pub(crate) kind: SplitKind,
}

/// The draft of a custom section: the name it will be saved under, the **points** placed in the
/// section plane so far, the **lines** that run between them, and the **circles** centred on them.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct SectionDraft {
    /// The unique name the draft was opened with.
    name: String,
    /// Every point of the draft, in the order it was created (SI metres).
    points: Vec<DVec2>,
    /// The straight lines, in the order they were drawn: each one names two points.
    lines: Vec<DraftLine>,
    /// The circles, in the order they were created: each one names its centre point.
    circles: Vec<DraftCircle>,
    /// How the outline is tessellated: the target edge length and the local density edits.
    tessellation: TessellationSettings,
}

impl SectionDraft {
    /// An empty draft named `name` (already unique - the `section custom` line decided it).
    pub(crate) fn new(name: String) -> Self {
        Self {
            name,
            points: Vec::new(),
            lines: Vec::new(),
            circles: Vec::new(),
            tessellation: TessellationSettings::default(),
        }
    }

    /// How the draft is tessellated: the global target edge length and the local density edits.
    pub(crate) fn tessellation(&self) -> &TessellationSettings {
        &self.tessellation
    }

    /// The tessellation settings, to edit (`section mesh size`, the local refinements).
    pub(crate) fn tessellation_mut(&mut self) -> &mut TessellationSettings {
        &mut self.tessellation
    }

    /// The name the tab shows and the section will be saved under.
    pub(crate) fn name(&self) -> &str {
        &self.name
    }

    /// Gives the draft another name (`section name`, the `Rename` item of the editor tab's menu):
    /// the name the tab shows and `section save` writes the section under. The name the draft
    /// takes is made unique in the model before it gets here.
    pub(crate) fn set_name(&mut self, name: String) {
        self.name = name;
    }

    /// Every point of the draft, in the order it was created.
    pub(crate) fn points(&self) -> &[DVec2] {
        &self.points
    }

    /// The straight lines drawn so far.
    pub(crate) fn lines(&self) -> &[DraftLine] {
        &self.lines
    }

    /// The circles drawn so far.
    pub(crate) fn circles(&self) -> &[DraftCircle] {
        &self.circles
    }

    /// The centre of `circle`, in the section plane.
    pub(crate) fn circle_center(&self, circle: DraftCircle) -> DVec2 {
        self.points[circle.center]
    }

    /// Whether the point with id `point` is the centre of a circle of the draft.
    pub(crate) fn is_circle_center(&self, point: usize) -> bool {
        self.circles.iter().any(|circle| circle.center == point)
    }

    /// The two points `line` runs between.
    pub(crate) fn line_points(&self, line: DraftLine) -> (DVec2, DVec2) {
        (self.points[line.start], self.points[line.end])
    }

    /// The middle of `line`: the midpoint of a straight edge, the point half way along an arc.
    pub(crate) fn line_middle(&self, line: DraftLine) -> DVec2 {
        let (start, end) = self.line_points(line);
        match line.arc {
            None => (start + end) * 0.5,
            Some(arc) => arc_point(arc, start, end, 0.5),
        }
    }

    /// The point of the edge `line` closest to `point`, and how far apart they are, in metres.
    ///
    /// A straight edge is measured on its segment and an arc edge on its arc, so a pick or a
    /// snap on a fillet reads the curve the user sees and not its chord.
    pub(crate) fn edge_closest(&self, line: DraftLine, point: DVec2) -> (DVec2, f64) {
        let (start, end) = self.line_points(line);
        match line.arc {
            None => closest_on_segment(start, end, point),
            Some(arc) => closest_on_arc(arc, start, end, point),
        }
    }

    /// Whether nothing has been drawn yet - not even a point.
    pub(crate) fn is_empty(&self) -> bool {
        self.points.is_empty() && self.lines.is_empty() && self.circles.is_empty()
    }

    /// The id of the point at `at`, if the draft already holds one there.
    pub(crate) fn point_id(&self, at: DVec2) -> Option<usize> {
        self.points
            .iter()
            .position(|point| point.distance(at) <= SAME_POINT)
    }

    /// The id of the point at `at`, placing a new one when the draft holds none there.
    ///
    /// This is what makes **every line start and end at a point**: two lines drawn onto the same
    /// place share one point, so the contour is a graph of points and lines and the degree of a
    /// point is what tells an open end from a joined corner.
    pub(crate) fn push_point(&mut self, at: DVec2) -> usize {
        match self.point_id(at) {
            Some(id) => id,
            None => {
                self.points.push(at);
                self.points.len() - 1
            }
        }
    }

    /// Appends the line between `start` and `end`, resolving both to points of the draft.
    ///
    /// Answers the line, or `None` when it has no length (a double click is not a line) - which is
    /// also what keeps a point from being created by one.
    pub(crate) fn push_line(&mut self, start: DVec2, end: DVec2) -> Option<DraftLine> {
        self.push_edge(start, end, None)
    }

    /// Appends one edge from `start` to `end`, on the circle `arc` when it is curved (a stored
    /// section read back into the editor, or a fillet), resolving both ends to points of the
    /// draft. Answers the edge, or `None` when it has no length.
    pub(crate) fn push_edge(
        &mut self,
        start: DVec2,
        end: DVec2,
        arc: Option<DraftArc>,
    ) -> Option<DraftLine> {
        self.push_edge_with(start, end, arc, false)
    }

    /// Appends one **construction** edge from `start` to `end`, on `arc` when it is curved (a
    /// stored section read back into the editor, or a piece of a construction circle), resolving
    /// both ends to points of the draft. Answers the edge, or `None` when it has no length.
    pub(crate) fn push_construction_edge(
        &mut self,
        start: DVec2,
        end: DVec2,
        arc: Option<DraftArc>,
    ) -> Option<DraftLine> {
        self.push_edge_with(start, end, arc, true)
    }

    /// Appends one edge of the draft in the given construction state.
    fn push_edge_with(
        &mut self,
        start: DVec2,
        end: DVec2,
        arc: Option<DraftArc>,
        construction: bool,
    ) -> Option<DraftLine> {
        if start.distance(end) <= 1e-12 {
            return None;
        }
        let start = self.push_point(start);
        let end = self.push_point(end);
        if start == end {
            return None;
        }
        let line = DraftLine {
            start,
            end,
            arc,
            construction,
        };
        self.lines.push(line);
        Some(line)
    }

    /// Appends the circle centred at `center` with `radius`, placing (or reusing) its centre point.
    ///
    /// Answers the circle, or `None` when the radius is not a positive length - or when the draft
    /// already holds the same circle (same centre point, same radius), which keeps a double
    /// placement from stacking two identical loops.
    pub(crate) fn push_circle(&mut self, center: DVec2, radius: f64) -> Option<DraftCircle> {
        self.push_circle_with(center, radius, false)
    }

    /// Appends a **construction** circle centred at `center` with `radius` (a stored section read
    /// back into the editor), placing (or reusing) its centre point.
    pub(crate) fn push_construction_circle(
        &mut self,
        center: DVec2,
        radius: f64,
    ) -> Option<DraftCircle> {
        self.push_circle_with(center, radius, true)
    }

    /// Appends one circle of the draft in the given construction state.
    fn push_circle_with(
        &mut self,
        center: DVec2,
        radius: f64,
        construction: bool,
    ) -> Option<DraftCircle> {
        if !radius.is_finite() || radius <= 0.0 {
            return None;
        }
        let center = self.push_point(center);
        if self.circles.iter().any(|circle| {
            circle.center == center
                && (circle.radius - radius).abs() <= SAME_POINT
                && circle.construction == construction
        }) {
            return None;
        }
        let circle = DraftCircle {
            center,
            radius,
            construction,
        };
        self.circles.push(circle);
        Some(circle)
    }

    /// Marks the lines `lines` and the circles `circles` (draft indices) as construction objects
    /// when `construction` is true, or as contour objects when it is false; answers whether any
    /// flag changed. Ids the draft does not hold are ignored. Points have no construction state.
    ///
    /// The contour never reads a construction object, so the outline, its fill and its properties
    /// are the same before and after; the tessellation is told apart by the flag.
    pub(crate) fn set_construction(
        &mut self,
        lines: &[usize],
        circles: &[usize],
        construction: bool,
    ) -> bool {
        let mut changed = false;
        for &index in lines {
            if let Some(line) = self.lines.get_mut(index)
                && line.construction != construction
            {
                line.construction = construction;
                changed = true;
            }
        }
        for &index in circles {
            if let Some(circle) = self.circles.get_mut(index)
                && circle.construction != construction
            {
                circle.construction = construction;
                changed = true;
            }
        }
        changed
    }

    /// The construction objects of the draft as the curves the tessellation must never let a
    /// triangle cross: every construction line (straight or an arc edge) and, for a construction
    /// circle, its two half-turn arcs - counter-clockwise, so sampling them closes the loop.
    pub(crate) fn construction_edges(&self) -> Vec<Edge> {
        let mut edges = Vec::new();
        for line in self.lines.iter().filter(|line| line.construction) {
            edges.push(self.line_edge(*line));
        }
        for circle in self.circles.iter().filter(|circle| circle.construction) {
            let center = self.circle_center(*circle);
            edges.push(circle_half_edge(center, circle.radius, 0));
            edges.push(circle_half_edge(center, circle.radius, 1));
        }
        edges
    }

    /// The edge `line` runs along, in the section plane: a straight segment, or an arc edge on
    /// its own circle.
    pub(crate) fn line_edge(&self, line: DraftLine) -> Edge {
        let (start, end) = self.line_points(line);
        line_edge(line, start, end)
    }

    /// Moves the local density edits back onto the objects they were placed on, as the draft
    /// stands now (`section mesh density`): a site follows its point, a curve its line (straight
    /// or an arc edge) or its circle half, re-sampled from the object's current geometry. An edit
    /// whose object is gone is dropped. The section view calls this before every mesh rebuild, so
    /// the higher density keeps affecting the same object while the outline is edited.
    pub(crate) fn reattach_density(&mut self) {
        let points = &self.points;
        let lines = &self.lines;
        let circles = &self.circles;
        self.tessellation.reattach_density(|target| match target {
            DensityTarget::Point(id) => points.get(id).copied().map(DensityShape::Point),
            DensityTarget::Line(id) => lines.get(id).map(|line| {
                DensityShape::Edge(line_edge(*line, points[line.start], points[line.end]))
            }),
            DensityTarget::Circle { id, half } => circles.get(id).map(|circle| {
                DensityShape::Edge(circle_half_edge(points[circle.center], circle.radius, half))
            }),
        });
    }

    /// Appends the **rectangle** two opposite corners `first` and `second` span: four straight
    /// edges joining its four corners, each corner a point of the draft (reused when the draft
    /// already holds it, like any line's ends).
    ///
    /// Answers whether it added anything: two corners sharing a `Y` or a `Z` make no rectangle
    /// (see [`rectangle_corners`]) and leave the draft untouched. The edges are not resolved
    /// here - the editor resolves the draft's intersections after the edit, like every other
    /// outline edit.
    pub(crate) fn push_rectangle(&mut self, first: DVec2, second: DVec2) -> bool {
        let Some(corners) = rectangle_corners(first, second) else {
            return false;
        };
        for index in 0..corners.len() {
            self.push_line(corners[index], corners[(index + 1) % corners.len()]);
        }
        true
    }

    /// Resolves the intersections of the draft's edges - straight lines and the arcs of fillets -
    /// and of its circles: the twin of the model's geometry cleaner.
    ///
    /// 1. **A point that lies on an edge splits it.** Every point of the draft strictly inside a
    ///    straight line or an arc (within [`ON_LINE_TOLERANCE`] of the curve and that far from
    ///    either end) cuts the edge in two at the point: `start -> point` keeps the edge's index,
    ///    its direction and its arc, and `point -> end` follows it directly. A point placed on a
    ///    line or an arc therefore becomes a corner of the outline, and an edge drawn onto a
    ///    point is cut there instead of passing beside it. A circle's centre that no edge uses is
    ///    not a contour vertex and cuts nothing.
    /// 2. **Two edges that cross get a point where they meet.** Both are cut at a new point at
    ///    the crossing - a strict crossing of the two interiors, away from either end, neither
    ///    sharing an end, tangent, parallel nor on the same circle (those share a stretch instead,
    ///    and rule 1 cuts them where a point of the draft touches them).
    /// 3. **Circles.** An edge that crosses a circle's circumference is cut at a new point there,
    ///    and a circle that holds **two or more points on its circumference** - the crossings of
    ///    the edges through it, or points of the draft lying on it - is **cut into arc edges**
    ///    between them, in the order they run round it, on its own centre and radius; its centre
    ///    point goes when nothing else uses it. A circle nothing crosses twice stays a circle.
    ///    Two circles that cross cut each other the same way: both are cut into arcs between the
    ///    two points they meet at.
    ///
    /// The rules repeat until none changes anything, because one feeds the other: a crossing's
    /// new point can cut a third edge, a cut leaves halves a later crossing divides again, and a
    /// circle turned into arcs is split at every other point that already lay on its
    /// circumference.
    ///
    /// This is a **pass** over the draft, like the model's cleaner over the structure: the raw
    /// edit primitives ([`Self::push_line`], [`Self::push_point`], [`Self::apply_corner`]) never
    /// run it, so a stored section read back ([`Self::push_edge`], [`Self::push_circle`]) is not
    /// re-cut, and an undo restores the snapshots it saved. The editor runs it after the edits
    /// that change the outline and prints what it answers.
    pub(crate) fn resolve_intersections(&mut self) -> Vec<Split> {
        let mut splits = Vec::new();
        for _ in 0..MAX_SPLIT_PASSES {
            let mut changed = false;
            while splits.len() < MAX_SPLITS {
                let Some((line, point)) = self.point_on_an_edge() else {
                    break;
                };
                if !self.split_line_at(line, point) {
                    break;
                }
                splits.push(Split {
                    at: self.points[point],
                    kind: SplitKind::Point,
                });
                changed = true;
            }
            while splits.len() < MAX_SPLITS {
                let Some((first, second, crossing)) = self.crossing_edges() else {
                    break;
                };
                let point = self.push_point(crossing);
                let at = self.points[point];
                // The later line first: inserting the first line's second half shifts the lines
                // behind it, never the ones before it.
                if !(self.split_line_at(second, point) && self.split_line_at(first, point)) {
                    break;
                }
                splits.push(Split {
                    at,
                    kind: SplitKind::Crossing,
                });
                changed = true;
            }
            while splits.len() < MAX_SPLITS {
                let Some((line, crossing)) = self.edge_crossing_circle() else {
                    break;
                };
                let point = self.push_point(crossing);
                let at = self.points[point];
                if !self.split_line_at(line, point) {
                    break;
                }
                splits.push(Split {
                    at,
                    kind: SplitKind::Circle,
                });
                changed = true;
            }
            while splits.len() < MAX_SPLITS {
                let Some((first, second, first_at, second_at)) = self.crossing_circles() else {
                    break;
                };
                // The later circle first: removing the first one shifts the circles behind it.
                if !(self.cut_circle(second, first_at, second_at)
                    && self.cut_circle(first, first_at, second_at))
                {
                    break;
                }
                splits.push(Split {
                    at: first_at,
                    kind: SplitKind::Circles(second_at),
                });
                changed = true;
            }
            while splits.len() < MAX_SPLITS {
                // A circle the edges through it (or points lying on it) meet at two points or
                // more is cut into arcs there - the arc of a cut circle a click can select.
                let Some((circle, points)) = self.circle_with_points() else {
                    break;
                };
                let at = self.points[points[0]];
                let count = points.len();
                if !self.cut_circle_at(circle, &points) {
                    break;
                }
                splits.push(Split {
                    at,
                    kind: SplitKind::CircleCut(count),
                });
                changed = true;
            }
            if !changed {
                break;
            }
        }
        splits
    }

    /// The first edge of the draft and the point of the draft that lies strictly inside it, in
    /// edge then point order: a straight line or an arc.
    ///
    /// A circle's centre no edge uses is not a contour vertex, so it is not a point the outline
    /// is cut at: a circle centred on an edge leaves the edge whole.
    fn point_on_an_edge(&self) -> Option<(usize, usize)> {
        for (index, line) in self.lines.iter().enumerate() {
            if line.construction {
                continue;
            }
            let (start, end) = self.line_points(*line);
            for (id, point) in self.points.iter().enumerate() {
                if id == line.start || id == line.end {
                    continue;
                }
                if self.degree(id) == 0 && self.is_circle_center(id) {
                    continue;
                }
                let inside = match line.arc {
                    None => on_open_segment(start, end, *point),
                    Some(arc) => point_on_open_arc(arc, start, end, *point),
                };
                if inside {
                    return Some((index, id));
                }
            }
        }
        None
    }

    /// The first pair of edges that cross strictly inside both without sharing an endpoint, with
    /// the point they cross at, in edge order.
    fn crossing_edges(&self) -> Option<(usize, usize, DVec2)> {
        for (first_index, first) in self.lines.iter().enumerate() {
            if first.construction {
                continue;
            }
            for (offset, second) in self.lines[first_index + 1..].iter().enumerate() {
                if second.construction {
                    continue;
                }
                // Edges that share an end meet there, not strictly inside: the check of each
                // curve excludes its own ends, and two curves that cross twice (two arcs or a
                // line and a circle) still find the other crossing - the halves a first cut
                // left share the point it was cut at.
                if let Some(at) = self.edge_crossing(*first, *second) {
                    return Some((first_index, first_index + 1 + offset, at));
                }
            }
        }
        None
    }

    /// The first crossing of the two edges, or `None` when their interiors do not cross: they are
    /// apart, parallel, on the same circle or tangent.
    fn edge_crossing(&self, first: DraftLine, second: DraftLine) -> Option<DVec2> {
        let (a1, a2) = self.line_points(first);
        let (b1, b2) = self.line_points(second);
        match (first.arc, second.arc) {
            (None, None) => crossing_point(a1, a2, b1, b2),
            (None, Some(arc)) => segment_circle(a1, a2, arc.center, arc.radius)
                .into_iter()
                .find(|point| point_on_open_arc(arc, b1, b2, *point)),
            (Some(arc), None) => segment_circle(b1, b2, arc.center, arc.radius)
                .into_iter()
                .find(|point| point_on_open_arc(arc, a1, a2, *point)),
            (Some(a), Some(b)) => circle_circle(a.center, a.radius, b.center, b.radius)
                .into_iter()
                .flatten()
                .find(|point| {
                    point_on_open_arc(a, a1, a2, *point) && point_on_open_arc(b, b1, b2, *point)
                }),
        }
    }

    /// The first edge that crosses the circumference of a circle of the draft, with the point it
    /// crosses at: the edge in edge order and the circle in creation order.
    ///
    /// An edge that lies on the circle itself (an arc of the same centre and radius) shares the
    /// whole circle with it and crosses nothing.
    fn edge_crossing_circle(&self) -> Option<(usize, DVec2)> {
        for (index, line) in self.lines.iter().enumerate() {
            if line.construction {
                continue;
            }
            let (start, end) = self.line_points(*line);
            for circle in &self.circles {
                if circle.construction {
                    continue;
                }
                let center = self.circle_center(*circle);
                let crossing = match line.arc {
                    None => segment_circle(start, end, center, circle.radius)
                        .into_iter()
                        .next(),
                    Some(arc) => {
                        if same_circle(arc, center, circle.radius) {
                            continue;
                        }
                        circle_circle(arc.center, arc.radius, center, circle.radius)
                            .into_iter()
                            .flatten()
                            .find(|point| point_on_open_arc(arc, start, end, *point))
                    }
                };
                if let Some(at) = crossing {
                    return Some((index, at));
                }
            }
        }
        None
    }

    /// The first pair of circles that cross, with the two points they cross at: the circles in
    /// index order.
    fn crossing_circles(&self) -> Option<(usize, usize, DVec2, DVec2)> {
        for (first_index, first) in self.circles.iter().enumerate() {
            if first.construction {
                continue;
            }
            let first_center = self.circle_center(*first);
            for (offset, second) in self.circles[first_index + 1..].iter().enumerate() {
                if second.construction {
                    continue;
                }
                let second_center = self.circle_center(*second);
                if let Some([first_at, second_at]) =
                    circle_circle(first_center, first.radius, second_center, second.radius)
                {
                    return Some((first_index, first_index + 1 + offset, first_at, second_at));
                }
            }
        }
        None
    }

    /// The first circle that holds at least two points of the draft on its circumference, with
    /// the circle's index and those points' ids in the order they run round it - by angle about
    /// its centre, so the arcs between them are counter-clockwise.
    ///
    /// A point that is only a circle's centre is not a contour vertex and does not count, the
    /// point rule's own exception; two points closer than [`ON_LINE_TOLERANCE`] along the circle
    /// are one cut, never a sliver of an arc.
    fn circle_with_points(&self) -> Option<(usize, Vec<usize>)> {
        for (index, circle) in self.circles.iter().enumerate() {
            if circle.construction {
                continue;
            }
            let center = self.circle_center(*circle);
            let mut around: Vec<(f64, usize)> = self
                .points
                .iter()
                .enumerate()
                .filter(|(id, point)| {
                    ((**point - center).length() - circle.radius).abs() <= ON_LINE_TOLERANCE
                        && !(self.degree(*id) == 0 && self.is_circle_center(*id))
                })
                .map(|(id, point)| ((point.y - center.y).atan2(point.x - center.x), id))
                .collect();
            if around.len() < 2 {
                continue;
            }
            around.sort_by(|left, right| left.0.total_cmp(&right.0));
            let mut points: Vec<usize> = Vec::with_capacity(around.len());
            for (_, id) in around {
                let apart = points.last().is_none_or(|last| {
                    (self.points[*last] - self.points[id]).length() > ON_LINE_TOLERANCE
                });
                if apart {
                    points.push(id);
                }
            }
            if points.len() > 2
                && (self.points[points[0]] - self.points[points[points.len() - 1]]).length()
                    <= ON_LINE_TOLERANCE
            {
                points.pop();
            }
            if points.len() >= 2 {
                return Some((index, points));
            }
        }
        None
    }

    /// Cuts the circle with index `circle` into arc edges between the points `points` the draft
    /// already holds (their ids, in the order they run round it): one arc from each point to the
    /// next and the last back to the first, all counter-clockwise on the circle's own centre and
    /// radius, so together they are the whole circle. The circle leaves the draft, and its centre
    /// point is deleted when no edge and no other circle uses it. Answers whether the circle was
    /// cut.
    fn cut_circle_at(&mut self, circle: usize, points: &[usize]) -> bool {
        let ends: Vec<DVec2> = points
            .iter()
            .filter_map(|id| self.points.get(*id).copied())
            .collect();
        if ends.len() != points.len() {
            return false;
        }
        self.cut_circle_through(circle, &ends)
    }

    /// The same cut of the circle with index `circle` between points given as positions in the
    /// section plane - a crossing circle's two points, which the cut itself adds to the draft.
    fn cut_circle_through(&mut self, circle: usize, points: &[DVec2]) -> bool {
        if points.len() < 2 {
            return false;
        }
        let Some(target) = self.circles.get(circle).copied() else {
            return false;
        };
        let center = self.points[target.center];
        let arc = DraftArc {
            center,
            radius: target.radius,
            ccw: true,
        };
        let first = self.lines.len();
        self.circles.remove(circle);
        for (index, start) in points.iter().enumerate() {
            let end = points[(index + 1) % points.len()];
            if target.construction {
                let _ = self.push_construction_edge(*start, end, Some(arc));
            } else {
                let _ = self.push_edge(*start, end, Some(arc));
            }
        }
        // The local density laid on the circle follows the arcs it was cut into, and the circles
        // behind it have moved down one index.
        let count = self.lines.len() - first;
        self.tessellation.cut_circle(circle, first, count);
        if self.degree(target.center) == 0 && !self.is_circle_center(target.center) {
            self.remove(
                &BTreeSet::from([target.center]),
                &BTreeSet::new(),
                &BTreeSet::new(),
            );
        }
        true
    }

    /// Cuts the circle with index `circle` into two arc edges between `first` and `second` - the
    /// two points a crossing circle meets it at: one arc runs from `first` to `second` and the
    /// other back, both counter-clockwise on the circle's own centre and radius, so together they
    /// are the whole circle. The circle leaves the draft, and its centre point is deleted when no
    /// edge and no other circle uses it. Answers whether the circle was cut.
    fn cut_circle(&mut self, circle: usize, first: DVec2, second: DVec2) -> bool {
        if first.distance(second) <= ON_LINE_TOLERANCE {
            return false;
        }
        self.cut_circle_through(circle, &[first, second])
    }

    /// Splits the line with index `line` at the point with id `point`, which must lie strictly
    /// inside it: the line keeps its index, its direction and its arc as `start -> point`, and
    /// the second half `point -> end` follows it directly in the drawing order. Answers whether
    /// the line was split - a point that is an end of the line, or a line the draft does not
    /// hold, changes nothing.
    fn split_line_at(&mut self, line: usize, point: usize) -> bool {
        let Some(edge) = self.lines.get(line).copied() else {
            return false;
        };
        if edge.start == point || edge.end == point {
            return false;
        }
        self.lines[line] = DraftLine {
            start: edge.start,
            end: point,
            arc: edge.arc,
            construction: edge.construction,
        };
        self.lines.insert(
            line + 1,
            DraftLine {
                start: point,
                end: edge.end,
                arc: edge.arc,
                construction: edge.construction,
            },
        );
        // The local density laid on the line follows both halves of the split, and the indices of
        // the lines behind it have moved up one.
        self.tessellation.split_line(line);
        true
    }

    /// The point two lines of the draft share, if they meet at one.
    ///
    /// The corner of a fillet or a chamfer: two lines that end at one point of the draft. Lines
    /// that do not meet at a point of the draft have no corner - [`Self::resolve_intersections`]
    /// gives every crossing a point, and a fillet cuts at the point the two lines really share.
    pub(crate) fn shared_point(&self, first: usize, second: usize) -> Option<usize> {
        let a = self.lines.get(first)?;
        let b = self.lines.get(second)?;
        [a.start, a.end]
            .into_iter()
            .find(|id| *id == b.start || *id == b.end)
    }

    /// The fillet or chamfer of the corner `first` and `second` make, rounded with `size` metres:
    /// the pure plan of the edit, or why the geometry cannot take it.
    ///
    /// `size` is the **radius** of a fillet - tangent to both lines - or the **distance** of a
    /// chamfer, measured from the corner along both lines. The corner is the point the two lines
    /// share: a straight line each, one interior angle `θ`, a trim of `r / tan(θ / 2)` along each
    /// line for a fillet (the arc's centre on the bisector at `r / sin(θ / 2)` from the corner) and
    /// the size itself for a chamfer. The trim has to stay short of both far ends, or the operation
    /// is refused: a corner cannot be rounded with more than the lines it is made of.
    ///
    /// # Errors
    ///
    /// [`CornerError`] when the two lines are not two straight lines that meet at a point, when
    /// they are collinear, or when the size is not a positive length short enough for both lines.
    pub(crate) fn corner(
        &self,
        first: usize,
        second: usize,
        size: f64,
        kind: CornerKind,
    ) -> Result<Corner, CornerError> {
        if first == second {
            return Err(CornerError::NotTwoLines);
        }
        let (Some(a), Some(b)) = (self.lines.get(first), self.lines.get(second)) else {
            return Err(CornerError::NotTwoLines);
        };
        if a.arc.is_some() || b.arc.is_some() {
            return Err(CornerError::NotStraight);
        }
        let point = self
            .shared_point(first, second)
            .ok_or(CornerError::NoIntersection)?;
        if !(size.is_finite() && size > SAME_POINT) {
            return Err(CornerError::NotPositive);
        }
        let corner = self.points[point];
        let far = |line: &DraftLine| {
            if line.start == point {
                self.points[line.end]
            } else {
                self.points[line.start]
            }
        };
        let va = far(a) - corner;
        let vb = far(b) - corner;
        let (la, lb) = (va.length(), vb.length());
        if la <= SAME_POINT || lb <= SAME_POINT {
            return Err(CornerError::NoCorner);
        }
        let ua = va / la;
        let ub = vb / lb;
        // The interior angle at the corner: a straight line (`π`) or a fold-back (`0`) makes none.
        let theta = ua.dot(ub).clamp(-1.0, 1.0).acos();
        if theta <= 1e-6 || std::f64::consts::PI - theta <= 1e-6 {
            return Err(CornerError::NoCorner);
        }
        let half = theta * 0.5;
        let (sin, cos) = half.sin_cos();
        let trim = match kind {
            CornerKind::Fillet => size * cos / sin,
            CornerKind::Chamfer => size,
        };
        if trim <= SAME_POINT {
            return Err(CornerError::NotPositive);
        }
        if trim >= la - SAME_POINT || trim >= lb - SAME_POINT {
            return Err(CornerError::TooLarge);
        }
        let first_end = corner + ua * trim;
        let second_end = corner + ub * trim;
        let arc = match kind {
            CornerKind::Fillet => {
                // The two directions never cancel: the corner angle stays clear of a straight
                // line, so `ua + ub` has a length.
                let bisector = (ua + ub).try_normalize().unwrap_or(ua);
                let center = corner + bisector * (size / sin);
                let ccw = (first_end - center).perp_dot(second_end - center) > 0.0;
                Some(DraftArc {
                    center,
                    radius: size,
                    ccw,
                })
            }
            CornerKind::Chamfer => None,
        };
        Ok(Corner {
            lines: [first, second],
            point,
            first: first_end,
            second: second_end,
            arc,
        })
    }

    /// The circle whose centre is `center` (metres) and radius `radius`, the closed loop it bounds.
    ///
    /// A full circle is two half-turn arcs, counter-clockwise, so the loop winds the way an
    /// outline is expected to.
    pub(crate) fn circle_loop(center: DVec2, radius: f64) -> Loop {
        let mut outline = Outline::new(center + DVec2::new(radius, 0.0));
        outline.arc(center - DVec2::new(radius, 0.0), center, radius, true);
        outline.arc(center + DVec2::new(radius, 0.0), center, radius, true);
        outline
            .close()
            .expect("the two half turns come back to where the circle started")
    }

    /// Rounds the corner `first` and `second` make off with `size` metres: the two lines end at
    /// their tangent points, an arc (a fillet) or a straight cut (a chamfer) joins them, and the
    /// **old corner point is deleted** when no other edge or circle uses it.
    ///
    /// Everything is decided by [`Self::corner`] before a single point moves, so a refused corner
    /// leaves the draft exactly as it was.
    ///
    /// # Errors
    ///
    /// [`CornerError`] as [`Self::corner`] answers it.
    pub(crate) fn round_corner(
        &mut self,
        first: usize,
        second: usize,
        size: f64,
        kind: CornerKind,
    ) -> Result<(), CornerError> {
        let corner = self.corner(first, second, size, kind)?;
        self.apply_corner(&corner);
        Ok(())
    }

    /// Applies a corner [`Self::corner`] computed: the two lines end at the tangent points, the
    /// arc or the straight cut joins them, and the corner point goes once nothing uses it.
    fn apply_corner(&mut self, corner: &Corner) {
        // A corner rounded between two construction edges stays construction; any other fillet
        // or chamfer is part of the contour.
        let construction = corner
            .lines
            .iter()
            .all(|line| self.lines.get(*line).is_some_and(|edge| edge.construction));
        let first = self.push_point(corner.first);
        let second = self.push_point(corner.second);
        for (line, end) in corner.lines.iter().zip([first, second]) {
            let edge = &mut self.lines[*line];
            if edge.start == corner.point {
                edge.start = end;
            } else {
                edge.end = end;
            }
        }
        self.lines.push(DraftLine {
            start: first,
            end: second,
            arc: corner.arc,
            construction,
        });
        let used = self
            .lines
            .iter()
            .any(|line| line.start == corner.point || line.end == corner.point)
            || self
                .circles
                .iter()
                .any(|circle| circle.center == corner.point);
        if !used {
            self.remove(
                &BTreeSet::from([corner.point]),
                &BTreeSet::new(),
                &BTreeSet::new(),
            );
        }
    }

    /// Every point of the draft, in the order it was created.
    pub(crate) fn endpoints(&self) -> impl Iterator<Item = DVec2> + '_ {
        self.points.iter().copied()
    }

    /// What translating the points `points` by `by` does to the draft, in metres: where every
    /// moved point lands and the arc of every arc edge afterwards - without changing anything.
    ///
    /// A point a line runs through carries the line with it - the endpoints *are* the geometry -
    /// so moving the ends of a line moves the line. An **arc edge** follows its own ends in three
    /// ways:
    ///
    /// - neither end moved: the arc stays;
    /// - both ends moved by the same offset: the whole arc translates - its centre moves with
    ///   them and its radius and turn are kept;
    /// - **one end moved**: the edge is **refitted through its old midpoint** - the circle through
    ///   the moved end, the end that stayed and the point half way along the old arc - so the
    ///   bulge the edge had is kept and the moved end lands exactly where the move aims it. Every
    ///   arc edge is its own piece, so a circle cut into arcs refits each piece through its own
    ///   midpoint; and when the three points lie on one line (or two of them coincide) no circle
    ///   passes through them and the edge becomes its straight chord.
    ///
    /// An index the draft does not hold is ignored.
    pub(crate) fn move_plan(&self, points: &[usize], by: DVec2) -> MovePlan {
        let set: BTreeSet<usize> = points
            .iter()
            .copied()
            .filter(|id| *id < self.points.len())
            .collect();
        let moved: Vec<(usize, DVec2)> =
            set.iter().map(|id| (*id, self.points[*id] + by)).collect();
        let at = |id: usize| -> DVec2 {
            if set.contains(&id) {
                self.points[id] + by
            } else {
                self.points[id]
            }
        };
        let arcs: Vec<(usize, Option<DraftArc>)> = self
            .lines
            .iter()
            .enumerate()
            .filter_map(|(index, line)| {
                let arc = line.arc?;
                let after = match (set.contains(&line.start), set.contains(&line.end)) {
                    (false, false) => Some(arc),
                    (true, true) => Some(DraftArc {
                        center: arc.center + by,
                        ..arc
                    }),
                    (true, false) | (false, true) => {
                        // The midpoint is taken on the arc **as it was**: the refit keeps the
                        // bulge the user sees.
                        let (from, to) = self.line_points(*line);
                        let middle = arc_point(arc, from, to, 0.5);
                        refit_arc(at(line.start), at(line.end), middle)
                    }
                };
                Some((index, after))
            })
            .collect();
        MovePlan {
            points: moved,
            arcs,
        }
    }

    /// Every handle of the draft, in line order: each arc edge's **middle** and, once per circle
    /// (`same_circle`), the **centre** of the circle it runs on.
    ///
    /// A straight edge has none, and an arc edge of no radius has none either; a handle is derived
    /// from the arc, so nothing of it is stored.
    pub(crate) fn arc_handles(&self) -> Vec<ArcHandleSpot> {
        let mut spots: Vec<ArcHandleSpot> = Vec::new();
        for (index, line) in self.lines.iter().enumerate() {
            let Some(arc) = line.arc else {
                continue;
            };
            if arc.radius <= SAME_POINT {
                continue;
            }
            let (from, to) = self.line_points(*line);
            spots.push(ArcHandleSpot {
                line: index,
                handle: ArcHandle::Middle,
                at: arc_point(arc, from, to, 0.5),
            });
            let shared = self.lines[..index].iter().any(|earlier| {
                earlier
                    .arc
                    .is_some_and(|other| same_circle(other, arc.center, arc.radius))
            });
            if !shared {
                spots.push(ArcHandleSpot {
                    line: index,
                    handle: ArcHandle::Center,
                    at: arc.center,
                });
            }
        }
        spots
    }

    /// Where the handle `handle` of the arc edge `line` sits, in metres; `None` when the line is
    /// no arc edge.
    pub(crate) fn arc_handle_position(&self, line: usize, handle: ArcHandle) -> Option<DVec2> {
        let edge = self.lines.get(line)?;
        let arc = edge.arc?;
        Some(match handle {
            ArcHandle::Middle => self.line_middle(*edge),
            ArcHandle::Center => arc.center,
        })
    }

    /// The geometry a **centre-handle** move of the arc edge `line` carries: every point on the
    /// circle's circumference (the cut points and the ends of the arcs on it) and every arc edge
    /// on that circle (`same_circle`) - what translates together with the centre. Empty when the
    /// line is no arc edge.
    pub(crate) fn arc_circle_geometry(&self, line: usize) -> (Vec<usize>, Vec<usize>) {
        let Some(arc) = self.lines.get(line).and_then(|edge| edge.arc) else {
            return (Vec::new(), Vec::new());
        };
        let points = (0..self.points.len())
            .filter(|id| {
                ((self.points[*id] - arc.center).length() - arc.radius).abs() <= ON_LINE_TOLERANCE
            })
            .collect();
        let lines = self
            .lines
            .iter()
            .enumerate()
            .filter(|(_, edge)| {
                edge.arc
                    .is_some_and(|other| same_circle(other, arc.center, arc.radius))
            })
            .map(|(index, _)| index)
            .collect();
        (points, lines)
    }

    /// What moving the handle `handle` of the arc edge `line` to `at` (in the section plane, SI
    /// metres) does to the draft, without changing anything.
    ///
    /// - The **middle** handle makes the edge the arc through its two ends and `at` - the circle
    ///   of those three points, turned so `at` lies on the arc - and the ends stay where they
    ///   are. When the three points lie on one line (or `at` is one of the ends) no circle passes
    ///   through them and the edge becomes its straight chord.
    /// - The **centre** handle translates the whole circle: every arc edge on it (`same_circle`)
    ///   keeps its radius and turn, every point on its circumference moves with it - the cut
    ///   points and the ends of the lines that meet them - and an arc on **another** circle that
    ///   shared a moved point is refitted through its old midpoint.
    ///
    /// # Errors
    ///
    /// [`ArcHandleError::Missing`] when the draft holds no such line and
    /// [`ArcHandleError::NotAnArc`] when the line is straight. The draft is untouched then.
    pub(crate) fn arc_handle_plan(
        &self,
        line: usize,
        handle: ArcHandle,
        at: DVec2,
    ) -> Result<ArcHandlePlan, ArcHandleError> {
        let Some(edge) = self.lines.get(line).copied() else {
            return Err(ArcHandleError::Missing);
        };
        let Some(arc) = edge.arc else {
            return Err(ArcHandleError::NotAnArc);
        };
        match handle {
            ArcHandle::Middle => {
                let (from, to) = self.line_points(edge);
                let after = refit_arc(from, to, at);
                // A refit that rebuilds the very circle the edge runs on changes nothing.
                let unchanged = after.is_some_and(|new| {
                    same_circle(new, arc.center, arc.radius) && new.ccw == arc.ccw
                });
                Ok(if unchanged {
                    ArcHandlePlan::default()
                } else {
                    ArcHandlePlan {
                        points: Vec::new(),
                        arcs: vec![(line, after)],
                    }
                })
            }
            ArcHandle::Center => {
                let by = at - arc.center;
                if by.length() <= SAME_POINT {
                    return Ok(ArcHandlePlan::default());
                }
                let (circle_points, circle_lines) = self.arc_circle_geometry(line);
                let set: BTreeSet<usize> = circle_points.iter().copied().collect();
                let points: Vec<(usize, DVec2)> = circle_points
                    .iter()
                    .map(|id| (*id, self.points[*id] + by))
                    .collect();
                let at_point = |id: usize| -> DVec2 {
                    if set.contains(&id) {
                        self.points[id] + by
                    } else {
                        self.points[id]
                    }
                };
                let mut arcs: Vec<(usize, Option<DraftArc>)> = Vec::new();
                for (index, other) in self.lines.iter().enumerate() {
                    let Some(other_arc) = other.arc else {
                        continue;
                    };
                    if circle_lines.contains(&index) {
                        arcs.push((
                            index,
                            Some(DraftArc {
                                center: arc.center + by,
                                ..other_arc
                            }),
                        ));
                    } else if set.contains(&other.start) || set.contains(&other.end) {
                        // An arc on another circle that shared a moved point has lost an end off
                        // its own circle: it is refitted through its old midpoint.
                        let middle = arc_point(
                            other_arc,
                            self.points[other.start],
                            self.points[other.end],
                            0.5,
                        );
                        arcs.push((
                            index,
                            refit_arc(at_point(other.start), at_point(other.end), middle),
                        ));
                    }
                }
                Ok(ArcHandlePlan { points, arcs })
            }
        }
    }

    /// Moves the handle `handle` of the arc edge `line` to `at` (in the section plane, SI
    /// metres), as [`Self::arc_handle_plan`] plans it; answers whether the draft changed.
    ///
    /// # Errors
    ///
    /// [`ArcHandleError`] as [`Self::arc_handle_plan`] lists it. The draft is untouched then.
    pub(crate) fn set_arc_handle(
        &mut self,
        line: usize,
        handle: ArcHandle,
        at: DVec2,
    ) -> Result<bool, ArcHandleError> {
        let plan = self.arc_handle_plan(line, handle, at)?;
        if plan.points.is_empty() && plan.arcs.is_empty() {
            return Ok(false);
        }
        for (id, point) in &plan.points {
            self.points[*id] = *point;
        }
        for (index, arc) in &plan.arcs {
            self.lines[*index].arc = *arc;
        }
        Ok(true)
    }

    /// Translates the points `points` by `by`, in the section plane; answers whether one moved.
    ///
    /// A point a line runs through carries the line with it - the endpoints *are* the geometry - so
    /// moving the ends of a line moves the line. An **arc edge** follows its own ends, as
    /// [`Self::move_plan`] plans it: both ends carried by the same move take the arc's centre
    /// along, and an arc whose **one** end moved is refitted through its old midpoint so the edge
    /// stays an arc through the end that stayed while the moved end lands where it was aimed (an
    /// exact degeneracy - three points on one line - straightens it into its chord). An index the
    /// draft does not hold is ignored.
    pub(crate) fn move_points(&mut self, points: &[usize], by: DVec2) -> bool {
        let plan = self.move_plan(points, by);
        if plan.points.is_empty() {
            return false;
        }
        for (id, at) in &plan.points {
            self.points[*id] = *at;
        }
        for (index, arc) in &plan.arcs {
            self.lines[*index].arc = *arc;
        }
        true
    }

    /// What transforming the points `points` by `transform` does to the draft, in metres - without
    /// changing anything.
    ///
    /// A point a line runs through carries the line with it, exactly as a move does, and an
    /// **arc edge** follows its own ends the same three ways with the transform applied:
    ///
    /// - neither end moved: the arc stays;
    /// - both ends moved: the whole arc takes the transform - its centre is transformed, its
    ///   radius scaled by the transform's factor and its turn reversed by a mirror;
    /// - **one end moved**: the edge is refitted through its old midpoint, the rule a move
    ///   follows, so the bulge the edge had is kept and the moved end lands where the transform
    ///   puts it.
    ///
    /// A **circle** centred on a moved point takes the transform with it: its centre moves and its
    /// radius is scaled by the transform's factor. An index the draft does not hold is ignored.
    pub(crate) fn transform_plan(
        &self,
        points: &[usize],
        transform: &PlaneTransform,
    ) -> TransformPlan {
        let set: BTreeSet<usize> = points
            .iter()
            .copied()
            .filter(|id| *id < self.points.len())
            .collect();
        let moved: Vec<(usize, DVec2)> = set
            .iter()
            .map(|id| (*id, transform.apply(self.points[*id])))
            .collect();
        let at = |id: usize| -> DVec2 {
            if set.contains(&id) {
                transform.apply(self.points[id])
            } else {
                self.points[id]
            }
        };
        let arcs: Vec<(usize, Option<DraftArc>)> = self
            .lines
            .iter()
            .enumerate()
            .filter_map(|(index, line)| {
                let arc = line.arc?;
                let after = match (set.contains(&line.start), set.contains(&line.end)) {
                    (false, false) => Some(arc),
                    (true, true) => Some(DraftArc {
                        center: transform.apply(arc.center),
                        radius: arc.radius * transform.radius_factor(),
                        ccw: arc.ccw != transform.reverses_turn(),
                    }),
                    (true, false) | (false, true) => {
                        let (from, to) = self.line_points(*line);
                        let middle = arc_point(arc, from, to, 0.5);
                        refit_arc(at(line.start), at(line.end), middle)
                    }
                };
                Some((index, after))
            })
            .collect();
        let circles: Vec<(usize, f64)> = self
            .circles
            .iter()
            .enumerate()
            .filter(|(_, circle)| set.contains(&circle.center))
            .map(|(index, circle)| (index, circle.radius * transform.radius_factor()))
            .collect();
        TransformPlan {
            points: moved,
            arcs,
            circles,
        }
    }

    /// Applies `transform` to the points `points` of the draft, as [`Self::transform_plan`] plans
    /// it; answers whether anything moved.
    ///
    /// A point a line runs through carries the line with it, the arc edges follow their own ends
    /// (rigidly when both moved, refitted through the old midpoint when one did) and a circle
    /// centred on a moved point takes the transform's scale with it. An index the draft does not
    /// hold is ignored.
    pub(crate) fn transform_points(
        &mut self,
        points: &[usize],
        transform: &PlaneTransform,
    ) -> bool {
        let plan = self.transform_plan(points, transform);
        if plan.points.is_empty() {
            return false;
        }
        for (id, at) in &plan.points {
            self.points[*id] = *at;
        }
        for (index, arc) in &plan.arcs {
            self.lines[*index].arc = *arc;
        }
        for (index, radius) in &plan.circles {
            self.circles[*index].radius = *radius;
        }
        true
    }

    /// What copying the points `points` and the lines `lines` (draft indices) under `transform`
    /// adds to the draft, in metres - without changing anything.
    ///
    /// Every picked line is copied with **both of its ends**: two picked lines that share a point
    /// share the one copy of it, as the two originals share theirs, and an arc edge keeps its
    /// circle - the centre transformed, the radius scaled by the transform's factor and the turn
    /// reversed by a mirror. A picked point no picked line names is copied as a point of its own -
    /// it may be a circle's centre, and every circle centred on a copied point is copied with the
    /// new centre, its radius scaled like an arc's. Nothing that was not picked is copied; the
    /// originals stay where they are. `section copy by` passes a translation and `section
    /// symmetry` a reflection across its two axis points.
    pub(crate) fn copy_plan(
        &self,
        points: &[usize],
        lines: &[usize],
        transform: &PlaneTransform,
    ) -> CopyPlan {
        let mut plan = CopyPlan {
            points: Vec::new(),
            lines: Vec::new(),
            circles: Vec::new(),
        };
        let mut copied: Vec<Option<usize>> = vec![None; self.points.len()];
        let place = |plan: &mut CopyPlan, copied: &mut [Option<usize>], id: usize| -> usize {
            if let Some(copy) = copied[id] {
                return copy;
            }
            let copy = plan.points.len();
            plan.points.push(transform.apply(self.points[id]));
            copied[id] = Some(copy);
            copy
        };
        for index in lines.iter().copied().filter(|id| *id < self.lines.len()) {
            let line = self.lines[index];
            let start = place(&mut plan, &mut copied, line.start);
            let end = place(&mut plan, &mut copied, line.end);
            plan.lines.push(DraftLine {
                start,
                end,
                arc: line.arc.map(|arc| DraftArc {
                    center: transform.apply(arc.center),
                    radius: arc.radius * transform.radius_factor(),
                    ccw: arc.ccw != transform.reverses_turn(),
                }),
                construction: line.construction,
            });
        }
        for id in points.iter().copied().filter(|id| *id < self.points.len()) {
            place(&mut plan, &mut copied, id);
        }
        for circle in &self.circles {
            if let Some(center) = copied[circle.center] {
                plan.circles.push(DraftCircle {
                    center,
                    radius: circle.radius * transform.radius_factor(),
                    construction: circle.construction,
                });
            }
        }
        plan
    }

    /// Copies the points `points` and the lines `lines` under `transform`, as
    /// [`Self::copy_plan`] plans it; answers whether anything was added.
    ///
    /// A copy that lands on a point the draft already holds shares it (`push_point`), exactly as a
    /// line drawn there would; the identity copies nothing. The copies are appended after the
    /// geometry that was there, so the ids of the originals are untouched.
    pub(crate) fn copy_points(
        &mut self,
        points: &[usize],
        lines: &[usize],
        transform: &PlaneTransform,
    ) -> bool {
        if *transform == PlaneTransform::IDENTITY {
            return false;
        }
        let plan = self.copy_plan(points, lines, transform);
        if plan.points.is_empty() && plan.lines.is_empty() && plan.circles.is_empty() {
            return false;
        }
        let mut placed = Vec::with_capacity(plan.points.len());
        for at in &plan.points {
            placed.push(self.push_point(*at));
        }
        for line in &plan.lines {
            self.lines.push(DraftLine {
                start: placed[line.start],
                end: placed[line.end],
                arc: line.arc,
                construction: line.construction,
            });
        }
        for circle in &plan.circles {
            self.circles.push(DraftCircle {
                center: placed[circle.center],
                radius: circle.radius,
                construction: circle.construction,
            });
        }
        true
    }

    /// What **offsetting** the points `points` and the lines `lines` (draft indices) by `distance`
    /// adds to the draft, in metres - without changing anything.
    ///
    /// The offset **copies**: the originals stay where they are, and the copy is placed at
    /// `distance` from them (the perpendicular distance between each new edge and the edge it
    /// was made from). The sign names the side:
    ///
    /// - **negative is the inner side**, positive the outer one. The picked lines are read as
    ///   **chains** (an open chain closed by the chord from its last point to its first, or a
    ///   closed contour): the region the chain encloses is the **inside** - the interior of the
    ///   closed angle two lines form, the inside of a contour - and the outside is the rest. A
    ///   chain that encloses no area at all (a single line, a straight run) has no inside: its
    ///   positive side is the **left** of the line's own start→end direction;
    /// - an **arc edge** offsets to the concentric arc of the same sweep: its radius grows by
    ///   `distance` on the outer side and shrinks by it on the inner one, and its ends follow
    ///   their own rays, so a fillet stays tangent to the two lines it rounds;
    /// - a **circle** centred on a picked point is copied at `radius + distance`, concentric -
    ///   its outside is positive;
    /// - a **corner** of two picked lines moves to where their offset curves meet - two offset
    ///   lines cross, an offset line crosses an offset arc's circle, two offset circles cross - so
    ///   the L of two lines offsets to a smaller (or larger) L of the same shape. The free end of
    ///   a chain moves along its own normal.
    ///
    /// A picked point that is neither on a picked line nor a circle's centre is ignored. Every
    /// refusal is an [`OffsetError`]: a zero distance, a pick with nothing to offset, lines that
    /// branch (three meet at a point), an edge the distance would collapse or turn inside out,
    /// or a corner whose offset curves no longer meet.
    ///
    /// # Errors
    ///
    /// [`OffsetError::Zero`] for a distance of zero or one that is not a number,
    /// [`OffsetError::Nothing`] when the pick holds neither a line nor a circle,
    /// [`OffsetError::Branching`] when three picked lines meet at a point,
    /// [`OffsetError::Collapsed`] or [`OffsetError::NoJoin`] when the distance does not fit the
    /// geometry.
    pub(crate) fn offset_plan(
        &self,
        points: &[usize],
        lines: &[usize],
        distance: f64,
    ) -> Result<CopyPlan, OffsetError> {
        if !distance.is_finite() || distance.abs() <= SAME_POINT {
            return Err(OffsetError::Zero);
        }
        let sides = self.offset_sides(lines)?;
        let picked: BTreeSet<usize> = points
            .iter()
            .copied()
            .filter(|id| *id < self.points.len())
            .collect();
        let circles: Vec<DraftCircle> = self
            .circles
            .iter()
            .copied()
            .filter(|circle| picked.contains(&circle.center))
            .collect();
        if sides.is_empty() && circles.is_empty() {
            return Err(OffsetError::Nothing);
        }
        // The curve each picked line moves to.
        let mut carriers: Vec<(usize, OffsetCarrier)> = Vec::with_capacity(sides.len());
        for side in &sides {
            let record = self.lines[side.line];
            let (start, end) = self.line_points(record);
            let carrier = match record.arc {
                None => OffsetCarrier::Line {
                    through: start + side.outer * distance,
                    direction: (end - start).try_normalize().unwrap_or(DVec2::X),
                    outer: side.outer,
                },
                Some(arc) => {
                    let radius = arc.radius + if side.outward { distance } else { -distance };
                    if radius <= SAME_POINT {
                        return Err(OffsetError::Collapsed);
                    }
                    OffsetCarrier::Arc {
                        center: arc.center,
                        radius,
                        before: arc.radius,
                    }
                }
            };
            carriers.push((side.line, carrier));
        }
        // Every point a picked line touches: a loose end moves along its line's normal, a corner
        // to where the two offset curves meet.
        let mut touching: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        for (index, (line, _)) in carriers.iter().enumerate() {
            let record = self.lines[*line];
            touching.entry(record.start).or_default().push(index);
            touching.entry(record.end).or_default().push(index);
        }
        let mut plan = CopyPlan {
            points: Vec::new(),
            lines: Vec::new(),
            circles: Vec::new(),
        };
        let mut placed: BTreeMap<usize, usize> = BTreeMap::new();
        for (id, at_most) in &touching {
            let at = self.points[*id];
            let target = match at_most.as_slice() {
                [one] => offset_end(&carriers[*one].1, at, distance),
                [first, second] => {
                    offset_join(&carriers[*first].1, &carriers[*second].1, at, distance)?
                }
                _ => return Err(OffsetError::Branching),
            };
            placed.insert(*id, plan.points.len());
            plan.points.push(target);
        }
        for (line, carrier) in &carriers {
            let record = self.lines[*line];
            let arc = match carrier {
                OffsetCarrier::Arc { center, radius, .. } => Some(DraftArc {
                    center: *center,
                    radius: *radius,
                    ccw: record.arc.is_some_and(|arc| arc.ccw),
                }),
                OffsetCarrier::Line { .. } => None,
            };
            let start = placed[&record.start];
            let end = placed[&record.end];
            // An edge whose new end fell behind its new start has turned inside out.
            let (old_start, old_end) = self.line_points(record);
            let along = (old_end - old_start).try_normalize().unwrap_or(DVec2::X);
            if (plan.points[end] - plan.points[start]).dot(along) <= SAME_POINT {
                return Err(OffsetError::Collapsed);
            }
            plan.lines.push(DraftLine {
                start,
                end,
                arc,
                construction: record.construction,
            });
        }
        // The circles centred on a picked point: concentric copies at their new radius, sharing
        // one centre copy when two circles were centred on the same point.
        let mut centres: BTreeMap<usize, usize> = BTreeMap::new();
        for circle in circles {
            let radius = circle.radius + distance;
            if radius <= SAME_POINT {
                return Err(OffsetError::Collapsed);
            }
            let center = *centres.entry(circle.center).or_insert_with(|| {
                let index = plan.points.len();
                plan.points.push(self.points[circle.center]);
                index
            });
            plan.circles.push(DraftCircle {
                center,
                radius,
                construction: circle.construction,
            });
        }
        Ok(plan)
    }

    /// Adds the **offset copy** of the points `points` and the lines `lines` by `distance`
    /// (metres, negative on the inner side), as [`Self::offset_plan`] plans it; answers whether
    /// anything was added.
    ///
    /// The copies are appended after the geometry that was there, so the ids of the originals are
    /// untouched and the originals stay where they are; a copy that lands on a point the draft
    /// already holds shares it (`push_point`). Nothing is touched when the plan is refused.
    ///
    /// # Errors
    ///
    /// The errors of [`Self::offset_plan`].
    pub(crate) fn offset_points(
        &mut self,
        points: &[usize],
        lines: &[usize],
        distance: f64,
    ) -> Result<bool, OffsetError> {
        let plan = self.offset_plan(points, lines, distance)?;
        let mut placed = Vec::with_capacity(plan.points.len());
        for at in &plan.points {
            placed.push(self.push_point(*at));
        }
        for line in &plan.lines {
            self.lines.push(DraftLine {
                start: placed[line.start],
                end: placed[line.end],
                arc: line.arc,
                construction: line.construction,
            });
        }
        for circle in &plan.circles {
            self.circles.push(DraftCircle {
                center: placed[circle.center],
                radius: circle.radius,
                construction: circle.construction,
            });
        }
        Ok(true)
    }

    /// The **signed distance** of `point` (metres) from the geometry the offset of the points
    /// `points` and the lines `lines` would move: positive on the outer side, negative on the
    /// inner one - the very sign [`Self::offset_plan`] takes - and the size of the perpendicular
    /// distance from the nearest picked line, arc edge or circle.
    ///
    /// A straight line and an arc edge read the distance to the curve they run on (the infinite
    /// line, the whole circle), a circle the distance from its circumference. `None` while the
    /// pick holds nothing to offset or its lines branch (no chain to give them a side).
    pub(crate) fn offset_distance(
        &self,
        points: &[usize],
        lines: &[usize],
        point: DVec2,
    ) -> Option<f64> {
        let sides = self.offset_sides(lines).ok()?;
        let mut distances: Vec<f64> = Vec::with_capacity(sides.len() + self.circles.len());
        for side in &sides {
            let record = self.lines[side.line];
            match record.arc {
                None => {
                    let (start, _) = self.line_points(record);
                    distances.push((point - start).dot(side.outer));
                }
                Some(arc) => {
                    let radial = point.distance(arc.center) - arc.radius;
                    distances.push(if side.outward { radial } else { -radial });
                }
            }
        }
        let picked: BTreeSet<usize> = points
            .iter()
            .copied()
            .filter(|id| *id < self.points.len())
            .collect();
        for circle in &self.circles {
            if picked.contains(&circle.center) {
                distances.push(point.distance(self.circle_center(*circle)) - circle.radius);
            }
        }
        distances
            .into_iter()
            .min_by(|left, right| left.abs().total_cmp(&right.abs()))
    }

    /// The side each picked line offsets towards: its index in the draft, the unit normal its
    /// **outer** side faces along (a positive distance moves the line along it) and, for an arc
    /// edge, whether that outer side is the radially outward one.
    ///
    /// # Errors
    ///
    /// [`OffsetError::Branching`] when three picked lines meet at a point.
    fn offset_sides(&self, lines: &[usize]) -> Result<Vec<OffsetSide>, OffsetError> {
        let mut sides = Vec::new();
        for chain in self.offset_chains(lines)? {
            for (line, forward) in chain.lines {
                let record = self.lines[line];
                let (start, end) = self.line_points(record);
                let direction = (end - start).try_normalize().unwrap_or(DVec2::X);
                let left = DVec2::new(-direction.y, direction.x);
                // The side the enclosed region lies on, read in the line's own direction.
                let interior_left = match chain.interior_left {
                    None => false,
                    Some(left_of_walk) if forward => left_of_walk,
                    Some(left_of_walk) => !left_of_walk,
                };
                let outer = if interior_left { -left } else { left };
                let outward = match record.arc {
                    Some(arc) => interior_left == arc.ccw,
                    None => true,
                };
                sides.push(OffsetSide {
                    line,
                    outer,
                    outward,
                });
            }
        }
        Ok(sides)
    }

    /// The picked lines grouped into the **chains** the offset reads its sign from: the lines are
    /// walked through the points they share - an open chain from one loose end to the other, a
    /// closed contour all the way round - and the signed area of each chain (closed by the chord
    /// from its last point to its first) names the side the enclosed region lies on, `None` when
    /// it encloses no area at all (a single line, a straight run).
    ///
    /// # Errors
    ///
    /// [`OffsetError::Branching`] when three picked lines meet at a point: a branch is no chain.
    fn offset_chains(&self, lines: &[usize]) -> Result<Vec<OffsetChain>, OffsetError> {
        let picked: BTreeSet<usize> = lines
            .iter()
            .copied()
            .filter(|id| *id < self.lines.len())
            .filter(|id| {
                let line = self.lines[*id];
                line.start != line.end
                    && line.start < self.points.len()
                    && line.end < self.points.len()
            })
            .collect();
        let mut touching: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        for &index in &picked {
            let line = self.lines[index];
            touching.entry(line.start).or_default().push(index);
            touching.entry(line.end).or_default().push(index);
        }
        if touching.values().any(|at| at.len() > 2) {
            return Err(OffsetError::Branching);
        }
        let mut walked: BTreeSet<usize> = BTreeSet::new();
        let mut chains = Vec::new();
        for &seed in &picked {
            if walked.contains(&seed) {
                continue;
            }
            // The component of the seed: its lines, walked out through the points they share.
            let mut component: BTreeSet<usize> = BTreeSet::new();
            let mut stack = vec![seed];
            while let Some(index) = stack.pop() {
                if !component.insert(index) {
                    continue;
                }
                let line = self.lines[index];
                for endpoint in [line.start, line.end] {
                    for &other in &touching[&endpoint] {
                        if !component.contains(&other) {
                            stack.push(other);
                        }
                    }
                }
            }
            // An open chain starts at a loose end, a closed contour anywhere; the smallest point
            // id of each kind keeps the walk the same from run to run.
            let mut points: Vec<usize> = component
                .iter()
                .flat_map(|index| {
                    let line = self.lines[*index];
                    [line.start, line.end]
                })
                .collect();
            points.sort_unstable();
            points.dedup();
            let begin = points
                .iter()
                .copied()
                .find(|id| touching[id].len() == 1)
                .unwrap_or(points[0]);
            let mut order = Vec::new();
            let mut vertices = vec![begin];
            let mut current = begin;
            loop {
                let next = touching[&current]
                    .iter()
                    .copied()
                    .find(|index| !walked.contains(index));
                let Some(index) = next else { break };
                let line = self.lines[index];
                let forward = line.start == current;
                let other = if forward { line.end } else { line.start };
                walked.insert(index);
                order.push((index, forward));
                vertices.push(other);
                current = other;
                if current == begin {
                    break;
                }
            }
            // The signed area of the chain closed by the chord from its last point to its first:
            // positive when the region it encloses lies on the left of the walk.
            let mut twice_area = 0.0;
            let mut perimeter = 0.0;
            for (index, id) in vertices.iter().enumerate() {
                let at = self.points[*id];
                let next = self.points[vertices[(index + 1) % vertices.len()]];
                twice_area += at.perp_dot(next);
                perimeter += at.distance(next);
            }
            let area = twice_area * 0.5;
            let interior_left =
                (area.abs() > 0.5 * perimeter * ON_LINE_TOLERANCE).then_some(area > 0.0);
            chains.push(OffsetChain {
                lines: order,
                interior_left,
            });
        }
        Ok(chains)
    }

    /// Sets the radius of the circle with index `circle`, keeping its centre point where it is;
    /// answers whether the radius changed the circle.
    ///
    /// A radius within [`SAME_POINT`] of the one it holds is the same radius: the circle is not
    /// touched and nothing changed.
    ///
    /// # Errors
    ///
    /// [`RadiusError::Missing`] when the draft holds no such circle, [`RadiusError::NotPositive`]
    /// for a radius that is not a positive length.
    pub(crate) fn set_circle_radius(
        &mut self,
        circle: usize,
        radius: f64,
    ) -> Result<bool, RadiusError> {
        if !(radius.is_finite() && radius > SAME_POINT) {
            return Err(RadiusError::NotPositive);
        }
        let Some(target) = self.circles.get_mut(circle) else {
            return Err(RadiusError::Missing);
        };
        if (target.radius - radius).abs() <= SAME_POINT {
            return Ok(false);
        }
        target.radius = radius;
        Ok(true)
    }

    /// Sets the radius of the arc edge with index `line` to `radius`, in the section plane (SI
    /// metres), and answers whether the radius changed it.
    ///
    /// Two shapes of arc edge, two constructions - both keep the **start and end angles** of the
    /// arc, so its sweep stays what it was:
    ///
    /// - a **fillet** between two straight lines ([`Self::fillet_corner`]) is **re-cut at its
    ///   corner**: both ends move along their lines to the new tangent points, and the arc takes
    ///   the centre, radius and turn the fillet `radius` makes there - the lines stay on their
    ///   lines, shortened or lengthened;
    /// - **any other arc edge** runs on a circle of its own: the **circle** takes the new radius.
    ///   Every arc edge on it (the other pieces of a cut circle) takes it too, and every point
    ///   on it moves along its ray from the centre by the same factor
    ///   (`point' = centre + (point - centre) * radius / radius_before`). The arcs keep their
    ///   angles, the lines that end at those points follow, and no arc is left with an end off
    ///   its circle.
    ///
    /// An arc on **another** circle that shares one of the points that moved has an end off its
    /// circle now: it is **refitted through its old midpoint** - the circle through its new ends
    /// and the point half way along the arc before the edit - the rule an arc edge follows when a
    /// move carries one of its ends ([`Self::move_points`]).
    ///
    /// # Errors
    ///
    /// [`RadiusError::Missing`] when the draft holds no such edge, [`RadiusError::NotAnArc`] for
    /// a straight line, [`RadiusError::NotPositive`] for a radius that is not a positive length,
    /// and [`RadiusError::NoCorner`] / [`RadiusError::TooLarge`] when the radius does not fit the
    /// two lines of a fillet. The draft is untouched then.
    pub(crate) fn set_arc_radius(&mut self, line: usize, radius: f64) -> Result<bool, RadiusError> {
        let plan = self.radius_plan(line, radius)?;
        let Some(edge) = self.lines.get(line).copied() else {
            return Err(RadiusError::Missing);
        };
        let Some(old) = edge.arc else {
            return Err(RadiusError::Missing);
        };
        let unchanged = (self.points[edge.start] - plan.first).length() <= SAME_POINT
            && (self.points[edge.end] - plan.second).length() <= SAME_POINT
            && (old.radius - plan.arc.radius).abs() <= SAME_POINT
            && (old.center - plan.arc.center).length() <= SAME_POINT;
        if unchanged {
            return Ok(false);
        }
        // Every other arc that shares a point this edit moves is refitted through its own old
        // midpoint, so the refit needs the points as they were before the edit.
        let old_points = self.points.clone();
        if self.fillet_sides(line).is_some() {
            // A fillet is re-cut at its corner: its two ends move along its lines to the new
            // tangent points and the arc takes the new centre, radius and turn.
            self.points[edge.start] = plan.first;
            self.points[edge.end] = plan.second;
            self.lines[line].arc = Some(plan.arc);
            self.refit_other_arcs(&[edge.start, edge.end], line, None, &old_points);
            return Ok(true);
        }
        // Any other arc edge runs on a circle: that whole circle takes the new radius. Every
        // point on it moves along its ray from the centre by the same factor - the arc's own
        // ends and the ends of every line or other arc that meets it there - and every arc edge
        // on the circle takes the new radius, so the arcs all keep their start and end angles
        // and every end stays on its circle.
        let factor = plan.arc.radius / old.radius;
        let mut moved_points: Vec<usize> = Vec::new();
        for id in 0..self.points.len() {
            let offset = self.points[id] - old.center;
            if (offset.length() - old.radius).abs() <= ON_LINE_TOLERANCE {
                self.points[id] = old.center + offset * factor;
                moved_points.push(id);
            }
        }
        for index in 0..self.lines.len() {
            let Some(arc) = self.lines[index].arc else {
                continue;
            };
            if same_circle(arc, old.center, old.radius) {
                self.lines[index].arc = Some(DraftArc {
                    radius: plan.arc.radius,
                    ..arc
                });
            }
        }
        // An arc on another circle that shared a moved point has lost an end off its own circle:
        // it is refitted through its old midpoint, as a move of one end refits an arc edge.
        self.refit_other_arcs(
            &moved_points,
            line,
            Some((old.center, plan.arc.radius)),
            &old_points,
        );
        Ok(true)
    }

    /// Refits every arc edge but `edited` that uses one of the points `points`, except the arcs
    /// of the circle `kept` (the circle this very edit landed on, whose arcs were fitted to it):
    /// an arc that shares a point this edit moved has lost an end off its own circle, so it is
    /// **refitted through its old midpoint** - the rule an arc edge follows when a move carries
    /// one of its ends ([`Self::move_points`]) - and only three points in line straighten it into
    /// its chord. `old_points` are the draft's points before the edit, the ends the old midpoint
    /// is measured between.
    fn refit_other_arcs(
        &mut self,
        points: &[usize],
        edited: usize,
        kept: Option<(DVec2, f64)>,
        old_points: &[DVec2],
    ) {
        for index in 0..self.lines.len() {
            if index == edited {
                continue;
            }
            let line = self.lines[index];
            let Some(arc) = line.arc else {
                continue;
            };
            if !(points.contains(&line.start) || points.contains(&line.end)) {
                continue;
            }
            if kept.is_some_and(|(center, radius)| same_circle(arc, center, radius)) {
                continue;
            }
            let middle = arc_point(arc, old_points[line.start], old_points[line.end], 0.5);
            let new_start = self.points[line.start];
            let new_end = self.points[line.end];
            self.lines[index].arc = refit_arc(new_start, new_end, middle);
        }
    }

    /// The arc the radius edit of the edge `line` would draw at `radius`, in metres: the fillet
    /// re-cut at its corner, or any other arc edge scaled about its centre - the ghost of the
    /// radius edit in hand, and exactly what [`Self::set_arc_radius`] applies.
    ///
    /// # Errors
    ///
    /// [`RadiusError`] as [`Self::set_arc_radius`] lists it.
    pub(crate) fn radius_plan(&self, line: usize, radius: f64) -> Result<ArcPlan, RadiusError> {
        if !(radius.is_finite() && radius > SAME_POINT) {
            return Err(RadiusError::NotPositive);
        }
        let Some(edge) = self.lines.get(line).copied() else {
            return Err(RadiusError::Missing);
        };
        let arc = edge
            .arc
            .filter(|arc| arc.radius > SAME_POINT)
            .ok_or(RadiusError::NotAnArc)?;
        if let Some(sides) = self.fillet_sides(line) {
            return fillet_plan(sides, radius);
        }
        let scale = radius / arc.radius;
        let (first, second) = self.line_points(edge);
        Ok(ArcPlan {
            first: arc.center + (first - arc.center) * scale,
            second: arc.center + (second - arc.center) * scale,
            arc: DraftArc { radius, ..arc },
        })
    }

    /// The corner the fillet arc edge with index `line` rounds off: the point the two **straight
    /// lines** ending at its two ends meet at when extended; `None` when the edge is not a fillet
    /// between two straight lines - a line that is no arc edge, an arc with a free end, a
    /// junction or an arc edge beside it, the same line at both ends, two lines that run
    /// parallel, or an arc that does not run between the corner and the far ends of its lines.
    pub(crate) fn fillet_corner(&self, line: usize) -> Option<DVec2> {
        self.fillet_sides(line).map(|sides| sides.corner)
    }

    /// The point the radius of the arc edge with index `line` is measured from: the corner a
    /// fillet rounds off ([`Self::fillet_corner`]), or the centre of the circle any other arc
    /// edge runs on. `None` when the line is no arc edge.
    pub(crate) fn radius_origin(&self, line: usize) -> Option<DVec2> {
        let edge = self.lines.get(line)?;
        let arc = edge.arc?;
        Some(self.fillet_corner(line).unwrap_or(arc.center))
    }

    /// The two straight lines the fillet arc edge with index `line` joins, extended to the corner
    /// they meet at, or `None` when the edge is no fillet between two straight lines.
    fn fillet_sides(&self, line: usize) -> Option<FilletSides> {
        let edge = self.lines.get(line).copied()?;
        edge.arc?;
        let neighbour = |point: usize| -> Option<(usize, DraftLine)> {
            let mut around = self.lines.iter().enumerate().filter(|(index, other)| {
                *index != line && (other.start == point || other.end == point)
            });
            let (index, first) = around.next()?;
            // A junction is no plain corner of a fillet.
            if around.next().is_some() {
                return None;
            }
            // The other edge has to be a straight line.
            first.arc.is_none().then_some((index, *first))
        };
        let (first_index, first) = neighbour(edge.start)?;
        let (second_index, second) = neighbour(edge.end)?;
        if first_index == second_index {
            return None;
        }
        let far = |line: &DraftLine, at: usize| {
            if line.start == at {
                line.end
            } else {
                line.start
            }
        };
        let first_at = self.points[edge.start];
        let second_at = self.points[edge.end];
        let first_far = self.points[far(&first, edge.start)];
        let second_far = self.points[far(&second, edge.end)];
        let corner = line_intersection(first_at, first_far, second_at, second_far)?;
        // Both ends of the arc lie between the corner and the far ends of their lines: an arc
        // that bulges the other way is no fillet of that corner.
        let between = |at: DVec2, far: DVec2| {
            let to_at = at - corner;
            let to_far = far - corner;
            let length = to_far.length();
            length > SAME_POINT && to_at.dot(to_far) > 0.0 && to_at.length() < length - SAME_POINT
        };
        if !between(first_at, first_far) || !between(second_at, second_far) {
            return None;
        }
        Some(FilletSides {
            corner,
            first_far,
            second_far,
        })
    }

    /// Translates the **whole** draft by `by`, in the section plane; answers whether anything moved.
    ///
    /// A rigid translation - every point, every arc edge's centre and every circle's centre move
    /// together, nothing turns - and the tessellation settings travel with it, so a mesh already
    /// shown keeps its local density on the material it was placed on. It is what
    /// `section center cog` applies to put the centroid of the section on the origin.
    pub(crate) fn translate(&mut self, by: DVec2) -> bool {
        let all: Vec<usize> = (0..self.points.len()).collect();
        let moved = self.move_points(&all, by);
        if moved {
            self.tessellation.translate(by);
        }
        moved
    }

    /// Removes the points `points`, the lines `lines` and the circles `circles` (draft indices)
    /// from the draft; answers whether anything went.
    ///
    /// A line a removed point meets goes with the point - a line has no end that is not a point of
    /// the draft - and so does every circle **centred** on a removed point. A circle picked on its
    /// own goes without its centre point: the point stays, exactly like the ends of a picked line
    /// (points are first-class, and removing the centre point still takes its circles). The ids are
    /// indices, so the survivors keep their order and are numbered afresh: every kept line and
    /// circle names the new ids of its ends and its centre. A kept arc edge keeps its circle, which
    /// does not depend on the ids. Ids the draft does not hold are ignored.
    pub(crate) fn remove(
        &mut self,
        points: &BTreeSet<usize>,
        lines: &BTreeSet<usize>,
        circles: &BTreeSet<usize>,
    ) -> bool {
        let mut point_id = vec![usize::MAX; self.points.len()];
        let mut kept_points = Vec::with_capacity(self.points.len());
        for (old, point) in self.points.iter().enumerate() {
            if !points.contains(&old) {
                point_id[old] = kept_points.len();
                kept_points.push(*point);
            }
        }
        let mut line_id = vec![usize::MAX; self.lines.len()];
        let mut kept_lines = Vec::with_capacity(self.lines.len());
        for (index, line) in self.lines.iter().enumerate() {
            let end_gone = point_id[line.start] == usize::MAX || point_id[line.end] == usize::MAX;
            if !lines.contains(&index) && !end_gone {
                line_id[index] = kept_lines.len();
                kept_lines.push(DraftLine {
                    start: point_id[line.start],
                    end: point_id[line.end],
                    arc: line.arc,
                    construction: line.construction,
                });
            }
        }
        let mut circle_id = vec![usize::MAX; self.circles.len()];
        let mut kept_circles = Vec::with_capacity(self.circles.len());
        for (index, circle) in self.circles.iter().enumerate() {
            if circles.contains(&index) || point_id[circle.center] == usize::MAX {
                continue;
            }
            circle_id[index] = kept_circles.len();
            kept_circles.push(DraftCircle {
                center: point_id[circle.center],
                radius: circle.radius,
                construction: circle.construction,
            });
        }
        let changed = kept_points.len() != self.points.len()
            || kept_lines.len() != self.lines.len()
            || kept_circles.len() != self.circles.len();
        if changed {
            self.points = kept_points;
            self.lines = kept_lines;
            self.circles = kept_circles;
            // The local density edits follow the objects they are attached to: an edit on a
            // removed object goes with it, the others take the new indices.
            let kept =
                |ids: &[usize], id: usize| ids.get(id).copied().filter(|id| *id != usize::MAX);
            self.tessellation.remap_density(|target| match target {
                DensityTarget::Point(id) => kept(&point_id, id).map(DensityTarget::Point),
                DensityTarget::Line(id) => kept(&line_id, id).map(DensityTarget::Line),
                DensityTarget::Circle { id, half } => {
                    kept(&circle_id, id).map(|id| DensityTarget::Circle { id, half })
                }
            });
        }
        changed
    }

    /// The point of the draft nearest to `point`, if one lies within `within` metres.
    ///
    /// This is the 2D analogue of the node snapping: the line tool captures it so two lines meet
    /// exactly instead of a fraction of a millimetre apart - and a point no line uses yet is
    /// captured too, so it can be connected after the fact.
    pub(crate) fn nearest_endpoint(&self, point: DVec2, within: f64) -> Option<DVec2> {
        self.endpoints()
            .map(|end| (end, end.distance(point)))
            .filter(|(_, distance)| *distance <= within)
            .min_by(|(_, left), (_, right)| left.total_cmp(right))
            .map(|(end, _)| end)
    }

    /// The **snap node** nearest to `point` within `within` metres: a point of the draft or a
    /// handle of an arc edge, a point winning a tie.
    ///
    /// The handles are captured like points, so a line can start at the middle or the centre of
    /// an arc - and a point placed on the middle of an arc splits the arc there, as any point on
    /// an arc does.
    pub(crate) fn nearest_node(&self, point: DVec2, within: f64) -> Option<DVec2> {
        let mut best = self
            .nearest_endpoint(point, within)
            .map(|end| (end, end.distance(point)));
        for spot in self.arc_handles() {
            let distance = spot.at.distance(point);
            if distance > within {
                continue;
            }
            if best.is_none_or(|(_, nearest)| distance < nearest) {
                best = Some((spot.at, distance));
            }
        }
        best.map(|(at, _)| at)
    }

    /// The middle of the drawn line nearest to `point`, if one lies within `within` metres.
    ///
    /// The 2D analogue of the 3D `snap middle`, which captures the midpoint of a member - and the
    /// middle of an arc edge is the point half way along its arc.
    pub(crate) fn nearest_middle(&self, point: DVec2, within: f64) -> Option<DVec2> {
        self.lines
            .iter()
            .map(|line| self.line_middle(*line))
            .map(|middle| (middle, middle.distance(point)))
            .filter(|(_, distance)| *distance <= within)
            .min_by(|(_, left), (_, right)| left.total_cmp(right))
            .map(|(middle, _)| middle)
    }

    /// The drawn line, **arc edge or circle circumference** nearest to `point` within `within`
    /// metres, with the point of it closest to `point` - the 2D analogue of `snap beam`, which
    /// slides a point along a member.
    ///
    /// A line is captured along its whole length and never beyond one of its ends; an arc edge is
    /// captured along its arc and its `From start` distance is the arc length from the edge's
    /// start; a circle is captured along its whole circumference, whose closest point is the one on
    /// the ray from the centre through the pointer, and its `From start` distance is the arc length
    /// from the circle's `+Y` point, counter-clockwise.
    pub(crate) fn nearest_curve(&self, point: DVec2, within: f64) -> Option<CurveSnap> {
        let mut best: Option<(f64, CurveSnap)> = None;
        for line in &self.lines {
            let (start, end) = self.line_points(*line);
            let (closest, distance) = self.edge_closest(*line, point);
            if distance > within {
                continue;
            }
            if best.is_none_or(|(best_distance, _)| distance < best_distance) {
                let snap = match line.arc {
                    None => CurveSnap::Line {
                        start,
                        end,
                        point: closest,
                    },
                    Some(arc) => CurveSnap::Arc {
                        start,
                        end,
                        center: arc.center,
                        radius: arc.radius,
                        ccw: arc.ccw,
                        point: closest,
                        along: arc_along(arc, start, end, closest),
                    },
                };
                best = Some((distance, snap));
            }
        }
        for circle in &self.circles {
            let center = self.circle_center(*circle);
            let offset = point - center;
            let length = offset.length();
            let direction = if length > 1e-12 {
                offset / length
            } else {
                DVec2::X
            };
            let closest = center + direction * circle.radius;
            let distance = (length - circle.radius).abs();
            if distance > within {
                continue;
            }
            if best.is_none_or(|(best_distance, _)| distance < best_distance) {
                best = Some((
                    distance,
                    CurveSnap::Circle {
                        center,
                        radius: circle.radius,
                        point: closest,
                        along: arc_from_start(center, circle.radius, closest),
                    },
                ));
            }
        }
        best.map(|(_, snap)| snap)
    }

    /// The **tangent point** on a drawn circle or arc edge of a line drawn from `from`: the point
    /// of the curve where a line through `from` touches it tangentially.
    ///
    /// This is the section editor's `snap tangent`: while an edge is being drawn (its first point
    /// at `from`), a pointer `aim` within `within` metres of a circle's circumference or of an arc
    /// edge captures that curve's tangent point nearest the pointer, so the edge lands touching
    /// the curve instead of crossing it. A `from` inside a circle has no tangent from it; one on
    /// the circle is its own tangent point. An arc edge offers only the tangent points that lie on
    /// its own sweep - a tangent point on the rest of the circle is not a point of the edge.
    pub(crate) fn nearest_tangent(&self, from: DVec2, aim: DVec2, within: f64) -> Option<DVec2> {
        let mut best: Option<(f64, DVec2)> = None;
        let mut consider = |candidate: DVec2| {
            let distance = candidate.distance(aim);
            if best.is_none_or(|(nearest, _)| distance < nearest) {
                best = Some((distance, candidate));
            }
        };
        for circle in &self.circles {
            let center = self.circle_center(*circle);
            if ((aim - center).length() - circle.radius).abs() > within {
                continue;
            }
            for candidate in tangent_points(from, center, circle.radius) {
                consider(candidate);
            }
        }
        for line in &self.lines {
            let Some(arc) = line.arc else {
                continue;
            };
            let (start, end) = self.line_points(*line);
            let (_, distance) = self.edge_closest(*line, aim);
            if distance > within {
                continue;
            }
            for candidate in tangent_points(from, arc.center, arc.radius) {
                // Only a tangent point on the edge's own sweep is a point of the curve: the
                // closest point of the arc to a candidate off the sweep is one of its ends.
                let (on_arc, _) = closest_on_arc(arc, start, end, candidate);
                if on_arc.distance(candidate) <= ON_LINE_TOLERANCE {
                    consider(candidate);
                }
            }
        }
        best.map(|(_, at)| at)
    }

    /// The line that would close the contour, or why there is none.
    ///
    /// The closing line connects the two **open ends** of the chain the last drawn line belongs
    /// to: the points that meet **one** line. The walk is the chain itself, not the drawing
    /// order: from each end of the last line it goes on along the one other line meeting the
    /// point it reached, while every point on the way meets two lines. So a line deleted from a
    /// closed contour is put back between the two points it left open, whichever line that was -
    /// the last line's end is no end of the chain any more when a line after it was deleted.
    ///
    /// The edge runs from the open end the last line's **end** leads to back to the one its
    /// **start** leads to: the direction a chain drawn in order closes in. A loop with no open
    /// end is closed already; a junction (three or more lines) is not a single contour, so
    /// nothing is closed; a single line is not closed either, because the line back would be the
    /// line itself.
    pub(crate) fn closing_line(&self) -> ContourClose {
        let mut count = 0usize;
        let mut last = 0usize;
        for (index, line) in self.lines.iter().enumerate() {
            if !line.construction {
                count += 1;
                last = index;
            }
        }
        if count < 2 {
            return ContourClose::Nothing;
        }
        let line = self.lines[last];
        match (
            self.chain_walk(last, line.end),
            self.chain_walk(last, line.start),
        ) {
            (ChainWalk::Open(start), ChainWalk::Open(end)) => ContourClose::Line {
                start: self.points[start],
                end: self.points[end],
            },
            (ChainWalk::Closed, ChainWalk::Closed) => ContourClose::AlreadyClosed,
            _ => ContourClose::Nothing,
        }
    }

    /// Follows the chain the line `from_line` belongs to out of `point` (one end of that line),
    /// answering how the walk ended.
    ///
    /// Every point on the way meets two lines, so there is exactly one line to go on along: the
    /// one other than the line the walk arrived on. A point meeting **one** line is an open end;
    /// a junction stops the walk, since the lines there are not one contour; and a walk that
    /// comes round to the line it started from is a closed loop with no open end to close.
    fn chain_walk(&self, from_line: usize, point: usize) -> ChainWalk {
        let mut through = from_line;
        let mut at = point;
        loop {
            match self.degree(at) {
                1 => return ChainWalk::Open(at),
                2 => {}
                _ => return ChainWalk::Junction,
            }
            let Some(next) = self.lines.iter().enumerate().position(|(index, line)| {
                index != through && !line.construction && (line.start == at || line.end == at)
            }) else {
                // Two lines meet the point and the one arrived on is both of them: a line folded
                // back onto itself is no chain to walk.
                return ChainWalk::Junction;
            };
            if next == from_line {
                return ChainWalk::Closed;
            }
            let line = self.lines[next];
            at = if line.start == at {
                line.end
            } else {
                line.start
            };
            through = next;
        }
    }

    /// How many **contour** lines meet the point with id `point`.
    ///
    /// A construction edge is not part of the contour, so it does not count: a corner whose two
    /// contour edges turned into construction lines is an open end whatever construction lines
    /// still use the point.
    pub(crate) fn degree(&self, point: usize) -> usize {
        self.lines
            .iter()
            .filter(|line| !line.construction && (line.start == point || line.end == point))
            .count()
    }

    /// How many contour lines meet every point, in [`Self::points`] order.
    ///
    /// This is what the editor paints its open-point rings from: a point fewer than two lines meet
    /// is not part of the outline yet.
    pub(crate) fn degrees(&self) -> Vec<usize> {
        let mut degrees = vec![0; self.points.len()];
        for line in self.lines.iter().filter(|line| !line.construction) {
            degrees[line.start] += 1;
            degrees[line.end] += 1;
        }
        degrees
    }

    /// Whether a construction object of the draft uses the point with id `point`: a construction
    /// edge ends there, or a construction circle is centred there.
    ///
    /// Such a point is not a loose point of the contour and is not ringed as one - the
    /// construction geometry is real geometry, it is just not part of the outline.
    pub(crate) fn touches_construction(&self, point: usize) -> bool {
        self.lines
            .iter()
            .any(|line| line.construction && (line.start == point || line.end == point))
            || self
                .circles
                .iter()
                .any(|circle| circle.construction && circle.center == point)
    }

    /// The loops the draft has closed so far, with anything still open left out.
    ///
    /// Every line that cannot lie on a closed loop is **peeled away**: a line with a free end
    /// (a point one line meets) comes off first, repeatedly, so a closed rectangle with a
    /// dangling line attached keeps both its loop and its lines; a point met by more than two
    /// lines is a junction and the lines through it are not one contour, so they come off too
    /// and the peel repeats. What is left has every point met by exactly two lines and walks
    /// into loops - the same walk [`Self::loops`] does, with the same rule that a loop of two
    /// straight lines is none (two arcs, or an arc and a chord, between the same two points
    /// enclose a lens or a circle and are one). Every **circle** is a closed loop of its own and
    /// is always included; its
    /// centre is a point of the draft but never a vertex of the contour, so a centre no line
    /// uses is not an open end. A construction object is left out entirely - it closes no loop
    /// and leaves nothing open. `open` reports whether anything was left out (or whether a
    /// point no line uses and no circle is centred on is still in the draft).
    pub(crate) fn closed_loops(&self) -> ClosedLoops {
        let mut open = self
            .degrees()
            .iter()
            .enumerate()
            .any(|(point, &degree)| self.is_open_point(point, degree));
        let mut active: Vec<bool> = self.lines.iter().map(|line| !line.construction).collect();
        loop {
            let mut degree = vec![0usize; self.points.len()];
            for (line, used) in self.lines.iter().zip(&active) {
                if *used {
                    degree[line.start] += 1;
                    degree[line.end] += 1;
                }
            }
            // A free end first: peeling it can turn a junction into an ordinary corner, which is
            // what keeps a closed loop with a line hanging off it measurable.
            let mut removed = false;
            for (index, line) in self.lines.iter().enumerate() {
                if active[index] && (degree[line.start] < 2 || degree[line.end] < 2) {
                    active[index] = false;
                    removed = true;
                }
            }
            if removed {
                continue;
            }
            // No free end left: every remaining point is met by two lines or more. A junction is
            // not a single contour, so its lines leave and the peel starts over.
            let mut junction = false;
            for (index, line) in self.lines.iter().enumerate() {
                if active[index] && (degree[line.start] != 2 || degree[line.end] != 2) {
                    active[index] = false;
                    junction = true;
                }
            }
            if !junction {
                break;
            }
        }
        let mut used = vec![false; self.lines.len()];
        let mut loops = Vec::new();
        for first in 0..self.lines.len() {
            if !active[first] || used[first] {
                continue;
            }
            let start_point = self.lines[first].start;
            let mut corners = vec![start_point];
            // The edges walked, in order, with whether the walk runs each the way it was drawn:
            // an arc walked backwards turns the other way on its circle.
            let mut walked_edges: Vec<(DraftLine, bool)> = Vec::new();
            let mut current = first;
            let mut from = start_point;
            let mut walked = true;
            loop {
                used[current] = true;
                let line = self.lines[current];
                let forward = line.start == from;
                let next = if forward { line.end } else { line.start };
                walked_edges.push((line, forward));
                if next == start_point {
                    break;
                }
                corners.push(next);
                let Some(following) = (0..self.lines.len()).find(|&index| {
                    active[index]
                        && !used[index]
                        && (self.lines[index].start == next || self.lines[index].end == next)
                }) else {
                    walked = false;
                    break;
                };
                from = next;
                current = following;
            }
            let curved = walked_edges.iter().any(|(line, _)| line.arc.is_some());
            if !walked || (corners.len() < 3 && !curved) {
                // A two-line loop of straight lines walks out and back and encloses nothing: not
                // a contour. Two arcs - or an arc and a chord - between the same two points
                // enclose a lens or a circle, so they are one.
                open = true;
                continue;
            }
            loops.push(loop_from(&self.points, &corners, &walked_edges));
        }
        for circle in self.circles.iter().filter(|circle| !circle.construction) {
            loops.push(Self::circle_loop(
                self.circle_center(*circle),
                circle.radius,
            ));
        }
        ClosedLoops { loops, open }
    }

    /// Whether the point with id `point` leaves the outline open, given how many **contour
    /// lines** meet it.
    ///
    /// A free end (one line) is open, a corner (two lines) is not, and a junction (three or more)
    /// is not one contour so it is open too - but a point no contour line uses is closed when a
    /// circle is centred on it (the centre is a point of the draft, never a vertex of the
    /// contour) or when only construction objects use it (a construction object is not part of
    /// the contour).
    pub(crate) fn is_open_point(&self, point: usize, degree: usize) -> bool {
        degree != 2
            && !(degree == 0 && (self.is_circle_center(point) || self.touches_construction(point)))
    }

    /// Whether the point with id `point` is drawn with an open-point ring, given how many
    /// contour lines meet it.
    ///
    /// The editor rings a free end and a loose point - never a junction, never a circle's centre
    /// that no line uses, and never a point only construction objects use.
    pub(crate) fn rings_open(&self, point: usize, degree: usize) -> bool {
        degree == 1
            || (degree == 0 && !self.is_circle_center(point) && !self.touches_construction(point))
    }

    /// The inside of the loops the draft has closed so far, `None` while no loop is closed or
    /// while the closed loops cross each other.
    ///
    /// The same source the fill highlight and the tessellation read: a contour still being drawn
    /// is simply left out of the material.
    pub(crate) fn closed_regions(&self) -> Option<Regions> {
        let closed = self.closed_loops();
        if closed.loops.is_empty() {
            return None;
        }
        Regions::of(closed.loops).ok()
    }

    /// The material the closed loops of the draft enclose, for the canvas' highlight.
    ///
    /// `None` while no loop is closed yet, or while the closed loops cross each other - the
    /// highlight appears the moment a contour closes and follows the geometry afterwards, so
    /// nothing has to be finished first.
    pub(crate) fn closed_material(&self) -> Option<SectionMesh> {
        let regions = self.closed_regions()?;
        SectionMesh::of(&regions, MESH_CHORD).ok()
    }

    /// The drawn lines as closed loops, one per chain, followed by every circle as a loop of its
    /// own.
    ///
    /// Every point has to join exactly **two** lines - an open chain has an end joining one, a
    /// point with no line joins none, a junction three - and a loop of two **straight** lines is
    /// none, because it walks out and back (two arcs, or an arc and a chord, between the same two
    /// points enclose a lens or a circle and are a loop). A circle's centre no line uses is not a
    /// loose point: the
    /// centre is not a vertex of the contour, the circle is a closed loop by itself. The loops are
    /// found by walking the unused line at each point, so the order the lines were drawn in does
    /// not matter.
    ///
    /// # Errors
    ///
    /// [`DraftError`] naming what stands between the drawn lines and a section.
    pub(crate) fn loops(&self) -> Result<Vec<Loop>, DraftError> {
        // Construction objects are not part of the contour: they take no part in the walk, cut
        // nothing and leave no point loose.
        let contour: Vec<usize> = self
            .lines
            .iter()
            .enumerate()
            .filter(|(_, line)| !line.construction)
            .map(|(index, _)| index)
            .collect();
        if contour.is_empty() && !self.circles.iter().any(|circle| !circle.construction) {
            return Err(DraftError::Nothing);
        }
        let points = &self.points;
        let edges: Vec<(usize, usize)> = contour
            .iter()
            .map(|&index| {
                let line = self.lines[index];
                (line.start, line.end)
            })
            .collect();
        if edges.iter().any(|(start, end)| start == end) {
            return Err(DraftError::TooFewEdges);
        }
        let mut degree = vec![0usize; points.len()];
        for &(start, end) in &edges {
            degree[start] += 1;
            degree[end] += 1;
        }
        if degree.iter().any(|count| *count > 2) {
            return Err(DraftError::Junction);
        }
        if degree.iter().enumerate().any(|(point, &count)| {
            count == 0 && !self.is_circle_center(point) && !self.touches_construction(point)
        }) {
            return Err(DraftError::LoosePoint);
        }
        if degree.contains(&1) {
            return Err(DraftError::OpenChain);
        }
        // Walk the chains: from an unused edge, follow the unused edge at its far end until the
        // walk comes back to where it started.
        let mut used = vec![false; edges.len()];
        let mut loops = Vec::new();
        for first in 0..edges.len() {
            if used[first] {
                continue;
            }
            let start_point = edges[first].0;
            let mut corners = vec![start_point];
            // The edges walked, in order, with whether the walk runs each the way it was drawn:
            // an arc walked backwards turns the other way on its circle.
            let mut walked_edges: Vec<(DraftLine, bool)> = Vec::new();
            let mut current = first;
            let mut from = start_point;
            loop {
                used[current] = true;
                let line = self.lines[contour[current]];
                let forward = line.start == from;
                let next = if forward { line.end } else { line.start };
                walked_edges.push((line, forward));
                if next == start_point {
                    break;
                }
                corners.push(next);
                let Some(following) = (0..edges.len()).find(|&index| {
                    !used[index] && (edges[index].0 == next || edges[index].1 == next)
                }) else {
                    return Err(DraftError::OpenChain);
                };
                from = next;
                current = following;
            }
            let curved = walked_edges.iter().any(|(line, _)| line.arc.is_some());
            if corners.len() < 3 && !curved {
                return Err(DraftError::TooFewEdges);
            }
            loops.push(loop_from(points, &corners, &walked_edges));
        }
        for circle in self.circles.iter().filter(|circle| !circle.construction) {
            loops.push(Self::circle_loop(
                self.circle_center(*circle),
                circle.radius,
            ));
        }
        Ok(loops)
    }

    /// The inside of the drawn contour and the mesh of its material.
    ///
    /// # Errors
    ///
    /// [`DraftError`] when the lines are not closed loops, when the loops cross or touch, or when
    /// the material cannot be triangulated.
    pub(crate) fn finish(&self) -> Result<Finish, DraftError> {
        let regions = Regions::of(self.loops()?)?;
        let mesh = SectionMesh::of(&regions, MESH_CHORD)?;
        // The triangles must cover exactly the material the sampled chords describe: the mesh
        // triangulates the chords of the arcs, so its area matches the area of the rings it was
        // built from, and a triangulation that lost a part would be far off. The exact area
        // (`Regions::area`) is only approached by those chords - a sampled hole falls a little
        // short of its own circle, so the material reads a little too large - so the comparison is
        // against the sampled rings, not the exact loops.
        let sampled: f64 = regions
            .regions
            .iter()
            .map(|region| {
                let holes: f64 = region
                    .holes
                    .iter()
                    .map(|hole| ring_area(&hole.polyline(MESH_CHORD)))
                    .sum();
                ring_area(&region.outer.polyline(MESH_CHORD)) - holes
            })
            .sum();
        debug_assert!(
            (mesh.area() - sampled).abs() <= 1e-6 * sampled.max(1e-12),
            "the mesh ({}) does not cover the sampled regions ({})",
            mesh.area(),
            sampled
        );
        Ok(Finish { regions, mesh })
    }
}

/// The closed loops a draft holds right now, and whether anything drawn is still open.
///
/// What the `Section Properties` frame reads: the loops that **are** closed, while a chain that
/// is still being drawn is left out and reported (`open`). Unlike [`SectionDraft::loops`], which
/// refuses a draft with any open end, this never fails - it describes what is closed so far.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ClosedLoops {
    /// The closed loops, in the order their lines were drawn.
    pub(crate) loops: Vec<Loop>,
    /// Whether the draft holds anything outside those loops: a free end, a loose point, a
    /// junction, or a loop of fewer than three **straight** lines.
    pub(crate) open: bool,
}

/// The closed loop through `corners`, one edge per leg, in walk order.
///
/// `edges` holds the edge of each leg and whether the walk runs it the way it was drawn: a
/// straight edge becomes a straight edge of the loop, and an arc walked backwards turns the other
/// way on its circle (`ccw` flips with the ends, like [`Loop::reversed`]).
fn loop_from(points: &[DVec2], corners: &[usize], edges: &[(DraftLine, bool)]) -> Loop {
    let mut outline = Outline::new(points[corners[0]]);
    for (step, (line, forward)) in edges.iter().enumerate() {
        let to = points[corners[(step + 1) % corners.len()]];
        match line.arc {
            Some(arc) => outline.arc(to, arc.center, arc.radius, arc.ccw == *forward),
            None => outline.line(to),
        }
    }
    outline
        .close()
        .expect("the walk came back to where it started")
}

/// What finishing the drawn contour found: the inside of the section and the mesh of its material.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Finish {
    /// The solid parts and their holes.
    pub(crate) regions: Regions,
    /// The triangles of the material.
    pub(crate) mesh: SectionMesh,
}

impl Finish {
    /// The console's read-out: outlines, holes, triangles and the area.
    pub(crate) fn summary(&self) -> MeshSummary {
        let mut summary = self.mesh.summary();
        // The holes are a property of the inside, not of the triangles: the mesh only knows how
        // many holes each part had.
        summary.holes = self.regions.holes();
        summary
    }
}

/// Why the drawn lines do not describe a section yet.
#[derive(Debug, thiserror::Error, PartialEq)]
pub(crate) enum DraftError {
    /// Nothing has been drawn.
    #[error("nothing is drawn")]
    Nothing,
    /// A chain has an end, so it is not a closed contour.
    #[error("the contour is not closed - close every chain first")]
    OpenChain,
    /// A point of the draft no line uses.
    #[error("a point is connected to no line - connect it or leave it out of the outline")]
    LoosePoint,
    /// A point joins more than two lines.
    #[error("a point of the contour joins more than two lines")]
    Junction,
    /// A loop of one or two straight lines: it walks out and back and encloses nothing.
    #[error("a line of the contour joins a point to itself")]
    TooFewEdges,
    /// The loops do not enclose a well-defined inside.
    #[error("{0}")]
    Region(#[from] RegionError),
    /// The material could not be triangulated.
    #[error("{0}")]
    Mesh(#[from] MeshError),
}

/// The circle through three points, in the section plane: its centre and radius, or `None` when
/// the three points lie on one line (or two of them coincide), where no circle passes through all
/// three.
///
/// Shared by the `section circle 3points` command - which refuses the line there - and the canvas,
/// which draws the ghost circle and only completes the circle when it exists.
pub(crate) fn circumcircle(a: DVec2, b: DVec2, c: DVec2) -> Option<(DVec2, f64)> {
    let ab = b - a;
    let ac = c - a;
    let cross = ab.perp_dot(ac);
    let scale = ab.length() * ac.length();
    if scale <= 0.0 || cross.abs() <= 1e-12 * scale {
        return None;
    }
    let twice = 2.0 * cross;
    let (aa, bb, cc) = (a.length_squared(), b.length_squared(), c.length_squared());
    let center = DVec2::new(
        (aa * (b.y - c.y) + bb * (c.y - a.y) + cc * (a.y - b.y)) / twice,
        (aa * (c.x - b.x) + bb * (a.x - c.x) + cc * (b.x - a.x)) / twice,
    );
    let radius = center.distance(a);
    (radius.is_finite() && radius > 0.0).then_some((center, radius))
}

/// The area the ring of points encloses, in square metres: the shoelace formula, whatever its
/// winding.
fn ring_area(points: &[DVec2]) -> f64 {
    let mut twice = 0.0;
    for (index, point) in points.iter().enumerate() {
        let next = points[(index + 1) % points.len()];
        twice += point.x * next.y - next.x * point.y;
    }
    twice.abs() * 0.5
}

/// Arc length along a circle from its `+Y` point (`0`) counter-clockwise to `point`, in metres.
fn arc_from_start(center: DVec2, radius: f64, point: DVec2) -> f64 {
    use std::f64::consts::TAU;
    let angle = (point.y - center.y).atan2(point.x - center.x);
    let angle = if angle < 0.0 { angle + TAU } else { angle };
    radius * angle
}

/// The signed turn of the arc `arc` from `from` to `to`, in radians: positive counter-clockwise
/// and negative clockwise, at most one whole turn either way.
fn arc_turn(arc: DraftArc, from: DVec2, to: DVec2) -> f64 {
    use std::f64::consts::TAU;
    let start = (from.y - arc.center.y).atan2(from.x - arc.center.x);
    let end = (to.y - arc.center.y).atan2(to.x - arc.center.x);
    let mut delta = end - start;
    if arc.ccw {
        while delta <= 0.0 {
            delta += TAU;
        }
    } else {
        while delta >= 0.0 {
            delta -= TAU;
        }
    }
    delta
}

/// The edge a line of the draft from `start` to `end` runs along, straight or on `line.arc`.
fn line_edge(line: DraftLine, start: DVec2, end: DVec2) -> Edge {
    match line.arc {
        None => Edge::line(start, end),
        Some(arc) => Edge::arc(start, end, arc.center, arc.radius, arc.ccw),
    }
}

/// One half of the circle at `center` with `radius`: half `0` runs counter-clockwise from its
/// `+Y` point to its `-Y` point, half `1` from `-Y` back to `+Y`.
fn circle_half_edge(center: DVec2, radius: f64, half: u8) -> Edge {
    let right = center + DVec2::new(radius, 0.0);
    let left = center - DVec2::new(radius, 0.0);
    match half {
        0 => Edge::arc(right, left, center, radius, true),
        _ => Edge::arc(left, right, center, radius, true),
    }
}

/// The point `fraction` of the way along the arc from `from` to `to`, in the plane: `0` is `from`,
/// `1` is `to`, and half way is the arc's middle.
fn arc_point(arc: DraftArc, from: DVec2, to: DVec2, fraction: f64) -> DVec2 {
    let start = (from.y - arc.center.y).atan2(from.x - arc.center.x);
    let angle = start + arc_turn(arc, from, to) * fraction;
    DVec2::new(
        arc.center.x + arc.radius * angle.cos(),
        arc.center.y + arc.radius * angle.sin(),
    )
}

/// The arc edge running from `from` to `to` **refitted** through `middle` - the point half way
/// along the edge before one of its ends moved: the circle through the three points, turned the
/// way that puts `middle` on the arc again, so the bulge the edge had stays and the end that
/// moved is exactly where it was aimed.
///
/// `None` when the three points lie on one line (or two of them coincide): no circle passes
/// through them and the edge is straightened into its chord.
fn refit_arc(from: DVec2, to: DVec2, middle: DVec2) -> Option<DraftArc> {
    use std::f64::consts::TAU;
    let (center, radius) = circumcircle(from, to, middle)?;
    // Which way the arc through all three runs: the direction in which `middle` comes before
    // `to`, measured from `from` around the new centre.
    let angle = |point: DVec2| (point.y - center.y).atan2(point.x - center.x);
    let start = angle(from);
    let end = (angle(to) - start).rem_euclid(TAU);
    let mid = (angle(middle) - start).rem_euclid(TAU);
    Some(DraftArc {
        center,
        radius,
        ccw: mid < end,
    })
}

/// The arc edge running from `start` to `end` **through** `middle`: the circle of the three
/// points, turned the way that puts `middle` on the arc.
///
/// The three-point construction of `section arc 3points` and of the canvas' three-point arc
/// tool: `middle` is a point *on* the arc and never a point of the draft - the edge has only
/// its two ends. `None` when the three points lie on one line (or two of them coincide).
pub(crate) fn arc_through(start: DVec2, middle: DVec2, end: DVec2) -> Option<DraftArc> {
    refit_arc(start, end, middle)
}

/// The arc edge a **start**, a **centre** and an **end** pick make: the circle of radius
/// `|start - centre|` about the centre, swept counter-clockwise from the start ray to the
/// end pick's ray - the end point is the end pick **projected onto the circle** along its ray,
/// so the edge's ends sit on the arc whatever the pick was.
///
/// Answers the end point and the arc. `None` when the start or the end pick stands on the
/// centre, or when the end ray is the start ray (a zero sweep).
pub(crate) fn arc_by_center_end(
    start: DVec2,
    center: DVec2,
    end: DVec2,
) -> Option<(DVec2, DraftArc)> {
    use std::f64::consts::TAU;
    let radius = start.distance(center);
    let lead = end.distance(center);
    if radius <= 1e-12 || lead <= 1e-12 {
        return None;
    }
    let end = center + (end - center) * (radius / lead);
    let angle = |point: DVec2| (point.y - center.y).atan2(point.x - center.x);
    let sweep = (angle(end) - angle(start)).rem_euclid(TAU);
    if sweep <= 1e-12 || TAU - sweep <= 1e-12 {
        return None;
    }
    Some((
        end,
        DraftArc {
            center,
            radius,
            ccw: true,
        },
    ))
}

/// The arc edge a **start**, a **centre** and a **sweep** make: the circle of radius
/// `|start - centre|` about the centre, turned by `angle` radians - positive counter-clockwise,
/// negative clockwise - from the start point to the end point it computes.
///
/// Answers the end point and the arc. `None` when the start stands on the centre, or when the
/// sweep is zero, not a number, or a whole turn (or more) either way.
pub(crate) fn arc_by_center_angle(
    start: DVec2,
    center: DVec2,
    angle: f64,
) -> Option<(DVec2, DraftArc)> {
    use std::f64::consts::TAU;
    let radius = start.distance(center);
    if radius <= 1e-12 || !angle.is_finite() || angle == 0.0 || angle.abs() >= TAU {
        return None;
    }
    let (sin, cos) = angle.sin_cos();
    let arm = start - center;
    let end = center + DVec2::new(arm.x * cos - arm.y * sin, arm.x * sin + arm.y * cos);
    Some((
        end,
        DraftArc {
            center,
            radius,
            ccw: angle > 0.0,
        },
    ))
}

/// The four corners of the rectangle two opposite corners `first` and `second` span, in order
/// round it: the low corner `(min Y, min Z)`, `+Y`, the high corner, `+Z` - closing back on the
/// low corner.
///
/// `None` when the two corners share a `Y` or a `Z` (a zero width or height makes no rectangle).
/// Shared by `section rectangle`, the canvas' rectangle tool and its ghost, so the four points
/// the command adds and the outline the pointer previews are the same corners.
pub(crate) fn rectangle_corners(first: DVec2, second: DVec2) -> Option<[DVec2; 4]> {
    let (y0, y1) = if first.x <= second.x {
        (first.x, second.x)
    } else {
        (second.x, first.x)
    };
    let (z0, z1) = if first.y <= second.y {
        (first.y, second.y)
    } else {
        (second.y, first.y)
    };
    if !(y0.is_finite() && y1.is_finite() && z0.is_finite() && z1.is_finite()) {
        return None;
    }
    if y1 - y0 <= 1e-12 || z1 - z0 <= 1e-12 {
        return None;
    }
    Some([
        DVec2::new(y0, z0),
        DVec2::new(y1, z0),
        DVec2::new(y1, z1),
        DVec2::new(y0, z1),
    ])
}

/// Largest sagitta a chord of a painted arc may stand off its circle, in points.
///
/// A fifth of a point is below what the eye resolves on screen, so a chord staying under it reads
/// as the circle it samples at any zoom.
const ARC_SAGITTA: f32 = 0.2;

/// Fewest chords a painted arc is sampled with: a sub-pixel arc is still drawn as a curve.
const ARC_MIN_STEPS: usize = 8;

/// Most chords a painted arc is sampled with, so a wild zoom cannot build a polyline of thousands
/// of points in one frame.
const ARC_MAX_STEPS: usize = 256;

/// The arc `arc` from `from` to `to` as a polyline of `steps` chords (at least two): the two ends
/// and the points between them.
///
/// `steps` is the resolution the canvas asks for - [`arc_steps`] computes it for the zoom - so the
/// same arc is a smooth curve on screen and a handful of chords when zoomed far out.
pub(crate) fn arc_points(arc: DraftArc, from: DVec2, to: DVec2, steps: usize) -> Vec<DVec2> {
    let steps = steps.max(2);
    let mut points: Vec<DVec2> = (0..=steps)
        .map(|step| arc_point(arc, from, to, step as f64 / steps as f64))
        .collect();
    // The ends are the edge's own points, bit for bit what the lines beside it end at.
    points[0] = from;
    points[steps] = to;
    points
}

/// How many chords the arc `arc` from `from` to `to` needs on screen, `screen_radius` being the
/// radius of its circle in points: a step whose sagitta stays under [`ARC_SAGITTA`], bounded by
/// [`ARC_MIN_STEPS`] and [`ARC_MAX_STEPS`].
///
/// `r (1 - cos(step / 2)) <= ARC_SAGITTA` solved for the step, so the sampling follows the zoom:
/// the fillet is a round arc at any scale instead of a few long chords.
pub(crate) fn arc_steps(arc: DraftArc, from: DVec2, to: DVec2, screen_radius: f32) -> usize {
    let sweep = arc_turn(arc, from, to).abs() as f32;
    if !sweep.is_finite() || sweep <= 0.0 {
        return ARC_MIN_STEPS;
    }
    let radius = screen_radius.max(0.0);
    let step = 2.0 * (1.0 - (ARC_SAGITTA / radius).min(1.0)).acos();
    if step <= f32::EPSILON {
        return ARC_MAX_STEPS;
    }
    let steps = (sweep / step).ceil();
    if !steps.is_finite() {
        return ARC_MAX_STEPS;
    }
    (steps as usize).clamp(ARC_MIN_STEPS, ARC_MAX_STEPS)
}

/// How many chords a whole **circle** needs on screen, `screen_radius` being its radius in
/// points: the sagitta rule of [`arc_steps`] over a full turn - the sampling the box, the lasso
/// and the selection ring of a circle take.
pub(crate) fn circle_steps(screen_radius: f32) -> usize {
    let radius = screen_radius.max(0.0);
    let step = 2.0 * (1.0 - (ARC_SAGITTA / radius).min(1.0)).acos();
    if step <= f32::EPSILON {
        return ARC_MAX_STEPS;
    }
    let steps = (std::f32::consts::TAU / step).ceil();
    if !steps.is_finite() {
        return ARC_MAX_STEPS;
    }
    (steps as usize).clamp(ARC_MIN_STEPS, ARC_MAX_STEPS)
}

/// The point of the arc `arc` (from `from` to `to`) closest to `point`, and how far apart they
/// are, in metres: a pointer past either end of the arc takes that end.
fn closest_on_arc(arc: DraftArc, from: DVec2, to: DVec2, point: DVec2) -> (DVec2, f64) {
    use std::f64::consts::TAU;
    let start = (from.y - arc.center.y).atan2(from.x - arc.center.x);
    let turn = arc_turn(arc, from, to);
    let angle = (point.y - arc.center.y).atan2(point.x - arc.center.x);
    // The pointer's angle from the arc's start, in the direction the arc runs, clamped to its
    // sweep: a pointer past either end takes that end.
    let offset = angle - start;
    let along = if arc.ccw {
        offset.rem_euclid(TAU).min(turn)
    } else {
        let back = -((-offset).rem_euclid(TAU));
        back.max(turn)
    };
    let at = start + along;
    let closest = DVec2::new(
        arc.center.x + arc.radius * at.cos(),
        arc.center.y + arc.radius * at.sin(),
    );
    (closest, closest.distance(point))
}

/// The points of the circle (`center`, `radius`) where a line through `from` touches it
/// tangentially, in metres.
///
/// Two points when `from` lies outside the circle - the foot of each tangent line is at `r²/d²`
/// of the way from the centre to `from`, with a half-chord of `r·√(d² − r²)/d` either side of it,
/// so both satisfy `CT = r` and `PT ⟂ CT` - the point itself when `from` lies on the circle
/// (the tangent there is perpendicular to the radius), and **none** when it lies strictly inside:
/// no line through a point inside a circle can miss it.
fn tangent_points(from: DVec2, center: DVec2, radius: f64) -> Vec<DVec2> {
    let offset = from - center;
    let distance = offset.length();
    if !(radius.is_finite() && radius > 0.0 && distance.is_finite()) {
        return Vec::new();
    }
    if (distance - radius).abs() <= ON_LINE_TOLERANCE {
        return vec![from];
    }
    if distance < radius {
        return Vec::new();
    }
    let square = distance * distance;
    let base = center + offset * (radius * radius / square);
    let reach = (square - radius * radius).max(0.0).sqrt();
    // The vector perpendicular to the centre-to-from ray, scaled to the half-chord.
    let side = DVec2::new(-offset.y, offset.x) * (radius * reach / square);
    vec![base + side, base - side]
}

/// The arc length from the start of `arc` (from `from` towards `to`) to `point`, in metres, never
/// past the arc's own sweep.
fn arc_along(arc: DraftArc, from: DVec2, to: DVec2, point: DVec2) -> f64 {
    use std::f64::consts::TAU;
    let start = (from.y - arc.center.y).atan2(from.x - arc.center.x);
    let angle = (point.y - arc.center.y).atan2(point.x - arc.center.x);
    let offset = angle - start;
    let along = if arc.ccw {
        offset.rem_euclid(TAU)
    } else {
        (-offset).rem_euclid(TAU)
    };
    arc.radius * along.min(arc_turn(arc, from, to).abs())
}

/// Whether `point` lies strictly inside the arc `arc` from `from` to `to`: on its circle within
/// [`ON_LINE_TOLERANCE`], inside its sweep and more than that tolerance from either end.
fn point_on_open_arc(arc: DraftArc, from: DVec2, to: DVec2, point: DVec2) -> bool {
    if arc.radius <= ON_LINE_TOLERANCE
        || point.distance(from) <= ON_LINE_TOLERANCE
        || point.distance(to) <= ON_LINE_TOLERANCE
    {
        return false;
    }
    if ((point - arc.center).length() - arc.radius).abs() > ON_LINE_TOLERANCE {
        return false;
    }
    let sweep = arc.radius * arc_turn(arc, from, to).abs();
    let along = arc_along(arc, from, to, point);
    along > ON_LINE_TOLERANCE && along < sweep - ON_LINE_TOLERANCE
}

/// Whether two circles are the same circle: the same centre within [`ON_LINE_TOLERANCE`] and the
/// same radius.
fn same_circle(arc: DraftArc, center: DVec2, radius: f64) -> bool {
    arc.center.distance(center) <= ON_LINE_TOLERANCE
        && (arc.radius - radius).abs() <= ON_LINE_TOLERANCE
}

/// The points where the segment from `a1` to `a2` crosses the circle, strictly inside the
/// segment and never a tangency: at most two, in the order the segment meets them.
///
/// A line that misses the circle, or only touches it - two crossings closer than
/// [`ON_LINE_TOLERANCE`] - answers none, and so does a crossing at an end of the segment: an end
/// on the circle is a point of the draft, and the point rule cuts there.
fn segment_circle(a1: DVec2, a2: DVec2, center: DVec2, radius: f64) -> Vec<DVec2> {
    let along = a2 - a1;
    let length = along.length();
    if length <= ON_LINE_TOLERANCE || !length.is_finite() || radius <= 0.0 {
        return Vec::new();
    }
    let to_center = center - a1;
    let foot = to_center.dot(along) / length;
    let height = (to_center.perp_dot(along) / length).abs();
    let half_chord_squared = radius * radius - height * height;
    if half_chord_squared <= ON_LINE_TOLERANCE * ON_LINE_TOLERANCE {
        return Vec::new();
    }
    let half_chord = half_chord_squared.sqrt();
    let direction = along / length;
    [foot - half_chord, foot + half_chord]
        .into_iter()
        .filter(|at| *at > ON_LINE_TOLERANCE && *at < length - ON_LINE_TOLERANCE)
        .map(|at| a1 + direction * at)
        .collect()
}

/// The two points two circles cross at, when they cross transversally.
///
/// `None` when the circles are apart, one inside the other, concentric (one circle, or no
/// meeting) or tangent: two points closer than [`ON_LINE_TOLERANCE`] are a touch, not a crossing.
fn circle_circle(c1: DVec2, r1: f64, c2: DVec2, r2: f64) -> Option<[DVec2; 2]> {
    let offset = c2 - c1;
    let distance = offset.length();
    if distance <= ON_LINE_TOLERANCE || !distance.is_finite() || r1 <= 0.0 || r2 <= 0.0 {
        return None;
    }
    if distance > r1 + r2 + ON_LINE_TOLERANCE || distance < (r1 - r2).abs() - ON_LINE_TOLERANCE {
        return None;
    }
    let along = (r1 * r1 - r2 * r2 + distance * distance) / (2.0 * distance);
    let height_squared = r1 * r1 - along * along;
    if height_squared <= ON_LINE_TOLERANCE * ON_LINE_TOLERANCE {
        return None;
    }
    let height = height_squared.sqrt();
    let unit = offset / distance;
    let base = c1 + unit * along;
    let across = DVec2::new(-unit.y, unit.x) * height;
    Some([base - across, base + across])
}

/// Whether `point` lies strictly inside the straight segment from `start` to `end`: within
/// [`ON_LINE_TOLERANCE`] of the line and more than that tolerance away from either end.
fn on_open_segment(start: DVec2, end: DVec2, point: DVec2) -> bool {
    let along = end - start;
    let length_squared = along.length_squared();
    if length_squared <= f64::EPSILON || !length_squared.is_finite() {
        return false;
    }
    let fraction = (point - start).dot(along) / length_squared;
    if !(fraction > 0.0 && fraction < 1.0) {
        return false;
    }
    let closest = start + along * fraction;
    (point - closest).length() <= ON_LINE_TOLERANCE
        && (point - start).length() > ON_LINE_TOLERANCE
        && (point - end).length() > ON_LINE_TOLERANCE
}

/// The point two straight segments cross at, when their interiors meet strictly.
///
/// The 2D twin of the model's `Beam::crossing`: only a point strictly inside both, at least
/// [`ON_LINE_TOLERANCE`] from every end, and never on parallel or collinear lines - those share
/// no single crossing. The answer is halfway between the two points the lines come closest at,
/// so neither line is bent by more than half the tolerance they were matched within.
fn crossing_point(a1: DVec2, a2: DVec2, b1: DVec2, b2: DVec2) -> Option<DVec2> {
    let first = a2 - a1;
    let second = b2 - b1;
    let first_length = first.length();
    let second_length = second.length();
    if first_length <= ON_LINE_TOLERANCE || second_length <= ON_LINE_TOLERANCE {
        return None;
    }
    let denominator = first.perp_dot(second);
    if denominator.abs() <= CROSSING_SINE * first_length * second_length {
        return None;
    }
    let offset = b1 - a1;
    let along_first = offset.perp_dot(second) / denominator;
    let along_second = offset.perp_dot(first) / denominator;
    let interior = |along: f64, length: f64| {
        along * length > ON_LINE_TOLERANCE && (1.0 - along) * length > ON_LINE_TOLERANCE
    };
    if !interior(along_first, first_length) || !interior(along_second, second_length) {
        return None;
    }
    let on_first = a1 + first * along_first;
    let on_second = b1 + second * along_second;
    if (on_first - on_second).length() > ON_LINE_TOLERANCE {
        return None;
    }
    Some((on_first + on_second) * 0.5)
}

/// The fillet `radius` makes at the corner `sides` describes: the tangent points on the two lines
/// and the arc joining them - the same construction a corner of two lines is rounded off with
/// ([`SectionDraft::corner`]), measured from the corner the lines meet at rather than from a
/// point they share.
fn fillet_plan(sides: FilletSides, radius: f64) -> Result<ArcPlan, RadiusError> {
    if !(radius.is_finite() && radius > SAME_POINT) {
        return Err(RadiusError::NotPositive);
    }
    let first = sides.first_far - sides.corner;
    let second = sides.second_far - sides.corner;
    let (la, lb) = (first.length(), second.length());
    if la <= SAME_POINT || lb <= SAME_POINT {
        return Err(RadiusError::NoCorner);
    }
    let (ua, ub) = (first / la, second / lb);
    // The interior angle at the corner: a straight line (`π`) or a fold-back (`0`) makes none.
    let theta = ua.dot(ub).clamp(-1.0, 1.0).acos();
    if theta <= 1e-6 || std::f64::consts::PI - theta <= 1e-6 {
        return Err(RadiusError::NoCorner);
    }
    let half = theta * 0.5;
    let (sin, cos) = half.sin_cos();
    let trim = radius * cos / sin;
    if trim <= SAME_POINT {
        return Err(RadiusError::NotPositive);
    }
    if trim >= la - SAME_POINT || trim >= lb - SAME_POINT {
        return Err(RadiusError::TooLarge);
    }
    let first_end = sides.corner + ua * trim;
    let second_end = sides.corner + ub * trim;
    // The two directions never cancel: the corner angle stays clear of a straight line, so
    // `ua + ub` has a length.
    let bisector = (ua + ub).try_normalize().unwrap_or(ua);
    let center = sides.corner + bisector * (radius / sin);
    let ccw = (first_end - center).perp_dot(second_end - center) > 0.0;
    Ok(ArcPlan {
        first: first_end,
        second: second_end,
        arc: DraftArc {
            center,
            radius,
            ccw,
        },
    })
}

/// The point the infinite lines through `a1`-`a2` and `b1`-`b2` meet at, or `None` when either
/// has no direction or the two run parallel.
fn line_intersection(a1: DVec2, a2: DVec2, b1: DVec2, b2: DVec2) -> Option<DVec2> {
    let first = a2 - a1;
    let second = b2 - b1;
    let (first_length, second_length) = (first.length(), second.length());
    let denominator = first.perp_dot(second);
    if denominator.abs() <= CROSSING_SINE * first_length * second_length || denominator == 0.0 {
        return None;
    }
    let along = (b1 - a1).perp_dot(second) / denominator;
    Some(a1 + first * along)
}

/// One **chain** of picked lines as the offset walks it.
#[derive(Debug, Clone, PartialEq)]
struct OffsetChain {
    /// The picked lines in the order the walk visits them: the line's index in the draft and
    /// whether the walk runs along the line's own start→end direction.
    lines: Vec<(usize, bool)>,
    /// Whether the region the chain encloses lies on the **left** of the walk; `None` when the
    /// chain encloses no area at all (a single line, a straight run), where every line takes the
    /// left of its own direction as the positive side.
    interior_left: Option<bool>,
}

/// The side one picked line offsets towards.
#[derive(Debug, Clone, Copy, PartialEq)]
struct OffsetSide {
    /// The line's index in the draft.
    line: usize,
    /// The unit normal the **outer** side faces along: a positive distance moves the line along
    /// it. For an arc edge it is the chord's normal and is not read - [`Self::outward`] carries
    /// the arc's side.
    outer: DVec2,
    /// For an arc edge: whether its outer side is the radially outward one, so a positive
    /// distance grows its radius. `true` for a straight line.
    outward: bool,
}

/// The curve one picked line moves to under the offset.
#[derive(Debug, Clone, Copy, PartialEq)]
enum OffsetCarrier {
    /// A straight line moved along its outer normal: a point on it, its unit direction and the
    /// unit normal the outer side faces (a positive distance moved it along that normal).
    Line {
        /// A point of the offset line, in metres.
        through: DVec2,
        /// The offset line's unit direction - the line's own direction, unchanged.
        direction: DVec2,
        /// The unit normal a positive distance moved the line along.
        outer: DVec2,
    },
    /// An arc edge made concentric with a new radius.
    Arc {
        /// The circle's centre, unchanged, in metres.
        center: DVec2,
        /// The radius after the offset, in metres.
        radius: f64,
        /// The radius before it, so an end of the edge scales radially by `radius / before`.
        before: f64,
    },
}

/// Where the **free end** of a chain moves under the offset: a straight line's end along its
/// outer normal, an arc edge's end along its own ray from the centre.
fn offset_end(carrier: &OffsetCarrier, at: DVec2, distance: f64) -> DVec2 {
    match *carrier {
        OffsetCarrier::Line { outer, .. } => at + outer * distance,
        OffsetCarrier::Arc {
            center,
            radius,
            before,
        } => center + (at - center) * (radius / before),
    }
}

/// Where a **corner** of two picked lines moves under the offset: the point their two offset
/// curves meet at, nearest to the corner they shared.
///
/// Two offset lines cross (`line_intersection`); collinear lines move together along the same
/// normal; a line and an arc's circle cross, two arc circles cross, and two arcs on one circle
/// move radially together. A corner the offset curves no longer meet at - or whose mitre would
/// spike further than [`OFFSET_MITRE_REACH`] times the distance - is [`OffsetError::NoJoin`].
fn offset_join(
    first: &OffsetCarrier,
    second: &OffsetCarrier,
    at: DVec2,
    distance: f64,
) -> Result<DVec2, OffsetError> {
    match (*first, *second) {
        (
            OffsetCarrier::Line {
                through: a1,
                direction: d1,
                outer: n1,
            },
            OffsetCarrier::Line {
                through: a2,
                direction: d2,
                outer: n2,
            },
        ) => {
            if let Some(join) = line_intersection(a1, a1 + d1, a2, a2 + d2) {
                if (join - at).length() > OFFSET_MITRE_REACH * distance.abs() {
                    return Err(OffsetError::NoJoin);
                }
                return Ok(join);
            }
            // Parallel lines: a collinear pair moves together along the one normal, a fold-back
            // has no join at all.
            if n1.dot(n2) > 0.999_999 {
                return Ok(at + n1 * distance);
            }
            Err(OffsetError::NoJoin)
        }
        (
            OffsetCarrier::Line {
                through, direction, ..
            },
            OffsetCarrier::Arc { center, radius, .. },
        )
        | (
            OffsetCarrier::Arc { center, radius, .. },
            OffsetCarrier::Line {
                through, direction, ..
            },
        ) => nearest_to(at, line_meets_circle(through, direction, center, radius))
            .ok_or(OffsetError::NoJoin),
        (
            OffsetCarrier::Arc {
                center: c1,
                radius: r1,
                before: b1,
            },
            OffsetCarrier::Arc {
                center: c2,
                radius: r2,
                ..
            },
        ) => {
            // Two arcs on one circle move together: the corner follows its own ray.
            if c1.distance(c2) <= ON_LINE_TOLERANCE && (r1 - r2).abs() <= ON_LINE_TOLERANCE {
                return Ok(c1 + (at - c1) * (r1 / b1));
            }
            nearest_to(at, circles_meet(c1, r1, c2, r2)).ok_or(OffsetError::NoJoin)
        }
    }
}

/// The candidate of `candidates` nearest to `at`, if there is one.
fn nearest_to(at: DVec2, candidates: Vec<DVec2>) -> Option<DVec2> {
    candidates
        .into_iter()
        .min_by(|left, right| left.distance(at).total_cmp(&right.distance(at)))
}

/// The points where the infinite line through `through` along the unit `direction` meets the
/// circle: two where it crosses it, one where it touches it (within [`ON_LINE_TOLERANCE`]) and
/// none where it misses.
fn line_meets_circle(through: DVec2, direction: DVec2, center: DVec2, radius: f64) -> Vec<DVec2> {
    if !(radius.is_finite() && radius > 0.0) {
        return Vec::new();
    }
    let to_center = center - through;
    let foot = to_center.dot(direction);
    let height = to_center.perp_dot(direction).abs();
    if height > radius + ON_LINE_TOLERANCE {
        return Vec::new();
    }
    let base = through + direction * foot;
    if height >= radius - ON_LINE_TOLERANCE {
        return vec![base];
    }
    let half = (radius * radius - height * height).max(0.0).sqrt();
    vec![base - direction * half, base + direction * half]
}

/// The points where two circles meet: the two they cross at, the one they touch at (within
/// [`ON_LINE_TOLERANCE`]) and none where they are apart or one lies inside the other.
fn circles_meet(c1: DVec2, r1: f64, c2: DVec2, r2: f64) -> Vec<DVec2> {
    let offset = c2 - c1;
    let distance = offset.length();
    if !distance.is_finite()
        || distance <= ON_LINE_TOLERANCE
        || !(r1.is_finite() && r1 > 0.0)
        || !(r2.is_finite() && r2 > 0.0)
    {
        return Vec::new();
    }
    if distance > r1 + r2 + ON_LINE_TOLERANCE || distance < (r1 - r2).abs() - ON_LINE_TOLERANCE {
        return Vec::new();
    }
    let along = (r1 * r1 - r2 * r2 + distance * distance) / (2.0 * distance);
    let height_squared = r1 * r1 - along * along;
    let unit = offset / distance;
    let base = c1 + unit * along;
    if height_squared <= ON_LINE_TOLERANCE * ON_LINE_TOLERANCE {
        return vec![base];
    }
    let across = DVec2::new(-unit.y, unit.x) * height_squared.sqrt();
    vec![base - across, base + across]
}

/// The point of the line from `start` to `end` closest to `point`, and how far apart they are.
fn closest_on_segment(start: DVec2, end: DVec2, point: DVec2) -> (DVec2, f64) {
    let along = end - start;
    let length_squared = along.length_squared();
    if length_squared <= f64::EPSILON {
        return (start, start.distance(point));
    }
    let t = ((point - start).dot(along) / length_squared).clamp(0.0, 1.0);
    let closest = start + along * t;
    (closest, closest.distance(point))
}

#[cfg(test)]
mod tests {
    use super::super::tessellation::DENSITY_DISTANCE;
    use super::*;

    /// A draft with the three lines of a triangle, in millimetres.
    ///
    /// Three lines, three **points** - the lines share the corners, which is what "every line
    /// starts and ends by a point" means.
    fn triangle() -> SectionDraft {
        let mut draft = SectionDraft::new("T".to_owned());
        let [a, b, c] = [DVec2::ZERO, DVec2::new(100.0, 0.0), DVec2::new(0.0, 100.0)];
        draft.push_line(a, b);
        draft.push_line(b, c);
        draft.push_line(c, a);
        draft
    }

    #[test]
    fn a_line_of_no_length_is_not_drawn() {
        let mut draft = SectionDraft::new("D".to_owned());
        assert!(draft.is_empty());
        assert_eq!(
            draft.push_line(DVec2::new(5.0, 5.0), DVec2::new(5.0, 5.0)),
            None
        );
        assert!(draft.is_empty(), "a double click is not a line");
        assert!(draft.points().is_empty(), "and it places no point either");
        assert!(draft.push_line(DVec2::ZERO, DVec2::new(1.0, 0.0)).is_some());
        assert_eq!(draft.lines().len(), 1);
        assert_eq!(draft.points().len(), 2);
    }

    #[test]
    fn every_line_starts_and_ends_at_a_point_of_the_draft() {
        let draft = triangle();
        // The three lines name three points, not six ends: a corner drawn twice is one point.
        assert_eq!(draft.points().len(), 3);
        assert_eq!(
            draft.lines(),
            [
                DraftLine::new(0, 1),
                DraftLine::new(1, 2),
                DraftLine::new(2, 0)
            ]
        );
        for line in draft.lines() {
            let (start, end) = draft.line_points(*line);
            assert!(draft.point_id(start).is_some(), "the start is a point");
            assert!(draft.point_id(end).is_some(), "the end is a point");
        }

        // A point the draft already holds is reused, so the corner is shared rather than
        // duplicated - and a point no line uses is still a point of the draft.
        let mut loose = SectionDraft::new("L".to_owned());
        let id = loose.push_point(DVec2::new(10.0, 20.0));
        assert_eq!(loose.push_point(DVec2::new(10.0, 20.0)), id);
        assert_eq!(loose.points().len(), 1);
        assert_eq!(loose.degrees(), [0]);
        assert!(loose.push_line(DVec2::ZERO, DVec2::new(1.0, 0.0)).is_some());
        assert_eq!(loose.points().len(), 3, "the loose point is still there");
    }

    #[test]
    fn the_nearest_endpoint_is_captured_within_the_radius() {
        let draft = triangle();
        // A point a tenth of a millimetre from the corner at (100, 0) is captured onto it.
        let near = DVec2::new(100.05, 0.05);
        assert_eq!(
            draft.nearest_endpoint(near, 1.0),
            Some(DVec2::new(100.0, 0.0))
        );
        // Outside the radius nothing is captured.
        assert_eq!(draft.nearest_endpoint(near, 0.01), None);
        // The nearest of two ends wins.
        assert_eq!(
            draft.nearest_endpoint(DVec2::new(2.0, 97.0), 10.0),
            Some(DVec2::new(0.0, 100.0))
        );
    }

    #[test]
    fn closing_a_chain_runs_back_to_its_open_start() {
        let draft = triangle();
        // The triangle's three lines chain (0,0)->(100,0)->(0,100)->(0,0): the walk back from the
        // last point (0, 0) meets (0, 100), then (100, 0), then the open start (0, 0)... every
        // point meets two lines, so it is closed already.
        assert_eq!(draft.closing_line(), ContourClose::AlreadyClosed);

        // Two lines of the same triangle: open at (0, 100), so the walk closes it there.
        let mut open = SectionDraft::new("O".to_owned());
        open.push_line(DVec2::ZERO, DVec2::new(100.0, 0.0));
        open.push_line(DVec2::new(100.0, 0.0), DVec2::new(0.0, 100.0));
        assert_eq!(
            open.closing_line(),
            ContourClose::Line {
                start: DVec2::new(0.0, 100.0),
                end: DVec2::ZERO
            }
        );

        // A single line has no contour to close, and nothing drawn has even less.
        let mut single = SectionDraft::new("S".to_owned());
        single.push_line(DVec2::ZERO, DVec2::new(100.0, 0.0));
        assert_eq!(single.closing_line(), ContourClose::Nothing);
        assert_eq!(
            SectionDraft::new("E".to_owned()).closing_line(),
            ContourClose::Nothing
        );
    }

    #[test]
    fn the_walk_follows_the_last_chain_and_stops_at_a_junction() {
        // Two separate chains: the walk belongs to the one the last line is in.
        let mut draft = SectionDraft::new("D".to_owned());
        draft.push_line(DVec2::ZERO, DVec2::new(10.0, 0.0));
        draft.push_line(DVec2::new(50.0, 0.0), DVec2::new(60.0, 0.0));
        draft.push_line(DVec2::new(60.0, 0.0), DVec2::new(60.0, 10.0));
        assert_eq!(
            draft.closing_line(),
            ContourClose::Line {
                start: DVec2::new(60.0, 10.0),
                end: DVec2::new(50.0, 0.0)
            }
        );

        // A junction (three lines on one point) is not one contour, so nothing is closed: the
        // point the walk meets first meets three lines.
        let mut junction = SectionDraft::new("J".to_owned());
        let hub = DVec2::new(10.0, 10.0);
        junction.push_line(DVec2::ZERO, hub);
        junction.push_line(hub, DVec2::new(20.0, 0.0));
        junction.push_line(hub, DVec2::new(10.0, 20.0));
        let hub_id = junction.point_id(hub).expect("the hub is a point");
        assert_eq!(junction.degree(hub_id), 3);
        assert_eq!(junction.closing_line(), ContourClose::Nothing);
    }

    #[test]
    fn closing_after_a_deleted_line_joins_the_two_open_ends() {
        // A 100 x 100 mm square drawn as one chain, closed by its fourth line.
        let corners = [
            DVec2::ZERO,
            DVec2::new(100.0, 0.0),
            DVec2::new(100.0, 100.0),
            DVec2::new(0.0, 100.0),
        ];
        let square = || {
            let mut draft = SectionDraft::new("Q".to_owned());
            for index in 0..4 {
                draft.push_line(corners[index], corners[(index + 1) % 4]);
            }
            draft
        };
        assert_eq!(square().closing_line(), ContourClose::AlreadyClosed);

        // Deleting any one line leaves exactly two open ends - the line's own two points - and
        // closing puts that line back, in its own direction, wherever it sat in the chain. A
        // line of the middle leaves the last line ending on a corner that joins two lines: the
        // closing line must still join the two open ends, not that corner.
        for deleted in 0..4 {
            let mut draft = square();
            assert!(draft.remove(
                &BTreeSet::new(),
                &BTreeSet::from([deleted]),
                &BTreeSet::new()
            ));
            let open: Vec<usize> = draft
                .degrees()
                .iter()
                .enumerate()
                .filter_map(|(point, degree)| (*degree == 1).then_some(point))
                .collect();
            assert_eq!(open.len(), 2, "line {deleted}: {open:?}");
            assert_eq!(
                draft.closing_line(),
                ContourClose::Line {
                    start: corners[deleted],
                    end: corners[(deleted + 1) % 4],
                },
                "line {deleted}"
            );
            // Closing with that line makes the square whole again.
            if let ContourClose::Line { start, end } = draft.closing_line() {
                draft.push_line(start, end);
            }
            assert_eq!(
                draft.closing_line(),
                ContourClose::AlreadyClosed,
                "line {deleted} closed the square"
            );
            assert!(!draft.closed_loops().open, "line {deleted}");
        }
    }

    #[test]
    fn the_degree_of_a_point_counts_the_lines_that_meet_it() {
        let draft = triangle();
        // Every corner of the triangle joins two lines; `degrees` is what the open-point rings
        // are drawn from.
        assert_eq!(draft.degrees(), [2, 2, 2]);
        let corner = draft.point_id(DVec2::ZERO).expect("the corner is a point");
        assert_eq!(draft.degree(corner), 2);
        assert_eq!(draft.degree(draft.points().len() - 1), 2);

        // The ends of an open chain join one line, and a point no line uses joins none - the two
        // cases the editor rings as open.
        let mut open = SectionDraft::new("O".to_owned());
        open.push_line(DVec2::ZERO, DVec2::new(100.0, 0.0));
        open.push_point(DVec2::new(5.0, 5.0));
        assert_eq!(open.degrees(), [1, 1, 0]);

        // A point a nanometre off a corner is that corner: a typed coordinate can move the last
        // bit, and `push_line` resolves it to the point that exists.
        let mut near = SectionDraft::new("N".to_owned());
        near.push_line(DVec2::ZERO, DVec2::new(0.1, 0.0));
        near.push_line(DVec2::new(0.0, 5e-10), DVec2::new(0.1, 0.1));
        assert_eq!(near.points().len(), 3);
        assert_eq!(near.degrees(), [2, 1, 1]);
    }

    #[test]
    fn the_middle_of_an_edge_is_captured_within_the_radius() {
        let draft = triangle();
        // The edge from (0, 0) to (100, 0) has its middle at (50, 0).
        assert_eq!(
            draft.nearest_middle(DVec2::new(52.0, 2.0), 5.0),
            Some(DVec2::new(50.0, 0.0))
        );
        assert_eq!(draft.nearest_middle(DVec2::new(52.0, 2.0), 1.0), None);
        // Nothing drawn, nothing to capture.
        assert_eq!(
            SectionDraft::new("E".to_owned()).nearest_middle(DVec2::ZERO, 10.0),
            None
        );
    }

    #[test]
    fn a_line_is_captured_by_its_whole_length_and_only_inside_it() {
        let mut draft = SectionDraft::new("E".to_owned());
        draft.push_line(DVec2::ZERO, DVec2::new(100.0, 0.0));

        // A point beside the line slides onto it, at its own coordinate along it.
        let snap = draft
            .nearest_curve(DVec2::new(30.0, 4.0), 5.0)
            .expect("the line is within reach");
        let CurveSnap::Line { start, end, point } = snap else {
            panic!("a line was captured: {snap:?}");
        };
        assert_eq!((start, end), (DVec2::ZERO, DVec2::new(100.0, 0.0)));
        assert_eq!(point, DVec2::new(30.0, 0.0));

        // Past an end the capture stops on the end - a line has no length beyond it.
        let snap = draft
            .nearest_curve(DVec2::new(120.0, 2.0), 30.0)
            .expect("the end is within reach");
        assert_eq!(snap.point(), DVec2::new(100.0, 0.0));

        // Too far is not captured at all.
        assert_eq!(draft.nearest_curve(DVec2::new(30.0, 9.0), 5.0), None);
    }

    /// Draws the closed square from `low` to `high` (millimetres) into `draft`.
    fn square(draft: &mut SectionDraft, low: f64, high: f64) {
        let corners = [
            DVec2::new(low, low),
            DVec2::new(high, low),
            DVec2::new(high, high),
            DVec2::new(low, high),
        ];
        for index in 0..4 {
            draft.push_line(corners[index], corners[(index + 1) % 4]);
        }
    }

    #[test]
    fn finishing_reads_the_inside_of_closed_chains() {
        // A 100 x 100 mm square: one outline, two triangles, its own area.
        let mut draft = SectionDraft::new("Bar".to_owned());
        square(&mut draft, 0.0, 0.1);
        let finish = draft.finish().expect("the square finishes");
        assert_eq!(finish.regions.regions.len(), 1);
        assert_eq!(finish.regions.holes(), 0);
        assert_eq!(finish.summary().triangles, 2);
        assert!((finish.summary().area - 0.01).abs() < 1e-9);
        assert!(finish.mesh.contains(DVec2::new(0.05, 0.05)));

        // A hole as a second chain, drawn the other way round: it is cut out by containment.
        square(&mut draft, 0.02, 0.04);
        let finish = draft.finish().expect("the ring finishes");
        assert_eq!(finish.regions.holes(), 1);
        assert!((finish.summary().area - (0.01 - 0.0004)).abs() < 1e-9);
        assert!(!finish.mesh.contains(DVec2::new(0.03, 0.03)));
        assert!(finish.mesh.contains(DVec2::new(0.01, 0.05)));
    }

    #[test]
    fn finishing_refuses_what_is_not_a_closed_contour() {
        assert_eq!(
            SectionDraft::new("E".to_owned()).finish(),
            Err(DraftError::Nothing)
        );

        // One line has a free end.
        let mut open = SectionDraft::new("Open".to_owned());
        open.push_line(DVec2::ZERO, DVec2::new(0.1, 0.0));
        assert_eq!(open.finish(), Err(DraftError::OpenChain));

        // A point no line uses is not part of any contour.
        let mut loose = SectionDraft::new("Loose".to_owned());
        square(&mut loose, 0.0, 0.1);
        loose.push_point(DVec2::new(0.5, 0.5));
        assert_eq!(loose.finish(), Err(DraftError::LoosePoint));

        // Three lines on one point make a junction.
        let mut junction = SectionDraft::new("J".to_owned());
        let hub = DVec2::new(0.05, 0.05);
        junction.push_line(DVec2::ZERO, hub);
        junction.push_line(hub, DVec2::new(0.1, 0.05));
        junction.push_line(hub, DVec2::new(0.05, 0.1));
        assert_eq!(junction.finish(), Err(DraftError::Junction));

        // Two lines walking out and back enclose nothing.
        let mut out_and_back = SectionDraft::new("B".to_owned());
        out_and_back.push_line(DVec2::ZERO, DVec2::new(0.1, 0.0));
        out_and_back.push_line(DVec2::new(0.1, 0.0), DVec2::ZERO);
        assert_eq!(out_and_back.finish(), Err(DraftError::TooFewEdges));

        // A loop that crosses itself.
        let mut bow = SectionDraft::new("X".to_owned());
        bow.push_line(DVec2::ZERO, DVec2::new(0.1, 0.1));
        bow.push_line(DVec2::new(0.1, 0.1), DVec2::new(0.1, 0.0));
        bow.push_line(DVec2::new(0.1, 0.0), DVec2::new(0.0, 0.1));
        bow.push_line(DVec2::new(0.0, 0.1), DVec2::ZERO);
        assert_eq!(
            bow.finish(),
            Err(DraftError::Region(RegionError::SelfIntersecting))
        );
    }

    #[test]
    fn a_circle_is_a_closed_loop_carried_by_its_centre_point() {
        let mut draft = SectionDraft::new("C".to_owned());
        let center = DVec2::new(0.05, 0.05);
        let circle = draft
            .push_circle(center, 0.025)
            .expect("a circle with a positive radius is drawn");
        assert_eq!(draft.circles(), [circle]);
        // The centre is a point of the draft - the first one, since the draft was empty.
        assert_eq!(circle.center, 0);
        assert_eq!(draft.points(), [center]);
        assert_eq!(draft.circle_center(circle), center);
        assert!(draft.is_circle_center(0));
        assert!(!draft.is_empty());

        // A second circle centred on the same point shares it; a different point is a new one.
        assert!(draft.push_circle(center, 0.05).is_some());
        assert_eq!(draft.points().len(), 1);
        assert!(draft.push_circle(DVec2::new(0.2, 0.2), 0.01).is_some());
        assert_eq!(draft.points().len(), 2);

        // The same circle twice is not drawn twice, and no radius is not a circle.
        assert_eq!(draft.push_circle(center, 0.025), None);
        assert_eq!(draft.push_circle(center, 0.0), None);
        assert_eq!(draft.push_circle(center, -0.01), None);
        assert_eq!(draft.push_circle(center, f64::NAN), None);

        // A lone circle is closed: one loop, nothing open, its perimeter and area its own.
        let mut lone = SectionDraft::new("Lone".to_owned());
        lone.push_circle(center, 0.025);
        let closed = lone.closed_loops();
        assert_eq!(closed.loops.len(), 1);
        assert!(!closed.open, "a circle has no open end");
        let perimeter = std::f64::consts::TAU * 0.025;
        assert!((closed.loops[0].perimeter() - perimeter).abs() < 1e-12);
        let finish = lone.finish().expect("a circle finishes");
        assert_eq!(finish.regions.regions.len(), 1);
        assert_eq!(finish.regions.holes(), 0);
        // The mesh covers the chords of the sampled circle: a little short of its exact area.
        assert!((finish.summary().area - std::f64::consts::PI * 0.025_f64.powi(2)).abs() < 1e-5);
        assert!(lone.closed_material().is_some());
    }

    #[test]
    fn a_circle_is_a_hole_when_it_sits_inside_a_closed_loop() {
        // A 100 x 100 mm square with a 25 mm radius circle inside: the circle is cut out.
        let mut draft = SectionDraft::new("Ring".to_owned());
        square(&mut draft, 0.0, 0.1);
        draft.push_circle(DVec2::new(0.05, 0.05), 0.025);
        let closed = draft.closed_loops();
        assert_eq!(closed.loops.len(), 2);
        assert!(!closed.open);
        let finish = draft.finish().expect("the ring finishes");
        assert_eq!(finish.regions.holes(), 1);
        let expected = 0.01 - std::f64::consts::PI * 0.025_f64.powi(2);
        assert!((finish.summary().area - expected).abs() < 1e-5);

        // A point no line uses is still loose - unless a circle is centred on it.
        let mut loose = SectionDraft::new("Loose".to_owned());
        square(&mut loose, 0.0, 0.1);
        loose.push_circle(DVec2::new(0.05, 0.05), 0.025);
        loose.push_point(DVec2::new(0.3, 0.3));
        assert!(loose.closed_loops().open);
        assert_eq!(loose.finish(), Err(DraftError::LoosePoint));

        // A line dangling from a circle's centre is still an open end.
        let mut dangling = SectionDraft::new("Dangling".to_owned());
        let center = DVec2::new(0.05, 0.05);
        dangling.push_circle(center, 0.025);
        dangling.push_line(center, DVec2::new(0.1, 0.05));
        assert!(dangling.closed_loops().open);
        assert_eq!(dangling.finish(), Err(DraftError::OpenChain));
    }

    #[test]
    fn removing_points_and_lines_renumbers_the_survivors() {
        // A triangle (points 0..2, lines 0..2), a circle centred on point 3, and a free line
        // between points 4 and 5.
        let mut draft = triangle();
        draft.push_circle(DVec2::new(50.0, 50.0), 25.0);
        draft.push_line(DVec2::new(200.0, 0.0), DVec2::new(300.0, 0.0));
        assert_eq!(draft.points().len(), 6);
        assert_eq!(draft.lines().len(), 4);

        // Nothing to remove - no pick, or ids the draft does not hold - changes nothing.
        assert!(!draft.remove(&BTreeSet::new(), &BTreeSet::new(), &BTreeSet::new()));
        assert!(!draft.remove(
            &BTreeSet::from([99]),
            &BTreeSet::from([99]),
            &BTreeSet::new()
        ));
        assert_eq!(draft.points().len(), 6);

        // Removing corner 1 takes the two lines through it with it: the triangle's third line
        // survives, renumbered, and the circle and the free line follow their points.
        assert!(draft.remove(&BTreeSet::from([1]), &BTreeSet::new(), &BTreeSet::new()));
        assert_eq!(
            draft.points(),
            [
                DVec2::ZERO,
                DVec2::new(0.0, 100.0),
                DVec2::new(50.0, 50.0),
                DVec2::new(200.0, 0.0),
                DVec2::new(300.0, 0.0),
            ]
        );
        assert_eq!(draft.lines(), [DraftLine::new(1, 0), DraftLine::new(3, 4)]);
        assert_eq!(draft.circles().len(), 1);
        assert_eq!(
            draft.circle_center(draft.circles()[0]),
            DVec2::new(50.0, 50.0)
        );
        assert!(draft.is_circle_center(2));

        // A picked line goes on its own, leaving its points in the draft.
        assert!(draft.remove(&BTreeSet::new(), &BTreeSet::from([1]), &BTreeSet::new()));
        assert_eq!(draft.lines(), [DraftLine::new(1, 0)]);
        assert_eq!(draft.points().len(), 5);

        // Removing the circle's centre takes the circle with it.
        assert!(draft.remove(&BTreeSet::from([2]), &BTreeSet::new(), &BTreeSet::new()));
        assert!(draft.circles().is_empty());
        assert_eq!(draft.points().len(), 4);
        assert_eq!(draft.lines(), [DraftLine::new(1, 0)]);
    }

    #[test]
    fn the_circle_centre_snaps_as_a_point_and_its_circumference_by_the_beam_lock() {
        use std::f64::consts::TAU;
        let center = DVec2::new(0.05, 0.05);
        let radius = 0.03;
        let mut draft = SectionDraft::new("C".to_owned());
        draft.push_circle(center, radius);

        // `snap node` captures the centre exactly like a point of the outline.
        assert_eq!(
            draft.nearest_endpoint(DVec2::new(0.0502, 0.0499), 1e-3),
            Some(center)
        );

        // `snap beam` captures the circumference: closest point on the ray through the pointer.
        let snap = draft
            .nearest_curve(DVec2::new(0.082, 0.05), 0.005)
            .expect("the circumference is within reach");
        let CurveSnap::Circle {
            center: snapped,
            radius: snapped_radius,
            point,
            along,
        } = snap
        else {
            panic!("a circle was captured: {snap:?}");
        };
        assert_eq!(snapped, center);
        assert_eq!(snapped_radius, radius);
        assert!(
            (point - DVec2::new(0.05 + radius, 0.05))
                .abs()
                .max_element()
                < 1e-12
        );
        assert!(along.abs() < 1e-12, "the +Y point is the start of the arc");
        assert!(snap.distance().abs() < 1e-12);

        // A quarter of a turn up is a quarter of the circumference along.
        let up = draft
            .nearest_curve(DVec2::new(0.05, 0.08), 0.005)
            .expect("the top of the circle is within reach");
        assert!((up.distance() - radius * TAU / 4.0).abs() < 1e-12);
        let point = up
            .point_at(radius * TAU / 4.0)
            .expect("a quarter turn is on the circle");
        assert!(
            (point - DVec2::new(0.05, 0.05 + radius))
                .abs()
                .max_element()
                < 1e-12
        );
        // The typed distance slides along the arc; past the circumference there is none.
        assert!(up.point_at(-1.0).is_none());
        assert!(up.point_at(radius * TAU + 1e-3).is_none());
        let start = up.point_at(0.0).expect("the start of the arc");
        assert!((start - DVec2::new(0.08, 0.05)).abs().max_element() < 1e-12);

        // Too far from the circumference is not captured.
        assert_eq!(draft.nearest_curve(center, 0.005), None);

        // A line and a circle compete on distance: the nearer one is captured.
        draft.push_line(DVec2::new(0.05, 0.1), DVec2::new(0.1, 0.1));
        let near_line = draft
            .nearest_curve(DVec2::new(0.08, 0.099), 0.005)
            .expect("the line is within reach");
        assert!(matches!(near_line, CurveSnap::Line { .. }));
    }

    #[test]
    fn the_tangent_snap_captures_the_tangent_point_of_a_circle() {
        // A circle of 10 mm about the origin, and the line being drawn starts 20 mm away on +Y.
        let center = DVec2::ZERO;
        let radius = 0.01;
        let from = DVec2::new(0.02, 0.0);
        let mut draft = SectionDraft::new("C".to_owned());
        draft.push_circle(center, radius);

        // From a point 2r away the tangent points sit at r/2 across and r·√3/2 up and down:
        // `0.005, ±0.00866` metres.
        let upper = DVec2::new(0.005, radius * 3.0_f64.sqrt() / 2.0);
        let lower = DVec2::new(0.005, -radius * 3.0_f64.sqrt() / 2.0);

        // The pointer near the top of the circle takes the upper tangent point ...
        let snapped = draft
            .nearest_tangent(from, DVec2::new(0.005, 0.0105), 0.003)
            .expect("the circle is within reach");
        assert!((snapped - upper).abs().max_element() < 1e-12, "{snapped:?}");
        // ... and one near the bottom takes the lower one.
        let underside = draft
            .nearest_tangent(from, DVec2::new(0.005, -0.0105), 0.003)
            .expect("the circle is within reach");
        assert!(
            (underside - lower).abs().max_element() < 1e-12,
            "{underside:?}"
        );

        // Both are **tangent**: on the circle, and the radius there is perpendicular to the edge
        // the line tool would draw from `from` to it.
        for at in [snapped, underside] {
            assert!(((at - center).length() - radius).abs() < 1e-12, "{at:?}");
            assert!(
                (at - center).dot(at - from).abs() < 1e-12,
                "the edge would cross the circle instead of touching it: {at:?}"
            );
        }

        // Out of reach of the circumference nothing is captured, and the snap only ever offers
        // the tangent points - never the point of the circle under the pointer.
        assert_eq!(
            draft.nearest_tangent(from, DVec2::new(0.02, 0.0), 0.003),
            None
        );
        assert_eq!(
            draft.nearest_tangent(from, DVec2::new(-0.03, 0.0), 0.003),
            None
        );
        // From inside the circle there is no tangent line at all.
        assert_eq!(
            draft.nearest_tangent(DVec2::new(0.002, 0.0), DVec2::new(0.01, 0.0), 0.003),
            None
        );
        // From a point **on** the circle the tangent point is the point itself.
        assert_eq!(
            draft.nearest_tangent(DVec2::new(0.01, 0.0), DVec2::new(0.0105, 0.0005), 0.003),
            Some(DVec2::new(0.01, 0.0))
        );

        // A straight line is no tangent target: only circles and arc edges are.
        let mut straight = SectionDraft::new("L".to_owned());
        straight.push_line(DVec2::ZERO, DVec2::new(0.05, 0.0));
        assert_eq!(
            straight.nearest_tangent(from, DVec2::new(0.02, 0.001), 0.003),
            None
        );
    }

    #[test]
    fn the_tangent_snap_only_offers_points_that_lie_on_an_arc_edge() {
        // A quarter arc of 10 mm about the origin, from `+Y` up to `+Z` (first quadrant).
        let center = DVec2::ZERO;
        let radius = 0.01;
        let arc = DraftArc {
            center,
            radius,
            ccw: true,
        };
        let mut draft = SectionDraft::new("A".to_owned());
        draft.push_edge(DVec2::new(radius, 0.0), DVec2::new(0.0, radius), Some(arc));

        // The tangent points from `from` (20 mm out on +Y) sit at `0.005, ±0.00866`: only the
        // upper one lies on the quarter arc.
        let from = DVec2::new(0.02, 0.0);
        let upper = DVec2::new(0.005, radius * 3.0_f64.sqrt() / 2.0);
        let snapped = draft
            .nearest_tangent(from, DVec2::new(0.0095, 0.003), 0.003)
            .expect("the arc is within reach");
        assert!((snapped - upper).abs().max_element() < 1e-12, "{snapped:?}");

        // From below the circle both tangent points lie off the arc: nothing is offered.
        assert_eq!(
            draft.nearest_tangent(DVec2::new(0.0, -0.02), DVec2::new(0.009, 0.004), 0.003),
            None
        );
    }

    /// A closed right-angle corner, in metres: `(0, 100) -> (0, 0) -> (100, 0) -> (0, 100)`
    /// millimetres, so lines 0 and 1 meet at the origin.
    fn corner() -> SectionDraft {
        let mut draft = SectionDraft::new("C".to_owned());
        let [a, corner, b] = [DVec2::new(0.0, 0.1), DVec2::ZERO, DVec2::new(0.1, 0.0)];
        draft.push_line(a, corner);
        draft.push_line(corner, b);
        draft.push_line(b, a);
        draft
    }

    #[test]
    fn a_fillet_rounds_the_corner_with_a_tangent_arc() {
        let mut draft = corner();
        assert_eq!(
            draft.shared_point(0, 1),
            Some(1),
            "the origin is line 0's end"
        );
        assert_eq!(
            draft.shared_point(0, 2),
            Some(0),
            "lines 0 and 2 meet at (0, 100)"
        );

        // A 20 mm radius reaches 20 mm along both lines; the centre sits on the bisector 20 mm from
        // each, so the arc is tangent to both.
        draft
            .round_corner(0, 1, 0.02, CornerKind::Fillet)
            .expect("a 20 mm fillet fits 100 mm lines");

        // The old corner is gone, the two tangent points took its place, and the third line - the
        // arc - joins them.
        assert_eq!(
            draft.point_id(DVec2::ZERO),
            None,
            "the corner point is deleted"
        );
        assert_eq!(draft.points().len(), 4);
        assert_eq!(draft.lines().len(), 4);
        let arc = draft.lines()[3].arc.expect("the new edge is an arc");
        assert!((arc.center - DVec2::new(0.02, 0.02)).abs().max_element() < 1e-12);
        assert!((arc.radius - 0.02).abs() < 1e-12);
        assert!(
            arc.ccw,
            "the arc turns counter-clockwise from the upright line"
        );
        let (start, end) = draft.line_points(draft.lines()[3]);
        assert!((start - DVec2::new(0.0, 0.02)).abs().max_element() < 1e-12);
        assert!((end - DVec2::new(0.02, 0.0)).abs().max_element() < 1e-12);
        // Both lines were cut back to their tangent points, and the arc's ends lie on its circle.
        assert!(
            (draft.points()[draft.lines()[0].end] - start)
                .abs()
                .max_element()
                < 1e-12
        );
        assert!(
            (draft.points()[draft.lines()[1].start] - end)
                .abs()
                .max_element()
                < 1e-12
        );
        for point in [start, end] {
            assert!((point.distance(arc.center) - arc.radius).abs() < 1e-12);
        }

        // The contour is still one closed loop, and its area is the triangle less the corner it
        // lost: the 20 mm square of the corner gives back the quarter disc the arc encloses.
        let closed = draft.closed_loops();
        assert!(!closed.open, "the rounded contour is closed");
        assert_eq!(closed.loops.len(), 1);
        let expected = 0.0046 + 0.0001 * std::f64::consts::PI;
        assert!(
            (closed.loops[0].signed_area().abs() - expected).abs() < 1e-9,
            "area {}",
            closed.loops[0].signed_area()
        );
        // `finish` takes the rounded contour too.
        assert!(draft.finish().is_ok());
    }

    #[test]
    fn a_chamfer_cuts_the_corner_with_a_straight_edge() {
        let mut draft = corner();
        draft
            .round_corner(0, 1, 0.02, CornerKind::Chamfer)
            .expect("a 20 mm chamfer fits 100 mm lines");
        assert_eq!(
            draft.point_id(DVec2::ZERO),
            None,
            "the corner point is deleted"
        );
        assert_eq!(draft.lines().len(), 4);
        let cut = draft.lines()[3];
        assert!(cut.arc.is_none(), "a chamfer is a straight edge");
        let (start, end) = draft.line_points(cut);
        assert!((start - DVec2::new(0.0, 0.02)).abs().max_element() < 1e-12);
        assert!((end - DVec2::new(0.02, 0.0)).abs().max_element() < 1e-12);
        // The triangle less the 20 mm corner triangle: the straight cut leaves 4800 mm2.
        let closed = draft.closed_loops();
        assert!(!closed.open);
        assert!((closed.loops[0].signed_area().abs() - 0.0048).abs() < 1e-9);
    }

    #[test]
    fn a_corner_that_the_geometry_refuses_leaves_the_draft_alone() {
        // No shared point: the two lines do not meet at a corner.
        let mut apart = SectionDraft::new("A".to_owned());
        apart.push_line(DVec2::ZERO, DVec2::new(0.1, 0.0));
        apart.push_line(DVec2::new(0.2, 0.0), DVec2::new(0.2, 0.1));
        let before = apart.clone();
        assert_eq!(
            apart.corner(0, 1, 0.01, CornerKind::Fillet),
            Err(CornerError::NoIntersection)
        );
        assert_eq!(
            apart.round_corner(0, 1, 0.01, CornerKind::Chamfer),
            Err(CornerError::NoIntersection)
        );
        assert_eq!(apart, before, "a refused corner changes nothing");

        // Collinear lines meet at a point but make no corner.
        let mut flat = SectionDraft::new("F".to_owned());
        flat.push_line(DVec2::ZERO, DVec2::new(0.1, 0.0));
        flat.push_line(DVec2::new(0.1, 0.0), DVec2::new(0.2, 0.0));
        assert_eq!(
            flat.corner(0, 1, 0.01, CornerKind::Fillet),
            Err(CornerError::NoCorner)
        );

        // A radius larger than the lines, or not positive, is refused; so is the same line twice.
        let mut draft = corner();
        assert_eq!(
            draft.corner(0, 1, 0.2, CornerKind::Fillet),
            Err(CornerError::TooLarge)
        );
        assert_eq!(
            draft.corner(0, 1, 0.0, CornerKind::Chamfer),
            Err(CornerError::NotPositive)
        );
        assert_eq!(
            draft.corner(0, 1, -0.01, CornerKind::Fillet),
            Err(CornerError::NotPositive)
        );
        assert_eq!(
            draft.corner(0, 0, 0.01, CornerKind::Fillet),
            Err(CornerError::NotTwoLines)
        );
        assert_eq!(
            draft.corner(0, 9, 0.01, CornerKind::Fillet),
            Err(CornerError::NotTwoLines)
        );

        // An arc edge is not a straight line: the new arc cannot be filleted again, and neither can
        // the line that shares its end.
        draft
            .round_corner(0, 1, 0.02, CornerKind::Fillet)
            .expect("the fillet fits");
        assert_eq!(
            draft.corner(1, 3, 0.005, CornerKind::Fillet),
            Err(CornerError::NotStraight)
        );
    }

    #[test]
    fn a_move_carries_an_arc_with_both_its_ends_and_refits_it_through_its_middle_with_one() {
        let mut draft = corner();
        draft
            .round_corner(0, 1, 0.02, CornerKind::Fillet)
            .expect("the fillet fits");
        let arc = draft.lines()[3].arc.expect("an arc edge");
        let (start, end) = draft.line_points(draft.lines()[3]);
        let ids: Vec<usize> = [start, end]
            .into_iter()
            .map(|point| draft.point_id(point).expect("both ends are points"))
            .collect();

        // Both ends carried by the same move take the centre along: the arc stays an arc.
        assert!(draft.move_points(&ids, DVec2::new(0.01, 0.0)));
        let moved = draft.lines()[3].arc.expect("still an arc after the move");
        assert!(
            (moved.center - (arc.center + DVec2::new(0.01, 0.0)))
                .abs()
                .max_element()
                < 1e-12
        );
        assert_eq!(moved.radius, arc.radius);
        assert!(
            !draft.closed_loops().open,
            "the moved contour is still closed"
        );

        // One end moved: the edge is **refitted through its old midpoint** - it stays an arc, the
        // moved end lands exactly where the move aimed it, the end that stayed stays, and the old
        // midpoint sits on the new arc.
        let edge = draft.lines()[3];
        let arc = edge.arc.expect("an arc edge");
        let (from, to) = draft.line_points(edge);
        let middle = arc_point(arc, from, to, 0.5);
        let from_id = draft.point_id(from).expect("the start is a point");
        let by = DVec2::new(0.0, -0.01);
        assert!(draft.move_points(&[from_id], by));
        let edge = draft.lines()[3];
        let moved = edge.arc.expect("the half-moved arc is still an arc");
        assert_ne!(moved.center, arc.center, "the circle was refitted");
        assert!(
            (draft.points()[edge.start] - (from + by)).length() < 1e-12,
            "the moved end lands where the move aimed it"
        );
        assert_eq!(draft.points()[edge.end], to, "the end that stayed stays");
        assert!(
            (middle.distance(moved.center) - moved.radius).abs() <= ON_LINE_TOLERANCE,
            "the refitted circle passes through the old midpoint"
        );
        assert!(
            point_on_open_arc(
                moved,
                draft.points()[edge.start],
                draft.points()[edge.end],
                middle
            ),
            "the bulge the arc had is kept"
        );
        assert!(arcs_hold_their_ends(&draft));
        assert!(
            !draft.closed_loops().open,
            "the refitted contour is still closed"
        );
    }

    #[test]
    fn moving_one_node_of_a_cut_circle_keeps_both_arcs_as_arcs() {
        // A circle cut into two arcs by a line crossing it twice: the line's middle piece is the
        // chord between the two crossings, and both arcs end at those crossings.
        let mut draft = SectionDraft::new("O".to_owned());
        let center = DVec2::new(0.05, 0.05);
        draft.push_circle(center, 0.03);
        draft.push_line(DVec2::new(0.0, 0.05), DVec2::new(0.10, 0.05));
        draft.resolve_intersections();
        assert!(draft.circles().is_empty());
        let arcs: Vec<usize> = draft
            .lines()
            .iter()
            .enumerate()
            .filter(|(_, line)| line.arc.is_some())
            .map(|(index, _)| index)
            .collect();
        assert_eq!(arcs.len(), 2, "the circle is cut into two arcs");
        let middles: Vec<DVec2> = arcs
            .iter()
            .map(|id| draft.line_middle(draft.lines()[*id]))
            .collect();

        // Drag one crossing point: neither arc becomes a straight line. Each is refitted through
        // its own old midpoint, the moved node lands where it was moved, and the chord that ends
        // there follows it.
        let crossing = DVec2::new(0.02, 0.05);
        let id = draft
            .point_id(crossing)
            .expect("the left crossing is a point");
        let by = DVec2::new(-0.01, 0.02);
        assert!(draft.move_points(&[id], by));
        assert!(
            (draft.points()[id] - (crossing + by)).length() < 1e-12,
            "the moved node lands where it was moved"
        );
        assert!(arcs_hold_their_ends(&draft));
        for (index, middle) in arcs.iter().zip(&middles) {
            let line = draft.lines()[*index];
            let arc = line.arc.expect("the arc stays an arc");
            assert!(
                line.start == id || line.end == id,
                "the arc still ends at the node that moved"
            );
            let (from, to) = draft.line_points(line);
            assert!(
                (middle.distance(arc.center) - arc.radius).abs() <= ON_LINE_TOLERANCE,
                "the arc is refitted through its old midpoint"
            );
            assert!(
                point_on_open_arc(arc, from, to, *middle),
                "the bulge is kept"
            );
        }
        // The cutting line still ends at the very point that moved.
        assert!(
            draft
                .lines()
                .iter()
                .any(|line| line.arc.is_none() && (line.start == id || line.end == id)),
            "the chord still ends at the crossing"
        );
    }

    #[test]
    fn moving_a_crossing_of_two_cut_circles_refits_every_arc() {
        let mut draft = SectionDraft::new("C".to_owned());
        draft.push_circle(DVec2::new(0.05, 0.05), 0.03);
        draft.push_circle(DVec2::new(0.08, 0.05), 0.03);
        draft.resolve_intersections();
        assert_eq!(draft.lines().len(), 4, "two cut circles are four arcs");
        assert!(draft.lines().iter().all(|line| line.arc.is_some()));
        let middles: Vec<DVec2> = draft
            .lines()
            .iter()
            .map(|line| draft.line_middle(*line))
            .collect();

        // A crossing belongs to the arcs of both circles: every arc with an end there refits
        // through its own midpoint - nothing straightens and nothing is refused.
        let crossing = draft.points()[0];
        let by = DVec2::new(0.004, 0.006);
        assert!(draft.move_points(&[0], by));
        assert_eq!(draft.points()[0], crossing + by);
        assert!(arcs_hold_their_ends(&draft));
        for (index, middle) in middles.iter().enumerate() {
            let line = draft.lines()[index];
            let arc = line.arc.expect("every arc stays an arc");
            let (from, to) = draft.line_points(line);
            assert!(
                (middle.distance(arc.center) - arc.radius).abs() <= ON_LINE_TOLERANCE,
                "arc {index} is refitted through its old midpoint"
            );
            assert!(point_on_open_arc(arc, from, to, *middle));
        }
    }

    #[test]
    fn a_refit_whose_three_points_are_in_line_straightens_the_arc() {
        let mut draft = SectionDraft::new("A".to_owned());
        let arc = DraftArc {
            center: DVec2::ZERO,
            radius: 0.05,
            ccw: true,
        };
        let start = DVec2::new(0.05, 0.0);
        let end = DVec2::new(-0.05, 0.0);
        draft.push_edge(start, end, Some(arc));
        let id = draft.point_id(start).expect("the start is a point");
        // The old arc's midpoint is (0, 50 mm): moving the start 100 mm up puts the start, the end
        // and the midpoint on one line, where no circle passes through them.
        let by = DVec2::new(0.0, 0.10);
        assert!(draft.move_points(&[id], by));
        assert_eq!(draft.points()[id], start + by);
        assert!(
            draft.lines()[0].arc.is_none(),
            "three points in line leave no circle: the edge is its chord"
        );
    }

    #[test]
    fn moving_one_end_of_a_fillet_keeps_it_an_arc_and_its_line_follows() {
        let mut draft = filleted();
        let edge = draft.lines()[3];
        let arc = edge.arc.expect("the fillet is an arc edge");
        let (from, to) = draft.line_points(edge);
        let middle = arc_point(arc, from, to, 0.5);
        let id = draft.point_id(from).expect("its start is a point");
        let by = DVec2::new(-0.005, 0.005);
        assert!(draft.move_points(&[id], by));
        let edge = draft.lines()[3];
        let refitted = edge.arc.expect("the fillet stays an arc");
        assert_eq!(draft.points()[edge.start], from + by);
        assert_eq!(draft.points()[edge.end], to);
        assert!((middle.distance(refitted.center) - refitted.radius).abs() <= ON_LINE_TOLERANCE);
        assert!(point_on_open_arc(
            refitted,
            draft.points()[edge.start],
            draft.points()[edge.end],
            middle
        ));
        // The straight line that ended at the moved point followed it.
        let line = draft
            .lines()
            .iter()
            .find(|line| line.arc.is_none() && line.end == edge.start)
            .expect("a straight line ends at the arc's start");
        assert_eq!(draft.points()[line.end], from + by);
        assert!(arcs_hold_their_ends(&draft));
    }

    #[test]
    fn the_move_plan_is_exactly_what_the_move_applies() {
        let mut draft = SectionDraft::new("O".to_owned());
        draft.push_circle(DVec2::new(0.05, 0.05), 0.03);
        draft.push_line(DVec2::new(0.0, 0.05), DVec2::new(0.10, 0.05));
        draft.resolve_intersections();
        let id = draft
            .point_id(DVec2::new(0.02, 0.05))
            .expect("a crossing is a point");
        let by = DVec2::new(-0.01, 0.02);
        let plan = draft.move_plan(&[id], by);
        assert_eq!(plan.points, [(id, draft.points()[id] + by)]);
        let planned: Vec<Option<DraftArc>> = draft
            .lines()
            .iter()
            .enumerate()
            .map(|(index, line)| plan.arc_of(index, line.arc))
            .collect();
        assert!(draft.move_points(&[id], by));
        assert_eq!(draft.points()[id], plan.points[0].1);
        let applied: Vec<Option<DraftArc>> = draft.lines().iter().map(|line| line.arc).collect();
        assert_eq!(
            applied, planned,
            "the ghost draws exactly the geometry the move lands"
        );
    }

    #[test]
    fn a_whole_draft_translates_rigidly_with_its_density_edits() {
        let mut draft = corner();
        draft
            .round_corner(0, 1, 0.02, CornerKind::Fillet)
            .expect("the fillet fits");
        draft.tessellation_mut().set_size(0.004);
        draft
            .tessellation_mut()
            .refine_node(DVec2::new(0.01, 0.01), None);
        draft
            .tessellation_mut()
            .add_node(DVec2::new(0.03, 0.03), None);
        let before: Vec<DVec2> = draft.points().to_vec();
        let arc = draft.lines()[3].arc.expect("an arc edge");

        let by = DVec2::new(-0.012, 0.034);
        assert!(draft.translate(by));

        // Every point travelled by the very same offset - a translation, not a turn ...
        for (old, new) in before.iter().zip(draft.points()) {
            assert!(
                ((*new - *old) - by).abs().max_element() < 1e-12,
                "{old:?} -> {new:?} is not a move by {by:?}"
            );
        }
        // ... the arc edge is still an arc, on its translated centre, with its radius and turn ...
        let moved = draft.lines()[3].arc.expect("still an arc");
        assert!((moved.center - (arc.center + by)).abs().max_element() < 1e-12);
        assert_eq!(moved.radius, arc.radius);
        assert_eq!(moved.ccw, arc.ccw);
        // ... and the tessellation's density edits travelled with the material they refine.
        let settings = draft.tessellation();
        assert!(
            (settings.sites[0].at - (DVec2::new(0.01, 0.01) + by))
                .abs()
                .max_element()
                < 1e-12
        );
        assert!(
            (settings.sites[1].at - (DVec2::new(0.03, 0.03) + by))
                .abs()
                .max_element()
                < 1e-12
        );
        for (fixed, anchor) in settings
            .fixed
            .iter()
            .zip([DVec2::new(0.01, 0.01), DVec2::new(0.03, 0.03)])
        {
            assert!((*fixed - (anchor + by)).abs().max_element() < 1e-12);
        }
        assert_eq!(settings.fixed.len(), 2);
        assert_eq!(settings.size, 0.004);

        // An empty draft has nothing to move.
        assert!(!SectionDraft::new("Empty".to_owned()).translate(by));
    }

    #[test]
    fn the_local_density_follows_the_object_it_was_placed_on() {
        // The right-angle triangle of `corner`: line 0 runs from (0, 100) to (0, 0), point 1 is
        // the origin it ends at.
        let mut draft = corner();
        let line = draft.line_edge(draft.lines()[0]);
        let point = draft.points()[1];
        draft.tessellation_mut().densify(
            &[(point, Some(DensityTarget::Point(1)))],
            &[(line, Some(DensityTarget::Line(0)))],
            2.0,
            DENSITY_DISTANCE,
        );
        let local = draft.tessellation().size / 2.0;

        // Moving the point the line ends at moves the line, and the density follows both: the
        // site sits on the point and the curve runs along the line as it is now.
        assert!(draft.move_points(&[1], DVec2::new(0.03, 0.02)));
        draft.reattach_density();
        let settings = draft.tessellation();
        assert!(settings.sites[0].at.distance(draft.points()[1]) < 1e-12);
        assert!(
            (settings.size_at(draft.points()[1]) - local).abs() < 1e-12,
            "the site still densifies its point"
        );
        let moved = draft.line_edge(draft.lines()[0]);
        assert!(settings.curves[0].points[0].distance(moved.from) < 1e-12);
        assert!(settings.curves[0].points[1].distance(moved.to) < 1e-12);
        assert!(
            (settings.size_at(draft.line_middle(draft.lines()[0])) - local).abs() < 1e-12,
            "the curve still densifies its line"
        );

        // Deleting the line drops its curve with it; the site stays on its point.
        assert!(draft.remove(&BTreeSet::new(), &BTreeSet::from([0]), &BTreeSet::new()));
        draft.reattach_density();
        let settings = draft.tessellation();
        assert!(settings.curves.is_empty(), "the curve went with its line");
        assert_eq!(settings.sites.len(), 1);
        assert!(
            settings.sites[0].at.distance(draft.points()[1]) < 1e-12,
            "the point kept its index and its site"
        );
    }

    #[test]
    fn a_split_line_and_a_cut_circle_keep_their_density_on_the_same_stretch() {
        // A 100 mm square: line 0 is its bottom edge.
        let mut draft = SectionDraft::new("S".to_owned());
        let corners = [
            DVec2::new(0.0, 0.0),
            DVec2::new(0.1, 0.0),
            DVec2::new(0.1, 0.1),
            DVec2::new(0.0, 0.1),
        ];
        for index in 0..4 {
            draft.push_line(corners[index], corners[(index + 1) % 4]);
        }
        let bottom = draft.line_edge(draft.lines()[0]);
        draft.tessellation_mut().densify(
            &[],
            &[(bottom, Some(DensityTarget::Line(0)))],
            2.0,
            DENSITY_DISTANCE,
        );
        // A point placed on the bottom edge cuts it in two: the density follows both halves,
        // re-sampled along each.
        draft.push_point(DVec2::new(0.05, 0.0));
        assert!(!draft.resolve_intersections().is_empty());
        assert_eq!(draft.lines().len(), 5);
        let targets: Vec<_> = draft
            .tessellation()
            .curves
            .iter()
            .map(|curve| curve.target)
            .collect();
        assert_eq!(
            targets,
            [Some(DensityTarget::Line(0)), Some(DensityTarget::Line(1))]
        );
        draft.reattach_density();
        for (curve, index) in draft.tessellation().curves.iter().zip([0, 1]) {
            let edge = draft.line_edge(draft.lines()[index]);
            assert!(curve.points[0].distance(edge.from) < 1e-12);
            assert!(curve.points[1].distance(edge.to) < 1e-12);
        }

        // A circle with its density cut into arcs by two points on its circumference: the
        // density follows the arcs the circle became.
        let mut ring = SectionDraft::new("R".to_owned());
        ring.push_circle(DVec2::new(0.05, 0.05), 0.04);
        let circle = ring.circles()[0];
        let center = ring.circle_center(circle);
        ring.tessellation_mut().densify(
            &[],
            &[
                (
                    circle_half_edge(center, circle.radius, 0),
                    Some(DensityTarget::Circle { id: 0, half: 0 }),
                ),
                (
                    circle_half_edge(center, circle.radius, 1),
                    Some(DensityTarget::Circle { id: 0, half: 1 }),
                ),
            ],
            3.0,
            DENSITY_DISTANCE,
        );
        ring.push_point(DVec2::new(0.09, 0.05));
        ring.push_point(DVec2::new(0.01, 0.05));
        assert!(!ring.resolve_intersections().is_empty());
        assert!(ring.circles().is_empty(), "the circle was cut into arcs");
        assert_eq!(ring.lines().len(), 2, "two arc edges");
        ring.reattach_density();
        let curves = &ring.tessellation().curves;
        assert_eq!(curves.len(), 2);
        for curve in curves {
            assert!(matches!(curve.target, Some(DensityTarget::Line(_))));
            assert!(curve.points.len() > 2, "the arc is sampled");
        }
        let middle = ring.line_middle(ring.lines()[0]);
        assert!(
            (ring.tessellation().size_at(middle) - ring.tessellation().size / 3.0).abs() < 1e-9,
            "the arc carries the circle's density"
        );
    }

    #[test]
    fn snapping_reads_the_arc_edge_on_its_curve() {
        let mut draft = corner();
        draft
            .round_corner(0, 1, 0.02, CornerKind::Fillet)
            .expect("the fillet fits");
        // The middle of the quarter arc around (20, 20) mm lies at (20 - 14.142, 20 - 14.142) mm -
        // not at the chord's midpoint (10, 10) mm.
        let mid = DVec2::new(0.02, 0.02) - DVec2::new(0.02, 0.02) * std::f64::consts::FRAC_1_SQRT_2;
        let middle = draft
            .nearest_middle(mid, 0.001)
            .expect("the arc's middle is captured");
        assert!((middle - mid).abs().max_element() < 1e-12, "{middle:?}");
        // `snap beam` captures the arc itself, with the arc length from the edge's start.
        let snap = draft
            .nearest_curve(mid, 0.001)
            .expect("the arc is within reach");
        let CurveSnap::Arc {
            point,
            along,
            radius,
            ..
        } = snap
        else {
            panic!("an arc edge was captured: {snap:?}");
        };
        assert!((point - mid).abs().max_element() < 1e-12);
        assert!((radius - 0.02).abs() < 1e-12);
        assert!(
            (along - 0.02 * std::f64::consts::FRAC_PI_4).abs() < 1e-9,
            "a quarter arc from the upright end is {along} long"
        );
        // The typed `From start` distance slides along the arc and stops at its far end.
        let at = snap.point_at(along).expect("half way is on the arc");
        assert!((at - mid).abs().max_element() < 1e-12);
        assert!(
            snap.point_at(0.02 * std::f64::consts::FRAC_PI_2).is_some(),
            "the far end is on the arc"
        );
        assert!(
            snap.point_at(0.02 * std::f64::consts::PI).is_none(),
            "past the far end there is no arc"
        );
        // The edge is also measured on its curve: the chord's midpoint is off it.
        let (closest, distance) = draft.edge_closest(draft.lines()[3], DVec2::new(0.01, 0.01));
        assert!((closest - mid).abs().max_element() < 1e-12);
        assert!((distance - mid.distance(DVec2::new(0.01, 0.01))).abs() < 1e-12);
    }

    #[test]
    fn a_fillet_is_sampled_finely_enough_to_read_as_a_curve() {
        let mut draft = corner();
        draft
            .round_corner(0, 1, 0.02, CornerKind::Fillet)
            .expect("the fillet fits");
        let line = draft.lines()[3];
        let arc = line.arc.expect("an arc edge");
        let (start, end) = draft.line_points(line);

        // A 20 mm fillet at 4 points per millimetre is an 80-point radius: its quarter turn takes
        // at least a dozen chords, where the old sixteenth-of-a-turn sampling drew four.
        let steps = arc_steps(arc, start, end, 80.0);
        assert!(
            steps >= 12,
            "a quarter arc at 80 points takes {steps} chords"
        );
        // Zooming in samples finer, zooming far out falls back to the floor, and nothing asks for
        // more than the cap.
        assert!(arc_steps(arc, start, end, 800.0) > steps);
        assert_eq!(arc_steps(arc, start, end, 0.5), 8);
        assert_eq!(arc_steps(arc, start, end, 1e12), 256);

        // Every chord stands no more than the sagitta off its circle, and the ends of the polyline
        // are the edge's own points.
        let points = arc_points(arc, start, end, steps);
        assert_eq!(points.len(), steps + 1);
        assert_eq!(points[0], start);
        assert_eq!(points[steps], end);
        for window in points.windows(2) {
            let middle = (window[0] + window[1]) * 0.5;
            let sagitta = (arc.radius - middle.distance(arc.center)) * 1e3 * 4.0;
            assert!(
                sagitta <= 0.2 + 1e-9,
                "a chord stands {sagitta} points off its circle"
            );
        }
    }

    /// The right-angle corner of [`corner`], rounded off with a 20 mm fillet arc.
    fn filleted() -> SectionDraft {
        let mut draft = corner();
        draft
            .round_corner(0, 1, 0.02, CornerKind::Fillet)
            .expect("a 20 mm fillet fits 100 mm lines");
        draft
    }

    #[test]
    fn a_point_placed_on_a_line_splits_it_in_two() {
        let mut draft = SectionDraft::new("P".to_owned());
        square(&mut draft, 0.0, 0.1);
        assert!(
            draft.resolve_intersections().is_empty(),
            "a plain square has no intersection"
        );
        let id = draft.push_point(DVec2::new(0.05, 0.0));
        assert_eq!(
            draft.resolve_intersections(),
            [Split {
                at: DVec2::new(0.05, 0.0),
                kind: SplitKind::Point
            }]
        );
        // The bottom edge became two lines that share the new point; it is a corner now.
        assert_eq!(draft.lines().len(), 5);
        assert_eq!(draft.points().len(), 5);
        assert_eq!(draft.degree(id), 2);
        assert_eq!(
            draft.lines(),
            [
                DraftLine::new(0, id),
                DraftLine::new(id, 1),
                DraftLine::new(1, 2),
                DraftLine::new(2, 3),
                DraftLine::new(3, 0),
            ]
        );
        let closed = draft.closed_loops();
        assert!(!closed.open, "the split contour is still closed");
        assert_eq!(closed.loops.len(), 1);
        assert!((closed.loops[0].signed_area().abs() - 0.01).abs() < 1e-12);
        // Resolving again changes nothing: the point is an end of both halves.
        assert!(draft.resolve_intersections().is_empty());
    }

    #[test]
    fn a_point_off_a_line_or_at_its_end_splits_nothing() {
        // Ten micrometres beside the line is not on it.
        let mut beside = SectionDraft::new("B".to_owned());
        beside.push_line(DVec2::ZERO, DVec2::new(0.1, 0.0));
        beside.push_point(DVec2::new(0.05, 1e-5));
        assert!(beside.resolve_intersections().is_empty());
        assert_eq!(beside.lines().len(), 1);

        // Half a micrometre beside it is within the tolerance, so the line is cut there.
        let mut near = SectionDraft::new("N".to_owned());
        near.push_line(DVec2::ZERO, DVec2::new(0.1, 0.0));
        near.push_point(DVec2::new(0.05, 5e-7));
        assert_eq!(near.resolve_intersections().len(), 1);
        assert_eq!(near.lines().len(), 2);

        // Half a micrometre from the start, and a point past the far end: neither is inside.
        let mut draft = SectionDraft::new("E".to_owned());
        draft.push_line(DVec2::ZERO, DVec2::new(0.1, 0.0));
        draft.push_point(DVec2::new(5e-7, 0.0));
        draft.push_point(DVec2::new(0.15, 0.0));
        assert!(draft.resolve_intersections().is_empty());
        assert_eq!(draft.lines().len(), 1);
        assert_eq!(draft.points().len(), 4);
    }

    #[test]
    fn a_line_drawn_through_a_point_of_the_draft_is_cut_at_it() {
        let mut draft = SectionDraft::new("L".to_owned());
        let id = draft.push_point(DVec2::new(0.05, 0.0));
        draft.push_line(DVec2::ZERO, DVec2::new(0.1, 0.0));
        assert_eq!(
            draft.resolve_intersections(),
            [Split {
                at: DVec2::new(0.05, 0.0),
                kind: SplitKind::Point
            }]
        );
        assert_eq!(
            draft.lines(),
            [DraftLine::new(1, id), DraftLine::new(id, 2)]
        );
        assert_eq!(draft.degree(id), 2, "the point is a corner of the chain");
    }

    #[test]
    fn a_line_ending_on_another_line_cuts_that_line() {
        let mut draft = SectionDraft::new("T".to_owned());
        draft.push_line(DVec2::ZERO, DVec2::new(0.1, 0.0));
        draft.push_line(DVec2::new(0.05, 0.0), DVec2::new(0.05, 0.05));
        assert_eq!(
            draft.resolve_intersections(),
            [Split {
                at: DVec2::new(0.05, 0.0),
                kind: SplitKind::Point
            }]
        );
        let joint = draft
            .point_id(DVec2::new(0.05, 0.0))
            .expect("the joint is a point");
        assert_eq!(
            draft.lines(),
            [
                DraftLine::new(0, joint),
                DraftLine::new(joint, 1),
                DraftLine::new(joint, 3),
            ]
        );
        assert_eq!(draft.degree(joint), 3, "the upright line meets both halves");
    }

    #[test]
    fn two_crossing_lines_get_a_point_where_they_meet() {
        let mut draft = SectionDraft::new("X".to_owned());
        draft.push_line(DVec2::ZERO, DVec2::new(0.1, 0.0));
        draft.push_line(DVec2::new(0.05, -0.05), DVec2::new(0.05, 0.05));
        assert_eq!(
            draft.resolve_intersections(),
            [Split {
                at: DVec2::new(0.05, 0.0),
                kind: SplitKind::Crossing
            }]
        );
        // Four halves meeting at the new point: a junction of degree four.
        assert_eq!(draft.lines().len(), 4);
        assert_eq!(draft.points().len(), 5);
        let crossing = draft
            .point_id(DVec2::new(0.05, 0.0))
            .expect("the crossing is a point");
        assert_eq!(draft.degree(crossing), 4);
        assert_eq!(
            draft.lines(),
            [
                DraftLine::new(0, crossing),
                DraftLine::new(crossing, 1),
                DraftLine::new(2, crossing),
                DraftLine::new(crossing, 3),
            ]
        );
        // A crossing is a junction: the draft can no longer finish it as one contour.
        assert_eq!(draft.loops(), Err(DraftError::Junction));
        assert!(draft.closed_loops().open);
        // And nothing is left to resolve.
        assert!(draft.resolve_intersections().is_empty());
    }

    #[test]
    fn a_line_crossing_two_lines_is_split_at_both_crossings() {
        let mut draft = SectionDraft::new("C".to_owned());
        draft.push_line(DVec2::ZERO, DVec2::new(0.1, 0.0));
        draft.push_line(DVec2::new(0.0, 0.1), DVec2::new(0.1, 0.1));
        draft.push_line(DVec2::new(0.05, -0.05), DVec2::new(0.05, 0.15));
        let splits = draft.resolve_intersections();
        assert_eq!(
            splits,
            [
                Split {
                    at: DVec2::new(0.05, 0.0),
                    kind: SplitKind::Crossing
                },
                Split {
                    at: DVec2::new(0.05, 0.1),
                    kind: SplitKind::Crossing
                },
            ]
        );
        // The upright line is now three pieces, the two horizontals two each.
        assert_eq!(draft.lines().len(), 7);
        assert_eq!(draft.points().len(), 8);
        for at in [DVec2::new(0.05, 0.0), DVec2::new(0.05, 0.1)] {
            let crossing = draft.point_id(at).expect("the crossing is a point");
            assert_eq!(draft.degree(crossing), 4);
        }
        assert!(draft.resolve_intersections().is_empty());
    }

    #[test]
    fn parallel_lines_share_no_crossing() {
        let mut draft = SectionDraft::new("P".to_owned());
        draft.push_line(DVec2::ZERO, DVec2::new(0.1, 0.0));
        draft.push_line(DVec2::new(0.0, 0.05), DVec2::new(0.1, 0.05));
        assert!(draft.resolve_intersections().is_empty());
        assert_eq!(draft.lines().len(), 2);
        assert_eq!(draft.points().len(), 4);
    }

    #[test]
    fn a_point_on_an_arc_splits_the_arc_in_two() {
        let mut draft = filleted();
        let arc_line = draft.lines()[3];
        let arc = arc_line.arc.expect("the fillet edge is an arc");
        let middle = draft.line_middle(arc_line);
        let id = draft.push_point(middle);
        assert_eq!(
            draft.resolve_intersections(),
            [Split {
                at: middle,
                kind: SplitKind::Point
            }]
        );
        // The arc became two arcs on its own circle, sharing the new point.
        assert_eq!(draft.lines().len(), 5);
        assert_eq!(draft.points().len(), 5);
        assert_eq!(draft.degree(id), 2);
        assert_eq!(
            draft.lines()[3],
            DraftLine {
                start: arc_line.start,
                end: id,
                arc: Some(arc),
                construction: false,
            }
        );
        assert_eq!(
            draft.lines()[4],
            DraftLine {
                start: id,
                end: arc_line.end,
                arc: Some(arc),
                construction: false,
            }
        );
        // The rounded contour is still one closed loop of the same area, and it finishes.
        let closed = draft.closed_loops();
        assert!(!closed.open, "the split contour is still closed");
        assert_eq!(closed.loops.len(), 1);
        let expected = 0.0046 + 0.0001 * std::f64::consts::PI;
        assert!((closed.loops[0].signed_area().abs() - expected).abs() < 1e-9);
        assert!(draft.finish().is_ok());
        // Resolving again changes nothing: the point is an end of both arcs.
        assert!(draft.resolve_intersections().is_empty());
    }

    #[test]
    fn a_line_ending_on_an_arc_cuts_the_arc() {
        let mut draft = filleted();
        let arc_line = draft.lines()[3];
        let middle = draft.line_middle(arc_line);
        draft.push_line(middle, DVec2::new(0.02, 0.01));
        assert_eq!(
            draft.resolve_intersections(),
            [Split {
                at: middle,
                kind: SplitKind::Point
            }]
        );
        let joint = draft.point_id(middle).expect("the joint is a point");
        assert_eq!(draft.lines().len(), 6);
        assert_eq!(draft.degree(joint), 3, "the new line meets both arc halves");
        assert_eq!(
            draft.lines()[3],
            DraftLine {
                start: arc_line.start,
                end: joint,
                arc: arc_line.arc,
                construction: false,
            }
        );
        assert_eq!(
            draft.lines()[4],
            DraftLine {
                start: joint,
                end: arc_line.end,
                arc: arc_line.arc,
                construction: false,
            }
        );
    }

    #[test]
    fn a_line_crossing_a_fillet_arc_splits_both() {
        let mut draft = filleted();
        let arc_line = draft.lines()[3];
        let middle = draft.line_middle(arc_line);
        // A horizontal line through the middle of the arc, inside the rounded corner.
        draft.push_line(DVec2::new(-0.01, middle.y), DVec2::new(0.01, middle.y));
        let splits = draft.resolve_intersections();
        assert_eq!(splits.len(), 1);
        assert_eq!(splits[0].kind, SplitKind::Crossing);
        assert!(
            splits[0].at.distance(middle) < 1e-9,
            "the crossing is the arc's middle, got {:?}",
            splits[0].at
        );
        // Both edges are cut in two at the new point: four halves meet there.
        let crossing = draft.point_id(middle).expect("the crossing is a point");
        assert_eq!(draft.degree(crossing), 4);
        assert_eq!(draft.lines().len(), 7);
        assert_eq!(draft.points().len(), 7);
        assert_eq!(
            draft.lines()[3],
            DraftLine {
                start: arc_line.start,
                end: crossing,
                arc: arc_line.arc,
                construction: false,
            }
        );
        assert_eq!(
            draft.lines()[4],
            DraftLine {
                start: crossing,
                end: arc_line.end,
                arc: arc_line.arc,
                construction: false,
            }
        );
        // The crossing is a junction: the draft can no longer finish it as one contour.
        assert_eq!(draft.loops(), Err(DraftError::Junction));
        assert!(draft.resolve_intersections().is_empty());
    }

    /// Two arcs that cross: the upper half of the circle at the origin and the lower half of the
    /// circle 100 mm above it, both of radius 100 mm - they meet at two points.
    fn crossing_arcs() -> SectionDraft {
        let mut draft = SectionDraft::new("A".to_owned());
        let upper = DraftArc {
            center: DVec2::ZERO,
            radius: 0.1,
            ccw: true,
        };
        let lower = DraftArc {
            center: DVec2::new(0.0, 0.1),
            radius: 0.1,
            ccw: true,
        };
        draft.push_edge(DVec2::new(0.1, 0.0), DVec2::new(-0.1, 0.0), Some(upper));
        draft.push_edge(DVec2::new(-0.1, 0.1), DVec2::new(0.1, 0.1), Some(lower));
        draft
    }

    #[test]
    fn two_crossing_arcs_split_both() {
        let mut draft = crossing_arcs();
        let splits = draft.resolve_intersections();
        assert_eq!(splits.len(), 2, "both crossings are cut: {splits:?}");
        assert!(splits.iter().all(|split| split.kind == SplitKind::Crossing));
        // Each arc is in three pieces: the two crossings cut both, one after the other.
        assert_eq!(draft.lines().len(), 6);
        assert_eq!(draft.points().len(), 6);
        assert!(draft.lines().iter().all(|line| line.arc.is_some()));
        for at in [
            DVec2::new(-0.08660254037844387, 0.05),
            DVec2::new(0.08660254037844387, 0.05),
        ] {
            let crossing = draft.point_id(at).expect("the crossing is a point");
            assert_eq!(draft.degree(crossing), 4);
        }
        // Four arcs meet at each crossing: a junction the finish refuses.
        assert_eq!(draft.loops(), Err(DraftError::Junction));
        assert!(draft.resolve_intersections().is_empty());
    }

    #[test]
    fn a_line_crossing_a_circle_cuts_the_circle_into_arcs() {
        let mut draft = SectionDraft::new("O".to_owned());
        draft.push_circle(DVec2::new(0.05, 0.05), 0.02);
        draft.push_line(DVec2::new(0.0, 0.05), DVec2::new(0.1, 0.05));
        let splits = draft.resolve_intersections();
        assert_eq!(splits.len(), 3, "two crossings and the cut: {splits:?}");
        assert_eq!(splits[0].kind, SplitKind::Circle);
        assert!(splits[0].at.distance(DVec2::new(0.03, 0.05)) < 1e-12);
        assert_eq!(splits[1].kind, SplitKind::Circle);
        assert!(splits[1].at.distance(DVec2::new(0.07, 0.05)) < 1e-12);
        assert_eq!(splits[2].kind, SplitKind::CircleCut(2));
        assert!(splits[2].at.distance(DVec2::new(0.07, 0.05)) < 1e-12);
        // The line is in three pieces and the circle is cut into two arcs between the two
        // crossings, on its own centre and radius; its centre point went with it.
        assert_eq!(draft.lines().len(), 5);
        assert!(draft.circles().is_empty());
        assert_eq!(draft.point_id(DVec2::new(0.05, 0.05)), None);
        assert_eq!(draft.points().len(), 4);
        let arcs: Vec<_> = draft
            .lines()
            .iter()
            .filter(|line| line.arc.is_some())
            .copied()
            .collect();
        assert_eq!(arcs.len(), 2, "the cut circle is two arcs");
        for line in arcs {
            let arc = line.arc.expect("an arc edge");
            assert_eq!(arc.center, DVec2::new(0.05, 0.05));
            assert!((arc.radius - 0.02).abs() < 1e-12);
            assert!(arc.ccw);
        }
        // The arcs and the two line pieces meet at the crossings: a junction the finish refuses,
        // and each arc is an edge of its own a click or a box can pick.
        for at in [DVec2::new(0.03, 0.05), DVec2::new(0.07, 0.05)] {
            let cut = draft.point_id(at).expect("the cut is a point");
            assert_eq!(draft.degree(cut), 4);
        }
        assert_eq!(draft.loops(), Err(DraftError::Junction));
        assert!(draft.resolve_intersections().is_empty());
    }

    #[test]
    fn an_arc_crossing_a_circle_cuts_the_circle_into_arcs() {
        let mut draft = SectionDraft::new("O".to_owned());
        let arc = DraftArc {
            center: DVec2::ZERO,
            radius: 0.1,
            ccw: true,
        };
        let circle = DraftArc {
            center: DVec2::new(0.06, 0.06),
            radius: 0.05,
            ccw: true,
        };
        draft.push_edge(DVec2::new(0.1, 0.0), DVec2::new(0.0, 0.1), Some(arc));
        draft.push_circle(DVec2::new(0.06, 0.06), 0.05);
        let splits = draft.resolve_intersections();
        assert_eq!(splits.len(), 3, "two crossings and the cut: {splits:?}");
        assert!(
            splits[..2]
                .iter()
                .all(|split| split.kind == SplitKind::Circle)
        );
        assert_eq!(splits[2].kind, SplitKind::CircleCut(2));
        for split in &splits[..2] {
            assert!(
                (split.at.distance(DVec2::new(0.06, 0.06)) - 0.05).abs() < 1e-12,
                "a crossing lies on the circle: {:?}",
                split.at
            );
            assert!(
                (split.at.length() - 0.1).abs() < 1e-12,
                "and on the arc's circle"
            );
        }
        // The arc is in three pieces on its own circle, and the circle is cut into two arcs of
        // its own between the crossings.
        assert_eq!(draft.lines().len(), 5);
        assert!(draft.circles().is_empty());
        let pieces = draft.lines().iter().filter(|line| line.arc == Some(arc));
        assert_eq!(pieces.count(), 3, "the drawn arc's three pieces");
        let cut = draft.lines().iter().filter(|line| line.arc == Some(circle));
        assert_eq!(cut.count(), 2, "the circle's two arcs");
        assert!(draft.resolve_intersections().is_empty());
    }

    #[test]
    fn a_tangent_line_or_circle_crosses_nothing() {
        // A line tangent to a circle: one touch, no crossing.
        let mut draft = SectionDraft::new("T".to_owned());
        draft.push_circle(DVec2::new(0.05, 0.05), 0.02);
        draft.push_line(DVec2::new(0.0, 0.07), DVec2::new(0.1, 0.07));
        assert!(draft.resolve_intersections().is_empty());
        assert_eq!(draft.lines().len(), 1);
        assert_eq!(draft.points().len(), 3);

        // Two circles that touch, and one apart from both: nothing is cut.
        let mut circles = SectionDraft::new("C".to_owned());
        circles.push_circle(DVec2::new(0.0, 0.0), 0.05);
        circles.push_circle(DVec2::new(0.1, 0.0), 0.05);
        circles.push_circle(DVec2::new(0.3, 0.0), 0.05);
        assert!(circles.resolve_intersections().is_empty());
        assert_eq!(circles.circles().len(), 3);
        assert_eq!(circles.points().len(), 3);
        assert!(circles.lines().is_empty());
    }

    #[test]
    fn a_circle_centred_on_a_line_splits_the_line_at_its_circumference() {
        let mut draft = SectionDraft::new("O".to_owned());
        draft.push_line(DVec2::ZERO, DVec2::new(0.0, 0.1));
        draft.push_circle(DVec2::new(0.0, 0.05), 0.02);
        // The centre is not a contour vertex and cuts nothing, but the circumference the line
        // crosses twice does: the line is in three pieces and the circle is cut into two arcs.
        let splits = draft.resolve_intersections();
        assert_eq!(splits.len(), 3, "two crossings and the cut: {splits:?}");
        assert_eq!(splits[0].kind, SplitKind::Circle);
        assert!(splits[0].at.distance(DVec2::new(0.0, 0.03)) < 1e-12);
        assert_eq!(splits[1].kind, SplitKind::Circle);
        assert!(splits[1].at.distance(DVec2::new(0.0, 0.07)) < 1e-12);
        assert_eq!(splits[2].kind, SplitKind::CircleCut(2));
        assert_eq!(draft.lines().len(), 5);
        assert!(draft.circles().is_empty());
        assert_eq!(draft.degrees(), [1, 1, 4, 4]);
    }

    #[test]
    fn two_crossing_circles_are_cut_into_arcs() {
        let mut draft = SectionDraft::new("C".to_owned());
        draft.push_circle(DVec2::new(0.05, 0.05), 0.03);
        draft.push_circle(DVec2::new(0.08, 0.05), 0.03);
        let splits = draft.resolve_intersections();
        assert_eq!(splits.len(), 1);
        let SplitKind::Circles(other) = splits[0].kind else {
            panic!("a circle crossing, got {:?}", splits[0].kind);
        };
        let height = (0.03_f64.powi(2) - 0.015_f64.powi(2)).sqrt();
        let [low, high] = [
            DVec2::new(0.065, 0.05 - height),
            DVec2::new(0.065, 0.05 + height),
        ];
        assert!(
            splits[0].at.distance(low) < 1e-12 && other.distance(high) < 1e-12,
            "the crossings are ({}, {}) and ({}, {})",
            splits[0].at.x,
            splits[0].at.y,
            other.x,
            other.y
        );
        // Both circles are gone, each cut into two arcs between the crossings; their centre
        // points went with them.
        assert!(draft.circles().is_empty());
        assert_eq!(draft.lines().len(), 4);
        assert_eq!(draft.points().len(), 2);
        for centre in [DVec2::new(0.05, 0.05), DVec2::new(0.08, 0.05)] {
            let around: Vec<_> = draft
                .lines()
                .iter()
                .filter(|line| line.arc.is_some_and(|arc| arc.center == centre))
                .copied()
                .collect();
            assert_eq!(around.len(), 2, "two arcs on the circle at {centre:?}");
            let mut swept = 0.0;
            for line in around {
                let arc = line.arc.expect("an arc edge");
                assert!((arc.radius - 0.03).abs() < 1e-12);
                assert!(arc.ccw, "both arcs run counter-clockwise");
                let (start, end) = draft.line_points(line);
                swept += arc_turn(arc, start, end).abs();
            }
            assert!(
                (swept - std::f64::consts::TAU).abs() < 1e-12,
                "the two arcs are the whole circle"
            );
        }
        for point in 0..draft.points().len() {
            assert_eq!(draft.degree(point), 4);
        }
        assert_eq!(draft.loops(), Err(DraftError::Junction));
        assert!(draft.resolve_intersections().is_empty());
    }

    #[test]
    fn a_point_on_a_cut_circle_becomes_a_vertex_of_its_arcs() {
        let mut draft = SectionDraft::new("C".to_owned());
        draft.push_circle(DVec2::new(0.05, 0.05), 0.03);
        draft.push_circle(DVec2::new(0.08, 0.05), 0.03);
        let top = DVec2::new(0.05, 0.08);
        draft.push_point(top);
        let splits = draft.resolve_intersections();
        // The circles are cut first, then the point that lay on the new arc cuts it.
        assert_eq!(
            splits.len(),
            2,
            "a circle cut and a point on an arc: {splits:?}"
        );
        assert!(matches!(splits[0].kind, SplitKind::Circles(_)));
        assert_eq!(
            splits[1],
            Split {
                at: top,
                kind: SplitKind::Point
            }
        );
        assert_eq!(draft.lines().len(), 5);
        assert!(draft.lines().iter().all(|line| line.arc.is_some()));
        let vertex = draft.point_id(top).expect("the point stays");
        assert_eq!(draft.degree(vertex), 2, "it is a corner of the arcs now");
    }

    #[test]
    fn two_arcs_between_two_points_are_a_closed_loop() {
        // Two complementary arcs of one circle: the whole circle in two edges.
        let mut draft = SectionDraft::new("L".to_owned());
        let arc = DraftArc {
            center: DVec2::new(0.05, 0.05),
            radius: 0.02,
            ccw: true,
        };
        let right = DVec2::new(0.07, 0.05);
        let left = DVec2::new(0.03, 0.05);
        draft.push_edge(right, left, Some(arc));
        draft.push_edge(left, right, Some(arc));
        let loops = draft.loops().expect("two arcs are a loop");
        assert_eq!(loops.len(), 1);
        let circle = std::f64::consts::PI * 0.02 * 0.02;
        assert!(
            (loops[0].signed_area().abs() - circle).abs() < 1e-12,
            "area {}",
            loops[0].signed_area()
        );
        let closed = draft.closed_loops();
        assert!(!closed.open);
        assert_eq!(closed.loops.len(), 1);
        assert!(draft.finish().is_ok());

        // An arc and the chord between its ends: the semicircle above the diameter.
        let mut segment = SectionDraft::new("S".to_owned());
        segment.push_edge(left, right, Some(arc));
        segment.push_line(right, left);
        let loops = segment.loops().expect("an arc and a chord are a loop");
        assert!(
            (loops[0].signed_area().abs() - circle * 0.5).abs() < 1e-12,
            "area {}",
            loops[0].signed_area()
        );
        assert!(!segment.closed_loops().open);
        assert!(segment.finish().is_ok());

        // Two straight lines between the same two points still enclose nothing.
        let mut back_and_forth = SectionDraft::new("B".to_owned());
        back_and_forth.push_line(right, left);
        back_and_forth.push_line(left, right);
        assert_eq!(back_and_forth.loops(), Err(DraftError::TooFewEdges));
        assert!(back_and_forth.closed_loops().open);
    }

    #[test]
    fn a_circle_keeps_its_centre_when_its_radius_is_set() {
        let mut draft = SectionDraft::new("O".to_owned());
        draft.push_circle(DVec2::new(0.05, 0.05), 0.02);
        assert_eq!(draft.set_circle_radius(0, 0.03), Ok(true));
        let circle = draft.circles()[0];
        assert_eq!(circle.radius, 0.03);
        assert_eq!(draft.circle_center(circle), DVec2::new(0.05, 0.05));
        // The radius it already holds and a radius that is no length change nothing; a circle
        // the draft does not hold is missing.
        assert_eq!(draft.set_circle_radius(0, 0.03), Ok(false));
        assert_eq!(
            draft.set_circle_radius(0, 0.0),
            Err(RadiusError::NotPositive)
        );
        assert_eq!(
            draft.set_circle_radius(0, -0.01),
            Err(RadiusError::NotPositive)
        );
        assert_eq!(draft.set_circle_radius(1, 0.03), Err(RadiusError::Missing));
        assert_eq!(draft.circles()[0].radius, 0.03);
    }

    #[test]
    fn a_fillet_radius_refillets_the_corner_between_its_two_lines() {
        let mut draft = filleted();
        // The fillet is the arc edge, and the corner it rounds off is the origin its two lines
        // meet at.
        let before = draft.closed_loops().loops[0].signed_area().abs();
        let corner = draft.fillet_corner(3).expect("the fillet is an arc edge");
        assert!(corner.abs().max_element() < 1e-12, "corner {corner:?}");
        assert_eq!(draft.fillet_corner(0), None, "a straight line is no fillet");
        // A 10 mm fillet: the ends move to the new tangent points on the two axes, and the arc
        // takes the new centre and radius.
        assert_eq!(draft.set_arc_radius(3, 0.01), Ok(true));
        let edge = draft.lines()[3];
        let arc = edge.arc.expect("still an arc");
        assert!((arc.radius - 0.01).abs() < 1e-12);
        assert!((arc.center - DVec2::new(0.01, 0.01)).abs().max_element() < 1e-12);
        assert!(arc.ccw);
        assert!(
            (draft.points()[edge.start] - DVec2::new(0.0, 0.01))
                .abs()
                .max_element()
                < 1e-12
        );
        assert!(
            (draft.points()[edge.end] - DVec2::new(0.01, 0.0))
                .abs()
                .max_element()
                < 1e-12
        );
        // The lines stay on the axes, and the rounded contour is still one closed loop whose
        // area is the right triangle, less the corner cut, plus the smaller quarter disc.
        let closed = draft.closed_loops();
        assert!(!closed.open);
        assert_eq!(closed.loops.len(), 1);
        let expected = 0.005 - 0.0001 + 0.000025 * std::f64::consts::PI;
        assert!(
            (closed.loops[0].signed_area().abs() - expected).abs() < 1e-12,
            "area {}",
            closed.loops[0].signed_area()
        );
        assert!(closed.loops[0].signed_area().abs() > before);
        assert!(draft.finish().is_ok());
        // The same radius again is no change; a radius too large for the two 100 mm lines, a
        // radius that is no length and a straight line are refused, and the fillet is left alone.
        assert_eq!(draft.set_arc_radius(3, 0.01), Ok(false));
        assert_eq!(draft.set_arc_radius(3, 0.2), Err(RadiusError::TooLarge));
        assert_eq!(draft.set_arc_radius(3, 0.0), Err(RadiusError::NotPositive));
        assert_eq!(draft.set_arc_radius(0, 0.01), Err(RadiusError::NotAnArc));
        assert_eq!(draft.set_arc_radius(9, 0.01), Err(RadiusError::Missing));
        assert_eq!(draft.lines()[3].arc.expect("untouched").radius, 0.01);
    }

    #[test]
    fn a_circle_segment_keeps_its_angles_when_its_radius_is_set() {
        // Two crossing circles cut into arcs on their own centres.
        let mut draft = SectionDraft::new("S".to_owned());
        let (first_center, second_center) = (DVec2::new(0.05, 0.0), DVec2::new(0.07, 0.0));
        draft.push_circle(first_center, 0.03);
        draft.push_circle(second_center, 0.03);
        draft.resolve_intersections();
        assert!(
            draft.circles().is_empty(),
            "the circles cut each other into arcs"
        );
        let arcs_on = |draft: &SectionDraft, center: DVec2| -> Vec<usize> {
            draft
                .lines()
                .iter()
                .enumerate()
                .filter(|(_, line)| {
                    line.arc
                        .is_some_and(|arc| arc.center.distance(center) <= 1e-9)
                })
                .map(|(index, _)| index)
                .collect()
        };
        let first = arcs_on(&draft, first_center);
        assert_eq!(first.len(), 2, "each circle is two arcs");
        // Delete one arc: the other is a **circle segment** with free ends - no fillet, its
        // radius measured from the circle's own centre.
        draft.remove(
            &BTreeSet::new(),
            &BTreeSet::from([first[1]]),
            &BTreeSet::new(),
        );
        let segment = first[0];
        let edge = draft.lines()[segment];
        let arc = edge.arc.expect("the segment is an arc");
        assert_eq!(arc.center, first_center);
        assert_eq!(draft.fillet_corner(segment), None);
        assert_eq!(draft.radius_origin(segment), Some(first_center));
        let angle = |point: DVec2| (point.y - arc.center.y).atan2(point.x - arc.center.x);
        let (from, to) = draft.line_points(edge);
        let (from_angle, to_angle) = (angle(from), angle(to));

        // The radius changes about the centre: both ends move along their rays from it, so the
        // arc keeps its start and end angles.
        assert_eq!(draft.set_arc_radius(segment, 0.045), Ok(true));
        let edge = draft.lines()[segment];
        let arc = edge.arc.expect("still an arc");
        assert!((arc.radius - 0.045).abs() < 1e-12);
        assert_eq!(arc.center, first_center);
        let (from, to) = draft.line_points(edge);
        assert!((angle(from) - from_angle).abs() < 1e-12);
        assert!((angle(to) - to_angle).abs() < 1e-12);
        assert!((from.distance(arc.center) - 0.045).abs() < 1e-12);
        assert!((to.distance(arc.center) - 0.045).abs() < 1e-12);
        // The same radius again is no change, and the plan of the edit is exactly the arc set.
        assert_eq!(draft.set_arc_radius(segment, 0.045), Ok(false));
        let plan = draft
            .radius_plan(segment, 0.045)
            .expect("the plan of the edit");
        assert!((plan.arc.radius - 0.045).abs() < 1e-12);
    }

    #[test]
    fn a_radius_edit_refits_an_arc_on_another_circle_through_its_midpoint() {
        // Two crossing circles cut into arcs: the arcs of the second circle share the crossing
        // points of the first.
        let mut draft = SectionDraft::new("S".to_owned());
        let (first_center, second_center) = (DVec2::new(0.05, 0.0), DVec2::new(0.07, 0.0));
        draft.push_circle(first_center, 0.03);
        draft.push_circle(second_center, 0.03);
        draft.resolve_intersections();
        let arcs_on = |draft: &SectionDraft, center: DVec2| -> Vec<usize> {
            draft
                .lines()
                .iter()
                .enumerate()
                .filter(|(_, line)| {
                    line.arc
                        .is_some_and(|arc| arc.center.distance(center) <= 1e-9)
                })
                .map(|(index, _)| index)
                .collect()
        };
        let first = arcs_on(&draft, first_center);
        let second = arcs_on(&draft, second_center);
        assert_eq!(second.len(), 2);
        let middles: Vec<DVec2> = second
            .iter()
            .map(|id| draft.line_middle(draft.lines()[*id]))
            .collect();

        // Scaling the first circle moves the crossing points: the second circle's arcs are
        // refitted through their own old midpoints - they stay arcs and keep their bulge.
        assert_eq!(draft.set_arc_radius(first[0], 0.045), Ok(true));
        assert!(arcs_hold_their_ends(&draft));
        for (id, middle) in second.iter().zip(&middles) {
            let line = draft.lines()[*id];
            let arc = line.arc.expect("the arc on the other circle stays an arc");
            let (from, to) = draft.line_points(line);
            assert!(
                (middle.distance(arc.center) - arc.radius).abs() <= ON_LINE_TOLERANCE,
                "the arc is refitted through its old midpoint"
            );
            assert!(point_on_open_arc(arc, from, to, *middle));
        }
    }

    /// Every arc edge of `draft` has both of its ends on its own circle.
    fn arcs_hold_their_ends(draft: &SectionDraft) -> bool {
        draft.lines().iter().all(|line| {
            let Some(arc) = line.arc else {
                return true;
            };
            let (from, to) = draft.line_points(*line);
            let near =
                |point: DVec2| (point.distance(arc.center) - arc.radius).abs() <= ON_LINE_TOLERANCE;
            near(from) && near(to)
        })
    }

    #[test]
    fn a_radius_edit_of_a_cut_circle_scales_the_whole_circle() {
        // A circle cut into two arcs by a line crossing it twice: the line's middle piece is the
        // chord between the two crossings, and both arcs end at those crossings.
        let mut draft = SectionDraft::new("O".to_owned());
        let center = DVec2::new(0.05, 0.05);
        draft.push_circle(center, 0.02);
        draft.push_line(DVec2::new(0.0, 0.05), DVec2::new(0.10, 0.05));
        draft.resolve_intersections();
        assert!(draft.circles().is_empty());
        assert_eq!(draft.lines().len(), 5, "three line pieces and two arcs");
        let arcs: Vec<usize> = draft
            .lines()
            .iter()
            .enumerate()
            .filter(|(_, line)| line.arc.is_some())
            .map(|(index, _)| index)
            .collect();
        assert_eq!(arcs.len(), 2);
        assert!(arcs_hold_their_ends(&draft));
        let angle = |point: DVec2| (point.y - center.y).atan2(point.x - center.x);
        let angles: Vec<[f64; 2]> = arcs
            .iter()
            .map(|id| {
                let (from, to) = draft.line_points(draft.lines()[*id]);
                [angle(from), angle(to)]
            })
            .collect();

        // One arc takes a bigger radius: the circle it runs on does, so **both** arcs take the
        // new radius about the same centre and both crossings - the chord's ends too - move
        // along their rays from it. Every arc keeps its start and end angles, and no arc is left
        // with an end off its circle.
        assert_eq!(draft.set_arc_radius(arcs[0], 0.03), Ok(true));
        for id in &arcs {
            let arc = draft.lines()[*id].arc.expect("an arc edge");
            assert_eq!(arc.center, center);
            assert!(
                (arc.radius - 0.03).abs() < 1e-12,
                "arc {id} has radius {}",
                arc.radius
            );
        }
        for (id, [from_angle, to_angle]) in arcs.iter().zip(&angles) {
            let (from, to) = draft.line_points(draft.lines()[*id]);
            assert!((angle(from) - from_angle).abs() < 1e-12);
            assert!((angle(to) - to_angle).abs() < 1e-12);
            assert!((from.distance(center) - 0.03).abs() < 1e-12);
            assert!((to.distance(center) - 0.03).abs() < 1e-12);
        }
        assert!(
            arcs_hold_their_ends(&draft),
            "every arc still ends on its own circle"
        );
        // The lines that ended at the crossings followed them: the chord runs between the two
        // new crossings, and resolving finds nothing more to cut.
        let chord = draft.lines()[1];
        assert!(chord.arc.is_none());
        assert!(
            (draft.points()[chord.start] - DVec2::new(0.02, 0.05))
                .abs()
                .max_element()
                < 1e-12
        );
        assert!(
            (draft.points()[chord.end] - DVec2::new(0.08, 0.05))
                .abs()
                .max_element()
                < 1e-12
        );
        assert!(draft.resolve_intersections().is_empty());
    }

    #[test]
    fn arc_handles_are_a_middle_per_arc_and_a_centre_per_circle() {
        // A straight line has no handle.
        let mut plain = SectionDraft::new("P".to_owned());
        plain.push_line(DVec2::ZERO, DVec2::new(0.1, 0.0));
        assert!(plain.arc_handles().is_empty());

        // A cut circle: one middle per arc, one centre for the circle.
        let mut draft = SectionDraft::new("O".to_owned());
        let center = DVec2::new(0.05, 0.05);
        draft.push_circle(center, 0.03);
        draft.push_line(DVec2::new(0.0, 0.05), DVec2::new(0.10, 0.05));
        draft.resolve_intersections();
        let spots = draft.arc_handles();
        let middles = spots
            .iter()
            .filter(|spot| spot.handle == ArcHandle::Middle)
            .count();
        assert_eq!(middles, 2, "one middle per arc");
        let centers: Vec<&ArcHandleSpot> = spots
            .iter()
            .filter(|spot| spot.handle == ArcHandle::Center)
            .collect();
        assert_eq!(centers.len(), 1, "one centre for the whole circle");
        assert!((centers[0].at - center).length() < 1e-12);
        for spot in &spots {
            assert_eq!(
                Some(spot.at),
                draft.arc_handle_position(spot.line, spot.handle)
            );
        }

        // A fillet: the middle of the arc and the centre of its circle.
        let fillet = filleted();
        let spots = fillet.arc_handles();
        assert_eq!(spots.len(), 2);
        let arc = fillet.lines()[3].arc.expect("an arc edge");
        let middle = fillet.line_middle(fillet.lines()[3]);
        assert!(spots.iter().any(
            |spot| spot.handle == ArcHandle::Center && (spot.at - arc.center).length() < 1e-12
        ));
        assert!(
            spots
                .iter()
                .any(|spot| spot.handle == ArcHandle::Middle
                    && (spot.at - middle).length() < 1e-12)
        );
    }

    #[test]
    fn moving_the_middle_handle_makes_the_arc_through_its_ends_and_the_new_point() {
        let mut draft = filleted();
        let line = 3;
        let edge = draft.lines()[line];
        let (from, to) = draft.line_points(edge);
        let middle = draft.line_middle(edge);
        let target = middle + DVec2::new(0.01, -0.005);
        let plan = draft
            .arc_handle_plan(line, ArcHandle::Middle, target)
            .expect("a plan");
        assert!(plan.points.is_empty(), "a middle handle moves no point");
        assert_eq!(plan.arcs.len(), 1);
        assert_eq!(plan.arcs[0].0, line);
        let planned = plan.arcs[0].1.expect("an arc");
        assert!(
            draft
                .set_arc_handle(line, ArcHandle::Middle, target)
                .expect("the middle moved")
        );
        let edge = draft.lines()[line];
        let arc = edge.arc.expect("the edge stays an arc");
        assert_eq!(arc, planned, "the plan is what the command applies");
        assert_eq!(
            draft.line_points(edge),
            (from, to),
            "the ends stay where they are"
        );
        assert!(
            (arc.center.distance(target) - arc.radius).abs() <= ON_LINE_TOLERANCE,
            "the new middle lies on the new arc's circle"
        );
        assert!(point_on_open_arc(arc, from, to, target));
        assert!(arcs_hold_their_ends(&draft));

        // The same point again changes nothing.
        assert!(
            !draft
                .set_arc_handle(line, ArcHandle::Middle, target)
                .expect("no change")
        );
    }

    #[test]
    fn a_middle_moved_onto_the_line_of_the_ends_straightens_the_arc() {
        let mut draft = SectionDraft::new("A".to_owned());
        let arc = DraftArc {
            center: DVec2::ZERO,
            radius: 0.05,
            ccw: true,
        };
        draft.push_edge(DVec2::new(0.05, 0.0), DVec2::new(-0.05, 0.0), Some(arc));
        // The origin is on the line through the two ends, in the middle of the chord: no circle
        // passes through the ends and that point.
        assert!(
            draft
                .set_arc_handle(0, ArcHandle::Middle, DVec2::ZERO)
                .expect("the middle moved")
        );
        assert!(
            draft.lines()[0].arc.is_none(),
            "the edge is its straight chord now"
        );
    }

    #[test]
    fn a_straight_line_and_a_missing_line_have_no_handle() {
        let mut draft = SectionDraft::new("L".to_owned());
        draft.push_line(DVec2::ZERO, DVec2::new(0.1, 0.0));
        assert_eq!(
            draft.arc_handle_plan(0, ArcHandle::Middle, DVec2::ZERO),
            Err(ArcHandleError::NotAnArc)
        );
        assert_eq!(
            draft.arc_handle_plan(9, ArcHandle::Center, DVec2::ZERO),
            Err(ArcHandleError::Missing)
        );
        assert_eq!(
            draft.set_arc_handle(0, ArcHandle::Center, DVec2::ZERO),
            Err(ArcHandleError::NotAnArc)
        );
        assert_eq!(draft.arc_handle_position(0, ArcHandle::Middle), None);
    }

    #[test]
    fn moving_the_centre_translates_the_whole_cut_circle() {
        let mut draft = SectionDraft::new("O".to_owned());
        let center = DVec2::new(0.05, 0.05);
        draft.push_circle(center, 0.03);
        draft.push_line(DVec2::new(0.0, 0.05), DVec2::new(0.10, 0.05));
        draft.resolve_intersections();
        let arcs: Vec<usize> = draft
            .lines()
            .iter()
            .enumerate()
            .filter(|(_, line)| line.arc.is_some())
            .map(|(index, _)| index)
            .collect();
        assert_eq!(arcs.len(), 2);
        let crossing = DVec2::new(0.02, 0.05);
        let id = draft.point_id(crossing).expect("a crossing is a point");
        let by = DVec2::new(0.01, -0.02);
        let plan = draft
            .arc_handle_plan(arcs[0], ArcHandle::Center, center + by)
            .expect("a plan");
        assert_eq!(plan.points.len(), 2, "both crossings move with the circle");
        assert!(
            plan.points
                .iter()
                .any(|(point, at)| *point == id
                    && (*at - (draft.points()[id] + by)).length() < 1e-12)
        );
        assert!(
            draft
                .set_arc_handle(arcs[0], ArcHandle::Center, center + by)
                .expect("the centre moved")
        );
        assert!((draft.points()[id] - (crossing + by)).length() < 1e-12);
        for index in &arcs {
            let line = draft.lines()[*index];
            let arc = line.arc.expect("the circle is still a circle");
            assert!((arc.center - (center + by)).abs().max_element() < 1e-12);
            assert!((arc.radius - 0.03).abs() < 1e-12);
            let (from, to) = draft.line_points(line);
            assert!((from.distance(arc.center) - arc.radius).abs() <= ON_LINE_TOLERANCE);
            assert!((to.distance(arc.center) - arc.radius).abs() <= ON_LINE_TOLERANCE);
        }
        assert!(arcs_hold_their_ends(&draft));
        // The line that ended at the crossing followed it.
        assert!(
            draft
                .lines()
                .iter()
                .any(|line| line.arc.is_none() && (line.start == id || line.end == id))
        );
        assert!(
            !draft
                .set_arc_handle(arcs[0], ArcHandle::Center, center + by)
                .expect("no change")
        );
    }

    #[test]
    fn moving_a_fillet_centre_translates_the_arc_and_its_lines_follow() {
        let mut draft = filleted();
        let edge = draft.lines()[3];
        let arc = edge.arc.expect("the fillet is an arc edge");
        let (from, to) = draft.line_points(edge);
        let by = DVec2::new(-0.01, 0.01);
        assert!(
            draft
                .set_arc_handle(3, ArcHandle::Center, arc.center + by)
                .expect("the centre moved")
        );
        let moved = draft.lines()[3].arc.expect("still an arc");
        assert!((moved.center - (arc.center + by)).abs().max_element() < 1e-12);
        assert_eq!(moved.radius, arc.radius);
        assert_eq!(moved.ccw, arc.ccw);
        let (new_from, new_to) = draft.line_points(draft.lines()[3]);
        assert!((new_from - (from + by)).length() < 1e-12);
        assert!((new_to - (to + by)).length() < 1e-12);
        // The two straight lines still end at the moved tangent points.
        let edge = draft.lines()[3];
        assert!(
            draft
                .lines()
                .iter()
                .any(|line| line.arc.is_none() && line.end == edge.start)
        );
        assert!(
            draft
                .lines()
                .iter()
                .any(|line| line.arc.is_none() && line.start == edge.end)
        );
        assert!(arcs_hold_their_ends(&draft));
    }

    #[test]
    fn a_handle_snaps_like_a_point_of_the_draft() {
        let draft = filleted();
        let arc = draft.lines()[3].arc.expect("an arc edge");
        let middle = draft.line_middle(draft.lines()[3]);
        assert_eq!(
            draft.nearest_node(middle + DVec2::new(0.0001, 0.0), 1e-3),
            Some(middle)
        );
        assert_eq!(
            draft.nearest_node(arc.center + DVec2::new(0.0, 0.0001), 1e-3),
            Some(arc.center)
        );
        // The nearest of a point and a handle wins, a point winning a tie.
        let mut with_point = draft.clone();
        let id = with_point.push_point(middle + DVec2::new(0.0004, 0.0));
        let point = with_point.points()[id];
        assert_eq!(with_point.nearest_node(point, 1e-3), Some(point));
    }

    #[test]
    fn an_arc_runs_from_its_start_to_its_end_through_the_middle_point() {
        // The upper half of the circle of radius 100 about the origin, in millimetres: the start
        // at (100, 0), a point on the arc at (0, 100), the end at (-100, 0).
        let start = DVec2::new(100.0, 0.0);
        let end = DVec2::new(-100.0, 0.0);
        let arc =
            arc_through(start, DVec2::new(0.0, 100.0), end).expect("three points on a circle");
        assert!(arc.center.length() < 1e-9, "{:?}", arc.center);
        assert!((arc.radius - 100.0).abs() < 1e-9);
        assert!(arc.ccw, "the middle point is on the counter-clockwise half");
        // The other side of the same circle runs the other way.
        let lower = arc_through(start, DVec2::new(0.0, -100.0), end).expect("an arc");
        assert!(!lower.ccw);
        assert!((lower.center - arc.center).abs().max_element() < 1e-9);
        // Three points on one line, or two of them the same, make no arc.
        assert!(arc_through(DVec2::ZERO, DVec2::new(1.0, 1.0), DVec2::new(2.0, 2.0)).is_none());
        assert!(arc_through(start, start, end).is_none());
    }

    #[test]
    fn a_start_centre_end_arc_sweeps_counter_clockwise_to_the_end_ray() {
        let center = DVec2::ZERO;
        let start = DVec2::new(100.0, 0.0);
        // The end pick stands beyond the circle: it is projected onto it along its ray.
        let (end, arc) =
            arc_by_center_end(start, center, DVec2::new(0.0, 250.0)).expect("a quarter arc");
        assert!(
            (end - DVec2::new(0.0, 100.0)).abs().max_element() < 1e-9,
            "{end:?}"
        );
        assert!(arc.ccw);
        assert!((arc.radius - 100.0).abs() < 1e-9);
        assert!(arc.center.length() < 1e-9);
        // An end on the start ray, an end on the centre and a start on the centre make no arc.
        assert!(arc_by_center_end(start, center, DVec2::new(250.0, 0.0)).is_none());
        assert!(arc_by_center_end(start, center, center).is_none());
        assert!(arc_by_center_end(center, center, start).is_none());
    }

    #[test]
    fn a_start_centre_angle_arc_turns_by_its_signed_sweep() {
        use std::f64::consts::{FRAC_PI_2, TAU};
        let center = DVec2::ZERO;
        let start = DVec2::new(100.0, 0.0);
        let (end, arc) = arc_by_center_angle(start, center, FRAC_PI_2).expect("a quarter arc");
        assert!(
            (end - DVec2::new(0.0, 100.0)).abs().max_element() < 1e-9,
            "{end:?}"
        );
        assert!(arc.ccw, "a positive sweep turns counter-clockwise");
        let (end, arc) = arc_by_center_angle(start, center, -FRAC_PI_2).expect("a quarter arc");
        assert!(
            (end - DVec2::new(0.0, -100.0)).abs().max_element() < 1e-9,
            "{end:?}"
        );
        assert!(!arc.ccw, "a negative sweep turns clockwise");
        // A zero sweep, a whole turn either way and a start on the centre make no arc.
        assert!(arc_by_center_angle(start, center, 0.0).is_none());
        assert!(arc_by_center_angle(start, center, TAU).is_none());
        assert!(arc_by_center_angle(start, center, -TAU).is_none());
        assert!(arc_by_center_angle(center, center, FRAC_PI_2).is_none());
    }

    #[test]
    fn a_rectangle_spans_its_two_opposite_corners() {
        // Both corner orders give the same four corners, in order round the rectangle: the low
        // corner, +Y, the high corner, +Z.
        let corners = [
            DVec2::new(10.0, 20.0),
            DVec2::new(110.0, 20.0),
            DVec2::new(110.0, 70.0),
            DVec2::new(10.0, 70.0),
        ];
        assert_eq!(
            rectangle_corners(DVec2::new(10.0, 20.0), DVec2::new(110.0, 70.0)),
            Some(corners)
        );
        assert_eq!(
            rectangle_corners(DVec2::new(110.0, 70.0), DVec2::new(10.0, 20.0)),
            Some(corners)
        );
        // Two corners on one Y or one Z make no rectangle.
        assert_eq!(
            rectangle_corners(DVec2::new(10.0, 20.0), DVec2::new(10.0, 70.0)),
            None
        );
        assert_eq!(
            rectangle_corners(DVec2::new(10.0, 20.0), DVec2::new(110.0, 20.0)),
            None
        );
        assert_eq!(
            rectangle_corners(DVec2::new(10.0, 20.0), DVec2::new(10.0, 20.0)),
            None
        );

        // A pushed rectangle is four lines and four points; the draft the rectangle started at
        // reuses the corner it already holds, and a degenerate pair adds nothing.
        let mut draft = SectionDraft::new("R".to_owned());
        assert!(draft.push_rectangle(DVec2::new(10.0, 20.0), DVec2::new(110.0, 70.0)));
        assert_eq!(draft.lines().len(), 4);
        assert_eq!(draft.points(), corners);
        assert!(draft.lines().iter().all(|line| line.arc.is_none()));
        let before = draft.lines().len();
        assert!(!draft.push_rectangle(DVec2::new(110.0, 20.0), DVec2::new(110.0, 70.0)));
        assert_eq!(
            draft.lines().len(),
            before,
            "a zero-width rectangle adds nothing"
        );
    }

    /// The arc edge of a filleted corner: its line index and the ids of its two ends.
    fn arc_edge(draft: &SectionDraft) -> (usize, usize, usize) {
        let (index, line) = draft
            .lines()
            .iter()
            .enumerate()
            .find(|(_, line)| line.arc.is_some())
            .expect("an arc edge");
        (index, line.start, line.end)
    }

    #[test]
    fn a_rotation_turns_the_picked_points_about_the_centre() {
        let mut draft = triangle();
        let quarter = std::f64::consts::FRAC_PI_2;
        assert!(draft.transform_points(&[1], &PlaneTransform::rotate(DVec2::ZERO, quarter)));
        // The corner at (100, 0) mm turned a quarter turn about the origin lands on (0, 100).
        let moved = draft.points()[1];
        assert!(
            (moved - DVec2::new(0.0, 100.0)).length() < 1e-9,
            "{moved:?}"
        );
        // The corners that were not picked stayed where they were.
        assert_eq!(draft.points()[0], DVec2::ZERO);
        assert_eq!(draft.points()[2], DVec2::new(0.0, 100.0));
        // A point the draft does not hold is ignored, and nothing picked moves nothing.
        assert!(!draft.transform_points(&[], &PlaneTransform::rotate(DVec2::ZERO, quarter)));
        let before = draft.points().to_vec();
        assert!(!draft.transform_points(&[99], &PlaneTransform::scale(DVec2::ZERO, 2.0)));
        assert_eq!(draft.points(), before.as_slice());
    }

    #[test]
    fn a_rotation_and_a_mirror_take_the_arc_with_both_its_ends() {
        let draft = filleted();
        let (index, start, end) = arc_edge(&draft);
        let arc = draft.lines()[index].arc.expect("an arc edge");
        let turn = std::f64::consts::FRAC_PI_2;
        // Turned: the whole arc turns - centre, radius and turn with it.
        let centre = DVec2::new(0.03, 0.03);
        let turned = draft.transform_plan(&[start, end], &PlaneTransform::rotate(centre, turn));
        let after = turned
            .arc_of(index, Some(arc))
            .expect("the edge stays an arc");
        assert!((after.radius - arc.radius).abs() < 1e-12);
        assert_eq!(after.ccw, arc.ccw);
        let expected = PlaneTransform::rotate(centre, turn).apply(arc.center);
        assert!(
            (after.center - expected).length() < 1e-9,
            "{:?} vs {expected:?}",
            after.center
        );
        // Scaled: the radius scales with the factor.
        let scaled = draft.transform_plan(&[start, end], &PlaneTransform::scale(DVec2::ZERO, 2.0));
        let after = scaled
            .arc_of(index, Some(arc))
            .expect("the edge stays an arc");
        assert!((after.radius - 2.0 * arc.radius).abs() < 1e-12);
        assert!((after.center - arc.center * 2.0).length() < 1e-9);
        // Mirrored: the centre reflects and the turn reverses.
        let axis = (DVec2::new(0.05, 0.0), DVec2::new(0.05, 0.1));
        let mirrored = draft.transform_plan(&[start, end], &PlaneTransform::mirror(axis.0, axis.1));
        let after = mirrored
            .arc_of(index, Some(arc))
            .expect("the edge stays an arc");
        assert!((after.radius - arc.radius).abs() < 1e-12);
        assert_eq!(after.ccw, !arc.ccw, "a mirror reverses the turn of the arc");
        assert!((after.center.x - 0.1 + arc.center.x).abs() < 1e-9);
        assert!((after.center.y - arc.center.y).abs() < 1e-9);
    }

    #[test]
    fn one_transformed_end_refits_the_arc_through_its_old_midpoint() {
        let mut draft = filleted();
        let (index, start, end) = arc_edge(&draft);
        let arc = draft.lines()[index].arc.expect("an arc edge");
        let (from, to) = draft.line_points(draft.lines()[index]);
        let middle = arc_point(arc, from, to, 0.5);
        let transform = PlaneTransform::rotate(DVec2::new(0.05, 0.05), 0.4);
        assert!(draft.transform_points(&[start], &transform));
        let after = draft.lines()[index].arc.expect("the edge stays an arc");
        // The moved end landed where the transform put it, the other stayed on its point.
        let moved_start = transform.apply(from);
        let (new_from, new_to) = draft.line_points(draft.lines()[index]);
        let ends = [new_from, new_to];
        assert!(
            ends.iter().any(|end| (*end - moved_start).length() < 1e-9),
            "the moved end: {ends:?}"
        );
        assert!(ends.iter().any(|end| (*end - to).length() < 1e-9));
        // The refitted arc still passes through the midpoint the edge had: the circle it runs
        // on is the one through the two ends and that point.
        assert!(
            ((middle - after.center).length() - after.radius).abs() < 1e-9,
            "the circle misses the old midpoint: {middle:?} on {:?}",
            after.center
        );
        assert_eq!(draft.points()[end], to, "the end that was not picked stays");
    }

    #[test]
    fn a_circle_takes_the_scale_of_a_transformed_centre() {
        let mut draft = SectionDraft::new("C".to_owned());
        let center = draft.push_point(DVec2::new(0.01, 0.0));
        assert!(draft.push_circle(DVec2::new(0.01, 0.0), 0.005).is_some());
        assert!(draft.transform_points(&[center], &PlaneTransform::scale(DVec2::ZERO, 3.0)));
        let circle = draft.circles()[0];
        assert!((draft.points()[circle.center] - DVec2::new(0.03, 0.0)).length() < 1e-9);
        assert!((circle.radius - 0.015).abs() < 1e-12, "the radius scales");

        // A transform of points that are not a circle's centre leaves the circle alone.
        let mut other = SectionDraft::new("O".to_owned());
        other.push_circle(DVec2::new(0.01, 0.0), 0.005);
        let loose = other.push_point(DVec2::new(0.02, 0.0));
        assert!(other.transform_points(&[loose], &PlaneTransform::scale(DVec2::ZERO, 2.0)));
        assert!((other.circles()[0].radius - 0.005).abs() < 1e-12);
    }

    #[test]
    fn copying_lines_copies_both_ends_and_shares_a_copied_corner() {
        let mut draft = triangle();
        let by = PlaneTransform::translation(DVec2::new(0.0, 0.05));
        // Two of the three lines: the corner (100, 0) is shared by both, so it is copied once.
        let plan = draft.copy_plan(&[], &[0, 1], &by);
        assert_eq!(plan.points.len(), 3, "three copied points, not four");
        assert_eq!(plan.lines.len(), 2);
        assert!(draft.copy_points(&[], &[0, 1], &by));
        assert_eq!(draft.points().len(), 6);
        assert_eq!(draft.lines().len(), 5);
        // The originals are untouched and the copies sit 50 mm above them.
        assert_eq!(draft.points()[0], DVec2::ZERO);
        let copy = draft.lines()[3];
        assert!(
            copy.start >= 3 && copy.end >= 3,
            "the copy names new points"
        );
        let (from, to) = draft.line_points(copy);
        assert!((from - DVec2::new(0.0, 0.05)).length() < 1e-9, "{from:?}");
        assert!((to - DVec2::new(100.0, 0.05)).length() < 1e-9, "{to:?}");
        // Two lines of the copy still share one end.
        assert_eq!(draft.lines()[4].start, draft.lines()[3].end);

        // The identity copies nothing.
        let count = draft.points().len();
        assert!(!draft.copy_points(&[], &[0], &PlaneTransform::translation(DVec2::ZERO)));
        assert_eq!(draft.points().len(), count);
    }

    #[test]
    fn copying_an_arc_keeps_its_circle_and_copying_a_centre_copies_its_circle() {
        let mut draft = filleted();
        let (index, _, _) = arc_edge(&draft);
        let arc = draft.lines()[index].arc.expect("an arc edge");
        let by = DVec2::new(0.05, 0.0);
        assert!(draft.copy_points(&[], &[index], &PlaneTransform::translation(by)));
        let copy = draft.lines().last().copied().expect("a copied line");
        let copied_arc = copy.arc.expect("the copy is an arc edge");
        assert_eq!(copied_arc.ccw, arc.ccw);
        assert!((copied_arc.radius - arc.radius).abs() < 1e-12);
        assert!((copied_arc.center - (arc.center + by)).length() < 1e-9);

        // A circle is copied with the point that is its centre, at the same radius ...
        let mut round = SectionDraft::new("R".to_owned());
        let center = round.push_point(DVec2::new(0.02, 0.0));
        round.push_circle(DVec2::new(0.02, 0.0), 0.01);
        assert!(round.copy_points(
            &[center],
            &[],
            &PlaneTransform::translation(DVec2::new(0.0, 0.04))
        ));
        assert_eq!(round.circles().len(), 2);
        let copy = round.circles()[1];
        assert!((round.circles()[0].radius - copy.radius).abs() < 1e-12);
        assert!((round.points()[copy.center] - DVec2::new(0.02, 0.04)).length() < 1e-9);

        // ... and a mirror across a vertical axis reverses the turn and keeps the radius.
        let mirrored = &PlaneTransform::mirror(DVec2::new(0.0, 0.0), DVec2::new(0.0, 1.0));
        let plan = draft.copy_plan(&[], &[index], mirrored);
        let copied = plan.lines[0].arc.expect("the copy is an arc edge");
        assert_eq!(copied.ccw, !arc.ccw);
        assert!((copied.radius - arc.radius).abs() < 1e-12);
        let expected = DVec2::new(-arc.center.x, arc.center.y);
        assert!((copied.center - expected).length() < 1e-9);
    }

    /// The 100 mm square drawn the other way round (clockwise): the same contour.
    fn reversed_square() -> SectionDraft {
        let mut draft = SectionDraft::new("S".to_owned());
        let corners = [
            DVec2::ZERO,
            DVec2::new(0.0, 0.1),
            DVec2::new(0.1, 0.1),
            DVec2::new(0.1, 0.0),
        ];
        for index in 0..4 {
            draft.push_line(corners[index], corners[(index + 1) % 4]);
        }
        draft
    }

    /// The points of `plan`, in whole millimetres, sorted - the shape the plan adds.
    fn plan_points(plan: &CopyPlan) -> Vec<(i64, i64)> {
        let mut points: Vec<(i64, i64)> = plan
            .points
            .iter()
            .map(|at| ((at.x * 1e3).round() as i64, (at.y * 1e3).round() as i64))
            .collect();
        points.sort_unstable();
        points
    }

    #[test]
    fn offsetting_a_line_copies_it_parallel_at_the_distance() {
        let mut draft = SectionDraft::new("O".to_owned());
        draft.push_line(DVec2::ZERO, DVec2::new(0.1, 0.0));
        // A single line encloses no area: its positive side is the left of its own direction,
        // which for a line running along +y is +z.
        let plan = draft.offset_plan(&[], &[0], 0.01).expect("a line offsets");
        assert_eq!(plan.points.len(), 2);
        assert_eq!(plan.lines.len(), 1);
        assert!(plan.circles.is_empty());
        let from = plan.points[plan.lines[0].start];
        let to = plan.points[plan.lines[0].end];
        assert!((from - DVec2::new(0.0, 0.01)).length() < 1e-12, "{from:?}");
        assert!((to - DVec2::new(0.1, 0.01)).length() < 1e-12, "{to:?}");
        // The negative distance takes the other side, at the same length.
        let inner = draft.offset_plan(&[], &[0], -0.01).expect("a line offsets");
        assert!((inner.points[0] - DVec2::new(0.0, -0.01)).length() < 1e-12);
        assert!((inner.points[1] - DVec2::new(0.1, -0.01)).length() < 1e-12);
        // The copy is appended; the original line stays where it was.
        assert!(
            draft
                .offset_points(&[], &[0], 0.01)
                .expect("the copy lands")
        );
        assert_eq!(draft.lines().len(), 2);
        assert_eq!(draft.points().len(), 4);
        assert_eq!(draft.lines()[0].start, 0);
        assert_eq!(draft.lines()[0].end, 1);
        let copy = draft.lines()[1];
        assert!(
            copy.start >= 2 && copy.end >= 2,
            "the copy names new points"
        );
        assert!((draft.points()[copy.end] - DVec2::new(0.1, 0.01)).length() < 1e-12);
    }

    #[test]
    fn offsetting_an_l_offsets_its_corner_to_the_same_shape() {
        // An L of two lines: up from the origin and then right. The interior of the angle is the
        // quadrant y > 0, z < 100 mm, which is the inner side.
        let mut draft = SectionDraft::new("L".to_owned());
        draft.push_line(DVec2::ZERO, DVec2::new(0.0, 0.1));
        draft.push_line(DVec2::new(0.0, 0.1), DVec2::new(0.05, 0.1));
        // Inner: every line moves 10 mm into the angle and the corner follows, so the copy is the
        // smaller L from (10, 0) up to (10, 90) and across to (50, 90).
        let inner = draft
            .offset_plan(&[], &[0, 1], -0.01)
            .expect("the L offsets");
        assert_eq!(inner.points.len(), 3);
        assert_eq!(inner.lines.len(), 2);
        assert_eq!(plan_points(&inner), [(10, 0), (10, 90), (50, 90)]);
        // The two new lines still meet at the one corner point.
        assert_eq!(inner.lines[0].end, inner.lines[1].start);
        // Outer: the same corner shape 10 mm the other way.
        let outer = draft
            .offset_plan(&[], &[0, 1], 0.01)
            .expect("the L offsets");
        assert_eq!(plan_points(&outer), [(-10, 0), (-10, 110), (50, 110)]);
        // Two collinear lines of a straight run move together, the shared point along the normal.
        let mut run = SectionDraft::new("R".to_owned());
        run.push_line(DVec2::ZERO, DVec2::new(0.05, 0.0));
        run.push_line(DVec2::new(0.05, 0.0), DVec2::new(0.1, 0.0));
        let plan = run
            .offset_plan(&[], &[0, 1], 0.01)
            .expect("the run offsets");
        assert_eq!(plan_points(&plan), [(0, 10), (50, 10), (100, 10)]);
    }

    #[test]
    fn offsetting_a_closed_contour_shrinks_or_grows_it() {
        let mut draft = SectionDraft::new("S".to_owned());
        square(&mut draft, 0.0, 0.1);
        let lines = [0, 1, 2, 3];
        // Inner: the square shrinks by 10 mm on every side, whichever way it was drawn.
        for (draft, label) in [(&draft, "as drawn"), (&reversed_square(), "reversed")] {
            let plan = draft
                .offset_plan(&[], &lines, -0.01)
                .unwrap_or_else(|error| panic!("{label}: {error}"));
            assert_eq!(plan_points(&plan), [(10, 10), (10, 90), (90, 10), (90, 90)]);
        }
        // Outer: it grows by the distance on every side.
        let plan = draft
            .offset_plan(&[], &lines, 0.01)
            .expect("the square grows");
        assert_eq!(
            plan_points(&plan),
            [(-10, -10), (-10, 110), (110, -10), (110, 110)]
        );
        // An inner offset past half the width turns every line inside out and is refused, and a
        // refused offset adds nothing.
        let before = draft.lines().len();
        assert_eq!(
            draft.offset_points(&[], &lines, -0.06),
            Err(OffsetError::Collapsed)
        );
        assert_eq!(draft.lines().len(), before, "a refused offset adds nothing");
    }

    #[test]
    fn offsetting_a_fillet_contour_moves_its_arc_concentric_and_tangent() {
        let draft = filleted();
        let (arc_index, _, _) = arc_edge(&draft);
        let arc = draft.lines()[arc_index].arc.expect("an arc edge");
        let lines: Vec<usize> = (0..draft.lines().len()).collect();
        // The whole closed contour: the inner offset shrinks the triangle and its rounded corner
        // with it - the fillet's radius drops by the distance and stays tangent to its lines.
        let inner = draft
            .offset_plan(&[], &lines, -0.005)
            .expect("the contour offsets");
        let copied = inner
            .lines
            .iter()
            .copied()
            .find(|line| line.arc.is_some())
            .expect("the copy has its arc edge");
        let copy = copied.arc.expect("an arc edge");
        assert_eq!(copy.ccw, arc.ccw);
        assert!(
            (copy.radius - (arc.radius - 0.005)).abs() < 1e-12,
            "the radius shrinks by the distance: {}",
            copy.radius
        );
        assert!(
            (copy.center - arc.center).length() < 1e-12,
            "the arc stays concentric"
        );
        // The copy's arc end is on the offset line beside it, the radius square to that line.
        let neighbour = inner
            .lines
            .iter()
            .copied()
            .find(|line| line.arc.is_none() && line.end == copied.start)
            .expect("the line ahead still ends at the arc's start");
        let end = inner.points[copied.start];
        let beside = inner.points[neighbour.start];
        let along = (end - beside).try_normalize().expect("a line of the copy");
        assert!(
            (end - copy.center).dot(along).abs() < 1e-9,
            "the offset arc ends tangent to the offset line"
        );
        // The outer offset grows the radius by the distance.
        let outer = draft
            .offset_plan(&[], &lines, 0.01)
            .expect("the contour offsets");
        let grown = outer
            .lines
            .iter()
            .find_map(|line| line.arc)
            .expect("the copy is an arc edge");
        assert!((grown.radius - (arc.radius + 0.01)).abs() < 1e-12);
    }

    #[test]
    fn offsetting_a_circle_copies_it_concentric_at_the_new_radius() {
        let mut draft = SectionDraft::new("R".to_owned());
        let center = draft.push_point(DVec2::new(0.02, 0.0));
        draft.push_circle(DVec2::new(0.02, 0.0), 0.02);
        // The circle is picked through its centre point: the outer offset grows the radius and
        // the copy keeps the centre.
        let outer = draft
            .offset_plan(&[center], &[], 0.005)
            .expect("the circle offsets");
        assert_eq!(outer.circles.len(), 1);
        assert!((outer.circles[0].radius - 0.025).abs() < 1e-12);
        assert_eq!(outer.points.len(), 1);
        assert!((outer.points[outer.circles[0].center] - DVec2::new(0.02, 0.0)).length() < 1e-12);
        let inner = draft
            .offset_plan(&[center], &[], -0.005)
            .expect("the circle offsets");
        assert!((inner.circles[0].radius - 0.015).abs() < 1e-12);
        assert!(
            draft
                .offset_points(&[center], &[], 0.005)
                .expect("the copy lands")
        );
        assert_eq!(draft.circles().len(), 2);
        assert!((draft.circles()[1].radius - 0.025).abs() < 1e-12);
        // The centre is shared with the original: the copy sits on the very same point.
        assert_eq!(draft.circles()[1].center, center);
        // An inner offset that leaves no radius at all is refused, and adds nothing.
        assert_eq!(
            draft.offset_points(&[center], &[], -0.02),
            Err(OffsetError::Collapsed)
        );
        assert_eq!(draft.circles().len(), 2);
    }

    #[test]
    fn offsetting_refuses_a_zero_distance_nothing_to_offset_and_a_branch() {
        let mut draft = SectionDraft::new("O".to_owned());
        square(&mut draft, 0.0, 0.1);
        // A zero distance, and one that is not a number, move nothing.
        assert_eq!(draft.offset_plan(&[], &[0], 0.0), Err(OffsetError::Zero));
        assert_eq!(
            draft.offset_plan(&[], &[0], f64::NAN),
            Err(OffsetError::Zero)
        );
        // No pick at all, a pick of loose points only and an id the draft does not hold hold
        // nothing to offset.
        assert_eq!(draft.offset_plan(&[], &[], 0.01), Err(OffsetError::Nothing));
        assert_eq!(
            draft.offset_plan(&[0, 1], &[], 0.01),
            Err(OffsetError::Nothing)
        );
        assert_eq!(
            draft.offset_plan(&[], &[9], 0.01),
            Err(OffsetError::Nothing)
        );
        // Three picked lines at one corner branch: there is no chain to give them a side.
        draft.push_line(DVec2::ZERO, DVec2::new(0.1, 0.1));
        assert_eq!(draft.lines().len(), 5, "the diagonal is the fifth line");
        assert_eq!(
            draft.offset_plan(&[], &[0, 3, 4], 0.01),
            Err(OffsetError::Branching)
        );
        assert_eq!(
            draft.offset_distance(&[], &[0, 3, 4], DVec2::new(0.0, 0.05)),
            None
        );
    }

    #[test]
    fn the_offset_distance_is_negative_on_the_inner_side() {
        // The L: the inside of the angle is the inner side, outside it the outer one.
        let mut draft = SectionDraft::new("L".to_owned());
        draft.push_line(DVec2::ZERO, DVec2::new(0.0, 0.1));
        draft.push_line(DVec2::new(0.0, 0.1), DVec2::new(0.05, 0.1));
        let inside = draft
            .offset_distance(&[], &[0, 1], DVec2::new(0.01, 0.05))
            .expect("a line to measure");
        assert!((inside + 0.01).abs() < 1e-12, "{inside}");
        let outside = draft
            .offset_distance(&[], &[0, 1], DVec2::new(-0.02, 0.05))
            .expect("a line to measure");
        assert!((outside - 0.02).abs() < 1e-12, "{outside}");
        // A circle reads its outside as positive and its inside as negative.
        let mut round = SectionDraft::new("R".to_owned());
        let center = round.push_point(DVec2::ZERO);
        round.push_circle(DVec2::ZERO, 0.02);
        let beyond = round
            .offset_distance(&[center], &[], DVec2::new(0.03, 0.0))
            .expect("a circle to measure");
        assert!((beyond - 0.01).abs() < 1e-12, "{beyond}");
        let within = round
            .offset_distance(&[center], &[], DVec2::new(0.015, 0.0))
            .expect("a circle to measure");
        assert!((within + 0.005).abs() < 1e-12, "{within}");
        // Nothing to measure against: the pick holds neither a line nor a circle.
        assert_eq!(round.offset_distance(&[], &[0], DVec2::ZERO), None);
    }

    #[test]
    fn a_picked_circle_is_removed_without_its_centre_point() {
        let mut draft = SectionDraft::new("C".to_owned());
        draft.push_circle(DVec2::new(0.02, 0.0), 0.01);
        draft.push_circle(DVec2::new(0.05, 0.0), 0.02);
        assert_eq!(draft.points().len(), 2);
        assert_eq!(draft.circles().len(), 2);
        // The first circle is removed on its own; its centre point stays in the draft, exactly
        // like the ends of a picked line.
        assert!(draft.remove(&BTreeSet::new(), &BTreeSet::new(), &BTreeSet::from([0])));
        assert_eq!(draft.circles().len(), 1);
        assert!((draft.circles()[0].radius - 0.02).abs() < 1e-12);
        assert_eq!(draft.points().len(), 2, "the centre point stays");
        // The survivors are numbered afresh: the kept circle still names its own centre, which
        // is the second point now.
        assert_eq!(draft.circles()[0].center, 1);
        assert!((draft.points()[1] - DVec2::new(0.05, 0.0)).length() < 1e-12);
        // Removing nothing, or a circle of another count, changes nothing.
        assert!(!draft.remove(&BTreeSet::new(), &BTreeSet::new(), &BTreeSet::new()));
        assert!(!draft.remove(&BTreeSet::new(), &BTreeSet::new(), &BTreeSet::from([9])));
        assert_eq!(draft.circles().len(), 1);
        // Removing a circle's **centre point** still takes the circle with it.
        assert!(draft.remove(&BTreeSet::from([1]), &BTreeSet::new(), &BTreeSet::new()));
        assert!(draft.circles().is_empty());
        assert_eq!(
            draft.points().len(),
            1,
            "the loose centre of the first circle stays"
        );
    }

    #[test]
    fn a_construction_line_leaves_the_contour_alone() {
        let mut draft = SectionDraft::new("C".to_owned());
        square(&mut draft, 0.0, 0.1);
        // A guide across the square: it crosses the two vertical sides, which a contour line
        // would be cut at - and it is not part of the contour, so nothing is cut at all.
        draft.push_line(DVec2::new(-0.05, 0.05), DVec2::new(0.15, 0.05));
        let guide = draft.lines().len() - 1;
        assert!(draft.set_construction(&[guide], &[], true));
        assert!(
            !draft.set_construction(&[guide], &[], true),
            "already construction"
        );
        assert!(
            draft.resolve_intersections().is_empty(),
            "a construction line splits nothing and is split by nothing"
        );
        assert_eq!(draft.lines().len(), 5);
        // The contour is still the square: one closed loop of its own area, nothing open, and
        // the guide's ends are no loose points.
        let closed = draft.closed_loops();
        assert!(!closed.open);
        assert_eq!(closed.loops.len(), 1);
        assert!((closed.loops[0].signed_area() - 0.01).abs() < 1e-12);
        assert_eq!(draft.loops().map(|loops| loops.len()), Ok(1));
        let finish = draft.finish().expect("the square still finishes");
        assert!((finish.regions.area() - 0.01).abs() < 1e-12);
        // The corners still meet two contour lines: the guide is not counted.
        for id in 0..4 {
            assert_eq!(draft.degree(id), 2);
        }
        // Turning it back into a contour line makes the crossings count.
        assert!(draft.set_construction(&[guide], &[], false));
        assert_eq!(draft.resolve_intersections().len(), 2);
    }

    #[test]
    fn a_construction_circle_is_invisible_to_the_contour() {
        let mut draft = SectionDraft::new("C".to_owned());
        square(&mut draft, 0.0, 0.1);
        draft.push_circle(DVec2::new(0.05, 0.05), 0.02);
        let hole = draft.circles().len() - 1;
        assert!(draft.set_construction(&[], &[hole], true));
        // Neither cut into the contour nor cut by it.
        assert!(draft.resolve_intersections().is_empty());
        assert_eq!(draft.circles().len(), 1);
        let closed = draft.closed_loops();
        assert_eq!(closed.loops.len(), 1);
        assert!(!closed.open);
        assert!(draft.circles()[hole].construction);

        // A draft of construction geometry alone has no contour to finish, and holds nothing
        // open.
        let mut only = SectionDraft::new("D".to_owned());
        only.push_construction_edge(DVec2::ZERO, DVec2::new(0.1, 0.0), None);
        assert_eq!(only.loops(), Err(DraftError::Nothing));
        assert!(!only.closed_loops().open);
    }

    #[test]
    fn construction_objects_are_the_constraint_curves_of_the_tessellation() {
        let mut draft = SectionDraft::new("C".to_owned());
        draft.push_line(DVec2::ZERO, DVec2::new(0.1, 0.0));
        draft.push_circle(DVec2::new(0.05, 0.05), 0.01);
        assert!(draft.construction_edges().is_empty());
        assert!(draft.set_construction(&[0], &[0], true));
        let edges = draft.construction_edges();
        assert_eq!(edges.len(), 3, "one line and the two halves of the circle");
        assert_eq!(edges[0], Edge::line(DVec2::ZERO, DVec2::new(0.1, 0.0)));
        // The circle is two counter-clockwise half-turn arcs that meet end to end.
        let (first, second) = (edges[1], edges[2]);
        let arc = first.arc.expect("an arc");
        assert!(arc.ccw && (arc.radius - 0.01).abs() < 1e-12);
        assert!((arc.center - DVec2::new(0.05, 0.05)).length() < 1e-12);
        assert!(first.to.distance(second.from) < 1e-12);
        assert!(second.to.distance(first.from) < 1e-12);

        // A copied construction line stays construction, and so does an offset circle.
        let plan = draft.copy_plan(
            &[],
            &[0],
            &PlaneTransform::translation(DVec2::new(0.0, 0.1)),
        );
        assert_eq!(plan.lines.len(), 1);
        assert!(plan.lines[0].construction);
        let centre = draft.circles()[0].center;
        let offset = draft
            .offset_plan(&[centre], &[], 0.002)
            .expect("the circle offsets");
        assert!(offset.circles[0].construction);
        // Removing another line renumbers the survivors without losing the flag.
        draft.push_line(DVec2::new(0.0, 0.2), DVec2::new(0.1, 0.2));
        assert!(draft.remove(&BTreeSet::new(), &BTreeSet::from([1]), &BTreeSet::new()));
        assert!(draft.lines()[0].construction);
    }
}
