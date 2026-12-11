//! The node tool: the modelling tool that creates nodes in the 3D view.
//!
//! The tool owns neither geometry nor behaviour of its own. A click on the ground
//! plane becomes the very command a user could type - `model node add <x> <y> 0` -
//! so a click and a typed coordinate are one action and one entry on the undo
//! history. What the tool does own is the *aiming*: it turns the pointer into a point
//! of the `z = 0` plane, puts that point on the grid while the snapping mode is on,
//! and keeps a ghost marker where the next node would land.
//!
//! The world is Z-up, so the ground plane is `z = 0` and a node lands on it.

use bevy::input::mouse::MouseButton;
use bevy::light::NotShadowCaster;
use bevy::material::AlphaMode;
use bevy::prelude::*;
use bevy::shape::Ray3d;
use bevy::window::{PrimaryWindow, RequestRedraw};
use bevy_egui::egui::Color32;
use bevy_egui::input::EguiWantsInput;

use crate::app::input::UiPointerCapture;
use crate::app::settings::{
    GridSettings, LengthUnit, NodeDisplay, NodeTool, SnapSettings, UnitSettings,
};
use crate::command::CommandRequest;
use crate::model::units::format_length;

use super::orbit::sync_camera;

/// How far the pointer may travel between press and release and still count as a
/// click, in logical points.
const CLICK_TOLERANCE: f32 = 4.0;

/// Alpha of the ghost: a hint of the point, not a node of its own.
const GHOST_ALPHA: u8 = 115;

/// How flat a ray may be and still reach the ground plane.
///
/// A ray parallel to the plane (a view exactly edge-on) never meets it; the guard
/// also keeps the division below away from zero.
const GRAZING: f32 = 1e-4;

/// The ghost marker that previews where the next node would land.
#[derive(Component)]
struct NodeGhost;

/// The material the ghost is painted with, kept so a change of the global node colour
/// can follow it.
#[derive(Resource)]
struct GhostMaterial(Handle<StandardMaterial>);

/// The node tool: picking a point of the ground plane, and the ghost that shows it.
pub(crate) struct NodeToolPlugin;

impl Plugin for NodeToolPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, spawn_ghost)
            // The picking reads the camera pose, so it runs after the camera has been
            // derived from `OrbitCamera` this frame.
            .add_systems(
                Update,
                (place_node, preview_node).chain().after(sync_camera),
            )
            // The ghost is the node about to be created, so it follows the one colour
            // every node is drawn with - one material edit per change, not per frame.
            .add_systems(
                Update,
                follow_node_color.run_if(resource_changed::<NodeDisplay>),
            );
    }
}

/// Turns a click on the ground plane into a `model node add` line.
///
/// One click is one node: the press is remembered and the release has to land on the
/// same spot, so orbiting the camera never drops a node on the way.
#[allow(clippy::too_many_arguments)]
fn place_node(
    tool: Res<NodeTool>,
    capture: Res<UiPointerCapture>,
    egui_wants: Res<EguiWantsInput>,
    buttons: Res<ButtonInput<MouseButton>>,
    windows: Query<&Window, With<PrimaryWindow>>,
    cameras: Query<(&Camera, &GlobalTransform)>,
    grid: Res<GridSettings>,
    snap: Res<SnapSettings>,
    units: Res<UnitSettings>,
    mut press: Local<Option<Vec2>>,
    mut requests: MessageWriter<CommandRequest>,
) {
    if !tool.armed || capture.over_ui() || egui_wants.wants_pointer_input() {
        *press = None;
        return;
    }
    let Some(pointer) = pointer_position(&windows) else {
        *press = None;
        return;
    };

    if buttons.just_pressed(MouseButton::Left) {
        *press = Some(pointer);
    }
    if !buttons.just_released(MouseButton::Left) {
        return;
    }
    // A drag is a camera gesture, not a click - and a press the UI took belongs to
    // the UI.
    let Some(start) = press.take() else {
        return;
    };
    if start.distance(pointer) > CLICK_TOLERANCE {
        return;
    }

    let Some(point) = ground_under_pointer(&windows, &cameras) else {
        return;
    };
    let point = snap_point(point, scale_of(&grid, &snap));
    requests.write(CommandRequest::new(node_command(point, units.length)));
}

/// Keeps the ghost marker on the point the next click would use.
///
/// This is view state: the ghost is not part of the model, it writes its own
/// transform and it asks for a redraw only when the point it shows actually moved.
#[allow(clippy::too_many_arguments)]
fn preview_node(
    tool: Res<NodeTool>,
    capture: Res<UiPointerCapture>,
    windows: Query<&Window, With<PrimaryWindow>>,
    cameras: Query<(&Camera, &GlobalTransform)>,
    grid: Res<GridSettings>,
    snap: Res<SnapSettings>,
    nodes: Res<NodeDisplay>,
    mut ghost: Query<(&mut Transform, &mut Visibility), With<NodeGhost>>,
    mut shown: Local<Option<Vec3>>,
    mut redraw: MessageWriter<RequestRedraw>,
) {
    let target = if tool.armed && !capture.over_ui() {
        ground_under_pointer(&windows, &cameras)
            .map(|point| snap_point(point, scale_of(&grid, &snap)))
    } else {
        None
    };

    let Ok((mut transform, mut visibility)) = ghost.single_mut() else {
        return;
    };
    // The preview is the marker the tool is about to create, so it takes the same size.
    let radius = Vec3::splat(nodes.radius());
    if transform.scale != radius {
        transform.scale = radius;
        redraw.write(RequestRedraw);
    }
    match target {
        Some(point) => {
            *visibility = Visibility::Visible;
            if *shown != Some(point) {
                transform.translation = point;
                *shown = Some(point);
                redraw.write(RequestRedraw);
            }
        }
        None => {
            *shown = None;
            if *visibility != Visibility::Hidden {
                *visibility = Visibility::Hidden;
                redraw.write(RequestRedraw);
            }
        }
    }
}

/// Spawns the single ghost entity the preview moves around.
///
/// The ghost is the unit sphere too, scaled to the marker size every frame and painted
/// in the colour every node is drawn with: the point the tool is about to create looks
/// like the node it will become.
fn spawn_ghost(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    nodes: Res<NodeDisplay>,
) {
    let material = materials.add(ghost_material(nodes.color()));
    commands.insert_resource(GhostMaterial(material.clone()));
    commands.spawn((
        NodeGhost,
        Name::new("NodeGhost"),
        Mesh3d(meshes.add(Sphere::new(1.0).mesh())),
        MeshMaterial3d(material),
        Transform::default(),
        Visibility::Hidden,
        NotShadowCaster,
    ));
}

/// The material of the ghost: the node colour, translucent.
fn ghost_material(color: Color32) -> StandardMaterial {
    StandardMaterial {
        base_color: Color::srgba_u8(color.r(), color.g(), color.b(), GHOST_ALPHA),
        unlit: true,
        alpha_mode: AlphaMode::Blend,
        ..default()
    }
}

/// Repaints the ghost when the node colour changes, so the preview never promises a
/// colour the node will not have.
fn follow_node_color(
    nodes: Res<NodeDisplay>,
    ghost: Res<GhostMaterial>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut redraw: MessageWriter<RequestRedraw>,
) {
    let Some(mut material) = materials.get_mut(&ghost.0) else {
        return;
    };
    let base_color = ghost_material(nodes.color()).base_color;
    if material.base_color != base_color {
        material.base_color = base_color;
        redraw.write(RequestRedraw);
    }
}

/// The pointer position in logical points, the space the camera unprojects from.
fn pointer_position(windows: &Query<&Window, With<PrimaryWindow>>) -> Option<Vec2> {
    windows.single().ok()?.cursor_position()
}

/// The point of the `z = 0` plane under the pointer.
fn ground_under_pointer(
    windows: &Query<&Window, With<PrimaryWindow>>,
    cameras: &Query<(&Camera, &GlobalTransform)>,
) -> Option<Vec3> {
    let pointer = pointer_position(windows)?;
    let (camera, transform) = cameras.single().ok()?;
    let ray = camera.viewport_to_world(transform, pointer).ok()?;
    ground_point(ray)
}

/// Where `ray` meets the `z = 0` plane, or `None` when it never does.
///
/// A camera above the plane sends its rays down onto it. A view edge-on to the plane,
/// where the ray is parallel to it, has no answer at all, which is why the tool
/// refuses it instead of inventing a point.
pub(super) fn ground_point(ray: Ray3d) -> Option<Vec3> {
    // `Dir3` derefs to `Vec3`.
    let direction = *ray.direction;
    if direction.z.abs() < GRAZING {
        return None;
    }
    let distance = -ray.origin.z / direction.z;
    (distance > 0.0).then(|| ray.origin + direction * distance)
}

/// The grid cell the snapped point lands on, when snapping is on.
pub(super) fn scale_of(grid: &GridSettings, snap: &SnapSettings) -> Option<f32> {
    snap.grid.then_some(grid.scale).filter(|scale| *scale > 0.0)
}

/// Puts `point` on the ground plane and, when `scale` is on, on the nearest grid
/// node.
///
/// Snapping only moves `x` and `y`: a node this tool places always lies on the plane,
/// so its height is not something to round.
pub(super) fn snap_point(point: Vec3, scale: Option<f32>) -> Vec3 {
    let Some(scale) = scale else {
        return Vec3::new(point.x, point.y, 0.0);
    };
    Vec3::new(
        (point.x / scale).round() * scale,
        (point.y / scale).round() * scale,
        0.0,
    )
}

/// The command a click queues, in the project's length unit.
///
/// The line is the one the user can type, so it is also the line the console echoes
/// and the label the history shows when the node is undone.
fn node_command(point: Vec3, unit: LengthUnit) -> String {
    format!(
        "model node add {} {} 0",
        format_length(unit, f64::from(point.x)),
        format_length(unit, f64::from(point.y))
    )
}

#[cfg(test)]
mod tests {
    use bevy::math::Dir3;

    use super::*;

    #[test]
    fn a_vertical_ray_lands_on_the_plane_below_it() {
        let ray = Ray3d::new(Vec3::new(2.0, 3.0, 10.0), Dir3::NEG_Z);
        assert_eq!(ground_point(ray), Some(Vec3::new(2.0, 3.0, 0.0)));
    }

    #[test]
    fn a_tilted_ray_lands_where_it_crosses_the_plane() {
        // One metre to the right for every metre down: from `(-2, 0, 1)` the plane is
        // reached one metre later, at `(-1, 0, 0)`.
        let direction = Dir3::new(Vec3::new(1.0, 0.0, -1.0)).expect("a direction");
        let ray = Ray3d::new(Vec3::new(-2.0, 0.0, 1.0), direction);
        let point = ground_point(ray).expect("the ray crosses the plane");
        assert!((point.x + 1.0).abs() < 1e-6, "{point:?}");
        assert!(point.z.abs() < 1e-6, "{point:?}");
    }

    #[test]
    fn a_ray_that_never_reaches_the_plane_places_nothing() {
        // Edge-on: the view grazes the ground and there is no point to click.
        let horizontal = Dir3::new(Vec3::new(1.0, 0.0, 0.0)).expect("a direction");
        assert_eq!(ground_point(Ray3d::new(Vec3::ZERO, horizontal)), None);
        // Looking up and along: the plane is behind the camera.
        assert_eq!(
            ground_point(Ray3d::new(Vec3::new(0.0, 0.0, 1.0), Dir3::Y)),
            None
        );
        assert_eq!(
            ground_point(Ray3d::new(Vec3::new(0.0, 0.0, 1.0), Dir3::Z)),
            None
        );
    }

    #[test]
    fn snapping_rounds_the_point_to_the_nearest_grid_node() {
        assert_eq!(
            snap_point(Vec3::new(1.2, -0.6, 0.0), Some(0.5)),
            Vec3::new(1.0, -0.5, 0.0)
        );
        // The tool always lands on the plane, whatever the ray produced.
        assert_eq!(
            snap_point(Vec3::new(0.26, 0.24, 3.0), Some(1.0)),
            Vec3::new(0.0, 0.0, 0.0)
        );
        // Without snapping the point is kept, pinned to the plane.
        assert_eq!(
            snap_point(Vec3::new(1.234, -5.678, 9.0), None),
            Vec3::new(1.234, -5.678, 0.0)
        );
    }

    #[test]
    fn snapping_follows_the_mode_and_the_cell_size() {
        let grid = GridSettings::default();
        assert_eq!(scale_of(&grid, &SnapSettings::default()), None);
        assert_eq!(
            scale_of(
                &grid,
                &SnapSettings {
                    grid: true,
                    ..SnapSettings::default()
                }
            ),
            Some(grid.scale)
        );
        // A grid with no cell size is a grid nothing can snap to.
        let flat = GridSettings {
            scale: 0.0,
            ..GridSettings::default()
        };
        assert_eq!(
            scale_of(
                &flat,
                &SnapSettings {
                    grid: true,
                    ..SnapSettings::default()
                }
            ),
            None
        );
    }

    #[test]
    fn the_click_queues_the_line_a_user_could_type() {
        assert_eq!(
            node_command(Vec3::new(1.5, -2.0, 0.0), LengthUnit::Meter),
            "model node add 1.5 -2 0"
        );
        // ... in the project's unit, so a project in millimetres lands where the
        // pointer is instead of a thousand times away.
        assert_eq!(
            node_command(Vec3::new(1.5, -2.0, 0.0), LengthUnit::Millimeter),
            "model node add 1500 -2000 0"
        );
    }
}
