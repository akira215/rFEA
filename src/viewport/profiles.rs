//! The section of a beam's group, extruded along the member.
//!
//! A beam whose group names a section is drawn as that section **extruded** along the member:
//! the side walls follow the boundary rings of the profile and a cap closes each end. The
//! geometry lives in the member's **local frame** - `x` along the member, `y` its reference axis
//! (the line the orientation angle turns) and `z = x × y` - so the section's **Z** axis stands on
//! the member's local `z`: upright at a zero orientation, and turned with the member whenever its
//! ends or its orientation move.
//!
//! The mesh of a profile is **one metre long** and the member's length is the entity's `x` scale,
//! exactly like the unit cylinder a member's line is drawn with: one mesh per section serves every
//! member made of it, whatever their lengths, and one material - the group's colour and alpha -
//! paints both drawings of a member.

use std::collections::HashMap;

use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;

use crate::model::{Model, Profile, SectionId};

/// Length of the extruded mesh along the member's local `x`, in metres: the transform of the
/// entity scales it to the member.
const UNIT_LENGTH: f32 = 1.0;

/// One profile as the triangles of an extruded member.
#[derive(Debug, Clone, PartialEq, Default)]
struct Extrusion {
    /// The corners, in the member's local frame (metres): `x` runs along the member from `0` to
    /// [`UNIT_LENGTH`], `y` and `z` are the section plane.
    positions: Vec<[f32; 3]>,
    /// The triangles, wound counter-clockwise seen from outside the material.
    triangles: Vec<[u32; 3]>,
}

impl Extrusion {
    /// `profile` extruded along the member: the walls of every ring, then the two caps.
    fn of(profile: &Profile) -> Self {
        let mut extrusion = Self::default();
        extrusion.push_walls(profile);
        extrusion.push_caps(profile);
        extrusion
    }

    /// The side walls: one quad per edge of every ring.
    fn push_walls(&mut self, profile: &Profile) {
        for ring in &profile.rings {
            for (index, from) in ring.iter().enumerate() {
                let to = ring[(index + 1) % ring.len()];
                let (y0, z0) = (from.x as f32, from.y as f32);
                let (y1, z1) = (to.x as f32, to.y as f32);
                let base = self.positions.len() as u32;
                self.positions.extend([
                    [0.0, y0, z0],
                    [0.0, y1, z1],
                    [UNIT_LENGTH, y1, z1],
                    [UNIT_LENGTH, y0, z0],
                ]);
                // Wound so the face turns **away from the material**: its normal is
                // `(0, dz, -dy)` for an edge running `(dy, dz)`. The profile hands its outline
                // counter-clockwise and each hole clockwise, which is exactly what makes the
                // walls of a hole face the void the hole is.
                self.triangles
                    .extend([[base, base + 1, base + 2], [base, base + 2, base + 3]]);
            }
        }
    }

    /// The two caps: the material triangulated at each end of the member.
    fn push_caps(&mut self, profile: &Profile) {
        let corner = |index: usize, x: f32| -> [f32; 3] {
            let point = profile.caps.vertices[index];
            [x, point.x as f32, point.y as f32]
        };
        for &[a, b, c] in &profile.caps.triangles {
            let [a, b, c] = [a as usize, b as usize, c as usize];
            // The cap mesh is counter-clockwise in the `y`-`z` plane, so its triangles face
            // `+x`: the far cap keeps its winding and the near one is turned round.
            let base = self.positions.len() as u32;
            self.positions.extend([
                corner(a, UNIT_LENGTH),
                corner(b, UNIT_LENGTH),
                corner(c, UNIT_LENGTH),
            ]);
            self.triangles.push([base, base + 1, base + 2]);
            let base = self.positions.len() as u32;
            self.positions
                .extend([corner(a, 0.0), corner(b, 0.0), corner(c, 0.0)]);
            self.triangles.push([base, base + 2, base + 1]);
        }
    }

    /// The Bevy mesh of the extrusion, flat-shaded: every corner carries the normal of its face,
    /// which the winding of its triangle decides.
    fn mesh(&self) -> Mesh {
        let mut normals = vec![[0.0_f32; 3]; self.positions.len()];
        for &[a, b, c] in &self.triangles {
            let normal = face_normal(
                self.positions[a as usize],
                self.positions[b as usize],
                self.positions[c as usize],
            );
            for index in [a as usize, b as usize, c as usize] {
                normals[index] = normal;
            }
        }
        let mut mesh = Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::default(),
        );
        mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, self.positions.clone());
        mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, normals);
        mesh.insert_indices(Indices::U32(
            self.triangles.iter().flatten().copied().collect(),
        ));
        mesh
    }
}

/// The unit normal of the triangle `a`–`b`–`c`, from the winding of its corners.
fn face_normal(a: [f32; 3], b: [f32; 3], c: [f32; 3]) -> [f32; 3] {
    let a = Vec3::from_array(a);
    let normal = (Vec3::from_array(b) - a).cross(Vec3::from_array(c) - a);
    normal.normalize_or_zero().to_array()
}

/// The extruded profile of the sections the members are made of, as meshes they share.
///
/// A cache, not state: a section's profile is derived from its outline, so a mesh is built the
/// first time a member asks for it and the whole cache is dropped with the next model change -
/// which is also when a section edited in place would have changed its profile.
#[derive(Resource, Default)]
pub(crate) struct ProfileMeshes(HashMap<SectionId, Handle<Mesh>>);

impl ProfileMeshes {
    /// The mesh of the profile of section `id`, built on first use.
    ///
    /// `None` for a section the model does not hold or whose outline describes no extrudable
    /// profile - a section the model accepted always has one.
    pub(crate) fn handle(
        &mut self,
        id: SectionId,
        model: &Model,
        meshes: &mut Assets<Mesh>,
    ) -> Option<Handle<Mesh>> {
        if let Some(handle) = self.0.get(&id) {
            return Some(handle.clone());
        }
        let profile = model.section(id)?.profile()?;
        let handle = meshes.add(Extrusion::of(&profile).mesh());
        self.0.insert(id, handle.clone());
        Some(handle)
    }

    /// Drops every cached mesh: the model changed, so a section may have changed with it.
    pub(crate) fn clear(&mut self) {
        self.0.clear();
    }
}

#[cfg(test)]
mod tests {
    use bevy::math::DVec2;

    use super::*;
    use crate::model::{Contours, Dimensions, Edge, Loop, Section, Shape};

    /// A 20 x 10 cm rectangular section.
    fn rect_section() -> Section {
        Section::new(
            SectionId::new(1),
            "Bar".to_owned(),
            Shape::Rect,
            Dimensions::of(Shape::Rect, [("h", 0.2), ("b", 0.1)]).expect("the dimensions fit"),
        )
        .expect("a rectangle is a section")
    }

    /// The I-shaped section of the test project - two flanges joined by a web, straight edges, in
    /// metres - which ear clipping has to finish on a flat remainder.
    fn i_shape_section() -> Section {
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
        let edges = (0..corners.len())
            .map(|index| {
                let (from, to) = (corners[index], corners[(index + 1) % corners.len()]);
                Edge::line(DVec2::new(from.0, from.1), DVec2::new(to.0, to.1))
            })
            .collect();
        Section::new_custom(
            SectionId::new(1),
            "heb".to_owned(),
            Contours::of(vec![Loop { edges }]),
            None,
            Vec::new(),
        )
        .expect("the I shape is a section")
    }

    /// The extrusion of the rectangle, with the profile it was built from.
    fn rect_extrusion() -> (Profile, Extrusion) {
        let section = rect_section();
        let profile = section.profile().expect("a section has a profile");
        let extrusion = Extrusion::of(&profile);
        (profile, extrusion)
    }

    #[test]
    fn a_rectangular_profile_is_extruded_into_walls_and_two_caps() {
        let (profile, extrusion) = rect_extrusion();
        // Four edges of the ring, two triangles each, and the two caps of two triangles each.
        let cap_triangles = profile.caps.triangles.len();
        assert_eq!(extrusion.triangles.len(), 4 * 2 + 2 * cap_triangles);
        // Every corner lies inside the member's own volume: one metre along it, and the section's
        // own bounds in its plane.
        let min_x = extrusion
            .positions
            .iter()
            .map(|position| position[0])
            .fold(f32::INFINITY, f32::min);
        let max_x = extrusion
            .positions
            .iter()
            .map(|position| position[0])
            .fold(f32::NEG_INFINITY, f32::max);
        assert_eq!((min_x, max_x), (0.0, UNIT_LENGTH));
        let ring = &profile.rings[0];
        let min_y = ring
            .iter()
            .map(|p| p.x as f32)
            .fold(f32::INFINITY, f32::min);
        let max_y = ring
            .iter()
            .map(|p| p.x as f32)
            .fold(f32::NEG_INFINITY, f32::max);
        let min_z = ring
            .iter()
            .map(|p| p.y as f32)
            .fold(f32::INFINITY, f32::min);
        let max_z = ring
            .iter()
            .map(|p| p.y as f32)
            .fold(f32::NEG_INFINITY, f32::max);
        for position in &extrusion.positions {
            assert!((min_y..=max_y).contains(&position[1]), "{position:?}");
            assert!((min_z..=max_z).contains(&position[2]), "{position:?}");
        }
        // The mesh carries the same corners and one normal each.
        let mesh = extrusion.mesh();
        assert_eq!(mesh.primitive_topology(), PrimitiveTopology::TriangleList);
        assert_eq!(mesh.count_vertices(), extrusion.positions.len());
        assert!(mesh.attribute(Mesh::ATTRIBUTE_NORMAL).is_some());
        assert!(mesh.indices().is_some());
    }

    #[test]
    fn the_side_walls_turn_away_from_the_material() {
        let (profile, extrusion) = rect_extrusion();
        // A wall triangle of the first edge of the ring: its normal is `(0, dz, -dy)` - the
        // outward direction of an edge of a counter-clockwise outline.
        let ring = &profile.rings[0];
        let (from, to) = (ring[0], ring[1]);
        let [a, b, c] = extrusion.triangles[0];
        let normal = face_normal(
            extrusion.positions[a as usize],
            extrusion.positions[b as usize],
            extrusion.positions[c as usize],
        );
        let (dy, dz) = ((to.x - from.x) as f32, (to.y - from.y) as f32);
        let length = (dy * dy + dz * dz).sqrt();
        assert!(normal[0].abs() < 1e-6, "{normal:?}");
        assert!((normal[1] - dz / length).abs() < 1e-6, "{normal:?}");
        assert!((normal[2] + dy / length).abs() < 1e-6, "{normal:?}");
    }

    #[test]
    fn the_caps_face_opposite_ways() {
        let (_, extrusion) = rect_extrusion();
        // After the four wall quads, each cap triangle of the material comes as a pair: the far
        // cap first, facing `+x`, then the near one, facing `-x`.
        let caps = 4 * 2;
        for (slide, sign) in [(0_usize, 1.0_f32), (1, -1.0_f32)] {
            let [a, b, c] =
                extrusion.triangles[caps + slide].map(|index| extrusion.positions[index as usize]);
            let normal = face_normal(a, b, c);
            assert!(
                (normal[0] - sign).abs() < 1e-6,
                "cap {sign} faces {normal:?}"
            );
        }
    }

    #[test]
    fn an_i_shaped_section_is_extruded_into_its_walls_and_caps() {
        let section = i_shape_section();
        let profile = section.profile().expect("the I shape has a profile");
        let extrusion = Extrusion::of(&profile);
        // Twelve straight edges: one wall quad each, and the two caps of the material. A cap
        // clipping that stopped at a flat remainder, or covered a notch, shows up right here.
        assert_eq!(
            extrusion.triangles.len(),
            12 * 2 + 2 * profile.caps.triangles.len(),
            "a wall quad per edge and the two caps"
        );
        assert_eq!(
            extrusion.positions.len(),
            12 * 4 + 6 * profile.caps.triangles.len(),
            "four corners per wall quad, three per cap triangle near and far"
        );
        // No triangle reaches into the two notches the web leaves between the flanges: the boxes
        // `y` before the web and `y` past it, between the flanges' inner faces.
        for [a, b, c] in &extrusion.triangles {
            let corners = [a, b, c].map(|index| extrusion.positions[*index as usize]);
            let y = corners.iter().map(|corner| corner[1]).sum::<f32>() / 3.0;
            let z = corners.iter().map(|corner| corner[2]).sum::<f32>() / 3.0;
            for (from, to) in [(-0.019313_f32, 0.007813_f32), (0.017188, 0.034938)] {
                let in_notch = y > from + 1e-5 && y < to - 1e-5 && z.abs() < 0.029114 - 1e-5;
                assert!(!in_notch, "a triangle covers a notch: ({y}, {z})");
            }
        }
    }
}
