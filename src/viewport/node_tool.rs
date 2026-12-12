//! The node tool: the modelling tool that places nodes in the 3D view.
//!
//! The tool owns neither geometry nor behaviour of its own. What it owns is the *aiming*: it turns the
//! pointer into a point of the `z = 0` plane, puts that point on the grid while the snapping mode is
//! on, publishes it in [`NodeTool::cursor`] and keeps a ghost marker on it. The creation crosshair
//! (`crate::ui::tool_cursor`) is what places the node: it reads that point, lets the user type the
//! coordinates and queues the very `model node add <x> <y> <z>` line a user could have typed, so a
//! click and a typed coordinate are one action and one entry on the undo history.
//!
//! The world is Z-up, so the ground plane is `z = 0` and a node lands on it.

use bevy::light::NotShadowCaster;
use bevy::material::AlphaMode;
use bevy::math::DVec3;
use bevy::prelude::*;
use bevy::shape::Ray3d;
use bevy::window::{PrimaryWindow, RequestRedraw};
use bevy_egui::egui::Color32;

use crate::app::input::UiPointerCapture;
use crate::app::settings::{GridSettings, NodeDisplay, NodeTool, SnapSettings};

use super::orbit::sync_camera;
use super::selection::world;

/// Alpha of the ghost: a hint of the point, not a node of its own.
const GHOST_ALPHA: u8 = 115;

/// How flat a ray may be and still reach the ground plane.
///
/// A ray parallel to the plane (a view exactly edge-on) never meets it; the guard
/// also keeps the division below away from zero.
const GRAZING: f32 = 1e-4;

/// What the creation crosshair pins the aim to.
///
/// The crosshair locks its fields left to right - `X`, then `Y`, then `Z` - so what is left free is
/// always a *suffix*, and the type says so: nothing locked leaves the ground plane, leaving `y`/`z`
/// free leaves a plane, leaving only `z` free leaves a line, and nothing free leaves the point itself.
/// The viewport aims inside it (`aim_point`), so the crosshair and the node tool's ghost keep moving
/// along what the user has not locked yet.
///
/// A widget-owned transient like [`NodeTool::cursor`](crate::app::settings::NodeTool): the creation
/// crosshair writes it, the two tools read it, and nothing about it is persisted or undoable.
#[derive(Resource, Debug, Clone, Copy, PartialEq, Default)]
pub(crate) enum AimConstraint {
    /// Nothing locked: the aim is the ground plane `z = 0`, as a click has always used.
    #[default]
    Ground,
    /// `X` locked: the aim stays on the vertical plane `x = value`; `y` and `z` follow the pointer.
    Plane(f64),
    /// `X` and `Y` locked: the aim stays on the vertical line `(x, y, ·)`; only `z` follows it.
    Line {
        /// The locked `X`, in metres.
        x: f64,
        /// The locked `Y`, in metres.
        y: f64,
    },
    /// Every axis locked: the point is the pointer's master, not its slave.
    Point(DVec3),
}

impl AimConstraint {
    /// Whether the pointer still has something to say: nothing is locked.
    pub(super) fn is_free(self) -> bool {
        self == Self::Ground
    }
}

/// The ghost marker that previews where the next node would land.
#[derive(Component)]
struct NodeGhost;

/// The material the ghost is painted with, kept so a change of the global node colour
/// can follow it.
#[derive(Resource)]
struct GhostMaterial(Handle<StandardMaterial>);

/// The node tool: aiming at a point of the ground plane, and the ghost that shows it.
pub(crate) struct NodeToolPlugin;

impl Plugin for NodeToolPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, spawn_ghost)
            // The aiming reads the camera pose, so it runs after the camera has been
            // derived from `OrbitCamera` this frame.
            .add_systems(Update, preview_node.after(sync_camera))
            // The ghost is the node about to be created, so it follows the one colour
            // every node is drawn with - one material edit per change, not per frame.
            .add_systems(
                Update,
                follow_node_color.run_if(resource_changed::<NodeDisplay>),
            );
    }
}

/// Keeps the ghost marker on the point the next click would use.
///
/// This is view state: the ghost is not part of the model, it writes its own
/// transform and it asks for a redraw only when the point it shows actually moved.
/// The point is published in [`NodeTool::cursor`] as well, so the creation crosshair
/// draws itself where the node would land and its three fields can read the coordinates.
#[allow(clippy::too_many_arguments)]
fn preview_node(
    mut tool: ResMut<NodeTool>,
    capture: Res<UiPointerCapture>,
    aim: Res<AimConstraint>,
    windows: Query<&Window, With<PrimaryWindow>>,
    cameras: Query<(&Camera, &GlobalTransform)>,
    grid: Res<GridSettings>,
    snap: Res<SnapSettings>,
    nodes: Res<NodeDisplay>,
    mut ghost: Query<(&mut Transform, &mut Visibility), With<NodeGhost>>,
    mut shown: Local<Option<DVec3>>,
    mut redraw: MessageWriter<RequestRedraw>,
) {
    let target = if tool.armed && !capture.over_ui() {
        // The axes the crosshair has locked decide where the pointer can still reach: the ground
        // plane, a vertical plane, a vertical line - or nowhere at all.
        pointer_ray(&windows, &cameras).and_then(|ray| aim_point(ray, *aim, scale_of(&grid, &snap)))
    } else {
        None
    };
    // The creation crosshair reads this: it appears exactly where the node would land.
    if tool.cursor != target {
        tool.cursor = target;
        redraw.write(RequestRedraw);
    }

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
                transform.translation = world(point);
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

/// The ray through the pointer, in world space.
fn pointer_ray(
    windows: &Query<&Window, With<PrimaryWindow>>,
    cameras: &Query<(&Camera, &GlobalTransform)>,
) -> Option<Ray3d> {
    let pointer = pointer_position(windows)?;
    let (camera, transform) = cameras.single().ok()?;
    camera.viewport_to_world(transform, pointer).ok()
}

/// Where the pointer aims, given what the creation crosshair has locked.
///
/// Nothing locked, the aim is the ground plane - the point a click has always used, on the grid while
/// snapping is on. A locked `x` pins the aim to the vertical plane it spans, so `y` and `z` keep
/// following the pointer; a locked `y` as well pins it to the vertical line through the two, where only
/// `z` moves; with every axis locked the pointer has nothing left to say.
///
/// A locked value is **never re-snapped**: it is exactly what the user typed.
pub(super) fn aim_point(
    ray: Ray3d,
    constraint: AimConstraint,
    scale: Option<f32>,
) -> Option<DVec3> {
    match constraint {
        AimConstraint::Ground => {
            let point = snap_point(ground_point(ray)?, scale);
            Some(DVec3::new(
                f64::from(point.x),
                f64::from(point.y),
                f64::from(point.z),
            ))
        }
        AimConstraint::Plane(x) => {
            let point = plane_point(ray, x)?;
            Some(DVec3::new(
                x,
                snap_coordinate(f64::from(point.y), scale),
                f64::from(point.z),
            ))
        }
        AimConstraint::Line { x, y } => Some(DVec3::new(x, y, line_height(ray, x, y)?)),
        AimConstraint::Point(point) => Some(point),
    }
}

/// `value` on the nearest grid line, when snapping is on.
///
/// Only a coordinate the pointer is free to move is snapped: a locked one is left alone.
fn snap_coordinate(value: f64, scale: Option<f32>) -> f64 {
    match scale {
        Some(scale) => {
            let scale = f64::from(scale);
            (value / scale).round() * scale
        }
        None => value,
    }
}

/// Where `ray` meets the vertical plane `x = value`, or `None` when it never does.
///
/// A view along the plane - `x` locked while looking straight down - sends rays parallel to it: there
/// is no answer, which is why nothing is invented for it.
fn plane_point(ray: Ray3d, value: f64) -> Option<Vec3> {
    // `Dir3` derefs to `Vec3`.
    let direction = *ray.direction;
    if direction.x.abs() < GRAZING {
        return None;
    }
    let distance = (value as f32 - ray.origin.x) / direction.x;
    (distance > 0.0).then(|| ray.origin + direction * distance)
}

/// The height on the vertical line `(x, y, ·)` of the point of that line closest to `ray`.
///
/// The ray and the line need not meet - a locked `x` and `y` leave the pointer free only along `z` - so
/// the answer is the height of the closest pair of points, which is what "move up and down the line"
/// means under the pointer. A ray running along the line (a view looking straight down it) says nothing
/// about the height and has no answer.
fn line_height(ray: Ray3d, x: f64, y: f64) -> Option<f64> {
    // `Dir3` derefs to `Vec3`.
    let direction = *ray.direction;
    let depth = f64::from(direction.z);
    let denominator = 1.0 - depth * depth;
    if denominator.abs() < f64::from(GRAZING) {
        return None;
    }
    // The line through `(x, y, 0)` along `+Z`, and the ray `origin + t·direction`: solving the
    // closest points of the two gives the ray parameter (`distance`) and the height (`height`).
    let offset = ray.origin - Vec3::new(x as f32, y as f32, 0.0);
    let along = f64::from(direction.dot(offset));
    let height = f64::from(offset.z);
    let distance = (depth * height - along) / denominator;
    (distance > 0.0).then(|| (height - depth * along) / denominator)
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

#[cfg(test)]
mod tests {
    use bevy::math::Dir3;

    use super::*;

    /// A ray from `origin` along `direction`, which need not be normalized.
    fn ray(origin: Vec3, direction: Vec3) -> Ray3d {
        Ray3d::new(origin, Dir3::new(direction).expect("a direction"))
    }

    #[test]
    fn nothing_locked_aims_at_the_ground_plane() {
        // The grid still rounds what the pointer is free to move, and the height stays on the plane.
        let aim = aim_point(
            ray(Vec3::new(1.2, -0.6, 4.0), Vec3::NEG_Z),
            AimConstraint::Ground,
            Some(0.5),
        );
        let aim = aim.expect("the ray reaches the ground");
        assert!((aim.x - 1.0).abs() < 1e-6, "{aim:?}");
        assert!((aim.y + 0.5).abs() < 1e-6, "{aim:?}");
        assert_eq!(aim.z, 0.0);
    }

    #[test]
    fn a_locked_x_pins_the_aim_to_its_vertical_plane() {
        // Down and in from `x = 0`: the plane `x = 1` is reached one metre later, at `y = 5.4`,
        // `z = 1` - and only `y` is put on the grid, because only `y` is free to move horizontally.
        let aim = aim_point(
            ray(Vec3::new(0.0, 5.4, 2.0), Vec3::new(1.0, 0.0, -1.0)),
            AimConstraint::Plane(1.0),
            Some(0.5),
        );
        let aim = aim.expect("the ray crosses the plane");

        // The locked coordinate is exactly what the crosshair froze, never the ray's own.
        assert_eq!(aim.x, 1.0);
        assert!((aim.y - 5.5).abs() < 1e-6, "{aim:?}");
        // `z` follows the pointer, so a node can leave the ground while `x` is locked.
        assert!((aim.z - 1.0).abs() < 1e-6, "{aim:?}");
    }

    #[test]
    fn a_plane_the_ray_runs_along_has_no_point() {
        // `x` locked while looking straight down: the ray lies parallel to the plane and says nothing.
        assert_eq!(
            aim_point(
                ray(Vec3::new(0.0, 0.0, 5.0), Vec3::NEG_Z),
                AimConstraint::Plane(1.0),
                None
            ),
            None
        );
        // ... and a plane behind the camera is no answer either.
        assert_eq!(
            aim_point(
                ray(Vec3::new(2.0, 0.0, 5.0), Vec3::new(1.0, 0.0, 0.0)),
                AimConstraint::Plane(1.0),
                None
            ),
            None
        );
    }

    #[test]
    fn a_locked_x_and_y_leave_only_the_height() {
        // A ray in the locked `y` that crosses `x = 1` at `z = 2`: `X` and `Y` are the user's, and the
        // height is the pointer's.
        let aim = aim_point(
            ray(Vec3::new(2.0, -2.0, 3.0), Vec3::new(-1.0, 0.0, -1.0)),
            AimConstraint::Line { x: 1.0, y: -2.0 },
            None,
        );
        let aim = aim.expect("the ray crosses the line");
        assert_eq!((aim.x, aim.y), (1.0, -2.0));
        assert!((aim.z - 2.0).abs() < 1e-6, "{aim:?}");

        // The ray need not meet the line: a locked `x` and `y` leave it free in `y` all along, and the
        // height is still the one closest to the pointer (the ray crosses `x = 1` at `z = 1` here).
        let skewed = aim_point(
            ray(Vec3::new(3.0, 0.5, 3.0), Vec3::new(-1.0, 0.0, -1.0)),
            AimConstraint::Line { x: 1.0, y: -2.0 },
            None,
        )
        .expect("a skewed ray still has a height");
        assert!((skewed.z - 1.0).abs() < 1e-6, "{skewed:?}");
    }

    #[test]
    fn a_ray_looking_down_the_locked_line_has_no_height() {
        // Straight down the `(1, -2, ·)` line: every height is as close as every other.
        assert_eq!(
            aim_point(
                ray(Vec3::new(1.0, -2.0, 9.0), Vec3::NEG_Z),
                AimConstraint::Line { x: 1.0, y: -2.0 },
                None
            ),
            None
        );
    }

    #[test]
    fn locking_every_axis_leaves_the_pointer_nothing() {
        let locked = DVec3::new(1.0, -2.0, 3.0);
        assert_eq!(
            aim_point(
                ray(Vec3::new(9.0, 9.0, 9.0), Vec3::new(-1.0, 0.0, -1.0)),
                AimConstraint::Point(locked),
                Some(0.5)
            ),
            Some(locked)
        );
    }

    #[test]
    fn only_a_free_aim_lets_the_magnet_capture_a_node() {
        // The beam tool captures a node only while nothing is locked, so the ring it draws always
        // promises an end the member can really land on.
        assert!(AimConstraint::Ground.is_free());
        assert!(!AimConstraint::Plane(1.0).is_free());
        assert!(!AimConstraint::Line { x: 1.0, y: 2.0 }.is_free());
        assert!(!AimConstraint::Point(DVec3::ZERO).is_free());
    }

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
}
