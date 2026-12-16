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

use std::collections::BTreeSet;

use bevy::math::DVec2;

use super::contour::{Loop, Outline};
use super::mesh::{MESH_CHORD, MeshError, MeshSummary, SectionMesh};
use super::region::{RegionError, Regions};
use super::tessellation::TessellationSettings;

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
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct DraftLine {
    /// Id of the point it starts at.
    pub(crate) start: usize,
    /// Id of the point it ends at.
    pub(crate) end: usize,
    /// The circle the edge runs on, or `None` for a straight edge.
    pub(crate) arc: Option<DraftArc>,
}

impl DraftLine {
    /// The straight edge from point `start` to point `end`.
    #[cfg(test)]
    pub(crate) fn new(start: usize, end: usize) -> Self {
        Self {
            start,
            end,
            arc: None,
        }
    }
}

/// One circle of the outline being drawn: its **centre point** and its radius.
///
/// Like a line, a circle never carries coordinates of its own: it names one point of the draft as
/// its centre, so the centre is a point like any other - it snaps under `snap node`, it is picked
/// and moved with the points, and moving it carries the circle along - and the circle is always
/// a closed loop of its own, built from two half-turn arcs.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct DraftCircle {
    /// Id of the point the circle is centred on.
    pub(crate) center: usize,
    /// Radius of the circle, in metres.
    pub(crate) radius: f64,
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
    /// The line that closes the chain: from the last point drawn back to its open start.
    Line {
        /// Where the closing line starts, in the section plane (SI metres).
        start: DVec2,
        /// The open start it closes onto.
        end: DVec2,
    },
    /// Every point of the outline meets two lines: the contour is closed already.
    AlreadyClosed,
    /// Nothing to close: no chain, a single line, or a junction where no single contour starts.
    Nothing,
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

/// Two points are the same when they are within a nanometre of each other.
///
/// The draft keeps its points in metres; a value that went through a typed millimetre coordinate
/// can move the last bit, and a line drawn onto a point a fraction of a nanometre away still meets
/// it, so the draft resolves a point by this tolerance and never stores two of them.
const SAME_POINT: f64 = 1e-9;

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
        if start.distance(end) <= 1e-12 {
            return None;
        }
        let start = self.push_point(start);
        let end = self.push_point(end);
        if start == end {
            return None;
        }
        let line = DraftLine { start, end, arc };
        self.lines.push(line);
        Some(line)
    }

    /// Appends the circle centred at `center` with `radius`, placing (or reusing) its centre point.
    ///
    /// Answers the circle, or `None` when the radius is not a positive length - or when the draft
    /// already holds the same circle (same centre point, same radius), which keeps a double
    /// placement from stacking two identical loops.
    pub(crate) fn push_circle(&mut self, center: DVec2, radius: f64) -> Option<DraftCircle> {
        if !radius.is_finite() || radius <= 0.0 {
            return None;
        }
        let center = self.push_point(center);
        if self
            .circles
            .iter()
            .any(|circle| circle.center == center && (circle.radius - radius).abs() <= SAME_POINT)
        {
            return None;
        }
        let circle = DraftCircle { center, radius };
        self.circles.push(circle);
        Some(circle)
    }

    /// The point two lines of the draft share, if they meet at one.
    ///
    /// The corner of a fillet or a chamfer: two lines that end at one point of the draft. Lines
    /// that do not meet at a point of the draft have no corner - the draft never crosses lines
    /// without a point, and a fillet cuts at the point the two lines really share.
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
            self.remove(&BTreeSet::from([corner.point]), &BTreeSet::new());
        }
    }

    /// Every point of the draft, in the order it was created.
    pub(crate) fn endpoints(&self) -> impl Iterator<Item = DVec2> + '_ {
        self.points.iter().copied()
    }

    /// Translates the points `points` by `by`, in the section plane; answers whether one moved.
    ///
    /// A point a line runs through carries the line with it - the endpoints *are* the geometry - so
    /// moving the ends of a line moves the line. An **arc edge** follows its own ends: both carried
    /// by the same move take the arc's centre along, and an arc whose one end stayed behind has no
    /// circle to run on any more, so the edge becomes the straight chord between its ends (which
    /// keeps the contour closed and valid). An index the draft does not hold is ignored.
    pub(crate) fn move_points(&mut self, points: &[usize], by: DVec2) -> bool {
        let mut moved = false;
        for id in points {
            if let Some(point) = self.points.get_mut(*id) {
                *point += by;
                moved = true;
            }
        }
        if moved {
            let set: BTreeSet<usize> = points.iter().copied().collect();
            for line in &mut self.lines {
                let Some(arc) = line.arc else {
                    continue;
                };
                match (set.contains(&line.start), set.contains(&line.end)) {
                    (true, true) => {
                        line.arc = Some(DraftArc {
                            center: arc.center + by,
                            ..arc
                        });
                    }
                    (true, false) | (false, true) => line.arc = None,
                    (false, false) => {}
                }
            }
        }
        moved
    }

    /// Removes the points `points` and the lines `lines` (draft indices) from the draft; answers
    /// whether anything went.
    ///
    /// A line a removed point meets goes with the point - a line has no end that is not a point of
    /// the draft - and so does every circle **centred** on a removed point. The ids are indices,
    /// so the survivors keep their order and are numbered afresh: every kept line and circle names
    /// the new ids of its ends and its centre. A kept arc edge keeps its circle, which does not
    /// depend on the ids. Ids the draft does not hold are ignored.
    pub(crate) fn remove(&mut self, points: &BTreeSet<usize>, lines: &BTreeSet<usize>) -> bool {
        let mut point_id = vec![usize::MAX; self.points.len()];
        let mut kept_points = Vec::with_capacity(self.points.len());
        for (old, point) in self.points.iter().enumerate() {
            if !points.contains(&old) {
                point_id[old] = kept_points.len();
                kept_points.push(*point);
            }
        }
        let mut kept_lines = Vec::with_capacity(self.lines.len());
        for (index, line) in self.lines.iter().enumerate() {
            let end_gone = point_id[line.start] == usize::MAX || point_id[line.end] == usize::MAX;
            if !lines.contains(&index) && !end_gone {
                kept_lines.push(DraftLine {
                    start: point_id[line.start],
                    end: point_id[line.end],
                    arc: line.arc,
                });
            }
        }
        let mut kept_circles = Vec::with_capacity(self.circles.len());
        for circle in &self.circles {
            if point_id[circle.center] == usize::MAX {
                continue;
            }
            kept_circles.push(DraftCircle {
                center: point_id[circle.center],
                radius: circle.radius,
            });
        }
        let changed = kept_points.len() != self.points.len()
            || kept_lines.len() != self.lines.len()
            || kept_circles.len() != self.circles.len();
        if changed {
            self.points = kept_points;
            self.lines = kept_lines;
            self.circles = kept_circles;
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

    /// The line that would close the contour, or why there is none.
    ///
    /// The walk starts at the last point drawn and goes **back** along the chain it belongs to:
    /// the point before it, then the one before that, while each meets two lines. The first point
    /// that meets **one** line is the open start, and the closing line runs from the last point to
    /// it. A contour that meets two lines everywhere is closed already, and a junction (three or
    /// more) is not a single contour, so neither is closed. A single line is not closed either:
    /// the line back would be the line itself.
    pub(crate) fn closing_line(&self) -> ContourClose {
        let Some(last) = self.lines.last() else {
            return ContourClose::Nothing;
        };
        if self.lines.len() < 2 {
            return ContourClose::Nothing;
        }
        for line in self.lines.iter().rev() {
            match self.degree(line.start) {
                1 => {
                    return ContourClose::Line {
                        start: self.points[last.end],
                        end: self.points[line.start],
                    };
                }
                2 => continue,
                // A junction, or a point the walk cannot leave: no single contour to close.
                _ => return ContourClose::Nothing,
            }
        }
        ContourClose::AlreadyClosed
    }

    /// How many drawn lines meet the point with id `point`.
    pub(crate) fn degree(&self, point: usize) -> usize {
        self.lines
            .iter()
            .filter(|line| line.start == point || line.end == point)
            .count()
    }

    /// How many drawn lines meet every point, in [`Self::points`] order.
    ///
    /// This is what the editor paints its open-point rings from: a point fewer than two lines meet
    /// is not part of the outline yet.
    pub(crate) fn degrees(&self) -> Vec<usize> {
        let mut degrees = vec![0; self.points.len()];
        for line in &self.lines {
            degrees[line.start] += 1;
            degrees[line.end] += 1;
        }
        degrees
    }

    /// The loops the draft has closed so far, with anything still open left out.
    ///
    /// Every line that cannot lie on a closed loop is **peeled away**: a line with a free end
    /// (a point one line meets) comes off first, repeatedly, so a closed rectangle with a
    /// dangling line attached keeps both its loop and its lines; a point met by more than two
    /// lines is a junction and the lines through it are not one contour, so they come off too
    /// and the peel repeats. What is left has every point met by exactly two lines and walks
    /// into loops - the same walk [`Self::loops`] does, with the same "a loop needs three
    /// lines" rule. Every **circle** is a closed loop of its own and is always included; its
    /// centre is a point of the draft but never a vertex of the contour, so a centre no line
    /// uses is not an open end. `open` reports whether anything was left out (or whether a
    /// point no line uses and no circle is centred on is still in the draft).
    pub(crate) fn closed_loops(&self) -> ClosedLoops {
        let mut open = self
            .degrees()
            .iter()
            .enumerate()
            .any(|(point, &degree)| self.is_open_point(point, degree));
        let mut active = vec![true; self.lines.len()];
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
            if !walked || corners.len() < 3 {
                // A two-line loop walks out and back and encloses nothing: not a contour.
                open = true;
                continue;
            }
            loops.push(loop_from(&self.points, &corners, &walked_edges));
        }
        for circle in &self.circles {
            loops.push(Self::circle_loop(
                self.circle_center(*circle),
                circle.radius,
            ));
        }
        ClosedLoops { loops, open }
    }

    /// Whether the point with id `point` leaves the outline open, given how many **lines** meet it.
    ///
    /// A free end (one line) is open, a corner (two lines) is not, and a junction (three or more)
    /// is not one contour so it is open too - but a point no line uses is closed when a circle is
    /// centred on it: the centre is a point of the draft, never a vertex of the contour.
    pub(crate) fn is_open_point(&self, point: usize, degree: usize) -> bool {
        degree != 2 && !(degree == 0 && self.is_circle_center(point))
    }

    /// Whether the point with id `point` is drawn with an open-point ring, given how many lines
    /// meet it.
    ///
    /// The editor rings a free end and a loose point - never a junction, and never a circle's
    /// centre that no line uses.
    pub(crate) fn rings_open(&self, point: usize, degree: usize) -> bool {
        degree == 1 || (degree == 0 && !self.is_circle_center(point))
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
    /// point with no line joins none, a junction three - and a loop needs three lines, because a
    /// two-line loop walks out and back. A circle's centre no line uses is not a loose point: the
    /// centre is not a vertex of the contour, the circle is a closed loop by itself. The loops are
    /// found by walking the unused line at each point, so the order the lines were drawn in does
    /// not matter.
    ///
    /// # Errors
    ///
    /// [`DraftError`] naming what stands between the drawn lines and a section.
    pub(crate) fn loops(&self) -> Result<Vec<Loop>, DraftError> {
        if self.lines.is_empty() && self.circles.is_empty() {
            return Err(DraftError::Nothing);
        }
        let points = &self.points;
        let edges: Vec<(usize, usize)> = self
            .lines
            .iter()
            .map(|line| (line.start, line.end))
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
        if degree
            .iter()
            .enumerate()
            .any(|(point, &count)| count == 0 && !self.is_circle_center(point))
        {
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
                let line = self.lines[current];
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
            if corners.len() < 3 {
                return Err(DraftError::TooFewEdges);
            }
            loops.push(loop_from(points, &corners, &walked_edges));
        }
        for circle in &self.circles {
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
    /// junction, or a loop of fewer than three lines.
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
    /// A loop of one or two lines: it walks out and back and encloses nothing.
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
        assert!(!draft.remove(&BTreeSet::new(), &BTreeSet::new()));
        assert!(!draft.remove(&BTreeSet::from([99]), &BTreeSet::from([99])));
        assert_eq!(draft.points().len(), 6);

        // Removing corner 1 takes the two lines through it with it: the triangle's third line
        // survives, renumbered, and the circle and the free line follow their points.
        assert!(draft.remove(&BTreeSet::from([1]), &BTreeSet::new()));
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
        assert!(draft.remove(&BTreeSet::new(), &BTreeSet::from([1])));
        assert_eq!(draft.lines(), [DraftLine::new(1, 0)]);
        assert_eq!(draft.points().len(), 5);

        // Removing the circle's centre takes the circle with it.
        assert!(draft.remove(&BTreeSet::from([2]), &BTreeSet::new()));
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
    fn a_move_carries_an_arc_with_both_its_ends_and_straightens_it_with_one() {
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

        // One end left behind has no circle to run on: the edge is the straight chord between its
        // ends, which keeps the contour closed and valid.
        assert!(draft.move_points(&ids[..1], DVec2::new(0.0, -0.01)));
        assert!(
            draft.lines()[3].arc.is_none(),
            "the half-moved arc is straight"
        );
        assert!(!draft.closed_loops().open);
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
}
