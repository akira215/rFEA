//! The scene derived from the model: one member per beam, in up to two parts.
//!
//! The model is the single source of truth (`systemPatterns`), so the members are rebuilt
//! from it whenever it changes and no ECS transform is ever authoritative geometry: moving a
//! node moves every beam attached to it, because a beam is drawn between the positions of the
//! two nodes it names.
//!
//! A beam is drawn in two parts, each with its own eye in the `Beams` sheet
//! ([`BeamVisibility`]):
//!
//! - its **line** - a thin cylinder, turned onto the member, whose thickness is a preference
//!   (`BeamDisplay`, `beams size`), so the glyph is a **unit cylinder** scaled per member
//!   instead of a mesh rebuilt for every thickness. It is drawn **unlit**: the tint the user
//!   picked, flat;
//! - its **profile** - the section of its group, extruded along the member
//!   ([`super::profiles`]), when the group names one. It is drawn **matte and lit** by the
//!   view's studio light (`crate::viewport`): every face of the extrusion takes the light at its
//!   own angle, so the shape of the section reads in 3D - like the default viewport of a CAD
//!   tool.
//!
//! Both are painted in the colour of **its group** (`model group color`), alpha included, so a
//! run of members takes one colour at once and the 3D view can never disagree with the group
//! table.

use std::collections::HashMap;

use bevy::light::NotShadowCaster;
use bevy::material::AlphaMode;
use bevy::math::{DVec3, Vec4};
use bevy::prelude::*;
use bevy_egui::egui::Color32;

use crate::app::settings::{BeamDisplay, to_color};
use crate::model::{Beam, BeamId, DEFAULT_GROUP_COLOR, GroupId, Model, SectionId};

use super::profiles::ProfileMeshes;
use super::selection::world;
use super::visibility::BeamVisibility;

/// One member the model asks for.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Member {
    /// The beam it stands for.
    id: BeamId,
    /// Where its middle sits.
    translation: Vec3,
    /// How it is turned: from `+Y`, the axis of the glyph, onto the member.
    rotation: Quat,
    /// How long it is, in metres.
    length: f32,
    /// The colour it is painted with.
    colour: Color32,
}

/// One beam profile the model asks for: a member whose group names a section, drawn as that
/// section extruded along it.
#[derive(Debug, Clone, Copy, PartialEq)]
struct MemberProfile {
    /// The beam it stands for.
    id: BeamId,
    /// The section its group is made of.
    section: SectionId,
    /// Where the member starts: the origin of its local frame.
    origin: Vec3,
    /// The member's local frame as a rotation - `x` along the member, `y` the reference axis the
    /// orientation angle turns, `z = x × y` where the section's **Z** axis stands.
    rotation: Quat,
    /// How long the member is, in metres: the scale of the one-metre extrusion.
    length: f32,
    /// The colour it is painted with - its group's.
    colour: Color32,
}

/// A member entity, kept so a rebuild can drop the previous scene - and so the graphical move can
/// hide the members of the beams it is moving, whose places are taken by the ghost.
#[derive(Component, Debug, Clone, Copy)]
pub(super) struct BeamMember {
    /// The beam it stands for.
    pub(super) beam: BeamId,
}

/// The member mesh, built once and shared by every beam.
#[derive(Resource)]
struct BeamGlyph {
    mesh: Handle<Mesh>,
}

impl FromWorld for BeamGlyph {
    fn from_world(world: &mut World) -> Self {
        // A unit cylinder along `+Y`: the member's real radius and length are the
        // transform's scale, so changing the thickness rescales the glyph instead of
        // rebuilding the mesh.
        let mesh = world
            .resource_mut::<Assets<Mesh>>()
            .add(Cylinder::new(1.0, 1.0).mesh());
        Self { mesh }
    }
}

/// The materials the members are painted with, one per colour in use and one set per drawing.
///
/// A member's two drawings do not look alike: its **line** is flat and unlit - it shows the colour
/// the user picked and nothing else - while its **profile** is matte and lit, so the extruded
/// section reads as a solid shape. The palette is a cache, not state: a rebuild asks for a colour
/// and gets the same handle as long as that colour is in use, so recolouring does not leak a
/// material per edit.
#[derive(Resource, Default)]
struct BeamMaterials {
    /// The flat, unlit material of a member's line, per colour.
    lines: HashMap<[u8; 4], Handle<StandardMaterial>>,
    /// The matte, lit material of a member's profile, per colour.
    profiles: HashMap<[u8; 4], Handle<StandardMaterial>>,
}

impl BeamMaterials {
    /// The material of a member's **line** for `colour`, created on first use.
    fn line(
        &mut self,
        colour: Color32,
        materials: &mut Assets<StandardMaterial>,
    ) -> Handle<StandardMaterial> {
        self.lines
            .entry(colour.to_array())
            .or_insert_with(|| materials.add(member_material(colour, true)))
            .clone()
    }

    /// The material of a member's **profile** for `colour`, created on first use.
    fn profile(
        &mut self,
        colour: Color32,
        materials: &mut Assets<StandardMaterial>,
    ) -> Handle<StandardMaterial> {
        self.profiles
            .entry(colour.to_array())
            .or_insert_with(|| materials.add(member_material(colour, false)))
            .clone()
    }
}

/// The material of one drawing of a member, in `colour` - its group's colour, alpha included.
///
/// `unlit` gives the flat look of a member's line, which must show the colour the user chose and
/// nothing else. The profile leaves it off: **matte** - fully rough, no metal, no specular
/// reflection - so a face only takes the studio light at its own angle and the shape of the
/// section reads instead of flattening into one patch of colour. A member whose group is
/// translucent blends over the scene either way.
fn member_material(colour: Color32, unlit: bool) -> StandardMaterial {
    StandardMaterial {
        base_color: to_color(colour),
        unlit,
        metallic: 0.0,
        perceptual_roughness: 1.0,
        reflectance: 0.0,
        alpha_mode: if colour.is_opaque() {
            AlphaMode::Opaque
        } else {
            AlphaMode::Blend
        },
        ..default()
    }
}

/// Draws the model: one member per beam, rebuilt whenever the model changes.
pub struct BeamMarkersPlugin;

impl Plugin for BeamMarkersPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<BeamGlyph>()
            .init_resource::<BeamMaterials>()
            .init_resource::<ProfileMeshes>()
            // The scene follows the model, the display (size and highlights) and the eyes of
            // the `Beams` sheet: one rebuild per change, never per frame.
            .add_systems(
                Update,
                rebuild_beam_markers.run_if(
                    |model: Res<Model>,
                     display: Res<BeamDisplay>,
                     visibility: Res<BeamVisibility>| {
                        model.is_changed() || display.is_changed() || visibility.is_changed()
                    },
                ),
            );
    }
}

/// The members `model` asks for, in id order, each in the colour of its group.
fn members_for(model: &Model) -> Vec<Member> {
    model
        .beams()
        .filter_map(|beam| {
            let (from, to) = model.beam_ends(beam)?;
            let from = world(from);
            let to = world(to);
            let axis = to - from;
            let length = axis.length();
            // A member of no length has no direction to be turned onto, so it is not
            // drawn; the model refuses to create one in the first place.
            let rotation = Quat::from_rotation_arc(Vec3::Y, axis.normalize_or_zero());
            Some(Member {
                id: beam.id,
                translation: from + axis * 0.5,
                rotation,
                length,
                colour: member_colour(model, beam),
            })
        })
        .collect()
}

/// The colour a member is painted with: the one of its group.
///
/// The model refuses a beam whose group it does not hold, so the fallback only shapes the
/// answer - a member never takes a colour the group table does not show.
pub(super) fn member_colour(model: &Model, beam: &Beam) -> Color32 {
    group_colour(model, beam.group)
}

/// The colour `group` paints its members with, or the default group colour while the model has no
/// such group (a state `Model::apply` refuses to create).
///
/// One answer for every place that promises a member's colour: the scene, the ghosts, the
/// crosshair's preview line and the group table. The group's alpha factor is part of it.
pub(crate) fn group_colour(model: &Model, group: GroupId) -> Color32 {
    let [red, green, blue, alpha] = model
        .group(group)
        .map_or(DEFAULT_GROUP_COLOR, |group| group.color);
    Color32::from_rgba_unmultiplied(red, green, blue, alpha)
}

/// The profiles `model` asks for, in id order: every beam whose group names a section, in the
/// colour of its group.
fn profiles_for(model: &Model) -> Vec<MemberProfile> {
    model
        .beams()
        .filter_map(|beam| {
            let section = model.group(beam.group)?.section?;
            let (from, to) = model.beam_ends(beam)?;
            let (origin, rotation) = profile_frame(beam, from, to)?;
            Some(MemberProfile {
                id: beam.id,
                section,
                origin,
                rotation,
                length: (to - from).length() as f32,
                colour: member_colour(model, beam),
            })
        })
        .collect()
}

/// The frame a member's profile stands in, for a beam running from `from` to `to`: its origin on
/// the start node, its `x` along the member, its `y` the reference axis the orientation angle
/// turns and its `z = x × y` - the axis the section's **Z** stands on.
///
/// `None` while the two ends coincide: a member of no length has no frame to stand in.
fn profile_frame(beam: &Beam, from: DVec3, to: DVec3) -> Option<(Vec3, Quat)> {
    let axis = Beam::axis(from, to)?;
    let (y, z) = beam.local_axes(axis);
    let rotation = Quat::from_mat4(&Mat4::from_cols(
        axis.as_vec3().extend(0.0),
        y.as_vec3().extend(0.0),
        z.as_vec3().extend(0.0),
        Vec4::W,
    ));
    Some((world(from), rotation))
}

/// Replaces the previous scene with the one the model describes.
///
/// A change is rare - it takes a command - so the whole scene is rebuilt instead of being
/// diffed; the mesh and the materials are shared, which is what keeps that cheap. Each part of a
/// member is drawn only while its eye of the `Beams` sheet shows it.
///
/// Its arguments are the data flow of that rebuild - the model, the display, the eyes, the glyph
/// and the mesh and material stores - which is more than a system's parameter list is meant to
/// hold and none of it groupable: the stores are written through.
#[allow(clippy::too_many_arguments)]
fn rebuild_beam_markers(
    mut commands: Commands,
    model: Res<Model>,
    display: Res<BeamDisplay>,
    visibility: Res<BeamVisibility>,
    glyph: Res<BeamGlyph>,
    mut profiles: ResMut<ProfileMeshes>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<BeamMaterials>,
    mut standard: ResMut<Assets<StandardMaterial>>,
    members: Query<Entity, With<BeamMember>>,
) {
    for entity in &members {
        commands.entity(entity).despawn();
    }
    // A changed model may have changed a section too, so the extruded profiles are derived
    // from the sections as they stand now.
    if model.is_changed() {
        profiles.clear();
    }
    for member in members_for(&model) {
        if member.length <= 0.0 || !visibility.line_shown(member.id) {
            continue;
        }
        commands.spawn((
            BeamMember { beam: member.id },
            Name::new(format!("Beam {}", member.id)),
            Mesh3d(glyph.mesh.clone()),
            MeshMaterial3d(materials.line(member.colour, &mut standard)),
            member_transform(member, *display),
            // A member is a display glyph here: it has no business casting a shadow.
            NotShadowCaster,
        ));
    }
    for profile in profiles_for(&model) {
        if profile.length <= 0.0 || !visibility.profile_shown(profile.id) {
            continue;
        }
        let Some(mesh) = profiles.handle(profile.section, &model, &mut meshes) else {
            continue;
        };
        commands.spawn((
            // The same marker as the member's line, so the despawn above and the graphical move's
            // hiding cover both drawings of a member.
            BeamMember { beam: profile.id },
            Name::new(format!("Beam {} profile", profile.id)),
            Mesh3d(mesh),
            MeshMaterial3d(materials.profile(profile.colour, &mut standard)),
            profile_transform(profile),
            NotShadowCaster,
        ));
    }
}

/// Where a profile is drawn: on the member's start node, turned with the member's frame and
/// scaled to its length - the extruded mesh is one metre long.
fn profile_transform(profile: MemberProfile) -> Transform {
    Transform::from_translation(profile.origin)
        .with_rotation(profile.rotation)
        .with_scale(Vec3::new(profile.length, 1.0, 1.0))
}

/// Where a member is drawn, how it is turned and how thick: the unit cylinder scaled to the
/// preference.
///
/// A size of `0` scales it to nothing, which is how the user hides the members.
fn member_transform(member: Member, display: BeamDisplay) -> Transform {
    Transform::from_translation(member.translation)
        .with_rotation(member.rotation)
        .with_scale(Vec3::new(display.radius(), member.length, display.radius()))
}

#[cfg(test)]
mod tests {
    use bevy::math::DVec3;

    use super::*;
    use crate::model::{Beam, Dimensions, Group, GroupId, ModelEdit, Node, NodeId, Section, Shape};
    use crate::viewport::BeamPart;

    /// A model with two nodes and one beam between them.
    fn model_with_a_beam() -> Model {
        let mut model = Model::default();
        for (id, position) in [
            (1, DVec3::new(0.0, 0.0, 0.0)),
            (2, DVec3::new(4.0, 0.0, 0.0)),
        ] {
            model
                .apply(&ModelEdit::Add(Node::new(NodeId::new(id), position)))
                .expect("the id is free");
        }
        model
            .apply(&ModelEdit::AddBeam(Beam::between(
                BeamId::new(1),
                NodeId::new(1),
                NodeId::new(2),
            )))
            .expect("both ends exist");
        model
    }

    #[test]
    fn an_empty_model_draws_nothing() {
        assert!(members_for(&Model::default()).is_empty());
        assert!(profiles_for(&Model::default()).is_empty());
    }

    /// The model of `model_with_a_beam`, with a rectangular section its group is made of.
    fn model_with_a_section() -> Model {
        let mut model = model_with_a_beam();
        let section = Section::new(
            SectionId::new(1),
            "Bar".to_owned(),
            Shape::Rect,
            Dimensions::of(Shape::Rect, [("h", 0.2), ("b", 0.1)]).expect("the dimensions fit"),
        )
        .expect("a rectangle is a section");
        model
            .apply(&ModelEdit::AddSection(section))
            .expect("the id is free");
        let before = model
            .group(GroupId::new(1))
            .expect("a fresh model holds the default group")
            .clone();
        model
            .apply(&ModelEdit::UpdateGroup {
                before: before.clone(),
                after: before.with_section(Some(SectionId::new(1))),
            })
            .expect("the group exists");
        model
    }

    #[test]
    fn a_beam_becomes_one_member_between_its_two_ends() {
        let model = model_with_a_beam();
        let members = members_for(&model);
        assert_eq!(members.len(), 1);
        // Halfway between the two nodes, four metres long, turned onto the beam.
        assert_eq!(members[0].translation, Vec3::new(2.0, 0.0, 0.0));
        assert!((members[0].length - 4.0).abs() < 1e-6);
        let along = members[0].rotation * Vec3::Y;
        assert!((along - Vec3::X).length() < 1e-6, "{along:?}");
    }

    #[test]
    fn a_member_is_the_unit_glyph_scaled_to_the_preference() {
        let model = model_with_a_beam();
        let member = members_for(&model)[0];
        let transform = member_transform(member, BeamDisplay::default());
        // The default 0.8 cm member is a 0.4 cm radius, and as long as the beam.
        assert!((transform.scale.x - 0.004).abs() < 1e-6);
        assert!((transform.scale.y - 4.0).abs() < 1e-6);
        assert_eq!(transform.scale.x, transform.scale.z);

        // A size of 0 collapses the members to nothing, which is how they are hidden.
        let hidden = BeamDisplay {
            size: 0.0,
            ..BeamDisplay::default()
        };
        assert_eq!(member_transform(member, hidden).scale.x, 0.0);
    }

    #[test]
    fn a_member_takes_the_colour_of_its_group() {
        let mut model = model_with_a_beam();
        // The group a fresh model holds is the near-white one.
        assert_eq!(
            members_for(&model)[0].colour,
            Color32::from_rgb(250, 250, 250)
        );

        // A second group, painted another colour, and a second member that belongs to it: the
        // two are drawn differently, and the display has no say in it.
        let walls = Group::new(GroupId::new(2), "Walls".to_owned(), [0x10, 0x20, 0x30, 255]);
        model
            .apply(&ModelEdit::AddGroup(walls.clone()))
            .expect("the id is free");
        model
            .apply(&ModelEdit::Add(Node::new(
                NodeId::new(3),
                DVec3::new(4.0, 4.0, 0.0),
            )))
            .expect("the id is free");
        model
            .apply(&ModelEdit::AddBeam(
                Beam::between(BeamId::new(2), NodeId::new(2), NodeId::new(3)).with_group(walls.id),
            ))
            .expect("both ends exist");
        let members = members_for(&model);
        assert_eq!(members[0].colour, Color32::from_rgb(250, 250, 250));
        assert_eq!(members[1].colour, Color32::from_rgb(0x10, 0x20, 0x30));

        // Recolouring the group repaints its members - one model change, no display setting.
        let before = model.group(GroupId::new(2)).unwrap().clone();
        model
            .apply(&ModelEdit::UpdateGroup {
                before,
                after: walls.with_color([0xAB, 0xCD, 0xEF, 255]),
            })
            .expect("the group exists");
        assert_eq!(
            members_for(&model)[1].colour,
            Color32::from_rgb(0xAB, 0xCD, 0xEF)
        );
    }

    #[test]
    fn a_member_whose_group_names_a_section_gets_a_profile() {
        // A group without a section draws no profile: the member is its line only.
        assert!(profiles_for(&model_with_a_beam()).is_empty());

        let model = model_with_a_section();
        let profiles = profiles_for(&model);
        assert_eq!(profiles.len(), 1);
        assert_eq!(profiles[0].id, BeamId::new(1));
        assert_eq!(profiles[0].section, SectionId::new(1));
        assert!((profiles[0].length - 4.0).abs() < 1e-6);
        // The extrusion starts on the beam's start node and runs along the member.
        assert_eq!(profiles[0].origin, Vec3::ZERO);
        let along = profiles[0].rotation * Vec3::X;
        assert!((along - Vec3::X).length() < 1e-6, "{along:?}");
        // Painted exactly like the member's line: its group's colour, alpha included.
        assert_eq!(profiles[0].colour, members_for(&model)[0].colour);
        // And scaled to the member: the extruded mesh is one metre long.
        let transform = profile_transform(profiles[0]);
        assert_eq!(transform.translation, Vec3::ZERO);
        assert_eq!(transform.scale, Vec3::new(4.0, 1.0, 1.0));
    }

    #[test]
    fn the_sections_z_axis_stands_on_the_members_local_z() {
        let model = model_with_a_section();
        // At a zero orientation the section stands upright: its Z axis is the world's Z.
        let z = profiles_for(&model)[0].rotation * Vec3::Z;
        assert!((z - Vec3::Z).length() < 1e-6, "{z:?}");

        // Turning the member a quarter turns its frame about its own axis, so the section's Z
        // axis now points along the world's -Y.
        let beam = model.beam(BeamId::new(1)).expect("the beam exists");
        let turned = beam.with_orientation(std::f64::consts::FRAC_PI_2);
        let (_, rotation) = profile_frame(&turned, DVec3::ZERO, DVec3::new(4.0, 0.0, 0.0))
            .expect("the ends differ");
        let z = rotation * Vec3::Z;
        assert!((z + Vec3::Y).length() < 1e-6, "{z:?}");
    }

    #[test]
    fn a_member_is_drawn_as_a_line_and_a_profile_until_an_eye_hides_one() {
        let mut app = App::new();
        app.init_resource::<Assets<Mesh>>()
            .init_resource::<Assets<StandardMaterial>>()
            .insert_resource(model_with_a_section())
            .insert_resource(BeamDisplay::default())
            .insert_resource(BeamVisibility::default())
            .add_plugins(BeamMarkersPlugin);
        let count = |app: &mut App| {
            let mut query = app.world_mut().query::<&BeamMember>();
            query.iter(app.world()).count()
        };

        app.update();
        assert_eq!(count(&mut app), 2, "the line and the profile of the member");

        // Hiding the line leaves the profile standing.
        app.world_mut()
            .resource_mut::<BeamVisibility>()
            .set(BeamPart::Line, BeamId::new(1), false);
        app.update();
        assert_eq!(count(&mut app), 1);

        // Hiding the profile as well leaves nothing of the member drawn.
        app.world_mut().resource_mut::<BeamVisibility>().set(
            BeamPart::Profile,
            BeamId::new(1),
            false,
        );
        app.update();
        assert_eq!(count(&mut app), 0);

        // Showing the line again brings it back on its own.
        app.world_mut()
            .resource_mut::<BeamVisibility>()
            .set(BeamPart::Line, BeamId::new(1), true);
        app.update();
        assert_eq!(count(&mut app), 1);
    }

    #[test]
    fn the_profile_is_matte_and_lit_while_the_line_stays_flat() {
        let mut assets = Assets::<StandardMaterial>::default();
        let mut materials = BeamMaterials::default();
        let colour = Color32::from_rgb(0xAB, 0xCD, 0xEF);
        let line_handle = materials.line(colour, &mut assets);
        let profile_handle = materials.profile(colour, &mut assets);
        assert_ne!(
            line_handle, profile_handle,
            "the two drawings of a member never share a material"
        );
        let line = assets.get(&line_handle).expect("the line material exists");
        let profile = assets
            .get(&profile_handle)
            .expect("the profile material exists");

        // The line shows the colour the user picked, flat - nothing else.
        assert!(line.unlit);
        // The profile is shaded, and matte: only the angle of a face to the studio light tells one
        // face from another.
        assert!(!profile.unlit);
        assert_eq!(profile.metallic, 0.0);
        assert_eq!(profile.perceptual_roughness, 1.0);
        assert_eq!(profile.reflectance, 0.0);

        // Both are the group's colour, opaque while the colour is ...
        assert_eq!(line.base_color, to_color(colour));
        assert_eq!(profile.base_color, to_color(colour));
        assert_eq!(line.alpha_mode, AlphaMode::Opaque);
        assert_eq!(profile.alpha_mode, AlphaMode::Opaque);

        // ... and both blend when the group is translucent.
        let translucent = Color32::from_rgba_unmultiplied(0xAB, 0xCD, 0xEF, 0x80);
        let line = materials.line(translucent, &mut assets);
        let profile = materials.profile(translucent, &mut assets);
        assert_eq!(
            assets.get(&line).expect("the material exists").alpha_mode,
            AlphaMode::Blend
        );
        assert_eq!(
            assets
                .get(&profile)
                .expect("the material exists")
                .alpha_mode,
            AlphaMode::Blend
        );

        // The palette is a cache: the same colour answers the same handle again.
        assert_eq!(materials.profile(colour, &mut assets), profile_handle);
        assert_eq!(materials.line(colour, &mut assets), line_handle);
    }
}
