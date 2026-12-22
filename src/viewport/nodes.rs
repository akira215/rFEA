//! The scene derived from the model: one marker per node.
//!
//! The model is the single source of truth (`memory-bank/systemPatterns.md`), so the
//! markers are rebuilt from it whenever it changes and no ECS transform is ever
//! authoritative geometry: moving a node is a model change that a rebuild follows.
//!
//! A node is drawn as a small unlit sphere in the one colour the display settings give
//! it, so its shade is the colour the user picked, whatever the lighting and the camera
//! do - and two nodes can never disagree. How large it is drawn is a preference too
//! (`NodeDisplay`, `nodes size`), so the glyph is a **unit sphere** scaled per marker
//! instead of a mesh rebuilt for every size.

use std::collections::HashMap;

use bevy::light::NotShadowCaster;
use bevy::material::AlphaMode;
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

/// A marker entity, kept so a rebuild can drop the previous scene - and so the graphical move can
/// hide the markers of the nodes it is moving, whose places are taken by the ghost.
#[derive(Component, Debug, Clone, Copy)]
pub(super) struct NodeMarker {
    /// The node it stands for.
    pub(super) node: NodeId,
}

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
/// handle as long as that colour is in use, so recolouring does not leak a material per
/// edit. One colour is every marker's, so the cache holds a single entry in practice.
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
                    // Unlit: a node must show the colour the user chose, not the key
                    // light's idea of it.
                    unlit: true,
                    // A translucent marker blends over the scene, the way the ghost does.
                    alpha_mode: if color.is_opaque() {
                        AlphaMode::Opaque
                    } else {
                        AlphaMode::Blend
                    },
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
            // The scene follows the model and the display (size and colour): one
            // rebuild per change, never per frame.
            .add_systems(
                Update,
                rebuild_node_markers.run_if(|model: Res<Model>, display: Res<NodeDisplay>| {
                    model.is_changed() || display.is_changed()
                }),
            );
    }
}

/// The markers `model` asks for, in id order, all in the one display colour.
fn markers_for(model: &Model, display: NodeDisplay) -> Vec<Marker> {
    let color = display.color();
    model
        .nodes()
        .map(|node| Marker {
            id: node.id,
            translation: Vec3::new(
                node.position.x as f32,
                node.position.y as f32,
                node.position.z as f32,
            ),
            color,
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
    for marker in markers_for(&model, *display) {
        commands.spawn((
            NodeMarker { node: marker.id },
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
    use crate::app::settings::NODE_COLOR_DEFAULT;
    use crate::model::{ModelEdit, Node};

    /// A model holding one node per `(id, position)` pair.
    fn model_with(nodes: [(u64, DVec3); 2]) -> Model {
        let mut model = Model::default();
        for (id, position) in nodes {
            model
                .apply(&ModelEdit::Add(Node::new(NodeId::new(id), position)))
                .unwrap();
        }
        model
    }

    #[test]
    fn an_empty_model_draws_nothing() {
        assert!(markers_for(&Model::default(), NodeDisplay::default()).is_empty());
    }

    #[test]
    fn every_node_becomes_one_marker_at_its_position() {
        let model = model_with([
            (1, DVec3::new(1.0, 2.0, 3.0)),
            (2, DVec3::new(-4.5, 0.0, 0.25)),
        ]);

        let markers = markers_for(&model, NodeDisplay::default());
        assert_eq!(markers.len(), 2);
        assert_eq!(markers[0].id, NodeId::new(1));
        assert_eq!(markers[0].translation, Vec3::new(1.0, 2.0, 3.0));
        assert_eq!(markers[1].id, NodeId::new(2));
        assert_eq!(markers[1].translation, Vec3::new(-4.5, 0.0, 0.25));
    }

    #[test]
    fn a_marker_is_the_unit_glyph_scaled_to_the_preference() {
        let at = Vec3::new(1.0, 2.0, 3.0);
        // The default 2.5 cm brand is a 1.25 cm-radius sphere: a point on the model.
        let transform = marker_transform(at, NodeDisplay::default());
        assert_eq!(transform.translation, at);
        assert!((transform.scale.x - 0.0125).abs() < 1e-6);
        assert_eq!(transform.scale.x, transform.scale.y);

        // A 1 cm marker is two fifths of that, and 0 hides the node entirely.
        let default = NodeDisplay::default();
        let small = marker_transform(
            at,
            NodeDisplay {
                size: 1.0,
                ..default
            },
        );
        assert!((small.scale.x - 0.005).abs() < 1e-6);
        assert_eq!(
            marker_transform(
                at,
                NodeDisplay {
                    size: 0.0,
                    ..default
                }
            )
            .scale,
            Vec3::ZERO
        );

        // The largest size, and a hand-edited out-of-range one, stay in the range.
        assert!(
            (marker_transform(
                at,
                NodeDisplay {
                    size: 999.0,
                    ..default
                }
            )
            .scale
            .x - 0.05)
                .abs()
                < 1e-6
        );
    }

    #[test]
    fn every_node_is_drawn_in_the_one_colour_of_the_display() {
        let model = model_with([(1, DVec3::ZERO), (2, DVec3::new(1.0, 0.0, 0.0))]);

        // The default display paints them all in the one soft red, whatever node they
        // stand for.
        let default = markers_for(&model, NodeDisplay::default());
        assert!(
            default
                .iter()
                .all(|marker| marker.color == NODE_COLOR_DEFAULT)
        );

        // One display colour repaints the whole model at once - there is no per-node
        // colour left to disagree with it.
        let painted = NodeDisplay {
            color: Color32::from_rgb(0x10, 0x20, 0x30),
            ..NodeDisplay::default()
        };
        let markers = markers_for(&model, painted);
        assert_eq!(markers.len(), 2);
        assert!(
            markers
                .iter()
                .all(|marker| marker.color == Color32::from_rgb(0x10, 0x20, 0x30))
        );
    }
}
