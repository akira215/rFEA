//! The graphical move: a click on a selected node - or on a selected member, by its middle - grabs
//! everything the selection moves.
//!
//! The gesture owns the **aiming** and the **preview**, never the change: it turns the pointer into
//! the displacement the grabbed point would take, publishes it for the block
//! (`crate::ui::move_block`) and keeps a translucent ghost of the selection where it would land.
//! Validating the block queues one `model node move by <dx> <dy> <dz>`, so aiming and a typed line
//! are one action and one undo entry (`crate::command::builtin`).
//!
//! What moves is the **moved set** of the selection (`Selection::moved_nodes`): the selected nodes,
//! plus both ends of every selected beam. A selected member therefore travels with its two nodes,
//! exactly as if they had been picked, and a member grabbed by its middle moves as a whole - the
//! middle only gives the point the fields are measured from.
//!
//! Three geometries answer, in this order - the same precedence the creation tools give their
//! captures:
//!
//! - **the ortho lock** (`snap ortho`): the grabbed point stays on one world axis through itself,
//!   the axis the pointer *runs along on the screen* (`pick_axis`, the pick the beam tool's far end
//!   uses), so a move can be a height as well as a horizontal offset;
//! - **the object snapping** (`snap node`, `snap middle`): an existing node, or the middle of a
//!   member, captures the pointer within `snap node radius`, and the grabbed point lands exactly on
//!   it - which the command turns into a **merge** (two nodes on one point are one node) or a
//!   **cut** (a node inside a member is inserted into it);
//! - **the free plane**: the horizontal plane **through the grabbed point**, so a move never
//!   changes a height, with the free coordinates on the grid while `snap grid` is on.
//!
//! The move is a gesture of the select tool, not an armed tool: it starts from a **press** on a node
//! that is already selected, or on a selected member (`crate::viewport::selection`) - the release
//! of that same press is what makes a click, so a click and a drag start the same gesture - and
//! ends on validation, `Esc` or any model change. Its ghost is the moved set as it will look - a
//! translucent marker for every moved node and a translucent member for every beam attached to one
//! or picked itself - rebuilt only when the selection changes and moved only when the displacement
//! does, so an idle shell stays asleep. The captured node or member middle is marked by the
//! selection overlay with the same ring and mid-handle triangle the creation tools use, so a move
//! promises its landing point the same way a beam end does - and the **middle of the member in
//! hand** is marked by that same hover ring, travelling with the ghost (`MoveTool::handle_point`,
//! drawn by `crate::ui::selection_overlay`): a node is grabbed where its own marker already is, a
//! member at a middle where nothing stands.

use std::collections::{BTreeSet, HashMap};

use bevy::light::NotShadowCaster;
use bevy::material::AlphaMode;
use bevy::math::DVec3;
use bevy::prelude::*;
use bevy::shape::Ray3d;
use bevy::window::{PrimaryWindow, RequestRedraw};
use bevy_egui::EguiPostUpdateSet;

use crate::app::input::{TilesView, UiPointerCapture};
use crate::app::settings::{
    BeamDisplay, BeamTool, GridSettings, NodeDisplay, NodeTool, SnapSettings,
};
use crate::model::{Beam, BeamId, Model, NodeId};

use super::beams::BeamMember;
use super::node_tool::{
    AimConstraint, AxisDirection, aim_point, horizontal_point, pick_axis, scale_of, snap_coordinate,
};
use super::nodes::NodeMarker;
use super::orbit::{OrbitCamera, ViewProjection, sync_camera};
use super::selection::{
    Selection, select_tool, snap_beam, snap_beam_middle, snap_beam_middle_excluding, snap_node,
    snap_node_excluding, world,
};

/// Which geometry the pointer gives the clicked node this frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MoveMode {
    /// The horizontal plane through the node: the block asks for `Dist` and `θ`.
    Plane,
    /// A captured node or member middle: the block asks for `ΔX`, `ΔY`, `ΔZ`.
    Snapped,
    /// The ortho lock: one axis through the node, one `Dist`.
    Axis,
}

/// What one field of a mode holds, and so how it is typed, shown and locked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    /// A length, in the project length unit.
    Length,
    /// An angle, in the project angle unit.
    Angle,
}

/// The live quantities of one aim, as the block's fields read them.
///
/// Derived from the grab every frame: the pointer decides them, and a field the user typed into
/// simply stops reading its own.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(crate) struct Live {
    /// The distance of the free plane from the clicked node, in metres.
    pub(crate) distance: f64,
    /// The angle of the free plane from `+X` towards `+Y`, in radians.
    pub(crate) angle: f64,
    /// The displacement the pointer or the capture gives, in metres (the three `Δ`s).
    pub(crate) offset: DVec3,
    /// The distance along the ortho axis, in metres - negative on the other side of the node.
    pub(crate) along: f64,
}

impl Live {
    /// The live quantities of `grab`'s aim.
    pub(crate) fn of(grab: &MoveGrab) -> Self {
        let offset = grab.target - grab.origin;
        let planar = DVec3::new(offset.x, offset.y, 0.0);
        Self {
            distance: planar.length(),
            angle: planar.y.atan2(planar.x),
            offset,
            along: offset.dot(grab.axis.unit()),
        }
    }
}

/// The point an object capture gave, and which handle marks it.
///
/// The overlay draws the same marks the creation tools draw: the ring a hover paints for a captured
/// **node** and the mid handle's triangle for a member's **middle**, so a move shows the point it
/// will land on exactly the way a beam end does.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum MoveCapture {
    /// An existing node, at its position in metres.
    Node(DVec3),
    /// The middle of a member, in metres.
    Middle(DVec3),
}

/// What the user grabbed: the node they clicked, the member whose middle they clicked, or the
/// origin point the context menu's `Move` picked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MovePivot {
    /// The clicked node, grabbed at its position.
    Node(NodeId),
    /// The clicked member, grabbed at its middle.
    Beam(BeamId),
    /// An origin the user picked: the gesture is valid while the selection moves something.
    Selection,
}

impl MovePivot {
    /// Whether the model still holds what was grabbed - a vanished pivot ends the gesture.
    fn exists(self, model: &Model) -> bool {
        match self {
            Self::Node(id) => model.node(id).is_some(),
            Self::Beam(id) => model.beam(id).is_some(),
            Self::Selection => true,
        }
    }
}

/// What an origin pick captured this frame, and which mark shows it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum OriginCapture {
    /// An existing node, at its position in metres.
    Node(DVec3),
    /// The middle of a member, in metres.
    Middle(DVec3),
    /// A point along a member (`snap beam`), in metres.
    Beam(DVec3),
}

/// The origin pick in flight: the point the crosshair stands on and the capture that marked it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct MoveOrigin {
    /// The aimed point, in metres; `None` while the pointer has no answer (an edge-on view).
    pub(crate) cursor: Option<DVec3>,
    /// The node, middle or member point the snapping captured this frame.
    pub(crate) capture: Option<OriginCapture>,
}

/// The grab in flight: the point the user grabbed, and where the pointer carries it.
///
/// Everything the block needs to phrase its fields, and nothing about what has been decided: the
/// typed values live in the block, and the displacement they describe is published back into
/// [`MoveTool::delta`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct MoveGrab {
    /// What the user clicked - the node, or the member grabbed by its middle.
    pub(crate) pivot: MovePivot,
    /// The grabbed point when the grab started, in metres. The free plane is `z = origin.z`.
    pub(crate) origin: DVec3,
    /// The point the grab would land on this frame: on the plane, on the axis or on a capture.
    pub(crate) target: DVec3,
    /// The axis the ortho lock is on, kept while the pointer stands on the grabbed point itself.
    pub(crate) axis: AxisDirection,
    /// The point an object capture gave, while that is what the target is.
    pub(crate) capture: Option<MoveCapture>,
    /// Which geometry the target came from, so the block knows which fields to show.
    pub(crate) mode: MoveMode,
    /// Whether the press that started the grab is this very frame's.
    ///
    /// The press is what starts the move (a click is a press and its release), so it must not also
    /// be the click that ends it: the block consumes this on the frame the grab appears.
    pub(crate) fresh: bool,
}

/// The graphical move: the point a click grabbed, and the displacement the block asked for.
///
/// View state, like the creation crosshair's entry: nothing here is persisted or undoable, and the
/// model changes only through the command the block queues.
#[derive(Resource, Debug, Default)]
pub(crate) struct MoveTool {
    /// The grab in flight, `None` while no move is being aimed.
    grab: Option<MoveGrab>,
    /// The origin pick in flight (`model node move` armed), `None` otherwise.
    origin: Option<MoveOrigin>,
    /// The displacement the block read from its fields, in metres: what the ghost shows and what
    /// `Enter` queues. `None` until the block has drawn a frame of the gesture.
    delta: Option<DVec3>,
    /// Whether the gesture has just ended and the scene has not caught up yet.
    ///
    /// A validated move is a queued command, so the model - and the scene derived from it - only
    /// follows on the next frame. The preview (the ghost, and the geometry it hides) therefore
    /// stands one more frame: without it the geometry would blink back to the place it is leaving,
    /// at full appearance, for the frame between the validation and the rebuild.
    lingering: bool,
}

impl MoveTool {
    /// Arms the graphical move's origin pick: the next validated point is the origin the move's
    /// fields measure from. Drops a grab in flight and any lingering preview.
    pub(crate) fn arm_origin(&mut self) {
        self.grab = None;
        self.delta = None;
        self.lingering = false;
        self.origin = Some(MoveOrigin {
            cursor: None,
            capture: None,
        });
    }

    /// Whether the move is waiting for its origin point.
    pub(crate) fn is_origin(&self) -> bool {
        self.origin.is_some()
    }

    /// The origin pick in flight, if any.
    pub(crate) fn origin(&self) -> Option<MoveOrigin> {
        self.origin
    }

    /// Records the point the origin pick aims at and the capture it took; reports whether either
    /// changed, so an idle frame writes nothing.
    pub(crate) fn publish_origin(
        &mut self,
        cursor: Option<DVec3>,
        capture: Option<OriginCapture>,
    ) -> bool {
        let Some(origin) = &mut self.origin else {
            return false;
        };
        if origin.cursor == cursor && origin.capture == capture {
            return false;
        }
        origin.cursor = cursor;
        origin.capture = capture;
        true
    }

    /// Drops the origin pick without starting a move; reports whether there was one.
    pub(crate) fn cancel_origin(&mut self) -> bool {
        self.origin.take().is_some()
    }

    /// Takes the validated origin point and starts the move from it; answers whether an origin
    /// pick was in flight.
    ///
    /// The grab starts exactly at the picked point, so the ghost and the fields begin as a no-op
    /// and the first pointer move is what offsets them - the same state a click on a selected node
    /// starts, with the selection driving what travels.
    pub(crate) fn begin_origin(&mut self, origin: DVec3) -> bool {
        if self.origin.take().is_none() {
            return false;
        }
        self.grab = Some(MoveGrab {
            pivot: MovePivot::Selection,
            origin,
            target: origin,
            axis: AxisDirection::default(),
            capture: None,
            mode: MoveMode::Plane,
            fresh: true,
        });
        self.delta = None;
        self.lingering = false;
        true
    }

    /// Grabs `pivot` for a move, and reports whether the model holds it.
    ///
    /// The grab starts exactly where the node is, so the ghost and the fields begin as a no-op and
    /// the first pointer move is what offsets them.
    pub(crate) fn grab(&mut self, pivot: NodeId, model: &Model) -> bool {
        let Some(node) = model.node(pivot) else {
            return false;
        };
        self.origin = None;
        self.grab = Some(MoveGrab {
            pivot: MovePivot::Node(pivot),
            origin: node.position,
            target: node.position,
            axis: AxisDirection::default(),
            capture: None,
            mode: MoveMode::Plane,
            fresh: true,
        });
        self.delta = None;
        self.lingering = false;
        true
    }

    /// Grabs member `beam` for a move **at its middle**, and reports whether the model holds its two
    /// ends.
    ///
    /// Grabbing a member is grabbing its two nodes: the moved set is the selection's
    /// (`Selection::moved_nodes`), so both ends travel with the same vector, and the middle only
    /// becomes the point every field is measured from - the free plane through it, the ortho axis
    /// through it, the captures from it. A member is a node with a body, and the gesture treats it
    /// as one.
    pub(crate) fn grab_beam(&mut self, beam: BeamId, model: &Model) -> bool {
        let Some(ends) = model.beam(beam) else {
            return false;
        };
        let Some((start, end)) = model.beam_ends(ends) else {
            return false;
        };
        let middle = Beam::middle(start, end);
        self.origin = None;
        self.grab = Some(MoveGrab {
            pivot: MovePivot::Beam(beam),
            origin: middle,
            target: middle,
            axis: AxisDirection::default(),
            capture: None,
            mode: MoveMode::Plane,
            fresh: true,
        });
        self.delta = None;
        self.lingering = false;
        true
    }

    /// Records that the frame the grab appeared in has been handled, so the press that started it
    /// is not read again as the click that ends it.
    pub(crate) fn settle(&mut self) {
        if let Some(grab) = &mut self.grab
            && grab.fresh
        {
            grab.fresh = false;
        }
    }

    /// The grab in flight, if any.
    pub(crate) fn grab_ref(&self) -> Option<MoveGrab> {
        self.grab
    }

    /// The point a node handle marks while the gesture runs: the **middle of the member in hand**,
    /// carried by what the gesture has travelled so far, so the ring sits on the ghost member rather
    /// than on the member it left.
    ///
    /// `None` for a node grab - a node is grabbed where its own marker already is, so its handle is
    /// the marker itself - and while no gesture is in flight. `crate::ui::selection_overlay` draws it
    /// as the ring the node snapping paints.
    pub(crate) fn handle_point(&self) -> Option<DVec3> {
        let grab = self.grab?;
        match grab.pivot {
            MovePivot::Beam(_) => Some(grab.origin + self.delta.unwrap_or(DVec3::ZERO)),
            MovePivot::Node(_) | MovePivot::Selection => None,
        }
    }

    /// Whether a move is being aimed right now.
    pub(crate) fn is_grab(&self) -> bool {
        self.grab.is_some()
    }

    /// The displacement the block asked for, once it has drawn a frame of the gesture.
    pub(crate) fn delta(&self) -> Option<DVec3> {
        self.delta
    }

    /// Records the displacement the block read from its fields; reports whether it changed.
    ///
    /// Written only when it really changed, so the ghost's change check and the reactive shell keep
    /// their meaning.
    pub(crate) fn publish_delta(&mut self, delta: DVec3) -> bool {
        if self.delta == Some(delta) {
            return false;
        }
        self.delta = Some(delta);
        true
    }

    /// Ends the gesture after it was **validated**; reports whether one was in flight.
    ///
    /// The preview stands one more frame (`lingering`): the command the block queued reaches the
    /// model on the next frame, and the geometry must not blink back to the place it is leaving in
    /// between. [`Self::cancel`] is the other ending, for a gesture that places nothing.
    pub(crate) fn end(&mut self) -> bool {
        let live = self.grab.take().is_some();
        self.origin = None;
        self.lingering = live;
        live
    }

    /// Ends the gesture **now**, leaving no preview behind; reports whether one was in flight.
    ///
    /// Used where nothing can reach the model: `Esc`, a tool taking the viewport, a model change the
    /// gesture was not started on.
    pub(crate) fn cancel(&mut self) -> bool {
        let live = self.grab.take().is_some();
        self.origin = None;
        self.delta = None;
        self.lingering = false;
        live
    }

    /// Whether the preview still stands: a grab in flight, or the frame a validated gesture bridges
    /// before the rebuilt scene takes over.
    pub(crate) fn is_previewing(&self) -> bool {
        self.grab.is_some() || self.lingering
    }

    /// Whether the gesture ended this frame and the preview is still bridging.
    pub(crate) fn is_lingering(&self) -> bool {
        self.lingering
    }

    /// Lets the preview go, once the frame that ended the gesture has been drawn.
    pub(crate) fn settle_linger(&mut self) {
        if self.lingering {
            self.lingering = false;
            self.delta = None;
        }
    }
}

/// The graphical move: the aiming of a grabbed selection, and the ghost that previews it.
pub(crate) struct MoveToolPlugin;

impl Plugin for MoveToolPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<MoveTool>()
            .init_resource::<GhostAssets>()
            // The aim reads the camera pose, the grab a click started in `select_tool` has to be
            // aimed in the same frame - and the ghost the gesture previews is **spawned in
            // `Update`**, like the scene it stands in for, so that Bevy's transform and visibility
            // propagation in `PostUpdate` see it in the very frame it appears.
            .add_systems(
                Update,
                (aim_move, rebuild_ghost, hide_moved_geometry)
                    .chain()
                    .after(sync_camera)
                    .after(select_tool),
            )
            // The block runs in the egui pass (`PostUpdate`), so the preview follows what it
            // published there: the ghost and the block's crosshair describe the same frame.
            .add_systems(
                PostUpdate,
                (follow_ghost, settle_preview)
                    .chain()
                    .after(EguiPostUpdateSet::EndPass),
            );
    }
}

/// Keeps the point the grabbed node would land on - or the point the origin pick stands on - in
/// the tool, so the block and the ghost can draw themselves.
///
/// View state: it writes its own transients and asks for a redraw only when what it shows actually
/// moved. A pointer away from the view is a **pause**, not a cancel - the aim keeps the point it
/// shows, exactly like the creation crosshair - while a tool in hand, a vanished node or a model
/// change ends the gesture instead of aiming at a state it was not started on.
#[allow(clippy::too_many_arguments)]
fn aim_move(
    mut tool: ResMut<MoveTool>,
    node_tool: Res<NodeTool>,
    beam_tool: Res<BeamTool>,
    capture: Res<UiPointerCapture>,
    windows: Query<&Window, With<PrimaryWindow>>,
    view: Res<TilesView>,
    cameras: Query<(&Camera, &GlobalTransform), With<Camera3d>>,
    poses: Query<&OrbitCamera>,
    projection: Res<ViewProjection>,
    model: Res<Model>,
    selection: Res<Selection>,
    nodes: Res<NodeDisplay>,
    grid: Res<GridSettings>,
    snap: Res<SnapSettings>,
    constraint: Res<AimConstraint>,
    mut redraw: MessageWriter<RequestRedraw>,
) {
    // A tool in hand owns the viewport: neither the origin pick nor a grab may share it.
    if node_tool.armed || beam_tool.armed {
        let dropped = tool.cancel_origin() || tool.cancel();
        if dropped {
            redraw.write(RequestRedraw);
        }
        return;
    }
    // The origin pick (`model node move` armed): the point the crosshair stands on, through the
    // snapping locks and the fields the block has locked, exactly like a creation crosshair.
    if tool.is_origin() {
        if selection.moved_nodes(&model).is_empty() {
            if tool.cancel_origin() {
                redraw.write(RequestRedraw);
            }
            return;
        }
        let Some(pointer) = windows
            .single()
            .ok()
            .and_then(|window| window.cursor_position())
        else {
            return;
        };
        // Over a panel the pointer is the panel's: the origin keeps the point it shows.
        if capture.over_ui() {
            return;
        }
        let Some(viewport) = view.viewport() else {
            return;
        };
        let size = Vec2::new(viewport.width(), viewport.height());
        let local = pointer - Vec2::new(viewport.min.x, viewport.min.y);
        let Ok(pose) = poses.single() else {
            return;
        };
        let ray = cameras
            .single()
            .ok()
            .and_then(|(camera, transform)| camera.viewport_to_world(transform, pointer).ok());
        let (cursor, captured) = aim_origin(
            pose,
            size,
            *projection,
            local,
            ray,
            &model,
            *nodes,
            &snap,
            scale_of(&grid, &snap),
            *constraint,
        );
        if tool.publish_origin(cursor, captured) {
            redraw.write(RequestRedraw);
        }
        return;
    }
    let Some(grab) = tool.grab else {
        return;
    };
    // The grabbed object may be gone (an undo, another command), and an origin-picked move has no
    // object of its own: it needs the selection to still move something. A model change moves the
    // selection out from under the origin the fields are measured from, so the gesture ends
    // rather than aiming at a state it was not started on.
    let vanished = !grab.pivot.exists(&model)
        || (matches!(grab.pivot, MovePivot::Selection) && selection.moved_nodes(&model).is_empty());
    if model.is_changed() || vanished {
        tool.cancel();
        redraw.write(RequestRedraw);
        return;
    }
    let Some(pointer) = windows
        .single()
        .ok()
        .and_then(|window| window.cursor_position())
    else {
        return;
    };
    // Over a panel the pointer is the panel's: the aim keeps the point it shows.
    if capture.over_ui() {
        return;
    }
    let Some(viewport) = view.viewport() else {
        return;
    };
    let size = Vec2::new(viewport.width(), viewport.height());
    let local = pointer - Vec2::new(viewport.min.x, viewport.min.y);
    let Ok(pose) = poses.single() else {
        return;
    };
    let ray = cameras
        .single()
        .ok()
        .and_then(|(camera, transform)| camera.viewport_to_world(transform, pointer).ok());
    // The capture never answers with a node that moves with the gesture, nor with a member that
    // hangs from one: both are about to travel with the selection. The moved set is the selection's
    // own - a selected member is its two ends - so a member grabbed by its middle excludes itself
    // and everything the selection carries.
    let moved = selection.moved_nodes(&model);
    let attached: BTreeSet<BeamId> = model
        .beams()
        .filter(|beam| moved.contains(&beam.start) || moved.contains(&beam.end))
        .map(|beam| beam.id)
        .collect();
    let (mode, target, axis, captured) = aim(
        &grab,
        pose,
        size,
        *projection,
        local,
        ray,
        &model,
        *nodes,
        &snap,
        scale_of(&grid, &snap),
        &moved,
        &attached,
    );
    if grab.mode == mode && grab.target == target && grab.axis == axis && grab.capture == captured {
        return;
    }
    tool.grab = Some(MoveGrab {
        mode,
        target,
        axis,
        capture: captured,
        ..grab
    });
    redraw.write(RequestRedraw);
}

/// Where the origin pick aims, and what it captured.
///
/// The precedence is the creation tools' one: a **typed coordinate** owns its axis, so nothing is
/// captured while a field is locked (`AimConstraint::lets_object_snaps`); otherwise an object
/// under the pointer wins (a node over a member's middle, the middle over a point along a member)
/// and the free ground plane (on the grid while `snap grid` is on) answers when nothing is
/// there. `snap ortho` does not apply to the origin: it is the first point of the gesture, and an
/// axis lock needs a point to run through.
#[allow(clippy::too_many_arguments)]
fn aim_origin(
    camera: &OrbitCamera,
    size: Vec2,
    mode: ViewProjection,
    pointer: Vec2,
    ray: Option<Ray3d>,
    model: &Model,
    display: NodeDisplay,
    snap: &SnapSettings,
    scale: Option<f32>,
    constraint: AimConstraint,
) -> (Option<DVec3>, Option<OriginCapture>) {
    if constraint.lets_object_snaps() {
        if snap.node
            && let Some(id) = snap_node(
                model,
                display,
                camera,
                size,
                mode,
                pointer,
                snap.node_radius(),
            )
            && let Some(node) = model.node(id)
        {
            return (
                Some(node.position),
                Some(OriginCapture::Node(node.position)),
            );
        }
        if snap.middle
            && let Some((_, middle)) =
                snap_beam_middle(model, camera, size, mode, pointer, snap.node_radius())
        {
            return (Some(middle), Some(OriginCapture::Middle(middle)));
        }
        if snap.beam
            && let Some(beam) = snap_beam(model, camera, size, mode, pointer, snap.node_radius())
        {
            return (Some(beam.point), Some(OriginCapture::Beam(beam.point)));
        }
    }
    // The origin has no first point to run an axis through: an ortho constraint falls back on the
    // free ground plane like no lock at all.
    let aim = match constraint {
        AimConstraint::Ortho { .. } => AimConstraint::Ground,
        other => other,
    };
    (ray.and_then(|ray| aim_point(ray, aim, scale)), None)
}

/// Where the grabbed point would land, and which geometry that came from.
///
/// Split from the system so a headless test can drive it. The precedence is the one of the editing
/// tools: the **object snapping** first - a node wins over a member's middle, because a node is a
/// handle that is really there - then the **ortho lock**, which is only the line the pointer runs
/// along when nothing is under it, and the free plane last. The axis is picked every frame while
/// the ortho mode is on, so a capture that ends leaves the move on the axis the pointer is on
/// instead of the one it had before.
/// `moved` is the set that travels with the gesture and `attached` the members it carries: neither
/// may be captured, because both are about to leave from under the pointer.
#[allow(clippy::too_many_arguments)]
fn aim(
    grab: &MoveGrab,
    camera: &OrbitCamera,
    size: Vec2,
    mode: ViewProjection,
    pointer: Vec2,
    ray: Option<Ray3d>,
    model: &Model,
    display: NodeDisplay,
    snap: &SnapSettings,
    scale: Option<f32>,
    moved: &BTreeSet<NodeId>,
    attached: &BTreeSet<BeamId>,
) -> (MoveMode, DVec3, AxisDirection, Option<MoveCapture>) {
    // The ortho axis follows the pointer all through the gesture, captured or not: it is what the
    // move falls back on the moment the pointer leaves the object it was on.
    let axis = snap
        .ortho
        .then(|| pick_axis(pointer, grab.origin, camera, size, mode))
        .flatten()
        .unwrap_or(grab.axis);
    if snap.node
        && let Some(id) = snap_node_excluding(
            model,
            display,
            camera,
            size,
            mode,
            pointer,
            snap.node_radius(),
            moved,
        )
        && let Some(node) = model.node(id)
    {
        return (
            MoveMode::Snapped,
            node.position,
            axis,
            Some(MoveCapture::Node(node.position)),
        );
    }
    if snap.middle
        && let Some((_, middle)) = snap_beam_middle_excluding(
            model,
            camera,
            size,
            mode,
            pointer,
            snap.node_radius(),
            attached,
        )
    {
        return (
            MoveMode::Snapped,
            middle,
            axis,
            Some(MoveCapture::Middle(middle)),
        );
    }
    if snap.ortho {
        let target = ray
            .and_then(|ray| {
                aim_point(
                    ray,
                    AimConstraint::Ortho {
                        origin: grab.origin,
                        axis,
                    },
                    scale,
                )
            })
            .unwrap_or(grab.target);
        return (MoveMode::Axis, target, axis, None);
    }
    let target = ray
        .and_then(|ray| horizontal_point(ray, grab.origin.z))
        .map(|point| {
            DVec3::new(
                snap_coordinate(f64::from(point.x), scale),
                snap_coordinate(f64::from(point.y), scale),
                grab.origin.z,
            )
        })
        .unwrap_or(grab.target);
    (MoveMode::Plane, target, axis, None)
}

/// A translucent marker previewing where a selected node would land.
#[derive(Component, Debug, Clone, Copy)]
struct MoveMarker {
    /// The node it stands for.
    node: NodeId,
}

/// A translucent member previewing a beam attached to the selection.
#[derive(Component, Debug, Clone, Copy)]
struct MoveMember {
    /// The node it starts at.
    start: NodeId,
    /// The node it ends at.
    end: NodeId,
}

/// The meshes and materials every ghost is drawn with, built once.
///
/// The glyphs are the unit sphere and the unit cylinder the real markers and members use, so a
/// ghost is the object as it will look - only translucent (`nodes|beams ghost opacity`). The
/// materials are a **palette keyed by the final RGBA**: a node ghost takes `nodes color` and a
/// member ghost the colour of its own group, each at its own transparency, so a recoloured group
/// repaints the members of that group and not the scene.
#[derive(Resource)]
struct GhostAssets {
    /// The unit sphere a node ghost is scaled from.
    marker_mesh: Handle<Mesh>,
    /// The unit cylinder a member ghost is scaled from.
    member_mesh: Handle<Mesh>,
    /// One translucent, unlit material per colour in use.
    palette: HashMap<[u8; 4], Handle<StandardMaterial>>,
}

impl FromWorld for GhostAssets {
    fn from_world(world: &mut World) -> Self {
        let marker_mesh = world
            .resource_mut::<Assets<Mesh>>()
            .add(Sphere::new(1.0).mesh());
        let member_mesh = world
            .resource_mut::<Assets<Mesh>>()
            .add(Cylinder::new(1.0, 1.0).mesh());
        Self {
            marker_mesh,
            member_mesh,
            palette: HashMap::new(),
        }
    }
}

impl GhostAssets {
    /// The translucent, unlit material for `rgba`, created on first use.
    fn material(
        &mut self,
        rgba: [u8; 4],
        materials: &mut Assets<StandardMaterial>,
    ) -> Handle<StandardMaterial> {
        let [red, green, blue, alpha] = rgba;
        self.palette
            .entry(rgba)
            .or_insert_with(|| {
                materials.add(StandardMaterial {
                    base_color: Color::srgba_u8(red, green, blue, alpha),
                    unlit: true,
                    alpha_mode: AlphaMode::Blend,
                    ..default()
                })
            })
            .clone()
    }
}

/// The colour a ghost marker is painted with: the `nodes ghost color` itself.
fn node_ghost_rgba(display: NodeDisplay) -> [u8; 4] {
    display.ghost_color().to_srgba_unmultiplied()
}

/// The colour a ghost member is painted with: the colour of **its group**, so the user sees which
/// members are moving, at the alpha factor of the `beams ghost color`.
fn member_ghost_rgba(model: &Model, beam: &Beam, display: BeamDisplay) -> [u8; 4] {
    let [red, green, blue, _] = super::beams::member_colour(model, beam).to_srgba_unmultiplied();
    [red, green, blue, display.ghost_color().a()]
}

/// Keeps the ghost on the selection the gesture is moving, while one is in flight.
///
/// The **set** of entities changes only with the selection, the model (a group recolour repaints
/// the members of that group) or the display (a size, a colour or a transparency) - so it is
/// rebuilt only then, and the per-frame part is [`follow_ghost`]: the reactive shell sleeps while
/// nothing changed.
#[allow(clippy::too_many_arguments)]
fn rebuild_ghost(
    mut commands: Commands,
    tool: Res<MoveTool>,
    model: Res<Model>,
    selection: Res<Selection>,
    mut assets: ResMut<GhostAssets>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    nodes: Res<NodeDisplay>,
    beams: Res<BeamDisplay>,
    markers: Query<Entity, With<MoveMarker>>,
    members: Query<Entity, With<MoveMember>>,
    mut live: Local<bool>,
    mut redraw: MessageWriter<RequestRedraw>,
) {
    let now = tool.is_previewing();
    if *live == now
        && !selection.is_changed()
        && !model.is_changed()
        && !nodes.is_changed()
        && !beams.is_changed()
    {
        return;
    }
    *live = now;
    // The set really changes here, so the frame has to be drawn: the ghost appears (or goes) and
    // the shell, which sleeps between events, would otherwise keep the previous picture.
    redraw.write(RequestRedraw);
    for entity in &markers {
        commands.entity(entity).despawn();
    }
    for entity in &members {
        commands.entity(entity).despawn();
    }
    if !now {
        return;
    }
    // Everything is spawned **where it belongs from the first frame**: the commands are applied
    // after this system, so a spawn at the default transform would flash at the world origin until
    // `follow_ghost` reached it.
    let delta = tool.delta().unwrap_or(DVec3::ZERO);
    let moved = selection.moved_nodes(&model);
    let radius = nodes.radius();
    let marker_material = assets.material(node_ghost_rgba(*nodes), &mut materials);
    for id in &moved {
        let Some(node) = model.node(*id) else {
            continue;
        };
        commands.spawn((
            MoveMarker { node: *id },
            Name::new(format!("MoveGhostNode {id}")),
            Mesh3d(assets.marker_mesh.clone()),
            MeshMaterial3d(marker_material.clone()),
            Transform::from_translation(world(node.position + delta))
                .with_scale(Vec3::splat(radius)),
            Visibility::Visible,
            NotShadowCaster,
        ));
    }
    let radius = beams.radius();
    for beam in ghosted_members(&model, &selection) {
        let (start, end) = (beam.start, beam.end);
        let (Some(from), Some(to)) = (model.node(start), model.node(end)) else {
            continue;
        };
        let moved = |node: NodeId, position: DVec3| {
            position
                + if moved.contains(&node) {
                    delta
                } else {
                    DVec3::ZERO
                }
        };
        let transform =
            member_transform(moved(start, from.position), moved(end, to.position), radius);
        // A member ghost is the colour its group paints it - the preview promises exactly what
        // the rebuilt scene will show.
        let material = assets.material(member_ghost_rgba(&model, beam, *beams), &mut materials);
        commands.spawn((
            MoveMember { start, end },
            Name::new(format!("MoveGhostBeam {}", beam.id)),
            Mesh3d(assets.member_mesh.clone()),
            MeshMaterial3d(material),
            transform.unwrap_or_default(),
            match transform {
                Some(_) => Visibility::Visible,
                None => Visibility::Hidden,
            },
            NotShadowCaster,
        ));
    }
}

/// The members the move previews: every beam **of the selection**, and every beam attached to a
/// moved node.
///
/// A member with both ends outside the moved set does not travel, but it is ghosted all the same
/// when the user picked it - the preview is the geometry of the selection, not only of what travels.
/// A member with an end inside follows that end, which is what makes the ghost show the geometry the
/// selection will have rather than a copy of the scene. Since the moved set holds both ends of a
/// selected member, a selected beam always ghosts as a whole.
fn ghosted_members<'a>(model: &'a Model, selection: &Selection) -> Vec<&'a Beam> {
    let moved = selection.moved_nodes(model);
    model
        .beams()
        .filter(|beam| {
            moved.contains(&beam.start)
                || moved.contains(&beam.end)
                || selection.contains_beam(beam.id)
        })
        .collect()
}

/// Where a ghost member stands: halfway between its two ends, turned from the glyph's own `+Y`
/// onto the member and scaled to the beam's radius and length.
///
/// A member of no length has no direction to be turned onto, so it is not drawn.
fn member_transform(from: DVec3, to: DVec3, radius: f32) -> Option<Transform> {
    let from = world(from);
    let to = world(to);
    let axis = to - from;
    let length = axis.length();
    if length <= 0.0 {
        return None;
    }
    Some(
        Transform::from_translation(from + axis * 0.5)
            .with_rotation(Quat::from_rotation_arc(Vec3::Y, axis / length))
            .with_scale(Vec3::new(radius, length, radius)),
    )
}

/// Moves the ghost onto the geometry the block asked for.
///
/// Each node ghost stands on its node's position displaced by the block's `delta`, and each member
/// ghost runs between its two ends, each displaced only when that end's node is part of the moved
/// set - so a selected member and its two ends all travel by the same vector. Only what differs is
/// written - and the frame is asked for when something moved, because the preview is scene geometry
/// and the shell sleeps between events otherwise.
#[allow(clippy::too_many_arguments)]
fn follow_ghost(
    tool: Res<MoveTool>,
    model: Res<Model>,
    selection: Res<Selection>,
    nodes: Res<NodeDisplay>,
    beams: Res<BeamDisplay>,
    mut markers: Query<(&MoveMarker, &mut Transform), Without<MoveMember>>,
    mut members: Query<(&MoveMember, &mut Transform, &mut Visibility), Without<MoveMarker>>,
    mut redraw: MessageWriter<RequestRedraw>,
) {
    if !tool.is_previewing() {
        return;
    }
    let mut moved = false;
    let delta = tool.delta().unwrap_or(DVec3::ZERO);
    let travelling = selection.moved_nodes(&model);
    let radius = nodes.radius();
    for (marker, mut transform) in &mut markers {
        let Some(node) = model.node(marker.node) else {
            continue;
        };
        let wanted = Transform::from_translation(world(node.position + delta))
            .with_scale(Vec3::splat(radius));
        if transform.translation != wanted.translation || transform.scale != wanted.scale {
            *transform = wanted;
            moved = true;
        }
    }
    let radius = beams.radius();
    for (member, mut transform, mut visibility) in &mut members {
        let moved_end = |id: NodeId, position: DVec3| {
            position
                + if travelling.contains(&id) {
                    delta
                } else {
                    DVec3::ZERO
                }
        };
        let wanted = match (model.node(member.start), model.node(member.end)) {
            (Some(start), Some(end)) => member_transform(
                moved_end(start.id, start.position),
                moved_end(end.id, end.position),
                radius,
            ),
            _ => None,
        };
        match wanted {
            Some(wanted) => {
                if transform.translation != wanted.translation
                    || transform.rotation != wanted.rotation
                    || transform.scale != wanted.scale
                {
                    *transform = wanted;
                    moved = true;
                }
                if *visibility != Visibility::Visible {
                    *visibility = Visibility::Visible;
                    moved = true;
                }
            }
            None => {
                if *visibility != Visibility::Hidden {
                    *visibility = Visibility::Hidden;
                    moved = true;
                }
            }
        }
    }
    if moved {
        redraw.write(RequestRedraw);
    }
}

/// Hides the real geometry of the move while the ghost stands in its place.
///
/// The gesture previews the **result**, so the affected nodes and beams are drawn *only* as ghosts:
/// their markers and members are made invisible - the materials, colours and sizes are the user's
/// settings, untouched - and the ghost shows them where the pointer and the fields put them. The
/// moment the move ends (validated, escaped or cancelled) everything comes back: the restored
/// markers and members of a validated move are the scene rebuilt at the new place, and those of a
/// cancelled one are the very entities the gesture hid, at the place they never left.
///
/// It writes only what differs, so a move that holds still writes nothing, and an idle frame does
/// not even walk an unchanged scene.
fn hide_moved_geometry(
    tool: Res<MoveTool>,
    selection: Res<Selection>,
    model: Res<Model>,
    mut markers: Query<(&NodeMarker, &mut Visibility), Without<BeamMember>>,
    mut members: Query<(&BeamMember, &mut Visibility), Without<NodeMarker>>,
    mut hidden: Local<bool>,
    mut redraw: MessageWriter<RequestRedraw>,
) {
    let mut changed = false;
    if !tool.is_previewing() {
        // The gesture is over: whatever it hid comes back. A restore that finds nothing hidden - the
        // scene was rebuilt with the move applied - writes nothing.
        if *hidden {
            *hidden = false;
            for (_, mut visibility) in &mut markers {
                if *visibility != Visibility::Visible {
                    *visibility = Visibility::Visible;
                    changed = true;
                }
            }
            for (_, mut visibility) in &mut members {
                if *visibility != Visibility::Visible {
                    *visibility = Visibility::Visible;
                    changed = true;
                }
            }
        }
        // The geometry came back here, so the frame has to be drawn.
        if changed {
            redraw.write(RequestRedraw);
        }
        return;
    }
    *hidden = true;
    let nodes = selection.moved_nodes(&model);
    let beams: BTreeSet<BeamId> = ghosted_members(&model, &selection)
        .into_iter()
        .map(|beam| beam.id)
        .collect();
    for (marker, mut visibility) in &mut markers {
        let wanted = if nodes.contains(&marker.node) {
            Visibility::Hidden
        } else {
            Visibility::Visible
        };
        if *visibility != wanted {
            *visibility = wanted;
            changed = true;
        }
    }
    for (member, mut visibility) in &mut members {
        let wanted = if beams.contains(&member.beam) {
            Visibility::Hidden
        } else {
            Visibility::Visible
        };
        if *visibility != wanted {
            *visibility = wanted;
            changed = true;
        }
    }
    // The geometry went ghost-only here (or came back from a change of selection), so the frame has
    // to be drawn: the shell sleeps between events.
    if changed {
        redraw.write(RequestRedraw);
    }
}

/// Lets the preview go once the frame that ended a validated move has been drawn.
///
/// The ghost and the hidden geometry stand for exactly one frame after the validation - the frame
/// the queued command reaches the model on - and this clears the flag at the end of it, so the next
/// frame draws the rebuilt scene in its full appearance.
fn settle_preview(mut tool: ResMut<MoveTool>) {
    if tool.is_lingering() {
        tool.settle_linger();
    }
}

#[cfg(test)]
mod tests {
    use bevy::math::Dir3;

    use super::*;
    use crate::model::{Beam, ModelEdit, Node};

    /// A model holding one node per `(id, position)` pair.
    fn model_with(nodes: [(u64, DVec3); 2]) -> Model {
        let mut model = Model::default();
        for (id, position) in nodes {
            model
                .apply(&ModelEdit::Add(Node::at(NodeId::new(id), position)))
                .expect("the id is free");
        }
        model
    }

    /// A model with nodes `1` and `2` and the beam that joins them.
    fn model_with_a_beam() -> Model {
        let mut model = model_with([(1, DVec3::ZERO), (2, DVec3::new(0.0, 2.0, 0.0))]);
        model
            .apply(&ModelEdit::AddBeam(Beam::between(
                BeamId::new(1),
                NodeId::new(1),
                NodeId::new(2),
            )))
            .expect("both ends exist");
        model
    }

    /// The grab a click on `pivot` starts, as the node stands in `model`.
    fn grab_of(model: &Model, pivot: u64) -> MoveGrab {
        let node = model.node(NodeId::new(pivot)).expect("the node exists");
        MoveGrab {
            pivot: MovePivot::Node(node.id),
            origin: node.position,
            target: node.position,
            axis: AxisDirection::PlusX,
            capture: None,
            mode: MoveMode::Plane,
            fresh: false,
        }
    }

    /// The screen position of `id` in `model`, seen by `camera`.
    fn centre_of(model: &Model, camera: &OrbitCamera, id: u64) -> Vec2 {
        let node = model.node(NodeId::new(id)).expect("the node exists");
        camera
            .project(
                world(node.position),
                Vec2::new(800.0, 600.0),
                ViewProjection::Perspective,
            )
            .expect("the node is in front of the camera")
            .position
    }

    /// A selection of the given node ids.
    fn selected(ids: &[u64]) -> BTreeSet<NodeId> {
        ids.iter().copied().map(NodeId::new).collect()
    }

    #[test]
    fn the_free_plane_is_the_horizontal_plane_through_the_node() {
        let model = model_with([
            (1, DVec3::new(0.0, 0.0, 2.0)),
            (2, DVec3::new(4.0, 0.0, 0.0)),
        ]);
        let camera = OrbitCamera::default_pose();
        let grab = grab_of(&model, 1);
        let ray = Ray3d::new(Vec3::new(1.2, -0.6, 6.0), Dir3::NEG_Z);
        let (mode, target, axis, captured) = aim(
            &grab,
            &camera,
            Vec2::new(800.0, 600.0),
            ViewProjection::Perspective,
            Vec2::new(400.0, 300.0),
            Some(ray),
            &model,
            NodeDisplay::default(),
            &SnapSettings::default(),
            Some(0.5),
            &selected(&[1]),
            &BTreeSet::new(),
        );

        assert_eq!(mode, MoveMode::Plane);
        assert_eq!(axis, AxisDirection::PlusX, "an axis is kept in hand");
        assert_eq!(captured, None);
        // The node keeps its own height, and the free coordinates land on the grid.
        assert_eq!(target, DVec3::new(1.0, -0.5, 2.0));
    }

    #[test]
    fn the_ortho_lock_keeps_the_clicked_node_on_one_axis() {
        let model = model_with([(1, DVec3::ZERO), (2, DVec3::new(4.0, 0.0, 0.0))]);
        let camera = OrbitCamera::default_pose();
        let snap = SnapSettings {
            ortho: true,
            ..SnapSettings::default()
        };
        // A pointer standing on the node itself picks no axis, so the one in hand is kept, and a
        // ray two metres to the side of `X` lands on the axis itself.
        let grab = grab_of(&model, 1);
        let (mode, target, axis, captured) = aim(
            &grab,
            &camera,
            Vec2::new(800.0, 600.0),
            ViewProjection::Perspective,
            centre_of(&model, &camera, 1),
            Some(Ray3d::new(Vec3::new(4.0, 2.0, 4.0), Dir3::NEG_Z)),
            &model,
            NodeDisplay::default(),
            &snap,
            None,
            &selected(&[1]),
            &BTreeSet::new(),
        );

        assert_eq!(mode, MoveMode::Axis);
        assert_eq!(axis, AxisDirection::PlusX);
        assert_eq!(captured, None);
        assert!(
            (target - DVec3::new(4.0, 0.0, 0.0)).length() < 1e-4,
            "{target:?}"
        );
    }

    #[test]
    fn an_object_snap_wins_over_the_ortho_lock() {
        // The ortho mode is only the line the pointer runs along: a node under the pointer takes
        // the moved geometry even while it is on.
        let model = model_with([(1, DVec3::ZERO), (2, DVec3::new(0.0, 2.0, 0.0))]);
        let camera = OrbitCamera::default_pose();
        let snap = SnapSettings {
            ortho: true,
            node: true,
            ..SnapSettings::default()
        };
        let grab = grab_of(&model, 1);
        let (mode, target, _, captured) = aim(
            &grab,
            &camera,
            Vec2::new(800.0, 600.0),
            ViewProjection::Perspective,
            centre_of(&model, &camera, 2),
            None,
            &model,
            NodeDisplay::default(),
            &snap,
            None,
            &selected(&[1]),
            &BTreeSet::new(),
        );
        assert_eq!(mode, MoveMode::Snapped);
        assert_eq!(target, DVec3::new(0.0, 2.0, 0.0));
        assert_eq!(captured, Some(MoveCapture::Node(DVec3::new(0.0, 2.0, 0.0))));
    }

    #[test]
    fn a_node_capture_answers_and_the_moved_nodes_are_never_captured() {
        let model = model_with([(1, DVec3::ZERO), (2, DVec3::new(0.0, 2.0, 0.0))]);
        let camera = OrbitCamera::default_pose();
        let snap = SnapSettings {
            node: true,
            ..SnapSettings::default()
        };
        let grab = grab_of(&model, 1);
        let pointer = centre_of(&model, &camera, 2);
        let aim_at = |selected: &BTreeSet<NodeId>| {
            aim(
                &grab,
                &camera,
                Vec2::new(800.0, 600.0),
                ViewProjection::Perspective,
                pointer,
                None,
                &model,
                NodeDisplay::default(),
                &snap,
                None,
                selected,
                &BTreeSet::new(),
            )
        };

        // Node 2 captures the pointer: the clicked node lands exactly on it, which merges them.
        let (mode, target, _, captured) = aim_at(&selected(&[1]));
        assert_eq!(mode, MoveMode::Snapped);
        assert_eq!(target, DVec3::new(0.0, 2.0, 0.0));
        // The capture says *how* it was taken, so the overlay draws the node's ring.
        assert_eq!(captured, Some(MoveCapture::Node(DVec3::new(0.0, 2.0, 0.0))));

        // A node that moves with the selection is not a point to land on: with both picked there is
        // nothing to capture, and the aim falls back to the free plane.
        let (mode, target, _, captured) = aim_at(&selected(&[1, 2]));
        assert_eq!(mode, MoveMode::Plane);
        assert_eq!(captured, None);
        assert_eq!(target, grab.origin, "no ray, so the aim keeps its point");
    }

    #[test]
    fn the_middle_of_a_member_is_captured_when_no_node_answers() {
        // Nodes `2` and `3` span a member whose middle is `(2, 0, 0)`; node `1` is the one moving.
        let mut model = Model::default();
        for (id, position) in [
            (1, DVec3::ZERO),
            (2, DVec3::new(2.0, -1.0, 0.0)),
            (3, DVec3::new(2.0, 1.0, 0.0)),
        ] {
            model
                .apply(&ModelEdit::Add(Node::at(NodeId::new(id), position)))
                .unwrap();
        }
        model
            .apply(&ModelEdit::AddBeam(Beam::between(
                BeamId::new(1),
                NodeId::new(2),
                NodeId::new(3),
            )))
            .unwrap();
        let camera = OrbitCamera::default_pose();
        let snap = SnapSettings {
            node: true,
            middle: true,
            ..SnapSettings::default()
        };
        let middle = DVec3::new(2.0, 0.0, 0.0);
        let pointer = camera
            .project(
                world(middle),
                Vec2::new(800.0, 600.0),
                ViewProjection::Perspective,
            )
            .expect("the middle is in front of the camera")
            .position;
        let (mode, target, _, captured) = aim(
            &grab_of(&model, 1),
            &camera,
            Vec2::new(800.0, 600.0),
            ViewProjection::Perspective,
            pointer,
            None,
            &model,
            NodeDisplay::default(),
            &snap,
            None,
            &selected(&[1]),
            &BTreeSet::new(),
        );

        assert_eq!(mode, MoveMode::Snapped);
        assert_eq!(target, middle);
        // ... and the capture says it is a member's middle, so the overlay draws the mid handle.
        assert_eq!(captured, Some(MoveCapture::Middle(middle)));
    }

    #[test]
    fn the_ghost_previews_the_selection_and_its_members() {
        let model = model_with_a_beam();
        let mut selection = Selection::default();
        selection.replace(selected(&[1]), Default::default());
        // The one member the selected node carries.
        let ghosted: Vec<BeamId> = ghosted_members(&model, &selection)
            .into_iter()
            .map(|beam| beam.id)
            .collect();
        assert_eq!(ghosted, [BeamId::new(1)]);
        // The other end moves the same member, and an unselected node moves nothing.
        selection.replace(selected(&[2]), Default::default());
        assert_eq!(ghosted_members(&model, &selection).len(), 1);
        selection.replace(selected(&[3]), Default::default());
        assert!(ghosted_members(&model, &selection).is_empty());
        // A **selected member** is ghosted too, even when neither of its ends is picked: the
        // preview is the geometry of the selection.
        let mut beams = Selection::default();
        beams.replace(Default::default(), [BeamId::new(1)].into_iter().collect());
        assert_eq!(ghosted_members(&model, &beams).len(), 1);
        // A member of no length has no direction to be turned onto, so it is not drawn.
        assert!(member_transform(DVec3::ONE, DVec3::ONE, 0.01).is_none());
    }

    #[test]
    fn a_grab_starts_on_the_node_and_ends_without_touching_the_model() {
        let model = model_with([
            (1, DVec3::new(1.0, 2.0, 0.0)),
            (2, DVec3::new(3.0, 2.0, 0.0)),
        ]);
        let mut tool = MoveTool::default();
        assert!(!tool.is_grab());
        assert!(tool.grab(NodeId::new(1), &model));
        assert!(tool.is_grab());
        let grab = tool.grab_ref().expect("the grab is in flight");
        assert_eq!(grab.pivot, MovePivot::Node(NodeId::new(1)));
        assert_eq!(grab.origin, DVec3::new(1.0, 2.0, 0.0));
        assert_eq!(grab.target, grab.origin, "the gesture starts as a no-op");
        assert_eq!(grab.mode, MoveMode::Plane);

        // A node the model does not hold is not grabbed, and the grab in flight stays.
        assert!(!tool.grab(NodeId::new(9), &model));
        assert_eq!(
            tool.grab_ref().unwrap().pivot,
            MovePivot::Node(NodeId::new(1))
        );

        // The block publishes its displacement, and only a change is a write.
        assert!(tool.publish_delta(DVec3::X));
        assert!(!tool.publish_delta(DVec3::X));
        assert_eq!(tool.delta(), Some(DVec3::X));

        // Ending a validated move keeps the preview for the frame the queued command needs: the
        // geometry must not blink back to the place it is leaving. `cancel` ends it at once.
        assert!(tool.end());
        assert!(!tool.is_grab());
        assert!(tool.is_previewing(), "the preview bridges the rebuild");
        assert_eq!(tool.delta(), Some(DVec3::X));
        tool.settle_linger();
        assert!(!tool.is_previewing());
        assert_eq!(tool.delta(), None);
        // Ending twice does nothing.
        assert!(!tool.end());
        // A cancelled gesture leaves nothing behind at all.
        assert!(tool.grab(NodeId::new(1), &model));
        assert!(tool.cancel());
        assert!(!tool.is_grab());
        assert!(!tool.is_previewing());
        assert_eq!(tool.delta(), None);
        assert!(!tool.cancel());
        // The model is untouched: the gesture never changes it.
        assert_eq!(
            model.node(NodeId::new(1)).unwrap().position,
            DVec3::new(1.0, 2.0, 0.0)
        );
    }

    #[test]
    fn the_live_quantities_are_what_the_fields_read() {
        let grab = MoveGrab {
            pivot: MovePivot::Node(NodeId::new(1)),
            origin: DVec3::new(1.0, 1.0, 0.0),
            target: DVec3::new(3.0, 2.0, 1.0),
            axis: AxisDirection::PlusX,
            capture: None,
            mode: MoveMode::Snapped,
            fresh: false,
        };
        let live = Live::of(&grab);
        assert_eq!(live.offset, DVec3::new(2.0, 1.0, 1.0));
        assert!((live.distance - 5f64.sqrt()).abs() < 1e-12);
        assert!((live.angle - 1f64.atan2(2.0)).abs() < 1e-12);
        assert_eq!(live.along, 2.0);
    }

    #[test]
    fn the_press_that_starts_the_grab_is_consumed_before_the_block_reads_it() {
        let model = model_with([(1, DVec3::ZERO), (2, DVec3::new(2.0, 0.0, 0.0))]);
        let mut tool = MoveTool::default();
        assert!(tool.grab(NodeId::new(1), &model));
        // The press that started the gesture must not also be the click that ends it.
        assert!(tool.grab_ref().expect("a grab").fresh);
        tool.settle();
        assert!(!tool.grab_ref().expect("a grab").fresh);
        // Settling again changes nothing, and a finished gesture is left alone.
        tool.settle();
        assert!(!tool.grab_ref().expect("a grab").fresh);
        tool.end();
        tool.settle();
        assert!(tool.grab_ref().is_none());
    }

    /// The visibility a spawned scene entity carries.
    fn visibility(app: &App, entity: Entity) -> Visibility {
        *app.world()
            .entity(entity)
            .get::<Visibility>()
            .expect("a visibility")
    }

    /// The entity ids of the ghost markers in the world.
    fn ghost_marker_ids(app: &mut App) -> Vec<Entity> {
        let mut query = app.world_mut().query_filtered::<Entity, With<MoveMarker>>();
        query.iter(app.world()).collect()
    }

    /// A ghost material set for a headless test: the meshes point at no asset and the palette is
    /// empty, which is enough for the entity bookkeeping the rebuild owns.
    fn ghost_assets() -> GhostAssets {
        GhostAssets {
            marker_mesh: Handle::default(),
            member_mesh: Handle::default(),
            palette: HashMap::new(),
        }
    }

    #[test]
    fn the_handle_point_follows_the_middle_of_the_ghost_member() {
        let model = model_with_a_beam();
        let mut tool = MoveTool::default();
        assert_eq!(tool.handle_point(), None, "no gesture, no handle");

        // A node is grabbed where its own marker already is: the gesture needs no handle.
        assert!(tool.grab(NodeId::new(1), &model));
        assert_eq!(tool.handle_point(), None);
        assert!(tool.cancel());

        // A member is grabbed by its middle - nodes 1 `(0, 0, 0)` and 2 `(0, 2, 0)` put it on
        // `(0, 1, 0)` - and the handle is a node ring on that point.
        assert!(tool.grab_beam(BeamId::new(1), &model));
        assert_eq!(tool.handle_point(), Some(DVec3::new(0.0, 1.0, 0.0)));
        // It is the middle of the **ghost**, so it travels with the displacement.
        assert!(tool.publish_delta(DVec3::new(2.0, 0.0, -1.0)));
        assert_eq!(tool.handle_point(), Some(DVec3::new(2.0, 1.0, -1.0)));
        // Ending the gesture takes it away.
        assert!(tool.cancel());
        assert_eq!(tool.handle_point(), None);
    }

    #[test]
    fn a_grab_on_a_member_starts_at_its_middle() {
        let model = model_with_a_beam();
        let mut tool = MoveTool::default();
        assert!(tool.grab_beam(BeamId::new(1), &model));
        let grab = tool.grab_ref().expect("the grab is in flight");
        assert_eq!(grab.pivot, MovePivot::Beam(BeamId::new(1)));
        // Nodes `1` (`(0, 0, 0)`) and `2` (`(0, 2, 0)`) put the middle on `(0, 1, 0)`.
        assert_eq!(grab.origin, DVec3::new(0.0, 1.0, 0.0));
        assert_eq!(grab.target, grab.origin, "the gesture starts as a no-op");
        assert_eq!(grab.mode, MoveMode::Plane);
        assert!(tool.cancel());

        // A member the model does not hold is not grabbed.
        assert!(!tool.grab_beam(BeamId::new(9), &model));
        assert!(!tool.is_grab());
    }

    #[test]
    fn a_selected_member_moves_with_its_two_ends() {
        let model = model_with_a_beam();
        // The member picked on its own: its two ends are the moved set, so the gesture carries a
        // member exactly as if both of its nodes had been picked.
        let mut selection = Selection::default();
        selection.replace(Default::default(), [BeamId::new(1)].into_iter().collect());
        assert_eq!(selection.moved_nodes(&model), selected(&[1, 2]));
        // A picked node and a picked member add up, and neither repeats a node.
        selection.replace(selected(&[2]), [BeamId::new(1)].into_iter().collect());
        assert_eq!(selection.moved_nodes(&model), selected(&[1, 2]));
        // Nothing picked moves nothing.
        assert!(Selection::default().moved_nodes(&model).is_empty());
    }

    #[test]
    fn the_ghost_set_is_built_once_and_only_when_the_selection_changes() {
        let model = model_with_a_beam();
        let mut app = App::new();
        app.insert_resource(model.clone())
            .insert_resource(MoveTool::default())
            .insert_resource(Selection::default())
            .insert_resource(NodeDisplay::default())
            .insert_resource(BeamDisplay::default())
            .insert_resource(ghost_assets())
            .init_resource::<Assets<StandardMaterial>>()
            .add_message::<RequestRedraw>()
            .add_systems(Update, rebuild_ghost);
        let mut selection = Selection::default();
        selection.replace(selected(&[1]), Default::default());
        *app.world_mut().resource_mut::<Selection>() = selection;
        assert!(
            app.world_mut()
                .resource_mut::<MoveTool>()
                .grab(NodeId::new(1), &model)
        );

        // The grab builds the set: one marker for the node, one member for the beam it carries.
        app.update();
        let first = ghost_marker_ids(&mut app);
        assert_eq!(first.len(), 1, "one marker for the selected node");
        let mut members = app.world_mut().query_filtered::<Entity, With<MoveMember>>();
        assert_eq!(
            members.iter(app.world()).count(),
            1,
            "one member for the attached beam"
        );

        // A frame that changes nothing keeps the very same entities: the guard is what stops the
        // ghost from being despawned and re-spawned every frame - which, spawned late, would keep it
        // from ever being drawn (`Selection` reports "changed" on any mutable borrow).
        app.update();
        assert_eq!(ghost_marker_ids(&mut app), first);

        // Ending the gesture takes the ghost away.
        app.world_mut().resource_mut::<MoveTool>().cancel();
        app.update();
        assert!(ghost_marker_ids(&mut app).is_empty());
    }

    #[test]
    fn the_moved_geometry_is_hidden_while_the_ghost_stands_in_its_place() {
        let model = model_with_a_beam();
        let mut app = App::new();
        app.insert_resource(model.clone())
            .insert_resource(MoveTool::default())
            .insert_resource(Selection::default())
            .add_message::<RequestRedraw>()
            .add_systems(Update, (hide_moved_geometry, settle_preview).chain());
        let moving = app
            .world_mut()
            .spawn((
                NodeMarker {
                    node: NodeId::new(1),
                },
                Visibility::Visible,
            ))
            .id();
        let still = app
            .world_mut()
            .spawn((
                NodeMarker {
                    node: NodeId::new(2),
                },
                Visibility::Visible,
            ))
            .id();
        let attached = app
            .world_mut()
            .spawn((
                BeamMember {
                    beam: BeamId::new(1),
                },
                Visibility::Visible,
            ))
            .id();

        // Nothing is being moved: the scene is exactly the model's.
        app.update();
        assert_eq!(visibility(&app, moving), Visibility::Visible);
        assert_eq!(visibility(&app, attached), Visibility::Visible);

        // A grab on node 1: its marker and the member attached to it give way to the ghost, and a
        // node the gesture does not touch stays drawn.
        let mut selection = Selection::default();
        selection.replace(selected(&[1]), Default::default());
        *app.world_mut().resource_mut::<Selection>() = selection;
        assert!(
            app.world_mut()
                .resource_mut::<MoveTool>()
                .grab(NodeId::new(1), &model)
        );
        app.update();
        assert_eq!(visibility(&app, moving), Visibility::Hidden);
        assert_eq!(visibility(&app, attached), Visibility::Hidden);
        assert_eq!(visibility(&app, still), Visibility::Visible);

        // A cancelled gesture has nothing to bridge: the geometry is back at once.
        app.world_mut().resource_mut::<MoveTool>().cancel();
        app.update();
        assert_eq!(visibility(&app, moving), Visibility::Visible);
        assert_eq!(visibility(&app, attached), Visibility::Visible);

        // A validated one bridges the frame between the click and the rebuilt scene, so the old
        // geometry never flashes back while the command is on its way.
        assert!(
            app.world_mut()
                .resource_mut::<MoveTool>()
                .grab(NodeId::new(1), &model)
        );
        app.update();
        assert_eq!(visibility(&app, moving), Visibility::Hidden);
        app.world_mut().resource_mut::<MoveTool>().end();
        app.update();
        assert_eq!(
            visibility(&app, moving),
            Visibility::Hidden,
            "the ghost bridges the rebuild"
        );
        app.update();
        assert_eq!(visibility(&app, moving), Visibility::Visible);
        assert_eq!(visibility(&app, attached), Visibility::Visible);

        // A member grabbed by its **middle** is its two ends: both markers give way, and the member
        // with them - a member picked on its own moves exactly as if its nodes had been picked.
        let mut beams = Selection::default();
        beams.replace(Default::default(), [BeamId::new(1)].into_iter().collect());
        *app.world_mut().resource_mut::<Selection>() = beams;
        assert!(
            app.world_mut()
                .resource_mut::<MoveTool>()
                .grab_beam(BeamId::new(1), &model)
        );
        app.update();
        assert_eq!(visibility(&app, moving), Visibility::Hidden);
        assert_eq!(visibility(&app, still), Visibility::Hidden);
        assert_eq!(visibility(&app, attached), Visibility::Hidden);
        app.world_mut().resource_mut::<MoveTool>().cancel();
        app.update();
        assert_eq!(visibility(&app, moving), Visibility::Visible);
        assert_eq!(visibility(&app, still), Visibility::Visible);
        assert_eq!(visibility(&app, attached), Visibility::Visible);
    }

    #[test]
    fn the_origin_pick_arms_takes_its_point_and_starts_the_selection_move() {
        let model = model_with([(1, DVec3::ZERO), (2, DVec3::X)]);
        let mut tool = MoveTool::default();
        assert!(!tool.is_origin());
        assert!(!tool.begin_origin(DVec3::ZERO), "nothing to begin");

        tool.arm_origin();
        assert!(tool.is_origin());
        assert_eq!(
            tool.origin(),
            Some(MoveOrigin {
                cursor: None,
                capture: None,
            })
        );
        // The pick publishes its aim only when something changed.
        let aimed = DVec3::new(1.0, 2.0, 0.0);
        assert!(tool.publish_origin(Some(aimed), Some(OriginCapture::Node(aimed))));
        assert!(!tool.publish_origin(Some(aimed), Some(OriginCapture::Node(aimed))));

        // Validating the origin starts the move from that point, with the selection driving it.
        let origin = DVec3::new(1.0, 2.0, 3.0);
        assert!(tool.begin_origin(origin));
        assert!(!tool.is_origin());
        let grab = tool.grab_ref().expect("the move began");
        assert_eq!(grab.pivot, MovePivot::Selection);
        assert_eq!(grab.origin, origin);
        assert_eq!(grab.target, origin);
        assert!(grab.fresh);
        // The selection pivot is not a node or a member: it exists, and only a grabbed member
        // carries the mid handle ring.
        assert!(MovePivot::Selection.exists(&model));
        assert_eq!(tool.handle_point(), None);

        // `Esc` drops a pending origin pick without starting a move.
        tool.arm_origin();
        assert!(tool.cancel_origin());
        assert!(!tool.is_origin());
        assert!(tool.grab_ref().is_none());
    }

    #[test]
    fn the_origin_pick_snaps_to_objects_before_the_ground_plane() {
        let model = model_with_a_beam();
        let camera = OrbitCamera::default_pose();
        let size = Vec2::new(800.0, 600.0);
        let mode = ViewProjection::Perspective;
        let at = |point: DVec3| {
            camera
                .project(world(point), size, mode)
                .expect("in front of the camera")
                .position
        };
        let from_above = |x: f32, y: f32| Ray3d::new(Vec3::new(x, y, 4.0), Dir3::NEG_Z);

        // `snap node`: the node under the pointer wins, at its exact position.
        let snap = SnapSettings {
            node: true,
            ..SnapSettings::default()
        };
        let (cursor, captured) = aim_origin(
            &camera,
            size,
            mode,
            at(DVec3::ZERO),
            Some(from_above(0.0, 0.0)),
            &model,
            NodeDisplay::default(),
            &snap,
            None,
            AimConstraint::Ground,
        );
        assert_eq!(cursor, Some(DVec3::ZERO));
        assert_eq!(captured, Some(OriginCapture::Node(DVec3::ZERO)));

        // `snap middle`: the member's middle is the point the crosshair takes.
        let snap = SnapSettings {
            middle: true,
            ..SnapSettings::default()
        };
        let middle = DVec3::new(0.0, 1.0, 0.0);
        let (cursor, captured) = aim_origin(
            &camera,
            size,
            mode,
            at(middle),
            Some(from_above(0.0, 1.0)),
            &model,
            NodeDisplay::default(),
            &snap,
            None,
            AimConstraint::Ground,
        );
        assert_eq!(cursor, Some(middle));
        assert_eq!(captured, Some(OriginCapture::Middle(middle)));

        // `snap beam`: a point along the member answers with the snap handle's mark.
        let snap = SnapSettings {
            beam: true,
            ..SnapSettings::default()
        };
        let along = DVec3::new(0.0, 0.5, 0.0);
        let (cursor, captured) = aim_origin(
            &camera,
            size,
            mode,
            at(along),
            Some(from_above(0.0, 0.5)),
            &model,
            NodeDisplay::default(),
            &snap,
            None,
            AimConstraint::Ground,
        );
        let point = cursor.expect("a point along the member");
        assert!((point - along).length() < 1e-2, "{point:?}");
        assert!(matches!(captured, Some(OriginCapture::Beam(_))));

        // Nothing snaps: the free ground plane answers, on the grid while `snap grid` is on.
        let (cursor, captured) = aim_origin(
            &camera,
            size,
            mode,
            Vec2::new(400.0, 300.0),
            Some(from_above(1.2, -0.6)),
            &model,
            NodeDisplay::default(),
            &SnapSettings::default(),
            Some(0.5),
            AimConstraint::Ground,
        );
        assert_eq!(cursor, Some(DVec3::new(1.0, -0.5, 0.0)));
        assert_eq!(captured, None);

        // A typed coordinate owns its axis: nothing is captured while a field is locked.
        let snap = SnapSettings {
            node: true,
            ..SnapSettings::default()
        };
        let sideways = Ray3d::new(
            Vec3::new(0.0, 1.0, 2.0),
            Dir3::new(Vec3::new(1.0, 0.0, 0.0)).expect("a direction"),
        );
        let (cursor, captured) = aim_origin(
            &camera,
            size,
            mode,
            at(DVec3::ZERO),
            Some(sideways),
            &model,
            NodeDisplay::default(),
            &snap,
            None,
            AimConstraint::Plane(2.0),
        );
        assert_eq!(captured, None);
        let point = cursor.expect("the ray crosses the plane");
        assert_eq!(point.x, 2.0);
    }
}
