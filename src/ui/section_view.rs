//! The custom-section editor: a 2D Y–Z canvas in its own tab beside the 3D view.
//!
//! The plane is the beam's local frame: **Y right**, **Z up**, **X along the member** (not
//! drawn). The view can be panned, zoomed and turned **in its own plane** - never out of it -
//! with the very chords the 3D camera uses (`viewport::view_drag`), so the user's
//! `NavigationStyle` means the same thing in both views.
//!
//! It draws with egui, like the overlays: the background theme, a 10 mm / 100 mm grid in the
//! user's grid colours, the **Y axis in green** (the ground grid's fixed Y) and the **Z axis in
//! blue** (the gizmo's Z), the lines drawn so far and the line tool. The tool is the 3D one's
//! twin: a crosshair on the snapped point, the `Y`/`Z` fields in millimetres, `,`/`Tab` locks,
//! `Enter` places, a click places, and each validated edge is one `section line …` command.
//!
//! Nothing here creates nodes or members, and nothing reaches the model or a table: the draft
//! is transient (like a dialog draft) until it is saved by a later phase.

use std::f32::consts::{FRAC_PI_2, PI, TAU};

use bevy::ecs::system::SystemParam;
use std::collections::BTreeSet;

use bevy::input::mouse::{
    AccumulatedMouseMotion, AccumulatedMouseScroll, MouseScrollPixelsPerLine,
};
use bevy::math::DVec2;
use bevy::prelude::*;
use bevy::window::RequestRedraw;
use bevy_egui::input::EguiWantsInput;
use bevy_egui::{EguiContexts, egui};

use super::gizmo::{DrawnAxis, context_menu_style, gizmo_hit, gizmo_rect, paint_gizmo};
use super::tiles::PaneSlot;
use super::tool_cursor::{
    Axis, BLOCK_GAP, BLOCK_WIDTH, CROSSHAIR_GAP, ROW_GAP, Stroke, anchor, block_size, field_row,
    paint_crosshair, stroke_of, types,
};
use crate::app::settings::AngleUnit;
use crate::app::settings::{
    BackgroundMode, BackgroundTheme, BeamDisplay, CursorDisplay, GizmoSettings, GridSettings,
    GuiColors, MenuSettings, NavigationStyle, NodeDisplay, SectionDisplay, SelectionWindowDisplay,
    SnapSettings,
};
use crate::command::{
    CommandRequest, SectionTool, section_line_command, section_move_command, section_point_command,
};
use crate::i18n::Language;
use crate::model::units::{format_number, parse_angle};
use crate::model::{ContourClose, DraftError, MeshSummary, SectionDraft, SectionMesh};
use crate::viewport::{
    AxisDirection, ViewAxis, ViewDrag, normalized, point_in_polygon, point_in_rect,
    segment_meets_polygon, segment_meets_rect, view_drag,
};

/// Id of the root ui the canvas is painted in.
const ROOT_UI_ID: &str = "rfea_section_view_root";

/// Id of the canvas interaction, so egui tracks its drags and clicks.
const CANVAS_ID: &str = "rfea_section_view_canvas";

/// Id of the block of `Y`/`Z` fields beside the crosshair.
const FIELDS_ID: &str = "rfea_section_view_fields";

/// Id of the orientation gizmo drawn in the pane's corner.
const GIZMO_ID: &str = "rfea_section_view_gizmo";

/// Smallest gizmo the canvas still draws; below this it would be a smudge.
const GIZMO_MIN_SIZE: f32 = 32.0;

/// Seconds a `view axis` click takes to turn the plane onto its axis - the 3D camera's own
/// flight duration, so both views glide alike.
const ROLL_FLIGHT: f32 = 0.45;

/// Rows of the block while the tool reads the two coordinates, and while it reads one distance.
const FIELD_ROWS: f32 = 2.0;
const ONE_ROW: f32 = 1.0;

/// Radius of the ring drawn on a point a snapping lock captured, in points.
const CAPTURE_RING: f32 = 5.0;

/// Fill of the material `section finish` meshed: the user's line colour, faint enough for the
/// grid and the outline to read through it.
const MESH_ALPHA: f32 = 0.14;

/// The line the canvas' `Close contour` item queues.
const SECTION_CLOSE_COMMAND: &str = "section close";

/// The line the canvas' `Finish section` item queues.
const SECTION_FINISH_COMMAND: &str = "section finish";

/// Smallest grid cell drawn, in millimetres.
const MINOR_MM: f64 = 10.0;

/// Number of minor cells between two major lines.
const MAJOR_CELLS: f64 = 10.0;

/// Smallest on-screen size a grid level needs to be drawn, in points.
///
/// The same rule the 3D grid applies in screen space: a level whose cells are smaller than a
/// few pixels is not drawn, so a zoomed-out view stays readable.
const GRID_MIN_PIXELS: f32 = 6.0;

/// Largest number of grid lines one level may draw, so a wild zoom cannot stall a frame.
const MAX_GRID_LINES: usize = 400;

/// Opacity of the minor grid lines, matching the 3D grid's levels.
const MINOR_ALPHA: f32 = 0.35;

/// Opacity of the major grid lines.
const MAJOR_ALPHA: f32 = 0.6;

/// Opacity of the two axis lines.
const AXIS_ALPHA: f32 = 0.95;

/// Width of an axis line, in points.
const AXIS_WIDTH: f32 = 1.2;

/// The `Y` axis: the same fixed green the orientation gizmo paints its `Y` with, so the axis
/// line and the gizmo ball can never disagree.
const AXIS_Y_COLOR: egui::Color32 = super::gizmo::frame_color(1);

/// The `Z` axis: the orientation gizmo's fixed `Z` blue.
const AXIS_Z_COLOR: egui::Color32 = super::gizmo::frame_color(2);

/// Stroke width of the ring around an **open** point, in points.
///
/// Thin: the ring marks a point the outline still lacks, it is not an object of its own.
const RING_STROKE: f32 = 1.0;

/// Radius around the pointer a draft point or line is picked at, in points.
///
/// The 3D view's own pick radius: the same distance the pointer has to come to a marker there.
const PICK_RADIUS: f32 = 8.0;

/// Pointer travel below which a press and its release are a click, in points.
const CLICK_TOLERANCE: f32 = 4.0;

/// Smallest pointer travel the lasso keeps as a new vertex, in points.
const LASSO_STEP: f32 = 1.5;

/// Id of the block of fields a moved object drags, so it never collides with the crosshair's.
const MOVE_FIELDS_ID: &str = "rfea_section_view_move_fields";

/// The name of the free mode's distance field and of the ortho mode's one field.
const MOVE_DISTANCE: &str = "Dist";

/// The name of the free mode's angle field; degrees, from `+Y` towards `+Z`.
const MOVE_ANGLE: &str = "θ";

/// The two names of the captured mode's fields.
const MOVE_OFFSETS: [&str; 2] = ["ΔY", "ΔZ"];

/// How many millimetres one metre is.
const MM_PER_M: f64 = 1000.0;

/// Zoom a fresh view starts with, in points per millimetre.
const ZOOM_DEFAULT: f32 = 4.0;

/// Smallest zoom, in points per millimetre.
const ZOOM_MIN: f32 = 0.02;

/// Largest zoom, in points per millimetre.
const ZOOM_MAX: f32 = 400.0;

/// How fast the wheel zooms, per scroll line.
const ZOOM_SPEED: f32 = 0.2;

/// How fast the rotate chord turns the view, in radians per point of drag.
const ROTATE_SPEED: f32 = 0.01;

/// The canvas' camera: where it looks in the section plane, how close, and how it is turned.
///
/// The plane is measured in **millimetres** (the unit a section is described in); a point of
/// the model converts at this boundary and nowhere else.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct View2d {
    /// The section point at the centre of the pane, in millimetres.
    focus: DVec2,
    /// Points per millimetre.
    zoom: f32,
    /// Rotation of the plane on screen, in radians, positive anticlockwise.
    roll: f32,
}

impl Default for View2d {
    /// `Y` right, `Z` up, the origin centred.
    fn default() -> Self {
        Self {
            focus: DVec2::ZERO,
            zoom: ZOOM_DEFAULT,
            roll: 0.0,
        }
    }
}

impl View2d {
    /// Points per millimetre.
    pub(crate) fn zoom(&self) -> f32 {
        self.zoom
    }

    /// Rotation of the plane on screen, in radians, positive anticlockwise.
    pub(crate) fn roll(&self) -> f32 {
        self.roll
    }

    /// Puts the plane at a roll the gizmo's flight computed.
    pub(crate) fn set_roll(&mut self, roll: f32) {
        self.roll = roll;
    }

    /// The screen point of a section point (millimetres), in window points.
    pub(crate) fn screen(&self, point: DVec2, centre: egui::Pos2) -> egui::Pos2 {
        let offset = (point - self.focus) * self.zoom as f64;
        let (sin, cos) = self.roll.sin_cos();
        let x = offset.x * cos as f64 - offset.y * sin as f64;
        let y = offset.x * sin as f64 + offset.y * cos as f64;
        // `Z` grows up on screen, `y` points down.
        centre + egui::vec2(x as f32, -(y as f32))
    }

    /// The section point (millimetres) under a screen point.
    pub(crate) fn section(&self, screen: egui::Pos2, centre: egui::Pos2) -> DVec2 {
        let local = egui::vec2(screen.x - centre.x, -(screen.y - centre.y)) / self.zoom;
        let (sin, cos) = self.roll.sin_cos();
        self.focus
            + DVec2::new(
                local.x as f64 * cos as f64 + local.y as f64 * sin as f64,
                -local.x as f64 * sin as f64 + local.y as f64 * cos as f64,
            )
    }

    /// Turns the view by `delta` points of drag.
    pub(crate) fn rotate_by(&mut self, delta: egui::Vec2) {
        self.roll -= delta.x * ROTATE_SPEED;
    }

    /// Moves what the view looks at, so the plane follows a `delta` points drag.
    pub(crate) fn pan_by(&mut self, delta: egui::Vec2) {
        let (sin, cos) = self.roll.sin_cos();
        let local = egui::vec2(delta.x, -delta.y);
        let x = local.x as f64 * cos as f64 + local.y as f64 * sin as f64;
        let y = -local.x as f64 * sin as f64 + local.y as f64 * cos as f64;
        self.focus -= DVec2::new(x, y) / self.zoom as f64;
    }

    /// Zooms by `lines` scroll lines, exponentially.
    pub(crate) fn zoom_by(&mut self, lines: f32) {
        self.zoom = (self.zoom * (-lines * ZOOM_SPEED).exp()).clamp(ZOOM_MIN, ZOOM_MAX);
    }
}

/// What the snapping settings let the line tool do this frame: a copy of the flags and of the
/// capture radius in millimetres, so the aiming is a pure function of the pointer and the draft.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Modes {
    /// `snap node`: capture an end of a drawn edge.
    node: bool,
    /// `snap middle`: capture the middle of a drawn edge.
    middle: bool,
    /// `snap beam`: capture a point along a drawn edge - the 2D "line lock".
    line: bool,
    /// `snap ortho`: confine the far end to one axis through the first point.
    ortho: bool,
    /// `snap grid`: put the free coordinates on the 10 mm lattice.
    grid: bool,
    /// Capture radius of the three locks, in millimetres (the node radius in points, over the
    /// zoom).
    radius: f64,
}

/// The point of a drawn edge the line tool captured, in millimetres.
///
/// The 2D twin of `BeamSnap`: it holds the edge's two ends and the captured point, so the block
/// can read the distance from the edge's start - `From start` - and a typed distance can be
/// turned back into a point on the edge.
#[derive(Debug, Clone, Copy, PartialEq)]
struct LineSnap {
    /// Where the edge starts.
    start: DVec2,
    /// Where it ends.
    end: DVec2,
    /// The captured point, on the segment.
    point: DVec2,
}

impl LineSnap {
    /// The length of the edge.
    fn length(self) -> f64 {
        self.start.distance(self.end)
    }

    /// The distance from the edge's start to the captured point.
    fn distance(self) -> f64 {
        self.start.distance(self.point)
    }

    /// The point `distance` millimetres from the start, or `None` outside the edge - which is
    /// what keeps a typed value from inventing a point the edge does not hold.
    fn point_at(self, distance: f64) -> Option<DVec2> {
        let length = self.length();
        if length <= f64::EPSILON || !(0.0..=length).contains(&distance) {
            return None;
        }
        Some(self.start + (self.end - self.start) * (distance / length))
    }
}

/// The two fields of an entry that has not started: `Y` takes the keystrokes.
fn fresh() -> [Axis; 2] {
    [Axis::Entering(None), Axis::Live]
}

/// The unit vector of a world direction in the Y–Z plane: `+Y` is the plane's `+x` and `+Z` its
/// `+y`. `X`, along the member, is never picked here.
fn direction_unit(direction: AxisDirection) -> DVec2 {
    match direction {
        AxisDirection::PlusY | AxisDirection::PlusX => DVec2::X,
        AxisDirection::MinusY | AxisDirection::MinusX => DVec2::NEG_X,
        AxisDirection::PlusZ => DVec2::Y,
        AxisDirection::MinusZ => DVec2::NEG_Y,
    }
}

/// `value` millimetres on the 10 mm lattice the grid draws.
fn grid_value(value: f64) -> f64 {
    (value / MINOR_MM).round() * MINOR_MM
}

/// A typed field is a number of millimetres: the section interface never shows another unit.
fn parse_millimetres(text: &str) -> Option<f64> {
    text.trim().parse::<f64>().ok()
}

/// A typed angle is a number of **degrees** - the move block's `θ`, in the section's own words:
/// the canvas shows millimetres and degrees and nothing the project units would rename.
fn parse_degrees(text: &str) -> Option<f64> {
    parse_angle(AngleUnit::Degree, text)
}

/// The line in hand: its first point, the field entry and what the snapping locks captured.
///
/// The 2D twin of `ToolCursor`: the same left-to-right field locks (`Y`, then `Z`), the same
/// one-field entries while `snap ortho` pins the direction or `snap beam` captured an edge, and
/// every placement leaves as one `section line …` command.
#[derive(Debug, Clone, PartialEq)]
struct LineTool {
    /// The first point of the edge in hand, in section millimetres.
    first: Option<DVec2>,
    /// The two fields, `Y` then `Z`.
    fields: [Axis; 2],
    /// The axis the ortho lock is on, kept from the last pointer sample: a pointer standing on
    /// the first point proposes none, and the label must not blink out.
    direction: AxisDirection,
    /// The end of a drawn edge `snap node` captured this frame, in millimetres.
    node: Option<DVec2>,
    /// The middle of a drawn edge `snap middle` captured this frame, in millimetres.
    middle: Option<DVec2>,
    /// The point of a drawn edge `snap beam` captured this frame.
    line: Option<LineSnap>,
    /// Whether the ortho lock was on when the entry started, so a change of mode restarts it.
    ortho: bool,
}

impl Default for LineTool {
    /// Nothing taken, nothing typed, and the crosshair following the pointer.
    fn default() -> Self {
        Self {
            first: None,
            fields: fresh(),
            direction: AxisDirection::PlusY,
            node: None,
            middle: None,
            line: None,
            ortho: false,
        }
    }
}

impl LineTool {
    /// Records the modes of the frame, restarting the fields when what they mean changes.
    ///
    /// A change of the ortho lock turns the block from two coordinates into one distance, so an
    /// entry typed for the other meaning is thrown away - exactly what `ToolCursor::hand` does in
    /// 3D. An object capture taken or released does the same, and `capture` does it because it is
    /// the one that knows the capture of this frame (see [`Self::capture`]).
    fn hand(&mut self, modes: Modes) {
        if self.ortho != modes.ortho {
            self.ortho = modes.ortho;
            self.fields = fresh();
        }
    }

    /// The first point of the edge in hand, while the ortho lock confines its far end.
    ///
    /// An **object snap suspends the lock** rather than only its field: a captured end, middle or
    /// edge *is* the point, so the aim, the block and the placed point all read it - `snap ortho`
    /// says which line the pointer runs along when nothing is under it, it never hides an object the
    /// user pointed at.
    fn ortho_origin(&self) -> Option<DVec2> {
        (self.ortho && self.first.is_some() && !self.captured())
            .then_some(self.first)
            .flatten()
    }

    /// Whether an object snap holds the pointer this frame.
    fn captured(&self) -> bool {
        self.node.is_some() || self.middle.is_some() || self.line.is_some()
    }

    /// Whether nothing is locked, so a snapping capture may take the pointer.
    fn is_free(&self) -> bool {
        self.fields
            .iter()
            .all(|field| !matches!(field, Axis::Locked(_)))
    }

    /// The value a field holds, when the user locked it.
    fn locked(&self, axis: usize) -> Option<f64> {
        match self.fields[axis] {
            Axis::Locked(value) => Some(value),
            _ => None,
        }
    }

    /// The index of the field taking the keystrokes: the first one that is not locked.
    fn entering(&self) -> Option<usize> {
        self.fields
            .iter()
            .position(|axis| !matches!(axis, Axis::Locked(_)))
    }

    /// Captures the drawn edge the pointer is near, into the marks the aim and the block read.
    ///
    /// The order is the 3D one: an **end** wins over a middle and a middle over a whole edge - that
    /// is the precision the user sees on screen - and an **object snap wins over the ortho lock**,
    /// which only says which line the pointer runs along when nothing is under it. A **locked
    /// field** still owns its coordinate, so nothing is captured while one is typed in: what the
    /// user typed is what the point will use. The radius is the node snapping's own, in points,
    /// brought into millimetres with the zoom.
    fn capture(&mut self, draft: &SectionDraft, raw: DVec2, modes: Modes) {
        let was = self.captured();
        self.node = None;
        self.middle = None;
        self.line = None;
        if self.is_free() {
            let radius = modes.radius / MM_PER_M;
            let point = raw / MM_PER_M;
            if modes.node {
                self.node = draft
                    .nearest_endpoint(point, radius)
                    .map(|end| end * MM_PER_M);
            }
            if modes.middle && self.node.is_none() {
                self.middle = draft
                    .nearest_middle(point, radius)
                    .map(|middle| middle * MM_PER_M);
            }
            if modes.line && self.node.is_none() && self.middle.is_none() {
                self.line = draft.nearest_segment(point, radius).map(|(line, closest)| {
                    let (start, end) = draft.line_points(line);
                    LineSnap {
                        start: start * MM_PER_M,
                        end: end * MM_PER_M,
                        point: closest * MM_PER_M,
                    }
                });
            }
        }
        if self.captured() != was {
            // The block means something else while a capture holds (the two coordinates or the
            // ortho distance instead of the captured edge's `From start`), so an entry typed for
            // the other meaning is thrown away - `ToolCursor::hand`'s rule in 3D.
            self.fields = fresh();
        }
    }

    /// Where the crosshair stands: the pointer's point through the locks and the captures.
    ///
    /// A locked field pins its coordinate and leaves the other to the pointer; the ortho lock
    /// keeps the point on its axis, on the side the field names and never behind the first point;
    /// a captured middle or edge is the point itself; `snap grid` rounds only the coordinates the
    /// user has not locked, and never a captured point.
    fn aim(&self, raw: DVec2, modes: Modes) -> DVec2 {
        if let Some(origin) = self.ortho_origin() {
            let unit = direction_unit(self.direction);
            let distance = (raw - origin).dot(unit).max(0.0);
            let distance = if modes.grid {
                grid_value(distance)
            } else {
                distance
            };
            return origin + unit * distance;
        }
        if let Some(node) = self.node {
            return node;
        }
        if let Some(middle) = self.middle {
            return middle;
        }
        if let Some(line) = self.line {
            return line.point;
        }
        let mut point = raw;
        if let Some(value) = self.locked(0) {
            point.x = value;
        }
        if let Some(value) = self.locked(1) {
            point.y = value;
        }
        if modes.grid {
            if self.locked(0).is_none() {
                point.x = grid_value(point.x);
            }
            if self.locked(1).is_none() {
                point.y = grid_value(point.y);
            }
        }
        point
    }

    /// The one distance the ortho lock reads: the direction, and how far along it the crosshair
    /// stands from the first point, in millimetres.
    fn ortho_row(&self, live: DVec2) -> Option<(AxisDirection, f64)> {
        let origin = self.ortho_origin()?;
        Some((
            self.direction,
            (live - origin).dot(direction_unit(self.direction)),
        ))
    }

    /// The point the fields describe, in millimetres, or `None` when one is not a number.
    ///
    /// The one field of the ortho lock is a distance from the first point along the picked axis;
    /// the one field of a captured edge is a distance from the edge's start.
    fn point(&self, live: DVec2) -> Option<DVec2> {
        if let Some(origin) = self.ortho_origin() {
            let unit = direction_unit(self.direction);
            let distance =
                self.fields[0].parsed((live - origin).dot(unit).max(0.0), parse_millimetres)?;
            return Some(origin + unit * distance);
        }
        if let Some(line) = self.line {
            let distance = self.fields[0].parsed(line.distance(), parse_millimetres)?;
            return line.point_at(distance);
        }
        Some(DVec2::new(
            self.fields[0].parsed(live.x, parse_millimetres)?,
            self.fields[1].parsed(live.y, parse_millimetres)?,
        ))
    }

    /// Applies one keystroke; `true` when it asks for the point to be placed.
    ///
    /// `,` (and `Tab`) locks the field it was typed in and hands the keystrokes to the next one,
    /// and on the last field (`Z`) it **places** the point like `Enter`. The one-field entries do
    /// not lock: `,` means nothing to them, and `Enter` or a click places.
    fn apply(&mut self, stroke: Stroke, live: DVec2) -> bool {
        if stroke == Stroke::Place {
            return true;
        }
        if self.ortho_origin().is_some() || self.line.is_some() {
            if stroke == Stroke::Next {
                return false;
            }
            self.edit(stroke, 0);
            return false;
        }
        let Some(index) = self.entering() else {
            return stroke == Stroke::Next;
        };
        if stroke == Stroke::Next {
            let Some(value) = self.fields[index].parsed(coordinate(live, index), parse_millimetres)
            else {
                // What was typed is not a number: nothing is locked, so the field stays the one
                // taking the keystrokes and the user can fix it.
                return false;
            };
            self.fields[index] = Axis::Locked(value);
            return match self.fields.get_mut(index + 1) {
                Some(next) => {
                    *next = Axis::Entering(None);
                    false
                }
                None => true,
            };
        }
        self.edit(stroke, index);
        false
    }

    /// Types into, or erases, the field `index`.
    fn edit(&mut self, stroke: Stroke, index: usize) {
        match stroke {
            Stroke::Type(character) => {
                if let Axis::Entering(text) = &mut self.fields[index] {
                    let mut typed = text.take().unwrap_or_default();
                    if types(character, &typed) {
                        typed.push(character);
                    }
                    *text = (!typed.is_empty()).then_some(typed);
                }
            }
            Stroke::Erase => {
                if let Axis::Entering(Some(text)) = &mut self.fields[index] {
                    text.pop();
                    if text.is_empty() {
                        self.fields[index] = Axis::Entering(None);
                    }
                }
            }
            Stroke::Next | Stroke::Place => {}
        }
    }

    /// Puts the fields back to the start of an entry - `Y` taking the keystrokes again.
    fn restart_fields(&mut self) {
        self.fields = fresh();
    }

    /// Whether the tool holds something `Esc` has to drop.
    ///
    /// A capture alone is not something to drop: it follows the pointer and comes back the next
    /// frame, so `Esc` passes through to the armed tools unless an edge's first point, a typed
    /// field or a lock is really in hand.
    fn is_busy(&self) -> bool {
        self.first.is_some() || self.fields != fresh()
    }
}

/// One coordinate of `point`, by field index.
fn coordinate(point: DVec2, axis: usize) -> f64 {
    match axis {
        0 => point.x,
        _ => point.y,
    }
}

/// The custom-section editor's own selection: the draft's points and lines the user picked.
///
/// It is the 2D twin of [`crate::viewport::Selection`], and it names **indices into the draft**,
/// never the ids of the model: the draft is transient, so its points and lines are numbered by the
/// order they were created. The command line spells those numbers **1-based** (`section select
/// point 1 2 line 3`), which is what [`crate::command::section_select_command`] prints.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct SectionSelection {
    /// The picked points, in index order.
    points: BTreeSet<usize>,
    /// The picked lines, in index order.
    lines: BTreeSet<usize>,
}

impl SectionSelection {
    /// The picked points, in index order.
    pub(crate) fn points(&self) -> &BTreeSet<usize> {
        &self.points
    }

    /// The picked lines, in index order.
    pub(crate) fn lines(&self) -> &BTreeSet<usize> {
        &self.lines
    }

    /// Whether the user has picked nothing.
    pub(crate) fn is_empty(&self) -> bool {
        self.points.is_empty() && self.lines.is_empty()
    }

    /// Replaces the picked sets (`section select`).
    pub(crate) fn replace(&mut self, points: BTreeSet<usize>, lines: BTreeSet<usize>) {
        self.points = points;
        self.lines = lines;
    }

    /// The points a move of this selection translates.
    ///
    /// The picked points, plus **both ends of every picked line**: a picked line moves with its
    /// points, exactly as if the two ends had been picked - the 2D twin of
    /// [`crate::viewport::Selection::moved_nodes`].
    pub(crate) fn moved(&self, draft: &SectionDraft) -> Vec<usize> {
        let mut moved = self.points.clone();
        for id in &self.lines {
            if let Some(line) = draft.lines().get(*id) {
                moved.insert(line.start);
                moved.insert(line.end);
            }
        }
        moved.into_iter().collect()
    }
}

/// What the pointer is on in the canvas: a draft point, or the line under it when no point wins.
///
/// The 2D twin of [`crate::viewport::Selection`]'s pick: a point always wins over the line that
/// runs through it, because a point is the handle every line hangs from.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct SectionPick {
    /// The point under the pointer, if any.
    pub(crate) point: Option<usize>,
    /// The line under it, while no point is.
    pub(crate) line: Option<usize>,
}

impl SectionPick {
    /// Whether the pointer is on nothing of the draft.
    pub(crate) fn is_empty(self) -> bool {
        self.point.is_none() && self.line.is_none()
    }

    /// Whether the object the pick names is in `selection`.
    fn is_picked(self, selection: &SectionSelection) -> bool {
        match self.point {
            Some(id) => selection.points().contains(&id),
            None => self.line.is_some_and(|id| selection.lines().contains(&id)),
        }
    }

    /// The `section select …` line a bare click on the picked object queues; `toggle` is `Shift`.
    fn selection_line(self, toggle: bool) -> Option<String> {
        match (self.point, self.line) {
            (Some(id), _) if toggle => Some(format!("section select point {} toggle", id + 1)),
            (Some(id), _) => Some(format!("section select point {}", id + 1)),
            (None, Some(id)) if toggle => Some(format!("section select line {} toggle", id + 1)),
            (None, Some(id)) => Some(format!("section select line {}", id + 1)),
            (None, None) => None,
        }
    }
}

/// Which of the two selections a rectangle performs.
///
/// The direction the pointer takes from the point the click landed on decides it, exactly like the
/// 3D view: moving **left** is the **crossing** selection (green, anything touched), moving
/// **right** the **enclosing** one (blue, only what is wholly inside). The lasso is always a
/// crossing selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SectionSelectMode {
    /// Every object with any part inside the box.
    Crossing,
    /// Only the objects wholly inside the box.
    Window,
}

impl SectionSelectMode {
    /// The mode a rectangle between `anchor` and `current` selects with.
    fn of(anchor: egui::Pos2, current: egui::Pos2) -> Self {
        if current.x < anchor.x {
            Self::Crossing
        } else {
            Self::Window
        }
    }
}

/// The box or lasso the user is drawing - the 2D twin of `viewport::selection_window::Gesture`.
#[derive(Debug, Clone, PartialEq)]
enum SectionBand {
    /// The left button went down on the empty canvas; not yet a click or a drag.
    Pressed {
        /// Where the button went down.
        anchor: egui::Pos2,
    },
    /// A click released on the empty canvas: the rectangle follows the pointer until the next
    /// click commits it.
    Rectangle {
        /// Where the click landed.
        anchor: egui::Pos2,
        /// Where the pointer is now.
        current: egui::Pos2,
    },
    /// The button is held and the pointer travelled: the lasso follows it and the release
    /// commits it.
    Lasso {
        /// The pointer path, oldest first, at least two points.
        points: Vec<egui::Pos2>,
    },
}

/// Which geometry the pointer gives the grabbed object this frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SectionMoveMode {
    /// The free plane: the block asks for `Dist` and `θ` - the section plane is the only one the
    /// editor has, so a move never leaves it and there is no height to ask for.
    Free,
    /// A captured point or line middle: the block asks for `ΔY` and `ΔZ`.
    Snapped,
    /// The ortho lock: one axis through the pivot, one `Dist`.
    Axis,
}

impl SectionMoveMode {
    /// How many fields the block shows for this mode.
    fn field_count(self) -> usize {
        match self {
            Self::Axis => 1,
            _ => 2,
        }
    }
}

/// What the user grabbed for a move: a point, or a line grabbed by its middle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SectionPivot {
    /// The clicked point, grabbed at its position.
    Point(usize),
    /// The clicked line, grabbed at its middle; the moved set carries both its ends.
    Line(usize),
}

/// The live quantities of one aim, as the block's fields read them.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct MoveLive {
    /// The displacement the pointer or the capture gives, in millimetres.
    offset: DVec2,
    /// The distance of the free mode from the pivot, in millimetres.
    distance: f64,
    /// The angle of the free mode from `+Y` towards `+Z`, in degrees.
    angle: f64,
    /// The distance along the ortho axis, in millimetres - signed.
    along: f64,
}

impl MoveLive {
    /// The live quantities of `movement`'s aim.
    fn of(movement: &SectionMove) -> Self {
        let offset = movement.target - movement.origin;
        Self {
            offset,
            distance: offset.length(),
            angle: offset.y.atan2(offset.x).to_degrees(),
            along: offset.dot(direction_unit(movement.axis)),
        }
    }
}

/// The move in flight - the 2D twin of `viewport::move_tool::MoveGrab`.
///
/// Everything the block needs to phrase its fields and nothing about what has been decided: the
/// typed values live in the fields, and the displacement they describe is what the release (or
/// `Enter`) queues as one `section move by` line.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct SectionMove {
    /// What the user clicked.
    pivot: SectionPivot,
    /// Where the grabbed point was when the grab started, in millimetres.
    origin: DVec2,
    /// Where it would land this frame, in millimetres.
    target: DVec2,
    /// The axis the ortho lock is on, kept while the pointer stands on the grabbed point.
    axis: AxisDirection,
    /// The point an object capture gave, while that is what the target is.
    capture: Option<DVec2>,
    /// Which geometry the target came from, so the block knows which fields to show.
    mode: SectionMoveMode,
    /// Whether the press that started the grab is this very frame's - it must not also end it.
    fresh: bool,
    /// The block's fields: `Dist`/`θ`, `ΔY`/`ΔZ` or one `Dist`, by mode.
    fields: [Axis; 2],
    /// Which mode the fields were seeded for; a change throws the typed values away.
    seeded: Option<SectionMoveMode>,
}

impl SectionMove {
    /// The move that starts on `pivot` at `origin` (millimetres).
    fn grab(pivot: SectionPivot, origin: DVec2) -> Self {
        Self {
            pivot,
            origin,
            target: origin,
            axis: AxisDirection::default(),
            capture: None,
            mode: SectionMoveMode::Free,
            fresh: true,
            fields: fresh(),
            seeded: Some(SectionMoveMode::Free),
        }
    }

    /// Seeds the fields for the mode the aim found; a change throws the typed values away, like
    /// the 3D move block.
    fn seed(&mut self) {
        if self.seeded == Some(self.mode) {
            return;
        }
        self.seeded = Some(self.mode);
        self.fields = fresh();
    }

    /// The value field `index` shows while it is live, and how a typed one is read.
    fn reading(&self, index: usize, live: &MoveLive) -> (f64, fn(&str) -> Option<f64>) {
        match (self.mode, index) {
            (SectionMoveMode::Free, 0) => (live.distance, parse_millimetres),
            (SectionMoveMode::Free, _) => (live.angle, parse_degrees),
            (SectionMoveMode::Axis, _) => (live.along, parse_millimetres),
            (SectionMoveMode::Snapped, 0) => (live.offset.x, parse_millimetres),
            (SectionMoveMode::Snapped, _) => (live.offset.y, parse_millimetres),
        }
    }

    /// The translation the fields describe, in millimetres; `None` while one is not a number.
    ///
    /// A field that was never typed into reads the live value the aim published, so a release
    /// with nothing typed moves the grabbed object exactly where the pointer stands.
    fn delta(&self, live: &MoveLive) -> Option<DVec2> {
        let value = |index: usize| {
            let (base, parse) = self.reading(index, live);
            self.fields[index].parsed(base, parse)
        };
        match self.mode {
            SectionMoveMode::Free => {
                let distance = value(0)?;
                let angle = value(1)?.to_radians();
                Some(DVec2::new(distance * angle.cos(), distance * angle.sin()))
            }
            SectionMoveMode::Snapped => Some(DVec2::new(value(0)?, value(1)?)),
            SectionMoveMode::Axis => Some(direction_unit(self.axis) * value(0)?),
        }
    }

    /// Applies one keystroke; `true` when it asks for the move to be applied.
    ///
    /// `,` (and `Tab`) locks the field it was typed in and hands the keystrokes to the next one,
    /// and on the last field it applies the move like `Enter` - the 3D move block's own rule.
    fn apply(&mut self, stroke: Stroke, live: &MoveLive) -> bool {
        if stroke == Stroke::Place {
            return true;
        }
        let count = self.mode.field_count();
        let Some(index) = (0..count).find(|index| !matches!(self.fields[*index], Axis::Locked(_)))
        else {
            // Every field is locked: `,` applies exactly like `Enter`, a keystroke is dropped.
            return stroke == Stroke::Next;
        };
        if stroke == Stroke::Next {
            let (base, parse) = self.reading(index, live);
            let Some(value) = self.fields[index].parsed(base, parse) else {
                // What was typed is not a number: nothing is locked, the user can fix it.
                return false;
            };
            self.fields[index] = Axis::Locked(value);
            return match self.fields.get_mut(index + 1) {
                Some(next) if index + 1 < count => {
                    *next = Axis::Entering(None);
                    false
                }
                _ => true,
            };
        }
        match stroke {
            Stroke::Type(character) => {
                if let Axis::Entering(text) = &mut self.fields[index] {
                    let mut typed = text.take().unwrap_or_default();
                    if types(character, &typed) {
                        typed.push(character);
                    }
                    *text = (!typed.is_empty()).then_some(typed);
                }
            }
            Stroke::Erase => {
                if let Axis::Entering(Some(text)) = &mut self.fields[index] {
                    text.pop();
                    if text.is_empty() {
                        self.fields[index] = Axis::Entering(None);
                    }
                }
            }
            Stroke::Next | Stroke::Place => {}
        }
        false
    }
}

/// The custom-section editor: its pane, the draft, the view and the line tool.
///
/// One draft at a time: choosing `Custom` again replaces it (the dispatcher prints the name it
/// discarded). Nothing here is a model record - the draft is transient until it is saved.
#[derive(Resource, Debug)]
pub(crate) struct SectionView {
    /// Whether the editor tab is shown; mirrored into the tile tree each pass.
    pub(crate) visible: bool,
    /// The rectangle the tile workspace gave the editor pane.
    pub(crate) pane: PaneSlot,
    /// The draft being drawn, or `None` while no custom section is open.
    draft: Option<SectionDraft>,
    /// The canvas' camera.
    view: View2d,
    /// The creation tool in the user's hand; `None` is the **selection mode** - the editor's own
    /// select tool, which clicks, boxes and moves the draft's points and lines.
    tool_kind: Option<SectionTool>,
    /// The line in hand.
    tool: LineTool,
    /// The points and lines of the draft the user picked.
    selection: SectionSelection,
    /// The object under the pointer while the editor is in selection mode.
    hover: SectionPick,
    /// The selection gesture in flight - the box the click armed, or the lasso being drawn.
    band: Option<SectionBand>,
    /// The move in flight, `None` while no point or line is being dragged.
    grab: Option<SectionMove>,
    /// The snapped point under the pointer, in millimetres; kept while the pointer is away so
    /// the crosshair stays where the user left it.
    cursor: Option<DVec2>,
    /// The gizmo ball the pointer is on, so a change of it repaints the pane.
    gizmo_hovered: Option<ViewAxis>,
    /// The turn a click on the gizmo started: the plane glides onto the axis it names.
    flight: Option<RollFlight>,
    /// Whether the canvas' right-click menu is open. It owns the keyboard while it is, so `Esc`
    /// closes it instead of dropping the line in hand.
    menu_open: bool,
    /// The mesh the last `section finish` built, drawn over the draft; cleared by any edit, so
    /// what the canvas shows is always the last finished state.
    mesh: Option<SectionMesh>,
}

impl Default for SectionView {
    fn default() -> Self {
        Self {
            visible: false,
            pane: PaneSlot::Unmanaged,
            draft: None,
            view: View2d::default(),
            tool_kind: Some(SectionTool::Line),
            tool: LineTool::default(),
            selection: SectionSelection::default(),
            hover: SectionPick::default(),
            band: None,
            grab: None,
            cursor: None,
            gizmo_hovered: None,
            flight: None,
            menu_open: false,
            mesh: None,
        }
    }
}

impl SectionView {
    /// Whether a custom section is open - the `section line` verb needs one.
    pub(crate) fn has_draft(&self) -> bool {
        self.draft.is_some()
    }

    /// The name the editor tab carries, or `None` while no draft is open.
    pub(crate) fn title(&self) -> Option<&str> {
        self.draft.as_ref().map(SectionDraft::name)
    }

    /// Starts a fresh draft named `name`, answering the name of the draft it replaced.
    ///
    /// Only a draft that had edges is reported: replacing an empty one loses nothing.
    pub(crate) fn open(&mut self, name: String) -> Option<String> {
        let discarded = self
            .draft
            .as_ref()
            .filter(|draft| !draft.is_empty())
            .map(|draft| draft.name().to_owned());
        self.draft = Some(SectionDraft::new(name));
        self.view = View2d::default();
        // The line tool is the editor's own gesture, so a fresh draft opens with it in hand.
        self.tool_kind = Some(SectionTool::Line);
        self.tool = LineTool::default();
        self.selection = SectionSelection::default();
        self.hover = SectionPick::default();
        self.band = None;
        self.grab = None;
        self.cursor = None;
        self.gizmo_hovered = None;
        self.flight = None;
        self.menu_open = false;
        self.mesh = None;
        discarded
    }

    /// Appends one line to the draft, in the section plane (SI metres).
    ///
    /// Both ends resolve to points of the draft - a line always starts and ends at one - and the
    /// line changes the outline, so the mesh of the last `section finish` no longer describes it
    /// and is dropped.
    pub(crate) fn push_line(&mut self, start: DVec2, end: DVec2) {
        let Some(draft) = &mut self.draft else {
            return;
        };
        // Only a real line changes the outline: a zero-length one leaves the finished mesh
        // describing the same contour it did before.
        if draft.push_line(start, end).is_some() {
            self.mesh = None;
        }
    }

    /// Drops the line in hand (the edge's first point and the typed fields); answers whether
    /// there was anything to drop.
    pub(crate) fn cancel_line(&mut self) -> bool {
        let busy = self.tool.is_busy();
        self.tool = LineTool::default();
        busy
    }

    /// The creation tool in the user's hand, `None` while the editor is in selection mode.
    pub(crate) fn armed(&self) -> Option<SectionTool> {
        self.tool_kind
    }

    /// Puts `tool` in the hand, or puts the tool down when it is `None` (`section tool … off`).
    ///
    /// The point or line in hand belongs to the tool that had it, so a change of tool drops it -
    /// exactly what arming one 3D tool does to the other. The selection is untouched: putting the
    /// line tool down is how the user gets to it.
    pub(crate) fn set_tool(&mut self, tool: Option<SectionTool>) {
        if self.tool_kind != tool {
            self.cancel_line();
        }
        self.tool_kind = tool;
    }

    /// The points and lines of the draft the user picked.
    pub(crate) fn selection(&self) -> &SectionSelection {
        &self.selection
    }

    /// Replaces the picked points and lines (`section select`).
    pub(crate) fn set_selection(&mut self, points: BTreeSet<usize>, lines: BTreeSet<usize>) {
        self.selection.replace(points, lines);
    }

    /// How many points the draft holds.
    pub(crate) fn point_count(&self) -> usize {
        self.draft.as_ref().map_or(0, |draft| draft.points().len())
    }

    /// How many lines the draft holds.
    pub(crate) fn line_count(&self) -> usize {
        self.draft.as_ref().map_or(0, |draft| draft.lines().len())
    }

    /// The points a move of the selection translates, in index order.
    pub(crate) fn moved_points(&self) -> Vec<usize> {
        match &self.draft {
            Some(draft) => self.selection.moved(draft),
            None => Vec::new(),
        }
    }

    /// Places one **point** of the draft, in the section plane (SI metres).
    ///
    /// A point the draft already holds is reused, so the command is idempotent. The draft is an
    /// outline the user is building, so the mesh of the last `section finish` no longer describes
    /// it and is dropped - a loose point alone makes `section finish` refuse the contour.
    pub(crate) fn push_point(&mut self, at: DVec2) {
        let Some(draft) = &mut self.draft else {
            return;
        };
        let before = draft.points().len();
        draft.push_point(at);
        if draft.points().len() != before {
            self.mesh = None;
        }
    }

    /// Translates `points` of the draft by `by`, in the section plane (SI metres).
    pub(crate) fn move_points(&mut self, points: &[usize], by: DVec2) {
        let Some(draft) = &mut self.draft else {
            return;
        };
        if draft.move_points(points, by) {
            self.mesh = None;
        }
    }

    /// The object under the pointer, for the tests.
    #[cfg(test)]
    pub(crate) fn hover(&self) -> SectionPick {
        self.hover
    }

    /// Whether a point or line is being dragged - the editor's `Moving`.
    pub(crate) fn moving(&self) -> bool {
        self.grab.is_some()
    }

    /// Drops the move in flight; answers whether there was one.
    fn cancel_grab(&mut self) -> bool {
        self.grab.take().is_some()
    }

    /// Drops the selection gesture in flight - the move first, then the box; answers whether there
    /// was one. A gesture never touched the draft, so nothing is queued for it.
    pub(crate) fn cancel_gesture(&mut self) -> bool {
        let grabbed = self.cancel_grab();
        let banded = self.band.take().is_some();
        grabbed || banded
    }

    /// The move in flight, for the tests.
    #[cfg(test)]
    pub(crate) fn grab_ref(&self) -> Option<&SectionMove> {
        self.grab.as_ref()
    }

    /// What `section close` would add to the drawn contour, or why there is none.
    pub(crate) fn closing_line(&self) -> Option<ContourClose> {
        self.draft.as_ref().map(SectionDraft::closing_line)
    }

    /// Appends the edge that closes the contour and ends the chain the user was drawing, so the
    /// next click starts a new one instead of chording the closed outline.
    pub(crate) fn close_contour(&mut self, start: DVec2, end: DVec2) {
        self.push_line(start, end);
        self.tool.first = None;
        self.tool.restart_fields();
    }

    /// Reads the draft: its closed loops, the inside of the section and the mesh of its material.
    ///
    /// The mesh is kept for the canvas to draw, and the console's read-out is returned for the
    /// dispatcher to print. Nothing about the draft or the model changes: `finish` is a read, and
    /// its result is derived state like the properties.
    ///
    /// # Errors
    ///
    /// [`DraftError`] naming what stands between the drawn lines and a section.
    pub(crate) fn finish(&mut self) -> Result<MeshSummary, DraftError> {
        let Some(draft) = &self.draft else {
            return Err(DraftError::Nothing);
        };
        let finish = draft.finish()?;
        let summary = finish.summary();
        self.mesh = Some(finish.mesh);
        Ok(summary)
    }

    /// Whether the canvas' right-click menu is open; it owns the keyboard while it is.
    pub(crate) fn menu_open(&self) -> bool {
        self.menu_open
    }

    /// The draft, for the tests.
    #[cfg(test)]
    pub(crate) fn draft(&self) -> Option<&SectionDraft> {
        self.draft.as_ref()
    }
}

/// The roll that puts `axis` up on screen - what clicking its gizmo ball asks for.
///
/// `+Z` up is the canvas at rest, `-Z` up is half a turn away, and `±Y` up is a quarter turn
/// each way: the plane turns in its own plane, it never tilts.
fn roll_for(axis: ViewAxis) -> Option<f32> {
    Some(match axis {
        ViewAxis::PosZ => 0.0,
        ViewAxis::NegZ => PI,
        ViewAxis::PosY => FRAC_PI_2,
        ViewAxis::NegY => -FRAC_PI_2,
        // `X` is along the member: the section plane has no such axis.
        ViewAxis::PosX | ViewAxis::NegX => return None,
    })
}

/// Signed distance from `from` to `to` along the shorter arc, in radians.
fn shortest_arc(from: f32, to: f32) -> f32 {
    (to - from + PI).rem_euclid(TAU) - PI
}

/// A turn the gizmo started: the plane glides so `axis` ends up pointing up.
///
/// The 3D gizmo does not jump the camera onto an axis either - it starts a flight and lets it
/// run - and a click on either gizmo therefore turns the view instead of replacing it.
#[derive(Debug, Clone, Copy, PartialEq)]
struct RollFlight {
    /// The roll it started from, in radians.
    from: f32,
    /// The roll it ends on, on the short way round.
    to: f32,
    /// Seconds elapsed since it started.
    elapsed: f32,
}

impl RollFlight {
    /// The flight a click on `axis` starts, or `None` for an axis the plane does not have.
    fn to_axis(from: f32, axis: ViewAxis) -> Option<Self> {
        let target = roll_for(axis)?;
        Some(Self {
            from,
            to: from + shortest_arc(from, target),
            elapsed: 0.0,
        })
    }

    /// Advances by `delta` seconds; answers the roll and whether the flight just finished.
    ///
    /// The ease is the 3D camera's own - `smoothstep` over [`ROLL_FLIGHT`] seconds - so a click
    /// on either gizmo glides rather than jumps.
    fn advance(&mut self, delta: f32) -> (f32, bool) {
        self.elapsed += delta;
        let t = (self.elapsed / ROLL_FLIGHT).clamp(0.0, 1.0);
        let eased = t * t * (3.0 - 2.0 * t);
        (self.from + (self.to - self.from) * eased, t >= 1.0)
    }
}

/// The draft point or line under a screen point, at the 3D view's own pick radius.
///
/// A point always wins over the line that runs through it: a point is the handle every line hangs
/// from, exactly as a node wins over a beam in 3D.
fn pick_draft(
    draft: &SectionDraft,
    view: &View2d,
    centre: egui::Pos2,
    pointer: egui::Pos2,
) -> SectionPick {
    let mut pick = SectionPick::default();
    let mut best = PICK_RADIUS;
    for (id, point) in draft.points().iter().enumerate() {
        let distance = view.screen(*point * MM_PER_M, centre).distance(pointer);
        if distance <= best {
            best = distance;
            pick = SectionPick {
                point: Some(id),
                line: None,
            };
        }
    }
    if pick.point.is_some() {
        return pick;
    }
    let mut best = PICK_RADIUS;
    for (id, line) in draft.lines().iter().enumerate() {
        let (start, end) = draft.line_points(*line);
        let distance = distance_to_segment(
            pointer,
            view.screen(start * MM_PER_M, centre),
            view.screen(end * MM_PER_M, centre),
        );
        if distance <= best {
            best = distance;
            pick.line = Some(id);
        }
    }
    pick
}

/// How far `point` is from the segment from `a` to `b`, in points.
fn distance_to_segment(point: egui::Pos2, a: egui::Pos2, b: egui::Pos2) -> f32 {
    let along = b - a;
    let length_squared = along.length_sq();
    if length_squared <= f32::EPSILON {
        return point.distance(a);
    }
    let t = ((point - a).dot(along) / length_squared).clamp(0.0, 1.0);
    point.distance(a + along * t)
}

/// The nearest draft point within `within` metres that is not in `moved`.
fn nearest_point_excluding(
    draft: &SectionDraft,
    point: DVec2,
    within: f64,
    moved: &[usize],
) -> Option<usize> {
    draft
        .points()
        .iter()
        .enumerate()
        .filter(|(id, _)| !moved.contains(id))
        .map(|(id, at)| (id, at.distance(point)))
        .filter(|(_, distance)| *distance <= within)
        .min_by(|(_, left), (_, right)| left.total_cmp(right))
        .map(|(id, _)| id)
}

/// The lines that hang from a moved point, so a move never captures geometry it carries.
fn attached_lines(draft: &SectionDraft, moved: &[usize]) -> Vec<usize> {
    draft
        .lines()
        .iter()
        .enumerate()
        .filter(|(_, line)| moved.contains(&line.start) || moved.contains(&line.end))
        .map(|(id, _)| id)
        .collect()
}

/// The points and lines a box or a lasso covers.
///
/// The predicates are the 3D selection window's own (`point_in_rect`, `segment_meets_rect`,
/// `point_in_polygon`, `segment_meets_polygon`), applied to the draft projected on the canvas - so
/// "leftwards is a crossing selection" means the same thing in both views.
fn covered(
    draft: &SectionDraft,
    view: &View2d,
    centre: egui::Pos2,
    band: &SectionBand,
) -> (Vec<usize>, Vec<usize>) {
    let mut points = Vec::new();
    let mut lines = Vec::new();
    let to_vec = |point: egui::Pos2| Vec2::new(point.x, point.y);
    let (mode, rect, path) = match band {
        SectionBand::Pressed { .. } => return (points, lines),
        SectionBand::Rectangle { anchor, current } => {
            let (min, max) = normalized(to_vec(*anchor), to_vec(*current));
            (
                SectionSelectMode::of(*anchor, *current),
                Some((min, max)),
                &[][..],
            )
        }
        SectionBand::Lasso { points: path } => (SectionSelectMode::Crossing, None, path.as_slice()),
    };
    let path: Vec<Vec2> = path.iter().map(|point| to_vec(*point)).collect();
    for (id, at) in draft.points().iter().enumerate() {
        let projected = to_vec(view.screen(*at * MM_PER_M, centre));
        let inside = match rect {
            Some((min, max)) => point_in_rect(projected, min, max),
            None => point_in_polygon(projected, &path),
        };
        if inside {
            points.push(id);
        }
    }
    for (id, line) in draft.lines().iter().enumerate() {
        let (start, end) = draft.line_points(*line);
        let a = to_vec(view.screen(start * MM_PER_M, centre));
        let b = to_vec(view.screen(end * MM_PER_M, centre));
        let inside = match (rect, mode) {
            (Some((min, max)), SectionSelectMode::Crossing) => segment_meets_rect(a, b, min, max),
            (Some((min, max)), SectionSelectMode::Window) => {
                point_in_rect(a, min, max) && point_in_rect(b, min, max)
            }
            (None, _) => segment_meets_polygon(a, b, &path),
        };
        if inside {
            lines.push(id);
        }
    }
    (points, lines)
}

/// The `section select …` line a box or a lasso commits, or `None` when it asks for nothing.
///
/// An empty box replaces the pick with nothing (`section select clear`) - and asks for nothing
/// while there is nothing to clear, nor when `Shift` would have to add nothing.
fn band_command(
    draft: &SectionDraft,
    view: &View2d,
    centre: egui::Pos2,
    band: &SectionBand,
    picked: &SectionSelection,
    add: bool,
) -> Option<String> {
    let (points, lines) = covered(draft, view, centre, band);
    let points: BTreeSet<usize> = points.into_iter().collect();
    let lines: BTreeSet<usize> = lines.into_iter().collect();
    if points.is_empty() && lines.is_empty() {
        return (!add && !picked.is_empty()).then_some("section select clear".to_owned());
    }
    let mut line = String::from("section select");
    if !points.is_empty() {
        line.push_str(" point");
        for id in &points {
            line.push_str(&format!(" {}", id + 1));
        }
    }
    if !lines.is_empty() {
        line.push_str(" line");
        for id in &lines {
            line.push_str(&format!(" {}", id + 1));
        }
    }
    if add {
        line.push_str(" add");
    }
    Some(line)
}

/// The axis of the section plane the pointer is running along, `offset` points away from the
/// first point.
///
/// The 2D twin of `pick_axis`: the two axes are drawn the way the canvas draws them - turned by
/// the view's roll - so "toward the top of the first point" is `+Z` while the plane is upright
/// and `+Y` once it is turned a quarter turn. An offset inside the dead zone picks nothing, and
/// the caller keeps the axis it had.
fn pick_section_axis(offset: Vec2, view: &View2d) -> Option<AxisDirection> {
    let (sin, cos) = view.roll.sin_cos();
    // The picker reads directions in the length of a drawn axis, so a unit vector would be
    // skipped as "drawn as a dot"; the length is irrelevant to the comparison it makes.
    let reach = 40.0;
    AxisDirection::towards(
        offset,
        [
            (AxisDirection::PlusY, Vec2::new(cos, -sin) * reach),
            (AxisDirection::PlusZ, Vec2::new(-sin, -cos) * reach),
        ],
    )
}

/// Where the grabbed object would land, and which geometry that came from.
///
/// The precedence is the editing tools' one: the **object snapping** first - a node wins over a
/// line's middle, because a node is a handle that is really there - then the **ortho lock**, which is
/// only the axis the pointer runs along when nothing is under it, then the free plane, which here
/// **is** the section plane: nothing is held at a height and there is no `X` to move along. The axis
/// is picked every frame while `snap ortho` is on, so a capture that ends leaves the move on the axis
/// the pointer is on.
/// `moved` is the set that travels with the gesture: neither its points nor the lines that hang from
/// them may be captured, because both leave from under the pointer.
#[allow(clippy::too_many_arguments)]
fn aim_move(
    movement: &mut SectionMove,
    screen: egui::Pos2,
    pointer: DVec2,
    view: &View2d,
    centre: egui::Pos2,
    draft: &SectionDraft,
    modes: Modes,
    moved: &[usize],
) {
    // The ortho axis follows the pointer all through the move, captured or not: it is what the
    // gesture falls back on the moment the pointer leaves the object it was on.
    if modes.ortho {
        let origin = view.screen(movement.origin, centre);
        let offset = Vec2::new(screen.x - origin.x, screen.y - origin.y);
        movement.axis = pick_section_axis(offset, view).unwrap_or(movement.axis);
    }
    if modes.node
        && let Some(id) =
            nearest_point_excluding(draft, pointer / MM_PER_M, modes.radius / MM_PER_M, moved)
    {
        movement.target = draft.points()[id] * MM_PER_M;
        movement.capture = Some(movement.target);
        movement.mode = SectionMoveMode::Snapped;
        return;
    }
    if modes.middle {
        let attached = attached_lines(draft, moved);
        let reach = modes.radius / MM_PER_M;
        let point = pointer / MM_PER_M;
        let middle = draft
            .lines()
            .iter()
            .enumerate()
            .filter(|(id, _)| !attached.contains(id))
            .map(|(_, line)| {
                let (start, end) = draft.line_points(*line);
                (start + end) * 0.5
            })
            .map(|middle| (middle, middle.distance(point)))
            .filter(|(_, distance)| *distance <= reach)
            .min_by(|(_, left), (_, right)| left.total_cmp(right))
            .map(|(middle, _)| middle);
        if let Some(middle) = middle {
            movement.target = middle * MM_PER_M;
            movement.capture = Some(movement.target);
            movement.mode = SectionMoveMode::Snapped;
            return;
        }
    }
    if modes.ortho {
        let unit = direction_unit(movement.axis);
        let along = (pointer - movement.origin).dot(unit);
        movement.target = movement.origin + unit * along;
        movement.capture = None;
        movement.mode = SectionMoveMode::Axis;
        return;
    }
    // The free plane is the section plane itself; `snap grid` rounds the point the pointer gives
    // onto the canvas' own 10 mm lattice, exactly as it rounds the crosshair.
    movement.target = if modes.grid {
        DVec2::new(grid_value(pointer.x), grid_value(pointer.y))
    } else {
        pointer
    };
    movement.capture = None;
    movement.mode = SectionMoveMode::Free;
}

/// What the section canvas reads and draws with.
///
/// Grouped into one [`SystemParam`] so the system keeps a handful of parameters - the canvas
/// reads more resources than a plain function system allows.
#[derive(SystemParam)]
pub(crate) struct SectionScene<'w> {
    /// The colour scheme and the viewport background theme.
    colors: Res<'w, GuiColors>,
    /// The colours of the 10 mm / 100 mm grid.
    grid: Res<'w, GridSettings>,
    /// The snapping modes of the editing tools: `node`, `middle`, `beam` (the line lock),
    /// `ortho` and `grid`.
    snap: Res<'w, SnapSettings>,
    /// Where the orientation gizmo is placed and how big it is.
    gizmo: Res<'w, GizmoSettings>,
    /// The crosshair and plate settings of the fields.
    cursor: Res<'w, CursorDisplay>,
    /// The chords a drag means.
    navigation: Res<'w, NavigationStyle>,
    /// How the editor draws the draft: the point marker, the line and the ring of an open point.
    display: Res<'w, SectionDisplay>,
    /// How the node markers, their hover and selection rings and the ghost marker are drawn. The
    /// section editor reuses the 3D look for its points, so a picked point reads the same in both.
    nodes: Res<'w, NodeDisplay>,
    /// How the beams and their highlight lines are drawn - the same reuse for the draft's lines.
    beams: Res<'w, BeamDisplay>,
    /// The two colours and the fill of the selection window (the rectangle and the lasso).
    selection_window: Res<'w, SelectionWindowDisplay>,
    /// The `From start` label of a captured edge.
    language: Res<'w, Language>,
    /// The buttons a drag is made with.
    buttons: Res<'w, ButtonInput<MouseButton>>,
    /// The keys the fields read.
    keys: Res<'w, ButtonInput<KeyCode>>,
    /// The pointer motion the chords turn the plane with.
    motion: Res<'w, AccumulatedMouseMotion>,
    /// The wheel the view zooms with.
    scroll: Res<'w, AccumulatedMouseScroll>,
    /// How many pixels a scroll line is on this platform.
    pixels_per_line: Res<'w, MouseScrollPixelsPerLine>,
    /// The clock a gizmo click's glide runs on.
    time: Res<'w, Time>,
    /// The menu colour, transparency and font size of the context menu.
    menu: Res<'w, MenuSettings>,
    /// Whether a dialog, a popup or a text field owns the keyboard and the pointer.
    egui_wants: Res<'w, EguiWantsInput>,
}

/// Draws the custom-section editor: the canvas, its orientation gizmo and its line tool.
#[allow(clippy::too_many_arguments)]
pub(crate) fn section_view(
    mut contexts: EguiContexts,
    mut section: ResMut<SectionView>,
    scene: SectionScene,
    mut press: Local<Option<egui::Pos2>>,
    mut requests: MessageWriter<CommandRequest>,
    mut redraw: MessageWriter<RequestRedraw>,
) {
    let PaneSlot::At(rect) = section.pane else {
        return;
    };
    if rect.width() <= 1.0 || rect.height() <= 1.0 || section.draft.is_none() {
        return;
    }
    let Ok(ctx) = contexts.ctx_mut() else {
        return;
    };
    let ctx = ctx.clone();
    let centre = rect.center();

    // The orientation gizmo sits where `gizmo corner` and `gizmo size` put it - the same place,
    // and the same size, as the 3D view's.
    let gizmo_size = scene.gizmo.size().min(rect.width()).min(rect.height());
    let gizmo_area =
        (gizmo_size >= GIZMO_MIN_SIZE).then(|| gizmo_rect(rect, scene.gizmo.corner, gizmo_size));

    let ui = egui::Ui::new(
        ctx.clone(),
        ROOT_UI_ID.into(),
        egui::UiBuilder::new()
            .layer_id(egui::LayerId::background())
            .max_rect(rect),
    );
    let response = ui.interact(
        rect,
        egui::Id::new(CANVAS_ID),
        egui::Sense::click_and_drag(),
    );

    let pointer = ctx.input(|input| input.pointer.hover_pos());
    let over = pointer.is_some_and(|pos| rect.contains(pos));
    let on_gizmo = pointer.is_some_and(|pos| gizmo_area.is_some_and(|area| area.contains(pos)));
    let owns_keyboard = scene.egui_wants.wants_any_keyboard_input();

    let SectionView {
        draft,
        view,
        tool_kind,
        tool,
        selection: picked,
        hover,
        band,
        grab,
        cursor,
        gizmo_hovered,
        flight,
        menu_open,
        mesh,
        ..
    } = &mut *section;
    let Some(draft) = draft.as_ref() else {
        return;
    };
    // What the pointer does this frame: a creation tool places points or lines, and no tool is
    // the editor's **selection mode**.
    let armed = *tool_kind;
    let line_mode = armed == Some(SectionTool::Line);
    let node_mode = armed == Some(SectionTool::Node);
    // The menu opened last frame owns the pointer this frame: the click that dismisses it must
    // not also place a point, pan the view or start a drag.
    let menu_was_open = *menu_open;

    // A gizmo click started a turn: the plane glides onto the axis until the flight ends, the
    // way the 3D camera glides onto the axis a click on its gizmo names.
    if let Some(running) = flight.as_mut() {
        let (roll, finished) = running.advance(scene.time.delta_secs());
        view.set_roll(roll);
        if finished {
            *flight = None;
        }
        redraw.write(RequestRedraw);
    }

    // The same chords as the 3D view: the orbit chord turns the plane, the pan chord pans it and
    // the wheel zooms - a drag can never tilt the view out of its plane. The gizmo owns its own
    // square, where a drag turns the plane and a click snaps it.
    if over && !on_gizmo && !menu_was_open {
        let delta = egui::vec2(scene.motion.delta.x, scene.motion.delta.y);
        if delta != egui::Vec2::ZERO {
            match view_drag(*scene.navigation, &scene.buttons, &scene.keys) {
                Some(ViewDrag::Rotate) => {
                    view.rotate_by(delta);
                    // The user took over: a running flight must not fight them.
                    *flight = None;
                }
                Some(ViewDrag::Pan) => view.pan_by(delta),
                None => {}
            }
        }
        let zoom = scene.scroll.to_lines(&scene.pixels_per_line).delta.y;
        if zoom != 0.0 {
            view.zoom_by(zoom);
        }
    }

    // The point the crosshair stands on: the pointer's, through the snapping locks and the field
    // locks. The pointer is read in the pane and never on the gizmo, which owns its own square.
    // The middle, beam and ortho locks belong to the line tool - a point placed inside a line has
    // no meaning in a draft of points and lines - so the node tool reads only `snap node` and
    // `snap grid`.
    let modes = Modes {
        node: scene.snap.node,
        middle: line_mode && scene.snap.middle,
        line: line_mode && scene.snap.beam,
        ortho: line_mode && scene.snap.ortho,
        grid: scene.snap.grid,
        radius: (scene.snap.node_radius() as f64) / f64::from(view.zoom()),
    };
    if armed.is_some() {
        tool.hand(modes);
        if let Some(position) = pointer.filter(|_| over && !on_gizmo && !menu_was_open) {
            // The ortho axis is the pointer's answer, read on the screen before the keys - so this
            // frame's label and this frame's `Enter` agree, exactly like the 3D crosshair.
            if let Some(first) = tool.first.filter(|_| modes.ortho) {
                let origin = view.screen(first, centre);
                let offset = Vec2::new(position.x - origin.x, position.y - origin.y);
                if let Some(direction) = pick_section_axis(offset, view) {
                    tool.direction = direction;
                }
            }
            let raw = view.section(position, centre);
            tool.capture(draft, raw, modes);
            *cursor = Some(tool.aim(raw, modes));
        }
    }

    // The typed fields and the mouse place the point: one `section line …` line per edge or one
    // `section point …` line per point, the very lines a user can type. The keys are the block's
    // while the pointer is on the canvas or an entry is open, and are left alone while a dialog
    // owns the keyboard.
    let mut placed = None;
    let mut placed_point = None;
    if armed.is_some()
        && let Some(live) = *cursor
        && !owns_keyboard
        && ((over && !on_gizmo && !menu_was_open) || tool.is_busy())
    {
        let mut validate = false;
        for key in scene.keys.get_just_pressed() {
            if let Some(stroke) = stroke_of(*key) {
                validate |= tool.apply(stroke, live);
            }
        }
        if response.clicked() && !on_gizmo && !menu_was_open {
            validate = true;
        }
        if validate {
            // What each tool places is its own gesture: the node tool places one point and keeps
            // its fields (a locked coordinate stays locked), the line tool chains an edge.
            if node_mode {
                placed_point = tool.point(live);
            } else {
                placed = tool.point(live);
            }
        }
    }

    if let Some(point) = placed_point {
        requests.write(CommandRequest::new(section_point_command(point)));
        tool.restart_fields();
        redraw.write(RequestRedraw);
    }
    if let Some(point) = placed {
        match tool.first {
            Some(first) if first.distance(point) > 1e-9 => {
                requests.write(CommandRequest::new(section_line_command(first, point)));
                // The edge is chained: the next one starts where this one ended, like the beam
                // tool chains members. `Esc` ends the chain.
                tool.first = Some(point);
            }
            // A point on the one the edge starts at makes no edge: the entry stays open.
            Some(_) => {}
            None => tool.first = Some(point),
        }
        tool.restart_fields();
        redraw.write(RequestRedraw);
    }

    // ---- the selection mode ------------------------------------------------------------
    //
    // With no creation tool in hand the canvas is the editor's select tool: a click names a point
    // or a line, a press on the empty canvas draws the rectangle or the lasso, and a press on a
    // picked object drags it. Every gesture ends as the `section select …` / `section move by …`
    // line the user could have typed, so the pointer and the console mean the same thing.
    if armed.is_some() {
        // A tool owns the canvas: the highlight and the select gestures go.
        let had_band = band.take().is_some();
        let had_grab = grab.take().is_some();
        let had_hover = !hover.is_empty();
        *hover = SectionPick::default();
        *press = None;
        if had_band || had_grab || had_hover {
            redraw.write(RequestRedraw);
        }
    } else {
        let shift =
            scene.keys.pressed(KeyCode::ShiftLeft) || scene.keys.pressed(KeyCode::ShiftRight);
        // `Ctrl` and `Alt` are the navigation styles' chords (`Alt` + left drag orbits in Maya),
        // so a press that starts a camera gesture never starts a selection one.
        let navigation = scene.keys.pressed(KeyCode::ControlLeft)
            || scene.keys.pressed(KeyCode::ControlRight)
            || scene.keys.pressed(KeyCode::AltLeft)
            || scene.keys.pressed(KeyCode::AltRight);
        let (pressed, released, down) = ctx.input(|input| {
            (
                input.pointer.button_pressed(egui::PointerButton::Primary),
                input.pointer.button_released(egui::PointerButton::Primary),
                input.pointer.primary_down(),
            )
        });
        let here = pointer.filter(|_| over && !on_gizmo && !menu_was_open);

        if let Some(running) = grab.as_mut() {
            // The grabbed object may be gone (a command replaced the draft, an undo): the gesture
            // ends rather than aiming at something the draft no longer holds.
            let exists = match running.pivot {
                SectionPivot::Point(id) => id < draft.points().len(),
                SectionPivot::Line(id) => id < draft.lines().len(),
            };
            if !exists {
                *grab = None;
                redraw.write(RequestRedraw);
            } else {
                let moved = picked.moved(draft);
                if let Some(at) = here {
                    let raw = view.section(at, centre);
                    aim_move(running, at, raw, view, centre, draft, modes, &moved);
                }
                running.seed();
                let live = MoveLive::of(running);
                let mut apply = false;
                if !owns_keyboard {
                    for key in scene.keys.get_just_pressed() {
                        if let Some(stroke) = stroke_of(*key) {
                            apply |= running.apply(stroke, &live);
                        }
                    }
                }
                // The press that started the grab is this very frame's: it must not end it too.
                if released && !running.fresh {
                    apply = true;
                }
                running.fresh = false;
                if apply {
                    if let Some(delta) = running.delta(&live) {
                        let by = delta / MM_PER_M;
                        if by != DVec2::ZERO {
                            requests.write(CommandRequest::new(section_move_command(by)));
                        }
                    }
                    *grab = None;
                }
                redraw.write(RequestRedraw);
            }
        } else {
            if let Some(running) = band.as_mut() {
                match running {
                    SectionBand::Pressed { anchor } => {
                        let anchor = *anchor;
                        if let Some(at) = here {
                            if anchor.distance(at) > CLICK_TOLERANCE {
                                if down {
                                    // The press travelled: it is the lasso, until the release.
                                    *running = SectionBand::Lasso {
                                        points: vec![anchor, at],
                                    };
                                    redraw.write(RequestRedraw);
                                } else if released {
                                    // A press and its release between two frames is a whole
                                    // lasso: the gesture is validated on the spot.
                                    *running = SectionBand::Lasso {
                                        points: vec![anchor, at],
                                    };
                                    if let Some(line) =
                                        band_command(draft, view, centre, running, picked, shift)
                                    {
                                        requests.write(CommandRequest::new(line));
                                    }
                                    *band = None;
                                    redraw.write(RequestRedraw);
                                }
                            } else if released {
                                // A click on the empty canvas arms the rectangle: the next click
                                // commits it, exactly like the 3D selection window.
                                *running = SectionBand::Rectangle {
                                    anchor,
                                    current: at,
                                };
                                redraw.write(RequestRedraw);
                            }
                        }
                    }
                    SectionBand::Rectangle { current, .. } => {
                        if let Some(at) = here
                            && *current != at
                        {
                            *current = at;
                            redraw.write(RequestRedraw);
                        }
                        // The validating click ends the box where the pointer stands.
                        if pressed {
                            if let Some(line) =
                                band_command(draft, view, centre, running, picked, shift)
                            {
                                requests.write(CommandRequest::new(line));
                            }
                            *band = None;
                            redraw.write(RequestRedraw);
                        }
                    }
                    SectionBand::Lasso { points } => {
                        if let Some(at) = here
                            && points
                                .last()
                                .is_none_or(|last| last.distance(at) > LASSO_STEP)
                        {
                            points.push(at);
                            redraw.write(RequestRedraw);
                        }
                        if released {
                            if let Some(line) =
                                band_command(draft, view, centre, running, picked, shift)
                            {
                                requests.write(CommandRequest::new(line));
                            }
                            *band = None;
                            redraw.write(RequestRedraw);
                        }
                    }
                }
            } else {
                // The highlight follows the pointer; a box or a move owns it while one runs.
                let pick = here.map_or(SectionPick::default(), |at| {
                    pick_draft(draft, view, centre, at)
                });
                if *hover != pick {
                    *hover = pick;
                    redraw.write(RequestRedraw);
                }
                if pressed
                    && !navigation
                    && let Some(at) = here
                {
                    let pick = pick_draft(draft, view, centre, at);
                    // A press on a **picked** object grabs it - a click starts the move too, so a
                    // drag carries it on the way to wherever the pointer goes.
                    let pivot = match pick {
                        SectionPick {
                            point: Some(id), ..
                        } if pick.is_picked(picked) => Some(SectionPivot::Point(id)),
                        SectionPick {
                            point: None,
                            line: Some(id),
                        } if pick.is_picked(picked) => Some(SectionPivot::Line(id)),
                        _ => None,
                    };
                    let origin = match pivot {
                        Some(SectionPivot::Point(id)) => draft.points().get(id).copied(),
                        Some(SectionPivot::Line(id)) => draft.lines().get(id).map(|line| {
                            let (start, end) = draft.line_points(*line);
                            (start + end) * 0.5
                        }),
                        None => None,
                    };
                    match (pivot, origin) {
                        (Some(pivot), Some(origin)) if !shift => {
                            *grab = Some(SectionMove::grab(pivot, origin * MM_PER_M));
                            *band = None;
                            *press = None;
                            redraw.write(RequestRedraw);
                        }
                        _ => {
                            // A press on the empty canvas arms the box; on anything else it is
                            // only a click until the release names it.
                            if pick.is_empty() {
                                *band = Some(SectionBand::Pressed { anchor: at });
                                redraw.write(RequestRedraw);
                            } else {
                                *press = Some(at);
                            }
                        }
                    }
                }
                // A click - a press and its release on the same place - names the object under it,
                // and `Shift` toggles it, exactly like the 3D view.
                if released
                    && let Some(start) = press.take()
                    && let Some(at) = here
                    && start.distance(at) <= CLICK_TOLERANCE
                    && !navigation
                    && let Some(line) = pick_draft(draft, view, centre, at).selection_line(shift)
                {
                    requests.write(CommandRequest::new(line));
                    redraw.write(RequestRedraw);
                }
            }
        }
    }

    let painter = ui.painter().with_clip_rect(rect);
    paint_background(&painter, rect, scene.colors.background);
    paint_grid(&painter, rect, view, &scene.grid);
    // The material of the last finished section, under the draft: `section finish` reads the
    // outline, it never replaces what is being edited.
    if let Some(mesh) = mesh.as_ref() {
        paint_mesh(&painter, view, centre, mesh, *scene.display);
    }
    paint_draft(&painter, view, centre, draft, *scene.display);
    if armed.is_none() {
        // The 3D view's own emphasis, in its own colours: a picked point wears the selection ring
        // and a picked line the selection colour, a hovered one the hover pair.
        paint_picks(
            &painter,
            view,
            centre,
            draft,
            picked.points().iter().copied(),
            picked.lines().iter().copied(),
            *scene.nodes,
            *scene.beams,
            *scene.display,
            false,
        );
        if !hover.is_empty() {
            paint_picks(
                &painter,
                view,
                centre,
                draft,
                hover.point.into_iter(),
                hover.line.into_iter(),
                *scene.nodes,
                *scene.beams,
                *scene.display,
                true,
            );
        }
        if let Some(running) = band.as_ref() {
            let (points, lines) = covered(draft, view, centre, running);
            paint_picks(
                &painter,
                view,
                centre,
                draft,
                points.into_iter(),
                lines.into_iter(),
                *scene.nodes,
                *scene.beams,
                *scene.display,
                true,
            );
            paint_band(&painter, running, *scene.selection_window);
        }
        if let Some(running) = grab.as_ref() {
            paint_move_ghost(
                &painter,
                view,
                centre,
                draft,
                running,
                picked,
                *scene.display,
                *scene.nodes,
            );
            let live = MoveLive::of(running);
            let at = view.screen(running.origin + live.offset, centre);
            paint_move_fields(&ctx, rect, running, &live, at, *scene.cursor, *scene.colors);
        }
    }
    if let (Some(first), Some(live)) = (tool.first, *cursor) {
        // The line in hand ends where the crosshair stands: on the axis the ortho lock picked, on
        // the captured line, or on the free point. It is drawn like the line it will become.
        painter.line_segment(
            [view.screen(first, centre), view.screen(live, centre)],
            egui::Stroke::new(scene.display.line_width(), scene.display.line_color()),
        );
    }
    // The points the snapping locks captured wear a ring, so the user sees why the crosshair
    // jumped - the 2D answer to the ring, the triangle and the hourglass of the 3D overlay.
    for captured in [tool.node, tool.middle].into_iter().flatten() {
        paint_capture(&painter, view.screen(captured, centre), *scene.cursor);
    }
    if let Some(line) = tool.line {
        paint_capture(&painter, view.screen(line.point, centre), *scene.cursor);
    }
    if let Some(live) = *cursor {
        let at = view.screen(live, centre);
        paint_crosshair(&painter, at, *scene.cursor);
        paint_fields(
            &ctx,
            rect,
            at,
            tool,
            live,
            FieldStyle {
                display: *scene.cursor,
                colors: *scene.colors,
                from_start: scene.language.translations().cursor_from_start,
            },
        );
    }

    // The gizmo of the plane: the same balls, spokes and hit test as the 3D orientation gizmo,
    // drawn from the two axes the roll turns.
    if let Some(area) = gizmo_area {
        let modal_open = ctx.memory(|memory| memory.top_modal_layer().is_some());
        let gizmo_pointer = if modal_open { None } else { pointer };
        section_gizmo(
            &ctx,
            area,
            view,
            gizmo_hovered,
            flight,
            gizmo_pointer,
            &mut redraw,
        );
    }

    // The right-click menu: `Close contour` and `Finish section`, each the command line the user
    // could type. The pointer is not read while it is up, so dismissing it places nothing.
    let open = section_menu(
        &ctx,
        &response,
        *scene.menu,
        *scene.language,
        &mut requests,
        &mut redraw,
    );
    if open != menu_was_open {
        redraw.write(RequestRedraw);
    }
    *menu_open = open;
}

/// Shows the canvas' right-click menu and answers whether it is open.
///
/// `Close contour` queues its `section close` line and `Finish section` its `section finish` one -
/// the menu never does the work itself, exactly like every other menu of the shell. The popup is
/// drawn from the **global** style, so the user's menu colour, transparency and font size are
/// swapped in for its duration only; the orientation gizmo's menu gets the same treatment.
fn section_menu(
    ctx: &egui::Context,
    response: &egui::Response,
    menu: MenuSettings,
    language: Language,
    requests: &mut MessageWriter<CommandRequest>,
    redraw: &mut MessageWriter<RequestRedraw>,
) -> bool {
    let mut command = None;
    if response.context_menu_opened() || response.secondary_clicked() {
        let previous = ctx.global_style();
        let theme = ctx.theme();
        ctx.set_style_of(theme, context_menu_style(&previous, menu));
        let t = language.translations();
        let _ = response.context_menu(|ui| {
            if ui.button(t.section_menu_close_contour).clicked() {
                command = Some(SECTION_CLOSE_COMMAND);
                ui.close();
            }
            if ui.button(t.section_menu_finish).clicked() {
                command = Some(SECTION_FINISH_COMMAND);
                ui.close();
            }
        });
        ctx.set_style_of(theme, previous);
    }
    if let Some(line) = command {
        requests.write(CommandRequest::new(line));
        redraw.write(RequestRedraw);
    }
    response.context_menu_opened()
}

/// Draws the section plane's gizmo and routes its pointer to the canvas view.
///
/// A click on a ball glides the plane onto that axis - the canvas' `view axis` - and a drag turns
/// the plane, exactly like the 3D gizmo's drag orbits the camera. Everything else about the look
/// is [`paint_gizmo`]'s, shared with the 3D overlay.
fn section_gizmo(
    ctx: &egui::Context,
    area: egui::Rect,
    view: &mut View2d,
    hovered: &mut Option<ViewAxis>,
    flight: &mut Option<RollFlight>,
    pointer: Option<egui::Pos2>,
    redraw: &mut MessageWriter<RequestRedraw>,
) {
    let radius = area.width().min(area.height()) * 0.5;
    let axes = [
        DrawnAxis::on_plane(ViewAxis::PosY, view.roll(), radius),
        DrawnAxis::on_plane(ViewAxis::PosZ, view.roll(), radius),
    ];
    let mut ball = None;
    let response = egui::Area::new(egui::Id::new(GIZMO_ID))
        .order(egui::Order::Background)
        .fixed_pos(area.min)
        .show(ctx, |ui| {
            let (rect, response) = ui.allocate_exact_size(
                egui::Vec2::splat(area.width()),
                egui::Sense::click_and_drag(),
            );
            let centre = rect.center();
            ball = pointer
                .filter(|position| rect.contains(*position))
                .and_then(|position| gizmo_hit(centre, radius, &axes, position));
            paint_gizmo(
                ui,
                rect,
                &axes,
                ball,
                response.hovered() || response.dragged(),
            );
            let cursor = if response.dragged() {
                egui::CursorIcon::Grabbing
            } else {
                egui::CursorIcon::Grab
            };
            response.on_hover_cursor(cursor)
        })
        .inner;

    if *hovered != ball {
        *hovered = ball;
        redraw.write(RequestRedraw);
    }
    if response.dragged_by(egui::PointerButton::Primary) {
        let delta = response.drag_delta();
        if delta != egui::Vec2::ZERO {
            view.rotate_by(delta);
            // The user took over: a running flight must not fight them.
            *flight = None;
            redraw.write(RequestRedraw);
        }
    } else if response.clicked_by(egui::PointerButton::Primary)
        && let Some(axis) = ball
    {
        *flight = RollFlight::to_axis(view.roll(), axis);
        redraw.write(RequestRedraw);
    }
}

/// Rings a point a snapping lock captured, in the crosshair colour.
fn paint_capture(painter: &egui::Painter, at: egui::Pos2, display: CursorDisplay) {
    painter.circle_stroke(at, CAPTURE_RING, egui::Stroke::new(1.4, display.color()));
}

/// Fills the material of the last finished section: translucent triangles over the grid, so the
/// outline, its holes and the islands inside them read at a glance.
fn paint_mesh(
    painter: &egui::Painter,
    view: &View2d,
    centre: egui::Pos2,
    mesh: &SectionMesh,
    display: SectionDisplay,
) {
    let mut triangles = egui::Mesh::default();
    let fill = display.line_color().gamma_multiply(MESH_ALPHA);
    for vertex in &mesh.vertices {
        triangles.colored_vertex(view.screen(*vertex * MM_PER_M, centre), fill);
    }
    for [a, b, c] in &mesh.triangles {
        triangles.add_triangle(*a, *b, *c);
    }
    painter.add(egui::Shape::mesh(triangles));
}

/// Paints the draft: every line, then every point, then the ring of every point that is still
/// open - the points that fewer than two lines meet.
///
/// A point's marker is a **world** size (millimetres, scaled by the zoom); the ring of an open
/// point is drawn `ring_diameter` points beyond that marker, so it keeps its weight at any zoom.
/// The ring is a read-out, never a record: joining a point gives it its second line and its ring is
/// gone on the next frame, so what is ringed is exactly what the geometry still lacks.
fn paint_draft(
    painter: &egui::Painter,
    view: &View2d,
    centre: egui::Pos2,
    draft: &SectionDraft,
    display: SectionDisplay,
) {
    let stroke = egui::Stroke::new(display.line_width(), display.line_color());
    for line in draft.lines() {
        let (start, end) = draft.line_points(*line);
        painter.line_segment(
            [
                view.screen(start * MM_PER_M, centre),
                view.screen(end * MM_PER_M, centre),
            ],
            stroke,
        );
    }

    let marker_radius = display.point_size() * 0.5 * view.zoom();
    let ring_radius = marker_radius + display.ring_diameter() * 0.5;
    let ring = egui::Stroke::new(RING_STROKE, display.ring_color());
    for (point, degree) in draft.points().iter().zip(draft.degrees()) {
        let at = view.screen(*point * MM_PER_M, centre);
        if marker_radius > 0.0 {
            painter.circle_filled(at, marker_radius, display.point_color());
        }
        if degree < 2 {
            painter.circle_stroke(at, ring_radius, ring);
        }
    }
}

/// How the fields of the block are drawn: the crosshair's span, colours and plates, and the name
/// of the `From start` row.
#[derive(Debug, Clone, Copy)]
struct FieldStyle<'a> {
    /// The span, colour, text and plate settings of the crosshair.
    display: CursorDisplay,
    /// The colour scheme, for the plate of a field that was never reached.
    colors: GuiColors,
    /// The name of the captured edge's one field, already translated (`From start`).
    from_start: &'a str,
}

/// Rings the picked points and repaints the picked lines in one colour pair.
///
/// The 2D answer to the 3D overlay's emphasis: a point wears the node hover or selection ring (the
/// marker plus the extra diameter the 3D view gives it) and a line the beam line's colour at the
/// line's own width plus the extra one - so a pick reads exactly as it does in 3D.
#[allow(clippy::too_many_arguments)]
fn paint_picks(
    painter: &egui::Painter,
    view: &View2d,
    centre: egui::Pos2,
    draft: &SectionDraft,
    points: impl Iterator<Item = usize>,
    lines: impl Iterator<Item = usize>,
    nodes: NodeDisplay,
    beams: BeamDisplay,
    display: SectionDisplay,
    hover: bool,
) {
    let (ring_color, ring_extra, line_color, line_extra) = if hover {
        (
            nodes.hover_color(),
            nodes.hover_diameter(),
            beams.hover_color(),
            beams.hover_width(),
        )
    } else {
        (
            nodes.selection_color(),
            nodes.selection_diameter(),
            beams.selection_color(),
            beams.selection_width(),
        )
    };
    for id in lines {
        let Some(line) = draft.lines().get(id) else {
            continue;
        };
        let (start, end) = draft.line_points(*line);
        painter.line_segment(
            [
                view.screen(start * MM_PER_M, centre),
                view.screen(end * MM_PER_M, centre),
            ],
            egui::Stroke::new(display.line_width() + line_extra, line_color),
        );
    }
    let marker = display.point_size() * 0.5 * view.zoom();
    let radius = marker + ring_extra * 0.5;
    for id in points {
        let Some(at) = draft.points().get(id) else {
            continue;
        };
        painter.circle_stroke(
            view.screen(*at * MM_PER_M, centre),
            radius,
            egui::Stroke::new(RING_STROKE, ring_color),
        );
    }
}

/// Draws the box or the lasso, in the colours `select window crossing|window color` and
/// `select window fill opacity` set: a dashed perimeter with the fill inside it.
fn paint_band(painter: &egui::Painter, band: &SectionBand, style: SelectionWindowDisplay) {
    match band {
        SectionBand::Pressed { .. } => {}
        SectionBand::Rectangle { anchor, current } => {
            let color = match SectionSelectMode::of(*anchor, *current) {
                SectionSelectMode::Crossing => style.crossing_color(),
                SectionSelectMode::Window => style.window_color(),
            };
            let rect = egui::Rect::from_two_pos(*anchor, *current);
            painter.rect_filled(
                rect,
                egui::CornerRadius::ZERO,
                color.gamma_multiply(style.fill_opacity()),
            );
            let stroke = egui::Stroke::new(RING_STROKE, color);
            let corners = [
                rect.min,
                egui::pos2(rect.max.x, rect.min.y),
                rect.max,
                egui::pos2(rect.min.x, rect.max.y),
                rect.min,
            ];
            for shape in egui::Shape::dashed_line(&corners, stroke, 4.0, 4.0) {
                painter.add(shape);
            }
        }
        SectionBand::Lasso { points } => {
            let color = style.crossing_color();
            let stroke = egui::Stroke::new(RING_STROKE, color);
            let mut path = points.clone();
            if let Some(first) = path.first().copied() {
                path.push(first);
            }
            for shape in egui::Shape::dashed_line(&path, stroke, 4.0, 4.0) {
                painter.add(shape);
            }
        }
    }
}

/// Paints the moved geometry where the gesture would take it, at the ghost transparency the 3D
/// node tool previews its marker with.
#[allow(clippy::too_many_arguments)]
fn paint_move_ghost(
    painter: &egui::Painter,
    view: &View2d,
    centre: egui::Pos2,
    draft: &SectionDraft,
    movement: &SectionMove,
    picked: &SectionSelection,
    display: SectionDisplay,
    nodes: NodeDisplay,
) {
    let Some(delta) = movement.delta(&MoveLive::of(movement)) else {
        return;
    };
    let alpha = nodes.ghost_opacity();
    let moved = picked.moved(draft);
    let shift = delta / MM_PER_M;
    let endpoint = |id: usize, point: DVec2| {
        if moved.contains(&id) {
            point + shift
        } else {
            point
        }
    };
    let line_color = display.line_color().gamma_multiply(alpha);
    for line in draft.lines() {
        let (start, end) = draft.line_points(*line);
        painter.line_segment(
            [
                view.screen(endpoint(line.start, start) * MM_PER_M, centre),
                view.screen(endpoint(line.end, end) * MM_PER_M, centre),
            ],
            egui::Stroke::new(display.line_width(), line_color),
        );
    }
    let radius = display.point_size() * 0.5 * view.zoom();
    for id in &moved {
        let Some(point) = draft.points().get(*id) else {
            continue;
        };
        if radius > 0.0 {
            painter.circle_filled(
                view.screen((*point + shift) * MM_PER_M, centre),
                radius,
                display.point_color().gamma_multiply(alpha),
            );
        }
    }
}

/// Draws the moved object's fields: `Dist` and `θ` on the free plane, `ΔY` and `ΔZ` on a capture,
/// one `Dist` along the ortho axis - the 3D move block's own rows, in the section's own units.
fn paint_move_fields(
    ctx: &egui::Context,
    area: egui::Rect,
    movement: &SectionMove,
    live: &MoveLive,
    at: egui::Pos2,
    display: CursorDisplay,
    colors: GuiColors,
) {
    let rows = match movement.mode {
        SectionMoveMode::Axis => ONE_ROW,
        _ => FIELD_ROWS,
    };
    let gap = display.half_span().max(CROSSHAIR_GAP) + BLOCK_GAP;
    let position = anchor(at, block_size(display, rows), area, gap);
    egui::Area::new(egui::Id::new(MOVE_FIELDS_ID))
        .order(egui::Order::Middle)
        .fixed_pos(position)
        .constrain_to(area)
        .interactable(false)
        .fade_in(false)
        .show(ctx, |ui| {
            ui.set_width(BLOCK_WIDTH);
            ui.spacing_mut().item_spacing.y = ROW_GAP;
            match movement.mode {
                SectionMoveMode::Free => {
                    row(
                        ui,
                        MOVE_DISTANCE,
                        &movement.fields[0],
                        live.distance,
                        display,
                        colors,
                    );
                    row(
                        ui,
                        MOVE_ANGLE,
                        &movement.fields[1],
                        live.angle,
                        display,
                        colors,
                    );
                }
                SectionMoveMode::Snapped => {
                    row(
                        ui,
                        MOVE_OFFSETS[0],
                        &movement.fields[0],
                        live.offset.x,
                        display,
                        colors,
                    );
                    row(
                        ui,
                        MOVE_OFFSETS[1],
                        &movement.fields[1],
                        live.offset.y,
                        display,
                        colors,
                    );
                }
                SectionMoveMode::Axis => row(
                    ui,
                    movement.axis.label(),
                    &movement.fields[0],
                    live.along,
                    display,
                    colors,
                ),
            }
        });
}

/// Paints the fields beside the crosshair: the two coordinates, or the one distance of a lock.
///
/// This is the section editor's twin of the 3D crosshair's block: `Y` and `Z` in millimetres
/// while nothing is locked, one field labelled `+Y`/`-Y`/`+Z`/`-Z` while `snap ortho` confines the
/// edge, and one `From start` field while `snap beam` captured a drawn edge.
fn paint_fields(
    ctx: &egui::Context,
    area: egui::Rect,
    at: egui::Pos2,
    tool: &LineTool,
    live: DVec2,
    style: FieldStyle<'_>,
) {
    let display = style.display;
    let colors = style.colors;
    let ortho = tool.ortho_row(live);
    let rows = if tool.line.is_some() || ortho.is_some() {
        ONE_ROW
    } else {
        FIELD_ROWS
    };
    let gap = display.half_span().max(CROSSHAIR_GAP) + BLOCK_GAP;
    let position = anchor(at, block_size(display, rows), area, gap);
    egui::Area::new(egui::Id::new(FIELDS_ID))
        .order(egui::Order::Middle)
        .fixed_pos(position)
        .constrain_to(area)
        .interactable(false)
        .fade_in(false)
        .show(ctx, |ui| {
            ui.set_width(BLOCK_WIDTH);
            ui.spacing_mut().item_spacing.y = ROW_GAP;
            match (tool.line, ortho) {
                // One field, named `From start`: the distance from the start of the edge the
                // line lock captured, live while the crosshair slides along it.
                (Some(line), _) => row(
                    ui,
                    style.from_start,
                    &tool.fields[0],
                    line.distance(),
                    display,
                    colors,
                ),
                // One field, labelled with the axis and the direction the edge is taking: the
                // number is the distance from its first point, which is what the user types.
                (None, Some((direction, distance))) => row(
                    ui,
                    direction.label(),
                    &tool.fields[0],
                    distance,
                    display,
                    colors,
                ),
                (None, None) => {
                    row(ui, "Y", &tool.fields[0], live.x, display, colors);
                    row(ui, "Z", &tool.fields[1], live.y, display, colors);
                }
            }
        });
}

/// Draws one row of the block: its name, then its value on the plate its state calls for.
fn row(
    ui: &mut egui::Ui,
    letter: &str,
    axis: &Axis,
    live: f64,
    display: CursorDisplay,
    colors: GuiColors,
) {
    field_row(
        ui,
        letter,
        axis,
        axis.display(live, format_number),
        display,
        colors,
    );
}

/// Fills the pane with the viewport background theme the 3D view is drawn on.
fn paint_background(painter: &egui::Painter, rect: egui::Rect, theme: BackgroundTheme) {
    match theme.mode {
        BackgroundMode::Solid => {
            painter.rect_filled(rect, 0.0, theme.color);
        }
        BackgroundMode::Gradient => {
            let corners = theme.corners();
            let mut mesh = egui::Mesh::default();
            for (position, corner) in [
                rect.left_top(),
                rect.right_top(),
                rect.left_bottom(),
                rect.right_bottom(),
            ]
            .into_iter()
            .zip(corners)
            {
                mesh.colored_vertex(position, srgba(corner));
            }
            mesh.add_triangle(0, 1, 2);
            mesh.add_triangle(1, 3, 2);
            painter.add(egui::Shape::mesh(mesh));
        }
    }
}

/// A linear RGBA colour (the theme's own corners) as the sRGB `Color32` egui paints with.
fn srgba(linear: [f32; 4]) -> egui::Color32 {
    // One linear channel as an sRGB byte.
    let channel = |value: f32| {
        let value = value.clamp(0.0, 1.0);
        let encoded = if value <= 0.003_130_8 {
            12.92 * value
        } else {
            1.055 * value.powf(1.0 / 2.4) - 0.055
        };
        (encoded * 255.0).round() as u8
    };
    egui::Color32::from_rgba_unmultiplied(
        channel(linear[0]),
        channel(linear[1]),
        channel(linear[2]),
        channel(linear[3]),
    )
}

/// Paints the 10 mm / 100 mm grid in the user's grid colours, then the two axis lines.
fn paint_grid(painter: &egui::Painter, rect: egui::Rect, view: &View2d, grid: &GridSettings) {
    let centre = rect.center();
    let corners = [
        rect.left_top(),
        rect.right_top(),
        rect.left_bottom(),
        rect.right_bottom(),
    ];
    let mut min = DVec2::splat(f64::INFINITY);
    let mut max = DVec2::splat(f64::NEG_INFINITY);
    for corner in corners {
        let point = view.section(corner, centre);
        min = min.min(point);
        max = max.max(point);
    }
    let major = MINOR_MM * MAJOR_CELLS;
    for (step, colour, alpha) in [
        (MINOR_MM, grid.colors.minor, MINOR_ALPHA),
        (major, grid.colors.major, MAJOR_ALPHA),
    ] {
        if step as f32 * view.zoom() < GRID_MIN_PIXELS {
            continue;
        }
        paint_level(
            painter,
            view,
            centre,
            min,
            max,
            step,
            major,
            colour.gamma_multiply(alpha),
        );
    }
    paint_axes(painter, view, centre, min, max);
}

/// Paints one grid level: a line every `step` millimetres, skipping the ones `major` covers.
#[allow(clippy::too_many_arguments)]
fn paint_level(
    painter: &egui::Painter,
    view: &View2d,
    centre: egui::Pos2,
    min: DVec2,
    max: DVec2,
    step: f64,
    major: f64,
    colour: egui::Color32,
) {
    let first_x = (min.x / step).floor() as i64;
    let last_x = (max.x / step).ceil() as i64;
    let first_y = (min.y / step).floor() as i64;
    let last_y = (max.y / step).ceil() as i64;
    if last_x - first_x > MAX_GRID_LINES as i64 || last_y - first_y > MAX_GRID_LINES as i64 {
        return;
    }
    let stroke = egui::Stroke::new(1.0, colour);
    for index in first_x..=last_x {
        let x = index as f64 * step;
        if step < major && is_multiple(x, major) {
            continue;
        }
        painter.line_segment(
            [
                view.screen(DVec2::new(x, min.y), centre),
                view.screen(DVec2::new(x, max.y), centre),
            ],
            stroke,
        );
    }
    for index in first_y..=last_y {
        let y = index as f64 * step;
        if step < major && is_multiple(y, major) {
            continue;
        }
        painter.line_segment(
            [
                view.screen(DVec2::new(min.x, y), centre),
                view.screen(DVec2::new(max.x, y), centre),
            ],
            stroke,
        );
    }
}

/// Whether `value` is a whole multiple of `step`, within a grid's rounding error.
fn is_multiple(value: f64, step: f64) -> bool {
    (value - (value / step).round() * step).abs() < 1e-6
}

/// Paints the two axes through the origin: `Y` in the ground grid's green, `Z` in the gizmo's
/// blue. They are fixed colours, like the ground grid's `X`/`Y` pair.
fn paint_axes(painter: &egui::Painter, view: &View2d, centre: egui::Pos2, min: DVec2, max: DVec2) {
    painter.line_segment(
        [
            view.screen(DVec2::new(min.x, 0.0), centre),
            view.screen(DVec2::new(max.x, 0.0), centre),
        ],
        egui::Stroke::new(AXIS_WIDTH, AXIS_Y_COLOR.gamma_multiply(AXIS_ALPHA)),
    );
    painter.line_segment(
        [
            view.screen(DVec2::new(0.0, min.y), centre),
            view.screen(DVec2::new(0.0, max.y), centre),
        ],
        egui::Stroke::new(AXIS_WIDTH, AXIS_Z_COLOR.gamma_multiply(AXIS_ALPHA)),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The centre of the test pane.
    fn centre() -> egui::Pos2 {
        egui::pos2(300.0, 200.0)
    }

    #[test]
    fn the_view_maps_millimetres_to_screen_and_back() {
        let mut view = View2d::default();
        let point = DVec2::new(20.0, -35.0);
        let screen = view.screen(point, centre());
        let back = view.section(screen, centre());
        assert!(
            (back - point).length() < 1e-3,
            "the plain view lost the point: {back:?}"
        );

        // After a turn, a pan and a zoom the mapping is still a round trip.
        view.rotate_by(egui::vec2(60.0, 0.0));
        view.pan_by(egui::vec2(15.0, -8.0));
        view.zoom_by(3.0);
        let screen = view.screen(point, centre());
        let back = view.section(screen, centre());
        assert!(
            (back - point).length() < 1e-2,
            "the moved view lost the point: {back:?}"
        );
    }

    #[test]
    fn the_gestures_touch_one_part_of_the_view_each() {
        let before = View2d::default();

        let mut turned = before;
        turned.rotate_by(egui::vec2(10.0, 0.0));
        assert_ne!(turned.roll, before.roll);
        assert_eq!(turned.focus, before.focus);
        assert_eq!(turned.zoom, before.zoom);

        let mut panned = before;
        panned.pan_by(egui::vec2(10.0, 0.0));
        assert_eq!(panned.roll, before.roll);
        assert_ne!(panned.focus, before.focus);
        assert_eq!(panned.zoom, before.zoom);

        let mut zoomed = before;
        zoomed.zoom_by(2.0);
        assert_eq!(zoomed.roll, before.roll);
        assert_eq!(zoomed.focus, before.focus);
        assert_ne!(zoomed.zoom, before.zoom);

        // The zoom stays inside its range whatever the wheel does.
        let mut wild = before;
        wild.zoom_by(100_000.0);
        assert!(wild.zoom >= ZOOM_MIN);
        wild.zoom_by(-100_000.0);
        assert!(wild.zoom <= ZOOM_MAX);
    }

    /// The modes a test runs the tool under: everything off, nothing capturable.
    fn modes() -> Modes {
        Modes {
            node: false,
            middle: false,
            line: false,
            ortho: false,
            grid: false,
            radius: 0.0,
        }
    }

    /// A draft holding the single line from `(0, 0)` to `(100, 0)` millimetres.
    fn edge() -> SectionDraft {
        let mut draft = SectionDraft::new("E".to_owned());
        draft.push_line(DVec2::ZERO, DVec2::new(0.1, 0.0));
        draft
    }

    #[test]
    fn the_gizmo_axes_are_drawn_along_the_plane() {
        let radius = 100.0;
        let right = DrawnAxis::on_plane(ViewAxis::PosY, 0.0, radius);
        let up = DrawnAxis::on_plane(ViewAxis::PosZ, 0.0, radius);
        // `Y` right, `Z` up, and the same distance out as the 3D gizmo's balls.
        assert!(right.offset.x > 0.0 && right.offset.y.abs() < 1e-4);
        assert!(up.offset.y < 0.0 && up.offset.x.abs() < 1e-4);
        assert!((right.offset.length() - up.offset.length()).abs() < 1e-3);

        // A quarter turn takes `+Y` to the top of the screen and `+Z` to the left.
        let turned = std::f32::consts::FRAC_PI_2;
        let y = DrawnAxis::on_plane(ViewAxis::PosY, turned, radius);
        let z = DrawnAxis::on_plane(ViewAxis::PosZ, turned, radius);
        assert!(y.offset.y < 0.0 && y.offset.x.abs() < 1e-3);
        assert!(z.offset.x < 0.0 && z.offset.y.abs() < 1e-3);
    }

    #[test]
    fn a_gizmo_click_turns_the_axis_it_names_up() {
        let radius = 100.0;
        // `+Z` up is the canvas at rest, `±Y` a quarter turn each way and `-Z` half a turn.
        for (axis, expected) in [
            (ViewAxis::PosZ, 0.0),
            (ViewAxis::PosY, std::f32::consts::FRAC_PI_2),
            (ViewAxis::NegY, -std::f32::consts::FRAC_PI_2),
        ] {
            let mut flight = RollFlight::to_axis(0.0, axis).expect("the plane has the axis");
            let (roll, finished) = flight.advance(ROLL_FLIGHT);
            assert!(finished);
            assert!((roll - expected).abs() < 1e-5, "{axis:?}: {roll}");
            // The axis the click named really points up once the turn is over.
            let drawn = DrawnAxis::on_plane(axis, roll, radius);
            assert!(
                drawn.offset.y < 0.0 && drawn.offset.x.abs() < 1e-3,
                "{axis:?} is not up: {:?}",
                drawn.offset
            );
        }
        // `-Z` is half a turn away, and the short way round from a turn of 3 rad is the other way.
        let flight = RollFlight::to_axis(0.0, ViewAxis::NegZ).expect("the plane has the axis");
        assert!(
            (flight.to.abs() - PI).abs() < 1e-5,
            "half a turn either way: {}",
            flight.to
        );
        let flight = RollFlight::to_axis(3.0, ViewAxis::PosZ).expect("the plane has the axis");
        assert!(
            flight.to.abs() < 1e-5,
            "the short way round from 3 rad is backwards, to 0: {}",
            flight.to
        );
        // `X` is along the member: a click on it turns nothing.
        assert_eq!(RollFlight::to_axis(0.0, ViewAxis::PosX), None);
        // The flight starts and ends softly: a quarter of it is not a quarter of the angle.
        let mut flight = RollFlight::to_axis(0.0, ViewAxis::NegZ).expect("the plane has the axis");
        let (early, _) = flight.advance(ROLL_FLIGHT * 0.25);
        assert!(early < PI * 0.25);
    }

    #[test]
    fn the_ortho_axis_is_the_drawn_axis_the_pointer_runs_along() {
        let view = View2d::default();
        assert_eq!(
            pick_section_axis(Vec2::new(0.0, -40.0), &view),
            Some(AxisDirection::PlusZ)
        );
        assert_eq!(
            pick_section_axis(Vec2::new(40.0, 0.0), &view),
            Some(AxisDirection::PlusY)
        );
        assert_eq!(
            pick_section_axis(Vec2::new(-40.0, 0.0), &view),
            Some(AxisDirection::MinusY)
        );
        assert_eq!(
            pick_section_axis(Vec2::new(0.0, 40.0), &view),
            Some(AxisDirection::MinusZ)
        );
        // A pointer standing on the first point picks nothing, and the caller keeps its axis.
        assert_eq!(pick_section_axis(Vec2::new(2.0, -2.0), &view), None);

        // Turned a quarter turn, `+Y` is up: the pick follows the picture, not the plane.
        let turned = View2d {
            roll: std::f32::consts::FRAC_PI_2,
            ..View2d::default()
        };
        assert_eq!(
            pick_section_axis(Vec2::new(0.0, -40.0), &turned),
            Some(AxisDirection::PlusY)
        );
        assert_eq!(
            pick_section_axis(Vec2::new(-40.0, 0.0), &turned),
            Some(AxisDirection::PlusZ)
        );
    }

    #[test]
    fn a_locked_field_pins_its_own_coordinate() {
        let mut tool = LineTool::default();
        let raw = DVec2::new(12.0, -7.0);

        // Without a lock the point is the pointer's, grid-snapped when `snap grid` is on.
        assert_eq!(tool.aim(raw, modes()), raw);
        let grid = Modes {
            grid: true,
            ..modes()
        };
        assert_eq!(tool.aim(raw, grid), DVec2::new(10.0, -10.0));

        // A locked `Y` keeps the crosshair on that line while `Z` follows the pointer...
        tool.fields[0] = Axis::Locked(30.0);
        assert_eq!(tool.aim(raw, modes()), DVec2::new(30.0, -7.0));
        // ... and the grid then rounds only the coordinate the user is free to move.
        assert_eq!(tool.aim(raw, grid), DVec2::new(30.0, -10.0));

        // Both locked: the pointer has nothing left to say.
        tool.fields[1] = Axis::Locked(2.0);
        assert_eq!(tool.aim(raw, grid), DVec2::new(30.0, 2.0));
    }

    #[test]
    fn the_ortho_lock_confines_the_far_end_to_its_axis() {
        let mut tool = LineTool {
            first: Some(DVec2::ZERO),
            ortho: true,
            direction: AxisDirection::PlusZ,
            ..LineTool::default()
        };

        // The point stays on the axis, at the pointer's distance, and never behind the origin.
        assert_eq!(
            tool.aim(DVec2::new(50.0, 20.0), modes()),
            DVec2::new(0.0, 20.0)
        );
        assert_eq!(tool.aim(DVec2::new(50.0, -20.0), modes()), DVec2::ZERO);
        // The one row reads the sign and the letter of the picked axis, and the distance.
        assert_eq!(
            tool.ortho_row(DVec2::new(50.0, 20.0)),
            Some((AxisDirection::PlusZ, 20.0))
        );
        // `snap grid` puts only the distance on the 10 mm lattice.
        let grid = Modes {
            grid: true,
            ..modes()
        };
        assert_eq!(
            tool.aim(DVec2::new(50.0, 23.0), grid),
            DVec2::new(0.0, 20.0)
        );

        // A typed distance is placed along the axis, not at the pointer.
        tool.fields[0] = Axis::Entering(Some("35".to_owned()));
        assert_eq!(
            tool.point(DVec2::new(0.0, 20.0)),
            Some(DVec2::new(0.0, 35.0))
        );
        // `-Y` walks the other way.
        tool.direction = AxisDirection::MinusY;
        tool.fields[0] = Axis::Entering(None);
        assert_eq!(
            tool.aim(DVec2::new(-40.0, 5.0), modes()),
            DVec2::new(-40.0, 0.0)
        );
        tool.fields[0] = Axis::Entering(Some("25".to_owned()));
        assert_eq!(
            tool.point(DVec2::new(0.0, 0.0)),
            Some(DVec2::new(-25.0, 0.0))
        );
    }

    #[test]
    fn the_captures_take_the_pointer_in_the_3d_order() {
        let draft = edge();
        let mut tool = LineTool::default();
        let all = Modes {
            node: true,
            middle: true,
            line: true,
            radius: 5.0,
            ..modes()
        };

        // An end wins ...
        tool.capture(&draft, DVec2::new(99.0, 1.0), all);
        assert_eq!(tool.node, Some(DVec2::new(100.0, 0.0)));
        assert_eq!(tool.middle, None);
        assert_eq!(tool.line, None);
        assert_eq!(tool.aim(DVec2::new(99.0, 1.0), all), DVec2::new(100.0, 0.0));

        // ... a middle over a whole edge, and only where the pointer is near one.
        tool.capture(&draft, DVec2::new(50.0, 1.0), all);
        assert_eq!(tool.node, None);
        assert_eq!(tool.middle, Some(DVec2::new(50.0, 0.0)));
        tool.capture(&draft, DVec2::new(30.0, 1.0), all);
        let line = tool.line.expect("the edge is captured");
        assert!(
            (line.distance() - 30.0).abs() < 1e-6,
            "the captured distance: {}",
            line.distance()
        );
        assert!((line.point - DVec2::new(30.0, 0.0)).length() < 1e-6);
        assert!((tool.aim(DVec2::new(30.0, 1.0), all) - DVec2::new(30.0, 0.0)).length() < 1e-6);

        // `snap beam` off leaves the point to the pointer.
        let line_off = Modes { line: false, ..all };
        tool.capture(&draft, DVec2::new(30.0, 1.0), line_off);
        assert_eq!(tool.line, None);
        assert_eq!(
            tool.aim(DVec2::new(30.0, 1.0), line_off),
            DVec2::new(30.0, 1.0)
        );

        // A locked field owns the point: nothing is captured then.
        tool.fields[0] = Axis::Locked(10.0);
        tool.capture(&draft, DVec2::new(100.0, 0.0), all);
        assert_eq!((tool.node, tool.middle, tool.line), (None, None, None));
    }

    #[test]
    fn a_captured_edge_places_a_typed_distance_from_its_start() {
        let mut tool = LineTool {
            line: Some(LineSnap {
                start: DVec2::ZERO,
                end: DVec2::new(100.0, 0.0),
                point: DVec2::new(30.0, 0.0),
            }),
            ..LineTool::default()
        };
        let live = DVec2::new(30.0, 0.0);

        // `From start` opens on the captured distance ...
        tool.hand(modes());
        assert_eq!(tool.fields, fresh());
        assert_eq!(tool.fields[0].display(30.0, format_number), "30");

        // ... and a typed one moves along the edge.
        tool.fields[0] = Axis::Entering(Some("70".to_owned()));
        assert_eq!(tool.point(live), Some(DVec2::new(70.0, 0.0)));
        // Past an end the edge holds no point: nothing is placed and the field stays open.
        tool.fields[0] = Axis::Entering(Some("170".to_owned()));
        assert_eq!(tool.point(live), None);
        // Nothing typed places the captured point itself.
        tool.fields[0] = Axis::Entering(None);
        assert_eq!(tool.point(live), Some(DVec2::new(30.0, 0.0)));
    }

    #[test]
    fn the_fields_type_lock_and_place_a_point() {
        let mut tool = LineTool::default();
        let live = DVec2::new(1.0, 2.0);

        // Typing starts the first field; it takes the digits.
        assert!(!tool.apply(Stroke::Type('5'), live));
        assert!(!tool.apply(Stroke::Type('0'), live));
        assert_eq!(tool.fields[0], Axis::Entering(Some("50".to_owned())));
        // `,` locks `Y` at 50 mm and hands the keys to `Z`.
        assert!(!tool.apply(Stroke::Next, live));
        assert_eq!(tool.fields[0], Axis::Locked(50.0));
        assert_eq!(tool.fields[1], Axis::Entering(None));
        // `Enter` places the point: the locked `Y` and the live `Z`.
        assert!(tool.apply(Stroke::Place, live));
        assert_eq!(tool.point(live), Some(DVec2::new(50.0, 2.0)));

        // The placement spends the entry.
        tool.restart_fields();
        assert!(!tool.is_busy());
        // A trailing `,` on the last field places the point, like `Enter`.
        let mut tool = LineTool::default();
        tool.fields[0] = Axis::Locked(5.0);
        tool.fields[1] = Axis::Entering(None);
        assert!(tool.apply(Stroke::Next, live));
        assert_eq!(tool.point(live), Some(DVec2::new(5.0, 2.0)));
        // A value that is not a number keeps its field open and locks nothing.
        let mut tool = LineTool::default();
        tool.fields[0] = Axis::Entering(Some("-".to_owned()));
        assert!(!tool.apply(Stroke::Next, live));
        assert_eq!(tool.fields[0], Axis::Entering(Some("-".to_owned())));
    }

    #[test]
    fn the_menu_queues_the_documented_lines() {
        // The menu is a binding, never a back door: each item is the line a user can type.
        assert_eq!(SECTION_CLOSE_COMMAND, "section close");
        assert_eq!(SECTION_FINISH_COMMAND, "section finish");
    }

    #[test]
    fn closing_the_contour_appends_the_line_and_ends_the_chain() {
        let mut view = SectionView::default();
        view.open("Bar".to_owned());
        view.push_line(DVec2::ZERO, DVec2::new(0.1, 0.0));
        view.push_line(DVec2::new(0.1, 0.0), DVec2::new(0.1, 0.1));
        assert_eq!(
            view.closing_line(),
            Some(ContourClose::Line {
                start: DVec2::new(0.1, 0.1),
                end: DVec2::ZERO
            })
        );

        // The closing edge lands in the draft and the chain the user was drawing ends, so the
        // next click starts a new one.
        view.tool.first = Some(DVec2::new(0.1, 0.1));
        view.tool.fields[0] = Axis::Locked(5.0);
        view.close_contour(DVec2::new(0.1, 0.1), DVec2::ZERO);
        assert_eq!(view.draft().map(|draft| draft.lines().len()), Some(3));
        assert_eq!(
            view.closing_line(),
            Some(ContourClose::AlreadyClosed),
            "the walk now meets two edges everywhere"
        );
        assert!(view.tool.first.is_none());
        assert_eq!(view.tool.fields, fresh());
    }

    #[test]
    fn finishing_reads_the_inside_and_meshes_the_material() {
        let mut view = SectionView::default();
        view.open("Bar".to_owned());
        // A 100 x 100 mm square, drawn as one chain.
        for (start, end) in [
            (DVec2::new(0.0, 0.0), DVec2::new(0.1, 0.0)),
            (DVec2::new(0.1, 0.0), DVec2::new(0.1, 0.1)),
            (DVec2::new(0.1, 0.1), DVec2::new(0.0, 0.1)),
            (DVec2::new(0.0, 0.1), DVec2::ZERO),
        ] {
            view.push_line(start, end);
        }
        let summary = view.finish().expect("the square meshes");
        assert_eq!(
            (summary.outlines, summary.holes, summary.triangles),
            (1, 0, 2)
        );
        assert!((summary.area - 0.01).abs() < 1e-9);
        assert_eq!(
            summary.text(),
            "finished: 1 outline, 0 holes, 2 triangles, A 100 cm2"
        );
        assert!(view.mesh.is_some(), "the canvas draws what was finished");

        // A zero-length line is not an edit; a real edge is, and drops the mesh.
        view.push_line(DVec2::ZERO, DVec2::ZERO);
        assert!(view.mesh.is_some());
        view.push_line(DVec2::new(0.0, 0.05), DVec2::new(0.02, 0.05));
        assert!(view.mesh.is_none());
    }

    #[test]
    fn finishing_an_open_contour_says_so() {
        let mut view = SectionView::default();
        assert_eq!(view.finish(), Err(DraftError::Nothing));
        view.open("Bar".to_owned());
        view.push_line(DVec2::ZERO, DVec2::new(0.1, 0.0));
        assert_eq!(view.finish(), Err(DraftError::OpenChain));
        assert!(view.mesh.is_none());
    }

    #[test]
    fn opening_a_custom_section_starts_a_fresh_draft_and_reports_the_discarded_one() {
        let mut view = SectionView::default();
        assert!(!view.has_draft());
        assert_eq!(view.open("Bar".to_owned()), None);
        assert!(view.has_draft());
        assert_eq!(view.title(), Some("Bar"));

        view.push_line(DVec2::ZERO, DVec2::new(0.01, 0.0));
        assert_eq!(view.open("Baz".to_owned()), Some("Bar".to_owned()));
        assert_eq!(view.title(), Some("Baz"));
        assert!(view.draft().is_some_and(SectionDraft::is_empty));

        // Replacing an empty draft loses nothing, so nothing is reported.
        assert_eq!(view.open("Qux".to_owned()), None);
    }

    #[test]
    fn escape_drops_the_line_in_hand_and_leaves_the_draft() {
        let mut view = SectionView::default();
        view.open("Bar".to_owned());
        view.push_line(DVec2::ZERO, DVec2::new(0.01, 0.0));

        assert!(!view.cancel_line(), "nothing is in hand");
        view.tool.first = Some(DVec2::new(5.0, 5.0));
        assert!(view.cancel_line());
        assert!(view.tool.first.is_none());
        assert_eq!(
            view.draft().map(|draft| draft.lines().len()),
            Some(1),
            "the drawn line survives the escape"
        );
    }

    /// The shapes one headless pass of `draw` painted.
    fn painted(draw: impl FnMut(&mut egui::Ui)) -> Vec<egui::Shape> {
        let ctx = egui::Context::default();
        let mut output = ctx.run_ui(Default::default(), draw);
        // The delta belongs to a renderer this test does not have.
        output.textures_delta.clear();
        output
            .shapes
            .into_iter()
            .map(|clipped| clipped.shape)
            .collect()
    }

    /// The filled circles, the stroked circles and the line segments of a `paint_draft` pass.
    #[allow(clippy::type_complexity)]
    fn draft_paintings(
        draft: &SectionDraft,
        display: SectionDisplay,
    ) -> (
        Vec<(egui::Pos2, f32, egui::Color32)>,
        Vec<(egui::Pos2, f32, egui::Color32, f32)>,
        Vec<(egui::Color32, f32)>,
    ) {
        let view = View2d::default();
        let centre = egui::pos2(200.0, 200.0);
        let mut filled = Vec::new();
        let mut rings = Vec::new();
        let mut segments = Vec::new();
        for shape in painted(|ui| paint_draft(ui.painter(), &view, centre, draft, display)) {
            match shape {
                egui::Shape::Circle(circle) if circle.fill != egui::Color32::TRANSPARENT => {
                    filled.push((circle.center, circle.radius, circle.fill));
                }
                egui::Shape::Circle(circle) => {
                    rings.push((
                        circle.center,
                        circle.radius,
                        circle.stroke.color,
                        circle.stroke.width,
                    ));
                }
                egui::Shape::LineSegment { points, stroke } => {
                    segments.push((stroke.color, stroke.width));
                    let _ = points;
                }
                _ => {}
            }
        }
        (filled, rings, segments)
    }

    #[test]
    fn the_draft_is_drawn_in_the_users_points_lines_and_open_rings() {
        let mut draft = SectionDraft::new("D".to_owned());
        draft.push_line(DVec2::ZERO, DVec2::new(0.1, 0.0));
        draft.push_line(DVec2::new(0.1, 0.0), DVec2::new(0.1, 0.1));
        // 4 mm points and an 8 pt ring beyond them, over the default 4 pt/mm zoom.
        let display = SectionDisplay {
            point_size: 4.0,
            ring_diameter: 8.0,
            ..SectionDisplay::default()
        };
        let (filled, rings, segments) = draft_paintings(&draft, display);

        // Two lines, drawn in the line colour at the line width.
        assert_eq!(segments.len(), 2);
        for (color, width) in segments {
            assert_eq!(color, display.line_color());
            assert!((width - display.line_width()).abs() < 1e-6);
        }

        // Three point markers: 4 mm over 4 pt/mm is a radius of 8 points, in the point colour.
        assert_eq!(filled.len(), 3);
        for (_, radius, color) in &filled {
            assert!((radius - 8.0).abs() < 1e-3, "{radius}");
            assert_eq!(*color, display.point_color());
        }

        // The two open ends are ringed - 8 pt beyond the marker, thin - and the joined corner is
        // not: the ring is exactly what the geometry still lacks.
        assert_eq!(rings.len(), 2, "{rings:?}");
        let view = View2d::default();
        let centre = egui::pos2(200.0, 200.0);
        for (_at, radius, color, width) in &rings {
            assert!((radius - 12.0).abs() < 1e-3, "{radius}");
            assert_eq!(*color, display.ring_color());
            assert!((width - RING_STROKE).abs() < 1e-6);
        }
        let corner = view.screen(DVec2::new(100.0, 0.0), centre);
        assert!(
            !rings.iter().any(|(at, ..)| at.distance(corner) < 0.5),
            "the joined corner is ringed"
        );

        // Closing the chain gives both ends their second line: every ring is gone, because the
        // geometry has progressed.
        let mut closed = draft.clone();
        closed.push_line(DVec2::new(0.1, 0.1), DVec2::ZERO);
        let (_, rings, _) = draft_paintings(&closed, display);
        assert!(rings.is_empty(), "{rings:?}");
    }

    #[test]
    fn a_zero_sized_point_keeps_its_ring() {
        // `0` hides the point markers - the ring of an open point is still drawn, so the point
        // itself remains visible as work to do.
        let mut draft = SectionDraft::new("Z".to_owned());
        draft.push_point(DVec2::ZERO);
        let display = SectionDisplay {
            point_size: 0.0,
            ring_diameter: 8.0,
            ..SectionDisplay::default()
        };
        let (filled, rings, segments) = draft_paintings(&draft, display);
        assert!(filled.is_empty(), "{filled:?}");
        assert!(segments.is_empty(), "a lone point draws no line");
        assert_eq!(rings.len(), 1);
        assert!((rings[0].1 - 4.0).abs() < 1e-3, "8 pt beyond nothing");
    }

    /// A draft of one line from the origin to `(100, 0)` millimetres - points `0` and `1`.
    fn line_draft() -> SectionDraft {
        let mut draft = SectionDraft::new("D".to_owned());
        draft.push_line(DVec2::ZERO, DVec2::new(0.1, 0.0));
        draft
    }

    #[test]
    fn a_point_wins_over_the_line_it_runs_through() {
        let view = View2d::default();
        let centre = egui::pos2(200.0, 200.0);
        let draft = line_draft();
        // The middle of the line picks the line; a corner picks its point, which wins over the
        // line that starts there - the 3D picking's own rule.
        let middle = view.screen(DVec2::new(50.0, 0.0), centre);
        assert_eq!(
            pick_draft(&draft, &view, centre, middle),
            SectionPick {
                point: None,
                line: Some(0)
            }
        );
        let corner = view.screen(DVec2::ZERO, centre);
        assert_eq!(
            pick_draft(&draft, &view, centre, corner),
            SectionPick {
                point: Some(0),
                line: None
            }
        );
        // Far from everything nothing is picked.
        let far = view.screen(DVec2::new(50.0, 50.0), centre);
        assert_eq!(
            pick_draft(&draft, &view, centre, far),
            SectionPick::default()
        );
    }

    #[test]
    fn a_leftwards_box_is_a_crossing_selection_and_a_rightwards_one_an_enclosing_one() {
        let view = View2d::default();
        let centre = egui::pos2(200.0, 200.0);
        let draft = line_draft();
        // A box round the line's far end only.
        let left = view.screen(DVec2::new(50.0, -20.0), centre);
        let right = view.screen(DVec2::new(150.0, 20.0), centre);
        let enclosing = SectionBand::Rectangle {
            anchor: left,
            current: right,
        };
        let (points, lines) = covered(&draft, &view, centre, &enclosing);
        assert!(lines.is_empty(), "the line reaches out of the box");
        assert_eq!(points, vec![1]);

        // The same box drawn the other way is a crossing one: it touches the line.
        let crossing = SectionBand::Rectangle {
            anchor: right,
            current: left,
        };
        let (points, lines) = covered(&draft, &view, centre, &crossing);
        assert_eq!(lines, vec![0]);
        assert_eq!(points, vec![1]);
    }

    #[test]
    fn an_object_snap_wins_over_the_ortho_lock() {
        let draft = edge();
        // The edge in hand starts at the origin, `snap ortho` and `snap node` are both on, and the
        // pointer is a millimetre off the drawn end: the end takes the pointer even though the lock
        // is on, because reaching an object is what the user pointed at.
        let mut tool = LineTool {
            first: Some(DVec2::ZERO),
            ortho: true,
            direction: AxisDirection::PlusZ,
            ..LineTool::default()
        };
        let modes = Modes {
            node: true,
            ortho: true,
            radius: 5.0,
            ..modes()
        };
        tool.capture(&draft, DVec2::new(99.0, 1.0), modes);
        assert_eq!(tool.node, Some(DVec2::new(100.0, 0.0)));
        // The aim is the captured end, the ortho entry is suspended, and the fields place the
        // captured point - so a click, `Enter` and the block all agree.
        assert_eq!(tool.ortho_origin(), None);
        assert_eq!(tool.ortho_row(DVec2::new(100.0, 0.0)), None);
        assert_eq!(
            tool.aim(DVec2::new(99.0, 1.0), modes),
            DVec2::new(100.0, 0.0)
        );
        assert_eq!(
            tool.point(DVec2::new(100.0, 0.0)),
            Some(DVec2::new(100.0, 0.0))
        );

        // Out of the capture radius the lock is back, and the point is on the axis again.
        tool.capture(&draft, DVec2::new(50.0, 20.0), modes);
        assert_eq!((tool.node, tool.middle, tool.line), (None, None, None));
        assert_eq!(
            tool.aim(DVec2::new(50.0, 20.0), modes),
            DVec2::new(0.0, 20.0)
        );
        // A **typed** field still owns its coordinate: nothing is captured while one is locked.
        tool.fields[0] = Axis::Locked(10.0);
        tool.capture(&draft, DVec2::new(100.0, 1.0), modes);
        assert_eq!((tool.node, tool.middle, tool.line), (None, None, None));
    }

    #[test]
    fn a_move_reads_the_snaps_before_the_ortho_lock() {
        let view = View2d::default();
        let centre = egui::pos2(200.0, 200.0);
        let draft = line_draft();
        let modes = Modes {
            node: true,
            ortho: true,
            radius: 5.0,
            ..modes()
        };
        let mut movement = SectionMove::grab(SectionPivot::Point(0), DVec2::ZERO);
        // A millimetre off the line's far end, with the ortho lock on: the end wins.
        let near = DVec2::new(101.0, 1.0);
        aim_move(
            &mut movement,
            view.screen(near, centre),
            near,
            &view,
            centre,
            &draft,
            modes,
            &[0],
        );
        assert_eq!(movement.mode, SectionMoveMode::Snapped);
        assert!((movement.target - DVec2::new(100.0, 0.0)).length() < 1e-9);

        // Off the capture radius the lock answers again, on the axis through the grabbed point.
        let away = DVec2::new(50.0, 40.0);
        aim_move(
            &mut movement,
            view.screen(away, centre),
            away,
            &view,
            centre,
            &draft,
            modes,
            &[0],
        );
        assert_eq!(movement.mode, SectionMoveMode::Axis);
        assert_eq!(movement.capture, None);
    }

    #[test]
    fn a_lasso_is_always_a_crossing_selection() {
        let view = View2d::default();
        let centre = egui::pos2(200.0, 200.0);
        let draft = line_draft();
        // A triangle round the middle of the line: no end is inside it, the line crosses it.
        let band = SectionBand::Lasso {
            points: [
                view.screen(DVec2::new(40.0, 20.0), centre),
                view.screen(DVec2::new(60.0, 20.0), centre),
                view.screen(DVec2::new(50.0, -20.0), centre),
            ]
            .to_vec(),
        };
        let (points, lines) = covered(&draft, &view, centre, &band);
        assert_eq!(lines, vec![0]);
        assert!(points.is_empty(), "{points:?}");
    }

    #[test]
    fn a_box_commits_the_canonical_select_line() {
        let view = View2d::default();
        let centre = egui::pos2(200.0, 200.0);
        let draft = line_draft();
        let whole = SectionBand::Rectangle {
            anchor: view.screen(DVec2::new(-10.0, -10.0), centre),
            current: view.screen(DVec2::new(110.0, 10.0), centre),
        };
        let empty = SectionSelection::default();
        assert_eq!(
            band_command(&draft, &view, centre, &whole, &empty, false).as_deref(),
            Some("section select point 1 2 line 1")
        );
        assert_eq!(
            band_command(&draft, &view, centre, &whole, &empty, true).as_deref(),
            Some("section select point 1 2 line 1 add")
        );
        // An empty box clears - and asks for nothing while the pick is empty already.
        let nothing = SectionBand::Rectangle {
            anchor: view.screen(DVec2::new(200.0, 200.0), centre),
            current: view.screen(DVec2::new(250.0, 250.0), centre),
        };
        assert_eq!(
            band_command(&draft, &view, centre, &nothing, &empty, false),
            None
        );
        let mut picked = SectionSelection::default();
        picked.replace(BTreeSet::from([0]), BTreeSet::new());
        assert_eq!(
            band_command(&draft, &view, centre, &nothing, &picked, false).as_deref(),
            Some("section select clear")
        );
    }

    #[test]
    fn the_move_block_reads_the_three_modes() {
        let mut movement = SectionMove::grab(SectionPivot::Point(0), DVec2::ZERO);
        movement.target = DVec2::new(30.0, 40.0);
        let live = MoveLive::of(&movement);
        assert!((live.distance - 50.0).abs() < 1e-9);
        assert!((live.angle - 53.130_102).abs() < 1e-4);
        // The free plane: `Dist` and `θ`.
        let delta = movement.delta(&live).expect("a number");
        assert!((delta - DVec2::new(30.0, 40.0)).length() < 1e-9);
        // A locked `Dist` keeps the distance while `θ` still follows the pointer.
        movement.fields[0] = Axis::Locked(10.0);
        let delta = movement.delta(&live).expect("a number");
        assert!((delta.length() - 10.0).abs() < 1e-9);
        // A capture: `ΔY` and `ΔZ` straight.
        movement.mode = SectionMoveMode::Snapped;
        movement.seed();
        let delta = movement.delta(&live).expect("a number");
        assert!((delta - DVec2::new(30.0, 40.0)).length() < 1e-9);
        // The ortho lock: one signed distance along the axis it reads.
        movement.mode = SectionMoveMode::Axis;
        movement.axis = AxisDirection::PlusY;
        movement.seed();
        let live = MoveLive::of(&movement);
        let delta = movement.delta(&live).expect("a number");
        assert!((delta - DVec2::new(30.0, 0.0)).length() < 1e-9);
        movement.axis = AxisDirection::PlusZ;
        let live = MoveLive::of(&movement);
        let delta = movement.delta(&live).expect("a number");
        assert!((delta - DVec2::new(0.0, 40.0)).length() < 1e-9);
    }

    #[test]
    fn a_typed_move_field_applies_on_the_last_comma() {
        let mut movement = SectionMove::grab(SectionPivot::Point(0), DVec2::ZERO);
        movement.mode = SectionMoveMode::Snapped;
        movement.seed();
        let live = MoveLive::default();
        for character in "12".chars() {
            assert!(!movement.apply(Stroke::Type(character), &live));
        }
        assert!(!movement.apply(Stroke::Next, &live), "`ΔY` locks");
        assert_eq!(movement.fields[0], Axis::Locked(12.0));
        movement.apply(Stroke::Type('7'), &live);
        assert!(
            movement.apply(Stroke::Next, &live),
            "the last field applies"
        );
        assert_eq!(movement.delta(&live), Some(DVec2::new(12.0, 7.0)));
        // `Enter` applies at any time.
        assert!(movement.apply(Stroke::Place, &live));
    }

    #[test]
    fn a_move_reads_the_snaps_in_the_3d_order() {
        let view = View2d::default();
        let centre = egui::pos2(200.0, 200.0);
        // Two lines: the one that travels (`0`) and one beside it.
        let mut draft = SectionDraft::new("D".to_owned());
        draft.push_line(DVec2::ZERO, DVec2::new(0.1, 0.0));
        draft.push_line(DVec2::new(0.0, 0.05), DVec2::new(0.1, 0.05));
        let mut modes = Modes {
            node: true,
            middle: true,
            line: true,
            ortho: false,
            grid: false,
            radius: 5.0,
        };
        let mut movement = SectionMove::grab(SectionPivot::Point(0), DVec2::ZERO);
        // `snap node` captures another point, never the one that travels.
        let near = DVec2::new(101.0, 1.0);
        aim_move(
            &mut movement,
            view.screen(near, centre),
            near,
            &view,
            centre,
            &draft,
            modes,
            &[0],
        );
        assert_eq!(movement.mode, SectionMoveMode::Snapped);
        assert!(
            (movement.target - DVec2::new(100.0, 0.0)).length() < 1e-9,
            "{:?}",
            movement.target
        );
        assert!(
            movement
                .capture
                .is_some_and(|capture| (capture - DVec2::new(100.0, 0.0)).length() < 1e-9)
        );

        // The middle of the line that does **not** travel answers - the line hanging from the
        // moved point may not be captured.
        let middle = DVec2::new(50.0, 51.0);
        aim_move(
            &mut movement,
            view.screen(middle, centre),
            middle,
            &view,
            centre,
            &draft,
            modes,
            &[0],
        );
        assert_eq!(movement.mode, SectionMoveMode::Snapped);
        assert!(
            (movement.target - DVec2::new(50.0, 50.0)).length() < 1e-9,
            "{:?}",
            movement.target
        );

        // Out of reach, `snap grid` rounds the pointer onto the 10 mm lattice.
        modes.grid = true;
        let free = DVec2::new(23.0, -17.0);
        aim_move(
            &mut movement,
            view.screen(free, centre),
            free,
            &view,
            centre,
            &draft,
            modes,
            &[0],
        );
        assert_eq!(movement.mode, SectionMoveMode::Free);
        assert_eq!(movement.target, DVec2::new(20.0, -20.0));

        // With the ortho lock on an object still wins: the capture answers while the mode is only
        // the line the pointer runs along...
        modes.grid = false;
        modes.ortho = true;
        aim_move(
            &mut movement,
            view.screen(near, centre),
            near,
            &view,
            centre,
            &draft,
            modes,
            &[0],
        );
        assert_eq!(movement.mode, SectionMoveMode::Snapped);
        assert!(movement.capture.is_some());

        // ... and out of reach the axis answers, on the line through the grabbed point.
        let away = DVec2::new(50.0, -40.0);
        aim_move(
            &mut movement,
            view.screen(away, centre),
            away,
            &view,
            centre,
            &draft,
            modes,
            &[0],
        );
        assert_eq!(movement.mode, SectionMoveMode::Axis);
        assert_eq!(movement.capture, None);
    }

    #[test]
    fn the_editor_puts_its_tool_down_and_moves_what_it_picked() {
        let mut view = SectionView::default();
        view.open("Bar".to_owned());
        assert_eq!(view.armed(), Some(SectionTool::Line));
        view.push_line(DVec2::ZERO, DVec2::new(0.1, 0.0));
        view.push_line(DVec2::new(0.1, 0.0), DVec2::new(0.1, 0.1));
        // The line in hand is part of the tool: putting the tool down drops it.
        view.tool.first = Some(DVec2::new(0.05, 0.0));
        view.set_tool(None);
        assert_eq!(view.armed(), None);
        assert!(view.tool.first.is_none());

        // A picked line moves its two ends; a picked point moves itself.
        view.set_selection(BTreeSet::from([2]), BTreeSet::from([1]));
        assert_eq!(view.moved_points(), [1, 2]);
        let moved = view.moved_points();
        view.move_points(&moved, DVec2::new(0.01, 0.0));
        let points = view.draft().expect("a draft").points();
        assert!(
            (points[0] - DVec2::ZERO).length() < 1e-12,
            "the rooted end stays"
        );
        assert!((points[1] - DVec2::new(0.11, 0.0)).length() < 1e-12);
        assert!((points[2] - DVec2::new(0.11, 0.1)).length() < 1e-12);
    }

    #[test]
    fn a_point_joins_the_draft_and_escape_drops_a_gesture() {
        let mut view = SectionView::default();
        view.open("Bar".to_owned());
        view.push_point(DVec2::new(0.01, 0.02));
        assert_eq!(view.point_count(), 1);
        // It is idempotent: the same place is the same point.
        view.push_point(DVec2::new(0.01, 0.02));
        assert_eq!(view.point_count(), 1);
        // The 3D emphasis reads the hovered object, and a gesture is dropped without a command.
        view.hover = SectionPick {
            point: Some(0),
            line: None,
        };
        assert_eq!(view.hover().point, Some(0));
        view.grab = Some(SectionMove::grab(SectionPivot::Point(0), DVec2::ZERO));
        assert!(view.moving());
        assert!(view.grab_ref().is_some());
        assert!(view.cancel_gesture());
        assert!(!view.moving());
        view.band = Some(SectionBand::Pressed {
            anchor: egui::pos2(0.0, 0.0),
        });
        assert!(view.cancel_gesture());
        assert!(view.band.is_none());
    }
}
