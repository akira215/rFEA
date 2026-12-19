//! The tessellation of a section: the quality mesh the finite element computation runs on.
//!
//! The existing [`super::mesh::SectionMesh`] is the coarse ear-clipped fan the canvas paints its
//! closed-contour highlight with; it has no quality control and no density input. The mesh built
//! here is the one a plane-stress or Saint-Venant torsion computation can discretise: a
//! **constrained Delaunay triangulation** of the material - the outline minus its holes - refined
//! until every interior angle it can control is above [`ANGLE_LIMIT_DEG`], with the element size
//! driven by a user-chosen target edge length and by local density sites the user places.
//!
//! The triangulation itself is `spade` (MIT OR Apache-2.0, exact predicates, a constrained
//! Delaunay triangulation with Ruppert-style refinement and outer/hole face exclusion). Everything
//! this module owns is the FEA-specific layer: the **size field** ([`TessellationSettings`]), the
//! boundary sampling at the local density, the interior seeding, the domain extraction and the
//! validation of a mesh read back from a file. Nothing spade-specific leaves this module.
//!
//! Coordinates are SI metres in the section plane (`Y` right, `Z` up), like the rest of the model.

use std::collections::HashMap;

use bevy::math::DVec2;
use spade::handles::FixedVertexHandle;
use spade::{
    AngleLimit, ConstrainedDelaunayTriangulation, Point2, RefinementParameters, Triangulation,
};

use super::contour::{Edge, Loop};
use super::mesh::MESH_CHORD;
use super::region::{Region, Regions, inside};
use crate::model::triangulate;

/// The smallest target edge length a mesh may be asked for, in metres (0.1 mm).
pub(crate) const MIN_SIZE: f64 = 1e-4;

/// The global target edge length a fresh draft starts with, in metres (5 mm).
pub(crate) const DEFAULT_SIZE: f64 = 5e-3;

/// The most vertices one tessellation may hold; a denser request is refused instead of hanging.
pub(crate) const MAX_VERTICES: usize = 20_000;

/// The interior angle the refinement aims to keep everywhere it can, in degrees.
///
/// Spade's notes put the practical ceiling around 30 degrees - above it every inserted point
/// creates more skinny triangles than it removes - so the limit stays comfortably below: at 25
/// degrees the refinement settles to a stable node count, while a target of 28 degrees already
/// makes it cascade (a denser input can come out with fewer nodes than a coarser one).
const ANGLE_LIMIT_DEG: f64 = 25.0;

/// Spacing of the interior seed cells, in multiples of the local target edge length.
///
/// Seeds are deliberately **sparser** than the target length: a cell of `1.5·h` across is filled
/// by the area-driven refinement in [`triangulate_region`], whose points are placed where the
/// triangles need them instead of on a lattice - that is what gives the mesh its unstructured,
/// refined look (the RDM7 pattern) rather than a regular grid of triangles.
const SEED_SPACING: f64 = 1.5;

/// How far a seed may be moved off its cell centre, as a fraction of the cell size.
///
/// A jittered seed breaks the lattice pattern the cell centres would otherwise leave in the
/// triangulation; the offset is a deterministic hash of the cell, so the same settings always
/// build the same mesh. Kept moderate - a light jitter reads as an unstructured mesh without
/// turning every triangle into a visibly skewed one.
const SEED_JITTER: f64 = 0.2;

/// Most passes of the local area-driven refinement before it is refused as unsettled.
const MAX_REFINE_PASSES: usize = 16;

/// Area of an equilateral triangle of edge one: `sqrt(3)/4`. A triangle's target area at the
/// local target edge length `h` is `TARGET_AREA_FACTOR * h * h`.
const TARGET_AREA_FACTOR: f64 = 0.433_012_701_892_219_3;

/// How far a size site's influence reaches, in multiples of its own target edge length.
const SITE_RADIUS_FACTOR: f64 = 4.0;

/// The fraction of the local target edge length one local refinement asks for.
const REFINE_FACTOR: f64 = 0.5;

/// Deepest subdivision a seed cell may take before it is emitted, whatever the size field says.
const MAX_SEED_DEPTH: u32 = 16;

/// How far inside the material an interior seed must sit, in our local target edge lengths.
const SEED_INSET: f64 = 0.3;

/// How far an interior seed must sit from a construction curve, in our local target edge lengths.
///
/// A construction curve is a constraint edge, and a mesh vertex closer than this to it becomes the
/// apex of a flat triangle whose base is a segment of the curve: with the seed this far off, the
/// base angles of those triangles stay above `atan(2 * CONSTRAINT_INSET)` = 35 degrees.
const CONSTRAINT_INSET: f64 = 0.35;

/// Distance two points of a sampled ring must be apart to count as two, in metres.
const RING_TOUCH: f64 = 1e-9;

/// One local-density point: the target edge length `size` at `at`, growing linearly back to the
/// global target edge length at `radius` from it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct SizeSite {
    /// Where the local density is anchored, in metres in the section plane.
    pub(crate) at: DVec2,
    /// The target edge length at `at`, in metres.
    pub(crate) size: f64,
    /// The distance from `at` at which the target edge length is the global one again, in metres.
    pub(crate) radius: f64,
}

/// How a section is tessellated: the global target edge length and the local density edits.
///
/// This is **user data** - saved with the draft and with a section - while [`Tessellation`] is
/// the mesh it produces.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct TessellationSettings {
    /// The global target edge length, in metres.
    pub(crate) size: f64,
    /// The local refinements the user placed, in the order they were added.
    pub(crate) sites: Vec<SizeSite>,
    /// The mesh vertices the user added or refined: the generator keeps them in the mesh.
    pub(crate) fixed: Vec<DVec2>,
}

impl Default for TessellationSettings {
    fn default() -> Self {
        Self::new(DEFAULT_SIZE)
    }
}

impl TessellationSettings {
    /// Settings with the global target edge length `size` (metres), clamped to its range, and no
    /// local refinement yet.
    pub(crate) fn new(size: f64) -> Self {
        Self {
            size: clamp_size(size),
            sites: Vec::new(),
            fixed: Vec::new(),
        }
    }

    /// Translates every density site and forced vertex by `by`, in metres: the settings travel with
    /// the section when the whole draft is moved (`section center cog`), so a mesh already built
    /// stays registered on the outline it belongs to. Sizes and radii stay as they are.
    pub(crate) fn translate(&mut self, by: DVec2) {
        for site in &mut self.sites {
            site.at += by;
        }
        for fixed in &mut self.fixed {
            *fixed += by;
        }
    }

    /// The target edge length the mesh aims for at `point`, in metres: the smallest of the global
    /// length and every site's linear ramp back to it.
    pub(crate) fn size_at(&self, point: DVec2) -> f64 {
        let global = clamp_size(self.size);
        let mut size = global;
        for site in &self.sites {
            let ramp = if site.radius > 0.0 {
                (site.at.distance(point) / site.radius).min(1.0)
            } else {
                1.0
            };
            let local = site.size + (global - site.size) * ramp;
            if local < size {
                size = local;
            }
        }
        clamp_size(size)
    }

    /// The smallest target edge length anywhere on the size field, in metres.
    pub(crate) fn min_size(&self) -> f64 {
        self.sites.iter().fold(clamp_size(self.size), |min, site| {
            min.min(clamp_size(site.size))
        })
    }

    /// Changes the global target edge length, in metres, clamped to its range.
    pub(crate) fn set_size(&mut self, size: f64) {
        self.size = clamp_size(size);
    }

    /// Increases the density at `at` (metres): anchors a size site there and forces the vertex to
    /// stay in the mesh. `size` is the target edge length asked for, or `None` for half of the
    /// length the field already gives at `at`. Answers the length the site was given, in metres.
    pub(crate) fn refine_node(&mut self, at: DVec2, size: Option<f64>) -> f64 {
        let size = self.local_size(at, size);
        self.place_site(at, size);
        self.force_vertex(at);
        size
    }

    /// Adds a node at `at` (metres): a forced interior vertex with its own size site, which is
    /// what densifies the region around it. Answers the target edge length the site was given.
    pub(crate) fn add_node(&mut self, at: DVec2, size: Option<f64>) -> f64 {
        let size = self.local_size(at, size);
        self.place_site(at, size);
        self.force_vertex(at);
        size
    }

    /// The target edge length a local edit at `at` asks for: `size` when given, else half of the
    /// length the field gives there, never below [`MIN_SIZE`] nor above the global length.
    fn local_size(&self, at: DVec2, size: Option<f64>) -> f64 {
        let current = self.size_at(at);
        let wanted = size.map_or(current * REFINE_FACTOR, clamp_size);
        clamp_size(wanted.min(clamp_size(self.size)).max(MIN_SIZE))
    }

    /// Anchors a size site of `size` at `at`, replacing the site already there (within a
    /// nanometre) instead of stacking a second one on the same point.
    fn place_site(&mut self, at: DVec2, size: f64) {
        let radius = SITE_RADIUS_FACTOR * size;
        if let Some(existing) = self
            .sites
            .iter_mut()
            .find(|site| site.at.distance(at) <= RING_TOUCH)
        {
            existing.size = size;
            existing.radius = radius;
            return;
        }
        self.sites.push(SizeSite { at, size, radius });
    }

    /// Forces `at` to be a vertex of the mesh, dropping a copy already there.
    fn force_vertex(&mut self, at: DVec2) {
        if !self
            .fixed
            .iter()
            .any(|fixed| fixed.distance(at) <= RING_TOUCH)
        {
            self.fixed.push(at);
        }
    }

    /// Drops the size site and the forced vertex nearest to `at` within `tolerance` metres,
    /// answering whether anything was removed.
    pub(crate) fn remove_node(&mut self, at: DVec2, tolerance: f64) -> bool {
        let mut removed = false;
        let nearest = |distances: Vec<(usize, f64)>| {
            distances
                .into_iter()
                .min_by(|(_, a), (_, b)| a.total_cmp(b))
                .map(|(index, _)| index)
        };
        let sites = nearest(
            self.sites
                .iter()
                .enumerate()
                .map(|(index, site)| (index, site.at.distance(at)))
                .filter(|(_, distance)| *distance <= tolerance)
                .collect(),
        );
        if let Some(index) = sites {
            self.sites.remove(index);
            removed = true;
        }
        let fixed = nearest(
            self.fixed
                .iter()
                .enumerate()
                .map(|(index, point)| (index, point.distance(at)))
                .filter(|(_, distance)| *distance <= tolerance)
                .collect(),
        );
        if let Some(index) = fixed {
            self.fixed.remove(index);
            removed = true;
        }
        removed
    }

    /// Drops the size sites and forced vertices that no longer lie in the material of `regions`
    /// (an outline edit moved the contour away from them).
    pub(crate) fn prune(&mut self, regions: &Regions) {
        let rings: Vec<Vec<Vec<DVec2>>> = regions
            .regions
            .iter()
            .map(|region| sampled_rings(region, MESH_CHORD))
            .collect();
        let kept = |point: DVec2| -> bool {
            rings.iter().any(|rings| {
                rings_contain(rings, point) || boundary_distance(rings, point) <= MIN_SIZE
            })
        };
        self.sites.retain(|site| kept(site.at));
        self.fixed.retain(|fixed| kept(*fixed));
    }
}

/// `size` pulled into the range a mesh can be generated for, in metres.
fn clamp_size(size: f64) -> f64 {
    if size.is_finite() {
        size.clamp(MIN_SIZE, f64::MAX)
    } else {
        DEFAULT_SIZE
    }
}

/// A tessellated section: the settings it was generated from and the mesh they produced.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct Tessellation {
    /// How the mesh is generated: the global target edge length and the local density edits.
    pub(crate) settings: TessellationSettings,
    /// The vertices, in metres, in the section plane.
    pub(crate) vertices: Vec<DVec2>,
    /// The triangles, as counter-clockwise index triples.
    pub(crate) triangles: Vec<[u32; 3]>,
}

/// The console's read-out of one tessellation: how many nodes and triangles it holds and how
/// well-shaped its worst triangle is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct TessellationSummary {
    /// The vertices of the mesh.
    pub(crate) nodes: usize,
    /// The triangles of the mesh.
    pub(crate) triangles: usize,
    /// The smallest interior angle of any triangle, in degrees.
    pub(crate) min_angle: f64,
}

impl TessellationSummary {
    /// The line the console prints, e.g. `mesh: 412 nodes, 780 triangles, min angle 24.6 deg`.
    pub(crate) fn text(&self) -> String {
        format!(
            "mesh: {} nodes, {} triangles, min angle {} deg",
            self.nodes,
            self.triangles,
            crate::model::units::format_number((self.min_angle * 10.0).round() / 10.0)
        )
    }
}

/// Why a section could not be tessellated, or why a stored mesh is not one.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub(crate) enum TessellationError {
    /// The contour encloses no area.
    #[error("the contour encloses no area")]
    NoArea,
    /// Two boundary segments cross, so the inside is not well defined.
    #[error("the contour crosses itself")]
    Crossing,
    /// The requested density would need more vertices than a mesh may hold.
    #[error("the mesh would exceed {limit} nodes - increase the size")]
    TooDense {
        /// The vertex limit of a tessellation ([`MAX_VERTICES`]).
        limit: usize,
    },
    /// The triangulation refused the boundary.
    #[error("the triangulation was refused: {reason}")]
    Triangulation {
        /// What the triangulator reported.
        reason: String,
    },
    /// The point asked for is not in the material of the section.
    #[error("the point is outside the section")]
    OutsideMaterial,
    /// No node of the mesh (or fixed vertex) is at the point asked for.
    #[error("no mesh node at that point")]
    NoNode,
    /// The mesh does not cover the material of the section.
    #[error("the mesh does not cover the section: {reason}")]
    Invalid {
        /// What is wrong with the mesh.
        reason: String,
    },
}

impl Tessellation {
    /// Triangulates the material of the closed loops of `contours` at the density `settings`
    /// describes: the outline minus its holes, the inside decided by containment.
    ///
    /// The tests build a stored outline's mesh through this door; the editor meshes the closed
    /// loops of a draft directly.
    ///
    /// # Errors
    ///
    /// [`TessellationError`] when the contours do not describe an inside (nothing enclosed, a
    /// crossing loop, a hole touching its outline) or [`Self::of`] refuses the mesh.
    #[cfg(test)]
    pub(crate) fn from_contours(
        contours: &super::contour::Contours,
        settings: &TessellationSettings,
    ) -> Result<Self, TessellationError> {
        let regions = Regions::of(contours.loops.clone()).map_err(|error| match error {
            super::region::RegionError::Empty => TessellationError::NoArea,
            super::region::RegionError::SelfIntersecting => TessellationError::Crossing,
            other => TessellationError::Invalid {
                reason: other.to_string(),
            },
        })?;
        Self::of(&regions, settings, &[])
    }

    /// Triangulates the material of `regions` at the density `settings` describes.
    ///
    /// Each solid part is meshed on its own: its outline and its holes become constraint edges,
    /// interior seeds fill the material at the local target edge length, and the constrained
    /// Delaunay triangulation is refined until the worst interior angle is above
    /// [`ANGLE_LIMIT_DEG`]. Faces outside the constraint rings - the exterior and the holes - are
    /// excluded from the refinement and dropped from the result, so only the filled area is
    /// meshed.
    ///
    /// `constraints` are the **construction** curves the mesh may never cross: they are sampled
    /// at the local target edge length and added to the triangulation as constraint edges before
    /// the refinement, splitting the boundary or one another where they meet. The refinement sees
    /// them as fixed edges - a point it would put too close to one is not inserted, the segment is
    /// split instead - so no triangle of the result crosses a construction curve and no flat
    /// sliver is left along one. A construction curve outside the material constrains only the
    /// faces that are dropped anyway.
    ///
    /// # Errors
    ///
    /// [`TessellationError`] when a part encloses no area, its boundary crosses itself, the
    /// requested density would exceed [`MAX_VERTICES`], the triangulator refuses the boundary, or
    /// the result does not cover the material.
    pub(crate) fn of(
        regions: &Regions,
        settings: &TessellationSettings,
        constraints: &[Edge],
    ) -> Result<Self, TessellationError> {
        if regions.regions.is_empty() {
            return Err(TessellationError::NoArea);
        }
        let settings = TessellationSettings {
            size: clamp_size(settings.size),
            sites: settings.sites.clone(),
            fixed: settings.fixed.clone(),
        };
        let mut mesh = Self {
            settings: settings.clone(),
            vertices: Vec::new(),
            triangles: Vec::new(),
        };
        for region in &regions.regions {
            mesh.add_region(region, &settings, constraints)?;
        }
        if mesh.triangles.is_empty() {
            return Err(TessellationError::NoArea);
        }
        Ok(mesh)
    }

    /// Adds one solid part to the mesh: its sampled rings as constraints, the construction curves
    /// sampled as chains, the interior seeds and the forced vertices, then the refined
    /// triangulation of its material.
    fn add_region(
        &mut self,
        region: &Region,
        settings: &TessellationSettings,
        constraints: &[Edge],
    ) -> Result<(), TessellationError> {
        let mut rings: Vec<Vec<DVec2>> = Vec::with_capacity(1 + region.holes.len());
        rings.push(sample_loop(&region.outer, settings));
        for hole in &region.holes {
            rings.push(sample_loop(hole, settings));
        }
        if rings.iter().any(|ring| ring.len() < 3) {
            return Err(TessellationError::NoArea);
        }
        let chains: Vec<Vec<DVec2>> = constraints
            .iter()
            .map(|edge| sample_edge(edge, settings))
            .collect();
        let mut points: Vec<DVec2> = Vec::new();
        let mut edges: Vec<[usize; 2]> = Vec::new();
        for ring in &rings {
            let start = points.len();
            points.extend(ring.iter().copied());
            let count = ring.len();
            for index in 0..count {
                edges.push([start + index, start + (index + 1) % count]);
            }
        }
        let budget = MAX_VERTICES.saturating_sub(self.vertices.len());
        seed_region(&rings, &chains, settings, &mut points, budget)?;
        force_vertices(&rings, settings, &mut points, budget)?;
        if points.len() > budget {
            return Err(TessellationError::TooDense {
                limit: MAX_VERTICES,
            });
        }
        let (local_vertices, local_triangles) =
            triangulate_region(&rings, &points, edges, settings, budget, &chains)?;
        let area: f64 = local_triangles
            .iter()
            .map(|&[a, b, c]| {
                triangulate::cross(
                    local_vertices[a as usize],
                    local_vertices[b as usize],
                    local_vertices[c as usize],
                )
                .abs()
                    / 2.0
            })
            .sum();
        let exact = region_exact_area(region);
        if exact <= 0.0 {
            return Err(TessellationError::NoArea);
        }
        let perimeter = region_perimeter(region);
        let allowance = (perimeter * MESH_CHORD * 2.0).max(exact * 1e-6);
        if (area - exact).abs() > allowance {
            return Err(TessellationError::Invalid {
                reason: format!("the triangles cover {area} m2 of {exact} m2"),
            });
        }
        let offset = self.vertices.len() as u32;
        self.vertices.extend(local_vertices);
        self.triangles.extend(
            local_triangles
                .into_iter()
                .map(|[a, b, c]| [a + offset, b + offset, c + offset]),
        );
        Ok(())
    }

    /// Checks that this mesh really covers the material of `regions`: finite vertices, in-range
    /// counter-clockwise triangles, every triangle inside the material and their area matching the
    /// section's.
    ///
    /// This is what a mesh read back from a project file is held to before it is accepted.
    ///
    /// # Errors
    ///
    /// [`TessellationError::NoArea`] while the mesh holds no triangle and
    /// [`TessellationError::Invalid`] naming what does not cover the section.
    pub(crate) fn validate(&self, regions: &Regions) -> Result<(), TessellationError> {
        if self.vertices.is_empty() || self.triangles.is_empty() {
            return Err(TessellationError::NoArea);
        }
        if self.vertices.len() > MAX_VERTICES {
            return Err(TessellationError::TooDense {
                limit: MAX_VERTICES,
            });
        }
        if self.vertices.iter().any(|point| !point.is_finite()) {
            return Err(TessellationError::Invalid {
                reason: "a vertex is not a finite point".to_owned(),
            });
        }
        let rings: Vec<Vec<Vec<DVec2>>> = regions
            .regions
            .iter()
            .map(|region| sampled_rings(region, MESH_CHORD))
            .collect();
        let count = self.vertices.len() as u32;
        let mut area = 0.0;
        for &[a, b, c] in &self.triangles {
            if a >= count || b >= count || c >= count || a == b || b == c || a == c {
                return Err(TessellationError::Invalid {
                    reason: "a triangle names a vertex the mesh does not hold".to_owned(),
                });
            }
            let (pa, pb, pc) = (
                self.vertices[a as usize],
                self.vertices[b as usize],
                self.vertices[c as usize],
            );
            let double = triangulate::cross(pa, pb, pc);
            if double <= 0.0 {
                return Err(TessellationError::Invalid {
                    reason: "a triangle is not counter-clockwise".to_owned(),
                });
            }
            let centroid = (pa + pb + pc) / 3.0;
            if !rings.iter().any(|rings| rings_contain(rings, centroid)) {
                return Err(TessellationError::Invalid {
                    reason: "a triangle lies outside the section".to_owned(),
                });
            }
            area += double / 2.0;
        }
        let exact: f64 = regions.regions.iter().map(region_exact_area).sum();
        let perimeter: f64 = regions.regions.iter().map(region_perimeter).sum();
        let allowance = (perimeter * MESH_CHORD * 4.0).max(exact * 1e-6);
        if (area - exact).abs() > allowance {
            return Err(TessellationError::Invalid {
                reason: format!("the triangles cover {area} m2 of {exact} m2"),
            });
        }
        Ok(())
    }

    /// The area the triangles cover, in square metres.
    #[cfg(test)]
    pub(crate) fn area(&self) -> f64 {
        self.triangles
            .iter()
            .map(|&[a, b, c]| {
                triangulate::cross(
                    self.vertices[a as usize],
                    self.vertices[b as usize],
                    self.vertices[c as usize],
                )
                .abs()
                    / 2.0
            })
            .sum()
    }

    /// The smallest interior angle of any triangle, in degrees.
    pub(crate) fn min_angle(&self) -> f64 {
        let mut min = f64::INFINITY;
        for &[a, b, c] in &self.triangles {
            let (pa, pb, pc) = (
                self.vertices[a as usize],
                self.vertices[b as usize],
                self.vertices[c as usize],
            );
            min = min
                .min(angle_at(pa, pb, pc))
                .min(angle_at(pb, pc, pa))
                .min(angle_at(pc, pa, pb));
        }
        if min.is_finite() { min } else { 0.0 }
    }

    /// The console's read-out of the mesh.
    pub(crate) fn summary(&self) -> TessellationSummary {
        TessellationSummary {
            nodes: self.vertices.len(),
            triangles: self.triangles.len(),
            min_angle: self.min_angle(),
        }
    }

    /// The edges of the material's boundary: the triangle edges no second triangle shares - the
    /// outline and the holes, which the stress phase imposes its boundary condition on.
    #[cfg(test)]
    pub(crate) fn boundary_edges(&self) -> Vec<[u32; 2]> {
        let mut seen: std::collections::BTreeMap<(u32, u32), usize> =
            std::collections::BTreeMap::new();
        for &[a, b, c] in &self.triangles {
            for (from, to) in [(a, b), (b, c), (c, a)] {
                *seen.entry((from.min(to), from.max(to))).or_default() += 1;
            }
        }
        seen.into_iter()
            .filter(|(_, count)| *count == 1)
            .map(|(edge, _)| [edge.0, edge.1])
            .collect()
    }
}

/// The boundary of `contour` sampled at the local target edge length of `settings`: straight
/// edges split so no segment is longer than the length the field gives there, arcs split for the
/// same spacing and never coarser than the sagitta `MESH_CHORD` allows. The contour's own corners
/// are the first point of each of its edges, kept exactly.
fn sample_loop(contour: &Loop, settings: &TessellationSettings) -> Vec<DVec2> {
    let mut points: Vec<DVec2> = Vec::new();
    for edge in &contour.edges {
        points.extend(sample_edge(edge, settings));
    }
    clean_ring(points)
}

/// One edge sampled at the local target edge length of `settings`: the straight edge split so no
/// segment is longer than the length the field gives there, the arc split for the same spacing
/// and never coarser than the sagitta `MESH_CHORD` allows. Both ends of the edge are the chain's
/// first and last point, kept exactly - so the next edge of a curve starts where this one ended
/// and no sliver is left between two samples.
fn sample_edge(edge: &Edge, settings: &TessellationSettings) -> Vec<DVec2> {
    let mut points: Vec<DVec2> = vec![edge.from];
    let midpoint = (edge.from + edge.to) * 0.5;
    let local = [edge.from, midpoint, edge.to]
        .iter()
        .map(|point| settings.size_at(*point))
        .fold(f64::INFINITY, f64::min);
    match edge.arc {
        None => {
            let length = edge.from.distance(edge.to);
            let steps = (length / local).ceil().clamp(1.0, 4096.0) as usize;
            for step in 1..steps {
                let fraction = step as f64 / steps as f64;
                points.push(edge.from + (edge.to - edge.from) * fraction);
            }
        }
        Some(arc) => {
            let (start, end) = arc.sweep(edge.from, edge.to);
            let sweep = (end - start).abs();
            let arc_length = arc.radius * sweep;
            let by_size = (arc_length / local).ceil().clamp(1.0, 4096.0) as usize;
            let by_chord = super::contour::arc_samples(arc.radius, sweep, MESH_CHORD);
            let steps = by_size.max(by_chord).max(1);
            for step in 1..steps {
                let angle = start + (end - start) * step as f64 / steps as f64;
                points.push(DVec2::new(
                    arc.center.x + arc.radius * angle.cos(),
                    arc.center.y + arc.radius * angle.sin(),
                ));
            }
        }
    }
    points.push(edge.to);
    clean_chain(points)
}

/// `points` without consecutive copies, keeping the first and the last point of the chain.
fn clean_chain(points: Vec<DVec2>) -> Vec<DVec2> {
    let mut chain: Vec<DVec2> = Vec::with_capacity(points.len());
    for point in points {
        if chain
            .last()
            .is_none_or(|last| last.distance(point) > RING_TOUCH)
        {
            chain.push(point);
        }
    }
    chain
}

/// `points` without consecutive copies and without a closing point that repeats the first, so the
/// ring names each corner once.
fn clean_ring(points: Vec<DVec2>) -> Vec<DVec2> {
    let mut ring: Vec<DVec2> = Vec::with_capacity(points.len());
    for point in points {
        if ring
            .last()
            .is_none_or(|last| last.distance(point) > RING_TOUCH)
        {
            ring.push(point);
        }
    }
    while ring.len() > 1 && ring[0].distance(ring[ring.len() - 1]) <= RING_TOUCH {
        ring.pop();
    }
    ring
}

/// Fills the material of `rings` with interior seeds on a lattice at the local target edge
/// length: cells of the global length are subdivided until the cell is about one local length
/// across, and a cell's centre becomes a seed when it sits inside the material and clear of its
/// boundary and of every construction curve of `chains`.
fn seed_region(
    rings: &[Vec<DVec2>],
    chains: &[Vec<DVec2>],
    settings: &TessellationSettings,
    points: &mut Vec<DVec2>,
    budget: usize,
) -> Result<(), TessellationError> {
    let mut min = DVec2::splat(f64::INFINITY);
    let mut max = DVec2::splat(f64::NEG_INFINITY);
    for point in rings.iter().flatten() {
        min = min.min(*point);
        max = max.max(*point);
    }
    let cell = clamp_size(settings.size);
    let width = (max.x - min.x).max(cell);
    let height = (max.y - min.y).max(cell);
    let columns = (width / cell).ceil().max(1.0);
    let rows = (height / cell).ceil().max(1.0);
    let cells = columns * rows;
    if !cells.is_finite() || cells > (MAX_VERTICES * 8) as f64 {
        return Err(TessellationError::TooDense {
            limit: MAX_VERTICES,
        });
    }
    let mut stack: Vec<(DVec2, f64, u32)> = Vec::with_capacity(cells as usize);
    for column in 0..columns as usize {
        for row in 0..rows as usize {
            let centre = DVec2::new(
                min.x + (column as f64 + 0.5) * cell,
                min.y + (row as f64 + 0.5) * cell,
            );
            stack.push((centre, cell, 0));
        }
    }
    while let Some((centre, size, depth)) = stack.pop() {
        let half = size * 0.5;
        let local = [
            centre,
            centre + DVec2::new(-half, -half),
            centre + DVec2::new(half, -half),
            centre + DVec2::new(half, half),
            centre + DVec2::new(-half, half),
        ]
        .iter()
        .map(|point| settings.size_at(*point))
        .fold(f64::INFINITY, f64::min);
        if size > SEED_SPACING * local && depth < MAX_SEED_DEPTH && size > MIN_SIZE {
            let quarter = size * 0.25;
            for (dx, dy) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
                stack.push((
                    centre + DVec2::new(dx * quarter, dy * quarter),
                    half,
                    depth + 1,
                ));
            }
            continue;
        }
        let inside = |point: DVec2| {
            rings_contain(rings, point)
                && boundary_distance(rings, point) > SEED_INSET * local
                && chains_distance(chains, point) > CONSTRAINT_INSET * local
        };
        // A jittered seed that lands outside the material or too close to its boundary falls back
        // to the cell centre, and a cell whose centre is out too is simply left empty.
        let seed = jittered(centre, size);
        let seed = if inside(seed) {
            seed
        } else if inside(centre) {
            centre
        } else {
            continue;
        };
        if points.len() >= budget {
            return Err(TessellationError::TooDense {
                limit: MAX_VERTICES,
            });
        }
        points.push(seed);
    }
    Ok(())
}

/// `centre` moved off its cell centre by a deterministic pseudo-random offset of up to
/// [`SEED_JITTER`] of `size`, so the interior seeds do not read as a lattice. The offset is a hash
/// of the cell's own coordinates, never the process's random state: the same settings must always
/// build the same mesh.
fn jittered(centre: DVec2, size: f64) -> DVec2 {
    let mut state =
        splitmix(centre.x.to_bits() ^ splitmix(centre.y.to_bits() ^ splitmix(size.to_bits())));
    let mut next = || {
        state = splitmix(state);
        (state >> 11) as f64 / (1u64 << 53) as f64
    };
    let dx = next() * 2.0 - 1.0;
    let dy = next() * 2.0 - 1.0;
    centre + DVec2::new(dx, dy) * (SEED_JITTER * size)
}

/// The splitmix64 mixing step: a bijective 64-bit hash, used to derive the seed jitter
/// deterministically.
fn splitmix(value: u64) -> u64 {
    let value = value.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let value = (value ^ (value >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    let value = (value ^ (value >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    value ^ (value >> 31)
}

/// Adds the forced vertices of `settings` that lie in the material and are not already a point of
/// the mesh.
fn force_vertices(
    rings: &[Vec<DVec2>],
    settings: &TessellationSettings,
    points: &mut Vec<DVec2>,
    budget: usize,
) -> Result<(), TessellationError> {
    for &at in &settings.fixed {
        if !rings_contain(rings, at) || boundary_distance(rings, at) <= RING_TOUCH {
            continue;
        }
        if points.iter().any(|point| point.distance(at) <= RING_TOUCH) {
            continue;
        }
        if points.len() >= budget {
            return Err(TessellationError::TooDense {
                limit: MAX_VERTICES,
            });
        }
        points.push(at);
    }
    Ok(())
}

/// Triangulates one region: the constrained Delaunay triangulation of `points` and `edges`,
/// refined at the density `settings` asks for, with the construction `chains` added as constraint
/// edges no triangle may cross, and the material faces returned counter-clockwise.
///
/// The chains are added *before* the refinement: every sampled segment becomes a constraint edge,
/// splitting a boundary ring or another curve it crosses (`add_constraint_and_split` inserts the
/// crossing vertex). The refinement then treats them as fixed edges - a Steiner point that would
/// encroach a segment is not inserted, the segment is split instead - so the faces along a
/// construction curve are refined like every other face and no flat sliver is left on it.
///
/// The material faces are selected by their centroid lying in the material rings, not by spade's
/// `excluded_faces`: spade decides outer/inner by crossing parity, so a closed construction loop
/// inside the material (a construction circle, say) would land on the excluded side and be dropped
/// from the refinement.
fn triangulate_region(
    rings: &[Vec<DVec2>],
    points: &[DVec2],
    edges: Vec<[usize; 2]>,
    settings: &TessellationSettings,
    budget: usize,
    chains: &[Vec<DVec2>],
) -> Result<(Vec<DVec2>, Vec<[u32; 3]>), TessellationError> {
    let vertices: Vec<Point2<f64>> = points.iter().map(|p| Point2::new(p.x, p.y)).collect();
    let mut conflict = false;
    let mut cdt =
        ConstrainedDelaunayTriangulation::<Point2<f64>>::try_bulk_load_cdt(vertices, edges, |_| {
            conflict = true
        })
        .map_err(|error| TessellationError::Triangulation {
            reason: error.to_string(),
        })?;
    if conflict {
        return Err(TessellationError::Crossing);
    }
    // The construction curves, added before the refinement: every sampled segment becomes a
    // constraint edge, splitting a boundary ring or another curve it crosses, so the refinement
    // sees the curve as a fixed edge and keeps its points clear of it.
    if !chains.is_empty() {
        insert_chains(&mut cdt, chains, settings, budget)?;
    }
    // Spade's outer-face peeling decides outer/inner by counting constraint crossings, so a
    // construction curve inside the material - a slit or a closed loop - flips that parity and
    // makes the refinement skip faces the material is made of. The curved case therefore refines
    // every face, and the outer/hole faces it also refines are dropped when the material faces are
    // picked by their centroid; a mesh without construction curves keeps the exclusion, so its
    // refinement never spends a vertex outside the material.
    let exclude_outer = chains.is_empty();
    let smallest = settings.min_size();
    // The lower area bound keeps the angle refinement from over-refining the densest regions, and
    // it stays tiny: a sliver between two nearby vertices covers far less than a target triangle,
    // and refinement has to be allowed to fix it (the upper bound is driven locally below, against
    // the size field at each triangle's centroid).
    let min_area = 0.001 * smallest * smallest;
    for pass in 0..=MAX_REFINE_PASSES {
        // Spade's refinement restores the angle bound on the current triangulation (and re-derives
        // the faces outside the constraint rings, kept out of it).
        let remaining = budget.saturating_sub(cdt.num_vertices());
        let parameters = RefinementParameters::<f64>::new()
            .exclude_outer_faces(exclude_outer)
            .with_angle_limit(AngleLimit::from_deg(ANGLE_LIMIT_DEG))
            .with_min_required_area(min_area)
            .with_max_additional_vertices(remaining);
        let result = cdt.refine(parameters);
        if !result.refinement_complete {
            return Err(TessellationError::TooDense {
                limit: MAX_VERTICES,
            });
        }
        // The area-driven pass: every face still larger than its own target area takes one new
        // point, placed where the mesh needs it - the circumcentre when it is safe, the centroid
        // otherwise - so the mesh reads as Delaunay refinement rather than as a lattice.
        let existing: Vec<DVec2> = cdt
            .vertices()
            .map(|vertex| {
                let point = vertex.position();
                DVec2::new(point.x, point.y)
            })
            .collect();
        let candidates = area_candidates(
            &cdt,
            rings,
            chains,
            settings,
            &existing,
            budget.saturating_sub(cdt.num_vertices()),
        );
        if candidates.is_empty() {
            break;
        }
        if pass == MAX_REFINE_PASSES {
            return Err(TessellationError::Invalid {
                reason: "the refinement did not settle".to_owned(),
            });
        }
        let before = cdt.num_vertices();
        for candidate in candidates {
            let point = Point2::new(candidate.x, candidate.y);
            cdt.insert(point)
                .map_err(|error| TessellationError::Triangulation {
                    reason: error.to_string(),
                })?;
        }
        if cdt.num_vertices() > budget {
            return Err(TessellationError::TooDense {
                limit: MAX_VERTICES,
            });
        }
        if cdt.num_vertices() == before {
            // Coincident candidates added nothing: the mesh is as refined as it will get.
            break;
        }
    }
    let mut index: HashMap<FixedVertexHandle, u32> = HashMap::new();
    let mut vertices_out: Vec<DVec2> = Vec::new();
    let mut triangles_out: Vec<[u32; 3]> = Vec::new();
    for face in cdt.inner_faces() {
        let handles = face.vertices();
        let positions = face.positions().map(|point| DVec2::new(point.x, point.y));
        let [pa, pb, pc] = positions;
        let left = triangulate::cross(pa, pb, pc);
        if left == 0.0 {
            continue;
        }
        // The mesh stores counter-clockwise triangles whatever order the face hands them out.
        let (handles, points) = if left < 0.0 {
            ([handles[0], handles[2], handles[1]], [pa, pc, pb])
        } else {
            (handles, [pa, pb, pc])
        };
        let centroid = (points[0] + points[1] + points[2]) / 3.0;
        if !rings_contain(rings, centroid) {
            // Exterior, hole or island-gap face: only the material is meshed.
            continue;
        }
        let mut corners = [0u32; 3];
        for (slot, (handle, point)) in corners.iter_mut().zip(handles.iter().zip(points)) {
            let next = vertices_out.len() as u32;
            let at = *index.entry(handle.fix()).or_insert_with(|| {
                vertices_out.push(point);
                next
            });
            *slot = at;
        }
        triangles_out.push(corners);
    }
    if triangles_out.is_empty() {
        return Err(TessellationError::NoArea);
    }
    Ok((vertices_out, triangles_out))
}

/// Distance two mesh points must be apart to count as two, in metres: a construction curve that
/// runs within this of an existing vertex is routed through that vertex, so a crossing never
/// leaves a duplicate node (and with it a zero-area triangle) behind.
const VERTEX_WELD: f64 = RING_TOUCH;

/// Adds the construction `chains` to `cdt` as constraint edges, before the refinement: every
/// sampled segment becomes a constraint edge, splitting a boundary ring or another curve it
/// crosses (`add_constraint_and_split` inserts the crossing vertex).
///
/// A segment that passes within [`VERTEX_WELD`] of an existing vertex (a boundary sample, a seed,
/// a node of another chain) is routed through that vertex: the crossing point spade would compute
/// for it differs from the vertex by a few units in the last place, and the duplicate node it
/// leaves makes a triangle of zero area.
///
/// # Errors
///
/// [`TessellationError::Triangulation`] when spade refuses an insertion, or
/// [`TessellationError::TooDense`] when the chains push the mesh past its vertex limit.
fn insert_chains(
    cdt: &mut ConstrainedDelaunayTriangulation<Point2<f64>>,
    chains: &[Vec<DVec2>],
    settings: &TessellationSettings,
    budget: usize,
) -> Result<(), TessellationError> {
    let mut grid = VertexGrid::new(clamp_size(settings.size));
    for vertex in cdt.vertices() {
        let point = vertex.position();
        grid.insert(vertex.fix(), DVec2::new(point.x, point.y));
    }
    for chain in chains {
        for pair in chain.windows(2) {
            let (from, to) = (pair[0], pair[1]);
            // The path this segment takes: its two ends, with every existing vertex it passes
            // within the weld of inserted in order along it.
            let mut path: Vec<DVec2> = Vec::new();
            path.push(from);
            for handle in grid.near_segment(cdt, from, to) {
                let point = cdt.vertex(handle).position();
                path.push(DVec2::new(point.x, point.y));
            }
            path.push(to);
            for window in path.windows(2) {
                let (start, end) = (window[0], window[1]);
                if start.distance(end) <= VERTEX_WELD {
                    continue;
                }
                let first = insert_vertex(cdt, &mut grid, start)?;
                let second = insert_vertex(cdt, &mut grid, end)?;
                if first == second {
                    continue;
                }
                let split = cdt
                    .add_constraint_and_split(first, second, |point| Point2::new(point.x, point.y));
                // The vertices spade created at the crossings join the grid too, so a later
                // segment passing near one snaps onto it.
                for edge in split {
                    let edge = cdt.directed_edge(edge);
                    for vertex in [edge.from(), edge.to()] {
                        let point = vertex.position();
                        grid.insert(vertex.fix(), DVec2::new(point.x, point.y));
                    }
                }
            }
        }
    }
    if cdt.num_vertices() > budget {
        return Err(TessellationError::TooDense {
            limit: MAX_VERTICES,
        });
    }
    Ok(())
}

/// Inserts `at` as a vertex of `cdt` - or finds the vertex already there - and files it in the
/// snapping `grid`.
///
/// # Errors
///
/// [`TessellationError::Triangulation`] when spade refuses the insertion.
fn insert_vertex(
    cdt: &mut ConstrainedDelaunayTriangulation<Point2<f64>>,
    grid: &mut VertexGrid,
    at: DVec2,
) -> Result<FixedVertexHandle, TessellationError> {
    let handle =
        cdt.insert(Point2::new(at.x, at.y))
            .map_err(|error| TessellationError::Triangulation {
                reason: error.to_string(),
            })?;
    let point = cdt.vertex(handle).position();
    grid.insert(handle, DVec2::new(point.x, point.y));
    Ok(handle)
}

/// A lattice hash of the vertices that already exist, so the vertices near one sampled segment of
/// a construction curve are found without scanning the whole triangulation: a cell is about the
/// target edge length across, so a segment that is one sample long touches only a few cells.
struct VertexGrid {
    /// The side of a cell, in metres.
    cell: f64,
    /// The handles held per cell, keyed by the cell's integer coordinates.
    cells: HashMap<(i64, i64), Vec<FixedVertexHandle>>,
}

impl VertexGrid {
    /// An empty grid with cells `cell` metres wide, never finer than [`MIN_SIZE`].
    fn new(cell: f64) -> Self {
        Self {
            cell: cell.max(MIN_SIZE),
            cells: HashMap::new(),
        }
    }

    /// The cell `at` belongs to.
    fn key(&self, at: DVec2) -> (i64, i64) {
        (
            (at.x / self.cell).floor() as i64,
            (at.y / self.cell).floor() as i64,
        )
    }

    /// Files `handle`, which sits at `at`.
    fn insert(&mut self, handle: FixedVertexHandle, at: DVec2) {
        self.cells.entry(self.key(at)).or_default().push(handle);
    }

    /// The vertices of `cdt` within [`VERTEX_WELD`] of the segment `from`-`to`, in order along it.
    fn near_segment(
        &self,
        cdt: &ConstrainedDelaunayTriangulation<Point2<f64>>,
        from: DVec2,
        to: DVec2,
    ) -> Vec<FixedVertexHandle> {
        let along = to - from;
        let length2 = along.length_squared();
        if length2 <= 0.0 {
            return Vec::new();
        }
        let pad = DVec2::splat(VERTEX_WELD);
        let (low, high) = (self.key(from.min(to) - pad), self.key(from.max(to) + pad));
        let mut found: Vec<(f64, FixedVertexHandle)> = Vec::new();
        for x in low.0..=high.0 {
            for y in low.1..=high.1 {
                let Some(handles) = self.cells.get(&(x, y)) else {
                    continue;
                };
                for &handle in handles {
                    let point = cdt.vertex(handle).position();
                    let at = DVec2::new(point.x, point.y);
                    if segment_distance(from, to, at) <= VERTEX_WELD {
                        let along_segment = (at - from).dot(along) / length2;
                        found.push((along_segment.clamp(0.0, 1.0), handle));
                    }
                }
            }
        }
        found.sort_by(|left, right| left.0.total_cmp(&right.0));
        found.into_iter().map(|(_, handle)| handle).collect()
    }
}

/// The points the local area-driven refinement wants to insert into `cdt`: one per material face
/// whose area is above the target area of its own size field - the circumcentre when it sits
/// inside the material and clear of the boundary and of the construction `chains`, the centroid
/// otherwise. Whether a face is material is decided by its centroid lying in the material rings,
/// never by spade's `excluded_faces` (which marks the inside of a closed construction loop as
/// outer). Candidates closer than a quarter of the local target length to an earlier one are
/// dropped, and no more are proposed than the vertex budget allows.
fn area_candidates(
    cdt: &ConstrainedDelaunayTriangulation<Point2<f64>>,
    rings: &[Vec<DVec2>],
    chains: &[Vec<DVec2>],
    settings: &TessellationSettings,
    existing: &[DVec2],
    budget: usize,
) -> Vec<DVec2> {
    let mut candidates: Vec<DVec2> = Vec::new();
    for face in cdt.inner_faces() {
        if candidates.len() >= budget {
            break;
        }
        let positions = face.positions().map(|point| DVec2::new(point.x, point.y));
        let [pa, pb, pc] = positions;
        let centroid = (pa + pb + pc) / 3.0;
        if !rings_contain(rings, centroid) {
            // Exterior, hole or island-gap face: only the material is refined.
            continue;
        }
        let area = triangulate::cross(pa, pb, pc).abs() / 2.0;
        let target = settings.size_at(centroid);
        if area <= TARGET_AREA_FACTOR * target * target {
            continue;
        }
        // A candidate too close to an existing vertex (or to an earlier candidate of this pass)
        // would only create a sliver; a candidate near the boundary or a construction curve could
        // land on a constraint edge. The circumcentre - the classical Delaunay-refinement choice,
        // which equalises the triangle's angles - keeps a wider margin; a face whose circumcircle
        // reaches too far falls back to its centroid, which is always inside the face.
        let crowded = |point: DVec2| {
            existing
                .iter()
                .any(|vertex| vertex.distance(point) <= 0.35 * target)
                || candidates
                    .iter()
                    .any(|other| other.distance(point) <= 0.25 * target)
        };
        let fits = |point: DVec2, margin: f64| {
            point.is_finite()
                && rings_contain(rings, point)
                && boundary_distance(rings, point) > margin
                && chains_distance(chains, point) > margin
                && !crowded(point)
        };
        let point = circumcentre(pa, pb, pc)
            .filter(|point| fits(*point, 0.5 * target))
            .or_else(|| fits(centroid, 0.2 * target).then_some(centroid));
        let Some(point) = point else {
            continue;
        };
        candidates.push(point);
    }
    candidates
}

/// The circumcentre of the triangle `a`, `b`, `c`, or `None` when its points are collinear.
fn circumcentre(a: DVec2, b: DVec2, c: DVec2) -> Option<DVec2> {
    let determinant = 2.0 * (a.x * (b.y - c.y) + b.x * (c.y - a.y) + c.x * (a.y - b.y));
    if !determinant.is_finite() || determinant.abs() <= f64::MIN_POSITIVE {
        return None;
    }
    let (a2, b2, c2) = (a.length_squared(), b.length_squared(), c.length_squared());
    Some(DVec2::new(
        (a2 * (b.y - c.y) + b2 * (c.y - a.y) + c2 * (a.y - b.y)) / determinant,
        (a2 * (c.x - b.x) + b2 * (a.x - c.x) + c2 * (b.x - a.x)) / determinant,
    ))
}

/// The rings of `region` sampled at the sagitta `chord`: the outline first, then every hole.
fn sampled_rings(region: &Region, chord: f64) -> Vec<Vec<DVec2>> {
    let mut rings = vec![region.outer.polyline(chord)];
    rings.extend(region.holes.iter().map(|hole| hole.polyline(chord)));
    rings
}

/// Whether `point` lies in the material `rings` bound: inside the outline and outside every hole.
/// The rings are sampled polylines in the section plane, the same shape the mesh triangulates.
fn rings_contain(rings: &[Vec<DVec2>], point: DVec2) -> bool {
    let Some((outer, holes)) = rings.split_first() else {
        return false;
    };
    inside(outer, point) && !holes.iter().any(|hole| inside(hole, point))
}

/// The distance from `point` to the nearest boundary segment of `rings`, in metres.
fn boundary_distance(rings: &[Vec<DVec2>], point: DVec2) -> f64 {
    let mut nearest = f64::INFINITY;
    for ring in rings {
        let count = ring.len();
        for index in 0..count {
            nearest = nearest.min(segment_distance(
                ring[index],
                ring[(index + 1) % count],
                point,
            ));
        }
    }
    nearest
}

/// The distance from `point` to the nearest segment of the construction `chains`, in metres;
/// infinite while there is no construction curve.
fn chains_distance(chains: &[Vec<DVec2>], point: DVec2) -> f64 {
    let mut nearest = f64::INFINITY;
    for chain in chains {
        for pair in chain.windows(2) {
            nearest = nearest.min(segment_distance(pair[0], pair[1], point));
        }
    }
    nearest
}

/// The distance from `point` to the segment `a`-`b`, in metres.
fn segment_distance(a: DVec2, b: DVec2, point: DVec2) -> f64 {
    let along = b - a;
    let length2 = along.length_squared();
    if length2 <= 0.0 {
        return point.distance(a);
    }
    let t = ((point - a).dot(along) / length2).clamp(0.0, 1.0);
    (a + along * t).distance(point)
}

/// The exact area of `region` in square metres, arcs included: the outline adds, the holes
/// subtract.
fn region_exact_area(region: &Region) -> f64 {
    region.outer.signed_area() + region.holes.iter().map(Loop::signed_area).sum::<f64>()
}

/// The exact perimeter of `region` in metres, arcs by their sweep.
fn region_perimeter(region: &Region) -> f64 {
    region.outer.perimeter() + region.holes.iter().map(Loop::perimeter).sum::<f64>()
}

/// The interior angle at `at` of the triangle `at`, `left`, `right`, in degrees.
fn angle_at(at: DVec2, left: DVec2, right: DVec2) -> f64 {
    let a = left - at;
    let b = right - at;
    let lengths = a.length() * b.length();
    if lengths <= 0.0 {
        return 0.0;
    }
    (a.dot(b) / lengths).clamp(-1.0, 1.0).acos().to_degrees()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::section::contour::Outline;

    /// A square from `low` to `high` on both axes, counter-clockwise.
    fn square(low: f64, high: f64) -> Loop {
        let mut outline = Outline::new(DVec2::new(low, low));
        outline.line(DVec2::new(high, low));
        outline.line(DVec2::new(high, high));
        outline.line(DVec2::new(low, high));
        outline.line(DVec2::new(low, low));
        outline.close().expect("the square closes")
    }

    /// The solid parts the loops describe.
    fn regions(loops: Vec<Loop>) -> Regions {
        Regions::of(loops).expect("the loops nest")
    }

    /// Whether `mesh` holds a vertex at `at`, within `tolerance` metres.
    fn has_vertex(mesh: &Tessellation, at: DVec2, tolerance: f64) -> bool {
        mesh.vertices
            .iter()
            .any(|point| point.distance(at) <= tolerance)
    }

    #[test]
    fn the_size_field_ramps_from_a_site_to_the_global_length() {
        let mut settings = TessellationSettings::new(0.02);
        assert_eq!(settings.size_at(DVec2::ZERO), 0.02);
        settings.refine_node(DVec2::new(0.01, 0.01), None);
        // Half the global length right at the site, gone at its radius (4 x that length).
        assert!((settings.size_at(DVec2::new(0.01, 0.01)) - 0.01).abs() < 1e-12);
        assert!((settings.size_at(DVec2::new(0.05, 0.01)) - 0.02).abs() < 1e-12);
        // Half way along the ramp the field is between the two.
        let middle = settings.size_at(DVec2::new(0.03, 0.01));
        assert!(middle > 0.01 && middle < 0.02, "{middle}");
        assert_eq!(settings.min_size(), 0.01);
    }

    #[test]
    fn a_square_is_meshed_into_good_triangles() {
        let regions = regions(vec![square(0.0, 0.1)]);
        let settings = TessellationSettings::new(0.02);
        let mesh = Tessellation::of(&regions, &settings, &[]).expect("the square meshes");
        assert!(mesh.validate(&regions).is_ok());
        assert!((mesh.area() - 0.01).abs() < 1e-9, "{}", mesh.area());
        assert!(mesh.min_angle() > 20.0, "{}", mesh.min_angle());
        assert!(mesh.triangles.len() > 2, "the density was applied");
        // Every corner of the square is a vertex of the mesh.
        for corner in [
            DVec2::new(0.0, 0.0),
            DVec2::new(0.1, 0.0),
            DVec2::new(0.1, 0.1),
            DVec2::new(0.0, 0.1),
        ] {
            assert!(
                has_vertex(&mesh, corner, 1e-9),
                "corner {corner:?} is missing"
            );
        }
        // The outline is the boundary of the mesh.
        assert!(mesh.boundary_edges().len() >= 4);
        let summary = mesh.summary();
        assert_eq!(summary.nodes, mesh.vertices.len());
        assert_eq!(summary.triangles, mesh.triangles.len());
        assert!(summary.text().starts_with("mesh: "), "{}", summary.text());
    }

    #[test]
    fn a_hole_is_empty_and_an_island_is_meshed_again() {
        // A 100 x 100 mm square with a 20 x 20 mm hole in the middle.
        let ring = regions(vec![square(0.0, 0.1), square(0.04, 0.06)]);
        let settings = TessellationSettings::new(0.01);
        let mesh = Tessellation::of(&ring, &settings, &[]).expect("the ring meshes");
        assert!(mesh.validate(&ring).is_ok());
        assert!(
            (mesh.area() - (0.01 - 0.0004)).abs() < 1e-9,
            "{}",
            mesh.area()
        );
        // The hole and the outline are both boundary: no triangle covers the hole.
        assert!(mesh.boundary_edges().len() >= 8);
        let hole_centre = DVec2::new(0.05, 0.05);
        for &[a, b, c] in &mesh.triangles {
            let centroid =
                (mesh.vertices[a as usize] + mesh.vertices[b as usize] + mesh.vertices[c as usize])
                    / 3.0;
            assert!(
                centroid.distance(hole_centre) > 0.009,
                "a triangle covers the hole"
            );
        }

        // An island inside the hole is a second solid part and is meshed again.
        let island = regions(vec![
            square(0.0, 0.1),
            square(0.02, 0.08),
            square(0.04, 0.06),
        ]);
        let mesh = Tessellation::of(&island, &settings, &[]).expect("the ring and the island mesh");
        assert!(mesh.validate(&island).is_ok());
        let expected = 0.01 - 0.0036 + 0.0004;
        assert!((mesh.area() - expected).abs() < 1e-9, "{}", mesh.area());
    }

    #[test]
    fn a_concave_outline_keeps_its_notch_empty() {
        // An L: (0,0) -> (100,0) -> (100,40) -> (40,40) -> (40,100) -> (0,100) mm.
        let mut outline = Outline::new(DVec2::ZERO);
        for corner in [
            (0.1, 0.0),
            (0.1, 0.04),
            (0.04, 0.04),
            (0.04, 0.1),
            (0.0, 0.1),
        ] {
            outline.line(DVec2::new(corner.0, corner.1));
        }
        outline.line(DVec2::ZERO);
        let regions = regions(vec![outline.close().expect("the L closes")]);
        let settings = TessellationSettings::new(0.02);
        let mesh = Tessellation::of(&regions, &settings, &[]).expect("the L meshes");
        assert!(mesh.validate(&regions).is_ok());
        assert!((mesh.area() - 0.0064).abs() < 1e-9, "{}", mesh.area());
        for point in &mesh.vertices {
            assert!(
                !(point.x > 0.041 && point.y > 0.041),
                "a vertex sits in the notch: {point:?}"
            );
        }
    }

    #[test]
    fn a_long_thin_rectangle_is_refined_instead_of_left_as_slivers() {
        // 200 x 20 mm with a 20 mm target: without interior points the Delaunay triangles would
        // be flat slivers along the long sides.
        let mut outline = Outline::new(DVec2::ZERO);
        outline.line(DVec2::new(0.2, 0.0));
        outline.line(DVec2::new(0.2, 0.02));
        outline.line(DVec2::new(0.0, 0.02));
        outline.line(DVec2::ZERO);
        let regions = regions(vec![outline.close().expect("the rectangle closes")]);
        let settings = TessellationSettings::new(0.02);
        let mesh = Tessellation::of(&regions, &settings, &[]).expect("the rectangle meshes");
        assert!(mesh.validate(&regions).is_ok());
        assert!((mesh.area() - 0.004).abs() < 1e-9, "{}", mesh.area());
        assert!(mesh.vertices.len() > 4, "interior points were seeded");
        assert!(mesh.min_angle() > 20.0, "{}", mesh.min_angle());
    }

    #[test]
    fn refining_a_node_densifies_its_neighbourhood_and_keeps_the_node() {
        let regions = regions(vec![square(0.0, 0.1)]);
        let mut settings = TessellationSettings::new(0.02);
        let first = Tessellation::of(&regions, &settings, &[]).expect("the square meshes");
        let centre = DVec2::new(0.05, 0.05);
        let size = settings.refine_node(centre, None);
        assert!((size - 0.01).abs() < 1e-12, "{size}");
        let refined =
            Tessellation::of(&regions, &settings, &[]).expect("the refined square meshes");
        assert!(refined.validate(&regions).is_ok());
        assert!(
            refined.vertices.len() > first.vertices.len(),
            "{} vs {}",
            refined.vertices.len(),
            first.vertices.len()
        );
        assert!(
            has_vertex(&refined, centre, 1e-9),
            "the refined node left the mesh"
        );
        assert!((refined.area() - 0.01).abs() < 1e-9);
        // A second refinement at the same node halves the local length again.
        let size = settings.refine_node(centre, None);
        assert!((size - 0.005).abs() < 1e-12, "{size}");
        assert_eq!(
            settings.sites.len(),
            1,
            "the site at the node is updated, not stacked"
        );
    }

    #[test]
    fn an_added_node_becomes_a_vertex_and_densifies_its_region() {
        let regions = regions(vec![square(0.0, 0.1)]);
        let mut settings = TessellationSettings::new(0.02);
        let first = Tessellation::of(&regions, &settings, &[]).expect("the square meshes");
        let at = DVec2::new(0.03, 0.07);
        let size = settings.add_node(at, None);
        assert_eq!(settings.size_at(at), size);
        let refined =
            Tessellation::of(&regions, &settings, &[]).expect("the square with a node meshes");
        assert!(refined.validate(&regions).is_ok());
        assert!(
            has_vertex(&refined, at, 1e-9),
            "the added node is not a vertex"
        );
        assert!(refined.vertices.len() > first.vertices.len());
        // The local length follows the site.
        let nearby = DVec2::new(at.x + 0.002, at.y);
        assert!(settings.size_at(nearby) < settings.size);
        // Removing the node drops both its site and its forced vertex.
        assert!(settings.remove_node(at, 1e-6));
        assert!(settings.sites.is_empty());
        assert!(settings.fixed.is_empty());
    }

    #[test]
    fn the_same_settings_always_build_the_same_mesh() {
        let regions = regions(vec![square(0.0, 0.1), square(0.03, 0.07)]);
        let mut settings = TessellationSettings::new(0.015);
        settings.refine_node(DVec2::new(0.08, 0.02), None);
        let first = Tessellation::of(&regions, &settings, &[]).expect("the ring meshes");
        let second = Tessellation::of(&regions, &settings, &[]).expect("the ring meshes again");
        assert_eq!(first, second);
    }

    #[test]
    fn an_impossibly_dense_request_is_refused() {
        let regions = regions(vec![square(0.0, 1.0)]);
        let settings = TessellationSettings::new(MIN_SIZE);
        assert!(matches!(
            Tessellation::of(&regions, &settings, &[]),
            Err(TessellationError::TooDense { .. })
        ));
    }

    #[test]
    fn a_stored_mesh_that_does_not_cover_the_section_is_refused() {
        let regions = regions(vec![square(0.0, 0.1)]);
        let settings = TessellationSettings::new(0.02);
        let mesh = Tessellation::of(&regions, &settings, &[]).expect("the square meshes");
        // A triangle wound the wrong way.
        let mut reversed = mesh.clone();
        reversed.triangles[0].swap(1, 2);
        assert!(matches!(
            reversed.validate(&regions),
            Err(TessellationError::Invalid { .. })
        ));
        // A triangle naming a vertex that does not exist.
        let mut dangling = mesh.clone();
        dangling.triangles.push([0, 1, 9999]);
        assert!(matches!(
            dangling.validate(&regions),
            Err(TessellationError::Invalid { .. })
        ));
        // An empty mesh is no mesh at all.
        let empty = Tessellation {
            settings,
            ..Tessellation::default()
        };
        assert_eq!(empty.validate(&regions), Err(TessellationError::NoArea));
    }

    #[test]
    fn pruning_drops_the_edits_that_left_the_material() {
        let regions = regions(vec![square(0.0, 0.1)]);
        let mut settings = TessellationSettings::new(0.02);
        settings.add_node(DVec2::new(0.05, 0.05), None);
        settings.add_node(DVec2::new(0.5, 0.5), None);
        assert_eq!(settings.sites.len(), 2);
        settings.prune(&regions);
        assert_eq!(settings.sites.len(), 1);
        assert_eq!(settings.fixed.len(), 1);
        assert!(settings.sites[0].at.distance(DVec2::new(0.05, 0.05)) < 1e-12);
    }

    #[test]
    fn the_mesh_is_unstructured_rather_than_a_lattice() {
        // A Delaunay triangulation of a square lattice has every edge at a multiple of 45 degrees;
        // the refined mesh must not: it should read as a Delaunay-refinement pattern (RDM7's look).
        let regions = regions(vec![square(0.0, 0.1)]);
        let settings = TessellationSettings::new(0.01);
        let mesh = Tessellation::of(&regions, &settings, &[]).expect("the square meshes");
        let mut edges: std::collections::BTreeSet<(u32, u32)> = std::collections::BTreeSet::new();
        for &[a, b, c] in &mesh.triangles {
            for (from, to) in [(a, b), (b, c), (c, a)] {
                edges.insert((from.min(to), from.max(to)));
            }
        }
        let mut total = 0usize;
        let mut aligned = 0usize;
        for (from, to) in edges {
            let along = mesh.vertices[to as usize] - mesh.vertices[from as usize];
            let angle = along.y.atan2(along.x);
            let step = std::f64::consts::FRAC_PI_4;
            let deviation = (angle - (angle / step).round() * step).abs();
            total += 1;
            if deviation <= 4.0_f64.to_radians() {
                aligned += 1;
            }
        }
        assert!(total > 50, "the mesh is too small to judge: {total} edges");
        let share = aligned as f64 / total as f64;
        assert!(
            share < 0.35,
            "the edges are too aligned to a lattice: {aligned} of {total} within 4 deg of a 45 deg step"
        );
    }

    #[test]
    fn the_local_size_field_densifies_its_region() {
        // A single local site must give visibly smaller triangles around it than far from it,
        // even with the sparse seeding and the refinement-driven interior.
        let regions = regions(vec![square(0.0, 0.2)]);
        let mut settings = TessellationSettings::new(0.02);
        let site = DVec2::new(0.03, 0.03);
        settings.refine_node(site, Some(0.004));
        let mesh = Tessellation::of(&regions, &settings, &[]).expect("the square meshes");
        assert!(mesh.validate(&regions).is_ok());
        assert!(mesh.min_angle() > 20.0, "{}", mesh.min_angle());
        // The mean longest edge of the triangles near the site against the far ones.
        let (mut near, mut near_count, mut far, mut far_count) = (0.0, 0.0, 0.0, 0.0);
        for &[a, b, c] in &mesh.triangles {
            let (pa, pb, pc) = (
                mesh.vertices[a as usize],
                mesh.vertices[b as usize],
                mesh.vertices[c as usize],
            );
            let centroid = (pa + pb + pc) / 3.0;
            let longest = pa.distance(pb).max(pb.distance(pc)).max(pc.distance(pa));
            let distance = centroid.distance(site);
            if distance <= 0.015 {
                near += longest;
                near_count += 1.0;
            } else if distance >= 0.09 {
                far += longest;
                far_count += 1.0;
            }
        }
        assert!(
            near_count > 0.0 && far_count > 0.0,
            "{near_count} / {far_count}"
        );
        let near_mean = near / near_count;
        let far_mean = far / far_count;
        assert!(
            near_mean * 1.6 < far_mean,
            "the site did not densify its region: near {near_mean} vs far {far_mean}"
        );
    }

    #[test]
    fn a_construction_line_is_a_constraint_the_triangles_never_cross() {
        let regions = regions(vec![square(0.0, 0.1)]);
        let settings = TessellationSettings::new(0.02);
        // A horizontal construction line through the middle, running past both sides of the
        // square: it crosses the boundary, which the constraint insertion splits the boundary
        // ring at.
        let guide = Edge::line(DVec2::new(-0.05, 0.05), DVec2::new(0.15, 0.05));
        let mesh = Tessellation::of(&regions, &settings, &[guide]).expect("the square meshes");
        assert!(mesh.validate(&regions).is_ok());
        assert!((mesh.area() - 0.01).abs() < 1e-9, "{}", mesh.area());
        assert!(mesh.min_angle() > 20.0, "{}", mesh.min_angle());
        // No triangle straddles the line: each one keeps all three corners on one side of it.
        for &[a, b, c] in &mesh.triangles {
            let ys = [
                mesh.vertices[a as usize].y,
                mesh.vertices[b as usize].y,
                mesh.vertices[c as usize].y,
            ];
            let below = ys.iter().filter(|y| **y < 0.05 - 1e-9).count();
            let above = ys.iter().filter(|y| **y > 0.05 + 1e-9).count();
            assert!(
                below == 0 || above == 0,
                "a triangle crosses the construction line: {ys:?}"
            );
        }
        // The line is covered by mesh edges: its ends on the boundary are vertices.
        for at in [DVec2::new(0.0, 0.05), DVec2::new(0.1, 0.05)] {
            assert!(has_vertex(&mesh, at, 1e-6), "{at:?} is not a mesh vertex");
        }

        // A construction line wholly outside the material changes nothing about the mesh.
        let outside = Edge::line(DVec2::new(-0.05, -0.02), DVec2::new(0.15, -0.02));
        let mesh = Tessellation::of(&regions, &settings, &[outside]).expect("the square meshes");
        assert!(mesh.validate(&regions).is_ok());
        assert!((mesh.area() - 0.01).abs() < 1e-9, "{}", mesh.area());
    }

    #[test]
    fn a_construction_circle_keeps_both_its_sides_meshed() {
        let regions = regions(vec![square(0.0, 0.1)]);
        let settings = TessellationSettings::new(0.02);
        let center = DVec2::new(0.05, 0.05);
        let radius = 0.025;
        let right = center + DVec2::new(radius, 0.0);
        let left = center - DVec2::new(radius, 0.0);
        // The two half-turn arcs a construction circle is sampled as.
        let circle = [
            Edge::arc(right, left, center, radius, true),
            Edge::arc(left, right, center, radius, true),
        ];
        let mesh = Tessellation::of(&regions, &settings, &circle).expect("the square meshes");
        assert!(mesh.validate(&regions).is_ok());
        assert!((mesh.area() - 0.01).abs() < 1e-9, "{}", mesh.area());
        assert!(mesh.min_angle() > 20.0, "{}", mesh.min_angle());
        // No triangle straddles the circle: each keeps all three corners inside it or outside it.
        let (mut inside_triangles, mut outside_triangles) = (0usize, 0usize);
        let mut longest_inside = 0.0_f64;
        for &[a, b, c] in &mesh.triangles {
            let corners = [
                mesh.vertices[a as usize],
                mesh.vertices[b as usize],
                mesh.vertices[c as usize],
            ];
            let inside = corners
                .iter()
                .filter(|point| point.distance(center) < radius - 1e-9)
                .count();
            let outside = corners
                .iter()
                .filter(|point| point.distance(center) > radius + 1e-9)
                .count();
            assert!(
                inside == 0 || outside == 0,
                "a triangle crosses the construction circle: {corners:?}"
            );
            let centroid = (corners[0] + corners[1] + corners[2]) / 3.0;
            if centroid.distance(center) < radius {
                inside_triangles += 1;
                longest_inside = longest_inside
                    .max(corners[0].distance(corners[1]))
                    .max(corners[1].distance(corners[2]))
                    .max(corners[2].distance(corners[0]));
            } else {
                outside_triangles += 1;
            }
        }
        assert!(inside_triangles > 0, "the circle's inside is not meshed");
        assert!(outside_triangles > 0, "the circle's outside is not meshed");
        // The disk inside the construction circle is refined at the target density, not merely
        // filled by its outline: spade's parity marks it as "outer", so the face selection has to
        // come from the material rings.
        assert!(
            longest_inside < 2.5 * settings.size,
            "the circle's inside is coarse: longest edge {longest_inside}"
        );
    }

    #[test]
    fn a_construction_line_at_any_offset_leaves_no_flat_triangle() {
        // A line carries constraint vertices at the target length; a seed or an existing vertex
        // landing next to it would be the apex of a flat triangle whose base is a segment of the
        // line. The offsets sweep the line between the seed rows, so some of them pass right next
        // to a seed.
        let regions = regions(vec![square(0.0, 0.1)]);
        let settings = TessellationSettings::new(0.02);
        for offset in [0.02, 0.0333, 0.05, 0.0717, 0.08] {
            let guide = Edge::line(DVec2::new(-0.05, offset), DVec2::new(0.15, offset));
            let mesh = Tessellation::of(&regions, &settings, &[guide]).expect("the square meshes");
            assert!(mesh.validate(&regions).is_ok(), "offset {offset}");
            assert!((mesh.area() - 0.01).abs() < 1e-9, "offset {offset}");
            assert!(
                mesh.min_angle() > 20.0,
                "offset {offset}: a flat triangle survived, min angle {}",
                mesh.min_angle()
            );
        }
    }

    #[test]
    fn a_construction_line_close_to_the_boundary_leaves_no_flat_triangle() {
        // The line runs a tenth of the target length from the bottom edge: the boundary samples
        // are the mesh vertices nearest to it.
        let regions = regions(vec![square(0.0, 0.1)]);
        let settings = TessellationSettings::new(0.02);
        let guide = Edge::line(DVec2::new(-0.05, 0.002), DVec2::new(0.15, 0.002));
        let mesh = Tessellation::of(&regions, &settings, &[guide]).expect("the square meshes");
        assert!(mesh.validate(&regions).is_ok());
        assert!((mesh.area() - 0.01).abs() < 1e-9, "{}", mesh.area());
        assert!(
            mesh.min_angle() > 20.0,
            "a flat triangle survived, min angle {}",
            mesh.min_angle()
        );
        // No triangle crosses the line.
        for &[a, b, c] in &mesh.triangles {
            let ys = [
                mesh.vertices[a as usize].y,
                mesh.vertices[b as usize].y,
                mesh.vertices[c as usize].y,
            ];
            let below = ys.iter().filter(|y| **y < 0.002 - 1e-9).count();
            let above = ys.iter().filter(|y| **y > 0.002 + 1e-9).count();
            assert!(
                below == 0 || above == 0,
                "a triangle crosses the construction line: {ys:?}"
            );
        }
    }
}
