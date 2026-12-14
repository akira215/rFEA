//! The triangulated interior of a section: the mesh the stress computation runs on.
//!
//! The mesh is **derived** from the outline, like the properties: it is never stored in the file,
//! and the solver recomputes (or caches) it from the section's geometry. Each solid part of
//! [`Regions`] becomes triangles of its material - outline minus holes - so a hole is empty in the
//! mesh and an island inside it is meshed again.
//!
//! The triangles are `f64` vertices in the section plane and counter-clockwise index triples: the
//! shape a plane-stress or a Saint-Venant torsion computation on the section needs, with
//! [`SectionMesh::boundary_edges`] naming the outline for the boundary conditions of the latter.
//!
//! Holes are cut by **bridges**: each hole is spliced into its outline by a segment that touches
//! neither the outline nor another hole, which turns the region into one simple polygon that the
//! shared ear clipper (`crate::model::triangulate`) triangulates.

use bevy::math::DVec2;

use super::region::{Region, Regions};
use crate::model::triangulate::{self, TriangulateError};

/// How far a chord of an arc may stand off the circle it samples, in metres.
pub(crate) const MESH_CHORD: f64 = 5e-5;

/// What one solid part contributed to the mesh.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct RegionInfo {
    /// The area the part's triangles cover, in square metres.
    pub(crate) area: f64,
    /// How many holes were cut out of it.
    pub(crate) holes: usize,
}

/// One triangulated section: the material of its parts, in the section plane.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct SectionMesh {
    /// The vertices, in metres, in the section plane.
    pub(crate) vertices: Vec<DVec2>,
    /// The triangles, as counter-clockwise index triples.
    pub(crate) triangles: Vec<[u32; 3]>,
    /// One entry per solid part, in the order the parts were drawn.
    pub(crate) regions: Vec<RegionInfo>,
}

/// Why the inside of a section could not be meshed.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub(crate) enum MeshError {
    /// The triangulation refused the region, which means its rings cross themselves.
    #[error("{0}")]
    Triangulate(#[from] TriangulateError),
    /// The region encloses no area at all.
    #[error("the contour encloses no area")]
    NoArea,
}

/// The console's read-out of one mesh: what was found and how much material it is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct MeshSummary {
    /// The solid parts found.
    pub(crate) outlines: usize,
    /// The holes cut out of them.
    pub(crate) holes: usize,
    /// The triangles of the whole mesh.
    pub(crate) triangles: usize,
    /// The material's area, in square metres.
    pub(crate) area: f64,
}

impl MeshSummary {
    /// The line the console prints, e.g. `finished: 1 outline, 1 hole, 8 triangles, A 1 cm2`.
    pub(crate) fn text(&self) -> String {
        format!(
            "finished: {}, {}, {}, A {} cm2",
            plural(self.outlines, "outline"),
            plural(self.holes, "hole"),
            plural(self.triangles, "triangle"),
            crate::model::units::format_number((self.area * 1e4 * 1e3).round() / 1e3)
        )
    }
}

/// `count` of `word`, with the plural spelled out: `1 hole`, `2 holes`.
fn plural(count: usize, word: &str) -> String {
    if count == 1 {
        format!("{count} {word}")
    } else {
        format!("{count} {word}s")
    }
}

impl SectionMesh {
    /// Triangulates the material of `regions`, sampling arcs with `chord`.
    ///
    /// # Errors
    ///
    /// [`MeshError`] when a region cannot be triangulated or encloses no area. An arc's chords
    /// are the only approximation: a section of straight edges - one drawn in the editor - is
    /// meshed exactly.
    pub(crate) fn of(regions: &Regions, chord: f64) -> Result<Self, MeshError> {
        let mut mesh = Self::default();
        for region in &regions.regions {
            let first = mesh.triangles.len();
            mesh.add_region(region, chord)?;
            let area: f64 = mesh.triangles[first..]
                .iter()
                .map(|&[a, b, c]| triangle_area(&mesh.vertices, a, b, c))
                .sum();
            mesh.regions.push(RegionInfo {
                area,
                holes: region.holes.len(),
            });
        }
        if mesh.triangles.is_empty() {
            return Err(MeshError::NoArea);
        }
        Ok(mesh)
    }

    /// Adds one solid part: its outline with every hole bridged into it, then clipped.
    fn add_region(&mut self, region: &Region, chord: f64) -> Result<(), MeshError> {
        // The region's own points: the outline first, then each hole, as the ring indexes them.
        let mut points = region.outer.polyline(chord);
        let mut ring: Vec<usize> = (0..points.len()).collect();
        let mut holes: Vec<Vec<usize>> = Vec::new();
        for hole in &region.holes {
            let start = points.len();
            points.extend(hole.polyline(chord));
            holes.push((start..points.len()).collect());
        }
        // The rightmost hole first: its bridge leaves towards the outline's own right side.
        holes.sort_by(|a, b| rightmost(&points, b).total_cmp(&rightmost(&points, a)));
        for hole in &holes {
            if !bridge(&mut points, &mut ring, hole) {
                return Err(MeshError::Triangulate(TriangulateError::SelfIntersecting));
            }
        }
        let triangles = triangulate::ear_clip_ring(&points, ring)?;
        if triangles.is_empty() {
            return Err(MeshError::NoArea);
        }
        let offset = self.vertices.len() as u32;
        self.vertices.extend(&points);
        self.triangles.extend(
            triangles
                .iter()
                .map(|[a, b, c]| [a + offset, b + offset, c + offset]),
        );
        Ok(())
    }

    /// The area the triangles cover, in square metres.
    pub(crate) fn area(&self) -> f64 {
        self.triangles
            .iter()
            .map(|&[a, b, c]| triangle_area(&self.vertices, a, b, c))
            .sum()
    }

    /// Whether `point` lies in the material.
    ///
    /// The tests read it today; the stress phase will answer the same question on the sections it
    /// solves.
    #[cfg(test)]
    pub(crate) fn contains(&self, point: DVec2) -> bool {
        let eps = triangulate::tolerance(&self.vertices);
        self.triangles.iter().any(|&[a, b, c]| {
            triangulate::point_in_triangle(
                point,
                self.vertices[a as usize],
                self.vertices[b as usize],
                self.vertices[c as usize],
                eps,
            )
        })
    }

    /// The edges of the material's boundary: the ones no second triangle shares.
    ///
    /// This is what a stress computation imposes its boundary condition on - the outline and the
    /// holes of the section. A **bridge** is not part of it: the two sides of the slit a hole was
    /// spliced in by are the same segment at two vertex indices, and they meet in the material, so
    /// a pair of coincident single-use edges is interior too. The tests read it today; the stress
    /// phase will use it for the `φ = 0` boundary.
    #[cfg(test)]
    pub(crate) fn boundary_edges(&self) -> Vec<[u32; 2]> {
        let mut seen: std::collections::BTreeMap<(u32, u32), usize> =
            std::collections::BTreeMap::new();
        for &[a, b, c] in &self.triangles {
            for (from, to) in [(a, b), (b, c), (c, a)] {
                *seen.entry((from.min(to), from.max(to))).or_default() += 1;
            }
        }
        let singles: Vec<[u32; 2]> = seen
            .into_iter()
            .filter(|(_, count)| *count == 1)
            .map(|(edge, _)| [edge.0, edge.1])
            .collect();
        let eps = triangulate::length_tolerance(&self.vertices);
        let coincident = |left: [u32; 2], right: [u32; 2]| {
            let (a, b) = (
                self.vertices[left[0] as usize],
                self.vertices[left[1] as usize],
            );
            let (c, d) = (
                self.vertices[right[0] as usize],
                self.vertices[right[1] as usize],
            );
            (a.distance(c) <= eps && b.distance(d) <= eps)
                || (a.distance(d) <= eps && b.distance(c) <= eps)
        };
        singles
            .iter()
            .enumerate()
            .filter(|(index, edge)| {
                !singles
                    .iter()
                    .enumerate()
                    .any(|(other, candidate)| other != *index && coincident(**edge, *candidate))
            })
            .map(|(_, edge)| *edge)
            .collect()
    }

    /// The console's read-out of the mesh.
    pub(crate) fn summary(&self) -> MeshSummary {
        MeshSummary {
            outlines: self.regions.len(),
            holes: self.regions.iter().map(|region| region.holes).sum(),
            triangles: self.triangles.len(),
            area: self.area(),
        }
    }
}

/// The area of one triangle of `points`, in square metres.
fn triangle_area(points: &[DVec2], a: u32, b: u32, c: u32) -> f64 {
    triangulate::cross(points[a as usize], points[b as usize], points[c as usize]).abs() / 2.0
}

/// The largest `x` a hole reaches.
fn rightmost(points: &[DVec2], hole: &[usize]) -> f64 {
    hole.iter()
        .map(|&index| points[index].x)
        .fold(f64::NEG_INFINITY, f64::max)
}

/// Splices the hole `hole` into `ring` with a bridge that touches nothing, answering whether one
/// was found.
///
/// The hole's rightmost vertex is bridged to the nearest ring vertex it can **see**: the segment
/// between them crosses neither the ring nor the hole and passes through no other vertex, so the
/// polygon stays simple. The splice walks the hole and comes back along the bridge, the two ends
/// being copies of the points, so the ring never visits one index twice.
fn bridge(points: &mut Vec<DVec2>, ring: &mut Vec<usize>, hole: &[usize]) -> bool {
    let Some(start) = (0..hole.len()).max_by(|&a, &b| {
        points[hole[a]]
            .x
            .total_cmp(&points[hole[b]].x)
            .then_with(|| points[hole[a]].y.total_cmp(&points[hole[b]].y))
    }) else {
        return false;
    };
    let from = points[hole[start]];
    let eps = triangulate::length_tolerance(points);
    let hole_edges: Vec<(DVec2, DVec2)> = (0..hole.len())
        .map(|index| (points[hole[index]], points[hole[(index + 1) % hole.len()]]))
        .collect();
    let Some(position) = (0..ring.len())
        .filter(|&at| visible(points, ring, &hole_edges, ring[at], from, eps))
        .min_by(|&a, &b| {
            points[ring[a]]
                .distance(from)
                .total_cmp(&points[ring[b]].distance(from))
        })
    else {
        return false;
    };
    let target = ring[position];
    let walk: Vec<usize> = (0..hole.len())
        .map(|step| hole[(start + step) % hole.len()])
        .collect();
    let first = points[walk[0]];
    let last = points[target];
    let close = points.len() as u32;
    points.push(first);
    let back = points.len() as u32;
    points.push(last);
    let mut spliced: Vec<usize> = ring[..=position].to_vec();
    spliced.extend(&walk);
    spliced.push(close as usize);
    spliced.push(back as usize);
    spliced.extend_from_slice(&ring[position + 1..]);
    *ring = spliced;
    true
}

/// Whether the hole at `from` can be bridged to the ring's `vertex` without touching anything.
fn visible(
    points: &[DVec2],
    ring: &[usize],
    hole_edges: &[(DVec2, DVec2)],
    vertex: usize,
    from: DVec2,
    eps: f64,
) -> bool {
    let target = points[vertex];
    let count = ring.len();
    for (index, &a) in ring.iter().enumerate() {
        let b = ring[(index + 1) % count];
        // The two edges of the ring that end on `vertex` share the bridge's own end.
        if a == vertex || b == vertex {
            continue;
        }
        if triangulate::segments_intersect(target, from, points[a], points[b], eps) {
            return false;
        }
    }
    // The hole's own edges: the two that meet `from` touch the bridge's own end, the rest may
    // not - the hole is not in the ring yet, so its edges are checked separately.
    for &(a, b) in hole_edges {
        if a.distance(from) <= eps || b.distance(from) <= eps {
            continue;
        }
        if triangulate::segments_intersect(target, from, a, b, eps) {
            return false;
        }
    }
    // A ring vertex lying on the bridge would pinch the slit shut.
    !ring
        .iter()
        .any(|&other| other != vertex && triangulate::on_segment(points[other], target, from, eps))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::section::contour::{Loop, Outline};

    /// A square from `low` to `high`, wound counter-clockwise or clockwise.
    fn square(low: f64, high: f64, ccw: bool) -> Loop {
        let corners = if ccw {
            [
                DVec2::new(low, low),
                DVec2::new(high, low),
                DVec2::new(high, high),
                DVec2::new(low, high),
            ]
        } else {
            [
                DVec2::new(low, low),
                DVec2::new(low, high),
                DVec2::new(high, high),
                DVec2::new(high, low),
            ]
        };
        let mut outline = Outline::new(corners[0]);
        for corner in &corners[1..] {
            outline.line(*corner);
        }
        outline.line(corners[0]);
        outline.close().expect("the square closes")
    }

    /// The regions the loops describe.
    fn regions(loops: Vec<Loop>) -> Regions {
        Regions::of(loops).expect("the loops nest")
    }

    #[test]
    fn a_rectangle_is_two_triangles() {
        let mesh = SectionMesh::of(&regions(vec![square(0.0, 10.0, true)]), MESH_CHORD)
            .expect("the square meshes");
        assert_eq!(mesh.triangles.len(), 2);
        assert!((mesh.area() - 100.0).abs() < 1e-9);
        // The four sides of the rectangle are the boundary of the material.
        assert_eq!(mesh.boundary_edges().len(), 4);
        assert!(mesh.contains(DVec2::new(5.0, 5.0)));
        assert!(!mesh.contains(DVec2::new(11.0, 5.0)));
    }

    #[test]
    fn the_hole_is_empty_in_the_mesh() {
        let mesh = SectionMesh::of(
            &regions(vec![square(0.0, 10.0, true), square(2.0, 4.0, true)]),
            MESH_CHORD,
        )
        .expect("the ring meshes");
        assert!((mesh.area() - 96.0).abs() < 1e-9);
        assert!(mesh.contains(DVec2::new(1.0, 1.0)));
        assert!(!mesh.contains(DVec2::new(3.0, 3.0)), "the hole is empty");
        // Both the outline and the hole are boundary of the material: eight edges in all.
        assert_eq!(mesh.boundary_edges().len(), 8);
        let summary = mesh.summary();
        assert_eq!((summary.outlines, summary.holes), (1, 1));
        assert_eq!(summary.triangles, mesh.triangles.len());
        assert_eq!(
            summary.text(),
            "finished: 1 outline, 1 hole, 8 triangles, A 960000 cm2"
        );
    }

    #[test]
    fn an_island_is_meshed_again() {
        let mesh = SectionMesh::of(
            &regions(vec![
                square(0.0, 10.0, true),
                square(1.0, 9.0, true),
                square(3.0, 7.0, false),
            ]),
            MESH_CHORD,
        )
        .expect("the ring and the island mesh");
        assert!((mesh.area() - 52.0).abs() < 1e-9);
        assert_eq!(mesh.regions.len(), 2);
        assert!(mesh.contains(DVec2::new(5.0, 5.0)), "the island");
        assert!(!mesh.contains(DVec2::new(2.0, 5.0)), "the hole");
    }

    #[test]
    fn a_concave_outline_keeps_its_notch_empty() {
        // An L: (0,0) -> (10,0) -> (10,4) -> (4,4) -> (4,10) -> (0,10).
        let mut outline = Outline::new(DVec2::ZERO);
        for corner in [
            (10.0, 0.0),
            (10.0, 4.0),
            (4.0, 4.0),
            (4.0, 10.0),
            (0.0, 10.0),
        ] {
            outline.line(DVec2::new(corner.0, corner.1));
        }
        outline.line(DVec2::ZERO);
        let mesh = SectionMesh::of(
            &regions(vec![outline.close().expect("the L closes")]),
            MESH_CHORD,
        )
        .expect("the L meshes");
        assert!((mesh.area() - 64.0).abs() < 1e-9);
        assert!(!mesh.contains(DVec2::new(8.0, 8.0)), "the notch is empty");
        assert!(mesh.contains(DVec2::new(2.0, 2.0)));
    }

    #[test]
    fn a_hole_close_to_a_corner_still_bridges() {
        let mesh = SectionMesh::of(
            &regions(vec![square(0.0, 10.0, true), square(0.2, 1.5, true)]),
            MESH_CHORD,
        )
        .expect("a hole near the corner bridges");
        assert!((mesh.area() - (100.0 - 1.69)).abs() < 1e-9);
        assert!(!mesh.contains(DVec2::new(0.8, 0.8)));
        assert!(mesh.contains(DVec2::new(5.0, 5.0)));
    }
}
