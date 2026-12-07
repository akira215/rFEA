//! 3D viewport: background, placeholder scene, lighting rig and orbit camera
//! controls.
//!
//! The world is **Z-up** - `+X`/`+Y` span the ground plane and `+Z` points up -
//! the convention structural engineering uses and the one the orientation gizmo
//! shows.

mod background;
pub(crate) mod orbit;

use bevy::prelude::*;

use background::BackgroundPlugin;
use orbit::{advance_view_transition, align_camera, orbit_controls, reset_camera, sync_camera};

pub(crate) use orbit::{OrbitCamera, ViewAxis, ViewProjection, ViewTransition};

/// Registers the viewport background, the placeholder scene, its lighting and
/// the camera controls.
pub struct ViewportPlugin;

impl Plugin for ViewportPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(BackgroundPlugin)
            .init_resource::<ViewProjection>()
            .init_resource::<ViewTransition>()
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

/// Spawns a camera with orbit controls, a key light and a few placeholder meshes.
///
/// The geometry is a stand-in used to validate the render pipeline and the camera
/// controller; the real scene will be derived from the domain model.
fn spawn_scene(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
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

    // Ground slab: a thin plate lying in the XY plane, under everything.
    commands.spawn((
        Name::new("Ground"),
        Mesh3d(meshes.add(Cuboid::new(24.0, 24.0, 0.2))),
        MeshMaterial3d(materials.add(StandardMaterial {
            base_color: Color::srgb(0.18, 0.19, 0.21),
            perceptual_roughness: 0.9,
            ..default()
        })),
        Transform::from_xyz(0.0, 0.0, -0.1),
    ));

    // Diffuse block, standing on the ground.
    commands.spawn((
        Name::new("Block"),
        Mesh3d(meshes.add(Cuboid::new(1.6, 1.6, 1.6))),
        MeshMaterial3d(materials.add(StandardMaterial {
            base_color: Color::srgb(0.78, 0.50, 0.25),
            perceptual_roughness: 0.35,
            metallic: 0.1,
            ..default()
        })),
        Transform::from_xyz(-1.5, 0.0, 0.8),
    ));

    // Glossy metallic sphere, to make lighting and reflections easy to judge.
    commands.spawn((
        Name::new("Sphere"),
        Mesh3d(meshes.add(Sphere::new(0.85).mesh())),
        MeshMaterial3d(materials.add(StandardMaterial {
            base_color: Color::srgb(0.35, 0.55, 0.80),
            perceptual_roughness: 0.15,
            metallic: 0.9,
            ..default()
        })),
        Transform::from_xyz(1.6, -0.4, 0.85),
    ));
}
