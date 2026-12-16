//! The selection window: the rubber band (and the free-form lasso) a press on the empty view
//! draws, and the objects it covers.
//!
//! The gesture is **view** state, like the hover and the sets themselves. It changes nothing on
//! its own: while it runs it only *previews* the objects it would pick, and the click (or the
//! release) that validates it queues the very `select …` line the user could have typed. So a
//! box selection is one command, one log line and one dispatcher write, exactly like a click.
//!
//! Three gestures, told apart by how the button behaves:
//!
//! - **Click, then move**: the click arms a rectangle anchored where it landed. Moving the pointer
//!   **left** of the anchor makes it a **crossing** window (light green) - every object with any
//!   part inside; moving **right** makes it an **enclosing** window (light blue) - only the objects
//!   wholly inside. A second left click validates.
//! - **Press and drag**: once the pointer travels past [`CLICK_TOLERANCE`] the press becomes a
//!   free-form **lasso** (light green, a crossing selection) that follows the pointer; the release
//!   validates.
//!
//! Only a press that lands on the **empty** view starts a window: a press on a node or a member
//! keeps its meaning (select on release, grab a selected one, or the camera's own drag). A tool in
//! hand, a move in flight, the UI under the pointer and a `Ctrl`/`Alt` chord (the navigation
//! styles' own modifiers) all keep the gesture out.
//!
//! The preview sets are rebuilt every frame the gesture runs, so the overlay can highlight them
//! live; they never enter the [`Selection`](super::selection::Selection), so the status bar, the
//! sheets and the canonical `select` line only ever see a finished pick.

use bevy::input::mouse::MouseButton;
use bevy::prelude::*;
use bevy::window::{PrimaryWindow, RequestRedraw};
use bevy_egui::input::EguiWantsInput;

use crate::app::input::UiPointerCapture;
use crate::app::settings::{BeamTool, NodeTool};
use crate::command::CommandRequest;
use crate::model::{BeamId, Model, NodeId};

use super::move_tool::MoveTool;
use super::orbit::{OrbitCamera, ViewProjection, sync_camera};
use super::selection::{CLICK_TOLERANCE, PickContext, Selection, pick, world, world_of};

/// Smallest pointer travel the lasso keeps as a new vertex, in points.
///
/// The pointer is sampled on every frame the lasso runs; a vertex closer than this to the last one
/// would only add a segment nobody can see.
const LASSO_STEP: f32 = 1.5;

/// Which of the two selections the rectangle performs.
///
/// The direction the pointer takes from the point the click landed on decides it: moving **left**
/// is the **crossing** selection (green, anything touched), moving **right** the **enclosing**
/// one (blue, only what is wholly inside). The lasso is always a crossing selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SelectMode {
    /// Every object with any part inside the box.
    Crossing,
    /// Only the objects wholly inside the box.
    Window,
}

impl SelectMode {
    /// The mode a rectangle between `anchor` and `current` selects with.
    fn of(anchor: Vec2, current: Vec2) -> Self {
        if current.x < anchor.x {
            Self::Crossing
        } else {
            Self::Window
        }
    }
}

/// The shape the gesture is drawing, as the overlay reads it.
///
/// Points are in points from the top-left of the camera's viewport - the same space the picking
/// projects into - so an overlay maps them onto the screen with the rectangle it draws into.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Band<'a> {
    /// The rubber band between the point the click landed on and the pointer.
    Rectangle {
        /// The point the click landed on.
        anchor: Vec2,
        /// Where the pointer is now.
        current: Vec2,
        /// The selection the direction stands for.
        mode: SelectMode,
    },
    /// The free-form path the pointer followed while the button was held.
    Lasso {
        /// The pointer path, oldest first, at least two points.
        points: &'a [Vec2],
    },
}

/// The gesture in flight.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Gesture {
    /// The left button went down on the empty view; not yet a click or a drag.
    Pressed {
        /// Where the button went down.
        anchor: Vec2,
    },
    /// A click released on the empty view: the rectangle follows the pointer.
    Rectangle {
        /// Where the click landed.
        anchor: Vec2,
        /// Where the pointer is now.
        current: Vec2,
    },
    /// The button is held and the pointer travelled: the lasso follows it.
    Lasso,
}

/// The selection window a press on the empty view draws, and the objects it currently covers.
///
/// The resource is the whole state of the gesture: its shape, the pointer it may have lost, the
/// lasso's path and the two preview sets. The buffers are reused from one gesture to the next, so
/// a box allocates once and then only clears.
#[derive(Resource, Debug, Default)]
pub(crate) struct SelectionWindow {
    /// What the gesture is doing, `None` while no box is on screen.
    gesture: Option<Gesture>,
    /// The last pointer position seen, kept while the pointer is outside the window.
    last: Option<Vec2>,
    /// The pointer path of the lasso in flight.
    lasso: Vec<Vec2>,
    /// The nodes the box currently covers, in id order.
    preview_nodes: Vec<NodeId>,
    /// The beams the box currently covers, in id order.
    preview_beams: Vec<BeamId>,
}

impl SelectionWindow {
    /// Whether a box or a lasso is on screen.
    pub(crate) fn is_active(&self) -> bool {
        self.gesture.is_some()
    }

    /// Drops the gesture and its preview; reports whether there was one.
    pub(crate) fn cancel(&mut self) -> bool {
        self.reset()
    }

    /// An armed rectangle at `anchor`, for the tests of the systems that read the gesture.
    #[cfg(test)]
    pub(crate) fn armed(anchor: Vec2) -> Self {
        Self {
            gesture: Some(Gesture::Rectangle {
                anchor,
                current: anchor,
            }),
            ..Self::default()
        }
    }

    /// The nodes the box currently covers, in id order.
    pub(crate) fn preview_nodes(&self) -> &[NodeId] {
        &self.preview_nodes
    }

    /// The beams the box currently covers, in id order.
    pub(crate) fn preview_beams(&self) -> &[BeamId] {
        &self.preview_beams
    }

    /// The shape the overlay draws, `None` while the press has not become one yet.
    pub(crate) fn band(&self) -> Option<Band<'_>> {
        match self.gesture? {
            Gesture::Pressed { .. } => None,
            Gesture::Rectangle { anchor, current } => Some(Band::Rectangle {
                anchor,
                current,
                mode: SelectMode::of(anchor, current),
            }),
            Gesture::Lasso => Some(Band::Lasso {
                points: &self.lasso,
            }),
        }
    }

    /// Forgets the gesture, its path and its preview.
    ///
    /// Returns whether something was dropped, so a caller only asks for a redraw when the screen
    /// really changes.
    fn reset(&mut self) -> bool {
        let active = self.gesture.is_some();
        self.gesture = None;
        self.lasso.clear();
        self.preview_nodes.clear();
        self.preview_beams.clear();
        active
    }

    /// Advances the gesture by one frame; reports what the frame produced.
    ///
    /// The pointer fields are read as the frame found them; `started_on_empty` is what the press
    /// computed with the same picking a click uses. Pure over the resource, so the whole state
    /// machine is testable without a window: the system only feeds it and applies the outcome.
    fn advance(&mut self, frame: PointerFrame) -> Step {
        // A tool in hand owns the viewport: a box in flight is dropped.
        if frame.blocked {
            return if self.reset() {
                Step::Changed
            } else {
                Step::Idle
            };
        }
        // The pointer of the frame, or the last one seen while it was out of the window.
        let pointer = frame.position.or(self.last);
        if let Some(position) = frame.position {
            self.last = Some(position);
        }

        match self.gesture {
            None => {
                let Some(anchor) = pointer else {
                    return Step::Idle;
                };
                if frame.just_pressed && !frame.over_ui && frame.started_on_empty {
                    self.gesture = Some(Gesture::Pressed { anchor });
                    Step::Changed
                } else {
                    Step::Idle
                }
            }
            Some(Gesture::Pressed { anchor }) => {
                let Some(position) = pointer else {
                    return Step::Idle;
                };
                if frame.pressed {
                    if anchor.distance(position) > CLICK_TOLERANCE {
                        self.lasso.clear();
                        self.lasso.push(anchor);
                        self.lasso.push(position);
                        self.gesture = Some(Gesture::Lasso);
                        Step::Changed
                    } else {
                        Step::Idle
                    }
                } else if frame.just_released {
                    if anchor.distance(position) > CLICK_TOLERANCE {
                        // The whole drag happened between two frames: it is a lasso all the
                        // same, and the release validates it.
                        self.lasso.clear();
                        self.lasso.push(anchor);
                        self.lasso.push(position);
                        self.gesture = Some(Gesture::Lasso);
                        Step::Commit
                    } else {
                        self.gesture = Some(Gesture::Rectangle {
                            anchor,
                            current: position,
                        });
                        Step::Changed
                    }
                } else {
                    // The button went up without a release this build saw (the window lost
                    // focus): there is no click to keep.
                    self.reset();
                    Step::Changed
                }
            }
            Some(Gesture::Rectangle { anchor, current }) => {
                if frame.just_pressed && !frame.over_ui {
                    // The validating click is where the rectangle ends, so the preview is
                    // collected from the rectangle the user sees before the line is built.
                    if let Some(position) = pointer {
                        self.gesture = Some(Gesture::Rectangle {
                            anchor,
                            current: position,
                        });
                    }
                    return Step::Commit;
                }
                let Some(position) = pointer else {
                    return Step::Idle;
                };
                if position == current {
                    return Step::Idle;
                }
                self.gesture = Some(Gesture::Rectangle {
                    anchor,
                    current: position,
                });
                Step::Changed
            }
            Some(Gesture::Lasso) => {
                let Some(position) = pointer else {
                    return if frame.just_released {
                        Step::Commit
                    } else {
                        Step::Idle
                    };
                };
                // The vertex of the release is the last one the lasso needs.
                if self
                    .lasso
                    .last()
                    .is_none_or(|last| last.distance(position) >= LASSO_STEP)
                {
                    self.lasso.push(position);
                }
                if frame.just_released {
                    Step::Commit
                } else if frame.pressed {
                    Step::Changed
                } else {
                    // The release was never seen: drop the lasso instead of leaving it armed.
                    self.reset();
                    Step::Changed
                }
            }
        }
    }

    /// Rebuilds the preview sets from the shape the gesture draws.
    ///
    /// The picking is screen-space like the click's: a node is inside when its projected centre
    /// is, a beam when its projected segment is (a crossing selection takes a beam it merely
    /// crosses, an enclosing one only a beam whose two ends are inside).
    fn collect_preview(
        &mut self,
        model: &Model,
        camera: &OrbitCamera,
        size: Vec2,
        projection: ViewProjection,
    ) {
        self.preview_nodes.clear();
        self.preview_beams.clear();
        let Some(band) = self.band() else {
            return;
        };
        let cover = match band {
            Band::Rectangle {
                anchor,
                current,
                mode,
            } => {
                let (min, max) = normalized(anchor, current);
                Cover::Rectangle { min, max, mode }
            }
            Band::Lasso { .. } => Cover::Lasso,
        };
        for node in model.nodes() {
            let Some(centre) = camera.project(world_of(node), size, projection) else {
                continue;
            };
            let inside = match cover {
                Cover::Rectangle { min, max, .. } => point_in_rect(centre.position, min, max),
                Cover::Lasso => point_in_polygon(centre.position, &self.lasso),
            };
            if inside {
                self.preview_nodes.push(node.id);
            }
        }
        for beam in model.beams() {
            let Some((from, to)) = model.beam_ends(beam) else {
                continue;
            };
            let (Some(start), Some(end)) = (
                camera.project(world(from), size, projection),
                camera.project(world(to), size, projection),
            ) else {
                continue;
            };
            let inside = match cover {
                Cover::Rectangle { min, max, mode } => match mode {
                    SelectMode::Crossing => {
                        segment_meets_rect(start.position, end.position, min, max)
                    }
                    SelectMode::Window => {
                        point_in_rect(start.position, min, max)
                            && point_in_rect(end.position, min, max)
                    }
                },
                Cover::Lasso => segment_meets_polygon(start.position, end.position, &self.lasso),
            };
            if inside {
                self.preview_beams.push(beam.id);
            }
        }
    }

    /// The `select …` line the preview becomes, `None` when it asks for nothing.
    ///
    /// The ids are sorted and the nodes come first, so the line is the canonical form `select`
    /// prints. `add` is the `Shift` modifier: it extends the current selection instead of
    /// replacing it. An empty box replaces with `select clear` - and asks for nothing while there
    /// is nothing to clear, nor when it would have to add nothing.
    fn commit_line(&mut self, selection: &Selection, add: bool) -> Option<String> {
        self.preview_nodes.sort_unstable();
        self.preview_beams.sort_unstable();
        if self.preview_nodes.is_empty() && self.preview_beams.is_empty() {
            if add || selection.is_empty() {
                return None;
            }
            return Some("select clear".to_owned());
        }
        let mut line = String::from("select");
        if !self.preview_nodes.is_empty() {
            line.push_str(" node");
            for id in &self.preview_nodes {
                line.push_str(&format!(" {id}"));
            }
        }
        if !self.preview_beams.is_empty() {
            line.push_str(" beam");
            for id in &self.preview_beams {
                line.push_str(&format!(" {id}"));
            }
        }
        if add {
            line.push_str(" add");
        }
        Some(line)
    }
}

/// What a frame of the gesture asks the system to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    /// Nothing on screen changed.
    Idle,
    /// The band or the preview changed and the screen has to follow.
    Changed,
    /// The gesture wants its preview committed; the caller builds the line and resets it.
    Commit,
}

/// What the pointer and the view report to one frame of the gesture.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct PointerFrame {
    /// Pointer position in points from the top-left of the viewport, `None` outside the window.
    position: Option<Vec2>,
    /// Whether the left button is held.
    pressed: bool,
    /// Whether it went down this frame.
    just_pressed: bool,
    /// Whether it came up this frame.
    just_released: bool,
    /// Whether a panel or a popup holds the pointer.
    over_ui: bool,
    /// Whether a tool or a move owns the viewport.
    blocked: bool,
    /// Whether the press that started the gesture landed on the empty view.
    started_on_empty: bool,
}

/// The shape the preview is tested against, after the gesture was read.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Cover {
    /// A normalized rectangle and the selection its direction stands for.
    Rectangle {
        /// Top-left corner, componentwise.
        min: Vec2,
        /// Bottom-right corner, componentwise.
        max: Vec2,
        /// The selection the rectangle performs.
        mode: SelectMode,
    },
    /// The lasso path in [`SelectionWindow::lasso`].
    Lasso,
}

/// The selection window's gesture: the press that starts it, its preview and its validation.
pub(crate) struct SelectionWindowPlugin;

impl Plugin for SelectionWindowPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<SelectionWindow>().add_systems(
            Update,
            // After the select tool: the tool owns the click that picks an object (and the
            // grab a selected one starts); the window only takes the presses it leaves alone -
            // the ones on the empty view - and the tool then stands down while it runs.
            selection_window_tool
                .after(sync_camera)
                .after(super::selection::select_tool),
        );
    }
}

/// Runs the selection window: reads the pointer, advances the gesture and queues its command.
#[allow(clippy::too_many_arguments)]
fn selection_window_tool(
    tool: Res<NodeTool>,
    beam_tool: Res<BeamTool>,
    move_tool: Res<MoveTool>,
    capture: Res<UiPointerCapture>,
    egui_wants: Res<EguiWantsInput>,
    buttons: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    windows: Query<&Window, With<PrimaryWindow>>,
    cameras: Query<&OrbitCamera>,
    model: Res<Model>,
    pick_context: PickContext,
    selection: Res<Selection>,
    mut window: ResMut<SelectionWindow>,
    mut requests: MessageWriter<CommandRequest>,
    mut redraw: MessageWriter<RequestRedraw>,
) {
    // A tool in hand, or a move in flight, owns the viewport: a box would only fight them.
    let blocked = tool.armed || beam_tool.armed || move_tool.is_grab() || move_tool.is_origin();
    let Ok(primary) = windows.single() else {
        if window.cancel() {
            redraw.write(RequestRedraw);
        }
        return;
    };
    let Ok(camera) = cameras.single() else {
        if window.cancel() {
            redraw.write(RequestRedraw);
        }
        return;
    };
    // The camera renders the 3D pane: its viewport is the rectangle the gesture is measured in,
    // and a hidden 3D view has none - there is nowhere to draw a box.
    let Some(viewport) = pick_context.view.viewport() else {
        if window.cancel() {
            redraw.write(RequestRedraw);
        }
        return;
    };
    let size = Vec2::new(viewport.width(), viewport.height());
    let position = primary
        .cursor_position()
        .map(|pointer| pointer - Vec2::new(viewport.min.x, viewport.min.y));
    // `wants_pointer_input` also covers a panel edge the pointer is dragging, which sits half
    // outside the panel it resizes.
    let over_ui = capture.over_ui() || egui_wants.wants_pointer_input();
    let just_pressed = buttons.just_pressed(MouseButton::Left);

    // The press only starts a window when it lands on the empty view, which is exactly the
    // question the click asks - the same picker, so the two can never disagree. A `Ctrl`/`Alt`
    // chord belongs to the navigation styles (Maya orbits with `Alt` + left drag).
    let camera_modifier = keys.pressed(KeyCode::ControlLeft)
        || keys.pressed(KeyCode::ControlRight)
        || keys.pressed(KeyCode::AltLeft)
        || keys.pressed(KeyCode::AltRight);
    let started_on_empty = just_pressed
        && !over_ui
        && !blocked
        && !camera_modifier
        && position.is_some_and(|pointer| {
            pick(
                &model,
                *pick_context.nodes,
                *pick_context.beams,
                camera,
                size,
                *pick_context.projection,
                pointer,
            )
            .is_empty()
        });
    let frame = PointerFrame {
        position,
        pressed: buttons.pressed(MouseButton::Left),
        just_pressed,
        just_released: buttons.just_released(MouseButton::Left),
        over_ui,
        blocked,
        started_on_empty,
    };
    let step = window.advance(frame);
    if window.is_active() {
        window.collect_preview(&model, camera, size, *pick_context.projection);
    }
    match step {
        Step::Idle => {}
        Step::Changed => {
            redraw.write(RequestRedraw);
        }
        Step::Commit => {
            let shift = keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight);
            if let Some(line) = window.commit_line(&selection, shift) {
                requests.write(CommandRequest::new(line));
            }
            window.reset();
            redraw.write(RequestRedraw);
        }
    }
}

/// The rectangle's corners as `min`/`max`, componentwise.
/// The window `a`..`b` normalised to `(min, max)`.
pub(crate) fn normalized(a: Vec2, b: Vec2) -> (Vec2, Vec2) {
    (a.min(b), a.max(b))
}

/// Whether `point` is inside the rectangle `min`..`max`.
pub(crate) fn point_in_rect(point: Vec2, min: Vec2, max: Vec2) -> bool {
    point.x >= min.x && point.x <= max.x && point.y >= min.y && point.y <= max.y
}

/// Whether the segment `a`..`b` has any part inside the rectangle `min`..`max`.
pub(crate) fn segment_meets_rect(a: Vec2, b: Vec2, min: Vec2, max: Vec2) -> bool {
    if point_in_rect(a, min, max) || point_in_rect(b, min, max) {
        return true;
    }
    // Both ends are outside, so the segment is inside only when it crosses an edge - which also
    // covers a segment that runs straight through the rectangle.
    let corners = [min, Vec2::new(max.x, min.y), max, Vec2::new(min.x, max.y)];
    (0..corners.len())
        .any(|index| segments_intersect(a, b, corners[index], corners[(index + 1) % corners.len()]))
}

/// Whether the segments `p1`..`p2` and `p3`..`p4` touch each other.
fn segments_intersect(p1: Vec2, p2: Vec2, p3: Vec2, p4: Vec2) -> bool {
    let d1 = orientation(p3, p4, p1);
    let d2 = orientation(p3, p4, p2);
    let d3 = orientation(p1, p2, p3);
    let d4 = orientation(p1, p2, p4);
    if ((d1 > 0.0 && d2 < 0.0) || (d1 < 0.0 && d2 > 0.0))
        && ((d3 > 0.0 && d4 < 0.0) || (d3 < 0.0 && d4 > 0.0))
    {
        return true;
    }
    (d1 == 0.0 && on_segment(p3, p4, p1))
        || (d2 == 0.0 && on_segment(p3, p4, p2))
        || (d3 == 0.0 && on_segment(p1, p2, p3))
        || (d4 == 0.0 && on_segment(p1, p2, p4))
}

/// Twice the signed area of the triangle `a`, `b`, `c`; its sign is the turn's side.
fn orientation(a: Vec2, b: Vec2, c: Vec2) -> f32 {
    (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x)
}

/// Whether `point`, already known to be collinear with `a`..`b`, lies on the segment.
fn on_segment(a: Vec2, b: Vec2, point: Vec2) -> bool {
    point.x >= a.x.min(b.x)
        && point.x <= a.x.max(b.x)
        && point.y >= a.y.min(b.y)
        && point.y <= a.y.max(b.y)
}

/// Whether `point` is inside the closed polygon `polygon`.
///
/// A ray is cast along `+X` and the crossings with the polygon's edges are counted - the even-odd
/// rule, which is also right for a lasso that doubles back over itself. A polygon of fewer than
/// three points encloses nothing.
pub(crate) fn point_in_polygon(point: Vec2, polygon: &[Vec2]) -> bool {
    if polygon.len() < 3 {
        return false;
    }
    let mut inside = false;
    let mut previous = polygon.len() - 1;
    for current in 0..polygon.len() {
        let (a, b) = (polygon[current], polygon[previous]);
        if (a.y > point.y) != (b.y > point.y) {
            let cross_x = a.x + (point.y - a.y) / (b.y - a.y) * (b.x - a.x);
            if point.x < cross_x {
                inside = !inside;
            }
        }
        previous = current;
    }
    inside
}

/// Whether the segment `a`..`b` has any part inside the closed polygon `polygon`.
pub(crate) fn segment_meets_polygon(a: Vec2, b: Vec2, polygon: &[Vec2]) -> bool {
    if polygon.len() < 3 {
        return false;
    }
    if point_in_polygon(a, polygon) || point_in_polygon(b, polygon) {
        return true;
    }
    let mut previous = polygon.len() - 1;
    for current in 0..polygon.len() {
        if segments_intersect(a, b, polygon[previous], polygon[current]) {
            return true;
        }
        previous = current;
    }
    false
}

#[cfg(test)]
mod tests {
    use bevy::math::DVec3;

    use super::*;
    use crate::model::{Beam, ModelEdit, Node};

    /// A model holding the nodes `1` (origin) and `2` (two metres up `+Y`), and the beam joining them.
    fn model_with_a_beam() -> Model {
        let mut model = Model::default();
        for (id, position) in [(1, DVec3::ZERO), (2, DVec3::new(0.0, 2.0, 0.0))] {
            model
                .apply(&ModelEdit::Add(Node::at(NodeId::new(id), position)))
                .expect("the id is free");
        }
        model
            .apply(&ModelEdit::AddBeam(Beam::between(
                BeamId::new(1),
                NodeId::new(1),
                NodeId::new(2),
            )))
            .expect("both ends exist");
        model
    }

    /// The screen position of node `id`, seen by the default camera.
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

    /// A frame with just the pointer moving.
    fn at(position: Vec2) -> PointerFrame {
        PointerFrame {
            position: Some(position),
            ..Default::default()
        }
    }

    /// The frame of a left press that landed on the empty view.
    fn press_on_empty(position: Vec2) -> PointerFrame {
        PointerFrame {
            pressed: true,
            just_pressed: true,
            started_on_empty: true,
            ..at(position)
        }
    }

    #[test]
    fn the_pointer_direction_names_the_selection() {
        let anchor = Vec2::new(100.0, 50.0);
        // Left of the anchor is the crossing selection, right of it the enclosing one.
        assert_eq!(
            SelectMode::of(anchor, Vec2::new(60.0, 90.0)),
            SelectMode::Crossing
        );
        assert_eq!(
            SelectMode::of(anchor, Vec2::new(140.0, 20.0)),
            SelectMode::Window
        );
        // Straight up or down did not go left: the box stays enclosing.
        assert_eq!(
            SelectMode::of(anchor, Vec2::new(100.0, 10.0)),
            SelectMode::Window
        );
    }

    #[test]
    fn a_click_on_the_empty_view_arms_a_rectangle_and_the_next_click_commits() {
        let mut window = SelectionWindow::default();
        // The press starts the gesture; nothing is drawn until it becomes a click or a drag.
        assert_eq!(
            window.advance(press_on_empty(Vec2::new(10.0, 10.0))),
            Step::Changed
        );
        assert!(window.is_active());
        assert_eq!(window.band(), None);

        // The click: the button comes up where it went down, and the rectangle is armed there.
        let release = PointerFrame {
            just_released: true,
            ..at(Vec2::new(10.0, 10.0))
        };
        assert_eq!(window.advance(release), Step::Changed);
        assert_eq!(
            window.band(),
            Some(Band::Rectangle {
                anchor: Vec2::new(10.0, 10.0),
                current: Vec2::new(10.0, 10.0),
                mode: SelectMode::Window,
            })
        );

        // Moving right of the anchor is the enclosing window, left of it the crossing one.
        assert_eq!(window.advance(at(Vec2::new(90.0, 40.0))), Step::Changed);
        assert!(matches!(
            window.band(),
            Some(Band::Rectangle {
                mode: SelectMode::Window,
                ..
            })
        ));
        window.advance(at(Vec2::new(2.0, 40.0)));
        assert!(matches!(
            window.band(),
            Some(Band::Rectangle {
                mode: SelectMode::Crossing,
                ..
            })
        ));

        // The validating click is where the rectangle ends, and asks for the commit.
        let click = PointerFrame {
            pressed: true,
            just_pressed: true,
            ..at(Vec2::new(-20.0, 60.0))
        };
        assert_eq!(window.advance(click), Step::Commit);
        assert!(matches!(
            window.band(),
            Some(Band::Rectangle { current, .. }) if current == Vec2::new(-20.0, 60.0)
        ));
    }

    #[test]
    fn a_press_that_drags_becomes_a_lasso_until_the_release() {
        let mut window = SelectionWindow::default();
        window.advance(press_on_empty(Vec2::ZERO));
        // Still inside the click tolerance: the press has not become a drag yet.
        let small = PointerFrame {
            pressed: true,
            ..at(Vec2::new(2.0, 2.0))
        };
        assert_eq!(window.advance(small), Step::Idle);
        // Past it, the path starts at the press and the pointer is its second vertex.
        let far = PointerFrame {
            pressed: true,
            ..at(Vec2::new(40.0, 10.0))
        };
        assert_eq!(window.advance(far), Step::Changed);
        match window.band() {
            Some(Band::Lasso { points }) => {
                assert_eq!(points, [Vec2::ZERO, Vec2::new(40.0, 10.0)]);
            }
            other => panic!("expected a lasso, got {other:?}"),
        }
        // The release closes the lasso at the point it happened, then asks for the commit.
        let release = PointerFrame {
            just_released: true,
            ..at(Vec2::new(40.0, 90.0))
        };
        assert_eq!(window.advance(release), Step::Commit);
        match window.band() {
            Some(Band::Lasso { points }) => assert_eq!(points.len(), 3),
            other => panic!("expected a lasso, got {other:?}"),
        }

        // A whole drag that happened between two frames - one press and one release far apart -
        // is a lasso too, and the release commits it.
        let mut flicked = SelectionWindow::default();
        flicked.advance(press_on_empty(Vec2::ZERO));
        let released_far = PointerFrame {
            just_released: true,
            ..at(Vec2::new(80.0, 20.0))
        };
        assert_eq!(flicked.advance(released_far), Step::Commit);
        match flicked.band() {
            Some(Band::Lasso { points }) => assert_eq!(points, [Vec2::ZERO, Vec2::new(80.0, 20.0)]),
            other => panic!("expected a lasso, got {other:?}"),
        }
    }

    #[test]
    fn only_a_press_on_the_empty_view_starts_a_window() {
        let mut window = SelectionWindow::default();
        // A press on a node or a member belongs to the select tool, not to the box.
        let on_object = PointerFrame {
            started_on_empty: false,
            ..press_on_empty(Vec2::ZERO)
        };
        assert_eq!(window.advance(on_object), Step::Idle);
        assert!(!window.is_active());

        // A press over a panel is the panel's.
        let over_ui = PointerFrame {
            over_ui: true,
            ..press_on_empty(Vec2::ZERO)
        };
        assert_eq!(window.advance(over_ui), Step::Idle);
        assert!(!window.is_active());
    }

    #[test]
    fn a_tool_in_hand_drops_the_box() {
        let mut window = SelectionWindow::default();
        window.advance(press_on_empty(Vec2::ZERO));
        assert!(window.is_active());

        // Arming a tool (or starting a move) takes the viewport: the box goes away.
        let blocked = PointerFrame {
            blocked: true,
            ..Default::default()
        };
        assert_eq!(window.advance(blocked), Step::Changed);
        assert!(!window.is_active());
        assert!(!window.cancel(), "nothing is left to cancel");
    }

    #[test]
    fn a_beam_crosses_a_rectangle_it_passes_through() {
        let (min, max) = (Vec2::ZERO, Vec2::new(10.0, 10.0));
        assert!(point_in_rect(Vec2::new(5.0, 5.0), min, max));
        assert!(!point_in_rect(Vec2::new(15.0, 5.0), min, max));
        // A segment with both ends outside can still cross the box ...
        assert!(segment_meets_rect(
            Vec2::new(-10.0, 5.0),
            Vec2::new(20.0, 5.0),
            min,
            max
        ));
        assert!(segment_meets_rect(
            Vec2::new(-5.0, -5.0),
            Vec2::new(5.0, 5.0),
            min,
            max
        ));
        // ... and a segment that misses it does not.
        assert!(!segment_meets_rect(
            Vec2::new(-10.0, 20.0),
            Vec2::new(20.0, 20.0),
            min,
            max
        ));
    }

    #[test]
    fn the_lasso_geometry_reads_points_and_crossings() {
        let square = [
            Vec2::ZERO,
            Vec2::new(10.0, 0.0),
            Vec2::new(10.0, 10.0),
            Vec2::new(0.0, 10.0),
        ];
        assert!(point_in_polygon(Vec2::new(5.0, 5.0), &square));
        assert!(!point_in_polygon(Vec2::new(15.0, 5.0), &square));
        // A segment through the square is inside it, even with both ends out.
        assert!(segment_meets_polygon(
            Vec2::new(-5.0, 5.0),
            Vec2::new(15.0, 5.0),
            &square
        ));
        assert!(!segment_meets_polygon(
            Vec2::new(-5.0, 20.0),
            Vec2::new(15.0, 20.0),
            &square
        ));
        // Fewer than three points enclose nothing.
        assert!(!point_in_polygon(Vec2::ZERO, &square[..2]));
        assert!(!segment_meets_polygon(
            Vec2::new(-5.0, 5.0),
            Vec2::new(15.0, 5.0),
            &square[..2]
        ));
    }

    /// A selection of the given node ids.
    fn selection_of(ids: &[u64]) -> Selection {
        let mut selection = Selection::default();
        selection.replace(
            ids.iter().copied().map(NodeId::new).collect(),
            Default::default(),
        );
        selection
    }

    #[test]
    fn the_commit_line_is_the_canonical_select_line() {
        let mut window = SelectionWindow {
            preview_nodes: vec![NodeId::new(2), NodeId::new(1)],
            preview_beams: vec![BeamId::new(4), BeamId::new(3)],
            ..SelectionWindow::default()
        };
        // The ids are sorted and the nodes come first, exactly as `select` prints them.
        assert_eq!(
            window.commit_line(&Selection::default(), false).as_deref(),
            Some("select node 1 2 beam 3 4")
        );
        // `Shift` asks for the `add` form.
        assert_eq!(
            window.commit_line(&Selection::default(), true).as_deref(),
            Some("select node 1 2 beam 3 4 add")
        );

        // An empty box replaces with `select clear` ...
        let mut empty = SelectionWindow::default();
        assert_eq!(
            empty.commit_line(&selection_of(&[1]), false).as_deref(),
            Some("select clear")
        );
        // ... asks for nothing while there is nothing to clear ...
        assert_eq!(empty.commit_line(&Selection::default(), false), None);
        // ... and cannot `add` nothing.
        assert_eq!(empty.commit_line(&selection_of(&[1]), true), None);
    }

    #[test]
    fn the_preview_reads_the_projected_rectangle_and_its_direction() {
        let model = model_with_a_beam();
        let camera = OrbitCamera::default_pose();
        let size = Vec2::new(800.0, 600.0);
        let start = centre_of(&model, &camera, 1);
        let end = centre_of(&model, &camera, 2);
        let half = Vec2::splat(8.0);
        let middle = start + (end - start) * 0.5;

        // A box drawn rightwards is the enclosing selection: a member with both ends outside is
        // not wholly inside it.
        let mut window = SelectionWindow {
            gesture: Some(Gesture::Rectangle {
                anchor: middle - half,
                current: middle + half,
            }),
            ..SelectionWindow::default()
        };
        window.collect_preview(&model, &camera, size, ViewProjection::Perspective);
        assert!(window.preview_nodes().is_empty());
        assert!(window.preview_beams().is_empty());

        // The same box drawn leftwards is the crossing one: it takes the member it crosses.
        window.gesture = Some(Gesture::Rectangle {
            anchor: middle + half,
            current: middle - half,
        });
        window.collect_preview(&model, &camera, size, ViewProjection::Perspective);
        assert!(window.preview_nodes().is_empty());
        assert_eq!(window.preview_beams(), [BeamId::new(1)]);

        // A box around both ends encloses the member and both nodes.
        let min = start.min(end) - Vec2::splat(20.0);
        let max = start.max(end) + Vec2::splat(20.0);
        window.gesture = Some(Gesture::Rectangle {
            anchor: min,
            current: max,
        });
        window.collect_preview(&model, &camera, size, ViewProjection::Perspective);
        assert_eq!(window.preview_nodes(), [NodeId::new(1), NodeId::new(2)]);
        assert_eq!(window.preview_beams(), [BeamId::new(1)]);

        // The lasso reaching round the two nodes is a crossing selection too.
        window.gesture = Some(Gesture::Lasso);
        window.lasso = vec![min, Vec2::new(max.x, min.y), max, Vec2::new(min.x, max.y)];
        window.collect_preview(&model, &camera, size, ViewProjection::Perspective);
        assert_eq!(window.preview_nodes(), [NodeId::new(1), NodeId::new(2)]);
        assert_eq!(window.preview_beams(), [BeamId::new(1)]);
    }
}
