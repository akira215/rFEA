//! The node tool: the modelling tool that places nodes in the 3D view.
//!
//! The tool owns neither geometry nor behaviour of its own. What it owns is the *aiming*: it turns the
//! pointer into a point of the `z = 0` plane, puts that point on the grid while the snapping mode is
//! on, publishes it in [`NodeTool::cursor`] and keeps a ghost marker on it. A pointer that leaves the
//! 3D view - over a panel, over another window, outside the window - is a pause, not a cancel: the
//! ghost stays on the last point it stood on, exactly like the crosshair. The creation crosshair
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

use crate::app::input::{TilesView, UiPointerCapture};
use crate::app::settings::{BeamSnap, GridSettings, NodeDisplay, NodeTool, SnapSettings};
use crate::model::Model;

use super::orbit::{OrbitCamera, ViewProjection, sync_camera};
use super::selection::{snap_beam, snap_beam_middle, world};

/// How flat a ray may be and still reach the ground plane.
///
/// A ray parallel to the plane (a view exactly edge-on) never meets it; the guard
/// also keeps the division below away from zero.
const GRAZING: f32 = 1e-4;

/// How far the pointer has to leave the first end's own position before it picks an axis, in points.
///
/// Inside this circle every axis is as good as every other, so the last one is kept instead of
/// flipping between them.
const AXIS_PICK_DEAD_ZONE: f32 = 6.0;

/// How long an axis has to be drawn before it can be picked, in points.
///
/// An axis aiming at (or away from) the camera lands on its own end: a pointer cannot run along it,
/// and the direction read off it would be noise.
const AXIS_PICK_MIN_LENGTH: f32 = 2.0;

/// Fraction of the first end's depth an axis is sampled at to measure the direction it is drawn in.
///
/// A fixed fraction of the distance to the camera keeps the sample about the same length on screen at
/// any zoom, in either projection.
const AXIS_PICK_REACH: f32 = 0.08;

/// What the creation crosshair pins the aim to.
///
/// The crosshair locks its fields left to right - `X`, then `Y`, then `Z` - so what is left free is
/// always a *suffix*, and the type says so: nothing locked leaves the ground plane, leaving `y`/`z`
/// free leaves a plane, leaving only `z` free leaves a line, and nothing free leaves the point itself.
/// The viewport aims inside it (`aim_point`), so the crosshair and the node tool's ghost keep moving
/// along what the user has not locked yet.
///
/// [`Self::Ortho`] is the other kind of lock: the beam tool's far end stays on one of the three world
/// axes through the member's first end, and which one is the pointer's (see [`AxisDirection`]).
///
/// The two kinds do not have the same weight: a **typed coordinate** owns its axis for good, so no
/// object snap may take the pointer while one is locked, while the **ortho mode** is only where the
/// pointer aims when nothing is under it - a node, a member's middle or a point along a member wins
/// over it (see [`AimConstraint::lets_object_snaps`]).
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
    /// The ortho lock: the aim stays on `axis`, the world axis through `origin` (the first end of the
    /// member being drawn) the pointer is running along - until an object snap takes the pointer.
    Ortho {
        /// The first end of the member, in metres.
        origin: DVec3,
        /// The axis and the direction the pointer picked, in screen space (`pick_axis`).
        axis: AxisDirection,
    },
}

impl AimConstraint {
    /// Whether an object snap may take the pointer.
    ///
    /// The precedence is **typed coordinate > object snap > ortho mode > free plane**: a locked
    /// field is a value the user typed and a captured point cannot satisfy it, so nothing captures
    /// while one is locked; the ortho mode is only the line the pointer runs along, so a node, a
    /// member's middle or a point along a member under the pointer wins over it.
    pub(super) fn lets_object_snaps(self) -> bool {
        matches!(self, Self::Ground | Self::Ortho { .. })
    }
}

/// One of the six axis directions the ortho lock can pick, as a unit vector and a label.
///
/// `+X`, `-Y`, … are geometry, not chrome: like the axis letters of the crosshair they are the same
/// in every language, so nothing about them is translated.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum AxisDirection {
    /// Towards `+X`.
    #[default]
    PlusX,
    /// Towards `-X`.
    MinusX,
    /// Towards `+Y`.
    PlusY,
    /// Towards `-Y`.
    MinusY,
    /// Towards `+Z`.
    PlusZ,
    /// Towards `-Z`.
    MinusZ,
}

impl AxisDirection {
    /// The axis the screen-space `offset` runs along, or `None` when it points nowhere in particular.
    ///
    /// `axes` are the three **positive** axes with the screen direction they are drawn in; the answer
    /// is the one whose direction is closest to `offset`, and its sign is the side of that direction
    /// `offset` is on. That is what makes "toward the top of the first end" reach `+Z` - a rule working
    /// on the ground point could never express a height. A tie resolves in `X`, then `Y`, then `Z`
    /// order, an axis drawn too short to have a direction is skipped, and an offset inside
    /// [`AXIS_PICK_DEAD_ZONE`] points along nothing at all.
    pub(crate) fn towards(
        offset: Vec2,
        axes: impl IntoIterator<Item = (Self, Vec2)>,
    ) -> Option<Self> {
        if offset.length() < AXIS_PICK_DEAD_ZONE {
            return None;
        }
        let heading = offset.normalize();
        let mut best: Option<(f32, Self)> = None;
        for (axis, direction) in axes {
            let length = direction.length();
            if length < AXIS_PICK_MIN_LENGTH {
                continue;
            }
            let along = heading.dot(direction / length);
            if best.is_none_or(|(closest, _)| along.abs() > closest) {
                best = Some((along.abs(), axis.turned(along < 0.0)));
            }
        }
        best.map(|(_, axis)| axis)
    }

    /// The same axis walked the other way: `+X` for `false`, `-X` for `true`.
    fn turned(self, backwards: bool) -> Self {
        match (self, backwards) {
            (Self::PlusX, true) => Self::MinusX,
            (Self::MinusX, true) => Self::PlusX,
            (Self::PlusY, true) => Self::MinusY,
            (Self::MinusY, true) => Self::PlusY,
            (Self::PlusZ, true) => Self::MinusZ,
            (Self::MinusZ, true) => Self::PlusZ,
            (axis, false) => axis,
        }
    }

    /// The unit vector the direction stands for.
    pub(crate) fn unit(self) -> DVec3 {
        match self {
            Self::PlusX => DVec3::X,
            Self::MinusX => DVec3::NEG_X,
            Self::PlusY => DVec3::Y,
            Self::MinusY => DVec3::NEG_Y,
            Self::PlusZ => DVec3::Z,
            Self::MinusZ => DVec3::NEG_Z,
        }
    }

    /// The label the crosshair writes in front of its one field: `+X`, `-Y`, …
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::PlusX => "+X",
            Self::MinusX => "-X",
            Self::PlusY => "+Y",
            Self::MinusY => "-Y",
            Self::PlusZ => "+Z",
            Self::MinusZ => "-Z",
        }
    }

    /// The label the graphical move writes in front of its one field: `+ΔX`, `-Y`…
    ///
    /// The sign is the side the pointer is on and the letter the axis it is locked to, so the field
    /// reads "this much further along this axis" - the signed distance it asks for. `Δ` is the
    /// Greek capital delta ("the change of"), a geometry symbol like the axis letters, so nothing
    /// about it is translated.
    pub(crate) fn delta_label(self) -> &'static str {
        match self {
            Self::PlusX => "+ΔX",
            Self::MinusX => "-ΔX",
            Self::PlusY => "+ΔY",
            Self::MinusY => "-ΔY",
            Self::PlusZ => "+ΔZ",
            Self::MinusZ => "-ΔZ",
        }
    }

    /// `origin` moved `distance` metres along the direction.
    ///
    /// A negative distance walks the other way, which is why the crosshair passes the value it read
    /// straight in: the line the user types and the point it places are one number.
    pub(crate) fn offset(self, origin: DVec3, distance: f64) -> DVec3 {
        origin + self.unit() * distance
    }
}

/// The world axis through `origin` the pointer is running along, picked in **screen space**.
///
/// The three axes are projected the way the overlay draws them, so the answer is the line the pointer
/// runs along on the picture - straight up is `+Z`, straight down `-Z`, along the projected `X` or `Y`
/// line is `±X` / `±Y`. Picking on the ground point instead could never reach a height, because the
/// pointer's vertical motion is turned into depth by that plane.
///
/// `pointer` and `size` are in points, measured from the top-left corner of the viewport - the space
/// [`OrbitCamera::project`] works in. A pointer standing on the first end, or one whose axis is drawn
/// as a dot, picks nothing (the caller keeps the axis it had).
pub(crate) fn pick_axis(
    pointer: Vec2,
    origin: DVec3,
    camera: &OrbitCamera,
    size: Vec2,
    mode: ViewProjection,
) -> Option<AxisDirection> {
    let centre = camera.project(world(origin), size, mode)?;
    // Sampled at the first end's own depth, so the length on screen does not depend on the zoom.
    let reach = f64::from(centre.depth.max(0.0)) * f64::from(AXIS_PICK_REACH);
    // An axis that cannot be projected lands on the first end: a zero direction `towards` skips.
    let drawn = |axis: AxisDirection| -> Vec2 {
        camera
            .project(world(axis.offset(origin, reach)), size, mode)
            .map_or(Vec2::ZERO, |tip| tip.position - centre.position)
    };
    AxisDirection::towards(
        pointer - centre.position,
        [
            (AxisDirection::PlusX, drawn(AxisDirection::PlusX)),
            (AxisDirection::PlusY, drawn(AxisDirection::PlusY)),
            (AxisDirection::PlusZ, drawn(AxisDirection::PlusZ)),
        ],
    )
}

/// The ghost marker that previews where the next node would land.
///
/// `pub(super)` because it appears in the query of [`preview_node`], whose ordering the beam
/// tool's magnet depends on.
#[derive(Component)]
pub(super) struct NodeGhost;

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
            // The ghost is the node about to be created, so it follows the one colour every
            // node is drawn with - and its transparency (`nodes ghost opacity`). One material
            // edit per change, not per frame.
            .add_systems(
                Update,
                follow_node_display.run_if(resource_changed::<NodeDisplay>),
            );
    }
}

/// Keeps the ghost marker on the point the next click would use.
///
/// This is view state: the ghost is not part of the model, it writes its own
/// transform and it asks for a redraw only when the point it shows actually moved.
/// The point is published in [`NodeTool::cursor`] as well, so the creation crosshair
/// draws itself where the node would land and its three fields can read the coordinates.
/// A pointer that is away from the view freezes the marker where it was (`pointer_away`)
/// instead of hiding it, so the point the next click would use does not blink out while
/// the user reaches for the console.
///
/// With `snap middle` on, the middle of the member the pointer captures is the point the next
/// click would use - published in [`NodeTool::middle`] for the overlay's triangle and for the
/// magnet - so a node can be placed exactly halfway along a member, which cuts it in two.
#[allow(clippy::too_many_arguments)]
pub(super) fn preview_node(
    mut tool: ResMut<NodeTool>,
    capture: Res<UiPointerCapture>,
    aim: Res<AimConstraint>,
    windows: Query<&Window, With<PrimaryWindow>>,
    view: Res<TilesView>,
    cameras: Query<(&Camera, &GlobalTransform), With<Camera3d>>,
    poses: Query<&OrbitCamera>,
    projection: Res<ViewProjection>,
    model: Res<Model>,
    grid: Res<GridSettings>,
    snap: Res<SnapSettings>,
    nodes: Res<NodeDisplay>,
    mut ghost: Query<(&mut Transform, &mut Visibility), With<NodeGhost>>,
    mut shown: Local<Option<DVec3>>,
    mut redraw: MessageWriter<RequestRedraw>,
) {
    let pointer = pointer_position(&windows);
    // A pointer that is away from the 3D view is not read at all: the ghost keeps the point it shows,
    // the way the crosshair does (`crate::ui::tool_cursor`), so the point the next click would use
    // stays where the user left it instead of blinking out.
    let away = pointer_away(tool.armed, pointer, capture.over_ui());
    let aiming = tool.armed && !away;
    // The midpoint of a member captures the pointer, like the node snapping of the beam tool: a
    // **typed** coordinate owns its axis, so nothing is captured while one is locked - but the ortho
    // mode does not own the point, so an object under the pointer wins over it
    // (`AimConstraint::lets_object_snaps`).
    let middle = if aiming && aim.lets_object_snaps() {
        middle_under_pointer(&pointer, &view, &poses, *projection, &model, &snap)
    } else {
        None
    };
    // The beam snapping captures a point **along** a member within the same radius. It answers
    // only when no middle was captured: the midpoint is the special case of the same capture, and
    // the mark the user sees must be the one the click uses.
    let beam_snap = if aiming && aim.lets_object_snaps() && middle.is_none() {
        beam_under_pointer(&pointer, &view, &poses, *projection, &model, &snap)
    } else {
        None
    };
    let target = if let Some(middle) = middle {
        Some(middle)
    } else if let Some(snap) = beam_snap {
        Some(snap.point)
    } else if aiming {
        // The axes the crosshair has locked decide where the pointer can still reach: the ground
        // plane, a vertical plane, a vertical line - or nowhere at all.
        pointer
            .and_then(|pointer| pointer_ray(&cameras, pointer))
            .and_then(|ray| aim_point(ray, *aim, scale_of(&grid, &snap)))
    } else {
        None
    };
    // The creation crosshair reads this: it appears exactly where the node would land - and the
    // overlay draws the triangle of the captured middle from the field published beside it.
    if tool.middle != middle {
        tool.middle = middle;
        redraw.write(RequestRedraw);
    }
    if tool.beam_snap != beam_snap {
        tool.beam_snap = beam_snap;
        redraw.write(RequestRedraw);
    }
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
        // The pointer is away from the view: the ghost keeps the point it shows, so the marker is
        // still there - where the pointer left it - when the user comes back.
        None if away => {}
        None => {
            *shown = None;
            if *visibility != Visibility::Hidden {
                *visibility = Visibility::Hidden;
                redraw.write(RequestRedraw);
            }
        }
    }
}

/// Whether the pointer is away from the 3D view, so the ghost keeps the point it shows.
///
/// Away means: over a panel (the panels publish their own hit test), over another window, or outside
/// the window altogether - the window reports no cursor position then (`CursorLeft`). A tool that is
/// put down owns no ghost to keep, and a pointer that *is* on the view always has something to say: a
/// ray with no answer (a view edge-on to the ground) hides the ghost instead of freezing it.
fn pointer_away(armed: bool, pointer: Option<Vec2>, over_ui: bool) -> bool {
    armed && (pointer.is_none() || over_ui)
}

/// The ray through `pointer`, in world space.
fn pointer_ray(
    cameras: &Query<(&Camera, &GlobalTransform), With<Camera3d>>,
    pointer: Vec2,
) -> Option<Ray3d> {
    let (camera, transform) = cameras.single().ok()?;
    camera.viewport_to_world(transform, pointer).ok()
}

/// The middle of the member the pointer captures, while `snap middle` is on.
///
/// The capture zone is the same `SnapSettings::node_radius()` the node snapping uses, so the
/// two magnets of the editing tools answer to one distance. The projection measures from the
/// 3D pane's top-left, so the pointer is read in the pane's space, exactly like the picking.
fn middle_under_pointer(
    pointer: &Option<Vec2>,
    view: &TilesView,
    poses: &Query<&OrbitCamera>,
    projection: ViewProjection,
    model: &Model,
    snap: &SnapSettings,
) -> Option<DVec3> {
    if !snap.middle {
        return None;
    }
    let pointer = (*pointer)?;
    let viewport = view.viewport()?;
    let size = Vec2::new(viewport.width(), viewport.height());
    let local = pointer - Vec2::new(viewport.min.x, viewport.min.y);
    let pose = poses.single().ok()?;
    snap_beam_middle(model, pose, size, projection, local, snap.node_radius())
        .map(|(_, middle)| middle)
}

/// The point of the member the pointer captures, while `snap beam` is on.
///
/// The sibling of [`middle_under_pointer`], in the same capture zone: the point of the member
/// under the pointer slides along it, so the node tool's ghost - and the crosshair - follow the
/// member instead of the ground.
fn beam_under_pointer(
    pointer: &Option<Vec2>,
    view: &TilesView,
    poses: &Query<&OrbitCamera>,
    projection: ViewProjection,
    model: &Model,
    snap: &SnapSettings,
) -> Option<BeamSnap> {
    if !snap.beam {
        return None;
    }
    let pointer = (*pointer)?;
    let viewport = view.viewport()?;
    let size = Vec2::new(viewport.width(), viewport.height());
    let local = pointer - Vec2::new(viewport.min.x, viewport.min.y);
    let pose = poses.single().ok()?;
    snap_beam(model, pose, size, projection, local, snap.node_radius())
}

/// Where the pointer aims, given what the creation crosshair has locked.
///
/// Nothing locked, the aim is the ground plane - the point a click has always used, on the grid while
/// snapping is on. A locked `x` pins the aim to the vertical plane it spans, so `y` and `z` keep
/// following the pointer; a locked `y` as well pins it to the vertical line through the two, where only
/// `z` moves; with every axis locked the pointer has nothing left to say.
///
/// The ortho lock (`AimConstraint::Ortho`) stays on the one axis the pointer picked (`pick_axis`): the
/// aim is the point of that axis nearest the ray, so the far end of the member follows the pointer along
/// the line - up and down for `±Z`, along the ground for `±X` / `±Y`. Only the free ground coordinate is
/// grid-snapped, and the end stays on the side the field names, so the ghost never jumps behind its
/// first end.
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
        AimConstraint::Ortho { origin, axis } => {
            let unit = axis.unit();
            let point = origin + unit * axis_point(ray, origin, unit)?;
            let point = match axis {
                // Only the coordinate the pointer is free to move along goes on the grid.
                AxisDirection::PlusX | AxisDirection::MinusX => {
                    DVec3::new(snap_coordinate(point.x, scale), point.y, point.z)
                }
                AxisDirection::PlusY | AxisDirection::MinusY => {
                    DVec3::new(point.x, snap_coordinate(point.y, scale), point.z)
                }
                AxisDirection::PlusZ | AxisDirection::MinusZ => point,
            };
            // The far end stays on the side the field names: a pointer that crossed over leaves it on
            // the first end - the zero-length member the model refuses - instead of jumping behind it.
            Some(if (point - origin).dot(unit) > 0.0 {
                point
            } else {
                origin
            })
        }
    }
}

/// `value` on the nearest grid line, when snapping is on.
///
/// Only a coordinate the pointer is free to move is snapped: a locked one is left alone.
pub(super) fn snap_coordinate(value: f64, scale: Option<f32>) -> f64 {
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
    axis_point(ray, DVec3::new(x, y, 0.0), DVec3::Z)
}

/// Where on the axis `origin + t · direction` the ray passes closest, as the parameter `t`.
///
/// The ray and the axis need not meet - the pointer is rarely exactly on the line - so the answer is
/// the point of the axis nearest the ray, which is what "follow the pointer along this line" means.
/// Both directions are unit vectors: solving the closest pair of the two lines gives `t` and the
/// distance of that point along the ray, and a point **behind** the camera is no answer at all. A ray
/// running along the axis (a view looking down it) does not say where on it the point is either, which
/// is the `1 − (u·d)²` guard.
fn axis_point(ray: Ray3d, origin: DVec3, direction: DVec3) -> Option<f64> {
    // `Dir3` derefs to `Vec3`; the axis is an `f64` direction, so the solution is taken in `f64`.
    let aim = DVec3::new(
        ray.direction.x.into(),
        ray.direction.y.into(),
        ray.direction.z.into(),
    );
    let start = DVec3::new(
        ray.origin.x.into(),
        ray.origin.y.into(),
        ray.origin.z.into(),
    );
    let offset = origin - start;
    let along = direction.dot(aim);
    let denominator = 1.0 - along * along;
    if denominator.abs() < f64::from(GRAZING) {
        return None;
    }
    let to_axis = direction.dot(offset);
    let to_ray = aim.dot(offset);
    let parameter = (along * to_ray - to_axis) / denominator;
    // How far along the ray that closest point lies: behind the camera is no answer.
    let depth = to_ray + along * parameter;
    (depth > 0.0).then_some(parameter)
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
    let material = materials.add(ghost_material(*nodes));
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

/// The material of the ghost: the node colour, at the transparency `nodes ghost opacity` sets.
///
/// Unlit and blended like the markers it previews, so the ghost is the node as it will look -
/// only translucent, which is what tells it from a node that exists.
fn ghost_material(nodes: NodeDisplay) -> StandardMaterial {
    StandardMaterial {
        base_color: Color::srgba_u8(
            nodes.color().r(),
            nodes.color().g(),
            nodes.color().b(),
            nodes.ghost_alpha(),
        ),
        unlit: true,
        alpha_mode: AlphaMode::Blend,
        ..default()
    }
}

/// Repaints the ghost when the node display changes - its colour or its transparency - so the
/// preview never promises a node the tool will not create.
fn follow_node_display(
    nodes: Res<NodeDisplay>,
    ghost: Res<GhostMaterial>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut redraw: MessageWriter<RequestRedraw>,
) {
    let Some(mut material) = materials.get_mut(&ghost.0) else {
        return;
    };
    let base_color = ghost_material(*nodes).base_color;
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
    horizontal_point(ray, 0.0)
}

/// Where `ray` meets the horizontal plane `z = height`, or `None` when it never does.
///
/// The graphical move aims the clicked node on the plane **through the node** (`height` is its own
/// `z`), so a node can slide horizontally without ever changing its height. A ray parallel to the
/// plane - a view exactly edge-on to it - says nothing about where it would land.
pub(super) fn horizontal_point(ray: Ray3d, height: f64) -> Option<Vec3> {
    // `Dir3` derefs to `Vec3`.
    let direction = *ray.direction;
    if direction.z.abs() < GRAZING {
        return None;
    }
    let distance = (height as f32 - ray.origin.z) / direction.z;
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

    /// Whether `a` and `b` are the same point, up to the `f32` precision a ray direction carries.
    fn close(a: DVec3, b: DVec3) -> bool {
        (a - b).length() < 1e-5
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
    fn a_locked_coordinate_keeps_the_magnet_off_but_the_ortho_mode_does_not() {
        // The tools capture an object only while no **coordinate** is locked, so the ring they draw
        // always promises an end the tool can really land on...
        assert!(AimConstraint::Ground.lets_object_snaps());
        assert!(!AimConstraint::Plane(1.0).lets_object_snaps());
        assert!(!AimConstraint::Line { x: 1.0, y: 2.0 }.lets_object_snaps());
        assert!(!AimConstraint::Point(DVec3::ZERO).lets_object_snaps());
        // ... but the ortho mode is only the line the pointer runs along: a node, a middle or a
        // point along a member under the pointer wins over it (`snap ortho` never hides an object).
        assert!(
            AimConstraint::Ortho {
                origin: DVec3::ZERO,
                axis: AxisDirection::PlusX
            }
            .lets_object_snaps()
        );
    }

    #[test]
    fn a_pointer_away_from_the_view_leaves_the_ghost_where_it_was() {
        let on_the_view = Some(Vec2::new(120.0, 80.0));
        // On the view the ghost follows the pointer ...
        assert!(!pointer_away(true, on_the_view, false));
        // ... over a panel, over another window or outside the window (no cursor position) it keeps
        // the point it shows, so the marker is still there when the user comes back ...
        assert!(pointer_away(true, on_the_view, true));
        assert!(pointer_away(true, None, false));
        assert!(pointer_away(true, None, true));
        // ... and a tool that is put down has no ghost to keep: that one is hidden instead.
        assert!(!pointer_away(false, on_the_view, false));
        assert!(!pointer_away(false, None, true));
    }

    #[test]
    fn the_axis_is_the_projected_line_the_pointer_runs_along() {
        // `X` is drawn to the right, `Y` up and `Z` up and to the right, as a perspective camera draws
        // them; the pointer then picks the line it runs along, never the one it merely points at.
        let axes = [
            (AxisDirection::PlusX, Vec2::new(60.0, 0.0)),
            (AxisDirection::PlusY, Vec2::new(0.0, -60.0)),
            (AxisDirection::PlusZ, Vec2::new(42.0, -42.0)),
        ];
        assert_eq!(
            AxisDirection::towards(Vec2::new(40.0, 0.0), axes),
            Some(AxisDirection::PlusX)
        );
        assert_eq!(
            AxisDirection::towards(Vec2::new(0.0, -40.0), axes),
            Some(AxisDirection::PlusY)
        );
        assert_eq!(
            AxisDirection::towards(Vec2::new(30.0, -30.0), axes),
            Some(AxisDirection::PlusZ)
        );
        // The other side of a line is the other direction of the same axis.
        assert_eq!(
            AxisDirection::towards(Vec2::new(-40.0, 0.0), axes),
            Some(AxisDirection::MinusX)
        );
        assert_eq!(
            AxisDirection::towards(Vec2::new(0.0, 40.0), axes),
            Some(AxisDirection::MinusY)
        );
        assert_eq!(
            AxisDirection::towards(Vec2::new(-30.0, 30.0), axes),
            Some(AxisDirection::MinusZ)
        );

        // Two axes drawn the same way tie, and the tie resolves in `X`, then `Y`, then `Z` order.
        let tied = [
            (AxisDirection::PlusX, Vec2::new(60.0, 0.0)),
            (AxisDirection::PlusY, Vec2::new(60.0, 0.0)),
            (AxisDirection::PlusZ, Vec2::new(0.0, 60.0)),
        ];
        assert_eq!(
            AxisDirection::towards(Vec2::new(40.0, 0.0), tied),
            Some(AxisDirection::PlusX)
        );

        // A pointer on the first end points along nothing, and neither does an axis drawn as a dot.
        assert_eq!(AxisDirection::towards(Vec2::new(2.0, -2.0), axes), None);
        let flat = [
            (AxisDirection::PlusX, Vec2::ZERO),
            (AxisDirection::PlusY, Vec2::ZERO),
            (AxisDirection::PlusZ, Vec2::ZERO),
        ];
        assert_eq!(AxisDirection::towards(Vec2::new(40.0, 0.0), flat), None);
    }

    #[test]
    fn every_axis_direction_is_a_unit_vector_with_a_label_and_a_step() {
        let directions = [
            AxisDirection::PlusX,
            AxisDirection::MinusX,
            AxisDirection::PlusY,
            AxisDirection::MinusY,
            AxisDirection::PlusZ,
            AxisDirection::MinusZ,
        ];
        let labels = ["+X", "-X", "+Y", "-Y", "+Z", "-Z"];
        let delta_labels = ["+ΔX", "-ΔX", "+ΔY", "-ΔY", "+ΔZ", "-ΔZ"];
        for ((direction, label), delta_label) in
            directions.into_iter().zip(labels).zip(delta_labels)
        {
            assert_eq!(direction.label(), label);
            // The move's one field names the same sign and the same axis, one delta further.
            assert_eq!(direction.delta_label(), delta_label);
            assert!((direction.unit().length() - 1.0).abs() < 1e-9, "{label}");
            // The two directions of an axis are each other's opposite, and a step is the offset the
            // crosshair places its second end with - so the pair cannot drift apart.
            let opposite = direction.turned(true);
            assert_eq!(opposite.turned(true), direction);
            assert_eq!(opposite.unit(), -direction.unit());
            assert_eq!(direction.turned(false).label(), label);
            let origin = DVec3::new(1.0, -2.0, 3.0);
            assert_eq!(
                direction.offset(origin, 2.0),
                origin + direction.unit() * 2.0
            );
            // A negative distance walks the other way, which is what the field allows.
            assert_eq!(
                direction.offset(origin, -2.0),
                origin - direction.unit() * 2.0
            );
        }
    }

    #[test]
    fn the_ortho_aim_is_the_point_of_the_axis_nearest_the_ray() {
        // A vertical ray two metres to the side of the `X` axis: the aim is the point of the axis right
        // below it, not the ground point the ray would make.
        let aim = aim_point(
            ray(Vec3::new(4.0, 2.0, 4.0), Vec3::NEG_Z),
            AimConstraint::Ortho {
                origin: DVec3::ZERO,
                axis: AxisDirection::PlusX,
            },
            None,
        )
        .expect("the axis is in front of the camera");
        assert_eq!(aim, DVec3::new(4.0, 0.0, 0.0));

        // The same for `-Y`: the member runs away from the first end, along the axis.
        let aim = aim_point(
            ray(Vec3::new(1.0, -3.0, 4.0), Vec3::NEG_Z),
            AimConstraint::Ortho {
                origin: DVec3::ZERO,
                axis: AxisDirection::MinusY,
            },
            None,
        )
        .expect("the axis is in front of the camera");
        assert_eq!(aim, DVec3::new(0.0, -3.0, 0.0));

        // The vertical axis: the ray passes one metre above a first end three metres up, so the far end
        // is the point of the axis nearest the pointer - the height the pointer shows, not the ground.
        let aim = aim_point(
            ray(Vec3::new(3.0, 2.0, 5.0), Vec3::new(-2.0, 0.0, -1.0)),
            AimConstraint::Ortho {
                origin: DVec3::new(1.0, 2.0, 3.0),
                axis: AxisDirection::PlusZ,
            },
            None,
        )
        .expect("the ray passes the axis");
        assert!(close(aim, DVec3::new(1.0, 2.0, 4.0)), "{aim:?}");

        // A ray running along the axis says nothing about where on it the point is, and one pointing
        // away from it has no closest point in front of the camera.
        assert_eq!(
            aim_point(
                ray(Vec3::new(-3.0, 0.0, 0.0), Vec3::X),
                AimConstraint::Ortho {
                    origin: DVec3::ZERO,
                    axis: AxisDirection::PlusX,
                },
                None
            ),
            None
        );
        assert_eq!(
            aim_point(
                ray(Vec3::new(5.0, 2.0, 0.0), Vec3::Z),
                AimConstraint::Ortho {
                    origin: DVec3::ZERO,
                    axis: AxisDirection::PlusX,
                },
                None
            ),
            None
        );
    }

    #[test]
    fn the_ortho_aim_stays_on_the_side_its_field_names() {
        // The pointer is on the `+X` side while the field says `-X`: the far end stays on the first end
        // rather than jumping behind it.
        assert_eq!(
            aim_point(
                ray(Vec3::new(4.0, 2.0, 4.0), Vec3::NEG_Z),
                AimConstraint::Ortho {
                    origin: DVec3::ZERO,
                    axis: AxisDirection::MinusX,
                },
                None
            ),
            Some(DVec3::ZERO)
        );
    }

    #[test]
    fn the_ortho_aim_snaps_only_the_coordinate_the_pointer_moves() {
        // A ground axis: the free coordinate goes on the grid, like every other aim on the ground.
        let aim = aim_point(
            ray(Vec3::new(1.2, 0.0, 4.0), Vec3::NEG_Z),
            AimConstraint::Ortho {
                origin: DVec3::ZERO,
                axis: AxisDirection::PlusX,
            },
            Some(0.5),
        )
        .expect("the axis is in front of the camera");
        assert!((aim.x - 1.0).abs() < 1e-6, "{aim:?}");
        assert_eq!((aim.y, aim.z), (0.0, 0.0));

        // The height is never snapped: a member drawn upwards keeps the height the pointer shows.
        let aim = aim_point(
            ray(Vec3::new(3.0, 2.0, 5.0), Vec3::new(-2.0, 0.0, -1.0)),
            AimConstraint::Ortho {
                origin: DVec3::new(1.0, 2.0, 3.0),
                axis: AxisDirection::PlusZ,
            },
            Some(1.0),
        )
        .expect("the ray passes the axis");
        assert!(close(aim, DVec3::new(1.0, 2.0, 4.0)), "{aim:?}");
    }

    /// A viewport the picks are measured in, in points.
    fn viewport() -> Vec2 {
        Vec2::new(800.0, 600.0)
    }

    #[test]
    fn the_axis_follows_the_pointer_on_screen() {
        let camera = OrbitCamera::default_pose();
        let origin = DVec3::ZERO;
        let mode = ViewProjection::Perspective;
        let centre = camera
            .project(world(origin), viewport(), mode)
            .expect("the first end is on screen")
            .position;
        for axis in [
            AxisDirection::PlusX,
            AxisDirection::PlusY,
            AxisDirection::PlusZ,
        ] {
            // The pointer sits on the line the axis is drawn on, sixty points from the first end.
            let tip = camera
                .project(world(axis.offset(origin, 1.0)), viewport(), mode)
                .expect("the axis is on screen")
                .position;
            let heading = (tip - centre).normalize();
            assert_eq!(
                pick_axis(centre + heading * 60.0, origin, &camera, viewport(), mode),
                Some(axis),
                "{axis:?} is not picked along its own line"
            );
            // The other side of the same line is the other direction of that axis.
            assert_eq!(
                pick_axis(centre - heading * 60.0, origin, &camera, viewport(), mode),
                Some(axis.turned(true)),
                "{axis:?} is not picked backwards"
            );
        }
        // A pointer standing on the first end picks nothing: the crosshair keeps the axis it had.
        assert_eq!(pick_axis(centre, origin, &camera, viewport(), mode), None);
    }

    #[test]
    fn the_top_and_the_bottom_of_the_first_end_pick_the_height() {
        // The request in one test: in the ordinary view, moving above the first end draws `+Z` and
        // moving below it `-Z`. The projected `Z` axis is exactly vertical (`OrbitCamera::up` is the
        // world `+Z`), so straight up is its own line.
        let camera = OrbitCamera::default_pose();
        let origin = DVec3::ZERO;
        let mode = ViewProjection::Perspective;
        let centre = camera
            .project(world(origin), viewport(), mode)
            .expect("the first end is on screen")
            .position;
        assert_eq!(
            pick_axis(
                centre + Vec2::new(0.0, -60.0),
                origin,
                &camera,
                viewport(),
                mode
            ),
            Some(AxisDirection::PlusZ)
        );
        assert_eq!(
            pick_axis(
                centre + Vec2::new(0.0, 60.0),
                origin,
                &camera,
                viewport(),
                mode
            ),
            Some(AxisDirection::MinusZ)
        );
    }

    #[test]
    fn an_axis_aiming_at_the_camera_is_not_pickable() {
        use crate::viewport::orbit::ViewAxis;
        // The top view: `Z` is drawn as a dot, so the pointer can only run along the ground axes.
        let camera = OrbitCamera::default_pose().with_view_axis(ViewAxis::PosZ);
        let origin = DVec3::ZERO;
        let mode = ViewProjection::Perspective;
        let centre = camera
            .project(world(origin), viewport(), mode)
            .expect("the first end is on screen")
            .position;
        let picked = pick_axis(
            centre + Vec2::new(0.0, -80.0),
            origin,
            &camera,
            viewport(),
            mode,
        );
        assert!(
            picked
                .is_some_and(|axis| !matches!(axis, AxisDirection::PlusZ | AxisDirection::MinusZ)),
            "{picked:?} was picked in a plan view"
        );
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
