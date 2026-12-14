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
//! Two more captures answer to the same radius, and neither moves the pointer: `snap middle` takes
//! the **midpoint** of the member under it (marked with a triangle), and `snap beam` takes **any point
//! along** it (marked with an hourglass) - so the crosshair slides on the member and the crosshair asks
//! the distance from its start. The point is recovered from the projection itself, so a perspective
//! view puts the crosshair exactly under the pointer.
//!
//! The member being drawn is **ghosted**: the tool keeps one translucent cylinder in the scene,
//! between the first end the creation crosshair holds (`BeamTool::ghost`, published by
//! `crate::ui::tool_cursor`) and the point the next click would use, painted in the colour of the
//! group the member will join (the **current group**) and the thickness `BeamDisplay` gives it, at
//! the transparency `beams ghost opacity` sets. It is view state - the member itself appears when
//! the queued `model beam add` reaches the model, opaque and in the same style.
//!
//! The world is Z-up, so the ground plane is `z = 0` and a beam drawn in the air is a beam whose ends
//! are existing nodes.

use bevy::ecs::system::NonSendMarker;
use bevy::input::mouse::MouseButton;
use bevy::light::NotShadowCaster;
use bevy::material::AlphaMode;
use bevy::math::DVec3;
use bevy::prelude::*;
use bevy::window::{PrimaryWindow, RequestRedraw};
use bevy::winit::WINIT_WINDOWS;
use bevy_egui::egui::Color32;
use winit::dpi::LogicalPosition;

use crate::app::input::{TilesView, UiPointerCapture};
use crate::app::settings::{
    BeamDisplay, BeamSnap, BeamTool, GridSettings, NodeDisplay, NodeTool, SnapSettings,
};
use crate::model::Model;

use super::node_tool::{AimConstraint, aim_point, preview_node, scale_of};
use super::orbit::{OrbitCamera, ViewProjection, sync_camera};
use super::selection::{snap_beam, snap_beam_middle, snap_node, world};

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
        // The ghost of a member being drawn: the same translucent cylinder the real beams use,
        // moved by the aiming pass below.
        app.add_systems(Startup, spawn_ghost).add_systems(
            Update,
            (
                preview_beam,
                magnetize_cursor,
                // The ghost asks for a redraw only when what it shows changed, and it is only
                // touched when the crosshair published another member or the beams are drawn
                // differently - so an idle shell stays asleep.
                preview_ghost.run_if(ghost_inputs_changed),
            )
                .chain()
                .after(sync_camera)
                // The node tool captures the middle of a member as well, and the magnet carries the
                // pointer onto whichever capture this frame published.
                .after(preview_node),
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
    let (cursor, snapped, middle, beam_snap) = transients(aim);
    if tool.cursor != cursor
        || tool.snap != snapped
        || tool.middle != middle
        || tool.beam_snap != beam_snap
    {
        tool.cursor = cursor;
        tool.snap = snapped;
        tool.middle = middle;
        tool.beam_snap = beam_snap;
        redraw.write(RequestRedraw);
    }
}

/// The four transients the tool publishes for one frame, from where the pointer aims.
///
/// `cursor` is the point the **next click** would use, live from the moment the tool is
/// armed: the creation crosshair draws itself there and reads its coordinates, and once a
/// beam is being drawn it is the far end of the preview line as well. `snap` is what the
/// magnet marks: the node the pointer captured, which is what shows the user where an end
/// will land. `middle` is the other capture - the middle of the member under the pointer -
/// drawn as a small triangle and carried by the same magnet. `beam_snap` is the third: the
/// point of the member under the pointer, drawn as an hourglass, which the crosshair slides
/// along and asks the distance from the member's start for.
fn transients(
    aim: Option<Aim>,
) -> (
    Option<DVec3>,
    Option<DVec3>,
    Option<DVec3>,
    Option<BeamSnap>,
) {
    (
        aim.map(|aim| aim.point),
        aim.and_then(|aim| aim.node),
        aim.and_then(|aim| aim.middle),
        aim.and_then(|aim| aim.beam),
    )
}

/// The translucent cylinder that previews the member the creation crosshair is drawing.
#[derive(Component)]
struct BeamGhost;

/// The material the ghost is painted with, kept so the beam colour can follow it without
/// leaking a material per edit.
#[derive(Resource)]
struct BeamGhostMaterial(Handle<StandardMaterial>);

/// Spawns the single cylinder the ghost preview stretches, hidden until a member is half drawn.
///
/// It is the glyph the real members use - a unit cylinder along `+Y` - so the ghost is the member
/// as it will look: the same thickness and colour, painted translucent. A size of `0` scales it to
/// nothing, exactly like the members it previews.
fn spawn_ghost(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    beams: Res<BeamDisplay>,
    model: Res<Model>,
) {
    let material = materials.add(ghost_material(*beams, current_member_colour(&model)));
    commands.insert_resource(BeamGhostMaterial(material.clone()));
    commands.spawn((
        BeamGhost,
        Name::new("BeamGhost"),
        Mesh3d(meshes.add(Cylinder::new(1.0, 1.0).mesh())),
        MeshMaterial3d(material),
        Transform::default(),
        Visibility::Hidden,
        NotShadowCaster,
    ));
}

/// The material of the ghost: the colour of the group the member will join and the beam
/// thickness, at the transparency `beams ghost opacity` sets - the member as it will look, before
/// it exists - unlit, like the members themselves.
fn ghost_material(display: BeamDisplay, colour: Color32) -> StandardMaterial {
    StandardMaterial {
        base_color: Color::srgba_u8(colour.r(), colour.g(), colour.b(), display.ghost_alpha()),
        unlit: true,
        alpha_mode: AlphaMode::Blend,
        ..default()
    }
}

/// The colour of the member the crosshair is drawing: the one of the **current** group.
///
/// `model beam add` puts a new member in the group the status bar names (`Current Group`), so that
/// is the colour of the ghost cylinder and of the preview line - and a recolour of that group, or
/// another pick, repaints both.
pub(crate) fn current_member_colour(model: &Model) -> Color32 {
    super::beams::group_colour(model, model.current_group())
}

/// Whether the ghost has anything new to show: another member was published, or the beams are
/// drawn in another thickness or transparency, or the group the next member will join was
/// recoloured.
fn ghost_inputs_changed(tool: Res<BeamTool>, display: Res<BeamDisplay>, model: Res<Model>) -> bool {
    tool.is_changed() || display.is_changed() || model.is_changed()
}

/// Where the ghost member stands, or `None` when there is no member to draw.
///
/// The ghost is the member glyph of [`crate::viewport::beams`]: a unit cylinder turned from its own
/// `+Y` axis onto the member and scaled to the beam's radius and length, halfway between the two
/// ends. A member of no length has no direction to be turned onto, so it is not drawn - which is
/// also the frame that places an end, when the chain has already restarted on it.
fn ghost_transform(from: DVec3, to: DVec3, display: BeamDisplay) -> Option<Transform> {
    let from = world(from);
    let to = world(to);
    let axis = to - from;
    let length = axis.length();
    if length <= 0.0 {
        return None;
    }
    let radius = display.radius();
    Some(
        Transform::from_translation(from + axis * 0.5)
            .with_rotation(Quat::from_rotation_arc(Vec3::Y, axis / length))
            .with_scale(Vec3::new(radius, length, radius)),
    )
}

/// Keeps the ghost on the member the creation crosshair is drawing, in the colour of the group it
/// will join and the beams' own thickness.
///
/// View state: the ghost writes its own transform and material and asks for a redraw only when what
/// it shows actually differs, never the model - the member appears when the queued `model beam add`
/// reaches the model, opaque and in the same style. A member of no length (the frame that places an
/// end) hides the ghost instead of drawing a needle.
#[allow(clippy::too_many_arguments)]
fn preview_ghost(
    tool: Res<BeamTool>,
    display: Res<BeamDisplay>,
    model: Res<Model>,
    handle: Res<BeamGhostMaterial>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut ghost: Query<(&mut Transform, &mut Visibility), With<BeamGhost>>,
    mut painted: Local<Option<Color>>,
    mut redraw: MessageWriter<RequestRedraw>,
) {
    // The ghost promises the colour, the thickness and the transparency the member will have: one
    // material edit per change of the display or of the group, so a recolour never leaks a material
    // and an idle frame never touches the asset.
    let wanted = ghost_material(*display, current_member_colour(&model)).base_color;
    if *painted != Some(wanted) {
        *painted = Some(wanted);
        if let Some(mut material) = materials.get_mut(&handle.0) {
            material.base_color = wanted;
        }
        redraw.write(RequestRedraw);
    }

    let Ok((mut transform, mut visibility)) = ghost.single_mut() else {
        return;
    };
    match tool
        .ghost
        .and_then(|ghost| ghost_transform(ghost.from, ghost.to, *display))
    {
        Some(wanted) => {
            if transform.translation != wanted.translation
                || transform.rotation != wanted.rotation
                || transform.scale != wanted.scale
            {
                *transform = wanted;
                redraw.write(RequestRedraw);
            }
            if *visibility != Visibility::Visible {
                *visibility = Visibility::Visible;
                redraw.write(RequestRedraw);
            }
        }
        // Nothing is being drawn: the member does not exist yet, or it has just been placed.
        None => {
            if *visibility != Visibility::Hidden {
                *visibility = Visibility::Hidden;
                redraw.write(RequestRedraw);
            }
        }
    }
}

/// Moves the OS pointer onto the point the tool captured, so a click lands on it.
///
/// Two captures answer to the magnet, and both are aimed at exactly: a **node** (`snap node`,
/// the beam tool's capture of a marker within `SnapSettings::node_radius()` points) and the
/// **middle of a member** (`snap middle`, either creation tool). While one is captured the
/// pointer is put on its own screen position, so the click the user is about to make already
/// sits on it instead of a few points off it - the classic "magnetically snapping" cursor. The
/// tool keeps reading the point under the pointer as it always did, so nothing about the
/// command changes.
///
/// It is one warp per capture, not a loop: once the pointer is on the point, `magnet_target`
/// reports nothing left to do (up to the fraction of a point the platform rounds away), and the
/// app goes back to sleep.
#[allow(clippy::too_many_arguments)]
fn magnetize_cursor(
    tool: Res<BeamTool>,
    node_tool: Res<NodeTool>,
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
    let (Some(pointer), Some(captured)) =
        (window.cursor_position(), captured_point(*tool, *node_tool))
    else {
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
    let armed = tool.armed || node_tool.armed;
    let Some(target) = magnet_target(armed, node, pointer, held) else {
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

/// The point the magnet carries the pointer onto, while a tool is armed.
///
/// A captured node wins over a captured middle - a node is the handle the member hangs from,
/// and the two never disagree: the tool that captured one did not capture the other - and the
/// beam tool's capture has to be read before the node tool's only because one of them is armed.
fn captured_point(tool: BeamTool, node_tool: NodeTool) -> Option<DVec3> {
    tool.snap.or(tool.middle).or(node_tool.middle)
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

/// Where the pointer aims, and what it captured.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Aim {
    /// The point the end lands on, in metres.
    point: DVec3,
    /// The node the pointer snapped to, at its exact position, while `snap node` is on.
    node: Option<DVec3>,
    /// The middle of the member the pointer captured, while `snap middle` is on.
    middle: Option<DVec3>,
    /// The point of the member the pointer captured, while `snap beam` is on.
    beam: Option<BeamSnap>,
}

/// The point the pointer aims at, and what it captured.
///
/// With `snap node` on, a node within the snap radius captures the pointer and the end is taken
/// at its **exact** position, so the command resolves it to the node that is already there
/// instead of creating a second one a rounding error away. With `snap middle` on, the middle of
/// a member within that same radius captures it the same way, so a member starts or ends exactly
/// halfway along another one - which cuts that member in two. With both modes off the tool
/// always uses the point the pointer aims at, so a click next to a node creates a node there -
/// which is what the modes mean.
///
/// The precedence is **typed coordinate > object snap > ortho mode > free plane**. A **locked
/// field** owns its coordinate for good, so a captured point would promise an end the member
/// cannot land on and nothing is captured while one is locked. The **ortho mode** only says which
/// line the pointer runs along when nothing is under it, so a node, a middle or a point along a
/// member *does* take the far end from it (`AimConstraint::lets_object_snaps`) - reaching an
/// object is what the user pointed at.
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
    if constraint.lets_object_snaps()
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
            middle: None,
            beam: None,
        });
    }
    if constraint.lets_object_snaps()
        && snap.middle
        && let Ok(pose) = poses.single()
        && let Some((_, middle)) =
            snap_beam_middle(model, pose, size, projection, local, snap.node_radius())
    {
        return Some(Aim {
            point: middle,
            node: None,
            middle: Some(middle),
            beam: None,
        });
    }
    // The beam snapping captures a point **along** a member within the same radius: the crosshair
    // slides on the member instead of the ground, and the block asks the distance from its start.
    if constraint.lets_object_snaps()
        && snap.beam
        && let Ok(pose) = poses.single()
        && let Some(beam) = snap_beam(model, pose, size, projection, local, snap.node_radius())
    {
        return Some(Aim {
            point: beam.point,
            node: None,
            middle: None,
            beam: Some(beam),
        });
    }
    let (camera, transform) = cameras.single().ok()?;
    let ray = camera.viewport_to_world(transform, pointer).ok()?;
    Some(Aim {
        point: aim_point(ray, constraint, scale_of(grid, snap))?,
        node: None,
        middle: None,
        beam: None,
    })
}

/// The pointer position in logical points, the space the camera unprojects from.
fn pointer_position(windows: &Query<&Window, With<PrimaryWindow>>) -> Option<Vec2> {
    windows.single().ok()?.cursor_position()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::ModelEdit;

    #[test]
    fn the_ghost_is_the_member_the_crosshair_is_drawing() {
        let display = BeamDisplay {
            size: 2.0,
            ..BeamDisplay::default()
        };
        // A four-metre vertical member from the origin: halfway up, as thick as the display asks
        // (2 cm -> a 1 cm radius) and turned from the glyph's own `+Y` onto the member.
        let transform = ghost_transform(DVec3::ZERO, DVec3::new(0.0, 0.0, 4.0), display)
            .expect("a member of length is drawn");
        assert_eq!(transform.translation, Vec3::new(0.0, 0.0, 2.0));
        assert!((transform.scale.x - 0.01).abs() < 1e-6);
        assert!((transform.scale.y - 4.0).abs() < 1e-6);
        assert_eq!(transform.scale.x, transform.scale.z);
        let along = transform.rotation * Vec3::Y;
        assert!((along - Vec3::Z).length() < 1e-6, "{along:?}");

        // A member of no length has no direction to be turned onto: nothing is drawn - and that
        // is the frame that places an end, when the chain has already restarted on it.
        assert!(ghost_transform(DVec3::ONE, DVec3::ONE, display).is_none());
    }

    #[test]
    fn the_ghost_is_the_group_colour_with_transparency() {
        // The default ghost: the colour of the group the member will join - the near-white
        // default group - at `beams ghost opacity` (0.25 -> alpha 64).
        let member = Color32::from_rgb(250, 250, 250);
        let material = ghost_material(BeamDisplay::default(), member);
        assert!(material.unlit);
        assert_eq!(material.alpha_mode, AlphaMode::Blend);
        assert_eq!(
            material.base_color,
            Color::srgba_u8(250, 250, 250, 64),
            "the ghost is the member's colour at the transparency setting"
        );
        // It is transparent...
        assert_ne!(material.base_color, Color::srgba_u8(250, 250, 250, u8::MAX));
        // ... and it follows the transparency the user sets.
        let half = ghost_material(
            BeamDisplay {
                ghost_opacity: 0.5,
                ..BeamDisplay::default()
            },
            member,
        );
        assert_eq!(half.base_color, Color::srgba_u8(250, 250, 250, 128));
    }

    #[test]
    fn the_ghost_promises_the_colour_of_the_current_group() {
        let mut model = Model::default();
        assert_eq!(
            current_member_colour(&model),
            Color32::from_rgb(250, 250, 250)
        );
        // A recolour of the group repaints the ghost: the member will take that colour.
        let before = model
            .group(model.default_group())
            .expect("the default group")
            .clone();
        model
            .apply(&ModelEdit::UpdateGroup {
                before: before.clone(),
                after: before.with_color([0x10, 0x20, 0x30]),
            })
            .expect("the group exists");
        assert_eq!(
            current_member_colour(&model),
            Color32::from_rgb(0x10, 0x20, 0x30)
        );

        // Another group, picked as the current one, is what the next member promises.
        model
            .apply(&ModelEdit::AddGroup(crate::model::Group::new(
                crate::model::GroupId::new(2),
                "Walls".to_owned(),
                [0xAB, 0xCD, 0xEF],
            )))
            .expect("the id is free");
        assert!(model.set_current_group(crate::model::GroupId::new(2)));
        assert_eq!(
            current_member_colour(&model),
            Color32::from_rgb(0xAB, 0xCD, 0xEF)
        );
    }

    #[test]
    fn the_crosshair_point_is_live_and_the_magnet_only_marks_a_capture() {
        let start = DVec3::new(1.0, 2.0, 0.0);
        let on_a_node = Aim {
            point: start,
            node: Some(start),
            middle: None,
            beam: None,
        };

        // Armed and hovering a node, with no click taken yet: the point the next click
        // would use is published - the creation crosshair draws itself there - and the node
        // is marked, which is what shows the first end before it is placed.
        assert_eq!(
            transients(Some(on_a_node)),
            (Some(start), Some(start), None, None)
        );

        // Off a node the magnet marks nothing, but the ground point is still where the next
        // click would land, so the crosshair follows it.
        let on_the_ground = Aim {
            point: start,
            node: None,
            middle: None,
            beam: None,
        };
        assert_eq!(
            transients(Some(on_the_ground)),
            (Some(start), None, None, None)
        );

        // The middle of a member is the other capture: the point, and the mark it draws.
        let on_a_middle = Aim {
            point: start,
            node: None,
            middle: Some(start),
            beam: None,
        };
        assert_eq!(
            transients(Some(on_a_middle)),
            (Some(start), None, Some(start), None)
        );

        // The point of a member the beam snapping captured is the third: the crosshair stands on
        // it and the overlay draws the snap handle there.
        let snap = BeamSnap {
            beam: crate::model::BeamId::new(1),
            start: DVec3::ZERO,
            end: DVec3::new(4.0, 0.0, 0.0),
            point: start,
        };
        let on_a_member = Aim {
            point: start,
            node: None,
            middle: None,
            beam: Some(snap),
        };
        assert_eq!(
            transients(Some(on_a_member)),
            (Some(start), None, None, Some(snap))
        );

        // No pointer at all, or a pointer the UI owns: nothing is published.
        assert_eq!(transients(None), (None, None, None, None));
    }

    #[test]
    fn the_magnet_follows_a_captured_node_or_a_captured_middle() {
        let point = DVec3::new(1.0, 2.0, 0.0);
        let nothing = (BeamTool::default(), NodeTool::default());
        assert_eq!(captured_point(nothing.0, nothing.1), None);

        // The node the beam tool captured ...
        let beam = BeamTool {
            armed: true,
            snap: Some(point),
            ..BeamTool::default()
        };
        assert_eq!(captured_point(beam, NodeTool::default()), Some(point));

        // ... the middle either tool captured ...
        let middle = BeamTool {
            armed: true,
            middle: Some(point),
            ..BeamTool::default()
        };
        assert_eq!(captured_point(middle, NodeTool::default()), Some(point));
        let node_middle = NodeTool {
            armed: true,
            middle: Some(point),
            ..NodeTool::default()
        };
        assert_eq!(
            captured_point(BeamTool::default(), node_middle),
            Some(point)
        );

        // ... and a node wins over a middle, because a node is the handle that is there.
        let both = BeamTool {
            armed: true,
            snap: Some(point),
            middle: Some(DVec3::ONE),
            ..BeamTool::default()
        };
        assert_eq!(captured_point(both, NodeTool::default()), Some(point));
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
