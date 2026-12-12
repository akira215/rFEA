//! The beam tool: the modelling tool that aims the two ends of a beam.
//!
//! The tool owns neither geometry nor behaviour of its own. What it owns is the *aiming*: it turns
//! the pointer into a point of the `z = 0` plane (or into the exact position of the node under it),
//! snaps that point to the grid while the snapping mode is on, and publishes both in [`BeamTool`] so
//! the creation crosshair (`crate::ui::tool_cursor`) can draw itself there. The crosshair is what
//! places the ends: it queues the very `model beam add <x1> <y1> <z1> <x2> <y2> <z2>` line a user
//! could type, so a click and a typed line are one action and one entry on the undo history.
//!
//! **A beam always ends on a node**: an end that lands on an existing node reuses it, and one that
//! lands on nothing is created by the command. Either way the member is attached at both ends, which
//! is the invariant the model enforces.
//!
//! With `snap node` on, capturing a node is not only a read-out: the **magnet** moves the OS pointer
//! itself onto the node, so as soon as the pointer enters the capture radius the cursor is carried
//! onto that node and the click the user is about to make already lands on it.
//!
//! The world is Z-up, so the ground plane is `z = 0` and a beam drawn in the air is a beam whose ends
//! are existing nodes.

use bevy::ecs::system::NonSendMarker;
use bevy::input::mouse::MouseButton;
use bevy::math::DVec3;
use bevy::prelude::*;
use bevy::window::{PrimaryWindow, RequestRedraw};
use bevy::winit::WINIT_WINDOWS;
use winit::dpi::LogicalPosition;

use crate::app::input::{TilesView, UiPointerCapture};
use crate::app::settings::{BeamTool, GridSettings, NodeDisplay, SnapSettings};
use crate::model::Model;

use super::node_tool::{AimConstraint, aim_point, scale_of};
use super::orbit::{OrbitCamera, ViewProjection, sync_camera};
use super::selection::{snap_node, world};

/// How far from the node the pointer may still be for the magnet to move it, in points.
///
/// A warp is written in logical points and the platform rounds it to whole pixels, so the
/// pointer lands a fraction of a point away from the node instead of exactly on it. Without
/// this margin the magnet would warp by that fraction on every frame - and the app, which
/// sleeps while nothing moves, would never be idle again.
const MAGNET_REST: f32 = 1.0;

/// The beam tool: aiming at the ends of a member.
pub(crate) struct BeamToolPlugin;

impl Plugin for BeamToolPlugin {
    fn build(&self, app: &mut App) {
        // The aiming reads the camera pose, so it runs after the camera has been derived from
        // `OrbitCamera` this frame. The magnet comes last: it moves the pointer onto the node the
        // aiming pass just published.
        app.add_systems(
            Update,
            (preview_beam, magnetize_cursor).chain().after(sync_camera),
        );
    }
}

/// Keeps the point the next end would use in the tool, so the creation crosshair can draw itself.
///
/// View state: it writes its own transients and asks for a redraw only when what it shows actually
/// moved. The **magnet is live from the moment the tool is armed**: the node under the pointer is
/// captured and published for the overlay to ring, so the user sees where an end will land before
/// anything is placed.
#[allow(clippy::too_many_arguments)]
fn preview_beam(
    mut tool: ResMut<BeamTool>,
    capture: Res<UiPointerCapture>,
    aim: Res<AimConstraint>,
    windows: Query<&Window, With<PrimaryWindow>>,
    view: Res<TilesView>,
    cameras: Query<(&Camera, &GlobalTransform), With<Camera3d>>,
    poses: Query<&OrbitCamera>,
    model: Res<Model>,
    display: Res<NodeDisplay>,
    projection: Res<ViewProjection>,
    grid: Res<GridSettings>,
    snap: Res<SnapSettings>,
    mut redraw: MessageWriter<RequestRedraw>,
) {
    let aim = if tool.armed && !capture.over_ui() {
        point_under_pointer(
            &windows,
            &view,
            &cameras,
            &poses,
            &model,
            *display,
            *projection,
            &grid,
            &snap,
            *aim,
        )
    } else {
        None
    };
    let (cursor, snapped) = transients(aim);
    if tool.cursor != cursor || tool.snap != snapped {
        tool.cursor = cursor;
        tool.snap = snapped;
        redraw.write(RequestRedraw);
    }
}

/// The two transients the tool publishes for one frame, from where the pointer aims.
///
/// `cursor` is the point the **next click** would use, live from the moment the tool is
/// armed: the creation crosshair draws itself there and reads its coordinates, and once a
/// beam is being drawn it is the far end of the preview line as well. `snap` is what the
/// magnet marks: the node the pointer captured, which is what shows the user where an end
/// will land.
fn transients(aim: Option<Aim>) -> (Option<DVec3>, Option<DVec3>) {
    (aim.map(|aim| aim.point), aim.and_then(|aim| aim.node))
}

/// Moves the OS pointer onto the node the tool captured, so a click lands on that node.
///
/// `snap node` decides *which* node is captured (`snap_node`, within
/// `SnapSettings::node_radius()` points); the magnet makes that capture physical: while a node
/// is captured, the pointer is put on the node's own screen position, so the click the user is
/// about to make already sits on the node instead of a few points off it - the classic
/// "magnetically snapping" cursor. The tool keeps reading the point under the pointer as it
/// always did, so nothing about the command changes.
///
/// It is one warp per capture, not a loop: once the pointer is on the node, `magnet_target`
/// reports nothing left to do (up to the fraction of a point the platform rounds away), and the
/// app goes back to sleep.
fn magnetize_cursor(
    tool: Res<BeamTool>,
    buttons: Res<ButtonInput<MouseButton>>,
    windows: Query<(Entity, &Window), With<PrimaryWindow>>,
    view: Res<TilesView>,
    poses: Query<&OrbitCamera>,
    projection: Res<ViewProjection>,
    // The window is reachable through `WINIT_WINDOWS` only, which pins the system to the main
    // thread - the thread the event loop lives on.
    _main_thread: NonSendMarker,
) {
    let Ok((entity, window)) = windows.single() else {
        return;
    };
    let (Some(pointer), Some(captured)) = (window.cursor_position(), tool.snap) else {
        return;
    };
    let Ok(pose) = poses.single() else {
        return;
    };
    // The camera renders the 3D tile: its viewport is that pane's rectangle, the space both the
    // projection and the warp are measured in (the warp takes window points).
    let Some(viewport) = view.viewport() else {
        return;
    };
    let size = Vec2::new(viewport.width(), viewport.height());
    let node = pose
        .project(world(captured), size, *projection)
        .map(|centre| centre.position + Vec2::new(viewport.min.x, viewport.min.y));
    let held = buttons.any_pressed([MouseButton::Left, MouseButton::Right, MouseButton::Middle]);
    let Some(target) = magnet_target(tool.armed, node, pointer, held) else {
        return;
    };
    // A platform that cannot move the pointer keeps it where the user put it: `Wayland` refuses
    // a warp unless the pointer is grabbed, so the error is deliberately dropped.
    WINIT_WINDOWS.with_borrow(|windows| {
        if let Some(window) = windows.get_window(entity) {
            let _ = window.set_cursor_position(LogicalPosition::new(target.x, target.y));
        }
    });
}

/// Where the magnet moves the pointer this frame, and `None` when it leaves it alone.
///
/// `node` is the captured node's position on screen. Three things keep the pointer in the user's
/// hand: a tool that is not armed (it captures nothing), a held button (press and release have to
/// land on one spot, or the click becomes a drag), and a pointer that is already on the node (up
/// to [`MAGNET_REST`], so the rounding of the warp itself never re-triggers it).
fn magnet_target(armed: bool, node: Option<Vec2>, pointer: Vec2, held: bool) -> Option<Vec2> {
    if !armed || held {
        return None;
    }
    let node = node?;
    (pointer.distance(node) > MAGNET_REST).then_some(node)
}

/// Where the pointer aims, and the node it captured.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Aim {
    /// The point the end lands on, in metres.
    point: DVec3,
    /// The node the pointer snapped to, at its exact position, while `snap node` is on.
    node: Option<DVec3>,
}

/// The point the pointer aims at, and the node it captured.
///
/// With `snap node` on, a node within the snap radius captures the pointer and the end is taken
/// at its **exact** position, so the command resolves it to the node that is already there
/// instead of creating a second one a rounding error away. With the mode off the tool always
/// uses the point the pointer aims at, so a click next to a node creates a node there - which is
/// what the mode means.
///
/// **While an axis is locked the magnet is off**: the locked axis owns its coordinate, so a captured
/// node would promise an end the member cannot land on. The lock wins, and the aim comes from the
/// pointer's ray constrained to what is still free.
#[allow(clippy::too_many_arguments)]
fn point_under_pointer(
    windows: &Query<&Window, With<PrimaryWindow>>,
    view: &TilesView,
    cameras: &Query<(&Camera, &GlobalTransform), With<Camera3d>>,
    poses: &Query<&OrbitCamera>,
    model: &Model,
    display: NodeDisplay,
    projection: ViewProjection,
    grid: &GridSettings,
    snap: &SnapSettings,
    constraint: AimConstraint,
) -> Option<Aim> {
    let pointer = pointer_position(windows)?;
    // The camera renders the 3D tile: the projection measures from its top-left, so
    // the pointer is read in the pane's space.
    let viewport = view.viewport()?;
    let size = Vec2::new(viewport.width(), viewport.height());
    let local = pointer - Vec2::new(viewport.min.x, viewport.min.y);
    if constraint.is_free()
        && snap.node
        && let Ok(pose) = poses.single()
        && let Some(id) = snap_node(
            model,
            display,
            pose,
            size,
            projection,
            local,
            snap.node_radius(),
        )
        && let Some(node) = model.node(id)
    {
        return Some(Aim {
            point: node.position,
            node: Some(node.position),
        });
    }
    let (camera, transform) = cameras.single().ok()?;
    let ray = camera.viewport_to_world(transform, pointer).ok()?;
    Some(Aim {
        point: aim_point(ray, constraint, scale_of(grid, snap))?,
        node: None,
    })
}

/// The pointer position in logical points, the space the camera unprojects from.
fn pointer_position(windows: &Query<&Window, With<PrimaryWindow>>) -> Option<Vec2> {
    windows.single().ok()?.cursor_position()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_crosshair_point_is_live_and_the_magnet_only_marks_a_captured_node() {
        let start = DVec3::new(1.0, 2.0, 0.0);
        let on_a_node = Aim {
            point: start,
            node: Some(start),
        };

        // Armed and hovering a node, with no click taken yet: the point the next click
        // would use is published - the creation crosshair draws itself there - and the node
        // is marked, which is what shows the first end before it is placed.
        assert_eq!(transients(Some(on_a_node)), (Some(start), Some(start)));

        // Off a node the magnet marks nothing, but the ground point is still where the next
        // click would land, so the crosshair follows it.
        let on_the_ground = Aim {
            point: start,
            node: None,
        };
        assert_eq!(transients(Some(on_the_ground)), (Some(start), None));

        // No pointer at all, or a pointer the UI owns: nothing is published.
        assert_eq!(transients(None), (None, None));
    }

    #[test]
    fn the_magnet_carries_the_pointer_onto_the_node_it_captured() {
        let node = Vec2::new(120.0, 80.0);
        // Inside the snap radius the pointer is moved onto the node itself, so the click that
        // follows lands on the node and not a few points off it.
        assert_eq!(
            magnet_target(true, Some(node), Vec2::new(130.0, 84.0), false),
            Some(node)
        );

        // Once it is there it is left alone: the platform rounds a warp to whole pixels, so a
        // second warp of the same fraction would keep the app awake for ever.
        assert_eq!(magnet_target(true, Some(node), node, false), None);
        assert_eq!(
            magnet_target(true, Some(node), node + Vec2::new(0.4, -0.3), false),
            None
        );

        // Nothing captured leaves the pointer to the user ...
        assert_eq!(
            magnet_target(true, None, Vec2::new(10.0, 10.0), false),
            None
        );
        // ... a tool that is put down captures nothing, whatever is left in the resource ...
        assert_eq!(
            magnet_target(false, Some(node), Vec2::new(130.0, 84.0), false),
            None
        );
        // ... and a held button is a gesture in progress: press and release have to land on the
        // same spot, or the click the user is making would become a drag.
        assert_eq!(
            magnet_target(true, Some(node), Vec2::new(130.0, 84.0), true),
            None
        );
    }
}
