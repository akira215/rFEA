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
mod profiles;
mod selection;
mod selection_window;
mod visibility;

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
pub(crate) use visibility::{BeamPart, BeamVisibility};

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
        // Which part of each beam the `Beams` sheet shows: the line, the profile, or both.
        .init_resource::<BeamVisibility>()
        // What the creation crosshair pins the aim to: the crosshair writes it, the two tools aim
        // inside it.
        .init_resource::<AimConstraint>()
        // The dark side of a shaded profile keeps its colour instead of falling to black.
        .insert_resource(GlobalAmbientLight {
            color: Color::WHITE,
            brightness: AMBIENT_BRIGHTNESS,
            ..default()
        })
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

/// Where the studio light stands in the **camera's** own frame: up and to the left of the viewer,
/// and a little in front of them - the arrangement a CAD viewport keeps fixed to the view, so the
/// faces on screen always take the light at an angle and their shape reads.
///
/// A `DirectionalLight` shines along its local `-Z`, so this is the direction the light *travels*:
/// down, to the right of the view and away from the viewer into the model.
const STUDIO_LIGHT_DIRECTION: Vec3 = Vec3::new(0.35, -0.75, -0.55);

/// How bright the ambient light is, in cd/m^2: the share of its colour a face turned away from the
/// studio light keeps.
///
/// Bevy's default (80) is invisible next to the key light's 10 000 lux, so a shaded face would
/// fall almost to black; the key is the `DirectionalLight` default (daylight) and the camera's
/// exposure is Bevy's `Exposure::BLENDER`, so this is a fraction of the key's own contribution.
const AMBIENT_BRIGHTNESS: f32 = 2600.0;

/// The transform of the key light, as a child of the camera.
///
/// The light is turned to shine along [`STUDIO_LIGHT_DIRECTION`] in the camera's frame: from the
/// upper left of the view, in front of the viewer, onto the model - and, being a child of the
/// camera, it stays there whichever way the model is orbited.
fn studio_light_transform() -> Transform {
    Transform::IDENTITY.looking_to(STUDIO_LIGHT_DIRECTION, Vec3::Y)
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

    // The camera transform is derived from `OrbitCamera` on the first update. The key light is its
    // **child**: a studio light fixed to the view, so the visible faces of a member always take
    // the light at an angle and its shape reads, whichever way the model is orbited. Shadow
    // mapping is opt-in per light in Bevy 0.20.
    commands.spawn((
        Name::new("ViewportCamera"),
        Camera3d::default(),
        OrbitCamera::default_pose(),
        children![(
            Name::new("KeyLight"),
            DirectionalLight {
                shadow_maps_enabled: true,
                ..default()
            },
            studio_light_transform(),
        )],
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_studio_light_shines_from_the_upper_left_front_of_the_view() {
        // The light is a child of the camera, so its transform is in the camera's own frame:
        // `+X` right, `+Y` up, `-Z` the direction the view looks.
        let light = studio_light_transform();
        let direction = light.forward();
        assert!(
            direction.z < 0.0,
            "it shines away from the viewer into the model: {direction:?}"
        );
        assert!(
            direction.x > 0.0,
            "it comes from the left of the view: {direction:?}"
        );
        assert!(
            direction.y < 0.0,
            "it comes from above the view: {direction:?}"
        );
        // The light keeps the camera's own up axis upright, so its shadow frustum has no roll.
        assert!(light.up().y > 0.0, "{:?}", light.up());
    }

    #[test]
    fn the_key_light_is_a_child_of_the_viewport_camera() {
        let mut app = App::new();
        app.insert_resource(GuiColors::default())
            .add_systems(Startup, spawn_scene);
        app.update();

        let mut lights = app.world_mut().query::<(&Name, &ChildOf)>();
        let (_, child_of) = lights
            .iter(app.world())
            .find(|(name, _)| name.as_str() == "KeyLight")
            .expect("the key light was spawned");
        let parent = child_of.parent();
        assert!(
            app.world().get::<Camera3d>(parent).is_some(),
            "the light hangs off the 3D camera, so it follows the view"
        );
        assert!(
            app.world().get::<OrbitCamera>(parent).is_some(),
            "and that camera is the scene's own"
        );

        // The ambient light of the scene is the raised one: the shaded side of a profile keeps its
        // colour instead of falling to black.
        let ambient = GlobalAmbientLight::default();
        assert!(
            AMBIENT_BRIGHTNESS > ambient.brightness,
            "the ambient must be raised above Bevy's default to read on a 10 000 lux key light"
        );
    }
}
