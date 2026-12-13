//! The scene derived from the model: one member per beam.
//!
//! The model is the single source of truth (`systemPatterns`), so the members are rebuilt
//! from it whenever it changes and no ECS transform is ever authoritative geometry: moving a
//! node moves every beam attached to it, because a beam is drawn between the positions of the
//! two nodes it names.
//!
//! A beam is drawn as a thin cylinder in the one colour the display settings give it, so its
//! shade is the colour the user picked, whatever the lighting and the camera do - and two
//! beams can never disagree. How thick it is drawn is a preference too (`BeamDisplay`,
//! `beams size`), so the glyph is a **unit cylinder** scaled per member instead of a mesh
//! rebuilt for every thickness.

use std::collections::HashMap;

use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use bevy_egui::egui::Color32;

use crate::app::settings::{BeamDisplay, to_color};
use crate::model::{BeamId, Model};

use super::selection::world;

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

/// The materials the members are painted with, one per colour in use.
///
/// The palette is a cache, not state: a rebuild asks for a colour and gets the same handle
/// as long as that colour is in use, so recolouring does not leak a material per edit.
#[derive(Resource, Default)]
struct BeamMaterials(HashMap<[u8; 4], Handle<StandardMaterial>>);

impl BeamMaterials {
    /// The material for `colour`, created on first use.
    fn handle(
        &mut self,
        colour: Color32,
        materials: &mut Assets<StandardMaterial>,
    ) -> Handle<StandardMaterial> {
        self.0
            .entry(colour.to_array())
            .or_insert_with(|| {
                materials.add(StandardMaterial {
                    base_color: to_color(colour),
                    // Unlit: a member must show the colour the user chose, not the key
                    // light's idea of it.
                    unlit: true,
                    ..default()
                })
            })
            .clone()
    }
}

/// Draws the model: one member per beam, rebuilt whenever the model changes.
pub struct BeamMarkersPlugin;

impl Plugin for BeamMarkersPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<BeamGlyph>()
            .init_resource::<BeamMaterials>()
            // The scene follows the model and the display (size and colour): one rebuild
            // per change, never per frame.
            .add_systems(
                Update,
                rebuild_beam_markers.run_if(|model: Res<Model>, display: Res<BeamDisplay>| {
                    model.is_changed() || display.is_changed()
                }),
            );
    }
}

/// The members `model` asks for, in id order, all in the one display colour.
fn members_for(model: &Model, display: BeamDisplay) -> Vec<Member> {
    let colour = display.color();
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
                colour,
            })
        })
        .collect()
}

/// Replaces the previous scene with the one the model describes.
///
/// A change is rare - it takes a command - so the whole scene is rebuilt instead of being
/// diffed; the mesh and the materials are shared, which is what keeps that cheap.
fn rebuild_beam_markers(
    mut commands: Commands,
    model: Res<Model>,
    display: Res<BeamDisplay>,
    glyph: Res<BeamGlyph>,
    mut materials: ResMut<BeamMaterials>,
    mut standard: ResMut<Assets<StandardMaterial>>,
    members: Query<Entity, With<BeamMember>>,
) {
    for entity in &members {
        commands.entity(entity).despawn();
    }
    for member in members_for(&model, *display) {
        if member.length <= 0.0 {
            continue;
        }
        commands.spawn((
            BeamMember { beam: member.id },
            Name::new(format!("Beam {}", member.id)),
            Mesh3d(glyph.mesh.clone()),
            MeshMaterial3d(materials.handle(member.colour, &mut standard)),
            member_transform(member, *display),
            // A member is a display glyph here: it has no business casting a shadow.
            NotShadowCaster,
        ));
    }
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
    use crate::app::settings::BEAM_COLOR_DEFAULT;
    use crate::model::{Beam, ModelEdit, Node, NodeId};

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
        assert!(members_for(&Model::default(), BeamDisplay::default()).is_empty());
    }

    #[test]
    fn a_beam_becomes_one_member_between_its_two_ends() {
        let model = model_with_a_beam();
        let members = members_for(&model, BeamDisplay::default());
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
        let member = members_for(&model, BeamDisplay::default())[0];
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
    fn a_member_takes_the_one_colour_of_the_display() {
        let model = model_with_a_beam();
        assert_eq!(
            members_for(&model, BeamDisplay::default())[0].colour,
            BEAM_COLOR_DEFAULT
        );
        let painted = BeamDisplay {
            color: Color32::from_rgb(0x10, 0x20, 0x30),
            ..BeamDisplay::default()
        };
        assert_eq!(
            members_for(&model, painted)[0].colour,
            Color32::from_rgb(0x10, 0x20, 0x30)
        );
    }
}
