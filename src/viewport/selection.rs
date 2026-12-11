//! Node selection in the 3D view: what the pointer is on, and what the user picked.
//!
//! Selection is **view** state - the model carries neither a selection nor an
//! appearance of its own, so nothing here is undoable and nothing is written to the
//! project. It has two halves, and they have different owners:
//!
//! - `selected` is application state: the overlay draws it and the console records it,
//!   so it changes only through the command bus (`select node …`), of which
//!   `dispatch_commands` is the single writer.
//! - `hovered` is a pointer transient, written here every frame, like a widget's hover
//!   flag (`.clinerules/40-command-first.md`, *allowed direct writes*). It is **latched**
//!   while the UI owns the pointer: reaching a panel leaves the viewport, and the node
//!   the user just pointed at is what the highlight - and the panel - is about.
//!
//! The picking is screen-space: every node is projected with
//! [`OrbitCamera::project`], and the node nearest the pointer wins among those it is
//! inside - the radius the marker covers on screen, or [`PICK_RADIUS`] for a marker
//! smaller than that. Two overlapping markers resolve to the one nearest the camera,
//! which is the one the user can see. No picking pass and no ray against a sphere: a
//! 10 cm marker is a couple of points wide, which a mesh raycast cannot hit reliably.

use std::collections::BTreeSet;

use bevy::input::mouse::MouseButton;
use bevy::prelude::*;
use bevy::window::{PrimaryWindow, RequestRedraw};
use bevy_egui::input::EguiWantsInput;

use crate::app::input::UiPointerCapture;
use crate::app::settings::{NodeDisplay, NodeTool};
use crate::command::CommandRequest;
use crate::model::{Model, Node, NodeId};

use super::orbit::{OrbitCamera, ViewProjection, sync_camera};

/// How far the pointer may travel between press and release and still count as a
/// click, in logical points.
///
/// A drag belongs to the camera, so it never selects - not even in a navigation style
/// that orbits with the left button.
const CLICK_TOLERANCE: f32 = 4.0;

/// Smallest radius a marker can be hit with, in points.
///
/// A marker shrinks with the distance (`nodes size` is centimetres), and a node the
/// user can see has to stay clickable even when it is a couple of points wide.
const PICK_RADIUS: f32 = 8.0;

/// The nodes selected in the 3D view, and the one the pointer is on.
///
/// `selected` is written by the command bus only; `hovered` by [`select_tool`] only -
/// see the module documentation. A node can be both: the overlay then paints it as
/// selected, since that is the stronger state.
#[derive(Resource, Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct NodeSelection {
    /// The nodes the user picked, in id order.
    selected: BTreeSet<NodeId>,
    /// The node the pointer is on, `None` over the empty view.
    hovered: Option<NodeId>,
}

impl NodeSelection {
    /// The selected nodes, in id order.
    pub(crate) fn selected(&self) -> &BTreeSet<NodeId> {
        &self.selected
    }

    /// The node the pointer is on, if any.
    pub(crate) fn hovered(&self) -> Option<NodeId> {
        self.hovered
    }

    /// Every selected node, in id order.
    pub(crate) fn iter(&self) -> impl Iterator<Item = NodeId> + '_ {
        self.selected.iter().copied()
    }

    /// Whether the user has selected nothing.
    pub(crate) fn is_empty(&self) -> bool {
        self.selected.is_empty()
    }

    /// How many nodes are selected.
    pub(crate) fn len(&self) -> usize {
        self.selected.len()
    }

    /// Whether `id` is selected.
    pub(crate) fn contains(&self, id: NodeId) -> bool {
        self.selected.contains(&id)
    }

    /// Replaces the selected set, leaving the pointer-owned hover alone.
    pub(crate) fn replace(&mut self, selected: BTreeSet<NodeId>) {
        self.selected = selected;
    }

    /// Records the node under the pointer; reports whether that changed.
    pub(crate) fn set_hovered(&mut self, hovered: Option<NodeId>) -> bool {
        if self.hovered == hovered {
            return false;
        }
        self.hovered = hovered;
        true
    }

    /// Drops every node the model no longer holds.
    ///
    /// Called by the dispatcher after each change to the model, so the selection can
    /// never name a node that is gone - deleted by a command, or left unused by an
    /// undone addition.
    pub(crate) fn retain_existing(&mut self, model: &Model) {
        self.selected.retain(|id| model.node(*id).is_some());
        if self.hovered.is_some_and(|id| model.node(id).is_none()) {
            self.hovered = None;
        }
    }
}

/// The select tool: the mode of "no tool is armed".
pub(crate) struct NodeSelectPlugin;

impl Plugin for NodeSelectPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<NodeSelection>()
            // The picking projects with the camera pose, so it runs after the camera
            // has been derived from `OrbitCamera` this frame.
            .add_systems(Update, select_tool.after(sync_camera));
    }
}

/// Highlights the node under the pointer and turns a click on one into a `select` line.
///
/// The tool owns no behaviour: a click queues the very command the user could type, so
/// a click and a typed `select node 3` are one action and one log line. What it does own
/// is the aiming - which node the pointer is over - and the hover, which is a pointer
/// transient and is therefore written here directly.
#[allow(clippy::too_many_arguments)]
fn select_tool(
    tool: Res<NodeTool>,
    capture: Res<UiPointerCapture>,
    egui_wants: Res<EguiWantsInput>,
    buttons: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    windows: Query<&Window, With<PrimaryWindow>>,
    cameras: Query<&OrbitCamera>,
    model: Res<Model>,
    display: Res<NodeDisplay>,
    projection: Res<ViewProjection>,
    mut selection: ResMut<NodeSelection>,
    mut press: Local<Option<Vec2>>,
    mut requests: MessageWriter<CommandRequest>,
    mut redraw: MessageWriter<RequestRedraw>,
) {
    let Ok(window) = windows.single() else {
        return;
    };
    let Some(pointer) = window.cursor_position() else {
        *press = None;
        // The pointer left the window, so it left the view: nothing stays highlighted.
        if selection.set_hovered(None) {
            redraw.write(RequestRedraw);
        }
        return;
    };
    let Ok(camera) = cameras.single() else {
        return;
    };
    // The camera renders the whole window: its viewport is the window's size in points,
    // which is the space the pointer is reported in as well.
    let size = Vec2::new(window.width(), window.height());
    let mode = *projection;

    // `wants_pointer_input` also covers a panel edge the pointer is dragging, which
    // sits half outside the panel it resizes.
    let over_ui = capture.over_ui() || egui_wants.wants_pointer_input();
    let pressed = buttons.any_pressed([MouseButton::Left, MouseButton::Right, MouseButton::Middle]);
    let picked = if tool.armed || over_ui || pressed {
        None
    } else {
        pick_node(&model, *display, camera, size, mode, pointer)
    };
    let next = hover_after(tool.armed, over_ui, pressed, selection.hovered(), picked);
    if selection.set_hovered(next) {
        redraw.write(RequestRedraw);
    }

    if buttons.just_pressed(MouseButton::Left) {
        // A press the UI took, or one that belongs to a tool, is not a select gesture.
        *press = (!over_ui && !tool.armed).then_some(pointer);
    }
    if !buttons.just_released(MouseButton::Left) {
        return;
    }
    let Some(start) = press.take() else {
        return;
    };
    if tool.armed || over_ui || start.distance(pointer) > CLICK_TOLERANCE {
        return;
    }

    // `Shift` adds the node to the selection - or drops it, when it is already in. A drag
    // is a camera gesture in every navigation style, so a `Shift` click never moves the
    // view.
    let additive = keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight);
    let line = match pick_node(&model, *display, camera, size, mode, pointer) {
        Some(id) if additive => format!("select node {id} toggle"),
        Some(id) => format!("select node {id}"),
        // A click on the empty view clears the selection, and logs nothing while there
        // is nothing to clear.
        None if !selection.is_empty() => "select clear".to_owned(),
        None => return,
    };
    requests.write(CommandRequest::new(line));
}

/// The hover a frame leaves behind, given what the pointer is on.
///
/// A tool in hand owns the viewport, so nothing is highlighted. While the UI holds the
/// pointer the previous value is kept: the pointer has to leave the viewport to reach a
/// panel, and dropping the highlight on the way would drop the very node the panel is
/// about. A held button is a drag, not a hover.
fn hover_after(
    armed: bool,
    over_ui: bool,
    pressed: bool,
    current: Option<NodeId>,
    picked: Option<NodeId>,
) -> Option<NodeId> {
    if armed {
        None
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
fn pick_node(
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

/// The marker `pointer` hits: the one nearest the camera of those it is inside.
fn nearest_marker(markers: impl Iterator<Item = ProjectedMarker>, pointer: Vec2) -> Option<NodeId> {
    markers
        .filter(|marker| marker.position.distance(pointer) <= marker.radius)
        .min_by(|a, b| a.depth.total_cmp(&b.depth))
        .map(|marker| marker.id)
}

/// Where a node is drawn, in world units (metres).
pub(crate) fn world_of(node: &Node) -> Vec3 {
    Vec3::new(
        node.position.x as f32,
        node.position.y as f32,
        node.position.z as f32,
    )
}

#[cfg(test)]
mod tests {
    use bevy::math::DVec3;

    use super::*;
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
    fn the_hover_is_latched_while_the_ui_owns_the_pointer() {
        let node = Some(NodeId::new(3));
        // A free view picks whatever is under the pointer.
        assert_eq!(
            hover_after(false, false, false, Some(NodeId::new(1)), node),
            node
        );
        assert_eq!(hover_after(false, false, false, node, None), None);
        // Over a panel, and while a button is down, the last hover is kept.
        assert_eq!(hover_after(false, true, false, node, None), node);
        assert_eq!(hover_after(false, false, true, node, None), node);
        // A tool in hand owns the viewport: nothing is highlighted.
        assert_eq!(hover_after(true, false, false, node, node), None);
    }

    #[test]
    fn a_selection_of_a_deleted_node_is_pruned() {
        let model = model_with([(1, DVec3::ZERO), (2, DVec3::new(1.0, 0.0, 0.0))]);
        let mut selection = NodeSelection::default();
        selection.replace([NodeId::new(1), NodeId::new(2)].into_iter().collect());
        selection.set_hovered(Some(NodeId::new(2)));

        // Both still exist: nothing is dropped.
        selection.retain_existing(&model);
        assert!(selection.contains(NodeId::new(1)));
        assert_eq!(selection.hovered(), Some(NodeId::new(2)));

        // An empty model keeps neither.
        selection.retain_existing(&Model::default());
        assert!(selection.is_empty());
        assert_eq!(selection.hovered(), None);
        assert_eq!(selection.iter().count(), 0);
    }

    #[test]
    fn the_hover_reports_its_changes_once() {
        let mut selection = NodeSelection::default();
        assert!(!selection.set_hovered(None));
        assert!(selection.set_hovered(Some(NodeId::new(1))));
        assert!(!selection.set_hovered(Some(NodeId::new(1))));
        assert!(selection.set_hovered(None));
    }
}
