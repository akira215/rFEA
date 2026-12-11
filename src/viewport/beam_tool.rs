//! The beam tool: the modelling tool that draws beams between two points.
//!
//! The tool owns neither geometry nor behaviour of its own. Two clicks become the very
//! command a user could type - `model beam add <x1> <y1> <z1> <x2> <y2> <z2>` - so a click
//! pair and a typed line are one action and one entry on the undo history. What the tool does
//! own is the *aiming*: it turns the pointer into a point of the `z = 0` plane (or into the
//! exact position of the node under it), snaps that point to the grid while the snapping mode
//! is on, and keeps the beam being drawn in [`BeamTool`] so the overlay can preview it.
//!
//! **A beam always ends on a node**: an end that lands on an existing node reuses it, and one
//! that lands on nothing is created by the command. Either way the member is attached at both
//! ends, which is the invariant the model enforces.
//!
//! The world is Z-up, so the ground plane is `z = 0` and a beam drawn in the air is a beam
//! whose ends are existing nodes.

use bevy::input::mouse::MouseButton;
use bevy::math::DVec3;
use bevy::prelude::*;
use bevy::window::{PrimaryWindow, RequestRedraw};
use bevy_egui::input::EguiWantsInput;

use crate::app::input::UiPointerCapture;
use crate::app::settings::{
    BeamTool, GridSettings, LengthUnit, NodeDisplay, SnapSettings, UnitSettings,
};
use crate::command::CommandRequest;
use crate::model::Model;
use crate::model::units::format_length;

use super::node_tool::{ground_point, scale_of, snap_point};
use super::orbit::{OrbitCamera, ViewProjection, sync_camera};
use super::selection::snap_node;

/// How far the pointer may travel between press and release and still count as a click, in
/// logical points.
const CLICK_TOLERANCE: f32 = 4.0;

/// The beam tool: two clicks, and the beam they draw.
pub(crate) struct BeamToolPlugin;

impl Plugin for BeamToolPlugin {
    fn build(&self, app: &mut App) {
        // The picking reads the camera pose, so it runs after the camera has been derived
        // from `OrbitCamera` this frame.
        app.add_systems(
            Update,
            (place_beam, preview_beam).chain().after(sync_camera),
        );
    }
}

/// Turns two clicks into one `model beam add` line.
///
/// The first click remembers the point the member starts at; the second one queues the line
/// and starts over, so the tool keeps drawing beams until it is put down. A press the UI took,
/// a drag, or a pointer over a panel belongs to something else and is ignored.
#[allow(clippy::too_many_arguments)]
fn place_beam(
    mut tool: ResMut<BeamTool>,
    capture: Res<UiPointerCapture>,
    egui_wants: Res<EguiWantsInput>,
    buttons: Res<ButtonInput<MouseButton>>,
    windows: Query<&Window, With<PrimaryWindow>>,
    cameras: Query<(&Camera, &GlobalTransform)>,
    poses: Query<&OrbitCamera>,
    model: Res<Model>,
    display: Res<NodeDisplay>,
    projection: Res<ViewProjection>,
    grid: Res<GridSettings>,
    snap: Res<SnapSettings>,
    units: Res<UnitSettings>,
    mut press: Local<Option<Vec2>>,
    mut requests: MessageWriter<CommandRequest>,
    mut redraw: MessageWriter<RequestRedraw>,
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
    // A drag is a camera gesture, not a click - and a press the UI took belongs to the UI.
    let Some(start) = press.take() else {
        return;
    };
    if start.distance(pointer) > CLICK_TOLERANCE {
        return;
    }
    let Some(aim) = point_under_pointer(
        &windows,
        &cameras,
        &poses,
        &model,
        *display,
        *projection,
        &grid,
        &snap,
    ) else {
        return;
    };
    let point = aim.point;

    // The click pass owns `pending` only: `preview_beam` derives the preview end and the snapped
    // node from it in the same frame, so clearing the first point clears what hangs off it.
    match tool.pending {
        // The first click only remembers where the member starts.
        None => {
            tool.pending = Some(point);
            redraw.write(RequestRedraw);
        }
        Some(from) => {
            // Two clicks on one spot would be a beam with no length: the model refuses it,
            // so nothing is queued and the first point stays.
            if from != point {
                requests.write(CommandRequest::new(beam_command(from, point, units.length)));
                tool.pending = None;
            }
            redraw.write(RequestRedraw);
        }
    }
}

/// Keeps the point the next click would use in the tool, so the overlay can preview the beam.
///
/// View state: it writes its own transients and asks for a redraw only when what it shows actually
/// moved. The **magnet is live from the moment the tool is armed**: the node under the pointer is
/// captured and published for the overlay to ring before the first click, so the user sees that the
/// first end will land on that node - the preview line itself still only exists between the two
/// clicks.
#[allow(clippy::too_many_arguments)]
fn preview_beam(
    mut tool: ResMut<BeamTool>,
    capture: Res<UiPointerCapture>,
    windows: Query<&Window, With<PrimaryWindow>>,
    cameras: Query<(&Camera, &GlobalTransform)>,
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
            &cameras,
            &poses,
            &model,
            *display,
            *projection,
            &grid,
            &snap,
        )
    } else {
        None
    };
    let (cursor, snapped) = transients(tool.pending, aim);
    if tool.cursor != cursor || tool.snap != snapped {
        tool.cursor = cursor;
        tool.snap = snapped;
        redraw.write(RequestRedraw);
    }
}

/// The two transients the tool publishes for one frame, from where the pointer aims.
///
/// `snap` is what the magnet marks: it exists as soon as the tool is armed and the pointer is over a
/// node, which is what shows the user where the **first** end of the member will land. `cursor` is
/// the far end of the preview line, so it only exists after the first click was taken.
fn transients(pending: Option<DVec3>, aim: Option<Aim>) -> (Option<DVec3>, Option<DVec3>) {
    (
        pending.and(aim).map(|aim| aim.point),
        aim.and_then(|aim| aim.node),
    )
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
/// uses the ground point, so a click next to a node creates a node there - which is what the
/// mode means.
#[allow(clippy::too_many_arguments)]
fn point_under_pointer(
    windows: &Query<&Window, With<PrimaryWindow>>,
    cameras: &Query<(&Camera, &GlobalTransform)>,
    poses: &Query<&OrbitCamera>,
    model: &Model,
    display: NodeDisplay,
    projection: ViewProjection,
    grid: &GridSettings,
    snap: &SnapSettings,
) -> Option<Aim> {
    let pointer = pointer_position(windows)?;
    let window = windows.single().ok()?;
    // The camera renders the whole window: its viewport is the window's size in points,
    // which is the space the pointer is reported in as well.
    let size = Vec2::new(window.width(), window.height());
    if snap.node
        && let Ok(pose) = poses.single()
        && let Some(id) = snap_node(
            model,
            display,
            pose,
            size,
            projection,
            pointer,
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
    let point = ground_point(ray)?;
    let point = snap_point(point, scale_of(grid, snap));
    Some(Aim {
        point: DVec3::new(f64::from(point.x), f64::from(point.y), f64::from(point.z)),
        node: None,
    })
}

/// The pointer position in logical points, the space the camera unprojects from.
fn pointer_position(windows: &Query<&Window, With<PrimaryWindow>>) -> Option<Vec2> {
    windows.single().ok()?.cursor_position()
}

/// The command two clicks queue, in the project's length unit.
///
/// The line is the one the user can type, so it is also the line the console echoes and the
/// label the history shows when the beam is undone.
fn beam_command(from: DVec3, to: DVec3, unit: LengthUnit) -> String {
    format!(
        "model beam add {} {} {} {} {} {}",
        format_length(unit, from.x),
        format_length(unit, from.y),
        format_length(unit, from.z),
        format_length(unit, to.x),
        format_length(unit, to.y),
        format_length(unit, to.z)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_magnet_shows_before_the_first_click_and_the_preview_only_after_it() {
        let start = DVec3::new(1.0, 2.0, 0.0);
        let on_a_node = Aim {
            point: start,
            node: Some(start),
        };

        // Armed and hovering a node, with no click taken yet: the node is marked, and there is
        // no member to preview - which is what shows the first end before it is placed.
        assert_eq!(transients(None, Some(on_a_node)), (None, Some(start)));
        // Once the first click is in, both exist.
        assert_eq!(
            transients(Some(start), Some(on_a_node)),
            (Some(start), Some(start))
        );

        // Off a node the magnet marks nothing, and the ground point is only a preview - the
        // click that places the first end uses it without marking it.
        let on_the_ground = Aim {
            point: start,
            node: None,
        };
        assert_eq!(transients(None, Some(on_the_ground)), (None, None));
        assert_eq!(
            transients(Some(start), Some(on_the_ground)),
            (Some(start), None)
        );

        // No pointer at all, or a pointer the UI owns: nothing is shown.
        assert_eq!(transients(None, None), (None, None));
        assert_eq!(transients(Some(start), None), (None, None));
    }

    #[test]
    fn two_clicks_queue_the_line_a_user_could_type() {
        let from = DVec3::new(0.0, 0.0, 0.0);
        let to = DVec3::new(1.5, -2.0, 0.0);
        assert_eq!(
            beam_command(from, to, LengthUnit::Meter),
            "model beam add 0 0 0 1.5 -2 0"
        );
        // ... in the project's unit, so a project in millimetres draws where the pointer is
        // instead of a thousand times away.
        assert_eq!(
            beam_command(from, to, LengthUnit::Millimeter),
            "model beam add 0 0 0 1500 -2000 0"
        );
    }
}
