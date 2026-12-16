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
mod move_tool;
mod node_tool;
mod nodes;
pub(crate) mod orbit;
mod selection;
mod selection_window;

use bevy::camera::ClearColorConfig;
use bevy::color::Color;
use bevy::prelude::*;
use bevy_egui::PrimaryEguiContext;

use crate::app::settings::GuiColors;

use background::BackgroundPlugin;
use beam_tool::BeamToolPlugin;
use beams::BeamMarkersPlugin;
use grid::GridPlugin;
use move_tool::MoveToolPlugin;
use node_tool::NodeToolPlugin;
use nodes::NodeMarkersPlugin;
use orbit::{advance_view_transition, align_camera, orbit_controls, reset_camera, sync_camera};
use selection::NodeSelectPlugin;
use selection_window::SelectionWindowPlugin;

pub(crate) use beam_tool::current_member_colour;
pub(crate) use move_tool::{Kind, Live, MoveCapture, MoveMode, MoveTool, OriginCapture};
pub(crate) use node_tool::{AimConstraint, AxisDirection, pick_axis};
pub(crate) use orbit::{
    OrbitCamera, ViewAxis, ViewDrag, ViewProjection, ViewTransition, view_drag,
};
pub(crate) use selection::{Focus, Selection, world, world_of};
pub(crate) use selection_window::{
    Band, SelectMode, SelectionWindow, normalized, point_in_polygon, point_in_rect,
    segment_meets_polygon, segment_meets_rect,
};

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
            MoveToolPlugin,
            NodeSelectPlugin,
            SelectionWindowPlugin,
        ))
        .init_resource::<ViewProjection>()
        .init_resource::<ViewTransition>()
        // What the creation crosshair pins the aim to: the crosshair writes it, the two tools aim
        // inside it.
        .init_resource::<AimConstraint>()
        .add_systems(Startup, spawn_scene)
        // The chrome colour is a setting, so the full-window clear follows it.
        .add_systems(
            Update,
            sync_window_clear.run_if(resource_changed::<GuiColors>),
        )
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

/// Marks the camera that clears the whole window behind the tiled workspace.
///
/// The 3D camera renders into its tile only, so the window outside that viewport is
/// never written by it; this camera fills the gaps between panes, the tab strips and
/// the window around the workspace with the chrome frame colour.
#[derive(Component)]
struct WindowClear;

/// Spawns the window-clearing camera with the 3D camera and the key light.
fn spawn_scene(mut commands: Commands, colors: Res<GuiColors>) {
    commands.spawn((
        Name::new("WindowClear"),
        WindowClear,
        // A 2D camera with no entities: one full-window pass that clears, drawn
        // before the 3D view.
        Camera2d,
        Camera {
            order: -1,
            clear_color: ClearColorConfig::Custom(chrome_color(*colors)),
            ..default()
        },
    ));

    // The camera transform is derived from `OrbitCamera` on the first update.
    commands.spawn((
        Name::new("ViewportCamera"),
        Camera3d::default(),
        OrbitCamera::default_pose(),
    ));

    // The egui context lives on its own full-window camera, ordered after the 3D
    // one: the UI is drawn over the whole window (the tab strips, the panels and the
    // overlays over the 3D pane) and never clipped to the 3D viewport. It clears
    // nothing - `WindowClear` has already painted the surface.
    commands.spawn((
        Name::new("EguiHost"),
        Camera2d,
        Camera {
            order: 1,
            clear_color: ClearColorConfig::None,
            ..default()
        },
        PrimaryEguiContext,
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

/// Keeps the full-window clear on the chrome frame colour the user picked.
fn sync_window_clear(colors: Res<GuiColors>, mut cameras: Query<&mut Camera, With<WindowClear>>) {
    for mut camera in &mut cameras {
        camera.clear_color = ClearColorConfig::Custom(chrome_color(*colors));
    }
}

/// The chrome frame surface as a renderer colour.
///
/// The egui settings hold `Color32`; a camera clear takes Bevy's `Color`, so the
/// eight-bit channels are carried over unchanged.
fn chrome_color(colors: GuiColors) -> Color {
    let surface = colors.background_frame;
    Color::srgb_u8(surface.r(), surface.g(), surface.b())
}
