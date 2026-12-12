//! 3D viewport: background, the scene derived from the model, lighting rig, orbit
//! camera controls and the modelling tools that act on it.
//!
//! The world is **Z-up** - `+X`/`+Y` span the ground plane and `+Z` points up -
//! the convention structural engineering uses and the one the orientation gizmo
//! shows.

mod background;
mod beam_tool;
mod beams;
mod grid;
mod node_tool;
mod nodes;
pub(crate) mod orbit;
mod selection;

use bevy::prelude::*;

use background::BackgroundPlugin;
use beam_tool::BeamToolPlugin;
use beams::BeamMarkersPlugin;
use grid::GridPlugin;
use node_tool::NodeToolPlugin;
use nodes::NodeMarkersPlugin;
use orbit::{advance_view_transition, align_camera, orbit_controls, reset_camera, sync_camera};
use selection::NodeSelectPlugin;

pub(crate) use node_tool::{AimConstraint, AxisDirection, pick_axis};
pub(crate) use orbit::{OrbitCamera, ViewAxis, ViewProjection, ViewTransition};
pub(crate) use selection::{Focus, Selection, world, world_of};

/// Registers the viewport background, the ground grid, the scene derived from the
/// model, the modelling tools, its lighting and the camera controls.
pub struct ViewportPlugin;

impl Plugin for ViewportPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((
            BackgroundPlugin,
            GridPlugin,
            NodeMarkersPlugin,
            BeamMarkersPlugin,
            NodeToolPlugin,
            BeamToolPlugin,
            NodeSelectPlugin,
        ))
        .init_resource::<ViewProjection>()
        .init_resource::<ViewTransition>()
        // What the creation crosshair pins the aim to: the crosshair writes it, the two tools aim
        // inside it.
        .init_resource::<AimConstraint>()
        .add_systems(Startup, spawn_scene)
        // The camera systems run in this order: user input first, then the
        // command-driven flight, then the derived transform and projection.
        .add_systems(
            Update,
            (
                orbit_controls,
                reset_camera,
                align_camera,
                advance_view_transition,
                sync_camera,
            )
                .chain(),
        );
    }
}

/// Spawns a camera with orbit controls and the key light.
///
/// The visible geometry is the model: the viewport draws nothing of its own, so an
/// empty model is an empty view (see `nodes`).
fn spawn_scene(mut commands: Commands) {
    // The camera transform is derived from `OrbitCamera` on the first update.
    commands.spawn((
        Name::new("ViewportCamera"),
        Camera3d::default(),
        OrbitCamera::default_pose(),
    ));

    // Key light. Shadow mapping is opt-in per light in Bevy 0.20.
    commands.spawn((
        Name::new("KeyLight"),
        DirectionalLight {
            shadow_maps_enabled: true,
            ..default()
        },
        Transform::from_xyz(4.0, 8.0, 6.0).looking_at(Vec3::new(0.0, 0.0, 0.9), Vec3::Z),
    ));

    // The `z = 0` plane stays an implied reference only: there is no ground slab,
    // so the model floats over the background and the grid.
}
