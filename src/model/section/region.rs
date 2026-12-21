//! The inside of a set of closed contours: which loops are outlines and which are holes.
//!
//! A section drawn in the editor is a handful of closed loops whose order and winding the user
//! chose: the outer boundary may be drawn either way round, and a hole is just another loop that
//! happens to lie inside it. **Containment decides what is inside**, never the drawing order: a
//! loop is a hole when it sits inside an odd number of other loops, an outline when that number is
//! even - so a hole is recognised whichever way it was drawn, and an island inside a hole is a
//! second solid part.
//!
//! The answer is [`Regions`]: one [`Region`] per solid part - an outline wound counter-clockwise
//! and the holes cut out of it wound clockwise, the convention the rest of the section model
//! reads. `Contours` then keeps working for the properties (a clockwise hole subtracts from a
//! counter-clockwise outline in the closing-form integrals), and the mesh
//! (`super::mesh`) turns the material into the triangles the stress computation runs on.

use bevy::math::DVec2;

use super::contour::Loop;
use crate::model::triangulate;

/// How far apart two points may be and still count as one, in metres.
const TOUCH: f64 = 1e-9;

/// The chord tolerance the nesting tests sample arcs with, in metres.
const CHORD: f64 = 5e-5;

/// One solid part of a section: its outline and the holes cut out of it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Region {
    /// The outline of the part, wound counter-clockwise.
    pub(crate) outer: Loop,
    /// The holes cut out of it, wound clockwise.
    pub(crate) holes: Vec<Loop>,
}

impl Region {
    /// Whether `point` is in the material of the part: inside its outline and outside every hole.
    ///
    /// The rings are sampled at the nesting tolerance [`CHORD`], the same shape the rest of the
    /// inside tests read.
    pub(crate) fn contains(&self, point: DVec2) -> bool {
        inside(&self.outer.polyline(CHORD), point)
            && !self
                .holes
                .iter()
                .any(|hole| inside(&hole.polyline(CHORD), point))
    }
}

/// Everything the inside of a set of closed loops is made of.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct Regions {
    /// The solid parts, in the order their outlines were drawn.
    pub(crate) regions: Vec<Region>,
}

/// Why the loops do not describe a section's inside.
#[derive(Debug, thiserror::Error, PartialEq)]
pub(crate) enum RegionError {
    /// No loop, or one that encloses nothing.
    #[error("the contour encloses no area")]
    Empty,
    /// A loop crosses itself or another loop.
    #[error("the contour crosses itself")]
    SelfIntersecting,
    /// Two loops meet at a point or along an edge: the inside is ambiguous there.
    #[error("a hole touches its outline")]
    Touching,
    /// A value of the contour is not a finite number.
    #[error("the contour has a value that is not a finite number")]
    NotFinite,
}

/// What two loops do where they meet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Contact {
    /// They do not meet at all.
    None,
    /// They cross: an edge pair properly intersects.
    Cross,
    /// They touch without crossing: a vertex lies on the other loop.
    Touch,
}

impl Regions {
    /// The solid parts the loops describe.
    ///
    /// # Errors
    ///
    /// [`RegionError`] when a loop encloses nothing, when two loops cross or touch, or when a
    /// value is not finite; the inside of such a set is not well defined.
    pub(crate) fn of(loops: Vec<Loop>) -> Result<Self, RegionError> {
        if loops.is_empty() {
            return Err(RegionError::Empty);
        }
        // The boundaries, sampled once: every test below reads them many times.
        let rings: Vec<Vec<DVec2>> = loops.iter().map(|ring| ring.polyline(CHORD)).collect();
        for ring in &rings {
            if ring.len() < 3 {
                return Err(RegionError::Empty);
            }
            if !ring.iter().all(|point| point.is_finite()) {
                return Err(RegionError::NotFinite);
            }
            if triangulate::self_intersects(ring, TOUCH) {
                return Err(RegionError::SelfIntersecting);
            }
        }
        // Two loops of one section either stand apart or nest: a crossing has no inside, and a
        // touch is a pinch the mesher cannot bridge.
        for first in 0..rings.len() {
            for second in (first + 1)..rings.len() {
                match contact(&rings[first], &rings[second], TOUCH) {
                    Contact::Cross => return Err(RegionError::SelfIntersecting),
                    Contact::Touch => return Err(RegionError::Touching),
                    Contact::None => {}
                }
            }
        }
        // How many *other* loops contain each loop - the even-odd depth. A loop is tested by one of
        // its own corners: the loops neither cross nor touch, so a corner is inside another loop
        // exactly when the whole loop is.
        let depths: Vec<usize> = (0..rings.len())
            .map(|own| {
                let corner = rings[own][0];
                rings
                    .iter()
                    .enumerate()
                    .filter(|(other, ring)| *other != own && inside(ring, corner))
                    .count()
            })
            .collect();
        if !depths.iter().any(|depth| depth.is_multiple_of(2)) {
            return Err(RegionError::Empty);
        }

        // An even-depth loop is a solid part; an odd-depth loop is a hole of the loop that
        // contains it with the depth just below its own - its direct parent.
        let mut regions = Vec::new();
        for (index, ring) in loops.iter().enumerate() {
            if !depths[index].is_multiple_of(2) {
                continue;
            }
            let outer = oriented(ring, true);
            let holes = (0..loops.len())
                .filter(|&hole| {
                    !depths[hole].is_multiple_of(2)
                        && parent_of(&depths, &rings, hole) == Some(index)
                })
                .map(|hole| oriented(&loops[hole], false))
                .collect();
            regions.push(Region { outer, holes });
        }
        if regions.is_empty() {
            return Err(RegionError::Empty);
        }
        Ok(Self { regions })
    }

    /// The enclosed area, holes subtracted, in square metres - the **exact** area of the loops,
    /// arcs included.
    ///
    /// The tests compare it against the section records; the mesher no longer reads it, because
    /// its triangles cover the sampled chords, which stand off the arcs by the chord tolerance.
    #[cfg(test)]
    pub(crate) fn area(&self) -> f64 {
        self.regions
            .iter()
            .map(|region| {
                region.outer.signed_area() + region.holes.iter().map(Loop::signed_area).sum::<f64>()
            })
            .sum()
    }

    /// How many holes the section has, all parts together.
    ///
    /// The tests read it - the fill mesh no longer carries a per-part summary.
    #[cfg(test)]
    pub(crate) fn holes(&self) -> usize {
        self.regions.iter().map(|region| region.holes.len()).sum()
    }

    /// Whether `point` is in the material: inside an outline and outside every hole.
    ///
    /// The tests, the tessellation's local edits and the stress phase read it.
    pub(crate) fn contains(&self, point: DVec2) -> bool {
        self.regions.iter().any(|region| region.contains(point))
    }
}

/// `ring` wound the way it is asked for: counter-clockwise for an outline, clockwise for a hole.
fn oriented(ring: &Loop, ccw: bool) -> Loop {
    if ring.is_ccw() == ccw {
        ring.clone()
    } else {
        ring.reversed()
    }
}

/// Whether `point` is inside the ring `ring`, by the even-odd rule.
pub(crate) fn inside(ring: &[DVec2], point: DVec2) -> bool {
    let mut inside = false;
    let mut previous = ring.len() - 1;
    for (current, at) in ring.iter().enumerate() {
        let before = ring[previous];
        if (before.y > point.y) != (at.y > point.y) {
            let crossing = before.x + (point.y - before.y) / (at.y - before.y) * (at.x - before.x);
            if point.x < crossing {
                inside = !inside;
            }
        }
        previous = current;
    }
    inside
}

/// The outline that contains hole `hole` directly: the loop whose depth is one less.
fn parent_of(depths: &[usize], rings: &[Vec<DVec2>], hole: usize) -> Option<usize> {
    let corner = rings[hole][0];
    (0..rings.len()).find(|&parent| {
        parent != hole && depths[parent] + 1 == depths[hole] && inside(&rings[parent], corner)
    })
}

/// Whether the loops `a` and `b` cross each other or touch.
fn contact(a: &[DVec2], b: &[DVec2], eps: f64) -> Contact {
    let mut touch = false;
    for (a1, a2) in edges(a) {
        for (b1, b2) in edges(b) {
            if proper_cross(a1, a2, b1, b2) {
                return Contact::Cross;
            }
            if triangulate::segments_intersect(a1, a2, b1, b2, eps) {
                touch = true;
            }
        }
    }
    if touch { Contact::Touch } else { Contact::None }
}

/// Whether the segments `a`–`b` and `c`–`d` cross properly, i.e. at an interior point of both.
fn proper_cross(a: DVec2, b: DVec2, c: DVec2, d: DVec2) -> bool {
    let ab_c = triangulate::cross(a, b, c);
    let ab_d = triangulate::cross(a, b, d);
    let cd_a = triangulate::cross(c, d, a);
    let cd_b = triangulate::cross(c, d, b);
    // Strictly opposite sides of both lines: an end lying *on* the other segment (a zero cross)
    // is a touch, not a cross, and is reported as one.
    ab_c * ab_d < 0.0 && cd_a * cd_b < 0.0
}

/// The edges of the ring `ring`, the closing one included.
fn edges(ring: &[DVec2]) -> impl Iterator<Item = (DVec2, DVec2)> + '_ {
    (0..ring.len()).map(move |index| (ring[index], ring[(index + 1) % ring.len()]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::section::contour::{Outline, TOLERANCE};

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

    #[test]
    fn an_outline_and_its_hole_are_told_apart_by_containment() {
        // The hole is drawn counter-clockwise too - containment, not winding, says it is a hole.
        let regions = Regions::of(vec![square(0.0, 10.0, true), square(2.0, 4.0, true)])
            .expect("a square with a hole is a section");
        assert_eq!(regions.regions.len(), 1);
        assert_eq!(regions.holes(), 1);
        assert!((regions.area() - 96.0).abs() < 1e-9);
        // The outline is counter-clockwise and the hole clockwise, whatever was drawn.
        assert!(regions.regions[0].outer.is_ccw());
        assert!(!regions.regions[0].holes[0].is_ccw());
        // The material is the ring: a point beside the hole is in it, one in the hole is not.
        assert!(regions.contains(DVec2::new(1.0, 1.0)));
        assert!(!regions.contains(DVec2::new(3.0, 3.0)));
        assert!(!regions.contains(DVec2::new(11.0, 5.0)));
    }

    #[test]
    fn a_hole_drawn_clockwise_is_the_same_hole() {
        let drawn_cw = Regions::of(vec![square(0.0, 10.0, true), square(2.0, 4.0, false)]).unwrap();
        assert_eq!(drawn_cw.regions.len(), 1);
        assert_eq!(drawn_cw.holes(), 1);
        assert!((drawn_cw.area() - 96.0).abs() < 1e-9);
        assert!(!drawn_cw.regions[0].holes[0].is_ccw());
    }

    #[test]
    fn two_holes_are_both_cut_away() {
        let regions = Regions::of(vec![
            square(0.0, 10.0, true),
            square(1.0, 2.0, true),
            square(5.0, 7.0, false),
        ])
        .unwrap();
        assert_eq!(regions.regions.len(), 1);
        assert_eq!(regions.holes(), 2);
        assert!((regions.area() - 95.0).abs() < 1e-9);
        assert!(!regions.contains(DVec2::new(1.5, 1.5)));
        assert!(!regions.contains(DVec2::new(6.0, 6.0)));
        assert!(regions.contains(DVec2::new(3.0, 3.0)));
    }

    #[test]
    fn an_island_inside_a_hole_is_a_second_part() {
        // 0..10 outline, 1..9 hole, 3..7 island inside the hole.
        let regions = Regions::of(vec![
            square(0.0, 10.0, true),
            square(1.0, 9.0, true),
            square(3.0, 7.0, false),
        ])
        .unwrap();
        assert_eq!(regions.regions.len(), 2, "the ring and the island");
        assert_eq!(regions.holes(), 1);
        assert!((regions.area() - 52.0).abs() < 1e-9);
        assert!(regions.contains(DVec2::new(0.5, 5.0)), "the ring");
        assert!(regions.contains(DVec2::new(5.0, 5.0)), "the island");
        assert!(!regions.contains(DVec2::new(2.0, 5.0)), "the hole");
    }

    #[test]
    fn loops_that_cross_or_touch_are_refused() {
        // A hole that pokes out of the outline crosses it.
        assert_eq!(
            Regions::of(vec![square(0.0, 10.0, true), square(9.0, 11.0, true)]),
            Err(RegionError::SelfIntersecting)
        );
        // A hole whose corner meets the outline's corner touches it.
        assert_eq!(
            Regions::of(vec![square(0.0, 10.0, true), square(0.0, 2.0, false)]),
            Err(RegionError::Touching)
        );
        // A bow tie crosses itself.
        let mut bow = Outline::new(DVec2::ZERO);
        bow.line(DVec2::new(10.0, 10.0));
        bow.line(DVec2::new(10.0, 0.0));
        bow.line(DVec2::new(0.0, 10.0));
        bow.line(DVec2::ZERO);
        assert_eq!(
            Regions::of(vec![bow.close().expect("the bow closes")]),
            Err(RegionError::SelfIntersecting)
        );
        assert_eq!(Regions::of(Vec::new()), Err(RegionError::Empty));
    }

    #[test]
    fn the_contours_are_normalised_for_the_properties() {
        // Drawn the wrong way round: an outline drawn clockwise, a hole drawn counter-clockwise.
        let regions = Regions::of(vec![square(0.0, 10.0, false), square(2.0, 4.0, true)]).unwrap();
        let region = &regions.regions[0];
        // The stored loops are the ones the properties read: outline counter-clockwise first.
        assert!(region.outer.is_ccw());
        assert!(!region.holes[0].is_ccw());
        let contours = crate::model::section::contour::Contours::of(vec![
            region.outer.clone(),
            region.holes[0].clone(),
        ]);
        assert!(contours.validate(TOLERANCE).is_ok());
        assert!((contours.moments().area - regions.area()).abs() < 1e-9);
    }
}
