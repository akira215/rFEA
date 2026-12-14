//! A custom section being drawn in the section editor.
//!
//! The editor works in the beam's local **Y–Z plane** (Y horizontal, Z vertical, X along the
//! member) and the user draws straight lines only; the model stores SI metres, so the draft does
//! too and the editor converts at its own boundary (it works in millimetres).
//!
//! A draft is **transient**: it is not a model record and it is not on the undo history. It
//! becomes a section when the user saves it (`model section save`, a later phase), which turns
//! its lines into the same closed contours the parametric families build.

use bevy::math::DVec2;

use super::contour::{Loop, Outline};
use super::mesh::{MESH_CHORD, MeshError, MeshSummary, SectionMesh};
use super::region::{RegionError, Regions};

/// One straight line of the outline being drawn: the **two points** it runs between.
///
/// A line never carries its own coordinates - it names two ids of the draft's points - so two
/// lines that meet share one point instead of a pair of values a nanometre apart, and a point that
/// no line uses yet is still a point of the draft: the editor draws it, rings it as open, and the
/// next line can start or end on it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct DraftLine {
    /// Id of the point it starts at.
    pub(crate) start: usize,
    /// Id of the point it ends at.
    pub(crate) end: usize,
}

impl DraftLine {
    /// The line from point `start` to point `end`.
    pub(crate) fn new(start: usize, end: usize) -> Self {
        Self { start, end }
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

/// Two points are the same when they are within a nanometre of each other.
///
/// The draft keeps its points in metres; a value that went through a typed millimetre coordinate
/// can move the last bit, and a line drawn onto a point a fraction of a nanometre away still meets
/// it, so the draft resolves a point by this tolerance and never stores two of them.
const SAME_POINT: f64 = 1e-9;

/// The draft of a custom section: the name it will be saved under, the **points** placed in the
/// section plane so far, and the **lines** that run between them.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct SectionDraft {
    /// The unique name the draft was opened with.
    name: String,
    /// Every point of the draft, in the order it was created (SI metres).
    points: Vec<DVec2>,
    /// The straight lines, in the order they were drawn: each one names two points.
    lines: Vec<DraftLine>,
}

impl SectionDraft {
    /// An empty draft named `name` (already unique - the `section custom` line decided it).
    pub(crate) fn new(name: String) -> Self {
        Self {
            name,
            points: Vec::new(),
            lines: Vec::new(),
        }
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

    /// The two points `line` runs between.
    pub(crate) fn line_points(&self, line: DraftLine) -> (DVec2, DVec2) {
        (self.points[line.start], self.points[line.end])
    }

    /// Whether nothing has been drawn yet - not even a point.
    pub(crate) fn is_empty(&self) -> bool {
        self.points.is_empty()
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
        if start.distance(end) <= 1e-12 {
            return None;
        }
        let start = self.push_point(start);
        let end = self.push_point(end);
        if start == end {
            return None;
        }
        let line = DraftLine::new(start, end);
        self.lines.push(line);
        Some(line)
    }

    /// Every point of the draft, in the order it was created.
    pub(crate) fn endpoints(&self) -> impl Iterator<Item = DVec2> + '_ {
        self.points.iter().copied()
    }

    /// Translates the points `points` by `by`, in the section plane; answers whether one moved.
    ///
    /// A point a line runs through carries the line with it - the endpoints *are* the geometry - so
    /// moving the ends of a line moves the line. An index the draft does not hold is ignored.
    pub(crate) fn move_points(&mut self, points: &[usize], by: DVec2) -> bool {
        let mut moved = false;
        for id in points {
            if let Some(point) = self.points.get_mut(*id) {
                *point += by;
                moved = true;
            }
        }
        moved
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
    /// The 2D analogue of the 3D `snap middle`, which captures the midpoint of a member.
    pub(crate) fn nearest_middle(&self, point: DVec2, within: f64) -> Option<DVec2> {
        self.lines
            .iter()
            .map(|line| {
                let (start, end) = self.line_points(*line);
                (start + end) * 0.5
            })
            .map(|middle| (middle, middle.distance(point)))
            .filter(|(_, distance)| *distance <= within)
            .min_by(|(_, left), (_, right)| left.total_cmp(right))
            .map(|(middle, _)| middle)
    }

    /// The drawn line nearest to `point` within `within` metres, with the point of it closest to
    /// `point` - the 2D analogue of `snap beam`, which slides a point along a member.
    ///
    /// The closest point is the projection clamped to the two ends, so a line is captured along its
    /// whole length and never beyond one of its ends.
    pub(crate) fn nearest_segment(&self, point: DVec2, within: f64) -> Option<(DraftLine, DVec2)> {
        let mut best: Option<(f64, DraftLine, DVec2)> = None;
        for line in &self.lines {
            let (start, end) = self.line_points(*line);
            let (closest, distance) = closest_on_segment(start, end, point);
            if distance > within {
                continue;
            }
            if best.is_none_or(|(best_distance, ..)| distance < best_distance) {
                best = Some((distance, *line, closest));
            }
        }
        best.map(|(_, line, closest)| (line, closest))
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

    /// The drawn lines as closed loops, one per chain.
    ///
    /// Every point has to join exactly **two** lines - an open chain has an end joining one, a
    /// point with no line joins none, a junction three - and a loop needs three lines, because a
    /// two-line loop walks out and back. The loops are found by walking the unused line at each
    /// point, so the order the lines were drawn in does not matter.
    ///
    /// # Errors
    ///
    /// [`DraftError`] naming what stands between the drawn lines and a section.
    pub(crate) fn loops(&self) -> Result<Vec<Loop>, DraftError> {
        if self.lines.is_empty() {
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
        if degree.contains(&0) {
            return Err(DraftError::LoosePoint);
        }
        if degree.iter().any(|count| *count < 2) {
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
            let mut current = first;
            let mut from = start_point;
            loop {
                used[current] = true;
                let (a, b) = edges[current];
                let next = if a == from { b } else { a };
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
            loops.push(loop_from(points, &corners));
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
        // The triangles must cover exactly the material the regions describe. A chord
        // approximation of an arc falls a little short of its area; a triangulation that lost a
        // part would be far off, which is what this guards.
        debug_assert!(
            (mesh.area() - regions.area()).abs() <= 1e-3 * regions.area().max(1e-12),
            "the mesh ({}) does not cover the regions ({})",
            mesh.area(),
            regions.area()
        );
        Ok(Finish { regions, mesh })
    }
}

/// The closed loop through `corners`, as straight edges.
fn loop_from(points: &[DVec2], corners: &[usize]) -> Loop {
    let mut outline = Outline::new(points[corners[0]]);
    for &corner in &corners[1..] {
        outline.line(points[corner]);
    }
    outline.line(points[corners[0]]);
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
        let (line, closest) = draft
            .nearest_segment(DVec2::new(30.0, 4.0), 5.0)
            .expect("the line is within reach");
        assert_eq!(
            draft.line_points(line),
            (DVec2::ZERO, DVec2::new(100.0, 0.0))
        );
        assert_eq!(closest, DVec2::new(30.0, 0.0));

        // Past an end the capture stops on the end - a line has no length beyond it.
        let (_, closest) = draft
            .nearest_segment(DVec2::new(120.0, 2.0), 30.0)
            .expect("the end is within reach");
        assert_eq!(closest, DVec2::new(100.0, 0.0));

        // Too far is not captured at all.
        assert_eq!(draft.nearest_segment(DVec2::new(30.0, 9.0), 5.0), None);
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
}
