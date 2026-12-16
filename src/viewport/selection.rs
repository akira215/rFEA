//! Selection in the 3D view: what the pointer is on, and what the user picked.
//!
//! Selection is **view** state - the model carries neither a selection nor an
//! appearance of its own, so nothing here is undoable and nothing is written to the
//! project. It has two halves, and they have different owners:
//!
//! - `nodes` and `beams` are application state: the overlay draws them and the console
//!   records them, so they change only through the command bus (`select …`), of which
//!   `dispatch_commands` is the single writer.
//! - `hovered_node` and `hovered_beam` are pointer transients, written here every frame,
//!   like a widget's hover flag (`.clinerules/40-command-first.md`, *allowed direct
//!   writes*). They are **latched** while the UI owns the pointer: reaching a panel
//!   leaves the viewport, and the object the user just pointed at is what the highlight -
//!   and the panel - is about.
//!
//! The picking is screen-space: every node is projected with [`OrbitCamera::project`],
//! and every beam as the segment between its two ends. A node wins over a beam when the
//! pointer covers both, because a node is the handle every member hangs from; among
//! several nodes the one nearest the camera wins, which is the one the user can see. No
//! picking pass and no ray against a mesh: a 2.5 cm marker is a couple of points wide,
//! which a mesh raycast cannot hit reliably.
//!
//! A click on the **empty** view is not a selection of its own: it arms the selection
//! window ([`super::selection_window`]), which draws the box and queues the canonical
//! `select …` line its validating click produces. While that gesture runs, this tool stands
//! down exactly as it does for an armed creation tool.

use std::collections::BTreeSet;

use bevy::ecs::system::SystemParam;
use bevy::input::mouse::MouseButton;
use bevy::math::DVec3;
use bevy::prelude::*;
use bevy::window::{PrimaryWindow, RequestRedraw};
use bevy_egui::input::EguiWantsInput;

use crate::app::input::{TilesView, UiPointerCapture};
use crate::app::settings::{BeamDisplay, BeamSnap, BeamTool, NodeDisplay, NodeTool};
use crate::command::CommandRequest;
use crate::model::{Beam, BeamId, Model, Node, NodeId};

use super::move_tool::MoveTool;
use super::orbit::{OrbitCamera, ViewProjection, sync_camera};
use super::selection_window::SelectionWindow;

/// How far the pointer may travel between press and release and still count as a
/// click, in logical points.
///
/// A press that travels further than this on the empty view is the start of a
/// selection **lasso** (see [`super::selection_window`]); a press that starts on an
/// object belongs to the camera, so a drag there never selects - not even in a
/// navigation style that orbits with the left button.
pub(super) const CLICK_TOLERANCE: f32 = 4.0;

/// Smallest radius a marker or a beam can be hit with, in points.
///
/// A marker shrinks with the distance (`nodes size` is centimetres), and a node the
/// user can see has to stay clickable even when it is a couple of points wide; a beam
/// drawn thin gets the same floor, so a member stays reachable at any zoom.
const PICK_RADIUS: f32 = 8.0;

/// Which kind of object was picked last.
///
/// The sheets of the model are two tabs of one pane, so the open tab follows what the
/// user just picked: a beam brings the beam table to the front, a node brings the node
/// table back.
/// It is view state like the sets themselves, written by the `select` command only.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Focus {
    /// A node was picked last.
    #[default]
    Node,
    /// A beam was picked last.
    Beam,
}

/// The nodes and the beams selected in the 3D view, and the ones the pointer is on.
///
/// `nodes` and `beams` are written by the command bus only; the two hover fields by
/// [`select_tool`] only - see the module documentation. An object can be both hovered and
/// selected: the overlay then paints it as selected, since that is the stronger state.
#[derive(Resource, Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Selection {
    /// The nodes the user picked, in id order.
    nodes: BTreeSet<NodeId>,
    /// The beams the user picked, in id order.
    beams: BTreeSet<BeamId>,
    /// The node the pointer is on, `None` over the empty view.
    hovered_node: Option<NodeId>,
    /// The beam the pointer is on, `None` while no member is under it.
    hovered_beam: Option<BeamId>,
    /// Which kind was picked last - what the open sheet follows.
    focus: Focus,
}

impl Selection {
    /// The selected nodes, in id order.
    pub(crate) fn nodes(&self) -> &BTreeSet<NodeId> {
        &self.nodes
    }

    /// The selected beams, in id order.
    pub(crate) fn beams(&self) -> &BTreeSet<BeamId> {
        &self.beams
    }

    /// Every selected node, in id order.
    pub(crate) fn iter_nodes(&self) -> impl Iterator<Item = NodeId> + '_ {
        self.nodes.iter().copied()
    }

    /// Every selected beam, in id order.
    pub(crate) fn iter_beams(&self) -> impl Iterator<Item = BeamId> + '_ {
        self.beams.iter().copied()
    }

    /// The node the pointer is on, if any.
    pub(crate) fn hovered_node(&self) -> Option<NodeId> {
        self.hovered_node
    }

    /// The beam the pointer is on, if any.
    pub(crate) fn hovered_beam(&self) -> Option<BeamId> {
        self.hovered_beam
    }

    /// Whether the user has selected nothing.
    pub(crate) fn is_empty(&self) -> bool {
        self.nodes.is_empty() && self.beams.is_empty()
    }

    /// How many nodes are selected.
    pub(crate) fn node_count(&self) -> usize {
        self.nodes.len()
    }

    /// How many beams are selected.
    pub(crate) fn beam_count(&self) -> usize {
        self.beams.len()
    }

    /// Whether node `id` is selected.
    pub(crate) fn contains_node(&self, id: NodeId) -> bool {
        self.nodes.contains(&id)
    }

    /// Whether beam `id` is selected.
    pub(crate) fn contains_beam(&self, id: BeamId) -> bool {
        self.beams.contains(&id)
    }

    /// Replaces the selected sets, leaving the pointer-owned hovers alone.
    pub(crate) fn replace(&mut self, nodes: BTreeSet<NodeId>, beams: BTreeSet<BeamId>) {
        self.nodes = nodes;
        self.beams = beams;
    }

    /// The nodes a move of this selection translates.
    ///
    /// The selected nodes, plus **both ends of every selected beam**: a selected member moves with
    /// its nodes, exactly as if the two ends had been picked. So a beam picked on its own follows
    /// the gesture, and its ends take the same vector as the selected nodes - merged, cut and undone
    /// the same way. The ghost previews this set and the `model node move by` line translates it.
    pub(crate) fn moved_nodes(&self, model: &Model) -> BTreeSet<NodeId> {
        let mut nodes = self.nodes.clone();
        for id in &self.beams {
            if let Some(beam) = model.beam(*id) {
                nodes.insert(beam.start);
                nodes.insert(beam.end);
            }
        }
        nodes
    }

    /// The kind of object that was picked last.
    pub(crate) fn focus(&self) -> Focus {
        self.focus
    }

    /// Records the kind of object the last pick named.
    pub(crate) fn set_focus(&mut self, focus: Focus) {
        self.focus = focus;
    }

    /// Records the node under the pointer; reports whether that changed.
    pub(crate) fn set_hovered_node(&mut self, hovered: Option<NodeId>) -> bool {
        if self.hovered_node == hovered {
            return false;
        }
        self.hovered_node = hovered;
        true
    }

    /// Records the beam under the pointer; reports whether that changed.
    pub(crate) fn set_hovered_beam(&mut self, hovered: Option<BeamId>) -> bool {
        if self.hovered_beam == hovered {
            return false;
        }
        self.hovered_beam = hovered;
        true
    }

    /// Drops every node and beam the model no longer holds.
    ///
    /// Called by the dispatcher after each change to the model, so the selection can
    /// never name an object that is gone - deleted by a command, or left unused by an
    /// undone addition.
    pub(crate) fn retain_existing(&mut self, model: &Model) {
        self.nodes.retain(|id| model.node(*id).is_some());
        self.beams.retain(|id| model.beam(*id).is_some());
        if self.hovered_node.is_some_and(|id| model.node(id).is_none()) {
            self.hovered_node = None;
        }
        if self.hovered_beam.is_some_and(|id| model.beam(id).is_none()) {
            self.hovered_beam = None;
        }
    }
}

/// The select tool: the mode of "no tool is armed".
pub(crate) struct NodeSelectPlugin;

impl Plugin for NodeSelectPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Selection>()
            // The picking projects with the camera pose, so it runs after the camera
            // has been derived from `OrbitCamera` this frame.
            .add_systems(Update, select_tool.after(sync_camera));
    }
}

/// What the pointer is on: a node, or the beam under it when it covers no node.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(super) struct Pick {
    /// The node the pointer covers, if any.
    pub(super) node: Option<NodeId>,
    /// The beam the pointer covers, while no node is under it.
    pub(super) beam: Option<BeamId>,
}

impl Pick {
    /// Whether the pointer covers nothing of the model.
    pub(super) fn is_empty(self) -> bool {
        self.node.is_none() && self.beam.is_none()
    }

    /// The line a click on this queues, or `None` when the pointer is on nothing.
    ///
    /// A node always wins over a beam: a member is attached to its nodes, so the nodes
    /// are the handles a click has to reach.
    fn selection_line(self, toggle: bool) -> Option<String> {
        match (self.node, self.beam) {
            (Some(id), _) if toggle => Some(format!("select node {id} toggle")),
            (Some(id), _) => Some(format!("select node {id}")),
            (None, Some(id)) if toggle => Some(format!("select beam {id} toggle")),
            (None, Some(id)) => Some(format!("select beam {id}")),
            (None, None) => None,
        }
    }
}

/// Highlights the node or the beam under the pointer and turns a click on one into a
/// `select` line.
///
/// The tool owns no behaviour: a click queues the very command the user could type, so a
/// click and a typed `select node 3` are one action and one log line. What it does own is
/// the aiming - which object the pointer is over - and the hover, which is a pointer
/// transient and is therefore written here directly.
/// The view state the picker reads, in one parameter.
///
/// The selection system already takes the input devices, the camera and the model;
/// grouping the display settings keeps it inside the parameter count a Bevy system
/// may hold.
#[derive(SystemParam)]
pub(super) struct PickContext<'w> {
    /// The rectangle the 3D view takes this frame.
    pub(super) view: Res<'w, TilesView>,
    /// How large the node markers are drawn.
    pub(super) nodes: Res<'w, NodeDisplay>,
    /// How thick the beams are drawn.
    pub(super) beams: Res<'w, BeamDisplay>,
    /// The projection in use.
    pub(super) projection: Res<'w, ViewProjection>,
}

#[allow(clippy::too_many_arguments)]
pub(super) fn select_tool(
    tool: Res<NodeTool>,
    beam_tool: Res<BeamTool>,
    capture: Res<UiPointerCapture>,
    egui_wants: Res<EguiWantsInput>,
    buttons: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    windows: Query<&Window, With<PrimaryWindow>>,
    cameras: Query<&OrbitCamera>,
    model: Res<Model>,
    pick_context: PickContext,
    mut selection: ResMut<Selection>,
    mut move_tool: ResMut<MoveTool>,
    mut press: Local<Option<Vec2>>,
    window_state: Res<SelectionWindow>,
    mut requests: MessageWriter<CommandRequest>,
    mut redraw: MessageWriter<RequestRedraw>,
) {
    // A tool in hand owns the viewport: the select tool is exactly the mode of "no tool
    // armed", whichever tool that is - and a move in flight is one of them, because it aims the
    // pointer itself, as is a selection window that is being armed or dragged. Nothing is picked,
    // nothing is highlighted and no click selects while one of them runs; each gesture validates
    // the click that ends it.
    let armed = tool.armed
        || beam_tool.armed
        || move_tool.is_grab()
        || move_tool.is_origin()
        || window_state.is_active();
    let Ok(window) = windows.single() else {
        return;
    };
    let Some(pointer) = window.cursor_position() else {
        *press = None;
        // The pointer left the window, so it left the view: nothing stays highlighted.
        let node = selection.set_hovered_node(None);
        let beam = selection.set_hovered_beam(None);
        if node || beam {
            redraw.write(RequestRedraw);
        }
        return;
    };
    let Ok(camera) = cameras.single() else {
        return;
    };
    // The camera renders the 3D tile: its viewport is that pane's rectangle, and the
    // projection measures from the pane's top-left, so the pointer is read in the
    // pane's space as well.
    let Some(viewport) = pick_context.view.viewport() else {
        *press = None;
        let node = selection.set_hovered_node(None);
        let beam = selection.set_hovered_beam(None);
        if node || beam {
            redraw.write(RequestRedraw);
        }
        return;
    };
    let size = Vec2::new(viewport.width(), viewport.height());
    let pointer = pointer - Vec2::new(viewport.min.x, viewport.min.y);
    let mode = *pick_context.projection;

    // `wants_pointer_input` also covers a panel edge the pointer is dragging, which
    // sits half outside the panel it resizes.
    let over_ui = capture.over_ui() || egui_wants.wants_pointer_input();
    let pressed = buttons.any_pressed([MouseButton::Left, MouseButton::Right, MouseButton::Middle]);
    let picked = if armed || over_ui || pressed {
        Pick::default()
    } else {
        pick(
            &model,
            *pick_context.nodes,
            *pick_context.beams,
            camera,
            size,
            mode,
            pointer,
        )
    };
    let current = Pick {
        node: selection.hovered_node(),
        beam: selection.hovered_beam(),
    };
    let next = hover_after(armed, over_ui, pressed, current, picked);
    // The setters borrow the whole resource mutably, and Bevy marks a resource changed on any
    // mutable borrow - so a call that would change nothing must not be made: `Selection` is the
    // signal the ghost and the overlay read, and it has to mean "the picked objects changed", not
    // "a frame ran".
    let node = next.node != current.node && selection.set_hovered_node(next.node);
    let beam = next.beam != current.beam && selection.set_hovered_beam(next.beam);
    if node || beam {
        redraw.write(RequestRedraw);
    }

    // `Shift` adds the object to the selection - or drops it, when it is already in. A drag is a
    // camera gesture in every navigation style, so a `Shift` click never moves the view. `Ctrl`
    // and `Alt` are the navigation styles' own modifiers (Maya orbits with `Alt` + left drag), so
    // they are read here to keep a press that starts a camera gesture out of the move.
    let shift = keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight);
    let camera_modifier = keys.pressed(KeyCode::ControlLeft)
        || keys.pressed(KeyCode::ControlRight)
        || keys.pressed(KeyCode::AltLeft)
        || keys.pressed(KeyCode::AltRight);
    if buttons.just_pressed(MouseButton::Left) {
        // A press the UI took, or one that belongs to a tool, is not a select gesture.
        *press = (!over_ui && !armed).then_some(pointer);
        // A press on a node **of the selection** grabs it - and a press on a **member** of the
        // selection grabs the member by its middle. Either way the graphical move starts there: the
        // release of the same press is what makes a click, so a click starts the move too, and a
        // drag starts it on the way to wherever the pointer goes. `Shift` keeps toggling the set and
        // the navigation styles keep their `Ctrl`/`Alt` chords, so only a bare press grabs. A press
        // on anything else - an unselected node, an unselected beam, the empty view - still selects
        // on release, which is the click that has always been there.
        if !armed && !over_ui && !shift && !camera_modifier {
            let pressed = pick(
                &model,
                *pick_context.nodes,
                *pick_context.beams,
                camera,
                size,
                mode,
                pointer,
            );
            let grabbed = match pressed.node {
                Some(id) if selection.contains_node(id) => move_tool.grab(id, &model),
                // A node under the pointer wins over the member it belongs to (the picking's own
                // rule), so the member is only grabbed when no node was.
                None => match pressed.beam {
                    Some(id) if selection.contains_beam(id) => move_tool.grab_beam(id, &model),
                    _ => false,
                },
                _ => false,
            };
            if grabbed {
                *press = None;
                redraw.write(RequestRedraw);
                return;
            }
        }
    }
    if !buttons.just_released(MouseButton::Left) {
        return;
    }
    let Some(start) = press.take() else {
        return;
    };
    if armed || over_ui || start.distance(pointer) > CLICK_TOLERANCE {
        return;
    }

    let line = match pick(
        &model,
        *pick_context.nodes,
        *pick_context.beams,
        camera,
        size,
        mode,
        pointer,
    )
    .selection_line(shift)
    {
        Some(line) => line,
        // A click on the empty view is not a selection any more: it arms the selection
        // window (`super::selection_window`), which draws the rubber band and commits the
        // objects the box covers on the next click.
        None => return,
    };
    requests.write(CommandRequest::new(line));
}

/// The hover a frame leaves behind, given what the pointer is on.
///
/// A tool in hand owns the viewport, so nothing is highlighted. While the UI holds the
/// pointer the previous value is kept: the pointer has to leave the viewport to reach a
/// panel, and dropping the highlight on the way would drop the very object the panel is
/// about. A held button is a drag, not a hover.
fn hover_after(armed: bool, over_ui: bool, pressed: bool, current: Pick, picked: Pick) -> Pick {
    if armed {
        Pick::default()
    } else if over_ui || pressed {
        current
    } else {
        picked
    }
}

/// One marker as the pointer sees it.
#[derive(Debug, Clone, Copy, PartialEq)]
struct ProjectedMarker {
    /// The node it stands for.
    id: NodeId,
    /// Centre of the marker, in points from the top-left of the viewport.
    position: Vec2,
    /// Distance from the camera, so the nearest of two overlapping markers wins.
    depth: f32,
    /// Radius the marker covers on screen, in points.
    radius: f32,
}

/// Every node of `model` as the pointer sees it, in id order.
///
/// An iterator, not a vector: the tool runs whenever the pointer moves and must not
/// allocate for a model it may hold many nodes in.
fn projected_markers<'a>(
    model: &'a Model,
    display: NodeDisplay,
    camera: &'a OrbitCamera,
    size: Vec2,
    mode: ViewProjection,
) -> impl Iterator<Item = ProjectedMarker> + 'a {
    model.nodes().filter_map(move |node| {
        let world = world_of(node);
        let centre = camera.project(world, size, mode)?;
        let radius = camera
            .project_radius(world, display.radius(), size, mode)
            .unwrap_or_default()
            .max(PICK_RADIUS);
        Some(ProjectedMarker {
            id: node.id,
            position: centre.position,
            depth: centre.depth,
            radius,
        })
    })
}

/// The node under `pointer`, if any.
pub(super) fn pick_node(
    model: &Model,
    display: NodeDisplay,
    camera: &OrbitCamera,
    size: Vec2,
    mode: ViewProjection,
    pointer: Vec2,
) -> Option<NodeId> {
    nearest_marker(
        projected_markers(model, display, camera, size, mode),
        pointer,
    )
}

/// The node the pointer snaps to: the nearest marker within `radius` points of it.
///
/// This is the node-snap picker of the beam tool (`snap node on`). A marker captures the
/// pointer within its own on-screen radius **or** the user's radius, whichever is larger, so a
/// node the user can see is always snappable and the radius widens the zone around it. Two
/// overlapping markers resolve to the one nearest the camera, like [`pick_node`].
pub(crate) fn snap_node(
    model: &Model,
    display: NodeDisplay,
    camera: &OrbitCamera,
    size: Vec2,
    mode: ViewProjection,
    pointer: Vec2,
    radius: f32,
) -> Option<NodeId> {
    snap_node_excluding(
        model,
        display,
        camera,
        size,
        mode,
        pointer,
        radius,
        &BTreeSet::new(),
    )
}

/// [`snap_node`], skipping the nodes in `excluded`.
///
/// The graphical move excludes the nodes it is moving - the selected ones and the ends of every
/// selected member: they travel with the gesture, so a capture of one of them is not a point the
/// grabbed point can land on.
#[allow(clippy::too_many_arguments)]
pub(crate) fn snap_node_excluding(
    model: &Model,
    display: NodeDisplay,
    camera: &OrbitCamera,
    size: Vec2,
    mode: ViewProjection,
    pointer: Vec2,
    radius: f32,
    excluded: &BTreeSet<NodeId>,
) -> Option<NodeId> {
    let mut best: Option<(NodeId, f32)> = None;
    for node in model.nodes() {
        if excluded.contains(&node.id) {
            continue;
        }
        let world = world_of(node);
        let Some(centre) = camera.project(world, size, mode) else {
            continue;
        };
        let drawn = camera
            .project_radius(world, display.radius(), size, mode)
            .unwrap_or_default();
        if centre.position.distance(pointer) > drawn.max(radius) {
            continue;
        }
        if best.is_none_or(|(_, depth)| centre.depth < depth) {
            best = Some((node.id, centre.depth));
        }
    }
    best.map(|(id, _)| id)
}

/// The beam the pointer snaps to the **middle** of, with the point of that middle.
///
/// The sibling of [`snap_node`], for `snap middle`: the midpoint of every member is projected
/// and the one within `radius` points of the pointer wins - the nearest to the camera of
/// several, like the markers. It is the same radius the node snapping uses
/// (`SnapSettings::node_radius()`), so the two magnets of the editing tools answer to one
/// distance. A member with an end behind the camera has no midpoint the pointer can be on.
pub(crate) fn snap_beam_middle(
    model: &Model,
    camera: &OrbitCamera,
    size: Vec2,
    mode: ViewProjection,
    pointer: Vec2,
    radius: f32,
) -> Option<(BeamId, DVec3)> {
    snap_beam_middle_excluding(model, camera, size, mode, pointer, radius, &BTreeSet::new())
}

/// [`snap_beam_middle`], skipping the members in `excluded`.
///
/// The graphical move excludes the members the moved set carries: they travel with the gesture, so
/// their middle is not a point that stays where the capture says.
pub(crate) fn snap_beam_middle_excluding(
    model: &Model,
    camera: &OrbitCamera,
    size: Vec2,
    mode: ViewProjection,
    pointer: Vec2,
    radius: f32,
    excluded: &BTreeSet<BeamId>,
) -> Option<(BeamId, DVec3)> {
    let mut best: Option<(BeamId, DVec3, f32)> = None;
    for beam in model.beams() {
        if excluded.contains(&beam.id) {
            continue;
        }
        let Some((start, end)) = model.beam_ends(beam) else {
            continue;
        };
        let middle = Beam::middle(start, end);
        let Some(centre) = camera.project(world(middle), size, mode) else {
            continue;
        };
        if centre.position.distance(pointer) > radius {
            continue;
        }
        if best.is_none_or(|(_, _, depth)| centre.depth < depth) {
            best = Some((beam.id, middle, centre.depth));
        }
    }
    best.map(|(id, middle, _)| (id, middle))
}

/// The member the pointer snaps to a **point along it**, with that point.
///
/// The sibling of [`snap_beam_middle`], for `snap beam`: the two ends of every member are
/// projected, the point of that segment nearest the pointer is taken - clamped to the ends, so a
/// pointer near an end gives that end and a distance of `0` or the member's length - and the
/// member whose point is within `radius` points of the pointer wins, the nearest to the camera of
/// several. It is the same radius the other two captures answer to
/// (`SnapSettings::node_radius()`).
///
/// The point is returned with the member's own ends and id: the crosshair turns a typed distance
/// into a point with them, and the queued `model beam split` cuts the member it names.
pub(crate) fn snap_beam(
    model: &Model,
    camera: &OrbitCamera,
    size: Vec2,
    mode: ViewProjection,
    pointer: Vec2,
    radius: f32,
) -> Option<BeamSnap> {
    let mut best: Option<(BeamSnap, f32)> = None;
    for beam in model.beams() {
        let Some((start, end)) = model.beam_ends(beam) else {
            continue;
        };
        let (Some(from), Some(to)) = (
            camera.project(world(start), size, mode),
            camera.project(world(end), size, mode),
        ) else {
            continue;
        };
        let along = to.position - from.position;
        let length_squared = along.length_squared();
        if length_squared <= f32::EPSILON {
            continue;
        }
        let screen = ((pointer - from.position).dot(along) / length_squared).clamp(0.0, 1.0);
        let nearest = from.position + along * screen;
        if nearest.distance(pointer) > radius {
            continue;
        }
        // The screen fraction is not the fraction along the member under a perspective view: the
        // projection compresses the far half, so the point is recovered with the same projective
        // weights the projection used - which puts the crosshair exactly under the pointer. A
        // parallel projection divides by one constant, so its screen fraction is already the
        // member's own.
        let fraction = if mode == ViewProjection::Perspective {
            let near = from.depth.max(f32::EPSILON);
            let far = to.depth.max(f32::EPSILON);
            let depth = far + screen * (near - far);
            if depth.abs() > f32::EPSILON {
                f64::from(screen * near / depth)
            } else {
                f64::from(screen)
            }
        } else {
            f64::from(screen)
        }
        .clamp(0.0, 1.0);
        let depth = from.depth.min(to.depth);
        if best.is_none_or(|(_, closest)| depth < closest) {
            best = Some((
                BeamSnap {
                    beam: beam.id,
                    start,
                    end,
                    point: start + (end - start) * fraction,
                },
                depth,
            ));
        }
    }
    best.map(|(snap, _)| snap)
}

/// The marker `pointer` hits: the one nearest the camera of those it is inside.
fn nearest_marker(markers: impl Iterator<Item = ProjectedMarker>, pointer: Vec2) -> Option<NodeId> {
    markers
        .filter(|marker| marker.position.distance(pointer) <= marker.radius)
        .min_by(|a, b| a.depth.total_cmp(&b.depth))
        .map(|marker| marker.id)
}

/// One beam as the pointer sees it: the segment between its two ends.
#[derive(Debug, Clone, Copy, PartialEq)]
struct ProjectedBeam {
    /// The beam it stands for.
    id: BeamId,
    /// Screen position of the start node, in points from the top-left of the viewport.
    start: Vec2,
    /// Screen position of the end node.
    end: Vec2,
    /// Distance from the camera of the nearer end, so the closest member wins.
    depth: f32,
    /// Half-width the beam may be hit with, in points.
    width: f32,
}

/// Every beam of `model` as the pointer sees it, in id order.
///
/// A beam with an end behind the camera has no segment to be hit on, so it is skipped;
/// an iterator, like [`projected_markers`], because the tool runs on every pointer move.
fn projected_beams<'a>(
    model: &'a Model,
    display: BeamDisplay,
    camera: &'a OrbitCamera,
    size: Vec2,
    mode: ViewProjection,
) -> impl Iterator<Item = ProjectedBeam> + 'a {
    model.beams().filter_map(move |beam| {
        let (from, to) = model.beam_ends(beam)?;
        let start = camera.project(world(from), size, mode)?;
        let end = camera.project(world(to), size, mode)?;
        // A beam is hit within the width it is drawn with, with the same floor as a
        // marker so a thin member stays reachable.
        let radius = camera
            .project_radius(world(from), display.radius(), size, mode)
            .unwrap_or_default()
            .max(PICK_RADIUS);
        Some(ProjectedBeam {
            id: beam.id,
            start: start.position,
            end: end.position,
            depth: start.depth.min(end.depth),
            width: radius,
        })
    })
}

/// The beam under `pointer`, if any.
fn pick_beam(
    model: &Model,
    display: BeamDisplay,
    camera: &OrbitCamera,
    size: Vec2,
    mode: ViewProjection,
    pointer: Vec2,
) -> Option<BeamId> {
    projected_beams(model, display, camera, size, mode)
        .filter(|beam| distance_to_segment(pointer, beam.start, beam.end) <= beam.width)
        .min_by(|a, b| a.depth.total_cmp(&b.depth))
        .map(|beam| beam.id)
}

/// What the pointer is on: the node it covers, or failing that the beam under it.
pub(super) fn pick(
    model: &Model,
    nodes: NodeDisplay,
    beams: BeamDisplay,
    camera: &OrbitCamera,
    size: Vec2,
    mode: ViewProjection,
    pointer: Vec2,
) -> Pick {
    if let Some(node) = pick_node(model, nodes, camera, size, mode, pointer) {
        return Pick {
            node: Some(node),
            beam: None,
        };
    }
    Pick {
        node: None,
        beam: pick_beam(model, beams, camera, size, mode, pointer),
    }
}

/// Distance from `point` to the segment `a`..`b`, in points.
fn distance_to_segment(point: Vec2, a: Vec2, b: Vec2) -> f32 {
    let along = b - a;
    let length_squared = along.length_squared();
    if length_squared <= f32::EPSILON {
        // A beam whose two ends sit on the same pixel is a point.
        return point.distance(a);
    }
    let position = ((point - a).dot(along) / length_squared).clamp(0.0, 1.0);
    point.distance(a + along * position)
}

/// Where a position of the model is drawn, in world units (metres).
pub(crate) fn world(position: DVec3) -> Vec3 {
    Vec3::new(position.x as f32, position.y as f32, position.z as f32)
}

/// Where a node is drawn, in world units (metres).
pub(crate) fn world_of(node: &Node) -> Vec3 {
    world(node.position)
}

#[cfg(test)]
mod tests {
    use bevy::math::DVec3;

    use super::*;
    use crate::model::Beam;
    use crate::model::ModelEdit;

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

    /// A model with nodes 1 and 2 and the beam that joins them.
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

    fn marker(id: u64, position: Vec2, depth: f32, radius: f32) -> ProjectedMarker {
        ProjectedMarker {
            id: NodeId::new(id),
            position,
            depth,
            radius,
        }
    }

    /// The screen position of `id` in `model`, seen by `camera`.
    fn centre_of(model: &Model, camera: &OrbitCamera, id: u64) -> Vec2 {
        let node = model.node(NodeId::new(id)).expect("the node exists");
        camera
            .project(
                world_of(node),
                Vec2::new(800.0, 600.0),
                ViewProjection::Perspective,
            )
            .expect("the node is in front of the camera")
            .position
    }

    #[test]
    fn the_marker_under_the_pointer_wins() {
        let markers = [
            marker(1, Vec2::new(10.0, 10.0), 5.0, 8.0),
            marker(2, Vec2::new(60.0, 10.0), 5.0, 8.0),
        ];
        let pick = |pointer| nearest_marker(markers.into_iter(), pointer);

        assert_eq!(pick(Vec2::new(11.0, 11.0)), Some(NodeId::new(1)));
        assert_eq!(pick(Vec2::new(58.0, 9.0)), Some(NodeId::new(2)));
        // Halfway between the two is inside neither marker.
        assert_eq!(pick(Vec2::new(35.0, 10.0)), None);
    }

    #[test]
    fn the_nearest_of_two_overlapping_markers_wins() {
        let markers = [
            marker(7, Vec2::ZERO, 30.0, 8.0),
            marker(3, Vec2::new(2.0, 0.0), 4.0, 8.0),
        ];
        // The one in front is the one the user can see, whatever the ids are.
        assert_eq!(
            nearest_marker(markers.into_iter(), Vec2::new(1.0, 0.0)),
            Some(NodeId::new(3))
        );
    }

    #[test]
    fn a_marker_is_hit_within_the_radius_it_is_drawn_with() {
        let small = [marker(1, Vec2::ZERO, 1.0, 3.0)];
        assert_eq!(nearest_marker(small.into_iter(), Vec2::new(3.5, 0.0)), None);

        let large = [marker(1, Vec2::ZERO, 1.0, 12.0)];
        assert_eq!(
            nearest_marker(large.into_iter(), Vec2::new(3.5, 0.0)),
            Some(NodeId::new(1))
        );
    }

    #[test]
    fn a_node_is_picked_where_the_camera_draws_it() {
        let model = model_with([
            (1, DVec3::new(0.0, 0.0, 0.0)),
            (2, DVec3::new(0.0, 2.0, 0.0)),
        ]);
        let camera = OrbitCamera::default_pose();
        let size = Vec2::new(800.0, 600.0);
        let pick = |pointer| {
            pick_node(
                &model,
                NodeDisplay::default(),
                &camera,
                size,
                ViewProjection::Perspective,
                pointer,
            )
        };

        assert_eq!(pick(centre_of(&model, &camera, 1)), Some(NodeId::new(1)));
        assert_eq!(pick(centre_of(&model, &camera, 2)), Some(NodeId::new(2)));
        // The two nodes are far apart on screen, so a corner picks neither.
        assert_eq!(pick(Vec2::new(2.0, 2.0)), None);
    }

    #[test]
    fn a_node_behind_the_camera_is_never_picked() {
        let model = model_with([
            (1, DVec3::new(0.0, 0.0, 0.0)),
            // Behind the default camera, which looks along `-X` towards the origin.
            (2, DVec3::new(20.0, 0.0, 0.0)),
        ]);
        let camera = OrbitCamera::default_pose();
        let size = Vec2::new(800.0, 600.0);
        let hidden = model.node(NodeId::new(2)).expect("the node exists");

        // It has no screen position at all, so even a pointer sitting on the camera
        // cannot reach it.
        assert_eq!(
            camera.project(world_of(hidden), size, ViewProjection::Perspective),
            None
        );
        assert_eq!(
            pick_node(
                &model,
                NodeDisplay::default(),
                &camera,
                size,
                ViewProjection::Perspective,
                Vec2::new(5.0, 5.0)
            ),
            None
        );
    }

    #[test]
    fn a_hidden_marker_stays_clickable_where_it_is() {
        // `nodes size 0` hides the markers; the picking falls back to the minimum
        // radius, so the nodes stay reachable exactly where they are.
        let model = model_with([
            (1, DVec3::new(0.0, 0.0, 0.0)),
            (2, DVec3::new(0.0, 2.0, 0.0)),
        ]);
        let camera = OrbitCamera::default_pose();
        let size = Vec2::new(800.0, 600.0);
        let hidden = NodeDisplay {
            size: 0.0,
            ..NodeDisplay::default()
        };
        let pick = |pointer| {
            pick_node(
                &model,
                hidden,
                &camera,
                size,
                ViewProjection::Perspective,
                pointer,
            )
        };

        assert_eq!(pick(centre_of(&model, &camera, 1)), Some(NodeId::new(1)));
        // A marker's width away from it is empty again.
        assert_eq!(pick(Vec2::new(2.0, 2.0)), None);
    }

    #[test]
    fn the_snap_radius_widens_the_zone_around_a_marker() {
        let model = model_with([
            (1, DVec3::new(0.0, 0.0, 0.0)),
            (2, DVec3::new(0.0, 2.0, 0.0)),
        ]);
        let camera = OrbitCamera::default_pose();
        let size = Vec2::new(800.0, 600.0);
        let snap = |pointer, radius| {
            snap_node(
                &model,
                NodeDisplay::default(),
                &camera,
                size,
                ViewProjection::Perspective,
                pointer,
                radius,
            )
        };

        // A point well below node 1, outside the marker and outside the pick radius.
        let away = centre_of(&model, &camera, 1) + Vec2::new(0.0, -40.0);
        assert_eq!(
            pick_node(
                &model,
                NodeDisplay::default(),
                &camera,
                size,
                ViewProjection::Perspective,
                away
            ),
            None,
            "the pick radius already reached that far"
        );
        // The user's radius is what brings the node into reach ...
        assert_eq!(snap(away, 41.0), Some(NodeId::new(1)));
        // ... and a radius that stops short of it leaves the ground point alone.
        assert_eq!(snap(away, 20.0), None);
        // A node is always snappable on its own marker, whatever the radius is.
        assert_eq!(
            snap(centre_of(&model, &camera, 1), 1.0),
            Some(NodeId::new(1))
        );
        assert_eq!(
            snap(centre_of(&model, &camera, 2), 1.0),
            Some(NodeId::new(2))
        );
    }

    #[test]
    fn the_middle_of_a_member_is_snapped_within_the_capture_radius() {
        let model = model_with_a_beam();
        let camera = OrbitCamera::default_pose();
        let size = Vec2::new(800.0, 600.0);
        let middle = Beam::middle(
            model.node(NodeId::new(1)).expect("the start").position,
            model.node(NodeId::new(2)).expect("the end").position,
        );
        let centre = camera
            .project(world(middle), size, ViewProjection::Perspective)
            .expect("the middle is in front of the camera")
            .position;
        let snap = |pointer, radius| {
            snap_beam_middle(
                &model,
                &camera,
                size,
                ViewProjection::Perspective,
                pointer,
                radius,
            )
        };

        // On the middle, the member is captured and the point handed back is that middle -
        // the very point a node created there is checked against when the member is cut.
        assert_eq!(snap(centre, 1.0), Some((BeamId::new(1), middle)));
        // At an end there is no middle to capture: that end is a node, and the node snapping
        // of the beam tool is what reaches it.
        let end = centre_of(&model, &camera, 1);
        assert_eq!(snap(end, 1.0), None);
        // The user's radius is what widens the zone around the middle, exactly like the one
        // around a marker.
        let away = centre + Vec2::new(0.0, 20.0);
        assert_eq!(snap(away, 25.0), Some((BeamId::new(1), middle)));
        assert_eq!(snap(away, 10.0), None);
    }

    #[test]
    fn a_point_along_a_member_is_snapped_within_the_capture_radius() {
        let model = model_with_a_beam();
        let camera = OrbitCamera::default_pose();
        let size = Vec2::new(800.0, 600.0);
        let start = model.node(NodeId::new(1)).expect("the start").position;
        let end = model.node(NodeId::new(2)).expect("the end").position;
        let length = (end - start).length();
        // A quarter of the way along the member, and its projection on screen.
        let quarter = start + (end - start) * 0.25;
        let centre = camera
            .project(world(quarter), size, ViewProjection::Perspective)
            .expect("the point is in front of the camera")
            .position;
        let snap = |pointer, radius| {
            snap_beam(
                &model,
                &camera,
                size,
                ViewProjection::Perspective,
                pointer,
                radius,
            )
        };

        // On the member the point is captured with the member's id and its two ends - the crosshair
        // slides along it from there, and the command cuts it by the id. The point is the one of the
        // member the pointer covers: its projection is where the pointer stands, and it sits between
        // the two ends.
        let captured = snap(centre, 1.0).expect("the member is under the pointer");
        assert_eq!(captured.beam, BeamId::new(1));
        assert_eq!((captured.start, captured.end), (start, end));
        let drawn = camera
            .project(world(captured.point), size, ViewProjection::Perspective)
            .expect("the captured point is in front of the camera");
        assert!(
            drawn.position.distance(centre) < 1e-3,
            "the captured point is not under the pointer: {:?} vs {centre:?}",
            drawn.position
        );
        assert!(captured.distance() > 0.0 && captured.distance() < length);

        // The user's radius widens the zone around the member, like the one around a marker.
        let away = centre + Vec2::new(0.0, 20.0);
        assert!(snap(away, 25.0).is_some());
        assert_eq!(snap(away, 10.0), None);
        // A pointer near an end is clamped to that end: its distance is the length itself, which is
        // the node the command names instead of creating one.
        let end_centre = centre_of(&model, &camera, 2);
        let captured = snap(end_centre, 1.0).expect("an end is on the member");
        assert_eq!(captured.point, end);
        assert!((captured.distance() - length).abs() < 1e-9);

        // A parallel view puts no perspective on the member, so its screen fraction is the member's
        // own: the quarter point comes back as the quarter of the length.
        let quarter_screen = camera
            .project(world(quarter), size, ViewProjection::Parallel)
            .expect("the point is in front of the camera")
            .position;
        let captured = snap_beam(
            &model,
            &camera,
            size,
            ViewProjection::Parallel,
            quarter_screen,
            1.0,
        )
        .expect("the member is under the pointer");
        assert!(
            (captured.point - quarter).length() < 1e-4,
            "{:?}",
            captured.point
        );
    }

    #[test]
    fn the_hover_is_latched_while_the_ui_owns_the_pointer() {
        let node = Pick {
            node: Some(NodeId::new(3)),
            beam: None,
        };
        // A free view picks whatever is under the pointer.
        assert_eq!(
            hover_after(
                false,
                false,
                false,
                Pick {
                    node: Some(NodeId::new(1)),
                    beam: None,
                },
                node
            ),
            node
        );
        assert_eq!(
            hover_after(false, false, false, node, Pick::default()),
            Pick::default()
        );
        // Over a panel, and while a button is down, the last hover is kept.
        assert_eq!(hover_after(false, true, false, node, Pick::default()), node);
        assert_eq!(hover_after(false, false, true, node, Pick::default()), node);
        // A tool in hand owns the viewport: nothing is highlighted.
        assert_eq!(hover_after(true, false, false, node, node), Pick::default());
    }

    #[test]
    fn a_selection_of_a_deleted_object_is_pruned() {
        let model = model_with_a_beam();
        let mut selection = Selection::default();
        selection.replace(
            [NodeId::new(1), NodeId::new(2)].into_iter().collect(),
            [BeamId::new(1)].into_iter().collect(),
        );
        assert!(selection.set_hovered_node(Some(NodeId::new(2))));
        assert!(selection.set_hovered_beam(Some(BeamId::new(1))));
        assert_eq!(selection.node_count() + selection.beam_count(), 3);

        // Everything still exists: nothing is dropped.
        selection.retain_existing(&model);
        assert!(selection.contains_node(NodeId::new(1)));
        assert!(selection.contains_beam(BeamId::new(1)));
        assert_eq!(selection.hovered_node(), Some(NodeId::new(2)));
        assert_eq!(selection.hovered_beam(), Some(BeamId::new(1)));

        // An empty model keeps neither.
        selection.retain_existing(&Model::default());
        assert!(selection.is_empty());
        assert_eq!(selection.hovered_node(), None);
        assert_eq!(selection.hovered_beam(), None);
        assert_eq!(selection.iter_nodes().count(), 0);
        assert_eq!(selection.iter_beams().count(), 0);
    }

    #[test]
    fn the_hover_reports_its_changes_once() {
        let mut selection = Selection::default();
        assert!(!selection.set_hovered_node(None));
        assert!(selection.set_hovered_node(Some(NodeId::new(1))));
        assert!(!selection.set_hovered_node(Some(NodeId::new(1))));
        assert!(selection.set_hovered_node(None));

        assert!(!selection.set_hovered_beam(None));
        assert!(selection.set_hovered_beam(Some(BeamId::new(2))));
        assert!(!selection.set_hovered_beam(Some(BeamId::new(2))));
        assert!(selection.set_hovered_beam(None));
    }

    #[test]
    fn a_click_on_a_beam_queues_the_beam_line() {
        let beam = Pick {
            node: None,
            beam: Some(BeamId::new(4)),
        };
        assert_eq!(beam.selection_line(false).as_deref(), Some("select beam 4"));
        assert_eq!(
            beam.selection_line(true).as_deref(),
            Some("select beam 4 toggle")
        );
        // Nothing under the pointer queues nothing; the click then clears.
        assert_eq!(Pick::default().selection_line(false), None);
    }

    #[test]
    fn a_node_wins_over_the_beam_that_hangs_from_it() {
        let both = Pick {
            node: Some(NodeId::new(2)),
            beam: Some(BeamId::new(4)),
        };
        assert_eq!(both.selection_line(false).as_deref(), Some("select node 2"));
        assert_eq!(
            both.selection_line(true).as_deref(),
            Some("select node 2 toggle")
        );
    }

    #[test]
    fn the_distance_to_a_segment_is_measured_to_the_nearest_point() {
        let a = Vec2::new(0.0, 0.0);
        let b = Vec2::new(10.0, 0.0);
        assert!((distance_to_segment(Vec2::new(5.0, 3.0), a, b) - 3.0).abs() < 1e-6);
        // Beyond the ends the distance is to the end itself.
        assert!((distance_to_segment(Vec2::new(-4.0, 3.0), a, b) - 5.0).abs() < 1e-6);
        assert!((distance_to_segment(Vec2::new(14.0, 3.0), a, b) - 5.0).abs() < 1e-6);
        // A segment collapsed to a point behaves like one.
        assert!((distance_to_segment(Vec2::new(3.0, 4.0), a, a) - 5.0).abs() < 1e-6);
    }

    #[test]
    fn a_beam_is_picked_along_the_line_between_its_two_ends() {
        let model = model_with_a_beam();
        let camera = OrbitCamera::default_pose();
        let size = Vec2::new(800.0, 600.0);
        let start = centre_of(&model, &camera, 1);
        let end = centre_of(&model, &camera, 2);
        let middle = start + (end - start) * 0.5;
        let nodes = NodeDisplay::default();
        let beams = BeamDisplay::default();

        // Halfway along the member the pointer is on the beam ...
        assert_eq!(
            pick_beam(
                &model,
                beams,
                &camera,
                size,
                ViewProjection::Perspective,
                middle
            ),
            Some(BeamId::new(1))
        );
        assert_eq!(
            pick(
                &model,
                nodes,
                beams,
                &camera,
                size,
                ViewProjection::Perspective,
                middle
            ),
            Pick {
                node: None,
                beam: Some(BeamId::new(1)),
            }
        );

        // ... well off the line it is empty ...
        let off = middle + Vec2::new(80.0, 80.0);
        assert_eq!(
            pick_beam(
                &model,
                beams,
                &camera,
                size,
                ViewProjection::Perspective,
                off
            ),
            None
        );

        // ... and at an end the node is what a click gets.
        assert_eq!(
            pick(
                &model,
                nodes,
                beams,
                &camera,
                size,
                ViewProjection::Perspective,
                start
            ),
            Pick {
                node: Some(NodeId::new(1)),
                beam: None,
            }
        );
    }
}
