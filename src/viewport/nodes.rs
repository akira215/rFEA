//! The scene derived from the model: one marker per node.
//!
//! The model is the single source of truth (`memory-bank/systemPatterns.md`), so the
//! markers are rebuilt from it whenever it changes and no ECS transform is ever
//! authoritative geometry: moving a node is a model change that a rebuild follows.
//!
//! A node is drawn as a small unlit sphere in its own colour, so its shade is the
//! colour the user set, whatever the lighting and the camera do. How large it is drawn
//! is a user preference (`NodeDisplay`, `nodes size`), so the glyph is a **unit sphere**
//! scaled per marker instead of a mesh rebuilt for every size.

use std::collections::HashMap;

use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use bevy_egui::egui::Color32;

use crate::app::settings::{NodeDisplay, to_color};
use crate::model::{Model, NodeId};

/// Radius of the mesh every marker is scaled from, in world units.
///
/// A unit sphere: the marker's real radius is the preference (`NodeDisplay::radius`), so
/// changing the size rescales the markers instead of rebuilding the mesh.
const GLYPH_RADIUS: f32 = 1.0;

/// One marker the model asks for.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Marker {
    /// The node it stands for.
    id: NodeId,
    /// Where it is drawn.
    translation: Vec3,
    /// The colour it is painted with.
    color: Color32,
}

/// A marker entity, kept so a rebuild can drop the previous scene.
#[derive(Component, Debug, Clone, Copy)]
struct NodeMarker;

/// The marker mesh, built once and shared by every node.
#[derive(Resource)]
struct NodeGlyph {
    mesh: Handle<Mesh>,
}

impl FromWorld for NodeGlyph {
    fn from_world(world: &mut World) -> Self {
        let mesh = world
            .resource_mut::<Assets<Mesh>>()
            .add(Sphere::new(GLYPH_RADIUS).mesh());
        Self { mesh }
    }
}

/// The materials the markers are painted with, one per colour in use.
///
/// The palette is a cache, not state: a rebuild asks for a colour and gets the same
/// handle as long as that colour is in the model, so recolouring does not leak a
/// material per edit.
#[derive(Resource, Default)]
struct NodeMaterials(HashMap<[u8; 4], Handle<StandardMaterial>>);

impl NodeMaterials {
    /// The material for `color`, created on first use.
    fn handle(
        &mut self,
        color: Color32,
        materials: &mut Assets<StandardMaterial>,
    ) -> Handle<StandardMaterial> {
        self.0
            .entry(color.to_array())
            .or_insert_with(|| {
                materials.add(StandardMaterial {
                    base_color: to_color(color),
                    // Unlit: a node must show the colour the user gave it, not the
                    // key light's idea of it.
                    unlit: true,
                    ..default()
                })
            })
            .clone()
    }
}

/// Draws the model: one marker per node, rebuilt whenever the model changes.
pub struct NodeMarkersPlugin;

impl Plugin for NodeMarkersPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<NodeGlyph>()
            .init_resource::<NodeMaterials>()
            // The scene follows the model and the marker size: one rebuild per change,
            // never per frame.
            .add_systems(
                Update,
                rebuild_node_markers.run_if(|model: Res<Model>, display: Res<NodeDisplay>| {
                    model.is_changed() || display.is_changed()
                }),
            );
    }
}

/// The markers `model` asks for, in id order.
fn markers_for(model: &Model) -> Vec<Marker> {
    model
        .nodes()
        .map(|node| Marker {
            id: node.id,
            translation: Vec3::new(
                node.position.x as f32,
                node.position.y as f32,
                node.position.z as f32,
            ),
            color: node.color,
        })
        .collect()
}

/// Replaces the previous scene with the one the model describes.
///
/// A change is rare - it takes a command - so the whole scene is rebuilt instead of
/// being diffed; the mesh and the materials are shared, which is what keeps that
/// cheap.
fn rebuild_node_markers(
    mut commands: Commands,
    model: Res<Model>,
    display: Res<NodeDisplay>,
    glyph: Res<NodeGlyph>,
    mut materials: ResMut<NodeMaterials>,
    mut standard: ResMut<Assets<StandardMaterial>>,
    markers: Query<Entity, With<NodeMarker>>,
) {
    for entity in &markers {
        commands.entity(entity).despawn();
    }
    for marker in markers_for(&model) {
        commands.spawn((
            NodeMarker,
            Name::new(format!("Node {}", marker.id)),
            Mesh3d(glyph.mesh.clone()),
            MeshMaterial3d(materials.handle(marker.color, &mut standard)),
            marker_transform(marker.translation, *display),
            // A marker is a display glyph: it has no business casting a shadow.
            NotShadowCaster,
        ));
    }
}

/// Where a marker is drawn and how large: the unit sphere scaled to the preference.
///
/// A size of `0` scales it to nothing, which is how the user hides the markers.
fn marker_transform(translation: Vec3, display: NodeDisplay) -> Transform {
    Transform::from_translation(translation).with_scale(Vec3::splat(display.radius()))
}

#[cfg(test)]
mod tests {
    use bevy::math::DVec3;

    use super::*;
    use crate::model::{ModelEdit, NODE_COLOR, Node};

    #[test]
    fn an_empty_model_draws_nothing() {
        assert!(markers_for(&Model::default()).is_empty());
    }

    #[test]
    fn every_node_becomes_one_marker_at_its_position() {
        let mut model = Model::default();
        for (id, position) in [
            (1, DVec3::new(1.0, 2.0, 3.0)),
            (2, DVec3::new(-4.5, 0.0, 0.25)),
        ] {
            let node = Node::new(NodeId::new(id), position, Color32::from_rgb(id as u8, 2, 3));
            model.apply(&ModelEdit::Add(node)).unwrap();
        }

        let markers = markers_for(&model);
        assert_eq!(markers.len(), 2);
        assert_eq!(markers[0].id, NodeId::new(1));
        assert_eq!(markers[0].translation, Vec3::new(1.0, 2.0, 3.0));
        assert_eq!(markers[0].color, Color32::from_rgb(1, 2, 3));
        assert_eq!(markers[1].id, NodeId::new(2));
        assert_eq!(markers[1].translation, Vec3::new(-4.5, 0.0, 0.25));
    }

    #[test]
    fn a_marker_is_the_unit_glyph_scaled_to_the_preference() {
        let at = Vec3::new(1.0, 2.0, 3.0);
        // The default 10 cm brand reproduces the 5 cm-radius sphere of the first
        // versions, so the viewport looks the same for a user who never touched it.
        let transform = marker_transform(at, NodeDisplay::default());
        assert_eq!(transform.translation, at);
        assert!((transform.scale.x - 0.05).abs() < 1e-6);
        assert_eq!(transform.scale.x, transform.scale.y);

        // A 2 cm marker is a fifth of that, and 0 hides the node entirely.
        let small = marker_transform(at, NodeDisplay { size: 2.0 });
        assert!((small.scale.x - 0.01).abs() < 1e-6);
        assert_eq!(
            marker_transform(at, NodeDisplay { size: 0.0 }).scale,
            Vec3::ZERO
        );

        // The largest size, and a hand-edited out-of-range one, stay in the range.
        assert!((marker_transform(at, NodeDisplay { size: 999.0 }).scale.x - 0.05).abs() < 1e-6);
    }

    #[test]
    fn a_node_is_drawn_in_the_colour_the_model_holds() {
        let mut model = Model::default();
        let painted = Color32::from_rgb(0x10, 0x20, 0x30);
        model
            .apply(&ModelEdit::Add(Node::new(
                NodeId::new(1),
                DVec3::ZERO,
                painted,
            )))
            .unwrap();
        assert_eq!(markers_for(&model)[0].color, painted);

        // ... and a default node keeps the documented colour.
        let mut plain = Model::default();
        plain
            .apply(&ModelEdit::Add(Node::new(
                NodeId::new(1),
                DVec3::ZERO,
                NODE_COLOR,
            )))
            .unwrap();
        assert_eq!(markers_for(&plain)[0].color, NODE_COLOR);
    }
}
