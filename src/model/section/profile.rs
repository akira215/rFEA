//! A section as the 3D view extrudes it along a member.
//!
//! The 3D view draws a beam whose group names a section as that section **extruded** along the
//! member. What the extrusion needs is plain data: the boundary rings of every solid part - the
//! outline wound counter-clockwise and its holes clockwise, the way [`Regions`] reads them - and
//! the material triangulated, to close the two ends of the member with a cap. Both are derived
//! from the outline, never stored, exactly like the section's properties and its tessellation.
//!
//! The rings are sampled at [`MESH_CHORD`], the tolerance of the ear-clipped cap mesh, so an arc
//! reads as a round surface at any zoom while a profile of straight edges comes back exactly as
//! it was drawn.

use bevy::math::DVec2;

use super::Contours;
use super::mesh::{MESH_CHORD, SectionMesh};
use super::region::Regions;

/// One section's cross-section as the 3D view extrudes it.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct Profile {
    /// The boundary rings of every solid part, in the section plane (SI metres): a part's
    /// outline wound **counter-clockwise** first, then its holes wound **clockwise** - the
    /// winding is what tells the side walls of a hole to face its void.
    pub(crate) rings: Vec<Vec<DVec2>>,
    /// The material of the section, triangulated: the caps that close the two ends of a member.
    pub(crate) caps: SectionMesh,
}

impl Profile {
    /// The profile `contours` describe, or `None` when they do not describe an inside the caps
    /// can be triangulated from.
    ///
    /// A section the model holds always answers `Some`: [`super::Section::new`] measured its
    /// outline through the same regions already.
    pub(crate) fn of(contours: &Contours) -> Option<Self> {
        let regions = Regions::of(contours.loops.clone()).ok()?;
        let caps = SectionMesh::of(&regions, MESH_CHORD).ok()?;
        let rings = regions
            .regions
            .iter()
            .flat_map(|region| {
                std::iter::once(&region.outer)
                    .chain(region.holes.iter())
                    .map(|ring| ring.polyline(MESH_CHORD))
            })
            .collect();
        Some(Self { rings, caps })
    }

    /// The signed area of a ring: positive counter-clockwise, negative clockwise.
    #[cfg(test)]
    pub(crate) fn signed_area(ring: &[DVec2]) -> f64 {
        let mut twice = 0.0;
        for (index, point) in ring.iter().enumerate() {
            let next = ring[(index + 1) % ring.len()];
            twice += point.x * next.y - next.x * point.y;
        }
        twice * 0.5
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::section::contour::Outline;
    use crate::model::section::shapes::Dimensions;
    use crate::model::section::{Loop, Section, SectionId, Shape};

    /// A square from `low` to `high`, wound counter-clockwise in the section plane.
    fn square(low: f64, high: f64) -> Loop {
        let mut outline = Outline::new(DVec2::new(low, low));
        outline.line(DVec2::new(high, low));
        outline.line(DVec2::new(high, high));
        outline.line(DVec2::new(low, high));
        outline.line(DVec2::new(low, low));
        outline.close().expect("the square closes")
    }

    #[test]
    fn a_solid_section_is_one_counter_clockwise_ring() {
        let section = Section::new(
            SectionId::new(1),
            "Bar".to_owned(),
            Shape::Rect,
            Dimensions::of(Shape::Rect, [("h", 0.2), ("b", 0.1)]).expect("the dimensions fit"),
        )
        .expect("a rectangle is a section");
        let profile = section.profile().expect("a section has a profile");
        // One solid part: one outline, no hole.
        assert_eq!(profile.rings.len(), 1);
        assert!(Profile::signed_area(&profile.rings[0]) > 0.0);
        // Four corners, and caps that cover the section exactly: a straight-edged profile is
        // extruded and capped without any sampling at all.
        assert_eq!(profile.rings[0].len(), 4);
        assert!(
            (profile.caps.area() - section.properties.area).abs() < 1e-12 * section.properties.area,
            "the caps cover the section"
        );
    }

    #[test]
    fn a_hole_is_a_clockwise_ring_of_its_own() {
        let contours = Contours::of(vec![square(0.0, 0.1), square(0.02, 0.04)]);
        let section = Section::new_custom(
            SectionId::new(1),
            "Tube".to_owned(),
            contours,
            None,
            Vec::new(),
        )
        .expect("a square with a hole is a section");
        let profile = section.profile().expect("a section has a profile");
        assert_eq!(profile.rings.len(), 2, "the outline and its hole");
        // The outline reads counter-clockwise and the hole clockwise, whichever way they were
        // drawn: that winding is what turns the walls of the hole into the hole.
        assert!(Profile::signed_area(&profile.rings[0]) > 0.0);
        assert!(Profile::signed_area(&profile.rings[1]) < 0.0);
        // The caps are the material only: the outline less its hole.
        let expected = 0.1 * 0.1 - 0.02 * 0.02;
        assert!((profile.caps.area() - expected).abs() < 1e-12);
    }

    /// The twelve corners of an I-shaped outline of straight edges - two flanges joined by a web,
    /// the shape of the `heb` section of the test project, in metres.
    fn i_shape_loop() -> Loop {
        let corners = [
            (-0.019313, -0.039113999999999996),
            (0.034938000000000004, -0.039113999999999996),
            (0.034938000000000004, -0.029114),
            (0.017188, -0.029114),
            (0.017188, 0.029114),
            (0.034938000000000004, 0.029114),
            (0.034938000000000004, 0.039113999999999996),
            (-0.019313, 0.039113999999999996),
            (-0.019313, 0.029114),
            (0.007813, 0.029114),
            (0.007813, -0.029114),
            (-0.019313, -0.029114),
        ];
        let mut outline = Outline::new(DVec2::new(corners[0].0, corners[0].1));
        for (y, z) in &corners[1..] {
            outline.line(DVec2::new(*y, *z));
        }
        outline.line(DVec2::new(corners[0].0, corners[0].1));
        outline.close().expect("the outline closes")
    }

    #[test]
    fn an_i_shaped_outline_caps_its_whole_material() {
        let section = Section::new_custom(
            SectionId::new(1),
            "heb".to_owned(),
            Contours::of(vec![i_shape_loop()]),
            None,
            Vec::new(),
        )
        .expect("the I shape is a section");
        let profile = section.profile().expect("the I shape has a profile");
        assert_eq!(profile.rings.len(), 1, "one solid part");
        assert_eq!(profile.rings[0].len(), 12, "the straight outline verbatim");
        let exact = section.properties.area;
        assert!(
            (profile.caps.area() - exact).abs() < 1e-12 * exact,
            "the caps cover the I: {} vs {exact}",
            profile.caps.area()
        );
    }

    #[test]
    fn a_round_section_is_sampled_into_a_polygon_that_keeps_its_area() {
        let section = Section::new(
            SectionId::new(1),
            "Round".to_owned(),
            Shape::Round,
            Dimensions::of(Shape::Round, [("d", 0.1)]).expect("the dimensions fit"),
        )
        .expect("a round bar is a section");
        let profile = section.profile().expect("a section has a profile");
        assert_eq!(profile.rings.len(), 1);
        assert!(profile.rings[0].len() > 16, "the circle is sampled finely");
        // The caps cover the ring polygon **exactly**: both come from the same sampled outline.
        let polygon = Profile::signed_area(&profile.rings[0]);
        assert!((profile.caps.area() - polygon).abs() < 1e-12 * polygon);
        // Sampling at the chord tolerance stands off the circle by a hair: the polygon is the
        // exact area less the slivers of the chords, well under half a percent at 0.05 mm.
        let exact = section.properties.area;
        assert!(
            (profile.caps.area() - exact).abs() < 5e-3 * exact,
            "the polygon keeps {:.4} of the circle",
            profile.caps.area() / exact
        );
    }
}
