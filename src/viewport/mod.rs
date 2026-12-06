//! 3D viewport: background, placeholder scene, lighting rig and orbit camera controls.

mod background;
mod orbit;

use bevy::prelude::*;

use background::BackgroundPlugin;
use orbit::{OrbitCamera, orbit_controls, reset_camera, sync_orbit_transform};

/// Registers the viewport background, the placeholder scene, its lighting and
/// the camera controls.
pub struct ViewportPlugin;

impl Plugin for ViewportPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(BackgroundPlugin)
            .add_systems(Startup, spawn_scene)
            .add_systems(
                Update,
                (orbit_controls, reset_camera, sync_orbit_transform).chain(),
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
        Transform::from_xyz(4.0, 8.0, 4.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));

    // Ground slab.
    commands.spawn((
        Name::new("Ground"),
        Mesh3d(meshes.add(Cuboid::new(24.0, 0.2, 24.0))),
        MeshMaterial3d(materials.add(StandardMaterial {
            base_color: Color::srgb(0.18, 0.19, 0.21),
            perceptual_roughness: 0.9,
            ..default()
        })),
        Transform::from_xyz(0.0, -0.1, 0.0),
    ));

    // Diffuse block.
    commands.spawn((
        Name::new("Block"),
        Mesh3d(meshes.add(Cuboid::new(1.6, 1.6, 1.6))),
        MeshMaterial3d(materials.add(StandardMaterial {
            base_color: Color::srgb(0.78, 0.50, 0.25),
            perceptual_roughness: 0.35,
            metallic: 0.1,
            ..default()
        })),
        Transform::from_xyz(-1.5, 0.8, 0.0),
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
        Transform::from_xyz(1.6, 0.85, -0.4),
    ));
}
