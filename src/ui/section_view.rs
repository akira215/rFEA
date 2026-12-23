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

use bevy::input::keyboard::KeyboardInput;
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
    mode_key_of, paint_crosshair, prompt_row, stroke_of, types,
};
use crate::app::input::UiPointerCapture;
use crate::app::settings::AngleUnit;
use crate::app::settings::{
    BackgroundMode, BackgroundTheme, BeamDisplay, ConstructionStyle, CursorDisplay, GizmoSettings,
    GridSettings, GuiColors, InputMode, MenuSettings, NavigationStyle, NodeDisplay, SectionDisplay,
    SelectionWindowDisplay, SnapSettings,
};
use crate::command::{
    ArcMethod, CircleMethod, CommandRequest, ConstructionAction, FilletMethod, MeshMethod,
    RadiusTarget, SECTION_CONSTRUCTION_CANCEL, SECTION_RADIUS_OFF, SectionModifier, SectionTool,
    input_command, section_arc_center_angle_command, section_arc_center_end_command,
    section_arc_handle_command, section_arc_points_command, section_circle_center_command,
    section_circle_diameter_command, section_circle_points_command, section_copy_command,
    section_fillet_command, section_line_command, section_mesh_add_command,
    section_mesh_density_command, section_mesh_refine_command, section_move_command,
    section_offset_command, section_point_command, section_radius_command,
    section_radius_edit_command, section_rectangle_command, section_rotate_command,
    section_scale_command, section_select_command, section_symmetry_command,
};
use crate::i18n::Language;
use crate::model::units::{format_number, parse_angle};
use crate::model::{
    ArcHandle, ArcHandleError, ArcHandleSpot, CENTRED_TOLERANCE, ContourClose, Contours, CopyPlan,
    Corner, CornerError, CornerKind, CurveSnap, DEFAULT_DENSITY_DISTANCE, DEFAULT_DENSITY_FACTOR,
    DensityTarget, DraftArc, DraftError, DraftLine, Edge, Loop, OffsetError, PlaneTransform,
    RadiusError, Section, SectionDraft, SectionError, SectionId, SectionMeasurements, SectionMesh,
    SectionReport, Split, Tessellation, TessellationError, TessellationSummary,
    arc_by_center_angle, arc_by_center_end, arc_points, arc_steps, arc_through, circle_steps,
    circumcircle, rectangle_corners,
};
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

/// Length of one axis of the section axes gizmo, in points of screen.
///
/// A screen size like the beam's local gizmo: the two arrows stay readable at any zoom.
const AXES_LENGTH: f32 = 52.0;

/// Length of an arrowhead barb of the section axes gizmo, in points of screen.
const AXES_HEAD: f32 = 9.0;

/// Half-angle of an arrowhead barb, in radians.
const AXES_HEAD_ANGLE: f32 = 0.42;

/// Width of the two arrows of the section axes gizmo, in points of screen.
const AXES_WIDTH: f32 = 1.8;

/// Radius of the dot at the centroid of the section axes gizmo, in points of screen.
const AXES_DOT: f32 = 3.0;

/// Side of the `u`/`v` letter beside an axis of the section axes gizmo, in points of screen.
const AXES_LABEL_SIZE: f32 = 12.0;

/// Space between an arrow tip of the section axes gizmo and its letter, in points of screen.
const AXES_LABEL_GAP: f32 = 9.0;

/// The line the canvas' `Close contour` item queues.
const SECTION_CLOSE_COMMAND: &str = "section close";

/// The line the canvas' `Save section` item - and the editor tab's `Save` item - queues: the
/// draft becomes a section of the model (or updates the one `section edit` opened).
pub(crate) const SECTION_SAVE_COMMAND: &str = "section save";

/// The line the canvas' `Save to library` item - and the editor tab's `Save to library` item -
/// queues: the draft is written into the user section library.
pub(crate) const SECTION_SAVE_LIBRARY_COMMAND: &str = "section user save";

/// The line the canvas' `Move` item queues: the graphical move's origin pick.
const SECTION_MOVE_COMMAND: &str = "section move";

/// The line the canvas' `Center on CoG` item - and the `Geometry` frame's icon - queues.
const SECTION_CENTER_COMMAND: &str = "section center cog";

/// The line the canvas' `Zoom All` item queues.
const SECTION_ZOOM_ALL_COMMAND: &str = "section zoom all";

/// The line the canvas' `Delete` item queues: the global deletion of the picked objects.
const DELETE_COMMAND: &str = "delete";

/// The line `Esc` queues in the plain selection mode while something is picked: the pick is
/// cleared - the twin of the 3D view's `select clear`.
const SECTION_CLEAR_SELECTION: &str = "section select clear";

/// The line `Esc` queues while the local-density gesture is in hand - its *select items* step or
/// its `Factor` field.
const SECTION_MESH_DENSITY_OFF: &str = "section mesh density off";

/// How many rows the origin pick's block has: `Select Origin`, then `Y` and `Z`.
const ORIGIN_ROWS: f32 = 3.0;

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

/// Stroke width of the cross a **centre** handle is drawn with, in points.
///
/// Thin, like the open-point ring: the handle is a control mark of the arc, not an object of the
/// outline.
const HANDLE_STROKE: f32 = 1.5;

/// Length of one dash a **dashed** construction object is drawn with, in points.
const DASH_LENGTH: f32 = 6.0;

/// Gap between two dashes of a dashed construction object, in points.
const DASH_GAP: f32 = 4.0;

/// Spacing between two dots of a **dotted** construction object, in points.
const DOT_SPACING: f32 = 4.0;

/// Radius of one dot of a dotted construction object, in points.
const DOT_RADIUS: f32 = 0.9;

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

/// Length of one dash and of the gap after it of a ghost axis or reference ray, in points.
const GHOST_DASH: f32 = 5.0;
const GHOST_GAP: f32 = 4.0;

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

/// Fraction of the pane a fitted view leaves free on each side of the draft's bounding box, so
/// the outermost markers and rings never touch the border.
const FIT_MARGIN: f32 = 0.08;

/// Smallest span a fitted view zooms to, in millimetres: a lone point or a straight line along
/// one axis still gets a finite zoom instead of the largest one.
const FIT_MIN_EXTENT: f64 = 10.0;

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
    ///
    /// Positive lines - the wheel scrolling up and away - zoom **in**, as the 3D view's own wheel
    /// does: the scale grows, so a millimetre takes more points on screen.
    pub(crate) fn zoom_by(&mut self, lines: f32) {
        self.zoom = (self.zoom * (lines * ZOOM_SPEED).exp()).clamp(ZOOM_MIN, ZOOM_MAX);
    }

    /// Fits the view to the bounding box `bounds` - the low and the high corner, in millimetres -
    /// in a pane of `pane` points: the centre of the box lands on the centre of the pane and the
    /// zoom is the largest one that keeps the box inside the pane with a margin of
    /// [`FIT_MARGIN`] on each side, clamped to [`ZOOM_MIN`]..=[`ZOOM_MAX`]. The roll is kept, so
    /// the box is measured along the axes the plane is drawn on screen.
    pub(crate) fn fit_to(&mut self, bounds: (DVec2, DVec2), pane: egui::Vec2) {
        let (low, high) = bounds;
        let extent = (high - low).max(DVec2::splat(FIT_MIN_EXTENT));
        // The box measured in the two screen axes the roll turns the plane onto.
        let (sin, cos) = (
            f64::from(self.roll.sin()).abs(),
            f64::from(self.roll.cos()).abs(),
        );
        let width = extent.x * cos + extent.y * sin;
        let height = extent.x * sin + extent.y * cos;
        let available = pane * (1.0 - 2.0 * FIT_MARGIN);
        if !(available.x > 0.0 && available.y > 0.0 && width > 0.0 && height > 0.0) {
            return;
        }
        let zoom = f64::from(available.x) / width;
        let zoom = zoom.min(f64::from(available.y) / height);
        self.focus = (low + high) * 0.5;
        self.zoom = (zoom as f32).clamp(ZOOM_MIN, ZOOM_MAX);
    }
}

/// The bounding box of an arc edge from `from` to `to`, in millimetres: its two ends and every
/// cardinal point of the circle its sweep passes.
fn arc_bounds(arc: DraftArc, from: DVec2, to: DVec2) -> (DVec2, DVec2) {
    use std::f64::consts::TAU;
    let mut low = from.min(to);
    let mut high = from.max(to);
    let angle = |point: DVec2| (point.y - arc.center.y).atan2(point.x - arc.center.x);
    let start = angle(from);
    let sweep = (angle(to) - start).rem_euclid(TAU);
    let sweep = if arc.ccw {
        if sweep == 0.0 { TAU } else { sweep }
    } else if sweep == 0.0 {
        -TAU
    } else {
        sweep - TAU
    };
    // The four cardinal points of the circle: angle `0` is `+Y`, a quarter turn `+Z`, and so on.
    for quarter in 0..4 {
        let cardinal = f64::from(quarter) * std::f64::consts::FRAC_PI_2;
        let along = if arc.ccw {
            (cardinal - start).rem_euclid(TAU)
        } else {
            (start - cardinal).rem_euclid(TAU)
        };
        // A cardinal point exactly on an end is on the edge already; a strict test keeps the
        // box from growing at an end it already holds.
        if along > 0.0 && along < sweep.abs() {
            let point = DVec2::new(
                arc.center.x + arc.radius * cardinal.cos(),
                arc.center.y + arc.radius * cardinal.sin(),
            );
            low = low.min(point);
            high = high.max(point);
        }
    }
    (low, high)
}

/// The bounding box of everything the canvas draws, in millimetres: every point of the draft,
/// every edge - the arc of a fillet or a circle segment checked against the cardinal points of
/// its circle - and every circle's rim. Construction objects are drawn on the canvas too, so
/// they are part of the box. `None` while the draft holds nothing at all.
fn draft_bounds(draft: &SectionDraft) -> Option<(DVec2, DVec2)> {
    let mut bounds: Option<(DVec2, DVec2)> = None;
    let mut include = |low: DVec2, high: DVec2| {
        bounds = Some(match bounds {
            Some((current_low, current_high)) => (current_low.min(low), current_high.max(high)),
            None => (low, high),
        });
    };
    for point in draft.points() {
        let at = *point * MM_PER_M;
        include(at, at);
    }
    for line in draft.lines() {
        let Some(arc) = line.arc else {
            continue;
        };
        let from = draft.points()[line.start] * MM_PER_M;
        let to = draft.points()[line.end] * MM_PER_M;
        let mm = DraftArc {
            center: arc.center * MM_PER_M,
            radius: arc.radius * MM_PER_M,
            ccw: arc.ccw,
        };
        let (low, high) = arc_bounds(mm, from, to);
        include(low, high);
    }
    for circle in draft.circles() {
        let center = draft.points()[circle.center] * MM_PER_M;
        let radius = DVec2::splat(circle.radius * MM_PER_M);
        include(center - radius, center + radius);
    }
    bounds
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
    /// `snap tangent`: capture the tangent point of the circle or arc edge under the pointer,
    /// measured from the line's first point.
    tangent: bool,
    /// `snap ortho`: confine the far end to one axis through the first point.
    ortho: bool,
    /// `snap grid`: put the free coordinates on the 10 mm lattice.
    grid: bool,
    /// Capture radius of the three locks, in millimetres (the node radius in points, over the
    /// zoom).
    radius: f64,
}

/// The snapping locks an armed drawing tool reads this frame.
///
/// `snap node`, `snap middle`, `snap beam` and `snap grid` apply to **every** tool that places a
/// point on the canvas - the point tool, the line tool and the circle tool alike: a point can be
/// placed on a drawn point, on a line's middle or at a point along a line (or a circle's
/// circumference), exactly as two ends of an edge can, and the 3D point tool reads the same two
/// locks (`viewport::node_tool::preview_node`). `snap ortho` runs its axis through the point the
/// step in hand measures from, so only a gesture that holds one reads it: `axis_lock` is true once
/// the line's chain, a circle's or an arc's point pick holds a point - and for the modifiers whose
/// step stands on a centre, a base, a first axis point, a corner or a curve's centre. The point
/// tool has no point to run an axis through, and the rectangle's second corner is an opposite
/// corner (an axis through the first would collapse it), so neither reads the lock.
fn drawing_modes(snap: &SnapSettings, radius: f64, axis_lock: bool) -> Modes {
    Modes {
        node: snap.node,
        middle: snap.middle,
        line: snap.beam,
        tangent: snap.tangent,
        ortho: snap.ortho && axis_lock,
        grid: snap.grid,
        radius,
    }
}

/// The curve the beam lock captured, in the **millimetres** the editor works in.
///
/// The draft snaps in metres, so [`SectionDraft::nearest_curve`] answers in metres and this brings
/// the same capture - a drawn line or a circle's circumference, with its `From start` distance -
/// into the editor's unit.
fn captured_curve(snap: CurveSnap) -> CurveSnap {
    match snap {
        CurveSnap::Line { start, end, point } => CurveSnap::Line {
            start: start * MM_PER_M,
            end: end * MM_PER_M,
            point: point * MM_PER_M,
        },
        CurveSnap::Arc {
            start,
            end,
            center,
            radius,
            ccw,
            point,
            along,
        } => CurveSnap::Arc {
            start: start * MM_PER_M,
            end: end * MM_PER_M,
            center: center * MM_PER_M,
            radius: radius * MM_PER_M,
            ccw,
            point: point * MM_PER_M,
            along: along * MM_PER_M,
        },
        CurveSnap::Circle {
            center,
            radius,
            point,
            along,
        } => CurveSnap::Circle {
            center: center * MM_PER_M,
            radius: radius * MM_PER_M,
            point: point * MM_PER_M,
            along: along * MM_PER_M,
        },
    }
}

/// A warning the section editor raises on the status bar.
///
/// The fillet and chamfer gesture raises one when the corner it is after cannot be made: the two
/// lines share no point, one is an arc, the pair is collinear, or the size does not fit. The
/// status bar shows it beside the tool in hand until the next action of the canvas clears it; the
/// console reports the same reasons as `! ` lines when a typed `section fillet …` is refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SectionWarning {
    /// The two lines picked for a fillet or chamfer share no point.
    NoIntersection,
    /// One of the picked lines is an arc edge, not a straight line.
    NotStraight,
    /// The two lines are collinear (or double back), so they make no corner.
    NoCorner,
    /// The radius or distance is not a positive length.
    NotPositive,
    /// The radius or distance is too large for the two lines.
    TooLarge,
}

impl From<CornerError> for SectionWarning {
    /// The warning a refused corner raises: the same reason the draft gave.
    fn from(error: CornerError) -> Self {
        match error {
            // `NotTwoLines` is a stale selection (a line the draft no longer holds): the gesture
            // drops it, and the warning reads as the missing corner it amounts to.
            CornerError::NoIntersection | CornerError::NotTwoLines => Self::NoIntersection,
            CornerError::NotStraight => Self::NotStraight,
            CornerError::NoCorner => Self::NoCorner,
            CornerError::NotPositive => Self::NotPositive,
            CornerError::TooLarge => Self::TooLarge,
        }
    }
}

/// The corner a `SectionTool::Fillet` gesture makes on the draft.
fn corner_kind(method: FilletMethod) -> CornerKind {
    match method {
        FilletMethod::Fillet => CornerKind::Fillet,
        FilletMethod::Chamfer => CornerKind::Chamfer,
    }
}

/// Types into, or erases, one field of the block.
fn edit_field(field: &mut Axis, stroke: Stroke) {
    match stroke {
        Stroke::Type(character) => {
            if let Axis::Entering(text) = field {
                let mut typed = text.take().unwrap_or_default();
                if types(character, &typed) {
                    typed.push(character);
                }
                *text = (!typed.is_empty()).then_some(typed);
            }
        }
        Stroke::Erase => {
            if let Axis::Entering(Some(text)) = field {
                text.pop();
                if text.is_empty() {
                    *field = Axis::Entering(None);
                }
            }
        }
        Stroke::Next | Stroke::Place => {}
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

/// A typed **sweep** is a number of degrees, kept in degrees: the arc tool's `Angle` field shows
/// and returns degrees, the `θ` of the move block is the radians [`parse_degrees`] reads.
fn parse_sweep(text: &str) -> Option<f64> {
    text.trim()
        .parse::<f64>()
        .ok()
        .filter(|value| value.is_finite())
}

/// Whether a frame's mouse input **lands** the move in hand: a press of the primary button after
/// the press that grabbed the object.
///
/// The 3D move block's rule: the press that starts the move is not the click that ends it (`fresh`
/// is true on the grab's own press), so one click starts the move, moving the mouse carries it
/// with the button up, and the next click lands it. A **release** never lands a move - a drag that
/// is let go stays in hand until the click.
fn move_lands(pressed: bool, fresh: bool) -> bool {
    pressed && !fresh
}

/// Which fields the line tool shows for the point in hand, and how it reads them.
///
/// The first point of an edge has no origin to measure from, so it is always the two absolute
/// coordinates. Once it is placed the session's [`InputMode`] chooses how the far end is read:
/// `Auto` follows the aim geometry - the plain `Y`/`Z` block, the one ortho field or `From start`
/// along a captured curve - and the three manual modes override it (`!` polar, `@` relative, `#`
/// absolute), exactly as they do in the move block.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LineFields {
    /// `Y` + `Z`: the point's absolute coordinates (the first point, `#` absolute, or the free
    /// point in `Auto`).
    Absolute,
    /// `Dist` + `θ` from the first point (`!` polar), `θ` in degrees from `+Y` towards `+Z`.
    Polar,
    /// `ΔY` + `ΔZ` from the first point (`@` relative).
    Relative,
    /// One signed distance along the axis `snap ortho` confines the edge to.
    Ortho,
    /// One `From start` distance along the drawn curve `snap beam` captured.
    FromStart,
}

/// The line in hand: its first point, the field entry and what the snapping locks captured.
///
/// The 2D twin of `ToolCursor`: the same left-to-right field locks (`Y`, then `Z`), the same
/// one-field entries while `snap ortho` pins the direction or `snap beam` captured an edge, and
/// every placement leaves as one `section line …` command. After the first point the session's
/// input mode (`!`, `@`, `#`, the status bar's group) also chooses how the far end is read.
#[derive(Debug, Clone, PartialEq)]
struct LineTool {
    /// The first point of the edge in hand, in section millimetres.
    first: Option<DVec2>,
    /// The point the polar and relative layouts measure from, for a tool that shares this
    /// picker without an edge of its own (the rectangle, the circle and the arc): the last point
    /// it placed. The line tool leaves it `None` and its first point is the origin; `ortho_origin`
    /// reads it too, so the ortho axis runs through the point the next point is measured from.
    vector_origin: Option<DVec2>,
    /// The two fields, `Y` then `Z` - or `Dist`/`θ`, `ΔY`/`ΔZ` in the manual input modes.
    fields: [Axis; 2],
    /// The session's input mode, stamped on the tool by the canvas. `Auto` follows the aim
    /// geometry; the three manual modes choose the next point's layout once an origin stands.
    vector_mode: InputMode,
    /// The axis the ortho lock is on, kept from the last pointer sample: a pointer standing on
    /// the first point proposes none, and the label must not blink out.
    direction: AxisDirection,
    /// The end of a drawn edge `snap node` captured this frame, in millimetres.
    node: Option<DVec2>,
    /// The middle of a drawn edge `snap middle` captured this frame, in millimetres.
    middle: Option<DVec2>,
    /// The point of a drawn line or circle circumference `snap beam` captured this frame.
    line: Option<CurveSnap>,
    /// The tangent point of a drawn circle or arc edge `snap tangent` captured this frame, in
    /// millimetres: the point the edge drawn from `first` touches the curve at.
    tangent: Option<DVec2>,
    /// Whether the ortho lock was on when the entry started, so a change of mode restarts it.
    ortho: bool,
}

impl Default for LineTool {
    /// Nothing taken, nothing typed, and the crosshair following the pointer.
    fn default() -> Self {
        Self {
            first: None,
            vector_origin: None,
            fields: fresh(),
            vector_mode: InputMode::Auto,
            direction: AxisDirection::PlusY,
            node: None,
            middle: None,
            line: None,
            tangent: None,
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

    /// Stamps the session's input mode on the tool. Once a point stands as the next point's
    /// origin the mode chooses how that point is read, so a change restarts the fields - what
    /// was typed for the other meaning is thrown away, like a change of the ortho lock.
    fn set_vector_mode(&mut self, mode: InputMode) {
        if self.vector_mode == mode {
            return;
        }
        self.vector_mode = mode;
        if self.mode_origin().is_some() {
            self.fields = fresh();
        }
    }

    /// The point the polar and relative layouts measure from, and the one `snap ortho` runs its
    /// axis through: the last point a multi-point tool placed, or the line tool's own first point.
    fn mode_origin(&self) -> Option<DVec2> {
        self.vector_origin.or(self.first)
    }

    /// The fields the point in hand reads: the session's input mode over the aim geometry, or
    /// the plain `Y`/`Z` pair (or the captured curve's `From start`) before a point stands to
    /// measure from, where the polar and relative layouts have no origin yet.
    fn fields_mode(&self) -> LineFields {
        match self.vector_mode {
            InputMode::Polar if self.mode_origin().is_some() => LineFields::Polar,
            InputMode::Relative if self.mode_origin().is_some() => LineFields::Relative,
            InputMode::Polar | InputMode::Relative | InputMode::Absolute => LineFields::Absolute,
            // `Auto` follows the aim geometry, as the creation tools always have.
            InputMode::Auto if self.line.is_some() => LineFields::FromStart,
            InputMode::Auto if self.ortho_origin().is_some() => LineFields::Ortho,
            InputMode::Auto => LineFields::Absolute,
        }
    }

    /// The point the ortho lock runs its axis through: the point the step in hand measures from -
    /// the line chain's last point, the point a circle or an arc picker placed before it, the
    /// centre a radius or an end step reads, the rectangle's first corner - while the lock is on.
    ///
    /// An **object snap suspends the lock** rather than only its field: a captured end, middle or
    /// edge *is* the point, so the aim, the block and the placed point all read it - `snap ortho`
    /// says which line the pointer runs along when nothing is under it, it never hides an object the
    /// user pointed at.
    fn ortho_origin(&self) -> Option<DVec2> {
        (self.ortho && !self.captured())
            .then(|| self.mode_origin())
            .flatten()
    }

    /// Whether an object snap holds the pointer this frame.
    fn captured(&self) -> bool {
        self.node.is_some()
            || self.middle.is_some()
            || self.line.is_some()
            || self.tangent.is_some()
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
    /// The order is the 3D one: an **end** wins over a middle, a middle over the tangent point of a
    /// curve and a tangent point over a whole edge (that is the precision the user sees on
    /// screen), and an **object snap wins over the ortho lock**, which only says which line the pointer
    /// runs along when nothing is under it. The tangent capture is the edge in hand's own: the
    /// tangent point is measured from its first point, so nothing is captured before one is placed.
    /// A **locked field** still owns its coordinate, so nothing is captured while one is typed in:
    /// what the user typed is what the point will use. The radius is the node snapping's own, in
    /// points, brought into millimetres with the zoom.
    fn capture(&mut self, draft: &SectionDraft, raw: DVec2, modes: Modes) {
        let was = self.captured();
        self.node = None;
        self.middle = None;
        self.line = None;
        self.tangent = None;
        if self.is_free() {
            let radius = modes.radius / MM_PER_M;
            let point = raw / MM_PER_M;
            if modes.node {
                self.node = draft.nearest_node(point, radius).map(|end| end * MM_PER_M);
            }
            if modes.middle && self.node.is_none() {
                self.middle = draft
                    .nearest_middle(point, radius)
                    .map(|middle| middle * MM_PER_M);
            }
            if modes.tangent && self.node.is_none() && self.middle.is_none() {
                self.tangent = self.first.and_then(|first| {
                    draft
                        .nearest_tangent(first / MM_PER_M, point, radius)
                        .map(|at| at * MM_PER_M)
                });
            }
            if modes.line && self.node.is_none() && self.middle.is_none() && self.tangent.is_none()
            {
                self.line = draft.nearest_curve(point, radius).map(captured_curve);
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
    /// The aim geometry comes first ([`Self::geometry_aim`]), and the fields then pin what they
    /// lock: in the two-coordinate block `Y` and `Z` themselves, in `!` polar the distance and
    /// the angle from the first point, in `@` relative the two offsets from it. A locked field
    /// therefore holds the crosshair on what it names while the other keeps following the
    /// pointer; nothing locked and nothing typed leaves it on the aim geometry itself.
    fn aim(&self, raw: DVec2, modes: Modes) -> DVec2 {
        let base = self.geometry_aim(raw, modes);
        match self.fields_mode() {
            LineFields::Ortho | LineFields::FromStart => base,
            LineFields::Absolute => DVec2::new(
                self.locked(0).unwrap_or(base.x),
                self.locked(1).unwrap_or(base.y),
            ),
            LineFields::Relative if self.is_free() => base,
            LineFields::Relative => {
                let origin = self.mode_origin().unwrap_or(DVec2::ZERO);
                let dy = self.locked(0).unwrap_or(base.x - origin.x);
                let dz = self.locked(1).unwrap_or(base.y - origin.y);
                DVec2::new(origin.x + dy, origin.y + dz)
            }
            LineFields::Polar if self.is_free() => base,
            LineFields::Polar => {
                let origin = self.mode_origin().unwrap_or(DVec2::ZERO);
                let offset = base - origin;
                let distance = self.locked(0).unwrap_or(offset.length());
                let angle = self
                    .locked(1)
                    .unwrap_or(offset.y.atan2(offset.x).to_degrees());
                let radians = angle.to_radians();
                origin + DVec2::new(distance * radians.cos(), distance * radians.sin())
            }
        }
    }

    /// The point the snapping geometry gives the pointer: the ortho axis, on the side the field
    /// names and never behind the first point; a captured end, middle, tangent point or curve;
    /// or the pointer itself on the 10 mm lattice `snap grid` rounds it to.
    fn geometry_aim(&self, raw: DVec2, modes: Modes) -> DVec2 {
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
        if let Some(tangent) = self.tangent {
            return tangent;
        }
        if let Some(line) = self.line {
            return line.point();
        }
        if modes.grid {
            DVec2::new(grid_value(raw.x), grid_value(raw.y))
        } else {
            raw
        }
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
    /// the one field of a captured edge is a distance from the edge's start; the two fields read
    /// the absolute coordinates, the polar pair or the two deltas from the first point, as the
    /// session's input mode asks.
    fn point(&self, live: DVec2) -> Option<DVec2> {
        match self.fields_mode() {
            LineFields::Ortho => {
                let origin = self.ortho_origin()?;
                let unit = direction_unit(self.direction);
                let distance =
                    self.fields[0].parsed((live - origin).dot(unit).max(0.0), parse_millimetres)?;
                Some(origin + unit * distance)
            }
            LineFields::FromStart => {
                let line = self.line?;
                let distance = self.fields[0].parsed(line.distance(), parse_millimetres)?;
                line.point_at(distance)
            }
            LineFields::Absolute => {
                let (y, parse_y) = self.reading(0, live);
                let (z, parse_z) = self.reading(1, live);
                Some(DVec2::new(
                    self.fields[0].parsed(y, parse_y)?,
                    self.fields[1].parsed(z, parse_z)?,
                ))
            }
            LineFields::Relative => {
                let origin = self.mode_origin()?;
                let (dy, parse_y) = self.reading(0, live);
                let (dz, parse_z) = self.reading(1, live);
                Some(
                    origin
                        + DVec2::new(
                            self.fields[0].parsed(dy, parse_y)?,
                            self.fields[1].parsed(dz, parse_z)?,
                        ),
                )
            }
            LineFields::Polar => {
                let origin = self.mode_origin()?;
                let (live_distance, parse_distance) = self.reading(0, live);
                let (live_angle, parse_angle) = self.reading(1, live);
                let distance = self.fields[0].parsed(live_distance, parse_distance)?;
                let angle = self.fields[1].parsed(live_angle, parse_angle)?;
                let radians = angle.to_radians();
                Some(origin + DVec2::new(distance * radians.cos(), distance * radians.sin()))
            }
        }
    }

    /// The live value field `index` reads for the point `live`, and how a typed value is parsed:
    /// millimetres for every length, degrees for the polar angle. [`Self::mode_origin`] is the
    /// origin of the polar and relative readings.
    fn reading(&self, index: usize, live: DVec2) -> (f64, fn(&str) -> Option<f64>) {
        let origin = self.mode_origin().unwrap_or(DVec2::ZERO);
        match self.fields_mode() {
            LineFields::Polar if index == 0 => ((live - origin).length(), parse_millimetres),
            LineFields::Polar => (
                (live - origin).y.atan2((live - origin).x).to_degrees(),
                parse_degrees,
            ),
            LineFields::Relative if index == 0 => (live.x - origin.x, parse_millimetres),
            LineFields::Relative => (live.y - origin.y, parse_millimetres),
            LineFields::Absolute if index == 0 => (live.x, parse_millimetres),
            _ => (live.y, parse_millimetres),
        }
    }

    /// Applies one keystroke; `true` when it asks for the point to be placed.
    ///
    /// `,` (and `Tab`) locks the field it was typed in and hands the keystrokes to the next one,
    /// and on the last field (`Z`) it **places** the point like `Enter`. The one-field entries
    /// (the ortho lock's axis distance, a captured edge's `From start`) do not lock: `,` means
    /// nothing to them, and `Enter` or a click places.
    fn apply(&mut self, stroke: Stroke, live: DVec2) -> bool {
        if stroke == Stroke::Place {
            return true;
        }
        if matches!(
            self.fields_mode(),
            LineFields::Ortho | LineFields::FromStart
        ) {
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
            let (base, parse) = self.reading(index, live);
            let Some(value) = self.fields[index].parsed(base, parse) else {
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
        edit_field(&mut self.fields[index], stroke);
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

/// The circle in hand: the construction method, the points picked so far and the `Radius` field.
///
/// The 2D twin of the line tool's chain: every clicked point is picked with the point block (`Y`,
/// `Z`, `snap node`, `snap middle`, `snap beam`, `snap grid`) and kept in the tool, not the draft -
/// the finished circle leaves
/// as **one** `section circle …` line when its last step is validated. The centre-then-radius
/// method has a second step whose block is the single `Radius` field: the radius is typed there or
/// clicked on the view, the click aimed with every snapping lock (the radius point is read like a
/// line's far end, the ortho axis running through the centre).
#[derive(Debug, Clone, PartialEq)]
struct CircleTool {
    /// The construction method of the circle being drawn.
    method: CircleMethod,
    /// The points picked so far, in millimetres: the centre of a centre+radius circle, the two
    /// ends of a diameter, or the first two points of a three-point circle.
    points: Vec<DVec2>,
    /// The `Radius` field of the centre+radius method's second step.
    radius: Axis,
    /// The point picking every point step shares: the `Y`/`Z` fields, the locks and the captures,
    /// driven like the line tool's first point. Its `first` is the centre while the radius step
    /// reads the locks, so the ortho axis runs through the centre.
    pick: LineTool,
}

impl CircleTool {
    /// The circle tool of `method`, with nothing picked and the `Radius` field empty.
    fn new(method: CircleMethod) -> Self {
        Self {
            method,
            points: Vec::new(),
            radius: Axis::Entering(None),
            pick: LineTool::default(),
        }
    }

    /// Drops the picks and the typed radius, keeping the method: the next circle starts over.
    fn restart(&mut self) {
        self.points.clear();
        self.radius = Axis::Entering(None);
        self.pick = LineTool::default();
    }

    /// Changes the method and drops the circle in hand; the method it already holds is left alone.
    fn set_method(&mut self, method: CircleMethod) {
        if self.method != method {
            self.method = method;
            self.restart();
        }
    }

    /// The centre of the circle in hand, while its `Radius` step is the one being taken.
    fn radius_step(&self) -> Option<DVec2> {
        match (self.method, self.points.as_slice()) {
            (CircleMethod::CenterRadius, &[center]) => Some(center),
            _ => None,
        }
    }

    /// Whether the tool holds something `Esc` has to drop.
    fn is_busy(&self) -> bool {
        !self.points.is_empty() || self.radius != Axis::Entering(None) || self.pick.is_busy()
    }

    /// The ghost circle the step in hand would add at the crosshair `live` (millimetres): its
    /// centre and radius, or `None` while no circle is defined yet.
    ///
    /// Every method previews the circle its next click completes: the centre and the distance to
    /// the crosshair, the first point and its mirror across the midpoint, or the circle through
    /// the first two points and the crosshair (none while the three are on one line).
    fn ghost(&self, live: DVec2) -> Option<(DVec2, f64)> {
        match (self.method, self.points.as_slice()) {
            (CircleMethod::CenterRadius, &[center]) => {
                let radius = center.distance(live);
                (radius > 1e-9).then_some((center, radius))
            }
            (CircleMethod::Diameter, &[first]) => {
                let radius = first.distance(live) * 0.5;
                (radius > 1e-9).then_some(((first + live) * 0.5, radius))
            }
            (CircleMethod::ThreePoints, &[first, second]) => circumcircle(first, second, live),
            _ => None,
        }
    }

    /// The line the radius step would add from the `Radius` field, live or typed.
    fn typed_line(&self, live: DVec2) -> Option<String> {
        let center = self.radius_step()?;
        let radius = self
            .radius
            .parsed(center.distance(live), parse_millimetres)?;
        (radius.is_finite() && radius > 0.0).then(|| section_circle_center_command(center, radius))
    }

    /// Applies one validated step at the crosshair `live` (millimetres): picks the point the step
    /// asks for, or finishes the circle.
    ///
    /// Answers the `section circle …` line when the circle is complete - the gesture then starts
    /// over for another circle - and `None` while it is still being drawn, or when the step makes
    /// no circle (a zero radius, a point on the point before it, three points on one line): the
    /// picks stay, so the next click can complete it.
    fn place(&mut self, live: DVec2) -> Option<String> {
        if self.radius_step().is_some() {
            let line = self.typed_line(live)?;
            self.restart();
            return Some(line);
        }
        let point = self.pick.point(live)?;
        self.pick.restart_fields();
        let count = self.points.len();
        let distinct = self
            .points
            .iter()
            .all(|picked| picked.distance(point) > 1e-9);
        match (self.method, count) {
            (CircleMethod::CenterRadius, 0) => {
                self.points.push(point);
                // The radius step's ortho axis runs through the centre, like the line tool's
                // through its first point.
                self.pick.first = Some(point);
                self.radius = Axis::Entering(None);
                None
            }
            (CircleMethod::Diameter, 0) => {
                self.points.push(point);
                // The second end reads the session's input mode from the first one.
                self.pick.vector_origin = Some(point);
                None
            }
            (CircleMethod::Diameter, _) => {
                if !distinct {
                    return None;
                }
                let line = section_circle_diameter_command(self.points[0], point);
                self.restart();
                Some(line)
            }
            (CircleMethod::ThreePoints, count) if count < 2 => {
                if !distinct {
                    return None;
                }
                self.points.push(point);
                // The next point reads the session's input mode from the one just placed.
                self.pick.vector_origin = Some(point);
                None
            }
            (CircleMethod::ThreePoints, _) => {
                if !distinct {
                    return None;
                }
                let [first, second] = [self.points[0], self.points[1]];
                circumcircle(first, second, point)?;
                let line = section_circle_points_command([first, second, point]);
                self.restart();
                Some(line)
            }
            _ => None,
        }
    }
}

/// The arc in hand: the construction method, the points picked so far and the `Angle` field.
///
/// The twin of `CircleTool`: every clicked point is picked with the point block (`Y`, `Z`,
/// `snap node`, `snap middle`, `snap beam`, `snap grid`) and kept in the tool, not the draft -
/// the finished arc leaves as **one** `section arc …` line when its last step is validated.
/// `3points` takes its start, a point the arc runs through and its end; `start-center-end`
/// takes the start, the centre of the circle and an end pick that is projected onto the circle
/// along its ray; `start-center-angle` takes the start, the centre and a sweep whose block is
/// the single `Angle` field: the sweep is typed there (degrees, positive counter-clockwise,
/// negative clockwise) or clicked on the view - the live value is the counter-clockwise sweep
/// from the start ray to the crosshair ray.
#[derive(Debug, Clone, PartialEq)]
struct ArcTool {
    /// The construction method of the arc being drawn.
    method: ArcMethod,
    /// The points picked so far, in millimetres: the start and the point on the arc of a
    /// three-point arc, the start and the centre of the other two methods.
    points: Vec<DVec2>,
    /// The `Angle` field of the start-centre-angle method's last step.
    angle: Axis,
    /// The point picking every point step shares: the `Y`/`Z` fields, the locks and the captures,
    /// driven like the line tool's first point. Its `first` is the centre of the start-centre
    /// methods, so the ortho axis runs through the centre.
    pick: LineTool,
}

/// The counter-clockwise sweep, in degrees, from the ray `start` about `center` to the ray of
/// `live` - the value the `Angle` field shows live while nothing is typed. Zero while the
/// crosshair stands on the centre or on the start ray (no arc).
fn live_sweep(start: DVec2, center: DVec2, live: DVec2) -> f64 {
    let arm = start - center;
    let lead = live - center;
    if arm.length_squared() <= 0.0 || lead.length_squared() <= 0.0 {
        return 0.0;
    }
    let delta = lead.y.atan2(lead.x) - arm.y.atan2(arm.x);
    delta.rem_euclid(std::f64::consts::TAU).to_degrees()
}

impl ArcTool {
    /// The arc tool of `method`, with nothing picked and the `Angle` field empty.
    fn new(method: ArcMethod) -> Self {
        Self {
            method,
            points: Vec::new(),
            angle: Axis::Entering(None),
            pick: LineTool::default(),
        }
    }

    /// Drops the picks and the typed angle, keeping the method: the next arc starts over.
    fn restart(&mut self) {
        self.points.clear();
        self.angle = Axis::Entering(None);
        self.pick = LineTool::default();
    }

    /// Changes the method and drops the arc in hand; the method it already holds is left alone.
    fn set_method(&mut self, method: ArcMethod) {
        if self.method != method {
            self.method = method;
            self.restart();
        }
    }

    /// The start and the centre of the arc in hand, while its `Angle` step is the one being
    /// taken.
    fn angle_step(&self) -> Option<(DVec2, DVec2)> {
        match (self.method, self.points.as_slice()) {
            (ArcMethod::StartCenterAngle, &[start, center]) => Some((start, center)),
            _ => None,
        }
    }

    /// Whether the tool holds something `Esc` has to drop.
    fn is_busy(&self) -> bool {
        !self.points.is_empty() || self.angle != Axis::Entering(None) || self.pick.is_busy()
    }

    /// The sweep, in radians, the `Angle` field of the start-centre-angle method holds: the
    /// typed angle (degrees, signed) or the live counter-clockwise sweep from the start ray to
    /// the crosshair ray - `None` when it makes no arc (zero, or a whole turn or more either
    /// way).
    fn typed_sweep(&self, live: DVec2) -> Option<f64> {
        let (start, center) = self.angle_step()?;
        let degrees = self
            .angle
            .parsed(live_sweep(start, center, live), parse_sweep)?;
        (degrees.is_finite() && degrees != 0.0 && degrees.abs() < 360.0)
            .then(|| degrees.to_radians())
    }

    /// The ghost arc the step in hand would add at the crosshair `live` (millimetres): its
    /// start, its end and the circle it runs on, or `None` while no arc is defined yet.
    ///
    /// Every method previews the arc its next click completes: the arc through the first two
    /// points and the crosshair, the arc about the centre to the crosshair's ray, or the arc the
    /// `Angle` field gives about the centre.
    fn ghost(&self, live: DVec2) -> Option<(DVec2, DVec2, DraftArc)> {
        match (self.method, self.points.as_slice()) {
            (ArcMethod::ThreePoints, &[start, middle]) => {
                arc_through(start, middle, live).map(|arc| (start, live, arc))
            }
            (ArcMethod::StartCenterEnd, &[start, center]) => {
                arc_by_center_end(start, center, live).map(|(end, arc)| (start, end, arc))
            }
            (ArcMethod::StartCenterAngle, &[start, center]) => {
                let sweep = self.typed_sweep(live)?;
                arc_by_center_angle(start, center, sweep).map(|(end, arc)| (start, end, arc))
            }
            _ => None,
        }
    }

    /// Applies one validated step at the crosshair `live` (millimetres): picks the point the
    /// step asks for, or finishes the arc.
    ///
    /// Answers the `section arc …` line when the arc is complete - the gesture then starts over
    /// for another arc - and `None` while it is still being drawn, or when the step makes no arc
    /// (a point on the point before it, three points on one line, an end on the start's ray, a
    /// zero sweep): the picks stay, so the next click can complete it.
    fn place(&mut self, live: DVec2) -> Option<String> {
        if let Some((start, center)) = self.angle_step() {
            let degrees = self
                .angle
                .parsed(live_sweep(start, center, live), parse_sweep)?;
            arc_by_center_angle(start, center, degrees.to_radians())?;
            self.restart();
            return Some(section_arc_center_angle_command(start, center, degrees));
        }
        let point = self.pick.point(live)?;
        self.pick.restart_fields();
        let count = self.points.len();
        let distinct = self
            .points
            .iter()
            .all(|picked| picked.distance(point) > 1e-9);
        match (self.method, count) {
            (ArcMethod::ThreePoints, count) if count < 2 => {
                if !distinct {
                    return None;
                }
                self.points.push(point);
                // The next point reads the session's input mode from the one just placed.
                self.pick.vector_origin = Some(point);
                None
            }
            (ArcMethod::ThreePoints, _) => {
                if !distinct {
                    return None;
                }
                let [start, middle] = [self.points[0], self.points[1]];
                arc_through(start, middle, point)?;
                let line = section_arc_points_command([start, middle, point]);
                self.restart();
                Some(line)
            }
            (ArcMethod::StartCenterEnd | ArcMethod::StartCenterAngle, 0) => {
                self.points.push(point);
                // The centre reads the session's input mode from the start point.
                self.pick.vector_origin = Some(point);
                None
            }
            (ArcMethod::StartCenterEnd | ArcMethod::StartCenterAngle, 1) => {
                if !distinct {
                    return None;
                }
                self.points.push(point);
                // The last step reads the ortho axis through the centre, like the circle's
                // radius step reads it through its centre - and reads the session's input mode
                // from it too.
                self.pick.first = Some(point);
                self.pick.vector_origin = Some(point);
                self.angle = Axis::Entering(None);
                None
            }
            (ArcMethod::StartCenterEnd, _) => {
                if !distinct {
                    return None;
                }
                let [start, center] = [self.points[0], self.points[1]];
                arc_by_center_end(start, center, point)?;
                let line = section_arc_center_end_command(start, center, point);
                self.restart();
                Some(line)
            }
            _ => None,
        }
    }
}

/// The rectangle in hand: the first corner and the shared point picker.
///
/// The two corners are the rectangle's **opposite corners**, picked like any other point - the
/// `Y`/`Z` fields, the locks and the captures of `LineTool` - and the finished rectangle leaves
/// as **one** `section rectangle …` line: the four edges and their corners in one command. A
/// second corner on the first corner's `Y` or `Z` makes no rectangle: the first corner stays in
/// hand and the next click can complete it.
#[derive(Debug, Clone, PartialEq)]
struct RectangleTool {
    /// The first corner picked, in millimetres, while the second is awaited.
    first: Option<DVec2>,
    /// The point picking every corner: the `Y`/`Z` fields, the locks and the captures, driven
    /// like the line tool's first point.
    pick: LineTool,
}

impl RectangleTool {
    /// The rectangle tool, with no corner picked.
    fn new() -> Self {
        Self {
            first: None,
            pick: LineTool::default(),
        }
    }

    /// Drops the corner and the typed fields: the next rectangle starts over.
    fn restart(&mut self) {
        self.first = None;
        self.pick = LineTool::default();
    }

    /// Whether the tool holds something `Esc` has to drop.
    fn is_busy(&self) -> bool {
        self.first.is_some() || self.pick.is_busy()
    }

    /// The ghost rectangle the second corner `live` would make, in millimetres: its four corners
    /// in order round it, or `None` while no corner is picked or the crosshair stands on the
    /// first corner's `Y` or `Z` (a zero width or height).
    fn ghost(&self, live: DVec2) -> Option<[DVec2; 4]> {
        rectangle_corners(self.first?, live)
    }

    /// Applies one validated step at the crosshair `live` (millimetres): picks the first corner,
    /// or completes the rectangle.
    ///
    /// Answers the `section rectangle …` line when the rectangle is complete - the gesture then
    /// starts over for another rectangle - and `None` while the first corner is still awaited or
    /// when the second corner makes no rectangle (it lands on the first corner's `Y` or `Z`): the
    /// first corner stays, so the next click can complete it.
    fn place(&mut self, live: DVec2) -> Option<String> {
        let point = self.pick.point(live)?;
        self.pick.restart_fields();
        let Some(first) = self.first else {
            self.first = Some(point);
            // The second corner reads the session's input mode from the first one.
            self.pick.vector_origin = Some(point);
            return None;
        };
        rectangle_corners(first, point)?;
        let line = section_rectangle_command(first, point);
        self.restart();
        Some(line)
    }
}

/// The step a `SectionTool::Fillet` gesture is in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FilletStage {
    /// Waiting for the first line of the corner.
    FirstLine,
    /// Waiting for the second line of the corner.
    SecondLine,
    /// Reading the radius (a fillet) or the distance (a chamfer).
    Size,
}

/// The fillet or chamfer in hand: the lines picked so far and the one size field.
///
/// The gesture is the circle tool's chain in another shape: the first two steps pick a line each
/// under the crosshair, the third reads one length - `Radius` for a fillet, `Distance` for a
/// chamfer - whose live value is the distance from the corner to the crosshair. The corner leaves
/// as one `section fillet …` or `section chamfer …` line when its size is validated.
#[derive(Debug, Clone, PartialEq)]
struct FilletTool {
    /// Which corner the gesture makes.
    method: FilletMethod,
    /// The first line picked, an index into the draft's lines.
    first: Option<usize>,
    /// The second line picked: both are set while the size is read.
    second: Option<usize>,
    /// The one field of the size step.
    size: Axis,
    /// The crosshair of the size step: the object snaps it reads, and the ortho axis through the
    /// corner. The two line picks read no point, so the crosshair stands on the pointer there.
    crosshair: Crosshair,
}

impl FilletTool {
    /// The fillet tool of `method`, with no line picked and the size field empty.
    fn new(method: FilletMethod) -> Self {
        Self {
            method,
            first: None,
            second: None,
            size: Axis::Entering(None),
            crosshair: Crosshair::default(),
        }
    }

    /// Drops the lines picked and the typed size, keeping the method: the next corner starts over.
    fn restart(&mut self) {
        self.first = None;
        self.second = None;
        self.size = Axis::Entering(None);
        self.crosshair.clear();
    }

    /// The step the gesture is in.
    fn stage(&self) -> FilletStage {
        match (self.first, self.second) {
            (None, _) => FilletStage::FirstLine,
            (Some(_), None) => FilletStage::SecondLine,
            (Some(_), Some(_)) => FilletStage::Size,
        }
    }

    /// Changes the corner and drops the one in hand; the method it already holds is left alone.
    fn set_method(&mut self, method: FilletMethod) {
        if self.method != method {
            self.method = method;
            self.restart();
        }
    }

    /// Takes the two lines of a corner that is already picked: the size step starts at once.
    fn arm(&mut self, first: usize, second: usize) {
        self.first = Some(first);
        self.second = Some(second);
        self.size = Axis::Entering(None);
    }

    /// The corner in hand - both of its lines - once the size step stands on it.
    fn corner(&self) -> Option<(usize, usize)> {
        Some((self.first?, self.second?))
    }

    /// Whether the tool holds something `Esc` has to drop.
    fn is_busy(&self) -> bool {
        self.first.is_some() || self.size != Axis::Entering(None)
    }

    /// Drops picks the draft no longer holds (a command replaced its lines).
    fn prune(&mut self, draft: &SectionDraft) {
        let count = draft.lines().len();
        if self.first.is_some_and(|id| id >= count) {
            self.restart();
        } else if self.second.is_some_and(|id| id >= count) {
            self.second = None;
            self.size = Axis::Entering(None);
        }
    }

    /// Takes the line `line` the user clicked under the crosshair in a picking step; answers
    /// whether the pick advanced the gesture.
    ///
    /// The second line is checked against the first right here: two lines that share no point
    /// have no corner, so the pick is refused with [`CornerError::NoIntersection`] and the gesture
    /// stays on the second line. Clicking the first line again is not a second line and changes
    /// nothing.
    ///
    /// # Errors
    ///
    /// [`CornerError::NotTwoLines`] for a line the draft does not hold and
    /// [`CornerError::NoIntersection`] for a second line that meets the first at no point.
    fn pick(&mut self, draft: &SectionDraft, line: usize) -> Result<bool, CornerError> {
        if line >= draft.lines().len() {
            return Err(CornerError::NotTwoLines);
        }
        match self.stage() {
            FilletStage::FirstLine => {
                self.first = Some(line);
                self.size = Axis::Entering(None);
                Ok(true)
            }
            FilletStage::SecondLine => {
                let Some(first) = self.first else {
                    return Ok(false);
                };
                if line == first {
                    return Ok(false);
                }
                if draft.shared_point(first, line).is_none() {
                    return Err(CornerError::NoIntersection);
                }
                self.second = Some(line);
                self.size = Axis::Entering(None);
                Ok(true)
            }
            FilletStage::Size => Ok(false),
        }
    }

    /// Applies one keystroke of the size field; `true` when it asks for the corner to be made.
    ///
    /// `Enter` validates with what was typed or with the live distance from the corner to the
    /// crosshair, and `,`/`Tab` - the `next` stroke - validate too once something is typed: they
    /// are `Enter`'s twins. Typing edits the field.
    fn apply(&mut self, stroke: Stroke) -> bool {
        match stroke {
            Stroke::Place => true,
            Stroke::Next => matches!(self.size, Axis::Entering(Some(_))),
            Stroke::Type(_) | Stroke::Erase => {
                edit_field(&mut self.size, stroke);
                false
            }
        }
    }
}

/// The radius edit in hand: a circle of the draft or an arc edge whose radius the `Radius`
/// field beside the crosshair changes.
///
/// Entered from the canvas' right-click menu (`Radius`, offered over a circle, a circle's centre
/// or an arc edge - a fillet or a circle segment), or by `section radius circle|line <id>`: the
/// field reads the distance from the curve's centre (a fillet's corner) to the crosshair while
/// nothing is typed, and the edit ends as one `section radius circle|line <id> <radius>` line
/// when it validates - `Enter`, `,`/`Tab` after a typed number, or a click.
#[derive(Debug, Clone, PartialEq)]
struct RadiusEdit {
    /// The circle or arc edge the edit changes.
    target: RadiusTarget,
    /// The `Radius` field: what the user typed, or the live distance from the centre.
    field: Axis,
    /// The crosshair: the object snaps it reads, and the ortho axis through the centre.
    crosshair: Crosshair,
}

impl RadiusEdit {
    /// The radius edit of `target`, with the `Radius` field empty.
    fn new(target: RadiusTarget) -> Self {
        Self {
            target,
            field: Axis::Entering(None),
            crosshair: Crosshair::default(),
        }
    }

    /// Applies one keystroke of the `Radius` field; `true` when it asks for the radius to be set.
    ///
    /// `Enter` validates with what was typed or with the live distance from the centre, and
    /// `,`/`Tab` - the `next` stroke - validate too once something is typed: they are `Enter`'s
    /// twins. Typing edits the field.
    fn apply(&mut self, stroke: Stroke) -> bool {
        match stroke {
            Stroke::Place => true,
            Stroke::Next => matches!(self.field, Axis::Entering(Some(_))),
            Stroke::Type(_) | Stroke::Erase => {
                edit_field(&mut self.field, stroke);
                false
            }
        }
    }

    /// The radius the edit would set, in millimetres, from the `Radius` field and `distance`, the
    /// live distance from the curve's centre to the crosshair in millimetres.
    fn radius(&self, distance: f64) -> Option<f64> {
        let radius = self.field.parsed(distance, parse_millimetres)?;
        (radius.is_finite() && radius > 0.0).then_some(radius)
    }

    /// The command line the edit ends as, or `None` while the radius is not a positive length.
    fn command(&self, distance: f64) -> Option<String> {
        Some(section_radius_command(self.target, self.radius(distance)?))
    }
}

/// The local-density gesture's two steps beside the crosshair: the `Factor` field - how much
/// denser the mesh becomes against the picked objects - and then the `Distance` field - how far
/// that density reaches, in **multiples of the global target edge length**
/// (`section mesh density <factor> [<distance>]`).
///
/// Entered once the pick is confirmed (`Enter` in the *select items* step) or armed at once by
/// `section mesh density` with a pick in hand. Each field shows its default while nothing is typed
/// ([`DEFAULT_DENSITY_FACTOR`], twice as dense, then [`DEFAULT_DENSITY_DISTANCE`], six global
/// target lengths). `Enter`, `,`/`Tab` or a click takes the factor and opens the `Distance`
/// field; the same strokes there apply the edit: the gesture ends as one
/// `section mesh density <factor> <distance>` line.
#[derive(Debug, Clone, PartialEq)]
struct DensityEdit {
    /// The `Factor` field: what the user typed, or the default factor.
    factor: Axis,
    /// The `Distance` field once the factor is taken: what the user typed, or the default
    /// distance; `None` while the `Factor` field still holds the keystrokes.
    distance: Option<Axis>,
}

impl DensityEdit {
    /// The `Factor` step, with both fields empty.
    fn new() -> Self {
        Self {
            factor: Axis::Entering(None),
            distance: None,
        }
    }

    /// Applies one keystroke of the field in hand; `true` when it asks for the density to be
    /// applied.
    ///
    /// On the `Factor` field `Enter` and `,`/`Tab` open the `Distance` field (a factor of one or
    /// less keeps the factor field in hand); on the `Distance` field they apply the edit, with
    /// what was typed or with the default distance. Typing edits the field in hand.
    fn apply(&mut self, stroke: Stroke) -> bool {
        let on_distance = self.distance.is_some();
        match (on_distance, stroke) {
            (false, Stroke::Place | Stroke::Next) => {
                if self.factor().is_some() {
                    self.distance = Some(Axis::Entering(None));
                }
                false
            }
            (true, Stroke::Place | Stroke::Next) => self.distance().is_some(),
            (false, Stroke::Type(_) | Stroke::Erase) => {
                edit_field(&mut self.factor, stroke);
                false
            }
            (true, Stroke::Type(_) | Stroke::Erase) => {
                if let Some(field) = self.distance.as_mut() {
                    edit_field(field, stroke);
                }
                false
            }
        }
    }

    /// The factor the edit would apply, from the `Factor` field or the default: a number greater
    /// than one, `None` while what is typed is no increase.
    fn factor(&self) -> Option<f64> {
        let factor = self
            .factor
            .parsed(DEFAULT_DENSITY_FACTOR, parse_density_factor)?;
        (factor.is_finite() && factor > 1.0).then_some(factor)
    }

    /// The distance the edit would apply, from the `Distance` field or the default: how many
    /// global target edge lengths the density reaches - a positive number, and `None` while the
    /// factor is no increase, the `Distance` field has not been reached, or what is typed is no
    /// distance.
    fn distance(&self) -> Option<f64> {
        self.factor()?;
        let field = self.distance.as_ref()?;
        let distance = field.parsed(DEFAULT_DENSITY_DISTANCE, parse_density_distance)?;
        (distance.is_finite() && distance > 0.0).then_some(distance)
    }

    /// The command line the edit ends as, or `None` while the factor is no increase or the
    /// `Distance` field has not been reached.
    fn command(&self) -> Option<String> {
        Some(section_mesh_density_command(
            self.factor()?,
            self.distance()?,
        ))
    }
}

/// The custom-section editor's own selection: the draft's points, lines and circles the user
/// picked.
///
/// It is the 2D twin of [`crate::viewport::Selection`], and it names **indices into the draft**,
/// never the ids of the model: the draft is transient, so its points, lines and circles are
/// numbered by the order they were created. The command line spells those numbers **1-based**
/// (`section select point 1 2 line 3 circle 4`), which is what
/// [`crate::command::section_select_command`] prints.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct SectionSelection {
    /// The picked points, in index order.
    points: BTreeSet<usize>,
    /// The picked lines, in index order.
    lines: BTreeSet<usize>,
    /// The picked circles, in index order.
    circles: BTreeSet<usize>,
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

    /// The picked circles, in index order.
    pub(crate) fn circles(&self) -> &BTreeSet<usize> {
        &self.circles
    }

    /// Whether the user has picked nothing.
    pub(crate) fn is_empty(&self) -> bool {
        self.points.is_empty() && self.lines.is_empty() && self.circles.is_empty()
    }

    /// Replaces the picked sets (`section select`).
    pub(crate) fn replace(
        &mut self,
        points: BTreeSet<usize>,
        lines: BTreeSet<usize>,
        circles: BTreeSet<usize>,
    ) {
        self.points = points;
        self.lines = lines;
        self.circles = circles;
    }

    /// Keeps only the ids the draft of `points` points, `lines` lines and `circles` circles still
    /// holds.
    ///
    /// `undo` and `redo` of a draft edit put the draft back on an earlier state, which may hold
    /// fewer points, lines or circles than it does now: a picked index that names nothing any more
    /// is dropped instead of pointing past the end of the draft.
    pub(crate) fn retain_within(&mut self, points: usize, lines: usize, circles: usize) {
        self.points.retain(|id| *id < points);
        self.lines.retain(|id| *id < lines);
        self.circles.retain(|id| *id < circles);
    }

    /// The points a move of this selection translates.
    ///
    /// The picked points, plus **both ends of every picked line** and the **centre of every picked
    /// circle**: a picked line moves with its points and a picked circle with its centre, exactly
    /// as if those had been picked - the 2D twin of
    /// [`crate::viewport::Selection::moved_nodes`]. Every modifier acts on this set, so a picked
    /// circle moves, turns, scales, mirrors, copies and offsets like any other picked object.
    pub(crate) fn moved(&self, draft: &SectionDraft) -> Vec<usize> {
        let mut moved = self.points.clone();
        for id in &self.lines {
            if let Some(line) = draft.lines().get(*id) {
                moved.insert(line.start);
                moved.insert(line.end);
            }
        }
        for id in &self.circles {
            if let Some(circle) = draft.circles().get(*id) {
                moved.insert(circle.center);
            }
        }
        moved.into_iter().collect()
    }
}

/// What the pointer is on in the canvas: a draft point, a handle of an arc edge, or the line or
/// circle under it when neither wins.
///
/// The 2D twin of [`crate::viewport::Selection`]'s pick: a point always wins over the line that
/// runs through it, because a point is the handle every line hangs from - and the handles of an
/// arc edge win over the edge they belong to, since they are the marks the pointer grabs. A
/// circle is picked on its **circumference** (its centre is a point, picked like any other), and
/// the nearer of a line and a circle wins.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(crate) struct SectionPick {
    /// The point under the pointer, if any.
    pub(crate) point: Option<usize>,
    /// The handle of an arc edge under it, while no point is.
    pub(crate) handle: Option<ArcHandleSpot>,
    /// The line under it, while no point and no handle is.
    pub(crate) line: Option<usize>,
    /// The circle under it, while no point, no handle and no line is.
    pub(crate) circle: Option<usize>,
}

impl SectionPick {
    /// Whether the pointer is on nothing of the draft.
    pub(crate) fn is_empty(self) -> bool {
        self.point.is_none()
            && self.handle.is_none()
            && self.line.is_none()
            && self.circle.is_none()
    }

    /// Whether the object the pick names is in `selection`.
    fn is_picked(self, selection: &SectionSelection) -> bool {
        match (self.point, self.line, self.circle) {
            (Some(id), _, _) => selection.points().contains(&id),
            (None, Some(id), _) => selection.lines().contains(&id),
            (None, None, Some(id)) => selection.circles().contains(&id),
            (None, None, None) => false,
        }
    }

    /// The `section select …` line a bare click on the picked object queues; `toggle` is `Shift`.
    fn selection_line(self, toggle: bool) -> Option<String> {
        let (kind, id) = match (self.point, self.line, self.circle) {
            (Some(id), _, _) => ("point", id),
            (None, Some(id), _) => ("line", id),
            (None, None, Some(id)) => ("circle", id),
            (None, None, None) => return None,
        };
        let toggle = if toggle { " toggle" } else { "" };
        Some(format!("section select {kind} {}{toggle}", id + 1))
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
    /// The free plane: `Dist` and `θ` - the section plane is the only one the editor has, so a move
    /// never leaves it and there is no height to ask for.
    Free,
    /// A captured point or line middle: the vector to it.
    Snapped,
    /// The ortho lock: one axis through the pivot, one `Dist`.
    Axis,
}

/// Which fields the section move block shows, and how they are read back into a displacement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SectionFields {
    /// `Dist` + `θ`: the free plane, or `!` polar.
    Plane,
    /// `ΔY` + `ΔZ`: a capture, or `@` relative.
    Relative,
    /// `Y` + `Z`: the absolute position of the move origin after the move (`#`).
    Absolute,
    /// One signed distance along the ortho axis.
    Axis,
}

impl SectionFields {
    /// The fields `input` asks for over the aim geometry `aim`.
    ///
    /// The **ortho lock owns the layout**: a move along one axis asks for one distance, so `Auto`,
    /// `!`, `@` and `#` all read `Axis` while the lock is on and a typed value can only be a
    /// distance along that axis - never a diagonal translation. Otherwise `Auto` follows the aim
    /// and the manual modes override its presentation.
    fn of(input: InputMode, aim: SectionMoveMode) -> Self {
        match aim {
            SectionMoveMode::Axis => Self::Axis,
            SectionMoveMode::Free | SectionMoveMode::Snapped => match input {
                InputMode::Polar => Self::Plane,
                InputMode::Relative => Self::Relative,
                InputMode::Absolute => Self::Absolute,
                InputMode::Auto if aim == SectionMoveMode::Snapped => Self::Relative,
                InputMode::Auto => Self::Plane,
            },
        }
    }

    /// How many fields the layout uses.
    fn field_count(self) -> usize {
        match self {
            Self::Axis => 1,
            _ => 2,
        }
    }
}

/// One key of the frame, as the section editor's gestures read it.
///
/// `!`, `@` and `#` are read from the character the keyboard layout produced (they may need
/// Shift or AltGr), so they are told apart from the digits a block types.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FrameKey {
    /// A field stroke: a digit, `.`, `,`/`Tab`, `Enter` or `Backspace`.
    Stroke(Stroke),
    /// A move-vector input mode key.
    Mode(InputMode),
}

/// What the user grabbed for a move: a point, a line grabbed by its middle, a handle of an arc
/// edge, or the origin the context menu's `Move` picked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SectionPivot {
    /// The clicked point, grabbed at its position.
    Point(usize),
    /// The clicked line, grabbed at its middle; the moved set carries both its ends.
    Line(usize),
    /// The middle handle of the arc edge with this line index: the edge is refitted through its
    /// two ends and the handle's landing point.
    ArcMiddle(usize),
    /// The centre handle of the circle the arc edge with this line index runs on: the whole
    /// circle translates.
    ArcCenter(usize),
    /// A picked circle grabbed on its circumference, at the circle's centre; the moved set
    /// carries that centre, so the circle travels with it.
    Circle(usize),
    /// An origin the user picked: the gesture is valid while the selection still picks objects.
    Origin,
}

/// The move's origin pick in the section canvas (`section move` armed from the context menu).
///
/// The 2D twin of the 3D origin pick: the crosshair asks for the one point the move measures
/// from, with the live `Y`/`Z` fields of the point it stands on. Every enabled snap captures a
/// point (`snap node`, `snap middle`, `snap beam`), `snap grid` rounds the free coordinates, and
/// a typed field owns its coordinate. Validating hands the point to `SectionMove::grab_origin`.
#[derive(Debug, Clone, PartialEq)]
struct SectionOrigin {
    /// The two coordinates, `Y` then `Z`, in millimetres.
    fields: [Axis; 2],
    /// The end of a drawn edge `snap node` captured this frame, in millimetres.
    node: Option<DVec2>,
    /// The middle of a drawn edge `snap middle` captured this frame, in millimetres.
    middle: Option<DVec2>,
    /// The point of a drawn line or circle circumference `snap beam` captured this frame.
    curve: Option<CurveSnap>,
    /// The point `snap ortho` runs its axis through, in millimetres, while the gesture holds one:
    /// the symmetry's second axis point is the pick that does - the first point of a gesture has
    /// no axis to run along.
    axis_origin: Option<DVec2>,
    /// The axis the ortho lock is on, kept from the last pointer sample: a pointer standing on the
    /// origin proposes none, and the axis must not blink out.
    direction: AxisDirection,
}

impl Default for SectionOrigin {
    /// Nothing typed and nothing captured: the crosshair follows the pointer.
    fn default() -> Self {
        Self {
            fields: fresh(),
            node: None,
            middle: None,
            curve: None,
            axis_origin: None,
            direction: AxisDirection::PlusY,
        }
    }
}

impl SectionOrigin {
    /// The three captures of this frame, as the rings are painted.
    fn marks(&self) -> (Option<DVec2>, Option<DVec2>, Option<CurveSnap>) {
        (self.node, self.middle, self.curve)
    }

    /// Whether nothing is locked, so a snapping capture may take the pointer.
    fn is_free(&self) -> bool {
        self.fields
            .iter()
            .all(|field| !matches!(field, Axis::Locked(_)))
    }

    /// Captures the drawn point, middle or curve the pointer is near, into the marks the aim reads.
    ///
    /// The order is the line tool's: an **end** wins over a middle and a middle over a curve, and
    /// a **locked field** owns its coordinate, so nothing is captured while one is typed in.
    fn capture(&mut self, draft: &SectionDraft, raw: DVec2, modes: Modes) {
        self.node = None;
        self.middle = None;
        self.curve = None;
        if !self.is_free() {
            return;
        }
        let radius = modes.radius / MM_PER_M;
        let point = raw / MM_PER_M;
        if modes.node {
            self.node = draft.nearest_node(point, radius).map(|end| end * MM_PER_M);
        }
        if modes.middle && self.node.is_none() {
            self.middle = draft
                .nearest_middle(point, radius)
                .map(|middle| middle * MM_PER_M);
        }
        if modes.line && self.node.is_none() && self.middle.is_none() {
            self.curve = draft.nearest_curve(point, radius).map(captured_curve);
        }
    }

    /// Where the crosshair stands: the captured point, or the pointer through the inputs of the
    /// step in hand - the axis `snap ortho` runs through the point the gesture holds, the locked
    /// fields, and the 10 mm lattice `snap grid` rounds the free coordinates to.
    ///
    /// The ortho axis comes first, as on the line tool's crosshair: the pointer is projected onto
    /// it and `snap grid` rounds the distance along it, so the grid never pulls the point off the
    /// axis; a locked field then owns the coordinate it names, whatever the axis said.
    fn aim(&self, raw: DVec2, modes: Modes) -> DVec2 {
        if let Some(node) = self.node {
            return node;
        }
        if let Some(middle) = self.middle {
            return middle;
        }
        if let Some(curve) = self.curve {
            return curve.point();
        }
        let axis_origin = self.axis_origin.filter(|_| modes.ortho);
        let unit = direction_unit(self.direction);
        let mut point = axis_origin.map_or(raw, |origin| {
            let distance = (raw - origin).dot(unit).max(0.0);
            let distance = if modes.grid {
                grid_value(distance)
            } else {
                distance
            };
            origin + unit * distance
        });
        if let Axis::Locked(value) = self.fields[0] {
            point.x = value;
        }
        if let Axis::Locked(value) = self.fields[1] {
            point.y = value;
        }
        if modes.grid && axis_origin.is_none() {
            if !matches!(self.fields[0], Axis::Locked(_)) {
                point.x = grid_value(point.x);
            }
            if !matches!(self.fields[1], Axis::Locked(_)) {
                point.y = grid_value(point.y);
            }
        }
        point
    }

    /// The point the two fields describe, in millimetres; `None` while one is not a number.
    fn point(&self, live: DVec2) -> Option<DVec2> {
        Some(DVec2::new(
            self.fields[0].parsed(live.x, parse_millimetres)?,
            self.fields[1].parsed(live.y, parse_millimetres)?,
        ))
    }

    /// Applies one keystroke; `true` when it asks for the origin to be taken.
    ///
    /// `,` (and `Tab`) locks the field it was typed in and hands the keystrokes to the next one,
    /// and on the last field (`Z`) it takes the origin like `Enter`.
    fn apply(&mut self, stroke: Stroke, live: DVec2) -> bool {
        if stroke == Stroke::Place {
            return true;
        }
        let Some(index) = self
            .fields
            .iter()
            .position(|axis| !matches!(axis, Axis::Locked(_)))
        else {
            return stroke == Stroke::Next;
        };
        if stroke == Stroke::Next {
            let Some(value) = self.fields[index].parsed(coordinate(live, index), parse_millimetres)
            else {
                // What was typed is not a number: nothing is locked, the user can fix it.
                return false;
            };
            self.fields[index] = Axis::Locked(value);
            return match self.fields.get_mut(index + 1) {
                Some(next) if index + 1 < 2 => {
                    *next = Axis::Entering(None);
                    false
                }
                _ => true,
            };
        }
        edit_field(&mut self.fields[index], stroke);
        false
    }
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

/// Whether the move in hand translates the picked geometry (`section move by`) or adds a
/// translated copy of it (`section copy by`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SectionMoveKind {
    /// The geometry travels: `section move by <dy> <dz>`.
    Move,
    /// A copy of the geometry appears at the offset: `section copy by <dy> <dz>`.
    Copy,
}

/// The move in flight - the 2D twin of `viewport::move_tool::MoveGrab`.
///
/// Everything the block needs to phrase its fields and nothing about what has been decided: the
/// typed values live in the fields, and the displacement they describe is what the click that
/// lands the move (or `Enter`) queues as one `section move by` line (or `section copy by` for the
/// copy gesture, which carries the same fields and lands a copy instead).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct SectionMove {
    /// What the user clicked.
    pivot: SectionPivot,
    /// Whether the gesture moves the geometry or copies it.
    kind: SectionMoveKind,
    /// Where the grabbed point was when the grab started, in millimetres.
    origin: DVec2,
    /// Where it would land this frame, in millimetres.
    target: DVec2,
    /// The axis the ortho lock is on, kept while the pointer stands on the grabbed point.
    axis: AxisDirection,
    /// The point an object capture gave, while that is what the target is.
    capture: Option<DVec2>,
    /// Which geometry the target came from.
    mode: SectionMoveMode,
    /// The manual vector presentation chosen with `!`, `@` or `#`; `Auto` follows the aim. The
    /// production system syncs it from the session's `InputMode` every frame, so it is the default
    /// of every gesture.
    vector_mode: InputMode,
    /// Whether the press that started the grab is this very frame's - it must not also end it.
    fresh: bool,
    /// The block's fields: `Dist`/`θ`, `ΔY`/`ΔZ`, `Y`/`Z` or one axis `Dist`.
    fields: [Axis; 2],
    /// Which fields the block was seeded for; a change throws the typed values away.
    seeded: Option<SectionFields>,
}

impl SectionMove {
    /// The move that starts on `pivot` at `origin` (millimetres).
    fn grab(pivot: SectionPivot, origin: DVec2) -> Self {
        Self::starting_at(pivot, origin)
    }

    /// The move that starts at the origin the user picked (millimetres).
    fn grab_origin(origin: DVec2) -> Self {
        Self::starting_at(SectionPivot::Origin, origin)
    }

    /// The copy that starts at the origin the user picked (millimetres).
    fn copy_origin(origin: DVec2) -> Self {
        Self {
            kind: SectionMoveKind::Copy,
            ..Self::starting_at(SectionPivot::Origin, origin)
        }
    }

    /// The modifier gesture this move carries (`section move` or `section copy`), for the frame's
    /// lit icon and the status bar.
    fn modifier(&self) -> SectionModifier {
        match self.kind {
            SectionMoveKind::Move => SectionModifier::Move,
            SectionMoveKind::Copy => SectionModifier::Copy,
        }
    }

    /// A move whose fields begin as a no-op at `origin`.
    fn starting_at(pivot: SectionPivot, origin: DVec2) -> Self {
        Self {
            pivot,
            kind: SectionMoveKind::Move,
            origin,
            target: origin,
            axis: AxisDirection::default(),
            capture: None,
            mode: SectionMoveMode::Free,
            vector_mode: InputMode::Auto,
            fresh: true,
            fields: fresh(),
            seeded: Some(SectionFields::Plane),
        }
    }

    /// The fields the block shows: the manual mode over the aim geometry.
    fn fields_mode(&self) -> SectionFields {
        SectionFields::of(self.vector_mode, self.mode)
    }

    /// Chooses the manual vector mode (`!`, `@`, `#`); `seed` restarts the fields when the
    /// layout really changes, so an entry typed for the same layout survives - the ortho lock
    /// keeps its one distance field whatever the mode.
    fn set_vector_mode(&mut self, mode: InputMode) {
        if self.vector_mode == mode {
            return;
        }
        self.vector_mode = mode;
        self.seed();
    }

    /// Seeds the fields for the layout the vector mode and the aim ask for; a change throws the
    /// typed values away, like the 3D move block.
    fn seed(&mut self) {
        let fields = self.fields_mode();
        if self.seeded == Some(fields) {
            return;
        }
        self.seeded = Some(fields);
        self.fields = fresh();
    }

    /// The value field `index` shows while it is live, and how a typed one is read.
    fn reading(&self, index: usize, live: &MoveLive) -> (f64, fn(&str) -> Option<f64>) {
        match (self.fields_mode(), index) {
            (SectionFields::Plane, 0) => (live.distance, parse_millimetres),
            (SectionFields::Plane, _) => (live.angle, parse_degrees),
            (SectionFields::Axis, _) => (live.along, parse_millimetres),
            (SectionFields::Relative, 0) => (live.offset.x, parse_millimetres),
            (SectionFields::Relative, _) => (live.offset.y, parse_millimetres),
            (SectionFields::Absolute, 0) => (self.origin.x + live.offset.x, parse_millimetres),
            (SectionFields::Absolute, _) => (self.origin.y + live.offset.y, parse_millimetres),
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
        match self.fields_mode() {
            SectionFields::Plane => {
                let distance = value(0)?;
                let angle = value(1)?.to_radians();
                Some(DVec2::new(distance * angle.cos(), distance * angle.sin()))
            }
            SectionFields::Relative => Some(DVec2::new(value(0)?, value(1)?)),
            SectionFields::Absolute => Some(DVec2::new(
                value(0)? - self.origin.x,
                value(1)? - self.origin.y,
            )),
            SectionFields::Axis => Some(direction_unit(self.axis) * value(0)?),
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
        let count = self.fields_mode().field_count();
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

/// The **rotate** gesture in hand (`section rotate`): the centre picked like any other point of
/// the canvas, then the one `Angle` field the crosshair drives about it - the line that lands is
/// `section rotate <cy> <cz> <angle>`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct RotateEdit {
    /// The centre once picked, in millimetres.
    center: Option<DVec2>,
    /// The point pick of the centre: `Y`/`Z` fields, snaps, typed locks - the move's origin pick.
    pick: SectionOrigin,
    /// The `Angle` field, in degrees: positive counter-clockwise, from the reference ray (centre
    /// to the first picked point) to the ray through the crosshair.
    field: Axis,
    /// The crosshair: the object snaps it reads, and the ortho axis through the centre.
    crosshair: Crosshair,
}

impl RotateEdit {
    /// The gesture waiting for its centre.
    fn new() -> Self {
        Self {
            center: None,
            pick: SectionOrigin::default(),
            field: Axis::Entering(None),
            crosshair: Crosshair::default(),
        }
    }
}

/// The **scale** gesture in hand (`section scale`): the base point picked like any other point,
/// then the one `Factor` field the crosshair drives from the base - the line that lands is
/// `section scale <by> <bz> <factor>`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ScaleEdit {
    /// The base point once picked, in millimetres.
    base: Option<DVec2>,
    /// The point pick of the base: `Y`/`Z` fields, snaps, typed locks.
    pick: SectionOrigin,
    /// The `Factor` field: a dimensionless number greater than zero.
    field: Axis,
    /// The distance from the base to the furthest picked point, in millimetres: the radius the
    /// live factor reads `1` at.
    reference: f64,
    /// The crosshair: the object snaps it reads, and the ortho axis through the base.
    crosshair: Crosshair,
}

impl ScaleEdit {
    /// The gesture waiting for its base point.
    fn new() -> Self {
        Self {
            base: None,
            pick: SectionOrigin::default(),
            field: Axis::Entering(None),
            reference: 0.0,
            crosshair: Crosshair::default(),
        }
    }
}

/// The **symmetry** gesture in hand (`section symmetry`): the two points of the reflection axis,
/// each picked like any other point of the canvas - the line that lands is `section symmetry
/// <y1> <z1> <y2> <z2>` and the copied geometry is the mirrored selection.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct SymmetryEdit {
    /// The first axis point once picked, in millimetres.
    first: Option<DVec2>,
    /// The point pick of the axis point being asked for: `Y`/`Z` fields, snaps, typed locks.
    pick: SectionOrigin,
}

impl SymmetryEdit {
    /// The gesture waiting for its first axis point.
    fn new() -> Self {
        Self {
            first: None,
            pick: SectionOrigin::default(),
        }
    }
}

/// The **offset** gesture in hand (`section offset`): the one `Dist` field the crosshair drives
/// off the picked geometry - the signed perpendicular distance from the nearest picked line, arc
/// or circle, positive on the outer side - and the line that lands is `section offset
/// <distance>`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct OffsetEdit {
    /// The `Dist` field, in millimetres: negative on the inner side, positive on the outer one.
    field: Axis,
    /// The crosshair: the object snaps it reads. The offset measures off the picked geometry, so
    /// it holds no point an ortho axis could run through.
    crosshair: Crosshair,
}

impl OffsetEdit {
    /// The gesture waiting for its distance.
    fn new() -> Self {
        Self {
            field: Axis::Entering(None),
            crosshair: Crosshair::default(),
        }
    }
}

/// The modifier gesture in hand that asks for a point and then reads a field - rotate, scale, or
/// the offset that reads its `Dist` field off the pointer at once - plus the symmetry's two axis
/// points. (A move and a copy are a [`SectionMove`]; the erase gesture has no step of its own and
/// deletes the pick - `delete` - once its *select items* step is confirmed.)
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum ModifierEdit {
    /// `section rotate`: the centre, then the `Angle` field.
    Rotate(RotateEdit),
    /// `section scale`: the base point, then the `Factor` field.
    Scale(ScaleEdit),
    /// `section symmetry`: the two points of the axis.
    Symmetry(SymmetryEdit),
    /// `section offset`: the `Dist` field alone, read off the pointer.
    Offset(OffsetEdit),
}

impl ModifierEdit {
    /// The modifier the gesture in hand is, for the frame's lit icon and the status bar.
    fn modifier(&self) -> SectionModifier {
        match self {
            Self::Rotate(_) => SectionModifier::Rotate,
            Self::Scale(_) => SectionModifier::Scale,
            Self::Symmetry(_) => SectionModifier::Symmetry,
            Self::Offset(_) => SectionModifier::Offset,
        }
    }
}

/// What a *select items* step waits to do once `Enter` confirms the pick: a modifier gesture -
/// its own first step (or `delete`, for erase) starts on the pick - or the construction toggle -
/// the line of its action runs on the pick - or the local-density gesture, which asks for its
/// factor on the pick.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SelectingFor {
    /// A modifier gesture armed with nothing picked (`section move|rotate|scale|symmetry|copy|
    /// offset|erase`).
    Modifier(SectionModifier),
    /// The construction toggle armed with nothing picked (`section construction on|off|toggle`).
    Construction(ConstructionAction),
    /// The local-density gesture armed with nothing picked (`section mesh density`).
    Density,
}

/// Whether the pick `picked` confirms the *select items* step `pending`: anything picked for a
/// modifier or the local-density gesture, and a line or a circle for the construction toggle -
/// the points of the draft have no construction state.
fn confirms_selecting(pending: SelectingFor, picked: &SectionSelection) -> bool {
    match pending {
        SelectingFor::Modifier(_) | SelectingFor::Density => !picked.is_empty(),
        SelectingFor::Construction(_) => !picked.lines().is_empty() || !picked.circles().is_empty(),
    }
}

/// Hands a modifier parked in its *select items* step over to its own gesture once `Enter` has
/// confirmed the pick: `Move` and `Copy` start their origin pick, a rotate, a scale, a symmetry
/// and an offset their own step, and the erase gesture is the `delete` line the canvas queues -
/// the answer is the command that hand-over writes, if any.
fn hand_over_modifier(
    move_origin: &mut Option<SectionOrigin>,
    copy_origin: &mut Option<SectionOrigin>,
    modifier: &mut Option<ModifierEdit>,
    pending: SectionModifier,
) -> Option<&'static str> {
    match pending {
        SectionModifier::Move => *move_origin = Some(SectionOrigin::default()),
        SectionModifier::Copy => *copy_origin = Some(SectionOrigin::default()),
        SectionModifier::Rotate => *modifier = Some(ModifierEdit::Rotate(RotateEdit::new())),
        SectionModifier::Scale => *modifier = Some(ModifierEdit::Scale(ScaleEdit::new())),
        SectionModifier::Symmetry => *modifier = Some(ModifierEdit::Symmetry(SymmetryEdit::new())),
        SectionModifier::Offset => *modifier = Some(ModifierEdit::Offset(OffsetEdit::new())),
        SectionModifier::Erase => return Some(DELETE_COMMAND),
    }
    None
}

/// The unit direction the rotate angle is measured from: the ray from `center` to the **first
/// picked point** of the selection, in millimetres. `None` while the selection holds no point
/// away from the centre (the angle then reads from `+Y`).
fn rotate_reference(
    draft: &SectionDraft,
    picked: &SectionSelection,
    center: DVec2,
) -> Option<DVec2> {
    picked
        .moved(draft)
        .into_iter()
        .filter_map(|id| draft.points().get(id).copied())
        .map(|point| point * MM_PER_M - center)
        .find(|offset| offset.length() > 1e-9)
        .map(|offset| offset.normalize())
}

/// The distance from `base` to the furthest picked point, in millimetres: the radius the scale
/// gesture's live factor reads `1` at. `0` while nothing picked is away from the base.
fn scale_reference(draft: &SectionDraft, picked: &SectionSelection, base: DVec2) -> f64 {
    picked
        .moved(draft)
        .into_iter()
        .filter_map(|id| draft.points().get(id).copied())
        .map(|point| (point * MM_PER_M - base).length())
        .fold(0.0, f64::max)
}

/// The signed angle, in degrees, from `reference` to the direction `center -> pointer`, wrapped to
/// (−180, 180]; `0` while the pointer stands on the centre. Positive counter-clockwise, the turn
/// of every other angle of the editor.
fn rotate_angle(center: DVec2, reference: Option<DVec2>, pointer: DVec2) -> f64 {
    let aim = pointer - center;
    if aim.length() <= 1e-9 {
        return 0.0;
    }
    let from = reference.unwrap_or(DVec2::X);
    let from_degrees = from.y.atan2(from.x).to_degrees();
    let aim_degrees = aim.y.atan2(aim.x).to_degrees();
    wrap_degrees(aim_degrees - from_degrees)
}

/// `degrees` wrapped to (−180, 180].
fn wrap_degrees(degrees: f64) -> f64 {
    let mut wrapped = degrees % 360.0;
    if wrapped > 180.0 {
        wrapped -= 360.0;
    }
    if wrapped <= -180.0 {
        wrapped += 360.0;
    }
    wrapped
}

/// The live scale factor: how far the crosshair stands from the base point relative to the
/// furthest picked point's distance (`reference`), `0` while the pointer stands on the base or the
/// picked geometry has no extent from it.
fn scale_factor(pointer: DVec2, base: DVec2, reference: f64) -> f64 {
    if reference <= 1e-9 {
        return 0.0;
    }
    (pointer - base).length() / reference
}

/// The signed distance the offset's `Dist` field reads off the crosshair, in millimetres: the
/// perpendicular distance from the nearest picked line, arc edge or circle - the very side
/// `section offset` takes, positive on the outer side and negative on the inner one. Zero while
/// nothing is picked that can be offset.
fn offset_distance(draft: &SectionDraft, picked: &SectionSelection, live: DVec2) -> f64 {
    let lines: Vec<usize> = picked.lines().iter().copied().collect();
    let points = picked.moved(draft);
    draft
        .offset_distance(&points, &lines, live / MM_PER_M)
        .map_or(0.0, |distance| distance * MM_PER_M)
}

/// A typed scale factor: a number greater than zero. A factor of 0 or less names no scale.
fn parse_factor(text: &str) -> Option<f64> {
    text.trim()
        .parse::<f64>()
        .ok()
        .filter(|value| value.is_finite() && *value > 0.0)
}

/// A typed density factor: a number greater than one. A factor of one or less asks for no
/// increase, so `section mesh density` refuses it too.
fn parse_density_factor(text: &str) -> Option<f64> {
    text.trim()
        .parse::<f64>()
        .ok()
        .filter(|value| value.is_finite() && *value > 1.0)
}

/// A typed density distance: a positive number of global target edge lengths - how far the
/// density an edit places reaches from the object it was placed on. Zero or less reaches nowhere,
/// so `section mesh density` refuses it too.
fn parse_density_distance(text: &str) -> Option<f64> {
    text.trim()
        .parse::<f64>()
        .ok()
        .filter(|value| value.is_finite() && *value > 0.0)
}

/// What a draft is worth as a section: its closed loops as the outline, the tessellation it
/// holds and the construction curves that guided it.
///
/// Both doors out of the editor take one of these - `section save` turns it into a section of
/// the model, `section user save` into a file of the user library - so the two can never store
/// a different outline or a different mesh.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct DraftProfile {
    /// The closed loops of the draft.
    pub(crate) geometry: Contours,
    /// The tessellation of the draft, its density edits detached from the draft objects.
    pub(crate) tessellation: Option<Tessellation>,
    /// The construction curves of the draft.
    pub(crate) construction: Vec<Edge>,
}

/// The part of the custom-section editor a draft edit changes, for the undo history: the draft
/// itself.
///
/// The fill and the tessellation are derived from the draft and deterministic, so an undo entry
/// keeps only the draft and [`SectionView::restore_draft`] rebuilds both from it - the stacks
/// never store a mesh of tens of thousands of vertices.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct DraftState {
    /// The draft: its points, lines, circles, tessellation settings and name.
    draft: SectionDraft,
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
    /// The section of the model the draft was opened from (`section edit`), `None` for a draft
    /// started with `section custom`. `section save` updates that section in place instead of
    /// adding another one, so every group bound to it follows the edit.
    source: Option<SectionId>,
    /// The draft as the project holds it: the state `section edit` loaded it in, or the state the
    /// last successful `section save` stored. `None` for a draft the project has never had - a
    /// fresh `section custom`. [`Self::unsaved`] compares the draft against it, so the close
    /// controls can warn before a draft still to be saved is thrown away.
    saved: Option<DraftState>,
    /// The canvas' camera.
    view: View2d,
    /// The creation tool in the user's hand; `None` is the **selection mode** - the editor's own
    /// select tool, which clicks, boxes and moves the draft's points and lines.
    tool_kind: Option<SectionTool>,
    /// The line in hand.
    tool: LineTool,
    /// The circle in hand and the construction method of the circle tool.
    circle: CircleTool,
    /// The arc in hand and the construction method of the arc tool.
    arc: ArcTool,
    /// The rectangle in hand and its first corner.
    rectangle: RectangleTool,
    /// The fillet or chamfer in hand, and the corner it makes.
    fillet: FilletTool,
    /// The warning the fillet tool raised, which the status bar shows until the next canvas
    /// action clears it.
    warning: Option<SectionWarning>,
    /// The points and lines of the draft the user picked.
    selection: SectionSelection,
    /// The object under the pointer while the editor is in selection mode.
    hover: SectionPick,
    /// The selection gesture in flight - the box the click armed, or the lasso being drawn.
    band: Option<SectionBand>,
    /// The move in flight, `None` while no point or line is being dragged.
    grab: Option<SectionMove>,
    /// The origin pick the context menu's `Move` armed, `None` while no origin is being picked.
    move_origin: Option<SectionOrigin>,
    /// The origin pick of the copy gesture (`section copy`), `None` while none is being picked.
    copy_origin: Option<SectionOrigin>,
    /// The modifier gesture in hand that reads a point and a dynamic field - rotate, scale or
    /// symmetry - `None` while none is in hand.
    modifier: Option<ModifierEdit>,
    /// What is parked in its *select items* step - a modifier, the construction toggle or the
    /// local-density gesture, armed while nothing was picked, waiting for `Enter` to confirm the
    /// pick before its own gesture or action starts (`section move|rotate|scale|symmetry|copy|
    /// erase`, `section construction on|off|toggle` and `section mesh density` with no pick).
    selecting_for: Option<SelectingFor>,
    /// The radius edit in hand, `None` while no circle or arc edge is being re-radiused.
    radius: Option<RadiusEdit>,
    /// The local-density gesture's factor step in hand, `None` while no `Factor` field is being
    /// asked for (`section mesh density` on a pick).
    density: Option<DensityEdit>,
    /// The circle or arc the right-click menu's `Radius` item would edit: what the click that
    /// opened the menu landed on, kept while the pointer travels to an item over the menu.
    menu_radius: Option<RadiusTarget>,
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
    /// The material the **closed loops** of the draft enclose, highlighted under the outline with
    /// the user's fill colour and transparency; refreshed on every edit, so it appears as soon as
    /// a contour closes and follows the geometry afterwards.
    fill: Option<SectionMesh>,
    /// Whether the section axes gizmo is drawn (`section axes`): the two principal axes of the
    /// closed contour at its centroid. Any edit of the draft puts it away, because the axes it
    /// describes no longer hold.
    axes: bool,
    /// The tessellation of the draft, derived from it: built as soon as a contour is closed and
    /// rebuilt by every outline edit, `None` while nothing is closed.
    tessellation: Option<Tessellation>,
    /// Whether the tessellation is painted under the outline (`section mesh show`).
    mesh_shown: bool,
    /// The construction method the mesh tool holds (`section tool mesh refine|node`).
    mesh_method: MeshMethod,
}

impl Default for SectionView {
    fn default() -> Self {
        Self {
            visible: false,
            pane: PaneSlot::Unmanaged,
            draft: None,
            source: None,
            saved: None,
            view: View2d::default(),
            tool_kind: Some(SectionTool::Line),
            tool: LineTool::default(),
            circle: CircleTool::new(CircleMethod::default()),
            arc: ArcTool::new(ArcMethod::default()),
            rectangle: RectangleTool::new(),
            fillet: FilletTool::new(FilletMethod::default()),
            warning: None,
            selection: SectionSelection::default(),
            hover: SectionPick::default(),
            band: None,
            grab: None,
            move_origin: None,
            copy_origin: None,
            modifier: None,
            selecting_for: None,
            radius: None,
            density: None,
            menu_radius: None,
            cursor: None,
            gizmo_hovered: None,
            flight: None,
            menu_open: false,
            fill: None,
            axes: false,
            tessellation: None,
            mesh_shown: true,
            mesh_method: MeshMethod::Refine,
        }
    }
}

impl SectionView {
    /// Whether a custom section is open - the `section line` verb needs one.
    pub(crate) fn has_draft(&self) -> bool {
        self.draft.is_some()
    }

    /// Whether the draft can be saved as a section: every chain is closed, no loose point and no
    /// junction is left - the check `section save` and `section user save` share
    /// ([`SectionDraft::loops`]). The save controls of the menu, the tab and the `Sections` pane
    /// are enabled by it.
    pub(crate) fn savable(&self) -> bool {
        self.draft
            .as_ref()
            .is_some_and(|draft| draft.loops().is_ok())
    }

    /// The section of the model the draft was opened from (`section edit`), `None` for a draft
    /// started with `section custom`.
    pub(crate) fn source(&self) -> Option<SectionId> {
        self.source
    }

    /// Whether the open draft holds work the project does not have: the draft differs from the
    /// state it was opened in (`section edit`) or last saved in (`section save`), or - for a
    /// draft the project never had - it holds anything at all. `section discard` asks before the
    /// editor closes while it is true; an empty draft, or one edited and undone back, is not
    /// unsaved work.
    pub(crate) fn unsaved(&self) -> bool {
        let Some(draft) = self.draft.as_ref() else {
            return false;
        };
        match &self.saved {
            Some(saved) => saved.draft != *draft,
            None => !draft.is_empty(),
        }
    }

    /// Records the draft as the project holds it - what a successful `section save` does, so the
    /// editor closes without a prompt afterwards.
    pub(crate) fn mark_saved(&mut self) {
        if self.draft.is_some() {
            self.saved = self.draft_state();
        }
    }

    /// Closes the custom-section editor and drops its draft (`section discard`): the tile
    /// workspace hides the pane (`visible` goes down) and every canvas transient goes with the
    /// draft. Answers the name of the draft it dropped when it held anything, so the console can
    /// name it, `None` for an empty one.
    pub(crate) fn close(&mut self) -> Option<String> {
        // `open` resets every transient of the canvas; with no draft after it the editor is
        // closed.
        let discarded = self.open(String::new());
        self.draft = None;
        self.visible = false;
        discarded
    }

    /// Whether the draft holds anything to act on - a point, a line or a circle. The modifier
    /// icons of the `Geometry` frame are enabled as soon as one object is drawn and inert on an
    /// empty draft, and no modifier arms on one.
    pub(crate) fn has_geometry(&self) -> bool {
        self.draft.as_ref().is_some_and(|draft| !draft.is_empty())
    }

    /// Whether the section editor is the **view in front**: the tile workspace gave it a pane, so
    /// its frames act, the canvas owns the pointer and the keys (`Esc`, `delete`), and the status
    /// bar reads its tool.
    pub(crate) fn is_front(&self) -> bool {
        matches!(self.pane, PaneSlot::At(_))
    }

    /// The name the editor tab carries, or `None` while no draft is open.
    pub(crate) fn title(&self) -> Option<&str> {
        self.draft.as_ref().map(SectionDraft::name)
    }

    /// Gives the draft another name (`section name <name>`, the `Rename` item of the editor tab's
    /// menu): the tab shows it and `section save` writes the section under it. Answers whether a
    /// draft was open; the name is made unique in the model before it gets here.
    pub(crate) fn rename_draft(&mut self, name: String) -> bool {
        match self.draft.as_mut() {
            Some(draft) => {
                draft.set_name(name);
                true
            }
            None => false,
        }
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
        // A fresh draft belongs to no section of the model until it is saved: `section save`
        // adds one instead of updating one. The project holds nothing of it yet.
        self.source = None;
        self.saved = None;
        self.view = View2d::default();
        // The line tool is the editor's own gesture, so a fresh draft opens with it in hand.
        self.tool_kind = Some(SectionTool::Line);
        self.tool = LineTool::default();
        self.circle.restart();
        self.fillet.restart();
        self.warning = None;
        self.selection = SectionSelection::default();
        self.hover = SectionPick::default();
        self.band = None;
        self.grab = None;
        self.move_origin = None;
        self.copy_origin = None;
        self.modifier = None;
        self.selecting_for = None;
        self.radius = None;
        self.density = None;
        self.menu_radius = None;
        self.cursor = None;
        self.gizmo_hovered = None;
        self.flight = None;
        self.menu_open = false;
        self.fill = None;
        self.axes = false;
        self.tessellation = None;
        self.mesh_shown = true;
        self.mesh_method = MeshMethod::Refine;
        discarded
    }

    /// Re-reads the fill mesh from the closed loops of the draft.
    ///
    /// The canvas highlights whatever the closed loops enclose, so this runs whenever the draft
    /// changed: the highlight appears the moment a contour closes and follows every later edit.
    fn refresh_fill(&mut self) {
        self.fill = self.draft.as_ref().and_then(SectionDraft::closed_material);
    }

    /// Re-reads the fill and the tessellation after an outline edit: both are derived from the
    /// draft, so they follow the closed loops - the fill highlight and the quality mesh appear the
    /// moment a contour closes and are rebuilt for every later edit (with the density edits pruned
    /// to the material). While nothing is closed there is neither: `mesh_from_draft` answers
    /// `NoArea`.
    fn refresh_outline(&mut self) {
        // The radius edit in hand names an index into the draft, which an outline edit may
        // renumber: it goes with the geometry it was asked on. The local-density `Factor` field
        // goes too: its pick describes the outline as it was.
        self.radius = None;
        self.density = None;
        self.refresh_fill();
        self.tessellation = self.mesh_from_draft().ok();
    }

    /// The tessellation of the closed loops of the draft with the settings the draft holds, or
    /// why it could not be built. The density edits attached to a draft object are put back onto
    /// the object as it stands now (they follow it while the outline is edited); the unattached
    /// ones that left the material are dropped.
    fn mesh_from_draft(&mut self) -> Result<Tessellation, TessellationError> {
        let Some(draft) = self.draft.as_mut() else {
            return Err(TessellationError::NoArea);
        };
        draft.reattach_density();
        let Some(regions) = draft.closed_regions() else {
            return Err(TessellationError::NoArea);
        };
        draft.tessellation_mut().prune(&regions);
        let constraints = draft.construction_edges();
        Tessellation::of(&regions, draft.tessellation(), &constraints)
    }

    /// Appends one line to the draft, in the section plane (SI metres).
    ///
    /// Both ends resolve to points of the draft - a line always starts and ends at one - and the
    /// line changes the outline, so the highlight and the axes gizmo no longer describe it. The
    /// draft's intersections are resolved afterwards ([`Self::resolve_intersections`]): a line
    /// crossing another gets a point where they meet and splits both, and a line through a point
    /// of the draft is cut at that point. Answers the splits the resolution made, in the order
    /// they were made, for the console.
    pub(crate) fn push_line(&mut self, start: DVec2, end: DVec2) -> Vec<Split> {
        let changed = match &mut self.draft {
            Some(draft) => draft.push_line(start, end).is_some(),
            None => false,
        };
        // Only a real line changes the outline: a zero-length one leaves the contour it did
        // before.
        if !changed {
            return Vec::new();
        }
        let splits = self.resolve_intersections();
        self.refresh_outline();
        // The axes gizmo describes the section as it was: an edit puts it away.
        self.axes = false;
        splits
    }

    /// Appends one **rectangle** to the draft, in the section plane (SI metres): the four straight
    /// edges joining the corners two opposite corners `first` and `second` span (`section
    /// rectangle …`).
    ///
    /// Every corner resolves to a point of the draft, like a line's; the rectangle is one outline
    /// edit - the intersections are resolved afterwards (a rectangle drawn across other edges cuts
    /// them and is cut by them, and an existing point on one of its sides splits that side), the
    /// highlight follows and the axes gizmo goes. Answers the splits the resolution made, for the
    /// console; a degenerate pair of opposite corners adds nothing.
    pub(crate) fn push_rectangle(&mut self, first: DVec2, second: DVec2) -> Vec<Split> {
        let changed = match &mut self.draft {
            Some(draft) => draft.push_rectangle(first, second),
            None => false,
        };
        if !changed {
            return Vec::new();
        }
        let splits = self.resolve_intersections();
        self.refresh_outline();
        self.axes = false;
        splits
    }

    /// Appends one **arc edge** to the draft, in the section plane (SI metres): the edge from
    /// `start` to `end` on the circle `arc` (`section arc …`).
    ///
    /// Both ends resolve to points of the draft, like a line's; the centre of the circle and the
    /// middle point of a three-point arc are not points of the draft. The outline edit is a
    /// line's: the intersections are resolved afterwards (the arc can cross a line, an arc or a
    /// circle, and a point on it splits it), the highlight follows and the axes gizmo goes.
    /// Answers the splits the resolution made, for the console.
    pub(crate) fn push_arc(&mut self, start: DVec2, end: DVec2, arc: DraftArc) -> Vec<Split> {
        let changed = match &mut self.draft {
            Some(draft) => draft.push_edge(start, end, Some(arc)).is_some(),
            None => false,
        };
        if !changed {
            return Vec::new();
        }
        let splits = self.resolve_intersections();
        self.refresh_outline();
        self.axes = false;
        splits
    }

    /// Resolves the intersections of the draft's edges - straight lines and the arcs of fillets -
    /// and of its circles after an outline edit ([`SectionDraft::resolve_intersections`]): a
    /// point that lies on an edge splits it, two edges that cross get a point where they meet and
    /// are split there, an edge crossing a circle is split at its circumference, a circle with two
    /// points or more on its circumference (the crossings, or points placed on it) is cut into
    /// arcs there, and two circles that cross are cut into arcs. Answers what was split, in the
    /// order it was split, for the console.
    ///
    /// A split renumbers the lines behind the one it cut, so the pick, the hover and a move's
    /// origin go with the edit - exactly as `remove` drops them: what was picked no longer names
    /// the same objects.
    fn resolve_intersections(&mut self) -> Vec<Split> {
        let Some(draft) = self.draft.as_mut() else {
            return Vec::new();
        };
        let splits = draft.resolve_intersections();
        if !splits.is_empty() {
            self.selection = SectionSelection::default();
            self.hover = SectionPick::default();
            self.move_origin = None;
            self.copy_origin = None;
            self.modifier = None;
            self.selecting_for = None;
        }
        splits
    }

    /// Appends one circle to the draft, in the section plane (SI metres).
    ///
    /// The circle's centre becomes a point of the draft (reused when one is already there), so it
    /// snaps, is picked and moves like any other point; like a line, a circle changes the outline,
    /// so the highlight follows it and the axes gizmo goes. The draft's intersections are resolved
    /// afterwards ([`Self::resolve_intersections`]): the circle cuts every line or arc it crosses
    /// at its circumference and is cut into arcs itself at two crossings or more, and a circle
    /// that crosses another cuts both into arcs. Answers the splits the resolution made, in the
    /// order they were made, for the console.
    pub(crate) fn push_circle(&mut self, center: DVec2, radius: f64) -> Vec<Split> {
        let changed = match &mut self.draft {
            Some(draft) => draft.push_circle(center, radius).is_some(),
            None => false,
        };
        if !changed {
            return Vec::new();
        }
        let splits = self.resolve_intersections();
        self.refresh_outline();
        // The axes gizmo describes the section as it was: an edit puts it away.
        self.axes = false;
        splits
    }

    /// The draft state an undo entry keeps: the draft as it stands; `None` while no draft is
    /// open.
    pub(crate) fn draft_state(&self) -> Option<DraftState> {
        self.draft.as_ref().map(|draft| DraftState {
            draft: draft.clone(),
        })
    }

    /// Puts the draft back on `state` - what `undo` and `redo` of a draft edit do: the outline
    /// and the tessellation settings as they were, the fill and the tessellation rebuilt from
    /// them. Answers whether a draft was open to restore into.
    ///
    /// Everything that describes the geometry as it was goes with the edit: the line, circle or
    /// fillet in hand, the hover, the selection gesture, a move in flight, the warning and the
    /// axes gizmo; the pick keeps only the points and lines the restored draft still holds. What
    /// the user chose to see - the camera, the tool in hand, the mesh's `Show` flag - is left
    /// untouched: an undo is not a change of the view.
    pub(crate) fn restore_draft(&mut self, state: &DraftState) -> bool {
        if self.draft.is_none() {
            return false;
        }
        self.draft = Some(state.draft.clone());
        self.cancel_line();
        self.selection.retain_within(
            state.draft.points().len(),
            state.draft.lines().len(),
            state.draft.circles().len(),
        );
        self.hover = SectionPick::default();
        self.band = None;
        self.grab = None;
        self.move_origin = None;
        self.copy_origin = None;
        self.modifier = None;
        self.selecting_for = None;
        self.radius = None;
        self.density = None;
        self.cursor = None;
        self.warning = None;
        // The fill and the mesh are derived and deterministic: rebuild them rather than storing
        // them in the history. `Tessellation::of` leaves the restored settings alone - the state
        // holds the very settings its mesh was built with.
        self.refresh_outline();
        self.axes = false;
        true
    }

    /// Drops the line, circle, arc or fillet corner in hand (the picks, the typed fields);
    /// answers whether there was anything to drop.
    pub(crate) fn cancel_line(&mut self) -> bool {
        let busy = self.tool.is_busy()
            || self.circle.is_busy()
            || self.arc.is_busy()
            || self.rectangle.is_busy()
            || self.fillet.is_busy();
        self.tool = LineTool::default();
        self.circle.restart();
        self.arc.restart();
        self.rectangle.restart();
        self.fillet.restart();
        busy
    }

    /// The creation tool in the user's hand, `None` while the editor is in selection mode.
    pub(crate) fn armed(&self) -> Option<SectionTool> {
        self.tool_kind
    }

    /// The construction method of the circle tool (`section tool circle …`).
    pub(crate) fn circle_method(&self) -> CircleMethod {
        self.circle.method
    }

    /// Chooses the circle tool's construction method, dropping any circle in hand when it changes.
    pub(crate) fn set_circle_method(&mut self, method: CircleMethod) {
        if self.circle.method != method {
            self.circle.set_method(method);
            // The crosshair belongs to the gesture that was dropped: it stands where the pointer
            // is next, never where the old circle left it.
            self.cursor = None;
        }
    }

    /// The corner the fillet tool makes (`section tool fillet …`).
    pub(crate) fn fillet_method(&self) -> FilletMethod {
        self.fillet.method
    }

    /// The construction method of the arc tool (`section tool arc …`).
    pub(crate) fn arc_method(&self) -> ArcMethod {
        self.arc.method
    }

    /// Chooses the arc tool's construction method, dropping any arc in hand when it changes.
    pub(crate) fn set_arc_method(&mut self, method: ArcMethod) {
        if self.arc.method != method {
            self.arc.set_method(method);
            // The crosshair belongs to the gesture that was dropped: it stands where the pointer
            // is next, never where the old arc left it.
            self.cursor = None;
        }
    }

    /// Chooses the fillet tool's corner, dropping any corner in hand when it changes; a corner
    /// already picked by the selection is taken again as the step in hand.
    pub(crate) fn set_fillet_method(&mut self, method: FilletMethod) {
        if self.fillet.method != method {
            // The corner the tool holds survives the swap: arming the tool cleared the pick that
            // seeded it, so it is the gesture's own two lines that are put back.
            let corner = self.fillet.corner();
            self.fillet.set_method(method);
            self.cursor = None;
            self.warning = None;
            if self.tool_kind == Some(SectionTool::Fillet) {
                match corner {
                    Some((first, second)) => self.fillet.arm(first, second),
                    None => self.seed_fillet(),
                }
            }
        }
    }

    /// Takes the two lines of the selection as the corner of the fillet tool in hand when they
    /// share a point: pressing `Fillet` or `Chamfer` on a picked corner goes straight to the size.
    fn seed_fillet(&mut self) {
        self.fillet.restart();
        let Some(draft) = self.draft.as_ref() else {
            return;
        };
        let picked: Vec<usize> = self.selection.lines().iter().copied().collect();
        let [first, second] = picked.as_slice() else {
            return;
        };
        if draft.shared_point(*first, *second).is_some() {
            self.fillet.arm(*first, *second);
        }
    }

    /// The warning the section editor raised for the status bar, if any.
    pub(crate) fn warning(&self) -> Option<SectionWarning> {
        self.warning
    }

    /// Rounds the corner the lines `first` and `second` make apart with `size` metres - a fillet
    /// arc or a chamfer's straight cut - and deletes the old corner point (`section fillet …`,
    /// `section chamfer …`).
    ///
    /// The edit belongs to the draft, so its answer is the draft's: the selection, the hover and
    /// the fillet gesture are dropped (the corner point's id is gone and the survivors are
    /// renumbered), and the fill and axes follow the outline. The draft's intersections are
    /// resolved afterwards - the shortened lines can land on another line, or the arc or cut can
    /// cross one - and the splits are answered for the console.
    ///
    /// # Errors
    ///
    /// [`CornerError`] when the two lines cannot make that corner; the draft is untouched then.
    pub(crate) fn round_corner(
        &mut self,
        first: usize,
        second: usize,
        size: f64,
        method: FilletMethod,
    ) -> Result<Vec<Split>, CornerError> {
        let Some(draft) = self.draft.as_mut() else {
            return Ok(Vec::new());
        };
        draft.round_corner(first, second, size, corner_kind(method))?;
        self.selection = SectionSelection::default();
        self.hover = SectionPick::default();
        self.fillet.restart();
        self.warning = None;
        let splits = self.resolve_intersections();
        self.refresh_outline();
        self.axes = false;
        Ok(splits)
    }

    /// Puts `tool` in the hand, or puts the tool down when it is `None` (`section tool … off`).
    ///
    /// The point or line in hand belongs to the tool that had it, so a change of tool drops it -
    /// exactly what arming one 3D tool does to the other. A **creation tool** also clears the
    /// selection: the pick belongs to the selection mode and the modifiers, and a tool that
    /// draws new geometry draws it without one (arming the fillet tool on two selected lines that
    /// share a point takes them as its corner first, so the corner in hand survives the clearing).
    /// Putting the tools down - `section tool select`, the modifiers' own arming - leaves the
    /// selection where it is.
    pub(crate) fn set_tool(&mut self, tool: Option<SectionTool>) {
        let changed = self.tool_kind != tool;
        if changed {
            self.cancel_line();
            // The crosshair belongs to the tool that held it: a new tool - or no tool at all -
            // stands where the pointer is, never where the old one was left.
            self.cursor = None;
            self.warning = None;
        }
        // The move's origin pick, the copy's, the other modifier gestures - the select step
        // included - the radius edit and the local-density gesture are gestures: putting a
        // creation tool in hand (or picking the select tool again) drops them.
        self.move_origin = None;
        self.copy_origin = None;
        self.modifier = None;
        self.selecting_for = None;
        self.radius = None;
        self.density = None;
        self.tool_kind = tool;
        if changed && tool == Some(SectionTool::Fillet) {
            self.seed_fillet();
        }
        // A creation tool draws new geometry: the pick the tool was armed over goes, the last
        // step of the fillet's own corner already taken above.
        if tool.is_some() {
            self.selection = SectionSelection::default();
        }
    }

    /// Arms the modifier gesture `modifier` on the draft's geometry: the crosshair asks for the
    /// point a move, a copy, a rotate or a scale starts from, or for the two points of a symmetry
    /// axis.
    ///
    /// The gesture is a selection gesture, so a creation tool in hand goes down - exactly as the
    /// 3D view's `model node move` puts its own tools down - and every other gesture in hand goes
    /// with it. With something picked the modifier acts on the pick at once; with **nothing
    /// picked** it parks in its *select items* step (`selecting_for`): the canvas keeps its pick
    /// mode and the modifier starts its own gesture as soon as `Enter` confirms the pick. An
    /// empty draft holds nothing to act on, so nothing is armed then.
    pub(crate) fn arm_modifier(&mut self, modifier: SectionModifier) {
        if !self.has_geometry() {
            return;
        }
        self.set_tool(None);
        self.band = None;
        self.grab = None;
        self.move_origin = None;
        self.copy_origin = None;
        self.modifier = None;
        self.radius = None;
        self.density = None;
        self.hover = SectionPick::default();
        self.cursor = None;
        // The erase gesture has no step of its own - the selection is what it removes - so it
        // always asks for the items first; every other modifier asks for them only while nothing
        // is picked.
        if modifier == SectionModifier::Erase || self.selection.is_empty() {
            self.selecting_for = Some(SelectingFor::Modifier(modifier));
            return;
        }
        self.begin_modifier(modifier);
    }

    /// Arms the **construction toggle's** *select items* step (`section construction
    /// on|off|toggle` with nothing picked): the canvas keeps its pick mode, shows the `Select
    /// items` prompt and `Enter` confirms the pick, queueing the action's own line again with the
    /// pick in place.
    ///
    /// Like a modifier gesture it puts a creation tool and every other gesture in hand down; an
    /// empty draft holds nothing to act on, so nothing is armed then.
    pub(crate) fn arm_construction(&mut self, action: ConstructionAction) {
        if !self.has_geometry() {
            return;
        }
        self.set_tool(None);
        self.band = None;
        self.grab = None;
        self.move_origin = None;
        self.copy_origin = None;
        self.modifier = None;
        self.radius = None;
        self.hover = SectionPick::default();
        self.density = None;
        self.cursor = None;
        self.selecting_for = Some(SelectingFor::Construction(action));
    }

    /// Puts the construction toggle's *select items* step down (`section construction cancel`,
    /// the line `Esc` queues); answers whether it was in hand. A modifier's select step is left
    /// alone.
    pub(crate) fn cancel_construction(&mut self) -> bool {
        if !matches!(self.selecting_for, Some(SelectingFor::Construction(_))) {
            return false;
        }
        self.selecting_for = None;
        self.cursor = None;
        self.band = None;
        self.hover = SectionPick::default();
        true
    }

    /// Whether the construction toggle is waiting for its *select items* step (`section
    /// construction on|off|toggle` armed with nothing picked).
    pub(crate) fn selecting_construction(&self) -> bool {
        matches!(self.selecting_for, Some(SelectingFor::Construction(_)))
    }

    /// Starts the first step of `modifier` - the point its crosshair asks for - on the geometry
    /// already picked. The erase gesture has no step of its own: its hand-over queues `delete`
    /// (see [`hand_over_modifier`]), so it never comes here with a pick.
    fn begin_modifier(&mut self, modifier: SectionModifier) {
        match modifier {
            SectionModifier::Move => self.move_origin = Some(SectionOrigin::default()),
            SectionModifier::Copy => self.copy_origin = Some(SectionOrigin::default()),
            SectionModifier::Rotate => {
                self.modifier = Some(ModifierEdit::Rotate(RotateEdit::new()));
            }
            SectionModifier::Scale => self.modifier = Some(ModifierEdit::Scale(ScaleEdit::new())),
            SectionModifier::Symmetry => {
                self.modifier = Some(ModifierEdit::Symmetry(SymmetryEdit::new()));
            }
            SectionModifier::Offset => {
                self.modifier = Some(ModifierEdit::Offset(OffsetEdit::new()));
            }
            SectionModifier::Erase => {}
        }
    }

    /// Puts the modifier gesture `modifier` down (`section <modifier> off`); answers whether one
    /// was in hand - its *select items* step included. A gesture that is not in hand is left
    /// alone: another modifier stays armed.
    pub(crate) fn cancel_modifier(&mut self, modifier: SectionModifier) -> bool {
        if self.modifier() != Some(modifier) {
            return false;
        }
        let origin = self.move_origin.take();
        let copy = self.copy_origin.take();
        let edit = self.modifier.take();
        let selecting = self.selecting_for.take();
        let grab = match self.grab.as_ref() {
            Some(running) if running.modifier() == modifier => self.grab.take(),
            _ => None,
        };
        let had = origin.is_some()
            || copy.is_some()
            || edit.is_some()
            || selecting.is_some()
            || grab.is_some();
        if had {
            self.cursor = None;
            self.band = None;
            self.hover = SectionPick::default();
        }
        had
    }

    /// The modifier gesture in hand, if any: what the `Geometry` frame lights and the status bar
    /// names (a move or a copy in flight and the select items step of any modifier included).
    pub(crate) fn modifier(&self) -> Option<SectionModifier> {
        if let Some(edit) = self.modifier.as_ref() {
            return Some(edit.modifier());
        }
        if let Some(running) = self.grab.as_ref() {
            return Some(running.modifier());
        }
        if self.copy_origin.is_some() {
            return Some(SectionModifier::Copy);
        }
        if self.move_origin.is_some() {
            return Some(SectionModifier::Move);
        }
        // The construction toggle's select items step is no modifier gesture: its icon and the
        // status bar name it on their own.
        match self.selecting_for {
            Some(SelectingFor::Modifier(modifier)) => Some(modifier),
            _ => None,
        }
    }

    /// Arms the radius edit of the circle or arc edge `target` (`section radius circle|line
    /// <id>`): the crosshair reads the radius from the circle's centre, the fillet's corner or
    /// the centre of the circle a circle segment runs on, and the `Radius` field shows it, for
    /// the user to type over or click.
    ///
    /// The radius edit is a gesture in the user's hand like the move's origin pick: a creation
    /// tool goes down, and the hover, the box and a move in flight go with the command. The
    /// selection stays.
    ///
    /// # Errors
    ///
    /// [`RadiusError::Missing`] when the draft holds no such circle or line or the draft is not
    /// open, [`RadiusError::NotAnArc`] for a straight line.
    pub(crate) fn arm_radius(&mut self, target: RadiusTarget) -> Result<(), RadiusError> {
        let draft = self.draft.as_ref().ok_or(RadiusError::Missing)?;
        if radius_anchor(draft, target).is_none() {
            let missing = match target {
                RadiusTarget::Circle(id) => draft.circles().get(id).is_none(),
                RadiusTarget::Line(id) => draft.lines().get(id).is_none(),
            };
            return Err(if missing {
                RadiusError::Missing
            } else {
                RadiusError::NotAnArc
            });
        }
        self.set_tool(None);
        self.band = None;
        self.grab = None;
        self.hover = SectionPick::default();
        self.cursor = None;
        self.density = None;
        self.radius = Some(RadiusEdit::new(target));
        Ok(())
    }

    /// Puts the radius edit down (`section radius off`, `Esc`); answers whether one was in hand.
    pub(crate) fn clear_radius(&mut self) -> bool {
        let had = self.radius.take().is_some();
        if had {
            self.cursor = None;
        }
        had
    }

    /// Whether a radius edit is in hand (`section radius circle|line <id>`).
    pub(crate) fn editing_radius(&self) -> bool {
        self.radius.is_some()
    }

    /// Arms the **local-density gesture's** *select items* step (`section mesh density` with
    /// nothing picked): the canvas keeps its pick mode, shows the `Select items` prompt and
    /// `Enter` confirms the pick, which opens the `Factor` field on it.
    ///
    /// Like a modifier gesture it puts a creation tool and every other gesture in hand down; an
    /// empty draft holds nothing to act on, so nothing is armed then.
    pub(crate) fn arm_density_selection(&mut self) {
        if !self.has_geometry() {
            return;
        }
        self.set_tool(None);
        self.band = None;
        self.grab = None;
        self.move_origin = None;
        self.copy_origin = None;
        self.modifier = None;
        self.radius = None;
        self.hover = SectionPick::default();
        self.density = None;
        self.cursor = None;
        self.selecting_for = Some(SelectingFor::Density);
    }

    /// Arms the **local-density gesture's** `Factor` field on the pick in hand (`section mesh
    /// density` with something picked): the crosshair asks how much denser the mesh becomes and
    /// then how far that density reaches, and the gesture ends as one
    /// `section mesh density <factor> <distance>` line.
    ///
    /// A pick holding nothing asks for the items first, exactly as the bare gesture does; an
    /// empty draft arms nothing.
    pub(crate) fn arm_density_factor(&mut self) {
        if !self.has_geometry() {
            return;
        }
        if self.selection.is_empty() {
            self.arm_density_selection();
            return;
        }
        self.set_tool(None);
        self.band = None;
        self.grab = None;
        self.move_origin = None;
        self.copy_origin = None;
        self.modifier = None;
        self.radius = None;
        self.hover = SectionPick::default();
        self.cursor = None;
        self.selecting_for = None;
        self.density = Some(DensityEdit::new());
    }

    /// Puts the local-density gesture down - its *select items* step or its `Factor` field
    /// (`section mesh density off`, the line `Esc` queues); answers whether it was in hand.
    pub(crate) fn cancel_density(&mut self) -> bool {
        let selecting = matches!(self.selecting_for, Some(SelectingFor::Density));
        let editing = self.density.take().is_some();
        if selecting {
            self.selecting_for = None;
            self.band = None;
            self.hover = SectionPick::default();
        }
        if selecting || editing {
            self.cursor = None;
        }
        selecting || editing
    }

    /// Whether the local-density gesture is in hand - its *select items* step or its `Factor`
    /// field (`section mesh density`).
    pub(crate) fn densifying(&self) -> bool {
        matches!(self.selecting_for, Some(SelectingFor::Density)) || self.density.is_some()
    }

    /// Densifies the mesh along the picked objects by `factor`, reaching `distance` global target
    /// edge lengths away (`section mesh density <factor> [<distance>]`): every picked point
    /// anchors a size site, every picked line (straight or arc edge) and every picked circle - as
    /// its two half-turn arcs - becomes a density curve at `size / factor`, ramping back to the
    /// global target edge length over that distance. The density edits that left
    /// the material are dropped first and the mesh is rebuilt around the new ones; the gesture in
    /// hand ends on the edit. Answers the summary of the rebuilt mesh.
    ///
    /// # Errors
    ///
    /// [`TessellationError`] when no contour is closed, or when the mesh the density asks for is
    /// too dense.
    pub(crate) fn densify_selection(
        &mut self,
        factor: f64,
        distance: f64,
    ) -> Result<TessellationSummary, TessellationError> {
        self.cancel_density();
        let picked = self.selection.clone();
        let Some(draft) = self.draft.as_mut() else {
            return Err(TessellationError::NoArea);
        };
        let Some(regions) = draft.closed_regions() else {
            return Err(TessellationError::NoArea);
        };
        draft.tessellation_mut().prune(&regions);
        // Every edit is attached to the object it was placed on, so it follows that object when
        // the outline is edited (moved, rotated, re-radiused ...).
        let points: Vec<(DVec2, Option<DensityTarget>)> = picked
            .points()
            .iter()
            .filter_map(|id| {
                draft
                    .points()
                    .get(*id)
                    .map(|at| (*at, Some(DensityTarget::Point(*id))))
            })
            .collect();
        let mut edges: Vec<(Edge, Option<DensityTarget>)> = Vec::new();
        for id in picked.lines() {
            let Some(line) = draft.lines().get(*id) else {
                continue;
            };
            edges.push((draft.line_edge(*line), Some(DensityTarget::Line(*id))));
        }
        for id in picked.circles() {
            let Some(circle) = draft.circles().get(*id) else {
                continue;
            };
            let center = draft.circle_center(*circle);
            let right = center + DVec2::new(circle.radius, 0.0);
            let left = center - DVec2::new(circle.radius, 0.0);
            let upper = Edge::arc(right, left, center, circle.radius, true);
            let lower = Edge::arc(left, right, center, circle.radius, true);
            let target = |half| Some(DensityTarget::Circle { id: *id, half });
            edges.push((upper, target(0)));
            edges.push((lower, target(1)));
        }
        draft
            .tessellation_mut()
            .densify(&points, &edges, factor, distance);
        self.rebuild_mesh()
    }

    /// The line `Esc` queues to put down what the editor holds in its hand: `section radius off`
    /// for an armed radius edit, `section mesh density off` for the local-density gesture - its
    /// *select items* step or its `Factor` field - `section <modifier> off` for a modifier
    /// gesture - its *select items* step included - otherwise the creation tool's own
    /// `section tool … off`. With **nothing in hand** the selection goes next: `section select
    /// clear` while something is picked - the twin of the 3D view's `select clear` - and `None` in
    /// an empty selection mode (and while a move or a copy is in flight, which
    /// [`Self::cancel_gesture`] drops without a command).
    pub(crate) fn escape_command(&self) -> Option<String> {
        if self.radius.is_some() {
            return Some(SECTION_RADIUS_OFF.to_owned());
        }
        if self.density.is_some() {
            return Some(SECTION_MESH_DENSITY_OFF.to_owned());
        }
        if let Some(pending) = self.selecting_for {
            return Some(match pending {
                SelectingFor::Modifier(modifier) => modifier.off_command(),
                SelectingFor::Construction(_) => SECTION_CONSTRUCTION_CANCEL.to_owned(),
                SelectingFor::Density => SECTION_MESH_DENSITY_OFF.to_owned(),
            });
        }
        if let Some(modifier) = self.modifier.as_ref().map(ModifierEdit::modifier) {
            return Some(modifier.off_command());
        }
        if let Some(tool) = self.armed() {
            return Some(tool.off_command());
        }
        // A move or a copy in flight is a gesture, not a tool: [`Self::cancel_gesture`] drops it
        // without a command, so the selection underneath it is never cleared by the same `Esc`.
        if self.move_origin.is_some() || self.copy_origin.is_some() || self.grab.is_some() {
            return None;
        }
        (!self.selection.is_empty()).then(|| SECTION_CLEAR_SELECTION.to_owned())
    }

    /// Sets the radius of the circle or arc edge `target` (`section radius circle|line <id>
    /// <radius>`), in the section plane (SI metres): a circle keeps its centre, a fillet arc is
    /// **re-filleted** - both of its ends move along their lines to the new tangent points, so
    /// the arc takes the radius it is given the way the fillet tool would make it - and any
    /// other arc edge, a **circle segment**, is scaled about its centre: both ends move along
    /// their rays from it, so the arc keeps its **start and end angles**. The edit is an outline
    /// edit - the radius edit in hand drops, the draft's intersections are resolved (the new
    /// curve can cross a line, an arc or a circle), the highlight follows and the axes gizmo
    /// goes. Answers the splits the resolution made, for the console.
    ///
    /// # Errors
    ///
    /// [`RadiusError`]: `Missing` when the draft holds no such circle or arc edge, `NotAnArc`
    /// for a straight line, `NotPositive`, `NoCorner` and `TooLarge` when the radius does not
    /// fit the fillet's two lines. The draft is untouched then.
    pub(crate) fn set_radius(
        &mut self,
        target: RadiusTarget,
        radius: f64,
    ) -> Result<Vec<Split>, RadiusError> {
        let changed = match &mut self.draft {
            Some(draft) => match target {
                RadiusTarget::Circle(id) => draft.set_circle_radius(id, radius)?,
                RadiusTarget::Line(id) => draft.set_arc_radius(id, radius)?,
            },
            None => return Err(RadiusError::Missing),
        };
        if !changed {
            return Ok(Vec::new());
        }
        let splits = self.resolve_intersections();
        self.refresh_outline();
        self.axes = false;
        Ok(splits)
    }

    /// Moves one **handle** of the arc edge `line` to `at` (`section arc line <id> middle|center
    /// <y> <z>`), in the section plane (SI metres): the middle handle refits the edge through
    /// its two ends and `at`, the centre handle translates the whole circle. The edit is an
    /// outline edit - the radius edit in hand drops, the draft's intersections are resolved (the
    /// moved curve can cross another edge), the highlight follows and the axes gizmo goes.
    /// Answers the splits the resolution made, for the console.
    ///
    /// # Errors
    ///
    /// [`ArcHandleError`]: `Missing` when the draft holds no such line, `NotAnArc` for a straight
    /// line. The draft is untouched then.
    pub(crate) fn set_arc_handle(
        &mut self,
        line: usize,
        handle: ArcHandle,
        at: DVec2,
    ) -> Result<Vec<Split>, ArcHandleError> {
        let changed = match &mut self.draft {
            Some(draft) => draft.set_arc_handle(line, handle, at)?,
            None => return Err(ArcHandleError::Missing),
        };
        if !changed {
            return Ok(Vec::new());
        }
        self.radius = None;
        let splits = self.resolve_intersections();
        self.refresh_outline();
        self.axes = false;
        Ok(splits)
    }

    /// The points and lines of the draft the user picked.
    pub(crate) fn selection(&self) -> &SectionSelection {
        &self.selection
    }

    /// Replaces the picked points, lines and circles (`section select`).
    pub(crate) fn set_selection(
        &mut self,
        points: BTreeSet<usize>,
        lines: BTreeSet<usize>,
        circles: BTreeSet<usize>,
    ) {
        self.selection.replace(points, lines, circles);
        // A gesture acts on the pick: clearing the selection drops the origin picks and every
        // modifier gesture that reads one. The *select items* step of a modifier is kept - that
        // is the very state in which nothing is picked yet.
        if self.selection.is_empty() {
            self.move_origin = None;
            self.copy_origin = None;
            self.modifier = None;
        }
    }

    /// How many points the draft holds.
    pub(crate) fn point_count(&self) -> usize {
        self.draft.as_ref().map_or(0, |draft| draft.points().len())
    }

    /// How many lines the draft holds.
    pub(crate) fn line_count(&self) -> usize {
        self.draft.as_ref().map_or(0, |draft| draft.lines().len())
    }

    /// How many circles the draft holds.
    pub(crate) fn circle_count(&self) -> usize {
        self.draft.as_ref().map_or(0, |draft| draft.circles().len())
    }

    /// Whether each line of the draft is a construction object, in draft order.
    pub(crate) fn construction_lines(&self) -> Vec<bool> {
        self.draft
            .as_ref()
            .map(|draft| draft.lines().iter().map(|line| line.construction).collect())
            .unwrap_or_default()
    }

    /// Whether each circle of the draft is a construction object, in draft order.
    pub(crate) fn construction_circles(&self) -> Vec<bool> {
        self.draft
            .as_ref()
            .map(|draft| {
                draft
                    .circles()
                    .iter()
                    .map(|circle| circle.construction)
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Whether the pick holds a line or a circle and every picked line and circle is a
    /// construction object - what the construction toggle icon reads as lit.
    pub(crate) fn pick_is_construction(&self) -> bool {
        let Some(draft) = self.draft.as_ref() else {
            return false;
        };
        let lines = self.selection.lines();
        let circles = self.selection.circles();
        if lines.is_empty() && circles.is_empty() {
            return false;
        }
        lines
            .iter()
            .all(|id| draft.lines().get(*id).is_some_and(|line| line.construction))
            && circles.iter().all(|id| {
                draft
                    .circles()
                    .get(*id)
                    .is_some_and(|circle| circle.construction)
            })
    }

    /// Marks the lines `lines` and the circles `circles` of the draft as construction objects
    /// (`construction`) or contour objects; answers whether anything changed
    /// (`section construction [on|off|toggle]`).
    ///
    /// The contour never reads a construction object, so the outline, its fill and its properties
    /// stay exactly as they were; a tessellation already shown is rebuilt for the new constraint
    /// set, and the axes gizmo goes as on every edit.
    pub(crate) fn set_construction(
        &mut self,
        lines: &BTreeSet<usize>,
        circles: &BTreeSet<usize>,
        construction: bool,
    ) -> bool {
        let lines: Vec<usize> = lines.iter().copied().collect();
        let circles: Vec<usize> = circles.iter().copied().collect();
        let changed = match &mut self.draft {
            Some(draft) => draft.set_construction(&lines, &circles, construction),
            None => false,
        };
        if changed {
            self.refresh_outline();
            self.axes = false;
        }
        changed
    }

    /// The lines that are arc edges (fillets and circle segments), as indices into the draft's
    /// lines.
    pub(crate) fn arc_lines(&self) -> Vec<usize> {
        let Some(draft) = self.draft.as_ref() else {
            return Vec::new();
        };
        draft
            .lines()
            .iter()
            .enumerate()
            .filter(|(_, line)| line.arc.is_some())
            .map(|(index, _)| index)
            .collect()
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
    /// outline the user is building, so a point that changed it refreshes the highlight - a loose
    /// point alone makes `section save` refuse the contour. A point placed **on a line** splits
    /// that line in two with the new point in the middle ([`Self::resolve_intersections`]);
    /// the splits are answered for the console.
    pub(crate) fn push_point(&mut self, at: DVec2) -> Vec<Split> {
        let changed = match &mut self.draft {
            Some(draft) => {
                let before = draft.points().len();
                draft.push_point(at);
                draft.points().len() != before
            }
            None => false,
        };
        if !changed {
            return Vec::new();
        }
        let splits = self.resolve_intersections();
        self.refresh_outline();
        self.axes = false;
        splits
    }

    /// Translates `points` of the draft by `by`, in the section plane (SI metres).
    ///
    /// A move can make lines meet: the draft's intersections are resolved afterwards
    /// ([`Self::resolve_intersections`]), so a line dragged across another gets a point at the
    /// crossing and a point dragged onto a line splits it, exactly as a drawn line does. Answers
    /// the splits the resolution made, for the console.
    pub(crate) fn move_points(&mut self, points: &[usize], by: DVec2) -> Vec<Split> {
        let changed = match &mut self.draft {
            Some(draft) => draft.move_points(points, by),
            None => false,
        };
        if !changed {
            return Vec::new();
        }
        let splits = self.resolve_intersections();
        self.refresh_outline();
        self.axes = false;
        splits
    }

    /// Turns `points` of the draft about `about` by `angle` radians, in the section plane (SI
    /// metres) (`section rotate <cy> <cz> <angle>`); answers the splits the resolution made.
    ///
    /// Every picked point turns, both ends of every picked line with it; an arc edge turns
    /// rigidly when both its ends turn and is refitted through its old midpoint when one does;
    /// a circle centred on a picked point turns about `about` with its radius kept. The draft's
    /// intersections are resolved afterwards, like every outline edit.
    pub(crate) fn rotate_points(
        &mut self,
        points: &[usize],
        about: DVec2,
        angle: f64,
    ) -> Vec<Split> {
        self.transform_points(points, &PlaneTransform::rotate(about, angle))
    }

    /// Scales `points` of the draft about `about` by `factor`, in the section plane (SI metres)
    /// (`section scale <by> <bz> <factor>`); answers the splits the resolution made.
    ///
    /// A circle centred on a scaled point takes the factor on its radius too, and an arc edge
    /// whose both ends scale takes it on its own radius.
    pub(crate) fn scale_points(
        &mut self,
        points: &[usize],
        about: DVec2,
        factor: f64,
    ) -> Vec<Split> {
        self.transform_points(points, &PlaneTransform::scale(about, factor))
    }

    /// Adds a **mirrored copy** of the picked points and lines across the axis through `axis[0]`
    /// and `axis[1]` (`section symmetry <y1> <z1> <y2> <z2>`), in the section plane (SI metres);
    /// answers the splits the resolution made. The originals stay where they are.
    pub(crate) fn mirror_points(
        &mut self,
        points: &[usize],
        lines: &[usize],
        axis: [DVec2; 2],
    ) -> Vec<Split> {
        self.copy_geometry(points, lines, &PlaneTransform::mirror(axis[0], axis[1]))
    }

    /// Adds a **translated copy** of the picked points and lines at `by` (`section copy by <dy>
    /// <dz>`), in the section plane (SI metres); answers the splits the resolution made. The
    /// originals stay where they are.
    pub(crate) fn copy_points(
        &mut self,
        points: &[usize],
        lines: &[usize],
        by: DVec2,
    ) -> Vec<Split> {
        self.copy_geometry(points, lines, &PlaneTransform::translation(by))
    }

    /// Adds an **offset copy** of the picked points and lines at `distance`
    /// (`section offset <distance>`), in the section plane (SI metres, negative on the inner
    /// side); answers the splits the resolution made. The originals stay where they are.
    ///
    /// # Errors
    ///
    /// The errors of [`SectionDraft::offset_plan`] - nothing to offset, lines that branch, an
    /// edge the distance would collapse or a corner its offset curves no longer meet - with the
    /// draft left exactly as it was.
    pub(crate) fn offset_points(
        &mut self,
        points: &[usize],
        lines: &[usize],
        distance: f64,
    ) -> Result<Vec<Split>, OffsetError> {
        let changed = match &mut self.draft {
            Some(draft) => draft.offset_points(points, lines, distance)?,
            None => return Ok(Vec::new()),
        };
        if !changed {
            return Ok(Vec::new());
        }
        let splits = self.resolve_intersections();
        self.refresh_outline();
        self.axes = false;
        Ok(splits)
    }

    /// Applies a similarity transform to `points` of the draft - the twin of
    /// [`Self::move_points`] for a rotate or a scale.
    fn transform_points(&mut self, points: &[usize], transform: &PlaneTransform) -> Vec<Split> {
        let changed = match &mut self.draft {
            Some(draft) => draft.transform_points(points, transform),
            None => false,
        };
        if !changed {
            return Vec::new();
        }
        let splits = self.resolve_intersections();
        self.refresh_outline();
        self.axes = false;
        splits
    }

    /// Adds the copy of the picked points and lines under `transform` - the twin of
    /// [`Self::move_points`] for the copy modifiers (`section symmetry`, `section copy by`).
    fn copy_geometry(
        &mut self,
        points: &[usize],
        lines: &[usize],
        transform: &PlaneTransform,
    ) -> Vec<Split> {
        let changed = match &mut self.draft {
            Some(draft) => draft.copy_points(points, lines, transform),
            None => false,
        };
        if !changed {
            return Vec::new();
        }
        let splits = self.resolve_intersections();
        self.refresh_outline();
        self.axes = false;
        splits
    }

    /// Translates the whole draft so the centroid (CoG) of its closed contour lands on the origin
    /// (`section center cog`); answers the offset applied, or `None` while the centroid is on the
    /// origin already (or while no closed contour encloses an area).
    ///
    /// A **rigid translation**: every point travels by the same offset, so nothing turns - the
    /// shape, its moments and the direction of its principal axes are exactly what they were - and
    /// the tessellation's density edits travel with it, so a mesh already shown stays registered on
    /// the outline. Any edit of the draft puts the axes gizmo away, because it describes the
    /// section as it was.
    pub(crate) fn center_on_centroid(&mut self) -> Option<DVec2> {
        let centroid = self.report()?.measurements?.centroid();
        if centroid.length() <= CENTRED_TOLERANCE {
            return None;
        }
        let by = -centroid;
        let changed = match &mut self.draft {
            Some(draft) => draft.translate(by),
            None => false,
        };
        if changed {
            self.refresh_outline();
            self.axes = false;
        }
        changed.then_some(by)
    }

    /// Removes the points `points`, the lines `lines` and the circles `circles` (draft indices)
    /// from the draft (`delete` while the editor is in front).
    ///
    /// A removed point takes the lines through it and the circles centred on it (the draft has no
    /// line without its ends); a picked circle goes without its centre point, like a picked line
    /// without its ends. The survivors are renumbered, so the pick is cleared - what was picked no
    /// longer names the same objects. The fill and the axes gizmo describe the draft as it was, so
    /// they follow the edit: the fill is refreshed and the gizmo put away.
    pub(crate) fn remove(
        &mut self,
        points: &BTreeSet<usize>,
        lines: &BTreeSet<usize>,
        circles: &BTreeSet<usize>,
    ) {
        let changed = match &mut self.draft {
            Some(draft) => draft.remove(points, lines, circles),
            None => false,
        };
        if changed {
            self.selection = SectionSelection::default();
            self.hover = SectionPick::default();
            self.move_origin = None;
            self.copy_origin = None;
            self.modifier = None;
            self.selecting_for = None;
            self.refresh_outline();
            self.axes = false;
        }
    }

    /// The object under the pointer, for the tests.
    #[cfg(test)]
    pub(crate) fn hover(&self) -> SectionPick {
        self.hover
    }

    /// Whether a point or line is being dragged - or the move's or the copy's origin is being
    /// picked: the editor's `Moving`.
    pub(crate) fn moving(&self) -> bool {
        self.grab.is_some() || self.move_origin.is_some() || self.copy_origin.is_some()
    }

    /// Drops the move in flight; answers whether there was one.
    fn cancel_grab(&mut self) -> bool {
        self.grab.take().is_some()
    }

    /// Drops the selection gesture in flight - the origin pick first, then the move or the copy,
    /// then the box; answers whether there was one. A gesture never touched the draft, so nothing
    /// is queued for it.
    pub(crate) fn cancel_gesture(&mut self) -> bool {
        let picking = self.move_origin.take().is_some() | self.copy_origin.take().is_some();
        let grabbed = self.cancel_grab();
        let banded = self.band.take().is_some();
        picking || grabbed || banded
    }

    /// The move in flight, for the tests.
    #[cfg(test)]
    pub(crate) fn grab_ref(&self) -> Option<&SectionMove> {
        self.grab.as_ref()
    }

    /// Whether the move's origin pick is armed, for the tests.
    #[cfg(test)]
    pub(crate) fn origin_armed(&self) -> bool {
        self.move_origin.is_some()
    }

    /// Whether a modifier's own point-and-field gesture is in hand - rather than its *select
    /// items* step - for the tests.
    #[cfg(test)]
    pub(crate) fn edit_armed(&self) -> bool {
        self.modifier.is_some()
    }

    /// Whether the gesture in hand holds a point `snap ortho` can run its axis through.
    ///
    /// The ortho lock is the Y or Z axis through the point the step in hand measures from, so
    /// only a step that stands on one reads it: a creation tool's point once it stands (the
    /// line's chain, a circle's or an arc's point pick), the centre a rotation or the base a
    /// scale reads once taken, the symmetry's first axis point, the corner a fillet's size step
    /// reads, the grabbed point of a move or a copy in flight, and the centre a radius edit
    /// measures from. A gesture with no point in hand reads no axis: the point tool, the mesh
    /// tools, the offset's distance, an erase, an origin pick - and the rectangle, whose second
    /// corner is an opposite corner that an axis through the first would collapse to nothing.
    fn axis_lock(&self) -> bool {
        match self.tool_kind {
            // The point tool places one point per click and holds none: no axis to run through.
            Some(SectionTool::Point) => false,
            Some(SectionTool::Line) => self.tool.mode_origin().is_some(),
            Some(SectionTool::Rectangle) => false,
            Some(SectionTool::Circle) => self.circle.pick.mode_origin().is_some(),
            Some(SectionTool::Arc) => self.arc.pick.mode_origin().is_some(),
            Some(SectionTool::Fillet) => self
                .fillet
                .corner()
                .and_then(|(first, second)| self.draft.as_ref()?.shared_point(first, second))
                .is_some(),
            Some(SectionTool::Mesh) => false,
            None => match self.modifier.as_ref() {
                Some(ModifierEdit::Symmetry(symmetry)) => symmetry.first.is_some(),
                Some(ModifierEdit::Rotate(rotate)) => rotate.center.is_some(),
                Some(ModifierEdit::Scale(scale)) => scale.base.is_some(),
                Some(ModifierEdit::Offset(_)) => false,
                // A move or a copy in flight runs its axis through the point it grabbed.
                None => {
                    self.grab.is_some()
                        || self.radius.as_ref().is_some_and(|edit| {
                            self.draft
                                .as_ref()
                                .is_some_and(|draft| radius_anchor(draft, edit.target).is_some())
                        })
                }
            },
        }
    }

    /// What `section close` would add to the drawn contour, or why there is none.
    pub(crate) fn closing_line(&self) -> Option<ContourClose> {
        self.draft.as_ref().map(SectionDraft::closing_line)
    }

    /// Appends the edge that closes the contour and ends the chain the user was drawing, so the
    /// next click starts a new one instead of chording the closed outline. Answers the splits
    /// resolving the draft's intersections made, like [`Self::push_line`].
    pub(crate) fn close_contour(&mut self, start: DVec2, end: DVec2) -> Vec<Split> {
        let splits = self.push_line(start, end);
        self.tool.first = None;
        self.tool.restart_fields();
        splits
    }

    /// Whether the canvas paints the tessellation (`section mesh show`).
    pub(crate) fn mesh_shown(&self) -> bool {
        self.mesh_shown
    }

    /// Shows or hides the tessellation (`section mesh show`).
    pub(crate) fn set_mesh_shown(&mut self, on: bool) {
        self.mesh_shown = on;
    }

    /// The tessellation the draft holds, or `None` while no mesh was built.
    pub(crate) fn tessellation(&self) -> Option<&Tessellation> {
        self.tessellation.as_ref()
    }

    /// The construction method the mesh tool holds (`section tool mesh refine|node`).
    pub(crate) fn mesh_method(&self) -> MeshMethod {
        self.mesh_method
    }

    /// Sets the mesh tool's method (`section tool mesh refine|node`): the crosshair belongs to
    /// the method it was aimed with, so a change clears it.
    pub(crate) fn set_mesh_method(&mut self, method: MeshMethod) {
        if self.mesh_method != method {
            self.cursor = None;
        }
        self.mesh_method = method;
    }

    /// The global target edge length of the draft, in metres.
    pub(crate) fn mesh_size(&self) -> f64 {
        self.draft
            .as_ref()
            .map_or(crate::model::DEFAULT_MESH_SIZE, |draft| {
                draft.tessellation().size
            })
    }

    /// The summary of the tessellation, `None` while no mesh exists.
    pub(crate) fn mesh_summary(&self) -> Option<TessellationSummary> {
        self.tessellation.as_ref().map(Tessellation::summary)
    }

    /// Builds the tessellation of the closed contour of the draft (`section mesh generate`) and
    /// answers its summary. The mesh is painted again from that moment on.
    ///
    /// The mesh itself is derived from the draft - [`Self::refresh_outline`] builds it the moment
    /// a contour closes and rebuilds it for every edit - so this only rebuilds it on demand, shows
    /// it again and answers its summary.
    ///
    /// # Errors
    ///
    /// [`TessellationError`] when no contour is closed, the contour cannot be meshed, or the
    /// requested density is too fine.
    pub(crate) fn generate_mesh(&mut self) -> Result<TessellationSummary, TessellationError> {
        let summary = self.rebuild_mesh()?;
        self.mesh_shown = true;
        Ok(summary)
    }

    /// Rebuilds the tessellation of the closed contour of the draft and answers its summary,
    /// leaving the `Show` flag alone: the density edits follow the draft, they do not choose what
    /// the canvas paints.
    ///
    /// # Errors
    ///
    /// [`TessellationError`] when no contour is closed, the contour cannot be meshed, or the
    /// requested density is too fine.
    fn rebuild_mesh(&mut self) -> Result<TessellationSummary, TessellationError> {
        match self.mesh_from_draft() {
            Ok(mesh) => {
                let summary = mesh.summary();
                self.tessellation = Some(mesh);
                Ok(summary)
            }
            Err(error) => {
                // A mesh the edit can no longer hold describes the section as it was: it goes.
                self.tessellation = None;
                Err(error)
            }
        }
    }

    /// Sets the global target edge length (`section mesh size`), in metres. The tessellation of
    /// the closed contour is rebuilt with it; answers its summary, or `None` while no contour is
    /// closed.
    ///
    /// # Errors
    ///
    /// [`TessellationError`] when the rebuild fails (a mesh now too dense).
    pub(crate) fn set_mesh_size(
        &mut self,
        size: f64,
    ) -> Result<Option<TessellationSummary>, TessellationError> {
        let Some(draft) = self.draft.as_mut() else {
            return Ok(None);
        };
        draft.tessellation_mut().set_size(size);
        match self.rebuild_mesh() {
            Ok(summary) => Ok(Some(summary)),
            // Nothing is closed: the size is taken, there is no contour to mesh yet.
            Err(TessellationError::NoArea) => Ok(None),
            Err(error) => Err(error),
        }
    }

    /// Increases the density at the mesh node nearest `at` (`section mesh refine node`), in the
    /// section plane (SI metres): the node stays in the mesh and the target edge length around
    /// it shrinks. Answers the summary of the rebuilt mesh.
    ///
    /// # Errors
    ///
    /// [`TessellationError::NoNode`] while no mesh exists or no node is near `at`, and whatever
    /// the generator refuses (a mesh now too dense).
    pub(crate) fn refine_mesh_node(
        &mut self,
        at: DVec2,
        size: Option<f64>,
    ) -> Result<TessellationSummary, TessellationError> {
        let tolerance = self
            .draft
            .as_ref()
            .map_or(0.0, |draft| draft.tessellation().size_at(at));
        if tolerance <= 0.0 {
            return Err(TessellationError::NoNode);
        }
        let node = {
            let Some(mesh) = self.tessellation.as_ref() else {
                return Err(TessellationError::NoNode);
            };
            mesh.vertices
                .iter()
                .copied()
                .min_by(|a, b| a.distance(at).total_cmp(&b.distance(at)))
                .filter(|node| node.distance(at) <= tolerance)
        };
        let Some(node) = node else {
            return Err(TessellationError::NoNode);
        };
        let Some(draft) = self.draft.as_mut() else {
            return Err(TessellationError::NoNode);
        };
        draft.tessellation_mut().refine_node(node, size);
        self.rebuild_mesh()
    }

    /// Adds a mesh node at `at` (`section mesh add node`), in the section plane (SI metres): the
    /// point has to lie in the material of the closed contour, and becomes a forced vertex with
    /// its own density site. Answers the summary of the rebuilt mesh.
    ///
    /// # Errors
    ///
    /// [`TessellationError::OutsideMaterial`] when the point is not in the material, and whatever
    /// the generator refuses.
    pub(crate) fn add_mesh_node(
        &mut self,
        at: DVec2,
        size: Option<f64>,
    ) -> Result<TessellationSummary, TessellationError> {
        let Some(draft) = self.draft.as_mut() else {
            return Err(TessellationError::OutsideMaterial);
        };
        let Some(regions) = draft.closed_regions() else {
            return Err(TessellationError::OutsideMaterial);
        };
        if !regions.contains(at) {
            return Err(TessellationError::OutsideMaterial);
        }
        draft.tessellation_mut().prune(&regions);
        draft.tessellation_mut().add_node(at, size);
        self.rebuild_mesh()
    }

    /// What the open draft is worth as a section: its closed loops, the tessellation it holds and
    /// the construction curves that guided it. `section save` and `section user save` both store
    /// this one payload.
    ///
    /// # Errors
    ///
    /// [`SectionError`] when the draft is not a closed contour - an open chain, a loose point, a
    /// junction.
    pub(crate) fn draft_profile(&self) -> Result<DraftProfile, SectionError> {
        let Some(draft) = self.draft.as_ref() else {
            return Err(SectionError::Draft(DraftError::Nothing));
        };
        let geometry = Contours::of(draft.section_loops()?);
        // A section keeps its density as geometry alone: the objects an edit follows in this draft
        // mean nothing to a draft opened from the saved section later on.
        let mut tessellation = self.tessellation.clone();
        if let Some(mesh) = tessellation.as_mut() {
            mesh.settings.detach_density();
        }
        Ok(DraftProfile {
            geometry,
            tessellation,
            construction: draft.construction_edges(),
        })
    }

    /// The section the open draft describes: its closed loops as the outline and the tessellation
    /// it holds (`section save`). The section takes `id` and `name` (already made unique in the
    /// model by the command).
    ///
    /// # Errors
    ///
    /// [`SectionError`] when the draft is not a closed contour - an open chain, a loose point, a
    /// junction - or when the mesh does not cover the section.
    pub(crate) fn save_section(
        &self,
        id: SectionId,
        name: String,
    ) -> Result<Section, SectionError> {
        let profile = self.draft_profile()?;
        Section::new_custom(
            id,
            name,
            profile.geometry,
            profile.tessellation,
            profile.construction,
        )
    }

    /// Opens a section of the model in the editor (`section edit`): its outline becomes the
    /// draft and the tessellation it carries the draft's mesh and density settings; a section
    /// with no stored mesh (a parametric profile) is meshed from its outline. Answers the name of
    /// the draft it discarded, like [`Self::open`].
    pub(crate) fn open_section(&mut self, section: &Section) -> Option<String> {
        let discarded = self.open(section.name.clone());
        let Some(draft) = self.draft.as_mut() else {
            return discarded;
        };
        // The draft is that section: `section save` updates it in place and its groups follow.
        self.source = Some(section.id);
        for contour in &section.geometry.loops {
            if let Some((center, radius)) = as_circle(contour) {
                draft.push_circle(center, radius);
                continue;
            }
            for edge in &contour.edges {
                let arc = edge.arc.map(|arc| DraftArc {
                    center: arc.center,
                    radius: arc.radius,
                    ccw: arc.ccw,
                });
                draft.push_edge(edge.from, edge.to, arc);
            }
        }
        if let Some(mesh) = &section.tessellation {
            *draft.tessellation_mut() = mesh.settings.clone();
            self.tessellation = Some(mesh.clone());
        }
        // The construction curves the saved section carries come back as construction geometry;
        // the two half-turn arcs of a construction circle fold back into the circle they were.
        let mut index = 0;
        while index < section.construction.len() {
            let edge = section.construction[index];
            if let Some(next) = section.construction.get(index + 1)
                && let Some((center, radius)) = construction_circle_pair(&edge, next)
            {
                draft.push_construction_circle(center, radius);
                index += 2;
                continue;
            }
            let arc = edge.arc.map(|arc| DraftArc {
                center: arc.center,
                radius: arc.radius,
                ccw: arc.ccw,
            });
            draft.push_construction_edge(edge.from, edge.to, arc);
            index += 1;
        }
        // What was loaded is edited with the pointer, so the editor opens in its selection mode.
        self.tool_kind = None;
        self.tool = LineTool::default();
        // The fill and the tessellation are derived from the draft: a stored mesh is kept exactly
        // as it was saved, and a section that carries none (a parametric profile) is meshed as
        // soon as it is open, like a contour just drawn.
        self.refresh_fill();
        if self.tessellation.is_none() {
            self.tessellation = self.mesh_from_draft().ok();
        }
        // The section the model holds is what the draft started from: until an edit changes it,
        // closing the editor discards nothing.
        self.saved = self.draft_state();
        discarded
    }

    /// Drops the density edit nearest `at` (`section mesh remove node`), in the section plane
    /// (SI metres). Answers the summary of the rebuilt mesh.
    ///
    /// # Errors
    ///
    /// [`TessellationError::NoNode`] while no mesh exists or no edit is near `at`, and whatever
    /// the generator refuses.
    pub(crate) fn remove_mesh_node(
        &mut self,
        at: DVec2,
    ) -> Result<TessellationSummary, TessellationError> {
        if self.tessellation.is_none() {
            return Err(TessellationError::NoNode);
        }
        let Some(draft) = self.draft.as_mut() else {
            return Err(TessellationError::NoNode);
        };
        let tolerance = (0.5 * draft.tessellation().size_at(at)).max(crate::model::MESH_MIN_SIZE);
        if !draft.tessellation_mut().remove_node(at, tolerance) {
            return Err(TessellationError::NoNode);
        }
        self.rebuild_mesh()
    }

    /// Whether the canvas' right-click menu is open; it owns the keyboard while it is.
    pub(crate) fn menu_open(&self) -> bool {
        self.menu_open
    }

    /// Whether the section axes gizmo is drawn (`section axes`).
    pub(crate) fn axes_shown(&self) -> bool {
        self.axes
    }

    /// Shows or hides the section axes gizmo (`section axes`).
    pub(crate) fn set_axes(&mut self, on: bool) {
        self.axes = on;
    }

    /// Fits the canvas' camera to every object the draft draws (`section zoom all`): the
    /// bounding box of the points, the edges - arc edges included - and the circles is centred
    /// in the pane and zoomed to fit it with a margin, the plane keeping the roll it has. A
    /// **view** action: nothing of the draft changes and nothing is recorded on the undo history.
    pub(crate) fn zoom_all(&mut self) -> ZoomAll {
        let Some(draft) = self.draft.as_ref() else {
            return ZoomAll::Empty;
        };
        let Some(bounds) = draft_bounds(draft) else {
            return ZoomAll::Empty;
        };
        let PaneSlot::At(rect) = self.pane else {
            return ZoomAll::NoPane;
        };
        if rect.width() <= 1.0 || rect.height() <= 1.0 {
            return ZoomAll::NoPane;
        }
        self.view.fit_to(bounds, rect.size());
        ZoomAll::Fitted {
            focus: self.view.focus,
            zoom: self.view.zoom,
        }
    }

    /// What the draft measures right now: the properties of its closed loops and whether an
    /// unclosed contour is being edited.
    ///
    /// A pure read of the draft, so the `Section Properties` frame and the canvas can never
    /// disagree about what the section is worth.
    pub(crate) fn report(&self) -> Option<SectionReport> {
        self.draft.as_ref().map(SectionReport::of)
    }

    /// The draft, for the tests.
    #[cfg(test)]
    pub(crate) fn draft(&self) -> Option<&SectionDraft> {
        self.draft.as_ref()
    }
}

/// What `section zoom all` did to the canvas' camera.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum ZoomAll {
    /// The view was fitted to the draft's bounding box: centred on `focus` (millimetres) at
    /// `zoom` points per millimetre.
    Fitted {
        /// The section point the pane is centred on, in millimetres.
        focus: DVec2,
        /// Points per millimetre the view was zoomed to.
        zoom: f32,
    },
    /// The draft holds nothing to fit.
    Empty,
    /// The editor has no pane to fit into - another tab is in front.
    NoPane,
}

/// The circle a closed loop is made of, when it is one: the two half-turn arcs a circle of the
/// draft becomes (`SectionDraft::circle_loop`), on the same circle, running the same way round
/// and turning at the canonical vertices `centre + (r, 0)` and `centre - (r, 0)`.
///
/// A circle cut into two arcs at other points is a pair of arcs of the outline, not a circle: the
/// two vertices are what the cut put there, so `section edit` brings them back.
/// Whether two consecutive construction curves are the two half-turn arcs of one construction
/// circle - the form [`SectionDraft::construction_edges`] writes a circle in: same centre, same
/// radius, each counter-clockwise from one end to the other's start.
fn construction_circle_pair(first: &Edge, second: &Edge) -> Option<(DVec2, f64)> {
    let (Some(a), Some(b)) = (first.arc, second.arc) else {
        return None;
    };
    if !a.ccw
        || !b.ccw
        || a.center.distance(b.center) > 1e-9
        || (a.radius - b.radius).abs() > 1e-9
        || first.to.distance(second.from) > 1e-9
        || second.to.distance(first.from) > 1e-9
    {
        return None;
    }
    Some((a.center, a.radius))
}

fn as_circle(contour: &Loop) -> Option<(DVec2, f64)> {
    let [first, second] = contour.edges.as_slice() else {
        return None;
    };
    let (a, b) = (first.arc?, second.arc?);
    if a.ccw != b.ccw || a.center.distance(b.center) > 1e-9 || (a.radius - b.radius).abs() > 1e-9 {
        return None;
    }
    if first.from.distance(second.to) > 1e-9 || first.to.distance(second.from) > 1e-9 {
        return None;
    }
    if first.from.distance(a.center + DVec2::new(a.radius, 0.0)) > 1e-9 {
        return None;
    }
    Some((a.center, a.radius))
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

/// The draft point, arc handle, line or circle under a screen point, at the 3D view's own pick
/// radius.
///
/// A point always wins over the line that runs through it - a point is the handle every line
/// hangs from, exactly as a node wins over a beam in 3D - and an arc edge's **handle** wins over
/// the edge itself, since the handle is the mark the pointer grabs. Below them the nearer of a
/// line and a circle wins; a circle is picked on its circumference, its centre being a point.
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
                ..SectionPick::default()
            };
        }
    }
    if pick.point.is_some() {
        return pick;
    }
    for spot in draft.arc_handles() {
        let distance = view.screen(spot.at * MM_PER_M, centre).distance(pointer);
        if distance <= best {
            best = distance;
            pick = SectionPick {
                handle: Some(spot),
                ..SectionPick::default()
            };
        }
    }
    if pick.handle.is_some() {
        return pick;
    }
    match (
        pick_line_at(draft, view, centre, pointer),
        pick_circle_at(draft, view, centre, pointer),
    ) {
        (Some((line, on_line)), Some((circle, on_circle))) => {
            if on_circle < on_line {
                pick.circle = Some(circle);
            } else {
                pick.line = Some(line);
            }
        }
        (Some((line, _)), None) => pick.line = Some(line),
        (None, Some((circle, _))) => pick.circle = Some(circle),
        (None, None) => {}
    }
    pick
}

/// The line of the draft under a screen point, at the 3D view's own pick radius.
///
/// The edge's own geometry is measured - the segment of a straight line, the arc of a fillet - so
/// a fillet edge is picked on the curve the user sees and never on its chord.
fn pick_line(
    draft: &SectionDraft,
    view: &View2d,
    centre: egui::Pos2,
    pointer: egui::Pos2,
) -> Option<usize> {
    pick_line_at(draft, view, centre, pointer).map(|(id, _)| id)
}

/// The line of the draft under a screen point with how far the pointer is from its curve in
/// points, the nearest within the pick radius.
fn pick_line_at(
    draft: &SectionDraft,
    view: &View2d,
    centre: egui::Pos2,
    pointer: egui::Pos2,
) -> Option<(usize, f32)> {
    let mut pick = None;
    let mut best = PICK_RADIUS;
    for (id, line) in draft.lines().iter().enumerate() {
        let distance = edge_distance_points(draft, view, centre, *line, pointer);
        if distance <= best {
            best = distance;
            pick = Some((id, distance));
        }
    }
    pick
}

/// The circle of the draft whose circumference is under a screen point - how far the pointer is
/// from the curve in points, the nearest within the pick radius - or `None` when none is.
fn pick_circle_at(
    draft: &SectionDraft,
    view: &View2d,
    centre: egui::Pos2,
    pointer: egui::Pos2,
) -> Option<(usize, f32)> {
    let at = view.section(pointer, centre) / MM_PER_M;
    let mut pick = None;
    let mut best = PICK_RADIUS;
    for (id, circle) in draft.circles().iter().enumerate() {
        let center = draft.circle_center(*circle);
        let distance =
            ((at.distance(center) - circle.radius).abs() * MM_PER_M) as f32 * view.zoom();
        if distance <= best {
            best = distance;
            pick = Some((id, distance));
        }
    }
    pick
}

/// How far `pointer` is from the edge `line` of the draft, in points.
fn edge_distance_points(
    draft: &SectionDraft,
    view: &View2d,
    centre: egui::Pos2,
    line: DraftLine,
    pointer: egui::Pos2,
) -> f32 {
    let at = view.section(pointer, centre) / MM_PER_M;
    let (_, distance) = draft.edge_closest(line, at);
    (distance * MM_PER_M) as f32 * view.zoom()
}

/// The point a radius edit measures its radius from, in the section plane (SI metres): the centre
/// of a circle, the corner a fillet rounds off, or the centre of the circle any other arc edge
/// runs on. `None` when the draft no longer holds that circle or arc edge.
fn radius_anchor(draft: &SectionDraft, target: RadiusTarget) -> Option<DVec2> {
    match target {
        RadiusTarget::Circle(id) => draft
            .circles()
            .get(id)
            .map(|circle| draft.circle_center(*circle)),
        RadiusTarget::Line(id) => draft.radius_origin(id),
    }
}

/// The circle or arc edge a radius edit would change under a screen point, at the 3D view's own
/// pick radius: a circle's centre, a circle's circumference, or the curve of an arc edge. The
/// nearest of them wins; `None` when the pointer is on neither.
///
/// A circle is named by its index in the draft's circles, an arc edge by its index in the draft's
/// lines. A straight line has no radius and is never a target; a circle segment the pointer is on
/// is - its radius changes about its own centre.
fn radius_target_at(
    draft: &SectionDraft,
    view: &View2d,
    centre: egui::Pos2,
    pointer: egui::Pos2,
) -> Option<RadiusTarget> {
    let at = view.section(pointer, centre) / MM_PER_M;
    let mut best: Option<(f32, RadiusTarget)> = None;
    let mut consider = |distance: f32, target: RadiusTarget| {
        if distance <= PICK_RADIUS && best.is_none_or(|(nearest, _)| distance < nearest) {
            best = Some((distance, target));
        }
    };
    for (index, circle) in draft.circles().iter().enumerate() {
        let center = draft.circle_center(*circle);
        consider(
            view.screen(center * MM_PER_M, centre).distance(pointer),
            RadiusTarget::Circle(index),
        );
        consider(
            ((at.distance(center) - circle.radius).abs() * MM_PER_M) as f32 * view.zoom(),
            RadiusTarget::Circle(index),
        );
    }
    for (index, line) in draft.lines().iter().enumerate() {
        if line.arc.is_none() {
            continue;
        }
        consider(
            edge_distance_points(draft, view, centre, *line, pointer),
            RadiusTarget::Line(index),
        );
    }
    best.map(|(_, target)| target)
}

/// The points, lines and circles a box or a lasso covers.
///
/// The predicates are the 3D selection window's own (`point_in_rect`, `segment_meets_rect`,
/// `point_in_polygon`, `segment_meets_polygon`), applied to the draft projected on the canvas - so
/// "leftwards is a crossing selection" means the same thing in both views. An edge is tested on
/// the **curve the user sees**: a straight edge is its one segment, an arc edge is sampled the
/// way it is painted, so a circle segment is covered by the box on its arc and never on its
/// chord - and a circle is its own circumference, sampled the same way (`circle_curve`).
fn covered(
    draft: &SectionDraft,
    view: &View2d,
    centre: egui::Pos2,
    band: &SectionBand,
) -> (Vec<usize>, Vec<usize>, Vec<usize>) {
    let mut points = Vec::new();
    let mut lines = Vec::new();
    let mut circles = Vec::new();
    let to_vec = |point: egui::Pos2| Vec2::new(point.x, point.y);
    let (mode, rect, path) = match band {
        SectionBand::Pressed { .. } => return (points, lines, circles),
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
    // A curve - an edge or a circle - is covered as it is painted: the box and the lasso meet
    // its chords, a crossing box anything it touches and a window box only a curve wholly inside.
    let within = |curve: &[Vec2]| match (rect, mode) {
        (Some((min, max)), SectionSelectMode::Crossing) => curve
            .windows(2)
            .any(|pair| segment_meets_rect(pair[0], pair[1], min, max)),
        (Some((min, max)), SectionSelectMode::Window) => {
            curve.iter().all(|point| point_in_rect(*point, min, max))
        }
        (None, _) => curve
            .windows(2)
            .any(|pair| segment_meets_polygon(pair[0], pair[1], &path)),
    };
    for (id, line) in draft.lines().iter().enumerate() {
        let (start, end) = draft.line_points(*line);
        let curve: Vec<Vec2> = match line.arc {
            None => vec![
                to_vec(view.screen(start * MM_PER_M, centre)),
                to_vec(view.screen(end * MM_PER_M, centre)),
            ],
            Some(arc) => {
                let screen_radius = (arc.radius * MM_PER_M) as f32 * view.zoom();
                let steps = arc_steps(arc, start, end, screen_radius);
                arc_points(arc, start, end, steps)
                    .into_iter()
                    .map(|point| to_vec(view.screen(point * MM_PER_M, centre)))
                    .collect()
            }
        };
        if within(&curve) {
            lines.push(id);
        }
    }
    for (id, circle) in draft.circles().iter().enumerate() {
        let curve = circle_curve(view, centre, draft.circle_center(*circle), circle.radius);
        if within(&curve) {
            circles.push(id);
        }
    }
    (points, lines, circles)
}

/// The closed screen polyline of a circle of the draft: `circle_steps` chords round its
/// circumference, so a box or a lasso meets the curve the user sees and never its bounding box.
fn circle_curve(view: &View2d, centre: egui::Pos2, center: DVec2, radius: f64) -> Vec<Vec2> {
    let screen_radius = (radius * MM_PER_M) as f32 * view.zoom();
    let steps = circle_steps(screen_radius);
    (0..=steps)
        .map(|index| {
            let angle = std::f64::consts::TAU * index as f64 / steps as f64;
            let at = center + DVec2::new(angle.cos(), angle.sin()) * radius;
            let screen = view.screen(at * MM_PER_M, centre);
            Vec2::new(screen.x, screen.y)
        })
        .collect()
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
    let (points, lines, circles) = covered(draft, view, centre, band);
    let points: BTreeSet<usize> = points.into_iter().collect();
    let lines: BTreeSet<usize> = lines.into_iter().collect();
    let circles: BTreeSet<usize> = circles.into_iter().collect();
    if points.is_empty() && lines.is_empty() && circles.is_empty() {
        return (!add && !picked.is_empty()).then_some("section select clear".to_owned());
    }
    let mut line = section_select_command(&points, &lines, &circles);
    // `section_select_command` is never empty here, so the mode can follow it.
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

/// Aims a bare crosshair at a point: `raw`, or - while `snap ortho` is on and the gesture holds a
/// point - the pointer projected onto the Y or Z axis through that point.
///
/// The crosshair of a modifier gesture that reads no point of its own (`Crosshair`) stands on
/// this axis when no object snap holds it. The axis is the one the pointer runs along on screen
/// (`pick_section_axis`), `direction` keeps it from the last sample so a pointer standing on the
/// origin never blinks it out, and the point never passes behind the origin - the side the
/// pointer is on names the direction.
fn aim_axis(
    raw: DVec2,
    origin: DVec2,
    direction: &mut AxisDirection,
    modes: Modes,
    view: &View2d,
    centre: egui::Pos2,
    position: egui::Pos2,
) -> DVec2 {
    if !modes.ortho {
        return raw;
    }
    let at = view.screen(origin, centre);
    let offset = Vec2::new(position.x - at.x, position.y - at.y);
    if let Some(picked) = pick_section_axis(offset, view) {
        *direction = picked;
    }
    let unit = direction_unit(*direction);
    origin + unit * (raw - origin).dot(unit).max(0.0)
}

/// The object snaps of a bare crosshair, and the axis `snap ortho` confines it to.
///
/// A modifier gesture that reads no point of its own - the rotate's `Angle`, the scale's
/// `Factor`, the offset's `Dist`, the fillet's size and the radius edit - aims its crosshair
/// through this, so the pointer **turns the crosshair onto a point of the draft exactly as it
/// does for a creation tool**: an end wins over a middle and a middle over a point along a
/// curve, and an **object snap wins over the ortho axis**, which only says where the pointer
/// runs when nothing is under it. The axis runs through the point the gesture holds (the centre,
/// the base, the corner, the curve's centre) and `direction` keeps it from the last pointer
/// sample.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Crosshair {
    /// The end of a drawn edge `snap node` captured this frame, in millimetres.
    node: Option<DVec2>,
    /// The middle of a drawn edge `snap middle` captured this frame, in millimetres.
    middle: Option<DVec2>,
    /// The point of a drawn line or circle circumference `snap beam` captured this frame.
    curve: Option<CurveSnap>,
    /// The axis `snap ortho` confines the crosshair to, kept from the last pointer sample.
    direction: AxisDirection,
}

impl Default for Crosshair {
    /// Nothing captured, and `+Y` in hand.
    fn default() -> Self {
        Self {
            node: None,
            middle: None,
            curve: None,
            direction: AxisDirection::PlusY,
        }
    }
}

impl Crosshair {
    /// Reads the object snaps of this frame: the end, the middle or the point along a curve the
    /// pointer is near, in the order a creation tool reads them (`LineTool::capture`).
    fn capture(&mut self, draft: &SectionDraft, raw: DVec2, modes: Modes) {
        self.clear();
        let radius = modes.radius / MM_PER_M;
        let point = raw / MM_PER_M;
        if modes.node {
            self.node = draft.nearest_node(point, radius).map(|end| end * MM_PER_M);
        }
        if modes.middle && self.node.is_none() {
            self.middle = draft
                .nearest_middle(point, radius)
                .map(|middle| middle * MM_PER_M);
        }
        if modes.line && self.node.is_none() && self.middle.is_none() {
            self.curve = draft.nearest_curve(point, radius).map(captured_curve);
        }
    }

    /// Drops the captures of the last frame: the crosshair of a step that reads no point - the
    /// fillet's two line picks - stands on the pointer itself.
    fn clear(&mut self) {
        self.node = None;
        self.middle = None;
        self.curve = None;
    }

    /// The point the capture gives, if this frame captured one: the end, then the middle, then
    /// the point along the curve.
    fn captured(&self) -> Option<DVec2> {
        self.node
            .or(self.middle)
            .or_else(|| self.curve.map(|curve| curve.point()))
    }

    /// The three captures of this frame, as the rings are painted.
    fn marks(&self) -> (Option<DVec2>, Option<DVec2>, Option<CurveSnap>) {
        (self.node, self.middle, self.curve)
    }

    /// Where the crosshair stands: the captured point, else the pointer on the ortho axis
    /// through `origin`, else the pointer itself.
    fn aim(
        &mut self,
        raw: DVec2,
        origin: Option<DVec2>,
        modes: Modes,
        view: &View2d,
        centre: egui::Pos2,
        position: egui::Pos2,
    ) -> DVec2 {
        if let Some(captured) = self.captured() {
            return captured;
        }
        match origin {
            Some(origin) => aim_axis(
                raw,
                origin,
                &mut self.direction,
                modes,
                view,
                centre,
                position,
            ),
            None => raw,
        }
    }
}

/// The object snap under the pointer in a move, in millimetres: a node wins over a line's middle
/// and a middle over a point along an edge (`snap beam`), exactly as on a creation tool's
/// crosshair - so the landing point snaps wherever the move's origin pick did.
///
/// The draft is read **at the positions it holds**: the geometry the gesture carries is a snap
/// target like any other, so the ghost lands on the old object and the move is what draws it at
/// the offset. A capture on the grabbed point itself is the move still standing where it started
/// and is dropped by [`aim_move`], so the gesture is never pinned there.
fn move_capture(draft: &SectionDraft, pointer: DVec2, modes: Modes) -> Option<DVec2> {
    let reach = modes.radius / MM_PER_M;
    let point = pointer / MM_PER_M;
    if modes.node
        && let Some(at) = draft.nearest_node(point, reach)
    {
        return Some(at * MM_PER_M);
    }
    if modes.middle
        && let Some(middle) = draft.nearest_middle(point, reach)
    {
        return Some(middle * MM_PER_M);
    }
    if modes.line
        && let Some(curve) = draft.nearest_curve(point, reach)
    {
        return Some(curve.point() * MM_PER_M);
    }
    None
}

/// Where the grabbed object would land, and which geometry that came from.
///
/// The object snapping wins over the ortho lock, as it does on every other crosshair: a node, a
/// middle or a point along an edge under the pointer is the point the grabbed one lands on (the
/// **old** position of the draft's geometry, its own included). A capture that lands on the
/// grabbed point itself would only freeze the move where it started, so it is left out and the
/// pointer aims instead. Without a capture the **ortho lock** confines the move to the Y/Z axis
/// through the grabbed point - the axis the pointer runs along on screen, picked every frame -
/// with its distance on the 10 mm lattice when `snap grid` is on. Without either the free plane
/// aims it, which here **is** the section plane: nothing is held at a height and there is no `X`
/// to move along.
fn aim_move(
    movement: &mut SectionMove,
    screen: egui::Pos2,
    pointer: DVec2,
    view: &View2d,
    centre: egui::Pos2,
    draft: &SectionDraft,
    modes: Modes,
) {
    let captured =
        move_capture(draft, pointer, modes).filter(|at| (*at - movement.origin).length() > 1e-9);
    if let Some(at) = captured {
        movement.target = at;
        movement.capture = Some(at);
        movement.mode = SectionMoveMode::Snapped;
        return;
    }
    if modes.ortho {
        let origin = view.screen(movement.origin, centre);
        let offset = Vec2::new(screen.x - origin.x, screen.y - origin.y);
        movement.axis = pick_section_axis(offset, view).unwrap_or(movement.axis);
        let unit = direction_unit(movement.axis);
        let along = (pointer - movement.origin).dot(unit);
        // `snap grid` puts the distance along the axis on the 10 mm lattice, as it rounds the
        // crosshair of the creating tools - the point never leaves the axis.
        let along = if modes.grid { grid_value(along) } else { along };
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
    /// The session's input mode of the move's vector fields (`auto`, `polar`, `relative`,
    /// `absolute`), the default of every move and copy gesture.
    input: Res<'w, InputMode>,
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
    /// The modifier keys and view chords (`Shift`, `Ctrl`, `Alt`, the navigation chords).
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
    /// The pointer capture, for its `menu_open` bit: a menu the chrome opened (the `Geometry`
    /// frame's method menus) is up this frame, so the canvas must not act on the click that
    /// dismisses it.
    capture: Res<'w, UiPointerCapture>,
}

/// Draws the custom-section editor: the canvas, its orientation gizmo and its line tool.
#[allow(clippy::too_many_arguments)]
pub(crate) fn section_view(
    mut contexts: EguiContexts,
    mut section: ResMut<SectionView>,
    scene: SectionScene,
    mut press: Local<Option<egui::Pos2>>,
    mut keyboard: MessageReader<KeyboardInput>,
    mut frame_keys: Local<Vec<FrameKey>>,
    mut requests: MessageWriter<CommandRequest>,
    mut redraw: MessageWriter<RequestRedraw>,
) {
    // The frame's keys, read once: the strokes a block types and the `!`/`@`/`#` vector modes.
    // `KeyboardInput` carries the character the layout produced, so the mode symbols work where
    // they need Shift or AltGr and are never also typed as digits. Drained before the early
    // returns, so a key pressed while the pane is hidden is never replayed later.
    frame_keys.clear();
    for key in keyboard.read() {
        if !key.state.is_pressed() || key.repeat {
            continue;
        }
        if let Some(mode) = mode_key_of(key) {
            frame_keys.push(FrameKey::Mode(mode));
        } else if let Some(stroke) = stroke_of(key.key_code) {
            frame_keys.push(FrameKey::Stroke(stroke));
        }
    }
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
    // Whether the gesture in hand holds a point `snap ortho` can run its axis through - read
    // before the fields are borrowed apart, and held for the frame so the aim, the block and the
    // placed point all agree on the lock.
    let axis_lock = section.axis_lock();

    let SectionView {
        draft,
        view,
        tool_kind,
        tool,
        circle,
        arc,
        rectangle,
        fillet,
        warning,
        selection: picked,
        hover,
        band,
        grab,
        move_origin,
        copy_origin,
        modifier,
        selecting_for,
        radius: radius_edit,
        density: density_edit,
        menu_radius,
        cursor,
        gizmo_hovered,
        flight,
        menu_open,
        fill,
        axes,
        tessellation,
        mesh_shown,
        mesh_method,
        ..
    } = &mut *section;
    let Some(draft) = draft.as_ref() else {
        return;
    };
    // What the pointer does this frame: a creation tool places points, lines or circles, and no
    // tool is the editor's **selection mode**.
    let armed = *tool_kind;
    let line_mode = armed == Some(SectionTool::Line);
    let point_mode = armed == Some(SectionTool::Point);
    let rectangle_mode = armed == Some(SectionTool::Rectangle);
    let circle_mode = armed == Some(SectionTool::Circle);
    let arc_mode = armed == Some(SectionTool::Arc);
    let fillet_mode = armed == Some(SectionTool::Fillet);
    let mesh_mode = armed == Some(SectionTool::Mesh);
    let radius_mode = radius_edit.is_some();
    let density_mode = density_edit.is_some();
    // The menu opened last frame owns the pointer this frame: the click that dismisses it must
    // not also place a point, pan the view or start a drag. A menu the chrome opened - the
    // `Geometry` frame's method menus - owns it the same way: the bar publishes the open menu on
    // the pointer capture, and the click back on the canvas takes that menu's first method - so
    // the canvas places nothing on it.
    let menu_was_open = pointer_owned_by_menu(*menu_open, scene.capture.menu_open());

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
    // The locks are `drawing_modes`' - every tool that places a point snaps to drawn points, to
    // lines and to their middles; `snap ortho` runs its axis through the point the step in hand
    // measures from (`SectionView::axis_lock`).
    let modes = drawing_modes(
        &scene.snap,
        (scene.snap.node_radius() as f64) / f64::from(view.zoom()),
        axis_lock,
    );
    // The mesh node the refine tool snapped the crosshair to, for its hover ring.
    let mut mesh_hover: Option<DVec2> = None;
    if armed.is_none() && (move_origin.is_some() || copy_origin.is_some()) {
        // The move's or the copy's origin pick: the crosshair aims through the snaps and the
        // locked fields, exactly like the point block of a creation tool. Clearing the selection
        // drops it.
        if picked.is_empty() {
            *move_origin = None;
            *copy_origin = None;
            *cursor = None;
        } else if let Some(origin) = move_origin.as_mut().or(copy_origin.as_mut())
            && let Some(position) = pointer.filter(|_| over && !on_gizmo && !menu_was_open)
        {
            let raw = view.section(position, centre);
            origin.capture(draft, raw, modes);
            *cursor = Some(origin.aim(raw, modes));
        }
    } else if let Some(edit) = modifier.as_mut()
        && let Some(position) = pointer.filter(|_| over && !on_gizmo && !menu_was_open)
    {
        // The modifier gestures: a point they ask for is picked through the snaps and the locked
        // fields (the origin pick's own machinery). The `Angle`, `Factor` and `Dist` fields read
        // the crosshair instead, which reads the same object snaps and, with nothing under the
        // pointer, the axis `snap ortho` runs through the centre, the base or the geometry.
        let raw = view.section(position, centre);
        *cursor = match edit {
            ModifierEdit::Rotate(rotate) => match rotate.center {
                None => {
                    rotate.pick.capture(draft, raw, modes);
                    Some(rotate.pick.aim(raw, modes))
                }
                Some(center) => {
                    rotate.crosshair.capture(draft, raw, modes);
                    Some(
                        rotate
                            .crosshair
                            .aim(raw, Some(center), modes, view, centre, position),
                    )
                }
            },
            ModifierEdit::Scale(scale) => match scale.base {
                None => {
                    scale.pick.capture(draft, raw, modes);
                    Some(scale.pick.aim(raw, modes))
                }
                Some(base) => {
                    scale.crosshair.capture(draft, raw, modes);
                    Some(
                        scale
                            .crosshair
                            .aim(raw, Some(base), modes, view, centre, position),
                    )
                }
            },
            ModifierEdit::Symmetry(symmetry) => {
                // The second axis point runs the ortho axis through the first, so the mirror
                // axis is the horizontal or the vertical one.
                symmetry.pick.axis_origin = symmetry.first;
                if let Some(first) = symmetry.first.filter(|_| modes.ortho) {
                    let at = view.screen(first, centre);
                    let offset = Vec2::new(position.x - at.x, position.y - at.y);
                    if let Some(direction) = pick_section_axis(offset, view) {
                        symmetry.pick.direction = direction;
                    }
                }
                symmetry.pick.capture(draft, raw, modes);
                Some(symmetry.pick.aim(raw, modes))
            }
            ModifierEdit::Offset(offset) => {
                offset.crosshair.capture(draft, raw, modes);
                Some(
                    offset
                        .crosshair
                        .aim(raw, None, modes, view, centre, position),
                )
            }
        };
    } else if selecting_for.is_some()
        && let Some(position) = pointer.filter(|_| over && !on_gizmo && !menu_was_open)
    {
        // The *select items* step of a modifier: the crosshair stands on the raw pointer, beside
        // the `Select items` prompt, while the canvas keeps its pick mode.
        *cursor = Some(view.section(position, centre));
    } else if density_mode {
        // The local-density `Factor` field reads the pointer itself: the crosshair stands on it
        // and nothing snaps.
        if let Some(position) = pointer.filter(|_| over && !on_gizmo && !menu_was_open) {
            *cursor = Some(view.section(position, centre));
        }
    } else if let Some(edit) = radius_edit.as_mut() {
        // The radius edit reads the crosshair (the `Radius` field is the distance from the curve's
        // centre to it): the object snaps under the pointer turn it, and with nothing under it
        // `snap ortho` confines it to the axis through that centre.
        if let Some(position) = pointer.filter(|_| over && !on_gizmo && !menu_was_open) {
            let raw = view.section(position, centre);
            edit.crosshair.capture(draft, raw, modes);
            let origin = radius_anchor(draft, edit.target).map(|anchor| anchor * MM_PER_M);
            *cursor = Some(
                edit.crosshair
                    .aim(raw, origin, modes, view, centre, position),
            );
        }
    } else if fillet_mode {
        // The fillet in hand: the two line picks are made under the pointer itself, and the size
        // step reads the distance from the corner to the crosshair - which reads the object
        // snaps, and with nothing under the pointer the ortho axis through the corner.
        if let Some(position) = pointer.filter(|_| over && !on_gizmo && !menu_was_open) {
            let raw = view.section(position, centre);
            if fillet.stage() == FilletStage::Size {
                fillet.crosshair.capture(draft, raw, modes);
            } else {
                fillet.crosshair.clear();
            }
            let corner = fillet
                .corner()
                .and_then(|(first, second)| draft.shared_point(first, second))
                .and_then(|point| draft.points().get(point))
                .map(|point| *point * MM_PER_M);
            *cursor = Some(
                fillet
                    .crosshair
                    .aim(raw, corner, modes, view, centre, position),
            );
        }
    } else if mesh_mode {
        // The mesh tools stand in the section plane: `snap grid` rounds the point, and the refine
        // tool snaps the crosshair to the mesh node nearest the pointer, within the pick radius.
        if let Some(position) = pointer.filter(|_| over && !on_gizmo && !menu_was_open) {
            let raw = view.section(position, centre);
            let raw = if scene.snap.grid {
                DVec2::new(grid_value(raw.x), grid_value(raw.y))
            } else {
                raw
            };
            let node = if *mesh_method == MeshMethod::Refine {
                tessellation.as_ref().and_then(|mesh| {
                    mesh.vertices
                        .iter()
                        .map(|vertex| vertex * MM_PER_M)
                        .filter_map(|vertex| {
                            let at = view.screen(vertex, centre);
                            (at.distance(position) <= PICK_RADIUS).then_some((vertex, at))
                        })
                        .min_by(|(_, a), (_, b)| {
                            a.distance(position).total_cmp(&b.distance(position))
                        })
                        .map(|(vertex, _)| vertex)
                })
            } else {
                None
            };
            mesh_hover = node;
            *cursor = Some(node.unwrap_or(raw));
        }
    } else if armed.is_some() {
        // The gesture in hand: the circle's picks when the circle tool is armed, the arc's when
        // the arc tool is, the rectangle's when the rectangle tool is, the line/point tool
        // otherwise.
        let gesture = if circle_mode {
            &mut circle.pick
        } else if arc_mode {
            &mut arc.pick
        } else if rectangle_mode {
            &mut rectangle.pick
        } else {
            &mut *tool
        };
        // `snap tangent` belongs to the line tool: the edge in hand has a first point to be
        // tangent from, while a rectangle corner, a circle's centre and an arc's picks are no
        // edge tangent to another curve - they read the same modes without it.
        let modes = if line_mode {
            modes
        } else {
            Modes {
                tangent: false,
                ..modes
            }
        };
        gesture.hand(modes);
        // The session's input mode is the creation tools' own: once a point stands as the next
        // point's origin - the line tool's first point, the rectangle's first corner, the
        // previous point of a circle or an arc - the next point reads `!` polar, `@` relative
        // or `#` absolute, or follows the aim in `auto`. Every point picker is stamped, so the
        // choice is the same in all of them.
        gesture.set_vector_mode(*scene.input);
        if let Some(position) = pointer.filter(|_| over && !on_gizmo && !menu_was_open) {
            // The ortho axis is the pointer's answer, read on the screen before the keys - so this
            // frame's label and this frame's `Enter` agree, exactly like the 3D crosshair. It runs
            // through the point the point in hand is measured from: the chain's last point, the
            // last point a circle or an arc placed, the centre an end step reads.
            if let Some(anchor) = gesture.mode_origin().filter(|_| modes.ortho) {
                let origin = view.screen(anchor, centre);
                let offset = Vec2::new(position.x - origin.x, position.y - origin.y);
                if let Some(direction) = pick_section_axis(offset, view) {
                    gesture.direction = direction;
                }
            }
            let raw = view.section(position, centre);
            gesture.capture(draft, raw, modes);
            *cursor = Some(gesture.aim(raw, modes));
        }
    }

    // The typed fields and the mouse place the point or finish the circle, the arc or the
    // rectangle: one `section line …` line per edge, one `section point …` line per point, one
    // `section circle …` line per circle, one `section arc …` line per arc and one `section
    // rectangle …` line per rectangle, the very lines a user can type. The keys are the block's
    // while the pointer is on the canvas or an entry is open, and are left alone while a dialog
    // owns the keyboard.
    let mut placed = None;
    let mut placed_point = None;
    let mut placed_circle = None;
    let mut placed_arc = None;
    let mut placed_rectangle = None;
    if armed.is_some()
        && !fillet_mode
        && !mesh_mode
        && let Some(live) = *cursor
        && !owns_keyboard
        && over
        && !on_gizmo
        && !menu_was_open
    {
        let mut validate = false;
        let mut requested_mode = None;
        for key in frame_keys.iter() {
            let stroke = match *key {
                FrameKey::Mode(mode) => {
                    requested_mode = Some(mode);
                    continue;
                }
                FrameKey::Stroke(stroke) => stroke,
            };
            match armed {
                Some(SectionTool::Circle) if circle.radius_step().is_some() => match stroke {
                    // The one `Radius` field takes the keystrokes; `Enter` or a click adds
                    // the circle with the typed radius, or with the crosshair's distance.
                    Stroke::Place => validate = true,
                    Stroke::Type(_) | Stroke::Erase => edit_field(&mut circle.radius, stroke),
                    Stroke::Next => {}
                },
                Some(SectionTool::Circle) => validate |= circle.pick.apply(stroke, live),
                Some(SectionTool::Arc) if arc.angle_step().is_some() => match stroke {
                    // The one `Angle` field takes the keystrokes; `Enter` or a click adds the
                    // arc with the typed sweep, or with the crosshair's sweep.
                    Stroke::Place => validate = true,
                    Stroke::Type(_) | Stroke::Erase => edit_field(&mut arc.angle, stroke),
                    Stroke::Next => {}
                },
                Some(SectionTool::Arc) => validate |= arc.pick.apply(stroke, live),
                Some(SectionTool::Rectangle) => validate |= rectangle.pick.apply(stroke, live),
                _ => validate |= tool.apply(stroke, live),
            }
        }
        if let Some(mode) = requested_mode {
            // `!`, `@` and `#` choose the session's input mode - the same line the status bar's
            // group queues - so the line tool's far end reads the layout the user picked, and
            // every following gesture in either view keeps it.
            requests.write(CommandRequest::new(input_command(mode)));
            redraw.write(RequestRedraw);
        }
        if response.clicked() && !on_gizmo && !menu_was_open {
            validate = true;
        }
        if validate {
            // What each tool places is its own gesture: the point tool places one point and keeps
            // its fields (a locked coordinate stays locked), the line tool chains an edge, the
            // circle, the arc and the rectangle tools pick their next point or complete the
            // curve.
            match armed {
                Some(SectionTool::Circle) => placed_circle = circle.place(live),
                Some(SectionTool::Arc) => placed_arc = arc.place(live),
                Some(SectionTool::Rectangle) => placed_rectangle = rectangle.place(live),
                _ if point_mode => placed_point = tool.point(live),
                _ => placed = tool.point(live),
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
    if let Some(line) = placed_circle {
        requests.write(CommandRequest::new(line));
        redraw.write(RequestRedraw);
    }
    if let Some(line) = placed_arc {
        requests.write(CommandRequest::new(line));
        redraw.write(RequestRedraw);
    }
    if let Some(line) = placed_rectangle {
        requests.write(CommandRequest::new(line));
        redraw.write(RequestRedraw);
    }

    // The mesh tool: a click places one `section mesh refine|add node …` line at the crosshair,
    // which is the mesh node the refine tool snapped to or the free point the add-node tool reads.
    if mesh_mode
        && !owns_keyboard
        && response.clicked()
        && !on_gizmo
        && !menu_was_open
        && let Some(live) = *cursor
    {
        let line = match *mesh_method {
            MeshMethod::Refine => section_mesh_refine_command(live),
            MeshMethod::Node => section_mesh_add_command(live),
        };
        requests.write(CommandRequest::new(line));
        redraw.write(RequestRedraw);
    }

    // The fillet and chamfer gesture: a step in hand is either the two lines of a corner (each a
    // click on the line under the crosshair) or the size the corner takes (`Radius` for a fillet,
    // `Distance` for a chamfer, live as the distance from the corner to the crosshair). The
    // finished corner is one `section fillet …` / `section chamfer …` line; a step the geometry
    // cannot take raises its warning on the status bar and leaves the gesture where it is.
    let mut placed_fillet = None;
    let mut fillet_hover = None;
    if fillet_mode
        && !owns_keyboard
        && let Some(live) = *cursor
        && over
        && !on_gizmo
        && !menu_was_open
    {
        fillet.prune(draft);
        let here = pointer.filter(|_| over && !on_gizmo && !menu_was_open);
        let clicking = response.clicked() && !on_gizmo && !menu_was_open;
        match fillet.stage() {
            FilletStage::FirstLine | FilletStage::SecondLine => {
                fillet_hover = here.and_then(|at| pick_line(draft, view, centre, at));
                if clicking
                    && let Some(at) = here
                    && let Some(line) = pick_line(draft, view, centre, at)
                {
                    match fillet.pick(draft, line) {
                        Ok(true) => {
                            *warning = None;
                            redraw.write(RequestRedraw);
                        }
                        Ok(false) => {}
                        Err(error) => {
                            *warning = Some(SectionWarning::from(error));
                            redraw.write(RequestRedraw);
                        }
                    }
                }
            }
            FilletStage::Size => {
                let mut validate = false;
                for key in frame_keys.iter() {
                    if let FrameKey::Stroke(stroke) = *key {
                        validate |= fillet.apply(stroke);
                    }
                }
                if clicking {
                    validate = true;
                }
                if validate
                    && let (Some(first), Some(second)) = (fillet.first, fillet.second)
                    && let Some(point) = draft.shared_point(first, second)
                {
                    let distance = live.distance(draft.points()[point] * MM_PER_M);
                    if let Some(size) = fillet.size.parsed(distance, parse_millimetres) {
                        // The geometry decides before anything is queued: a corner the draft
                        // cannot take is refused here, with its warning on the status bar.
                        match draft.corner(
                            first,
                            second,
                            size / MM_PER_M,
                            corner_kind(fillet.method),
                        ) {
                            Ok(_) => {
                                placed_fillet = Some(section_fillet_command(
                                    fillet.method,
                                    first,
                                    second,
                                    size,
                                ));
                                fillet.restart();
                                *warning = None;
                            }
                            Err(error) => *warning = Some(SectionWarning::from(error)),
                        }
                        redraw.write(RequestRedraw);
                    }
                }
            }
        }
    }
    if let Some(line) = placed_fillet {
        requests.write(CommandRequest::new(line));
        redraw.write(RequestRedraw);
    }

    // The radius edit in hand: the `Radius` field takes the keystrokes, and `Enter`, `,`/`Tab`
    // after a typed number or a click sets the radius of the curve it was armed on - one
    // `section radius circle|line <id> <radius>` line. A target the draft no longer holds drops
    // the edit.
    let mut placed_radius = None;
    if radius_edit
        .as_ref()
        .is_some_and(|edit| radius_anchor(draft, edit.target).is_none())
    {
        *radius_edit = None;
        redraw.write(RequestRedraw);
    }
    if let Some(edit) = radius_edit.as_mut()
        && !owns_keyboard
        && over
        && !on_gizmo
        && !menu_was_open
        && let Some(live) = *cursor
        && let Some(center) = radius_anchor(draft, edit.target)
    {
        let distance = live.distance(center * MM_PER_M);
        let mut validate = false;
        for key in frame_keys.iter() {
            if let FrameKey::Stroke(stroke) = *key {
                validate |= edit.apply(stroke);
            }
        }
        if response.clicked() {
            validate = true;
        }
        if validate {
            placed_radius = edit.command(distance);
        }
    }
    if let Some(line) = placed_radius {
        *radius_edit = None;
        requests.write(CommandRequest::new(line));
        redraw.write(RequestRedraw);
    }

    // The local-density fields in hand: `Enter`, `,`/`Tab` or a click takes the `Factor` field,
    // showing the default increase until something is typed, and goes on to the `Distance` field
    // the density reaches, showing the default six global target edge lengths; the same strokes
    // there densify the mesh at the picked objects - one `section mesh density <factor>
    // <distance>` line. A field the gesture cannot read leaves it in hand.
    let mut placed_density = None;
    if let Some(edit) = density_edit.as_mut()
        && !owns_keyboard
        && over
        && !on_gizmo
        && !menu_was_open
    {
        let mut validate = false;
        for key in frame_keys.iter() {
            if let FrameKey::Stroke(stroke) = *key {
                validate |= edit.apply(stroke);
            }
        }
        if response.clicked() {
            validate |= edit.apply(Stroke::Place);
        }
        if validate {
            placed_density = edit.command();
        }
    }
    if let Some(line) = placed_density {
        *density_edit = None;
        requests.write(CommandRequest::new(line));
        redraw.write(RequestRedraw);
    }

    // The move's or the copy's origin pick: the fields and the click take the one point the move
    // measures from. `Enter`, a left click or `,` on the last field takes it, and the move (or
    // the copy) then starts from that point on the picked geometry - exactly as a click on a
    // picked object starts it.
    let mut picked_origin: Option<(DVec2, SectionMoveKind)> = None;
    let origin = match (move_origin.as_mut(), copy_origin.as_mut()) {
        (Some(origin), _) => Some((origin, SectionMoveKind::Move)),
        (None, Some(origin)) => Some((origin, SectionMoveKind::Copy)),
        (None, None) => None,
    };
    if armed.is_none()
        && let Some((pick, kind)) = origin
        && let Some(live) = *cursor
        && !owns_keyboard
        && over
        && !on_gizmo
        && !menu_was_open
    {
        let mut validate = false;
        for key in frame_keys.iter() {
            if let FrameKey::Stroke(stroke) = *key {
                validate |= pick.apply(stroke, live);
            }
        }
        if response.clicked() {
            validate = true;
        }
        if validate && let Some(point) = pick.point(live) {
            picked_origin = Some((point, kind));
        }
    }
    if let Some((point, kind)) = picked_origin {
        *grab = Some(match kind {
            SectionMoveKind::Move => SectionMove::grab_origin(point),
            SectionMoveKind::Copy => SectionMove::copy_origin(point),
        });
        *move_origin = None;
        *copy_origin = None;
        *band = None;
        *press = None;
        redraw.write(RequestRedraw);
    }

    // The modifier gestures: each asks for a point through the pick above (`Y`/`Z` fields, snaps,
    // typed locks) and then reads the one `Angle` or `Factor` field off the crosshair - every
    // validated step ends as the `section rotate|scale|symmetry …` line the user could have typed.
    // The erase gesture deletes nothing here: its clicks are read with the selection mode below.
    let mut modifier_command: Option<String> = None;
    if armed.is_none()
        && !owns_keyboard
        && over
        && !on_gizmo
        && !menu_was_open
        && let Some(live) = *cursor
        && let Some(edit) = modifier.as_mut()
    {
        match edit {
            ModifierEdit::Rotate(rotate) => {
                if let Some(center) = rotate.center {
                    let reference = rotate_reference(draft, picked, center);
                    let live_angle = rotate_angle(center, reference, live);
                    let mut validate = false;
                    for key in frame_keys.iter() {
                        match *key {
                            FrameKey::Stroke(Stroke::Place) => validate = true,
                            FrameKey::Stroke(stroke) => edit_field(&mut rotate.field, stroke),
                            FrameKey::Mode(_) => {}
                        }
                    }
                    if response.clicked() {
                        validate = true;
                    }
                    if validate
                        && let Some(degrees) = rotate.field.parsed(live_angle, parse_degrees)
                        && wrap_degrees(degrees).abs() > 1e-9
                    {
                        modifier_command =
                            Some(section_rotate_command(center, wrap_degrees(degrees)));
                    }
                } else {
                    let mut validate = false;
                    for key in frame_keys.iter() {
                        if let FrameKey::Stroke(stroke) = *key {
                            validate |= rotate.pick.apply(stroke, live);
                        }
                    }
                    if response.clicked() {
                        validate = true;
                    }
                    if validate && let Some(center) = rotate.pick.point(live) {
                        rotate.center = Some(center);
                        rotate.pick = SectionOrigin::default();
                        redraw.write(RequestRedraw);
                    }
                }
            }
            ModifierEdit::Scale(scale) => {
                if let Some(base) = scale.base {
                    let live_factor = scale_factor(live, base, scale.reference);
                    let mut validate = false;
                    for key in frame_keys.iter() {
                        match *key {
                            FrameKey::Stroke(Stroke::Place) => validate = true,
                            FrameKey::Stroke(stroke) => edit_field(&mut scale.field, stroke),
                            FrameKey::Mode(_) => {}
                        }
                    }
                    if response.clicked() {
                        validate = true;
                    }
                    if validate
                        && let Some(factor) = scale.field.parsed(live_factor, parse_factor)
                        && (factor - 1.0).abs() > 1e-9
                    {
                        modifier_command = Some(section_scale_command(base, factor));
                    }
                } else {
                    let mut validate = false;
                    for key in frame_keys.iter() {
                        if let FrameKey::Stroke(stroke) = *key {
                            validate |= scale.pick.apply(stroke, live);
                        }
                    }
                    if response.clicked() {
                        validate = true;
                    }
                    if validate && let Some(base) = scale.pick.point(live) {
                        scale.base = Some(base);
                        scale.reference = scale_reference(draft, picked, base);
                        scale.pick = SectionOrigin::default();
                        redraw.write(RequestRedraw);
                    }
                }
            }
            ModifierEdit::Symmetry(symmetry) => {
                let mut validate = false;
                for key in frame_keys.iter() {
                    if let FrameKey::Stroke(stroke) = *key {
                        validate |= symmetry.pick.apply(stroke, live);
                    }
                }
                if response.clicked() {
                    validate = true;
                }
                if validate && let Some(point) = symmetry.pick.point(live) {
                    match symmetry.first {
                        None => {
                            symmetry.first = Some(point);
                            symmetry.pick = SectionOrigin::default();
                            redraw.write(RequestRedraw);
                        }
                        Some(first) if (point - first).length() > 1e-9 => {
                            modifier_command = Some(section_symmetry_command(first, point));
                        }
                        // Two points on the same spot name no axis: the step stays open.
                        Some(_) => {}
                    }
                }
            }
            ModifierEdit::Offset(offset) => {
                let live_distance = offset_distance(draft, picked, live);
                let mut validate = false;
                for key in frame_keys.iter() {
                    match *key {
                        FrameKey::Stroke(Stroke::Place) => validate = true,
                        FrameKey::Stroke(stroke) => edit_field(&mut offset.field, stroke),
                        FrameKey::Mode(_) => {}
                    }
                }
                if response.clicked() {
                    validate = true;
                }
                if validate
                    && let Some(distance) = offset.field.parsed(live_distance, parse_millimetres)
                    && distance.abs() > 1e-9
                {
                    modifier_command = Some(section_offset_command(distance));
                }
            }
        }
    }
    if let Some(line) = modifier_command {
        *modifier = None;
        requests.write(CommandRequest::new(line));
        redraw.write(RequestRedraw);
    }

    // The *select items* step of a modifier, of the construction toggle or of the local-density
    // gesture - parked while nothing was picked: the canvas keeps its pick mode (click,
    // `Shift`-click, box, lasso) and `Enter` confirms the pick, handing a modifier over to its own
    // first step - or to `delete` for the erase gesture - queueing the construction action's line
    // again, or opening the local-density `Factor` field, on the spot. A pick holding only points
    // confirms a modifier and the density gesture but not the construction toggle, which acts on
    // the lines and circles alone.
    if let Some(pending) = *selecting_for
        && !owns_keyboard
        && confirms_selecting(pending, picked)
        && frame_keys
            .iter()
            .any(|key| matches!(key, FrameKey::Stroke(Stroke::Place)))
    {
        *selecting_for = None;
        let line = match pending {
            SelectingFor::Modifier(pending_modifier) => {
                hand_over_modifier(move_origin, copy_origin, modifier, pending_modifier)
                    .map(str::to_owned)
            }
            SelectingFor::Construction(action) => Some(action.command()),
            // The local-density gesture goes on to its `Factor` field on the spot: the pick is
            // made, and the field asks how much denser the mesh becomes against it.
            SelectingFor::Density => {
                *density_edit = Some(DensityEdit::new());
                None
            }
        };
        if let Some(line) = line {
            requests.write(CommandRequest::new(line));
        }
        redraw.write(RequestRedraw);
    }

    // ---- the selection mode ------------------------------------------------------------
    //
    // With no creation tool in hand the canvas is the editor's select tool: a click names a point
    // or a line, a press on the empty canvas draws the rectangle or the lasso, and a click on a
    // picked object starts the **move** - the pointer then carries it with the button up, and the
    // next click lands it (the 3D view's own move gesture). Every gesture ends as the
    // `section select …` / `section move by …` line the user could have typed, so the pointer and
    // the console mean the same thing.
    if armed.is_some() || radius_mode || density_mode || modifier.is_some() {
        // A tool, the radius edit or a modifier gesture that reads its point and its field owns
        // the canvas: the highlight and the select gestures go.
        let had_band = band.take().is_some();
        let had_grab = grab.take().is_some();
        let had_hover = !hover.is_empty();
        *hover = SectionPick::default();
        *press = None;
        if had_band || had_grab || had_hover {
            redraw.write(RequestRedraw);
        }
    } else if move_origin.is_some() || copy_origin.is_some() {
        // The origin pick owns the canvas until its point is taken: the selection stays as it
        // is, the hover highlight goes, and no box or move starts underneath.
        let had_hover = !hover.is_empty();
        *hover = SectionPick::default();
        *band = None;
        *press = None;
        if had_hover {
            redraw.write(RequestRedraw);
        }
    } else {
        // The crosshair and its fields belong to a creation tool: in the selection mode the
        // pointer picks and drags, so nothing of the tool stays on the canvas - except the
        // crosshair of a modifier that is asking for the items to act on.
        if selecting_for.is_none() {
            *cursor = None;
        }
        let selecting = selecting_for.is_some();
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
                SectionPivot::ArcMiddle(line) | SectionPivot::ArcCenter(line) => draft
                    .lines()
                    .get(line)
                    .is_some_and(|edge| edge.arc.is_some()),
                SectionPivot::Circle(id) => id < draft.circles().len(),
                SectionPivot::Origin => !picked.is_empty(),
            };
            if !exists {
                *grab = None;
                redraw.write(RequestRedraw);
            } else {
                // The input mode is the session's, not part of the gesture: every gesture reads
                // it, and a change while the move is in hand restarts the fields in the new
                // layout.
                running.set_vector_mode(*scene.input);
                if let Some(at) = here {
                    let raw = view.section(at, centre);
                    aim_move(running, at, raw, view, centre, draft, modes);
                }
                running.seed();
                let live = MoveLive::of(running);
                let mut apply = false;
                // A pointer away from the canvas is a **pause**, the 3D move block's own rule:
                // the move keeps the point and the fields it shows and takes nothing - a key or a
                // click aimed at another pane never lands it.
                if !owns_keyboard && here.is_some() {
                    for key in frame_keys.iter() {
                        match *key {
                            // `!`, `@` and `#` choose how the vector is read, whatever geometry
                            // aims the pointer; the choice is the session's input mode, so it
                            // outlives the gesture and every tool.
                            FrameKey::Mode(mode) => {
                                requests.write(CommandRequest::new(input_command(mode)));
                                redraw.write(RequestRedraw);
                            }
                            FrameKey::Stroke(stroke) => {
                                apply |= running.apply(stroke, &live);
                            }
                        }
                    }
                }
                // The move ends on a **click** of the button that grabbed the object - its press,
                // not its release, exactly like the 3D move block: the press that started the grab
                // is not the click that ends it (`fresh` is consumed on the frame the grab
                // appears), so one click starts the move, the pointer then carries it with the
                // button up (or still held), and the next click lands it. `Enter` and the last `,`
                // land it too, `Esc` cancels it. Only a click **on the canvas** lands it: the
                // click that goes to another pane leaves the move in hand, untouched.
                if move_lands(pressed, running.fresh) && here.is_some() {
                    apply = true;
                }
                running.fresh = false;
                if apply {
                    // `section_move_command` takes the offset in **millimetres**, the unit the
                    // block reads and the command line prints: the delta is already in it. A
                    // handle move names the handle's landing point instead - the absolute
                    // coordinates of `origin + delta`, the very numbers the block's `Y`/`Z`
                    // fields show in absolute mode.
                    if let Some(delta) = running.delta(&live)
                        && delta != DVec2::ZERO
                    {
                        let line = match running.pivot {
                            SectionPivot::ArcMiddle(line) => section_arc_handle_command(
                                line,
                                ArcHandle::Middle,
                                running.origin + delta,
                            ),
                            SectionPivot::ArcCenter(line) => section_arc_handle_command(
                                line,
                                ArcHandle::Center,
                                running.origin + delta,
                            ),
                            // A copy lands as `section copy by`, a move as `section move by`: the
                            // fields and the ghost are the same, only what the line adds differs.
                            _ => match running.kind {
                                SectionMoveKind::Move => section_move_command(delta),
                                SectionMoveKind::Copy => section_copy_command(delta),
                            },
                        };
                        requests.write(CommandRequest::new(line));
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
                        } else if released {
                            // The press was let go away from the canvas: nothing was drawn and
                            // nothing is picked - the press is dropped.
                            *band = None;
                            redraw.write(RequestRedraw);
                        }
                    }
                    SectionBand::Rectangle { current, .. } => {
                        if let Some(at) = here
                            && *current != at
                        {
                            *current = at;
                            redraw.write(RequestRedraw);
                        }
                        // The validating click ends the box where the pointer stands. Only a
                        // click on the canvas validates it: a click on another pane leaves the
                        // box armed for the pointer's return.
                        if pressed && here.is_some() {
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
                            // A lasso let go away from the canvas is dropped, like the press it
                            // came from: a release on another pane selects nothing.
                            if here.is_some()
                                && let Some(line) =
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
                    // A press on a **handle** grabs it at once - it is not a selectable object,
                    // its hover ring is all the selection it needs. A press on a **picked**
                    // object grabs it too: the click starts the move, and the pointer carries it
                    // with the button up until the next click lands it. A drag grabs it on the
                    // same press and gets there the same way. While a modifier asks for its items
                    // a press is only ever a click: the pick is what is being made.
                    let pivot = if selecting {
                        None
                    } else {
                        match pick.handle {
                            Some(spot) => Some(match spot.handle {
                                ArcHandle::Middle => SectionPivot::ArcMiddle(spot.line),
                                ArcHandle::Center => SectionPivot::ArcCenter(spot.line),
                            }),
                            None => match pick {
                                SectionPick {
                                    point: Some(id), ..
                                } if pick.is_picked(picked) => Some(SectionPivot::Point(id)),
                                SectionPick {
                                    point: None,
                                    line: Some(id),
                                    ..
                                } if pick.is_picked(picked) => Some(SectionPivot::Line(id)),
                                SectionPick {
                                    point: None,
                                    line: None,
                                    circle: Some(id),
                                    ..
                                } if pick.is_picked(picked) => Some(SectionPivot::Circle(id)),
                                _ => None,
                            },
                        }
                    };
                    let origin = match pivot {
                        Some(SectionPivot::Point(id)) => draft.points().get(id).copied(),
                        Some(SectionPivot::Line(id)) => draft.lines().get(id).map(|line| {
                            let (start, end) = draft.line_points(*line);
                            (start + end) * 0.5
                        }),
                        Some(SectionPivot::ArcMiddle(line)) => {
                            draft.arc_handle_position(line, ArcHandle::Middle)
                        }
                        Some(SectionPivot::ArcCenter(line)) => {
                            draft.arc_handle_position(line, ArcHandle::Center)
                        }
                        Some(SectionPivot::Circle(id)) => draft
                            .circles()
                            .get(id)
                            .map(|circle| draft.circle_center(*circle)),
                        // An origin-picked move is never started by a click on an object.
                        Some(SectionPivot::Origin) | None => None,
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
                // and `Shift` toggles it, exactly like the 3D view. While a modifier asks for its
                // items a click on a picked object takes it out of the pick too, so the selection
                // is refined without leaving the step.
                if released
                    && let Some(start) = press.take()
                    && let Some(at) = here
                    && start.distance(at) <= CLICK_TOLERANCE
                    && !navigation
                {
                    let pick = pick_draft(draft, view, centre, at);
                    let toggle = shift || (selecting && pick.is_picked(picked));
                    if let Some(line) = pick.selection_line(toggle) {
                        requests.write(CommandRequest::new(line));
                        redraw.write(RequestRedraw);
                    }
                }
            }
        }
    }

    let painter = ui.painter().with_clip_rect(rect);
    paint_background(&painter, rect, scene.colors.background);
    paint_grid(&painter, rect, view, &scene.grid);
    // The highlight of the closed contour, under the outline: the material the closed loops
    // enclose, in the user's fill colour and transparency.
    if let Some(fill) = fill.as_ref() {
        paint_fill(&painter, view, centre, fill, *scene.display);
    }
    // The tessellation of the draft: under the outline, over the fill highlight, at the user's
    // `section mesh show`.
    if *mesh_shown && let Some(mesh) = tessellation.as_ref() {
        paint_mesh(&painter, view, centre, mesh, *scene.display);
    }
    paint_draft(&painter, view, centre, draft, *scene.display);
    // The radius edit in hand: the curve at the radius its `Radius` field reads, as a ghost over
    // the one the draft holds.
    if let Some(edit) = radius_edit.as_ref()
        && let Some(center) = radius_anchor(draft, edit.target)
    {
        let live = cursor.map_or(0.0, |live| live.distance(center * MM_PER_M));
        if let Some(radius) = edit.radius(live) {
            paint_radius_ghost(
                &painter,
                view,
                centre,
                draft,
                edit.target,
                radius / MM_PER_M,
                *scene.display,
                scene.beams.ghost_color(),
            );
        }
    }
    if fillet_mode {
        // The corner in hand: the lines of the corner wear the 3D view's own pick colours, the one
        // under the crosshair the hover pair, and the corner the gesture would make is drawn as a
        // ghost - the two lines cut back to the tangent points and the arc or the straight cut.
        paint_picks(
            &painter,
            view,
            centre,
            draft,
            std::iter::empty(),
            fillet.first.into_iter().chain(fillet.second),
            std::iter::empty(),
            *scene.nodes,
            *scene.beams,
            *scene.display,
            false,
        );
        if let Some(line) = fillet_hover {
            paint_picks(
                &painter,
                view,
                centre,
                draft,
                std::iter::empty(),
                Some(line).into_iter(),
                std::iter::empty(),
                *scene.nodes,
                *scene.beams,
                *scene.display,
                true,
            );
        }
        if let (Some(first), Some(second), Some(live)) = (fillet.first, fillet.second, *cursor)
            && let Some(point) = draft.shared_point(first, second)
            && let Some(size) = fillet.size.parsed(
                live.distance(draft.points()[point] * MM_PER_M),
                parse_millimetres,
            )
            && let Ok(corner) =
                draft.corner(first, second, size / MM_PER_M, corner_kind(fillet.method))
        {
            paint_corner_ghost(
                &painter,
                view,
                centre,
                draft,
                &corner,
                line_ghost_stroke(*scene.display, *scene.beams),
            );
        }
    }
    // The section axes gizmo, when the user asked for it (`section axes`): it describes the
    // closed contour as it was measured, so no edit has touched the draft since it was armed.
    if *axes && let Some(measurements) = SectionReport::of(draft).measurements {
        paint_principal_axes(&painter, view, centre, &measurements, *scene.display);
    }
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
            picked.circles().iter().copied(),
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
                hover.circle.into_iter(),
                *scene.nodes,
                *scene.beams,
                *scene.display,
                true,
            );
            // A hovered arc handle wears the same ring a hovered draft point does: it is the
            // mark the next press grabs.
            if let Some(spot) = hover.handle {
                let extra = scene.nodes.hover_diameter();
                let radius = scene.display.handle_size() * 0.5 * view.zoom() + extra * 0.5;
                painter.circle_stroke(
                    view.screen(spot.at * MM_PER_M, centre),
                    radius,
                    egui::Stroke::new(RING_STROKE, scene.nodes.hover_color()),
                );
            }
        }
        if let Some(running) = band.as_ref() {
            let (points, lines, circles) = covered(draft, view, centre, running);
            paint_picks(
                &painter,
                view,
                centre,
                draft,
                points.into_iter(),
                lines.into_iter(),
                circles.into_iter(),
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
            // The crosshair stands where the grabbed point would land, so a move aims the way
            // every other gesture does - and the point the object snap captured wears the
            // capture ring: the move lands on it, or - under `snap ortho` - at its distance
            // along the axis.
            paint_crosshair(&painter, at, *scene.cursor);
            if let Some(captured) = running.capture {
                paint_capture(&painter, view.screen(captured, centre), *scene.cursor);
            }
            paint_move_fields(&ctx, rect, running, &live, at, *scene.cursor, *scene.colors);
        }
        if let Some(edit) = modifier.as_ref() {
            paint_modifier_ghost(
                &painter,
                view,
                centre,
                draft,
                picked,
                edit,
                *cursor,
                *scene.display,
                *scene.beams,
            );
        }
    }
    // The crosshair, its fields and the capture rings belong to the creation tool in hand, to the
    // move's or the copy's origin pick, to a modifier gesture, to a modifier's or the density
    // gesture's *select items* step or to the local-density `Factor` field: with none of them the
    // canvas is in its selection mode and nothing of them is painted.
    if armed.is_some()
        || move_origin.is_some()
        || copy_origin.is_some()
        || radius_mode
        || density_mode
        || modifier.is_some()
        || selecting_for.is_some()
    {
        let origin = move_origin.as_ref().or(copy_origin.as_ref());
        // The gesture in hand: the circle's picks when the circle tool is armed, the arc's when
        // the arc tool is, the rectangle's when the rectangle tool is, the line/point tool
        // otherwise. None while only the move's origin pick is active.
        let gesture = if circle_mode {
            Some(&circle.pick)
        } else if arc_mode {
            Some(&arc.pick)
        } else if rectangle_mode {
            Some(&rectangle.pick)
        } else if armed.is_some() {
            Some(&*tool)
        } else {
            None
        };
        if let Some(gesture) = gesture {
            if let (Some(first), Some(live)) = (tool.first, *cursor) {
                // The line in hand ends where the crosshair stands: on the axis the ortho lock
                // picked, on the captured line, or on the free point. It is drawn as the **ghost**
                // of the line it will become - the draft line's own width and colour at the
                // `beams ghost opacity` the 3D beam tool previews its member with, while the line
                // itself appears on release.
                painter.line_segment(
                    [view.screen(first, centre), view.screen(live, centre)],
                    line_ghost_stroke(*scene.display, *scene.beams),
                );
            }
            if circle_mode {
                // The ghost circle follows the crosshair - the circle the next validated step
                // would add - at the ghost transparency, with the points it is built on marked.
                if let Some((center, radius)) = cursor.as_ref().and_then(|live| circle.ghost(*live))
                {
                    paint_circle_ghost(
                        &painter,
                        view,
                        centre,
                        center,
                        radius,
                        *scene.display,
                        scene.beams.ghost_color(),
                    );
                }
                let marker = scene.display.point_size() * 0.5 * view.zoom();
                if marker > 0.0 {
                    let ghost = scene.nodes.ghost_color();
                    for point in &circle.points {
                        painter.circle_filled(view.screen(*point, centre), marker, ghost);
                    }
                }
            }
            if arc_mode {
                // The ghost arc follows the crosshair - the arc the next validated step would
                // add - at the ghost transparency, with the points it is built on marked.
                if let Some((start, end, shape)) = cursor.as_ref().and_then(|live| arc.ghost(*live))
                {
                    paint_arc_ghost(
                        &painter,
                        view,
                        centre,
                        start,
                        end,
                        shape,
                        line_ghost_stroke(*scene.display, *scene.beams),
                    );
                }
                let marker = scene.display.point_size() * 0.5 * view.zoom();
                if marker > 0.0 {
                    let ghost = scene.nodes.ghost_color();
                    for point in &arc.points {
                        painter.circle_filled(view.screen(*point, centre), marker, ghost);
                    }
                }
            }
            if rectangle_mode {
                // The ghost rectangle follows the crosshair - the rectangle the next validated
                // step would add - at the ghost transparency, with its first corner marked.
                if let Some(corners) = cursor.as_ref().and_then(|live| rectangle.ghost(*live)) {
                    paint_rectangle_ghost(
                        &painter,
                        view,
                        centre,
                        corners,
                        line_ghost_stroke(*scene.display, *scene.beams),
                    );
                }
                let marker = scene.display.point_size() * 0.5 * view.zoom();
                if marker > 0.0
                    && let Some(first) = rectangle.first
                {
                    let ghost = scene.nodes.ghost_color();
                    painter.circle_filled(view.screen(first, centre), marker, ghost);
                }
            }
            // The points the snapping locks captured wear a ring, so the user sees why the
            // crosshair jumped - the 2D answer to the ring and the triangle of the 3D overlay.
            for captured in [gesture.node, gesture.middle].into_iter().flatten() {
                paint_capture(&painter, view.screen(captured, centre), *scene.cursor);
            }
            if let Some(tangent) = gesture.tangent {
                // The tangent capture wears its own mark - a circle with a line touching it at
                // 45 degrees, the status bar's `Tangent` icon at the capture ring's size.
                paint_tangent_capture(&painter, view.screen(tangent, centre), *scene.cursor);
            }
            if let Some(line) = gesture.line {
                paint_capture(&painter, view.screen(line.point(), centre), *scene.cursor);
            }
        }
        if mesh_mode && let Some(node) = mesh_hover {
            // The mesh node the refine tool snapped the crosshair to wears the capture ring.
            paint_capture(&painter, view.screen(node, centre), *scene.cursor);
        }
        if let Some(origin) = origin {
            // The origin pick's captures wear the same rings as a creation tool's.
            paint_captures(&painter, view, centre, origin.marks(), *scene.cursor);
        }
        // The modifier gestures' captures wear them too: the point pick's - the rotate's centre,
        // the scale's base, the symmetry's axis point - or the bare crosshair's of a value step.
        if let Some(edit) = modifier.as_ref() {
            let marks = match edit {
                ModifierEdit::Rotate(rotate) if rotate.center.is_some() => rotate.crosshair.marks(),
                ModifierEdit::Rotate(rotate) => rotate.pick.marks(),
                ModifierEdit::Scale(scale) if scale.base.is_some() => scale.crosshair.marks(),
                ModifierEdit::Scale(scale) => scale.pick.marks(),
                ModifierEdit::Symmetry(symmetry) => symmetry.pick.marks(),
                ModifierEdit::Offset(offset) => offset.crosshair.marks(),
            };
            paint_captures(&painter, view, centre, marks, *scene.cursor);
        }
        if fillet_mode {
            paint_captures(
                &painter,
                view,
                centre,
                fillet.crosshair.marks(),
                *scene.cursor,
            );
        }
        if let Some(edit) = radius_edit.as_ref() {
            paint_captures(
                &painter,
                view,
                centre,
                edit.crosshair.marks(),
                *scene.cursor,
            );
        }
        if let Some(live) = *cursor {
            let at = view.screen(live, centre);
            paint_crosshair(&painter, at, *scene.cursor);
            let t = scene.language.translations();
            let fields = if let Some(origin) = origin {
                Fields::Pick(origin, t.cursor_select_origin)
            } else if selecting_for.is_some() {
                Fields::Prompt(t.cursor_select_items)
            } else if let Some(fields) = modifier_fields(draft, picked, modifier.as_ref(), live, t)
            {
                fields
            } else if let Some(edit) = density_edit.as_ref() {
                // The local-density gesture: the `Factor` field first, then the `Distance` the
                // density reaches, in multiples of the mesh size - each showing its default until
                // something is typed.
                match edit.distance.as_ref() {
                    None => Fields::Value(t.cursor_factor, &edit.factor, DEFAULT_DENSITY_FACTOR),
                    Some(field) => {
                        Fields::Value(t.cursor_distance, field, DEFAULT_DENSITY_DISTANCE)
                    }
                }
            } else if let Some(edit) = radius_edit.as_ref() {
                // The live radius of the edit: the distance from the curve's centre to the
                // crosshair, in millimetres.
                let distance = radius_anchor(draft, edit.target)
                    .map(|center| live.distance(center * MM_PER_M));
                Fields::Radius(edit, distance)
            } else if rectangle_mode {
                Fields::Rectangle(&*rectangle)
            } else if circle_mode {
                Fields::Circle(&*circle)
            } else if arc_mode {
                // The live sweep of the start-centre-angle method: the counter-clockwise angle
                // from the start ray to the crosshair ray about the centre, in degrees - what
                // the `Angle` field reads until one is typed.
                let sweep = arc
                    .angle_step()
                    .map(|(start, center)| live_sweep(start, center, live));
                Fields::Arc(&*arc, sweep)
            } else if fillet_mode {
                // The live size of the corner: the distance from the corner point to the crosshair,
                // in millimetres - what the `Radius` or `Distance` field reads until one is typed.
                let distance = match (fillet.first, fillet.second) {
                    (Some(first), Some(second)) => draft
                        .shared_point(first, second)
                        .map(|point| live.distance(draft.points()[point] * MM_PER_M)),
                    _ => None,
                };
                Fields::Fillet(&*fillet, distance)
            } else {
                Fields::Line(&*tool)
            };
            paint_fields(
                &ctx,
                rect,
                at,
                fields,
                live,
                FieldStyle {
                    display: *scene.cursor,
                    colors: *scene.colors,
                    from_start: t.cursor_from_start,
                    radius: t.cursor_radius,
                    angle: t.cursor_angle,
                    distance: t.cursor_distance,
                    select_first: t.cursor_select_first_line,
                    select_second: t.cursor_select_second_line,
                },
            );
        }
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

    // The right-click menu: with something picked it offers the graphical move and the deletion of
    // the pick; with nothing picked it offers `Close contour`. Over a circle,
    // a circle's centre or an arc edge - a fillet or a circle segment - it offers `Radius`, which
    // arms the radius edit of that curve; every shape - in the selection mode, with a pick or
    // without, and whichever tool is in hand - carries `Center on CoG`, which acts on the whole
    // draft and is enabled while a closed contour encloses an area to take a centroid of, and
    // `Zoom All`, which fits the view to everything the draft draws and is enabled while the draft
    // holds anything. Each item is the command line the user could type; the pointer is not read
    // while it is up - what the click opened the menu on is kept for as long as it stays open.
    if response.secondary_clicked() {
        *menu_radius = pointer
            .filter(|_| over && !on_gizmo)
            .and_then(|at| radius_target_at(draft, view, centre, at));
    }
    // The same condition the menu's `Zoom All` item is enabled by: a draft with something to fit.
    let fittable = !draft.is_empty();
    let (open, command) = section_menu(
        &ctx,
        &response,
        *scene.menu,
        *scene.language,
        SectionMenuState {
            selected: !picked.is_empty(),
            centrable: SectionReport::of(draft).measurements.is_some(),
            fittable,
            savable: draft.loops().is_ok(),
            radius: *menu_radius,
        },
    );
    if let Some(line) = command {
        requests.write(CommandRequest::new(line));
        redraw.write(RequestRedraw);
    }
    if !open {
        *menu_radius = None;
    }
    if open != menu_was_open {
        redraw.write(RequestRedraw);
    }
    *menu_open = open;

    // A double click of the middle mouse button fits the view to the whole draft: the very line
    // the menu's `Zoom All` item queues, so the console records the gesture like any other action.
    if middle_double_click_zooms(&response, fittable, on_gizmo, menu_was_open) {
        requests.write(CommandRequest::new(SECTION_ZOOM_ALL_COMMAND));
        redraw.write(RequestRedraw);
    }
}

/// Whether the canvas' pointer belongs to a menu this frame: its own right-click menu was open
/// last frame (`menu_was_open`), or a menu the chrome opened is up - the `Geometry` frame's
/// method menus, which the tool sidedock publishes through [`UiPointerCapture::menu_open`].
///
/// While it is, the canvas leaves the pointer alone: the click that dismisses its own menu only
/// closes it, and the click back on the canvas with a method menu up is the click on that menu's
/// first method - neither places a point, picks an object, pans or turns the view, or starts a
/// drag.
fn pointer_owned_by_menu(menu_was_open: bool, chrome_menu_open: bool) -> bool {
    menu_was_open || chrome_menu_open
}

/// Whether this frame's input is the canvas' **Zoom All** gesture: a double click of the middle
/// mouse button while the draft holds something to fit - the same condition the menu's `Zoom All`
/// item is enabled by. A double click on the orientation gizmo belongs to the gizmo, and the click
/// that dismisses the right-click menu fits nothing: both leave the view alone.
fn middle_double_click_zooms(
    response: &egui::Response,
    fittable: bool,
    on_gizmo: bool,
    menu_was_open: bool,
) -> bool {
    response.double_clicked_by(egui::PointerButton::Middle)
        && fittable
        && !on_gizmo
        && !menu_was_open
}

/// What the canvas' right-click menu offers this frame: whether something is picked, whether the
/// draft encloses an area to take a centroid of, whether it holds anything to fit the view to,
/// whether it can be saved, and which circle or arc edge the click that opened it landed on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct SectionMenuState {
    /// Whether a point or line of the draft is picked.
    selected: bool,
    /// Whether a closed contour encloses an area (`Center on CoG` is enabled).
    centrable: bool,
    /// Whether the draft holds any object (`Zoom All` is enabled).
    fittable: bool,
    /// Whether the draft can be saved (`Save section` and `Save to library` are enabled):
    /// every chain is closed, no loose point and no junction is left.
    savable: bool,
    /// The circle or arc edge under the click (`Radius` item), if any.
    radius: Option<RadiusTarget>,
}

/// Shows the canvas' right-click menu and answers whether it is open and the command line an item
/// asked for, if any.
///
/// `Close contour` asks for `section close`; `Move` and
/// `Delete` act on the pick; `Radius` asks for the radius edit of the circle or arc the click
/// landed on (`section radius circle|line <id>`). `Save section` (`section save`), `Save to
/// library` (`section user save`), `Center on CoG` and `Zoom All` are on **every** shape of the
/// menu - picked or not, in the selection mode or with a tool in hand - since all four act on the
/// whole section rather than the pick: the two save items are inert while `state.savable` is
/// false, the centring while `state.centrable` is false (asks for `section center cog`) and the
/// fitting while `state.fittable` is false (asks for `section zoom all`). The save group sits
/// between two separators, apart from the items of the pick and from the other whole-section
/// actions. The menu never does the
/// work itself, exactly like every other menu of the shell: the caller writes the line as a
/// `CommandRequest`. The popup is drawn from the **global** style, so the user's menu colour,
/// transparency and font size are swapped in for its duration only; the orientation gizmo's menu
/// gets the same treatment.
fn section_menu(
    ctx: &egui::Context,
    response: &egui::Response,
    menu: MenuSettings,
    language: Language,
    state: SectionMenuState,
) -> (bool, Option<String>) {
    let mut command = None;
    if response.context_menu_opened() || response.secondary_clicked() {
        let previous = ctx.global_style();
        let theme = ctx.theme();
        ctx.set_style_of(theme, context_menu_style(&previous, menu));
        let t = language.translations();
        let _ = response.context_menu(|ui| {
            if state.selected {
                if ui.button(t.menu_node_move).clicked() {
                    command = Some(SECTION_MOVE_COMMAND.to_owned());
                    ui.close();
                }
                if ui.button(t.menu_node_delete).clicked() {
                    command = Some(DELETE_COMMAND.to_owned());
                    ui.close();
                }
            } else {
                if ui.button(t.section_menu_close_contour).clicked() {
                    command = Some(SECTION_CLOSE_COMMAND.to_owned());
                    ui.close();
                }
            }
            // Saving the draft acts on the whole section: the two items are on every shape of the
            // menu, apart from the items of the pick, enabled while the draft can be saved
            // (`section save`, `section user save`).
            ui.separator();
            if ui
                .add_enabled(state.savable, egui::Button::new(t.section_menu_save))
                .clicked()
            {
                command = Some(SECTION_SAVE_COMMAND.to_owned());
                ui.close();
            }
            if ui
                .add_enabled(
                    state.savable,
                    egui::Button::new(t.section_menu_save_library),
                )
                .clicked()
            {
                command = Some(SECTION_SAVE_LIBRARY_COMMAND.to_owned());
                ui.close();
            }
            // The radius edit belongs to the curve the click landed on, and the centring and the
            // fitting to the whole section rather than the pick: they are on every menu.
            ui.separator();
            if let Some(target) = state.radius
                && ui.button(t.section_menu_radius).clicked()
            {
                command = Some(section_radius_edit_command(target));
                ui.close();
            }
            if ui
                .add_enabled(state.centrable, egui::Button::new(t.section_center_cog))
                .clicked()
            {
                command = Some(SECTION_CENTER_COMMAND.to_owned());
                ui.close();
            }
            if ui
                .add_enabled(state.fittable, egui::Button::new(t.section_menu_zoom_all))
                .clicked()
            {
                command = Some(SECTION_ZOOM_ALL_COMMAND.to_owned());
                ui.close();
            }
        });
        ctx.set_style_of(theme, previous);
    }
    (response.context_menu_opened(), command)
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

/// Rings every point the snapping locks captured this frame - the end, the middle and the point
/// along a curve - so the user sees why the crosshair jumped: the 2D answer to the ring and the
/// triangle of the 3D overlay, painted for a creation tool's point block, a modifier's point pick
/// and its bare crosshair alike.
fn paint_captures(
    painter: &egui::Painter,
    view: &View2d,
    centre: egui::Pos2,
    marks: (Option<DVec2>, Option<DVec2>, Option<CurveSnap>),
    display: CursorDisplay,
) {
    let (node, middle, curve) = marks;
    for captured in [node, middle].into_iter().flatten() {
        paint_capture(painter, view.screen(captured, centre), display);
    }
    if let Some(curve) = curve {
        paint_capture(painter, view.screen(curve.point(), centre), display);
    }
}

/// Marks the tangent point `snap tangent` captured: a circle with a line touching it at 45
/// degrees, in the crosshair colour - the status bar's `Tangent` icon at the capture ring's size.
fn paint_tangent_capture(painter: &egui::Painter, at: egui::Pos2, display: CursorDisplay) {
    super::snap_glyph::paint_tangent_glyph(
        painter,
        at,
        CAPTURE_RING,
        egui::Stroke::new(1.4, display.color()),
    );
}

/// Highlights the material the closed loops of the draft enclose: translucent triangles over the
/// grid, in the user's fill colour at the user's fill transparency, so the outline, its holes and
/// the islands inside them read at a glance.
fn paint_fill(
    painter: &egui::Painter,
    view: &View2d,
    centre: egui::Pos2,
    fill: &SectionMesh,
    display: SectionDisplay,
) {
    let mut triangles = egui::Mesh::default();
    let color = display.fill_color();
    for vertex in &fill.vertices {
        triangles.colored_vertex(view.screen(*vertex * MM_PER_M, centre), color);
    }
    for [a, b, c] in &fill.triangles {
        triangles.add_triangle(*a, *b, *c);
    }
    painter.add(egui::Shape::mesh(triangles));
}

/// Paints the tessellation of the draft in the user's mesh colour: every triangle edge, at a
/// weight below the outline's, and a small square marker on every mesh node the user placed or
/// refined - the only nodes that carry one, so the mesh reads as its discretisation and the
/// user's own nodes stay visible in it.
fn paint_mesh(
    painter: &egui::Painter,
    view: &View2d,
    centre: egui::Pos2,
    mesh: &Tessellation,
    display: SectionDisplay,
) {
    let color = display.mesh_color();
    let stroke = egui::Stroke::new((display.line_width() * 0.6).max(0.6), color);
    let screen: Vec<egui::Pos2> = mesh
        .vertices
        .iter()
        .map(|vertex| view.screen(*vertex * MM_PER_M, centre))
        .collect();
    for &[a, b, c] in &mesh.triangles {
        for (from, to) in [(a, b), (b, c), (c, a)] {
            painter.line_segment([screen[from as usize], screen[to as usize]], stroke);
        }
    }
    // Only the nodes the user placed or refined carry a marker, a small square side ON the
    // point; every other vertex is just the crossing of the edges around it.
    let side = display.point_size() * view.zoom();
    if side > 0.0 {
        for at in &mesh.settings.fixed {
            let at = view.screen(*at * MM_PER_M, centre);
            painter.rect_filled(
                egui::Rect::from_center_size(at, egui::Vec2::splat(side)),
                egui::CornerRadius::ZERO,
                color,
            );
        }
    }
}

/// Paints the section axes gizmo: two arrows from the centroid of the closed contour, along the
/// principal axes of the section - `u` (the strong axis, `Iu >= Iv`) in the gizmo's red and `v`
/// in its green, each lettered with its name in its own colour. Both are a fixed **screen**
/// length, like the beam's local gizmo, so they read at any zoom.
fn paint_principal_axes(
    painter: &egui::Painter,
    view: &View2d,
    centre: egui::Pos2,
    measurements: &SectionMeasurements,
    display: SectionDisplay,
) {
    let centroid = measurements.centroid_mm();
    let origin = view.screen(centroid, centre);
    let (sin, cos) = measurements.angle_radians().sin_cos();
    // `u` is the axis the section bends about: its direction in the plane is `angle` from `+Y`
    // towards `+Z`; `v` is a quarter turn from it.
    let directions = [
        ("u", DVec2::new(cos, sin), super::gizmo::frame_color(0)),
        ("v", DVec2::new(-sin, cos), super::gizmo::frame_color(1)),
    ];
    for (letter, direction, color) in directions {
        let along = view.screen(centroid + direction, centre) - origin;
        if along.length() <= f32::EPSILON {
            continue;
        }
        let unit = along.normalized();
        let tip = origin + unit * AXES_LENGTH;
        paint_axes_arrow(painter, origin, tip, color);
        painter.text(
            tip + unit * AXES_LABEL_GAP,
            egui::Align2::CENTER_CENTER,
            letter,
            egui::FontId::proportional(AXES_LABEL_SIZE),
            color,
        );
    }
    painter.circle_filled(origin, AXES_DOT, display.line_color());
}

/// One arrow of the section axes gizmo: the shaft and its two barbs.
fn paint_axes_arrow(
    painter: &egui::Painter,
    origin: egui::Pos2,
    tip: egui::Pos2,
    color: egui::Color32,
) {
    let stroke = egui::Stroke::new(AXES_WIDTH, color);
    painter.line_segment([origin, tip], stroke);
    let back = (origin - tip).normalized() * AXES_HEAD;
    for turn in [AXES_HEAD_ANGLE, -AXES_HEAD_ANGLE] {
        let (sin, cos) = turn.sin_cos();
        let side = egui::vec2(back.x * cos - back.y * sin, back.x * sin + back.y * cos);
        painter.line_segment([tip, tip + side], stroke);
    }
}

/// Paints the draft: every line and circle, then every point, then the ring of every point that
/// is still open - a free end, or a loose point no circle is centred on.
///
/// A point's marker is a **world** size (millimetres, scaled by the zoom); the ring of an open
/// point is drawn `ring_diameter` points beyond that marker, so it keeps its weight at any zoom.
/// The ring is a read-out, never a record: joining a point gives it its second line and its ring is
/// gone on the next frame, so what is ringed is exactly what the geometry still lacks. A circle's
/// centre is a point of the draft but never an open end, so it is drawn like every point without
/// a ring.
fn paint_draft(
    painter: &egui::Painter,
    view: &View2d,
    centre: egui::Pos2,
    draft: &SectionDraft,
    display: SectionDisplay,
) {
    let stroke = egui::Stroke::new(display.line_width(), display.line_color());
    let construction_stroke =
        egui::Stroke::new(display.construction_width(), display.construction_color());
    let construction_style = display.construction_style();
    for line in draft.lines() {
        if line.construction {
            paint_draft_edge(
                painter,
                view,
                centre,
                draft,
                *line,
                construction_stroke,
                construction_style,
            );
        } else {
            paint_draft_edge(
                painter,
                view,
                centre,
                draft,
                *line,
                stroke,
                ConstructionStyle::Solid,
            );
        }
    }
    for circle in draft.circles() {
        let center = draft.circle_center(*circle);
        if circle.construction {
            paint_circle_curve(
                painter,
                view,
                centre,
                center,
                circle.radius,
                construction_stroke,
                construction_style,
            );
        } else {
            let radius = (circle.radius * MM_PER_M) as f32 * view.zoom();
            painter.circle_stroke(view.screen(center * MM_PER_M, centre), radius, stroke);
        }
    }

    // The handles of the arc edges: the middle of each arc and the centre of its circle, drawn
    // under the draft points so a point on top of one wins the pointer like it wins the eye.
    for spot in draft.arc_handles() {
        paint_handle(
            painter,
            view,
            centre,
            spot.handle,
            spot.at,
            display.handle_size(),
            display.handle_color(),
        );
    }

    let marker_radius = display.point_size() * 0.5 * view.zoom();
    let ring_radius = marker_radius + display.ring_diameter() * 0.5;
    let ring = egui::Stroke::new(RING_STROKE, display.ring_color());
    for (id, (point, degree)) in draft.points().iter().zip(draft.degrees()).enumerate() {
        let at = view.screen(*point * MM_PER_M, centre);
        if marker_radius > 0.0 {
            painter.circle_filled(at, marker_radius, display.point_color());
        }
        if draft.rings_open(id, degree) {
            painter.circle_stroke(at, ring_radius, ring);
        }
    }
}

/// Paints one handle of an arc edge at `size` (millimetres, a world size) in `color`: the
/// **middle** handle as a filled diamond and the **centre** handle as a thin cross - so neither
/// reads as a draft point's marker, a filled disc.
fn paint_handle(
    painter: &egui::Painter,
    view: &View2d,
    centre: egui::Pos2,
    handle: ArcHandle,
    at: DVec2,
    size: f32,
    color: egui::Color32,
) {
    let at = view.screen(at * MM_PER_M, centre);
    let half = size * 0.5 * view.zoom();
    if half <= 0.0 {
        return;
    }
    match handle {
        ArcHandle::Middle => {
            let corners = vec![
                egui::pos2(at.x, at.y - half),
                egui::pos2(at.x + half, at.y),
                egui::pos2(at.x, at.y + half),
                egui::pos2(at.x - half, at.y),
            ];
            painter.add(egui::Shape::convex_polygon(
                corners,
                color,
                egui::Stroke::NONE,
            ));
        }
        ArcHandle::Center => {
            let stroke = egui::Stroke::new(HANDLE_STROKE, color);
            painter.line_segment(
                [egui::pos2(at.x - half, at.y), egui::pos2(at.x + half, at.y)],
                stroke,
            );
            painter.line_segment(
                [egui::pos2(at.x, at.y - half), egui::pos2(at.x, at.y + half)],
                stroke,
            );
        }
    }
}

/// Paints one edge of the draft: a straight line as the segment between its points, an arc edge
/// (a fillet) as its sampled curve - the shape the user sees is the geometry the contour reads.
///
/// `style` is the line type it is stroked with: solid for the outline, the user's construction
/// line type for a construction edge.
fn paint_draft_edge(
    painter: &egui::Painter,
    view: &View2d,
    centre: egui::Pos2,
    draft: &SectionDraft,
    line: DraftLine,
    stroke: egui::Stroke,
    style: ConstructionStyle,
) {
    let (start, end) = draft.line_points(line);
    paint_edge(painter, view, centre, start, end, line.arc, stroke, style);
}

/// Paints the edge from `from` to `to` (metres, in the section plane): a segment, or the arc `arc`
/// from `from` to `to` sampled along the circle. `style` is the line type: a solid line, dashes or
/// dots.
#[allow(clippy::too_many_arguments)]
fn paint_edge(
    painter: &egui::Painter,
    view: &View2d,
    centre: egui::Pos2,
    from: DVec2,
    to: DVec2,
    arc: Option<DraftArc>,
    stroke: egui::Stroke,
    style: ConstructionStyle,
) {
    match arc {
        None => {
            let points = [
                view.screen(from * MM_PER_M, centre),
                view.screen(to * MM_PER_M, centre),
            ];
            if style == ConstructionStyle::Solid {
                painter.line_segment(points, stroke);
            } else {
                paint_curve(painter, &points, stroke, style);
            }
        }
        Some(arc) => {
            // Sampled for the zoom: `arc_steps` keeps every chord within a fifth of a point of the
            // circle, so the fillet reads as the arc it is at any zoom.
            let screen_radius = (arc.radius * MM_PER_M) as f32 * view.zoom();
            let steps = arc_steps(arc, from, to, screen_radius);
            let points: Vec<egui::Pos2> = arc_points(arc, from, to, steps)
                .into_iter()
                .map(|point| view.screen(point * MM_PER_M, centre))
                .collect();
            paint_curve(painter, &points, stroke, style);
        }
    }
}

/// Paints a circle of the draft in `stroke` with line type `style`: a solid circle as egui's
/// circle stroke, a dashed or dotted one as its `circle_steps` screen chords closed on the first
/// point - so the marks follow the curve.
fn paint_circle_curve(
    painter: &egui::Painter,
    view: &View2d,
    centre: egui::Pos2,
    center: DVec2,
    radius: f64,
    stroke: egui::Stroke,
    style: ConstructionStyle,
) {
    let screen_radius = (radius * MM_PER_M) as f32 * view.zoom();
    if screen_radius <= 0.0 {
        return;
    }
    if style == ConstructionStyle::Solid {
        painter.circle_stroke(
            view.screen(center * MM_PER_M, centre),
            screen_radius,
            stroke,
        );
        return;
    }
    let steps = circle_steps(screen_radius);
    let mut points: Vec<egui::Pos2> = (0..=steps)
        .map(|index| {
            let angle = std::f64::consts::TAU * index as f64 / steps as f64;
            let at = center + DVec2::new(angle.cos(), angle.sin()) * radius;
            view.screen(at * MM_PER_M, centre)
        })
        .collect();
    if let Some(first) = points.first().copied() {
        points.push(first);
    }
    paint_curve(painter, &points, stroke, style);
}

/// Paints the screen polyline `points` in `stroke` with line type `style`: one unbroken line,
/// dashes with gaps, or dots with gaps.
fn paint_curve(
    painter: &egui::Painter,
    points: &[egui::Pos2],
    stroke: egui::Stroke,
    style: ConstructionStyle,
) {
    if points.len() < 2 {
        return;
    }
    match style {
        ConstructionStyle::Solid => {
            painter.add(egui::Shape::line(points.to_vec(), stroke));
        }
        ConstructionStyle::Dashed => {
            for shape in egui::Shape::dashed_line(points, stroke, DASH_LENGTH, DASH_GAP) {
                painter.add(shape);
            }
        }
        ConstructionStyle::Dotted => {
            for shape in egui::Shape::dotted_line(points, stroke.color, DOT_SPACING, DOT_RADIUS) {
                painter.add(shape);
            }
        }
    }
}

/// Paints the corner a fillet or a chamfer would make, in ghost mode: the two lines of the corner
/// cut back to the tangent points, and the arc (a fillet) or the straight cut (a chamfer) that
/// joins them - the shape the validated command appends.
fn paint_corner_ghost(
    painter: &egui::Painter,
    view: &View2d,
    centre: egui::Pos2,
    draft: &SectionDraft,
    corner: &Corner,
    stroke: egui::Stroke,
) {
    for (line, end) in corner.lines.iter().zip([corner.first, corner.second]) {
        let Some(edge) = draft.lines().get(*line) else {
            continue;
        };
        let (start, stop) = draft.line_points(*edge);
        let far = if edge.start == corner.point {
            stop
        } else {
            start
        };
        paint_edge(
            painter,
            view,
            centre,
            far,
            end,
            None,
            stroke,
            ConstructionStyle::Solid,
        );
    }
    paint_edge(
        painter,
        view,
        centre,
        corner.first,
        corner.second,
        corner.arc,
        stroke,
        ConstructionStyle::Solid,
    );
}

/// The stroke the line being drawn is previewed with: the draft line's own width in the
/// `beams ghost color` the 3D beam tool previews its ghost member with.
///
/// The line in hand is a **ghost** - the edge as it will look, told apart from the drawn ones by
/// its colour and transparency until the placement turns it into a real line.
fn line_ghost_stroke(display: SectionDisplay, beams: BeamDisplay) -> egui::Stroke {
    egui::Stroke::new(display.line_width(), beams.ghost_color())
}

/// The transparency a ghost colour carries, as the factor `gamma_multiply` scales with.
///
/// The ghosts of moved and transformed geometry keep the colours of the geometry itself; the
/// alpha factor of the ghost colour sets how see-through they are.
fn ghost_alpha(color: egui::Color32) -> f32 {
    f32::from(color.a()) / 255.0
}

/// Paints the ghost circle the circle tool is drawing, in the `ghost` colour.
///
/// `center` and `radius` are in millimetres, like every point of the editable draft; the outline
/// is the draft line's own width, so the ghost reads as the circle it will become, only in the
/// translucent ghost colour.
fn paint_circle_ghost(
    painter: &egui::Painter,
    view: &View2d,
    centre: egui::Pos2,
    center: DVec2,
    radius: f64,
    display: SectionDisplay,
    ghost: egui::Color32,
) {
    let at = view.screen(center, centre);
    let screen_radius = radius as f32 * view.zoom();
    if screen_radius <= 0.0 {
        return;
    }
    let stroke = egui::Stroke::new(display.line_width(), ghost);
    painter.circle_stroke(at, screen_radius, stroke);
}

/// Paints the ghost rectangle the rectangle tool is drawing, at `stroke`: the four corners
/// `corners` - the tool's **millimetres**, in order round the rectangle - joined by their four
/// sides. `view.screen` reads millimetres, the unit the tool works in, so nothing is scaled here.
fn paint_rectangle_ghost(
    painter: &egui::Painter,
    view: &View2d,
    centre: egui::Pos2,
    corners: [DVec2; 4],
    stroke: egui::Stroke,
) {
    for index in 0..corners.len() {
        painter.line_segment(
            [
                view.screen(corners[index], centre),
                view.screen(corners[(index + 1) % corners.len()], centre),
            ],
            stroke,
        );
    }
}

/// Paints the ghost arc the arc tool is drawing, at `stroke`.
///
/// The tool keeps its points and its circle in **millimetres**, like every point it reads;
/// [`paint_edge`] reads **metres** (the draft's own unit), so the two ends and the circle are
/// scaled together here - the ghost is the very edge the validated `section arc …` line appends,
/// never the ends of one unit on the circle of another.
fn paint_arc_ghost(
    painter: &egui::Painter,
    view: &View2d,
    centre: egui::Pos2,
    start: DVec2,
    end: DVec2,
    arc: DraftArc,
    stroke: egui::Stroke,
) {
    let (start, end, arc) = arc_ghost_metres(start, end, arc);
    paint_edge(
        painter,
        view,
        centre,
        start,
        end,
        Some(arc),
        stroke,
        ConstructionStyle::Solid,
    );
}

/// The ghost arc of the arc tool in the metres [`paint_edge`] reads: its two ends and its circle
/// scaled together from the millimetres the tool works in. Both ends sit on the scaled circle
/// (`|end - center| == radius`), so the painted arc ends exactly where the edge will.
fn arc_ghost_metres(start: DVec2, end: DVec2, arc: DraftArc) -> (DVec2, DVec2, DraftArc) {
    (
        start / MM_PER_M,
        end / MM_PER_M,
        DraftArc {
            center: arc.center / MM_PER_M,
            radius: arc.radius / MM_PER_M,
            ccw: arc.ccw,
        },
    )
}

/// Paints the ghost of the curve a radius edit in hand would make, at the radius `radius` (in
/// metres): the circle about its centre, or the arc the radius gives an arc edge - a fillet
/// re-cut at its corner, a circle segment scaled about its centre - what the `section radius …`
/// line validated will set.
#[allow(clippy::too_many_arguments)]
fn paint_radius_ghost(
    painter: &egui::Painter,
    view: &View2d,
    centre: egui::Pos2,
    draft: &SectionDraft,
    target: RadiusTarget,
    radius: f64,
    display: SectionDisplay,
    ghost: egui::Color32,
) {
    let stroke = egui::Stroke::new(display.line_width(), ghost);
    match target {
        RadiusTarget::Circle(id) => {
            let Some(circle) = draft.circles().get(id) else {
                return;
            };
            let center = draft.circle_center(*circle) * MM_PER_M;
            let screen_radius = (radius * MM_PER_M) as f32 * view.zoom();
            if screen_radius > 0.0 {
                painter.circle_stroke(view.screen(center, centre), screen_radius, stroke);
            }
        }
        RadiusTarget::Line(id) => {
            let Ok(plan) = draft.radius_plan(id, radius) else {
                return;
            };
            paint_edge(
                painter,
                view,
                centre,
                plan.first,
                plan.second,
                Some(plan.arc),
                stroke,
                ConstructionStyle::Solid,
            );
        }
    }
}

/// How the fields of the block are drawn: the crosshair's span, colours and plates, and the names
/// of the `From start`, `Radius`, `Angle` and `Distance` rows and of the two line prompts.
#[derive(Debug, Clone, Copy)]
struct FieldStyle<'a> {
    /// The span, colour, text and plate settings of the crosshair.
    display: CursorDisplay,
    /// The colour scheme, for the plate of a field that was never reached.
    colors: GuiColors,
    /// The name of the captured edge's one field, already translated (`From start`).
    from_start: &'a str,
    /// The name of the circle tool's radius field, the fillet tool's size and the radius edit's
    /// `Radius` field, already translated (`Radius`).
    radius: &'a str,
    /// The name of the arc tool's sweep field, already translated (`Angle`).
    angle: &'a str,
    /// The name of the chamfer tool's size field, already translated (`Distance`).
    distance: &'a str,
    /// The prompt of the fillet tool's first step, already translated (`Select 1st line`).
    select_first: &'a str,
    /// The prompt of the fillet tool's second step, already translated (`Select 2nd line`).
    select_second: &'a str,
}

/// The gesture whose fields the block beside the crosshair shows.
#[derive(Debug, Clone, Copy)]
enum Fields<'a> {
    /// The line or point tool: `Y`/`Z`, the ortho axis distance, `From start` - or the polar or
    /// delta pair the session's input mode asks for after the first point.
    Line(&'a LineTool),
    /// The rectangle tool: `Y`/`Z` for the two opposite corners (or the input mode's pair from
    /// the first corner), `From start` on a dragged edge's capture.
    Rectangle(&'a RectangleTool),
    /// The circle tool: the point block while it picks a point (the input mode's pair from the
    /// point before it), or the one `Radius` field of the centre+radius method's second step.
    Circle(&'a CircleTool),
    /// The arc tool: the point block while it picks a point (the input mode's pair from the
    /// point before it), or the one `Angle` field of the start-centre-angle method's last step
    /// with the live sweep from the start ray to the crosshair ray, in degrees.
    Arc(&'a ArcTool, Option<f64>),
    /// The fillet tool: the prompt of the line it asks for, or its one `Radius`/`Distance` field
    /// with the live distance from the corner to the crosshair, in millimetres.
    Fillet(&'a FilletTool, Option<f64>),
    /// The radius edit in hand: its one `Radius` field with the live distance from the curve's
    /// centre to the crosshair, in millimetres.
    Radius(&'a RadiusEdit, Option<f64>),
    /// A point a gesture asks for - the move's or the copy's origin, the rotate centre, the scale
    /// base, an axis point of the symmetry: the translated prompt and the live `Y`/`Z`.
    Pick(&'a SectionOrigin, &'a str),
    /// One named field whose value the crosshair drives - the rotate's `Angle`, the scale's
    /// `Factor` or the offset's `Dist` - or a field the crosshair does not drive, such as the
    /// local-density `Factor` (the field is the default increase until something is typed).
    Value(&'a str, &'a Axis, f64),
    /// One prompt row alone - the `Select items` a modifier parked in its *select items* step
    /// asks for, with no field to type into.
    Prompt(&'a str),
}

/// The block a modifier gesture in hand shows beside the crosshair: the point it asks for (its
/// prompt and the live `Y`/`Z`) or the one `Angle`/`Factor` field the crosshair drives.
fn modifier_fields<'a>(
    draft: &SectionDraft,
    picked: &SectionSelection,
    edit: Option<&'a ModifierEdit>,
    live: DVec2,
    t: &'a crate::i18n::Translations,
) -> Option<Fields<'a>> {
    Some(match edit? {
        ModifierEdit::Rotate(rotate) => match rotate.center {
            None => Fields::Pick(&rotate.pick, t.cursor_select_center),
            Some(center) => Fields::Value(
                t.cursor_angle,
                &rotate.field,
                rotate_angle(center, rotate_reference(draft, picked, center), live),
            ),
        },
        ModifierEdit::Scale(scale) => match scale.base {
            None => Fields::Pick(&scale.pick, t.cursor_select_base),
            Some(base) => Fields::Value(
                t.cursor_factor,
                &scale.field,
                scale_factor(live, base, scale.reference),
            ),
        },
        ModifierEdit::Symmetry(symmetry) => match symmetry.first {
            None => Fields::Pick(&symmetry.pick, t.cursor_select_axis_first),
            Some(_) => Fields::Pick(&symmetry.pick, t.cursor_select_axis_second),
        },
        ModifierEdit::Offset(offset) => Fields::Value(
            t.cursor_dist,
            &offset.field,
            offset_distance(draft, picked, live),
        ),
    })
}

/// Rings the picked points and repaints the picked lines and circles in one colour pair.
///
/// The 2D answer to the 3D overlay's emphasis: a point wears the node hover or selection ring (the
/// marker plus the extra diameter the 3D view gives it), a line the beam line's colour at the
/// line's own width plus the extra one, and a circle its own circumference the same way - so a
/// pick reads exactly as it does in 3D. A **construction** object keeps its line type under the
/// highlight: the pick is painted in the hover or selection colour, over the very dashes (or
/// dots, or solid line) the user chose for construction objects
/// (`sections construction style`), so the highlight never turns a construction object into a
/// contour one.
#[allow(clippy::too_many_arguments)]
fn paint_picks(
    painter: &egui::Painter,
    view: &View2d,
    centre: egui::Pos2,
    draft: &SectionDraft,
    points: impl Iterator<Item = usize>,
    lines: impl Iterator<Item = usize>,
    circles: impl Iterator<Item = usize>,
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
    let line_stroke = egui::Stroke::new(display.line_width() + line_extra, line_color);
    let construction_style = display.construction_style();
    for id in lines {
        let Some(line) = draft.lines().get(id) else {
            continue;
        };
        let style = if line.construction {
            construction_style
        } else {
            ConstructionStyle::Solid
        };
        paint_draft_edge(painter, view, centre, draft, *line, line_stroke, style);
    }
    for id in circles {
        let Some(circle) = draft.circles().get(id) else {
            continue;
        };
        let center = draft.circle_center(*circle);
        if circle.construction {
            paint_circle_curve(
                painter,
                view,
                centre,
                center,
                circle.radius,
                line_stroke,
                construction_style,
            );
        } else {
            let screen_radius = (circle.radius * MM_PER_M) as f32 * view.zoom();
            if screen_radius > 0.0 {
                painter.circle_stroke(
                    view.screen(center * MM_PER_M, centre),
                    screen_radius,
                    line_stroke,
                );
            }
        }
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
/// `select window crossing|window fill` set: a dashed perimeter with the fill inside it.
fn paint_band(painter: &egui::Painter, band: &SectionBand, style: SelectionWindowDisplay) {
    match band {
        SectionBand::Pressed { .. } => {}
        SectionBand::Rectangle { anchor, current } => {
            let (color, fill) = match SectionSelectMode::of(*anchor, *current) {
                SectionSelectMode::Crossing => (style.crossing_color(), style.crossing_fill()),
                SectionSelectMode::Window => (style.window_color(), style.window_fill()),
            };
            let rect = egui::Rect::from_two_pos(*anchor, *current);
            painter.rect_filled(rect, egui::CornerRadius::ZERO, fill);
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
///
/// The geometry is the **plan** the command applies: a point or line move through
/// [`SectionDraft::move_plan`] (an arc edge carried whole translates, one whose end moved is
/// refitted through its old midpoint), an arc handle through [`SectionDraft::arc_handle_plan`]
/// (the edge refitted through its two ends and the handle's target, or the whole circle
/// translated), with the handle itself drawn at its target.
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
    // The moved geometry keeps its own colours; the ghost colour of the node tool sets how
    // transparent the ghost is, like the 3D move tool's ghost.
    let alpha = ghost_alpha(nodes.ghost_color());
    let shift = delta / MM_PER_M;
    let target = (movement.origin + delta) / MM_PER_M;
    if movement.kind == SectionMoveKind::Copy {
        // The copy gesture: the ghost is the geometry `section copy by` adds - the picked points
        // and lines translated by the displacement the fields describe. The originals stay where
        // they are, under the draft drawn above.
        let lines: Vec<usize> = picked.lines().iter().copied().collect();
        let plan = draft.copy_plan(
            &picked.moved(draft),
            &lines,
            &PlaneTransform::translation(shift),
        );
        paint_copy_ghost(painter, view, centre, &plan, display, alpha);
        return;
    }
    let (points, arcs, handle) = match movement.pivot {
        SectionPivot::ArcMiddle(line) => {
            let Ok(plan) = draft.arc_handle_plan(line, ArcHandle::Middle, target) else {
                return;
            };
            (plan.points, plan.arcs, Some(ArcHandle::Middle))
        }
        SectionPivot::ArcCenter(line) => {
            let Ok(plan) = draft.arc_handle_plan(line, ArcHandle::Center, target) else {
                return;
            };
            (plan.points, plan.arcs, Some(ArcHandle::Center))
        }
        _ => {
            let moved = picked.moved(draft);
            let plan = draft.move_plan(&moved, shift);
            (plan.points, plan.arcs, None)
        }
    };
    let at = |id: usize, point: DVec2| -> DVec2 {
        points
            .iter()
            .find(|(moved, _)| *moved == id)
            .map_or(point, |(_, at)| *at)
    };
    let arc_of = |index: usize, before: Option<DraftArc>| -> Option<DraftArc> {
        arcs.iter()
            .find(|(line, _)| *line == index)
            .map_or(before, |(_, after)| *after)
    };
    let line_color = display.line_color().gamma_multiply(alpha);
    let stroke = egui::Stroke::new(display.line_width(), line_color);
    for (index, line) in draft.lines().iter().enumerate() {
        let (start, end) = draft.line_points(*line);
        paint_edge(
            painter,
            view,
            centre,
            at(line.start, start),
            at(line.end, end),
            arc_of(index, line.arc),
            stroke,
            ConstructionStyle::Solid,
        );
    }
    for circle in draft.circles() {
        // A moved centre carries its circle along, at the ghost transparency.
        let center = draft.circle_center(*circle)
            + if points.iter().any(|(id, _)| *id == circle.center) {
                shift
            } else {
                DVec2::ZERO
            };
        let screen_radius = (circle.radius * MM_PER_M) as f32 * view.zoom();
        painter.circle_stroke(
            view.screen(center * MM_PER_M, centre),
            screen_radius,
            egui::Stroke::new(display.line_width(), line_color),
        );
    }
    let radius = display.point_size() * 0.5 * view.zoom();
    if radius > 0.0 {
        for (_, at) in &points {
            painter.circle_filled(
                view.screen(*at * MM_PER_M, centre),
                radius,
                display.point_color().gamma_multiply(alpha),
            );
        }
    }
    if let Some(handle) = handle {
        paint_handle(
            painter,
            view,
            centre,
            handle,
            target,
            display.handle_size(),
            display.handle_color().gamma_multiply(alpha),
        );
    }
}

/// Paints the geometry a copy adds (`CopyPlan`) at the ghost transparency: its points, the edges
/// between them (arc edges on their circles) and the circles it copies - the ghost of `section
/// copy by` and the mirrored copy of `section symmetry`.
fn paint_copy_ghost(
    painter: &egui::Painter,
    view: &View2d,
    centre: egui::Pos2,
    plan: &CopyPlan,
    display: SectionDisplay,
    alpha: f32,
) {
    let stroke = egui::Stroke::new(
        display.line_width(),
        display.line_color().gamma_multiply(alpha),
    );
    let at = |id: usize| plan.points.get(id).copied().unwrap_or(DVec2::ZERO);
    for line in &plan.lines {
        paint_edge(
            painter,
            view,
            centre,
            at(line.start),
            at(line.end),
            line.arc,
            stroke,
            ConstructionStyle::Solid,
        );
    }
    for circle in &plan.circles {
        let screen_radius = (circle.radius * MM_PER_M) as f32 * view.zoom();
        if screen_radius > 0.0 {
            painter.circle_stroke(
                view.screen(at(circle.center) * MM_PER_M, centre),
                screen_radius,
                stroke,
            );
        }
    }
    let radius = display.point_size() * 0.5 * view.zoom();
    if radius > 0.0 {
        for point in &plan.points {
            painter.circle_filled(
                view.screen(*point * MM_PER_M, centre),
                radius,
                display.point_color().gamma_multiply(alpha),
            );
        }
    }
}

/// Paints the picked geometry where a similarity transform would take it (`section rotate`,
/// `section scale`), at the ghost transparency - the twin of [`paint_move_ghost`] for the
/// transforms, drawing the very plan the command applies.
#[allow(clippy::too_many_arguments)]
fn paint_transform_ghost(
    painter: &egui::Painter,
    view: &View2d,
    centre: egui::Pos2,
    draft: &SectionDraft,
    picked: &SectionSelection,
    transform: &PlaneTransform,
    display: SectionDisplay,
    alpha: f32,
) {
    let plan = draft.transform_plan(&picked.moved(draft), transform);
    let stroke = egui::Stroke::new(
        display.line_width(),
        display.line_color().gamma_multiply(alpha),
    );
    for (index, line) in draft.lines().iter().enumerate() {
        let (start, end) = draft.line_points(*line);
        paint_edge(
            painter,
            view,
            centre,
            plan.point_at(line.start, start),
            plan.point_at(line.end, end),
            plan.arc_of(index, line.arc),
            stroke,
            ConstructionStyle::Solid,
        );
    }
    for (index, circle) in draft.circles().iter().enumerate() {
        let center = plan.point_at(circle.center, draft.circle_center(*circle));
        let screen_radius = (plan.radius_of(index, circle.radius) * MM_PER_M) as f32 * view.zoom();
        if screen_radius > 0.0 {
            painter.circle_stroke(
                view.screen(center * MM_PER_M, centre),
                screen_radius,
                stroke,
            );
        }
    }
    let radius = display.point_size() * 0.5 * view.zoom();
    if radius > 0.0 {
        for (_, at) in &plan.points {
            painter.circle_filled(
                view.screen(*at * MM_PER_M, centre),
                radius,
                display.point_color().gamma_multiply(alpha),
            );
        }
    }
}

/// Draws a dashed ghost line between two points of the canvas, in millimetres: the symmetry axis
/// during its second point pick and the rotate's reference ray.
fn paint_ghost_axis(
    painter: &egui::Painter,
    view: &View2d,
    centre: egui::Pos2,
    from: DVec2,
    to: DVec2,
    stroke: egui::Stroke,
) {
    let line = [view.screen(from, centre), view.screen(to, centre)];
    for shape in egui::Shape::dashed_line(&line, stroke, GHOST_DASH, GHOST_GAP) {
        painter.add(shape);
    }
}

/// Rings the point a rotate or a scale turns about, in millimetres, at the ghost transparency.
fn paint_ghost_mark(
    painter: &egui::Painter,
    view: &View2d,
    centre: egui::Pos2,
    at: DVec2,
    display: SectionDisplay,
    alpha: f32,
) {
    painter.circle_stroke(
        view.screen(at, centre),
        display.point_size() * 0.5 * view.zoom() + CAPTURE_RING,
        egui::Stroke::new(RING_STROKE, display.point_color().gamma_multiply(alpha)),
    );
}

/// Paints the ghost of the modifier gesture in hand: the geometry turned about its centre
/// (`section rotate`) or scaled about its base (`section scale`), the dashed axis and the mirrored
/// copy of the selection (`section symmetry`), the offset copy at the distance the `Dist` field
/// reads (`section offset`). The erase mode paints no ghost - its hover highlight is all the
/// feedback it needs.
#[allow(clippy::too_many_arguments)]
fn paint_modifier_ghost(
    painter: &egui::Painter,
    view: &View2d,
    centre: egui::Pos2,
    draft: &SectionDraft,
    picked: &SectionSelection,
    edit: &ModifierEdit,
    cursor: Option<DVec2>,
    display: SectionDisplay,
    beams: BeamDisplay,
) {
    let alpha = ghost_alpha(beams.ghost_color());
    let ghost = line_ghost_stroke(display, beams);
    match edit {
        ModifierEdit::Rotate(rotate) => {
            let (Some(center), Some(live)) = (rotate.center, cursor) else {
                return;
            };
            let reference = rotate_reference(draft, picked, center);
            let live_angle = rotate_angle(center, reference, live);
            let degrees = rotate
                .field
                .parsed(live_angle, parse_degrees)
                .unwrap_or(live_angle);
            let transform = PlaneTransform::rotate(center / MM_PER_M, degrees.to_radians());
            paint_transform_ghost(
                painter, view, centre, draft, picked, &transform, display, alpha,
            );
            if let Some(direction) = reference {
                let reach = (live - center).length().max(MINOR_MM);
                paint_ghost_axis(
                    painter,
                    view,
                    centre,
                    center,
                    center + direction * reach,
                    ghost,
                );
            }
            paint_ghost_mark(painter, view, centre, center, display, alpha);
        }
        ModifierEdit::Scale(scale) => {
            let (Some(base), Some(live)) = (scale.base, cursor) else {
                return;
            };
            let live_factor = scale_factor(live, base, scale.reference);
            let factor = scale
                .field
                .parsed(live_factor, parse_factor)
                .unwrap_or(live_factor);
            if factor <= 0.0 {
                return;
            }
            let transform = PlaneTransform::scale(base / MM_PER_M, factor);
            paint_transform_ghost(
                painter, view, centre, draft, picked, &transform, display, alpha,
            );
            paint_ghost_mark(painter, view, centre, base, display, alpha);
        }
        ModifierEdit::Symmetry(symmetry) => {
            let (Some(first), Some(live)) = (symmetry.first, cursor) else {
                return;
            };
            if (live - first).length() <= 1e-9 {
                return;
            }
            paint_ghost_axis(painter, view, centre, first, live, ghost);
            let lines: Vec<usize> = picked.lines().iter().copied().collect();
            let plan = draft.copy_plan(
                &picked.moved(draft),
                &lines,
                &PlaneTransform::mirror(first / MM_PER_M, live / MM_PER_M),
            );
            paint_copy_ghost(painter, view, centre, &plan, display, alpha);
        }
        ModifierEdit::Offset(offset) => {
            let Some(live) = cursor else {
                return;
            };
            let live_distance = offset_distance(draft, picked, live);
            let Some(distance) = offset.field.parsed(live_distance, parse_millimetres) else {
                return;
            };
            if distance.abs() <= 1e-9 {
                return;
            }
            let points = picked.moved(draft);
            let lines: Vec<usize> = picked.lines().iter().copied().collect();
            if let Ok(plan) = draft.offset_plan(&points, &lines, distance / MM_PER_M) {
                paint_copy_ghost(painter, view, centre, &plan, display, alpha);
            }
        }
    }
}

/// Draws the moved object's fields: `Dist` and `θ` on the free plane (`!` polar), `ΔY` and `ΔZ`
/// on a capture (`@` relative), `Y` and `Z` in absolute mode, one `Dist` along the ortho axis -
/// the 3D move block's own rows, in the section's own units.
fn paint_move_fields(
    ctx: &egui::Context,
    area: egui::Rect,
    movement: &SectionMove,
    live: &MoveLive,
    at: egui::Pos2,
    display: CursorDisplay,
    colors: GuiColors,
) {
    let fields = movement.fields_mode();
    let rows = match fields {
        SectionFields::Axis => ONE_ROW,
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
            match fields {
                SectionFields::Plane => {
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
                SectionFields::Relative => {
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
                SectionFields::Absolute => {
                    row(
                        ui,
                        "Y",
                        &movement.fields[0],
                        movement.origin.x + live.offset.x,
                        display,
                        colors,
                    );
                    row(
                        ui,
                        "Z",
                        &movement.fields[1],
                        movement.origin.y + live.offset.y,
                        display,
                        colors,
                    );
                }
                SectionFields::Axis => row(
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

/// Paints the fields beside the crosshair: the two coordinates, the one distance of a lock or
/// the one `Radius` of the circle.
///
/// This is the section editor's twin of the 3D crosshair's block: `Y` and `Z` in millimetres
/// while nothing is locked, one field labelled `+Y`/`-Y`/`+Z`/`-Z` while `snap ortho` confines the
/// edge, one `From start` field while `snap beam` captured a drawn line or circle, one `Radius`
/// field while the circle tool reads the radius of the centre it holds or the radius edit reads
/// it from a circle's centre, a fillet's corner or the centre of the circle a circle segment
/// runs on, and one `Angle` field while the arc tool's start-centre-angle method reads the sweep
/// about the centre.
fn paint_fields(
    ctx: &egui::Context,
    area: egui::Rect,
    at: egui::Pos2,
    fields: Fields<'_>,
    live: DVec2,
    style: FieldStyle<'_>,
) {
    let display = style.display;
    let colors = style.colors;
    // The `Radius` row of the circle's second step; every other step is the point block.
    let radius = match fields {
        Fields::Circle(circle) => circle.radius_step().map(|center| center.distance(live)),
        Fields::Line(_)
        | Fields::Rectangle(_)
        | Fields::Arc(..)
        | Fields::Fillet(..)
        | Fields::Radius(..)
        | Fields::Pick(..)
        | Fields::Value(..)
        | Fields::Prompt(_) => None,
    };
    let tool = match fields {
        Fields::Line(tool) => Some(tool),
        Fields::Rectangle(rectangle) => Some(&rectangle.pick),
        Fields::Circle(circle) => Some(&circle.pick),
        Fields::Arc(arc, None) => Some(&arc.pick),
        Fields::Arc(_, Some(_))
        | Fields::Fillet(..)
        | Fields::Radius(..)
        | Fields::Pick(..)
        | Fields::Value(..)
        | Fields::Prompt(_) => None,
    };
    // Every point block - the line tool's far end and the picks of the rectangle, the circle
    // and the arc - reads the session's input mode (`Auto` follows the aim geometry).
    let layout = tool.map(|tool| tool.fields_mode());
    let ortho = tool.and_then(|tool| tool.ortho_row(live));
    // The fillet tool's block is always one row (a prompt or its size), the radius edit's is its
    // one `Radius` field, the arc tool's angle step its one `Angle` field, a modifier's value is
    // its one field, the `Select items` prompt is one row, and a point pick's is the prompt and
    // its two coordinates. A point block is one row under the ortho lock or on a captured curve,
    // and two rows otherwise.
    let rows = match (fields, tool) {
        (Fields::Pick(..), _) => ORIGIN_ROWS,
        (Fields::Value(..), _) | (Fields::Prompt(_), _) => ONE_ROW,
        (Fields::Arc(_, Some(_)), _) => ONE_ROW,
        (Fields::Fillet(..), None) | (Fields::Radius(..), None) => ONE_ROW,
        _ if radius.is_some() => ONE_ROW,
        _ if matches!(layout, Some(LineFields::Ortho | LineFields::FromStart)) => ONE_ROW,
        _ => FIELD_ROWS,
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
            // The fillet, the point-pick and the prompt-only blocks size themselves to their
            // prompt; every other block is one fixed width, so its digits never move it.
            if !matches!(
                fields,
                Fields::Fillet(..) | Fields::Pick(..) | Fields::Prompt(_)
            ) {
                ui.set_width(BLOCK_WIDTH);
            }
            ui.spacing_mut().item_spacing.y = ROW_GAP;
            if let Fields::Prompt(prompt) = fields {
                prompt_row(ui, prompt, display, colors);
                return;
            }
            if let Fields::Pick(pick, prompt) = fields {
                prompt_row(ui, prompt, display, colors);
                row(ui, "Y", &pick.fields[0], live.x, display, colors);
                row(ui, "Z", &pick.fields[1], live.y, display, colors);
                return;
            }
            if let Fields::Value(label, axis, live_value) = fields {
                row(ui, label, axis, live_value, display, colors);
                return;
            }
            if let Fields::Fillet(fillet, distance) = fields {
                match fillet.stage() {
                    // The two line steps ask for the line under the crosshair by name.
                    FilletStage::FirstLine => prompt_row(ui, style.select_first, display, colors),
                    FilletStage::SecondLine => prompt_row(ui, style.select_second, display, colors),
                    // The size step reads `Radius` (a fillet) or `Distance` (a chamfer): the
                    // distance from the corner to the crosshair while nothing is typed, and what
                    // the user typed once something is.
                    FilletStage::Size => {
                        let label = match fillet.method {
                            FilletMethod::Fillet => style.radius,
                            FilletMethod::Chamfer => style.distance,
                        };
                        row(
                            ui,
                            label,
                            &fillet.size,
                            distance.unwrap_or(0.0),
                            display,
                            colors,
                        );
                    }
                }
                return;
            }
            if let Fields::Radius(edit, distance) = fields {
                // One field, named `Radius`: the distance from the curve's centre to the
                // crosshair while nothing is typed, and what the user typed once something is.
                row(
                    ui,
                    style.radius,
                    &edit.field,
                    distance.unwrap_or(0.0),
                    display,
                    colors,
                );
                return;
            }
            if let Fields::Arc(arc, sweep) = fields
                && let Some(degrees) = sweep
            {
                // One field, named `Angle`: the counter-clockwise sweep from the start ray to the
                // crosshair, in degrees, while nothing is typed - and what the user typed once
                // something is. Every point step of the arc tool is the point block, below.
                row(ui, style.angle, &arc.angle, degrees, display, colors);
                return;
            }
            let Some(tool) = tool else {
                return;
            };
            if let Some(distance) = radius
                && let Fields::Circle(circle) = fields
            {
                // One field, named `Radius`: the distance from the centre to the crosshair while
                // nothing is typed, and what the user typed once something is.
                row(ui, style.radius, &circle.radius, distance, display, colors);
                return;
            }
            let Some(layout) = layout else {
                return;
            };
            match layout {
                LineFields::FromStart => {
                    let Some(line) = tool.line else {
                        return;
                    };
                    row(
                        ui,
                        style.from_start,
                        &tool.fields[0],
                        line.distance(),
                        display,
                        colors,
                    );
                }
                LineFields::Ortho => {
                    let Some((direction, distance)) = ortho else {
                        return;
                    };
                    row(
                        ui,
                        direction.label(),
                        &tool.fields[0],
                        distance,
                        display,
                        colors,
                    );
                }
                LineFields::Polar => {
                    let origin = tool.mode_origin().unwrap_or(DVec2::ZERO);
                    let offset = live - origin;
                    row(
                        ui,
                        MOVE_DISTANCE,
                        &tool.fields[0],
                        offset.length(),
                        display,
                        colors,
                    );
                    row(
                        ui,
                        MOVE_ANGLE,
                        &tool.fields[1],
                        offset.y.atan2(offset.x).to_degrees(),
                        display,
                        colors,
                    );
                }
                LineFields::Relative => {
                    let origin = tool.mode_origin().unwrap_or(DVec2::ZERO);
                    let offset = live - origin;
                    row(
                        ui,
                        MOVE_OFFSETS[0],
                        &tool.fields[0],
                        offset.x,
                        display,
                        colors,
                    );
                    row(
                        ui,
                        MOVE_OFFSETS[1],
                        &tool.fields[1],
                        offset.y,
                        display,
                        colors,
                    );
                }
                LineFields::Absolute => {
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
    for (step, colour) in [(MINOR_MM, grid.colors.minor), (major, grid.colors.major)] {
        if step as f32 * view.zoom() < GRID_MIN_PIXELS {
            continue;
        }
        paint_level(painter, view, centre, min, max, step, major, colour);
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
    use crate::model::{MESH_CHORD, SplitKind};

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
        // The wheel scrolls up to zoom in, the direction the 3D view's wheel has.
        assert!(
            zoomed.zoom > before.zoom,
            "scrolling up must zoom in: {} -> {}",
            before.zoom,
            zoomed.zoom
        );

        // The zoom stays inside its range whatever the wheel does.
        let mut wild = before;
        wild.zoom_by(100_000.0);
        assert!(wild.zoom >= ZOOM_MIN);
        wild.zoom_by(-100_000.0);
        assert!(wild.zoom <= ZOOM_MAX);
    }

    #[test]
    fn fit_to_centres_the_box_and_leaves_a_margin_on_every_side() {
        let pane = egui::vec2(400.0, 300.0);
        let mut view = View2d::default();
        view.fit_to((DVec2::new(0.0, 0.0), DVec2::new(200.0, 100.0)), pane);
        assert_eq!(view.focus, DVec2::new(100.0, 50.0));
        // The width is the tight side: the pane less the margin on both sides, over 200 mm.
        let expected = 400.0 * (1.0 - 2.0 * FIT_MARGIN) / 200.0;
        assert!(
            (view.zoom - expected).abs() < 1e-4,
            "zoom {} is not {expected}",
            view.zoom
        );
        // Both corners stay inside the pane, a margin short of its edges.
        let bounds = egui::Rect::from_center_size(centre(), pane);
        for corner in [DVec2::new(0.0, 0.0), DVec2::new(200.0, 100.0)] {
            let at = view.screen(corner, centre());
            assert!(
                at.x >= bounds.left() + 400.0 * FIT_MARGIN - 0.01
                    && at.x <= bounds.right() - 400.0 * FIT_MARGIN + 0.01,
                "{corner:?} left the pane's width: {at:?}"
            );
            assert!(
                at.y >= bounds.top() + 300.0 * FIT_MARGIN - 0.01
                    && at.y <= bounds.bottom() - 300.0 * FIT_MARGIN + 0.01,
                "{corner:?} left the pane's height: {at:?}"
            );
        }

        // A box taller than it is wide is fitted on its height instead.
        let mut tall = View2d::default();
        tall.fit_to((DVec2::new(-50.0, 0.0), DVec2::new(50.0, 200.0)), pane);
        assert_eq!(tall.focus, DVec2::new(0.0, 100.0));
        let expected = 300.0 * (1.0 - 2.0 * FIT_MARGIN) / 200.0;
        assert!(
            (tall.zoom - expected).abs() < 1e-4,
            "zoom {} is not {expected}",
            tall.zoom
        );
    }

    #[test]
    fn fit_to_keeps_the_roll_and_measures_the_box_turned() {
        let pane = egui::vec2(400.0, 300.0);
        let mut view = View2d {
            roll: FRAC_PI_2,
            ..View2d::default()
        };
        view.fit_to((DVec2::new(-50.0, -20.0), DVec2::new(50.0, 20.0)), pane);
        // The fit never turns the plane: the user's roll is the view the box is fitted into.
        assert_eq!(view.roll, FRAC_PI_2);
        assert_eq!(view.focus, DVec2::ZERO);
        // A quarter turn puts the 100 mm width along the pane's height and the 40 mm height
        // along its width.
        let expected =
            (400.0 * (1.0 - 2.0 * FIT_MARGIN) / 40.0).min(300.0 * (1.0 - 2.0 * FIT_MARGIN) / 100.0);
        assert!(
            (view.zoom - expected).abs() < 1e-4,
            "zoom {} is not {expected}",
            view.zoom
        );
    }

    #[test]
    fn fit_to_a_lone_point_keeps_a_finite_zoom() {
        let mut view = View2d::default();
        let at = DVec2::new(35.0, -20.0);
        view.fit_to((at, at), egui::vec2(400.0, 300.0));
        assert_eq!(view.focus, at);
        let expected = 300.0 * (1.0 - 2.0 * FIT_MARGIN) / FIT_MIN_EXTENT as f32;
        assert!(
            (view.zoom - expected).abs() < 1e-3,
            "zoom {} is not {expected}",
            view.zoom
        );
        assert!(view.zoom.is_finite() && view.zoom <= ZOOM_MAX);
    }

    #[test]
    fn the_bounds_hold_every_object_the_canvas_draws() {
        // An empty draft has no bounds at all.
        assert_eq!(draft_bounds(&SectionDraft::new("E".to_owned())), None);

        // A line to (100, 0) and a circle centred on (200, 50) of radius 30.
        let mut draft = SectionDraft::new("B".to_owned());
        draft.push_line(DVec2::ZERO, DVec2::new(0.1, 0.0));
        draft.push_circle(DVec2::new(0.2, 0.05), 0.03);
        assert_eq!(
            draft_bounds(&draft),
            Some((DVec2::new(0.0, 0.0), DVec2::new(230.0, 80.0))),
            "the circle's rim must be inside the box, not only its centre"
        );

        // An arc edge bulging past its chord: the half turn over the top from (-50, 0) to
        // (50, 0) reaches (0, 50), which neither end of the chord holds.
        let mut arc_draft = SectionDraft::new("A".to_owned());
        let from = DVec2::new(-0.05, 0.0);
        let to = DVec2::new(0.05, 0.0);
        let arc = arc_through(from, DVec2::new(0.0, 0.05), to).expect("a half turn");
        assert!(arc_draft.push_edge(from, to, Some(arc)).is_some());
        assert_eq!(
            draft_bounds(&arc_draft),
            Some((DVec2::new(-50.0, 0.0), DVec2::new(50.0, 50.0))),
            "the arc's top must be in the box, not only its two ends"
        );

        // A construction object is drawn on the canvas too, so it is in the box.
        let mut built = SectionDraft::new("G".to_owned());
        built.push_line(DVec2::ZERO, DVec2::new(0.1, 0.0));
        built.push_construction_edge(DVec2::ZERO, DVec2::new(0.0, 0.2), None);
        assert_eq!(
            draft_bounds(&built),
            Some((DVec2::new(0.0, 0.0), DVec2::new(100.0, 200.0)))
        );
    }

    #[test]
    fn zoom_all_fits_the_pane_to_the_draft_and_never_changes_it() {
        let mut view = SectionView::default();
        view.open("Bar".to_owned());
        view.pane = PaneSlot::At(egui::Rect::from_center_size(
            centre(),
            egui::vec2(400.0, 300.0),
        ));
        // Nothing drawn yet: there is nothing to fit.
        assert_eq!(view.zoom_all(), ZoomAll::Empty);

        // A rectangle of 100 x 50 mm from the origin, as four lines.
        let corners = [
            DVec2::ZERO,
            DVec2::new(0.1, 0.0),
            DVec2::new(0.1, 0.05),
            DVec2::new(0.0, 0.05),
        ];
        for index in 0..4 {
            view.push_line(corners[index], corners[(index + 1) % 4]);
        }
        let before = view.draft_state();
        let fitted = view.zoom_all();
        let ZoomAll::Fitted { focus, zoom } = fitted else {
            panic!("expected a fit, got {fitted:?}");
        };
        assert_eq!(focus, DVec2::new(50.0, 25.0));
        // The width is the tight side of the 400 x 300 pane: 400 * 0.84 for 100 mm.
        let expected = 400.0 * (1.0 - 2.0 * FIT_MARGIN) / 100.0;
        assert!(
            (zoom - expected).abs() < 1e-4,
            "zoom {zoom} is not {expected}"
        );
        // The camera was really written: the box's centre lands on the pane's centre.
        assert_eq!(view.view.focus, focus);
        assert_eq!(view.view.zoom, zoom);
        // Fitting is a view action: the draft is untouched.
        assert_eq!(view.draft_state(), before);

        // A pane hidden behind the 3D view has no size to fit into.
        view.pane = PaneSlot::Hidden;
        assert_eq!(view.zoom_all(), ZoomAll::NoPane);
    }

    /// The modes a test runs the tool under: everything off, nothing capturable.
    fn modes() -> Modes {
        Modes {
            node: false,
            middle: false,
            line: false,
            tangent: false,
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
    fn the_diameter_second_end_stays_on_the_axis_through_the_first_end() {
        let ortho = Modes {
            ortho: true,
            ..modes()
        };
        let mut tool = CircleTool::new(CircleMethod::Diameter);
        // Before the first end stands there is no axis: the first end is the pointer's point.
        assert_eq!(
            tool.pick.aim(DVec2::new(30.0, 40.0), ortho),
            DVec2::new(30.0, 40.0)
        );
        assert_eq!(tool.place(DVec2::new(30.0, 40.0)), None);
        // The second end runs the axis through the first one, and the block turns into one
        // distance field along it.
        tool.pick.hand(ortho);
        tool.pick.direction = AxisDirection::PlusZ;
        assert_eq!(tool.pick.fields_mode(), LineFields::Ortho);
        assert_eq!(
            tool.pick.aim(DVec2::new(90.0, 75.0), ortho),
            DVec2::new(30.0, 75.0)
        );
        assert_eq!(
            tool.place(DVec2::new(30.0, 75.0)),
            Some("section circle diameter 30 40 30 75".to_owned())
        );
        assert!(!tool.is_busy());
    }

    #[test]
    fn the_three_point_circle_reads_the_ortho_axis_from_the_point_before() {
        let ortho = Modes {
            ortho: true,
            ..modes()
        };
        let mut tool = CircleTool::new(CircleMethod::ThreePoints);
        assert_eq!(tool.place(DVec2::ZERO), None);
        // The second point runs the axis through the first...
        tool.pick.hand(ortho);
        tool.pick.direction = AxisDirection::PlusY;
        assert_eq!(
            tool.pick.aim(DVec2::new(70.0, 12.0), ortho),
            DVec2::new(70.0, 0.0)
        );
        assert_eq!(tool.place(DVec2::new(70.0, 0.0)), None);
        // ... and the third through the second.
        assert_eq!(tool.pick.vector_origin, Some(DVec2::new(70.0, 0.0)));
        tool.pick.direction = AxisDirection::PlusZ;
        assert_eq!(
            tool.pick.aim(DVec2::new(75.0, 40.0), ortho),
            DVec2::new(70.0, 40.0)
        );
        assert_eq!(
            tool.place(DVec2::new(70.0, 40.0)),
            Some("section circle 3points 0 0 70 0 70 40".to_owned())
        );
        assert!(!tool.is_busy());
    }

    #[test]
    fn the_three_point_arc_and_the_centre_pick_read_the_ortho_lock() {
        let ortho = Modes {
            ortho: true,
            ..modes()
        };
        // A three-point arc: the middle point runs the axis through the start, the end through
        // the point before it.
        let mut arc = ArcTool::new(ArcMethod::ThreePoints);
        assert_eq!(arc.place(DVec2::ZERO), None);
        arc.pick.hand(ortho);
        arc.pick.direction = AxisDirection::PlusY;
        assert_eq!(
            arc.pick.aim(DVec2::new(80.0, 9.0), ortho),
            DVec2::new(80.0, 0.0)
        );
        assert_eq!(arc.place(DVec2::new(80.0, 0.0)), None);
        assert_eq!(arc.pick.vector_origin, Some(DVec2::new(80.0, 0.0)));
        arc.pick.direction = AxisDirection::MinusZ;
        assert_eq!(
            arc.pick.aim(DVec2::new(85.0, -40.0), ortho),
            DVec2::new(80.0, -40.0)
        );
        assert_eq!(
            arc.place(DVec2::new(80.0, -40.0)),
            Some("section arc 3points 0 0 80 0 80 -40".to_owned())
        );
        // Start, centre, end: the centre pick runs the axis through the start, so the centre
        // lands straight under it - and the end pick keeps the axis through the centre.
        let mut arc = ArcTool::new(ArcMethod::StartCenterEnd);
        assert_eq!(arc.place(DVec2::new(0.0, 50.0)), None);
        arc.pick.hand(ortho);
        arc.pick.direction = AxisDirection::MinusZ;
        assert_eq!(
            arc.pick.aim(DVec2::new(12.0, 20.0), ortho),
            DVec2::new(0.0, 20.0)
        );
        assert_eq!(arc.place(DVec2::new(0.0, 20.0)), None);
        assert_eq!(arc.pick.first, Some(DVec2::new(0.0, 20.0)));
        // The end pick is read on the axis through the centre too: a pick off the axis is pulled
        // back onto the centre (no arc), while the opposite ray makes the half turn.
        assert_eq!(arc.place(DVec2::new(60.0, 20.0)), None);
        assert_eq!(
            arc.place(DVec2::new(0.0, -20.0)),
            Some("section arc start center end 0 50 0 20 0 -20".to_owned())
        );
    }

    #[test]
    fn the_second_symmetry_point_stays_on_the_axis_through_the_first() {
        let draft = line_draft();
        let ortho = Modes {
            ortho: true,
            ..modes()
        };
        // The symmetry's second axis point runs the ortho axis through the first, so the mirror
        // axis is the horizontal or the vertical one.
        let mut pick = SectionOrigin {
            axis_origin: Some(DVec2::new(20.0, 30.0)),
            direction: AxisDirection::PlusZ,
            ..SectionOrigin::default()
        };
        assert_eq!(
            pick.aim(DVec2::new(70.0, 55.0), ortho),
            DVec2::new(20.0, 55.0)
        );
        // `snap grid` rounds the distance along the axis - the point stays on it - while the free
        // plane rounds both coordinates.
        let grid = Modes {
            ortho: true,
            grid: true,
            ..modes()
        };
        assert_eq!(
            pick.aim(DVec2::new(70.0, 55.0), grid),
            DVec2::new(20.0, 60.0)
        );
        let free_grid = Modes {
            grid: true,
            ..modes()
        };
        assert_eq!(
            pick.aim(DVec2::new(70.0, 55.0), free_grid),
            DVec2::new(70.0, 60.0)
        );
        // A typed field still owns its coordinate...
        pick.fields[0] = Axis::Locked(5.0);
        assert_eq!(
            pick.aim(DVec2::new(70.0, 55.0), ortho),
            DVec2::new(5.0, 55.0)
        );
        // ... and an object snap under the pointer wins over the axis.
        let snapped = Modes {
            node: true,
            ortho: true,
            radius: 8.0,
            ..modes()
        };
        let mut pick = SectionOrigin {
            axis_origin: Some(DVec2::new(20.0, 30.0)),
            direction: AxisDirection::PlusZ,
            ..SectionOrigin::default()
        };
        pick.capture(&draft, DVec2::new(99.0, 1.0), snapped);
        assert_eq!(pick.node, Some(DVec2::new(100.0, 0.0)));
        assert_eq!(
            pick.aim(DVec2::new(99.0, 1.0), snapped),
            DVec2::new(100.0, 0.0)
        );
        // The first point of a gesture has no axis to run along.
        assert_eq!(
            SectionOrigin::default().aim(DVec2::new(70.0, 55.0), ortho),
            DVec2::new(70.0, 55.0)
        );
    }

    #[test]
    fn the_rotate_angle_and_the_scale_factor_crosshair_stay_on_their_axis() {
        let view = View2d::default();
        let centre = egui::pos2(200.0, 200.0);
        let ortho = Modes {
            ortho: true,
            ..modes()
        };
        let origin = DVec2::new(10.0, 20.0);
        let mut direction = AxisDirection::PlusY;
        // A pointer to the right of the origin picks `+Y`: the crosshair stays on that axis, at
        // the pointer's distance along it.
        let raw = DVec2::new(60.0, 50.0);
        let position = view.screen(raw, centre);
        assert_eq!(
            aim_axis(raw, origin, &mut direction, ortho, &view, centre, position),
            DVec2::new(60.0, 20.0)
        );
        assert_eq!(direction, AxisDirection::PlusY);
        // Above the origin the axis turns to `+Z`, and the `Angle` field reads the right angle
        // that turns the reference ray onto it.
        let raw = DVec2::new(30.0, 80.0);
        let position = view.screen(raw, centre);
        let on_axis = aim_axis(raw, origin, &mut direction, ortho, &view, centre, position);
        assert_eq!(on_axis, DVec2::new(10.0, 80.0));
        assert_eq!(direction, AxisDirection::PlusZ);
        assert_eq!(rotate_angle(origin, Some(DVec2::X), on_axis), 90.0);
        // Without the lock the crosshair is the pointer, and the axis it kept is left alone.
        assert_eq!(
            aim_axis(
                DVec2::new(44.0, 55.0),
                origin,
                &mut direction,
                modes(),
                &view,
                centre,
                position
            ),
            DVec2::new(44.0, 55.0)
        );
        assert_eq!(direction, AxisDirection::PlusZ);
    }

    #[test]
    fn the_fillet_size_and_the_radius_edit_read_their_axis_through_the_corner() {
        let view = View2d::default();
        let centre = egui::pos2(200.0, 200.0);
        let ortho = Modes {
            ortho: true,
            ..modes()
        };
        // A fillet's size step stands on the corner its two lines share.
        let mut draft = SectionDraft::new("L".to_owned());
        draft.push_line(DVec2::ZERO, DVec2::new(0.1, 0.0));
        draft.push_line(DVec2::new(0.1, 0.0), DVec2::new(0.1, 0.1));
        let corner = draft.shared_point(0, 1).expect("the lines meet");
        let corner = draft.points()[corner] * MM_PER_M;
        assert_eq!(corner, DVec2::new(100.0, 0.0));
        let mut direction = AxisDirection::PlusZ;
        let raw = DVec2::new(110.0, 60.0);
        let position = view.screen(raw, centre);
        let on_axis = aim_axis(raw, corner, &mut direction, ortho, &view, centre, position);
        assert_eq!(on_axis, DVec2::new(100.0, 60.0));
        assert_eq!(
            direction,
            AxisDirection::PlusZ,
            "the pointer is above the corner"
        );
        // A radius edit measures from the centre of the circle it changes.
        let mut draft = SectionDraft::new("C".to_owned());
        draft.push_circle(DVec2::new(0.03, 0.04), 0.02);
        let anchor = radius_anchor(&draft, RadiusTarget::Circle(0)).expect("the circle is there");
        assert_eq!(anchor * MM_PER_M, DVec2::new(30.0, 40.0));
    }

    #[test]
    fn an_object_snap_turns_a_modifier_crosshair_like_a_creation_tool() {
        let view = View2d::default();
        let centre = egui::pos2(200.0, 200.0);
        let draft = line_draft();
        let modes = Modes {
            node: true,
            middle: true,
            line: true,
            radius: 8.0,
            ..modes()
        };
        let ortho = Modes {
            ortho: true,
            ..modes
        };
        let origin = DVec2::new(50.0, 0.0);
        let mut crosshair = Crosshair::default();

        // Near the line's far end the crosshair stands on the end, exactly as a creation tool's.
        let raw = DVec2::new(101.0, 1.0);
        let position = view.screen(raw, centre);
        crosshair.capture(&draft, raw, modes);
        assert_eq!(crosshair.captured(), Some(DVec2::new(100.0, 0.0)));
        assert_eq!(
            crosshair.aim(raw, Some(origin), modes, &view, centre, position),
            DVec2::new(100.0, 0.0)
        );

        // A capture wins over the ortho axis as well...
        crosshair.capture(&draft, raw, ortho);
        assert_eq!(
            crosshair.aim(raw, Some(origin), ortho, &view, centre, position),
            DVec2::new(100.0, 0.0)
        );

        // ... and with nothing under the pointer the axis aims it: the pointer projected onto
        // the axis through the point the gesture holds.
        let raw = DVec2::new(120.0, 40.0);
        let position = view.screen(raw, centre);
        crosshair.capture(&draft, raw, ortho);
        assert_eq!(crosshair.captured(), None);
        assert_eq!(
            crosshair.aim(raw, Some(origin), ortho, &view, centre, position),
            DVec2::new(120.0, 0.0)
        );
        assert_eq!(crosshair.direction, AxisDirection::PlusY);

        // A middle answers when no end is in reach, and the point along the edge when neither is.
        let raw = DVec2::new(50.0, 2.0);
        crosshair.capture(&draft, raw, modes);
        assert_eq!(crosshair.captured(), Some(DVec2::new(50.0, 0.0)));
        let raw = DVec2::new(30.0, 1.0);
        crosshair.capture(
            &draft,
            raw,
            Modes {
                middle: false,
                ..modes
            },
        );
        assert!(crosshair.curve.is_some(), "the beam lock holds the edge");
        let snapped = crosshair.captured().expect("the edge is captured");
        assert!(
            (snapped - DVec2::new(30.0, 0.0)).length() < 1e-6,
            "{snapped:?}"
        );

        // With no capture, no axis and no point in hand the crosshair is the pointer itself.
        let mut bare = Crosshair::default();
        bare.clear();
        let position = view.screen(raw, centre);
        assert_eq!(bare.aim(raw, None, modes, &view, centre, position), raw);
    }

    #[test]
    fn the_axis_lock_is_armed_only_for_a_gesture_that_holds_a_point() {
        let mut view = SectionView::default();
        view.open("S".to_owned());
        view.push_line(DVec2::ZERO, DVec2::new(0.1, 0.0));
        view.push_line(DVec2::new(0.1, 0.0), DVec2::new(0.1, 0.1));
        view.push_circle(DVec2::new(0.05, 0.05), 0.01);

        // Nothing in hand is the selection mode: no axis.
        assert!(!view.axis_lock());

        // The point tool holds no point, whatever its picker was left with.
        view.set_tool(Some(SectionTool::Point));
        view.tool.vector_origin = Some(DVec2::ZERO);
        assert!(!view.axis_lock());

        // The line's chain holds its point once its first point stands.
        view.set_tool(Some(SectionTool::Line));
        assert!(!view.axis_lock());
        view.tool.first = Some(DVec2::ZERO);
        assert!(view.axis_lock());

        // The rectangle holds its first corner, but its second is the opposite one: an axis
        // through the first would collapse it, so the lock stays off.
        view.set_tool(Some(SectionTool::Rectangle));
        view.rectangle.first = Some(DVec2::ZERO);
        view.rectangle.pick.vector_origin = Some(DVec2::ZERO);
        assert!(!view.axis_lock());

        // The circle's picks run the axis through the point they placed, the radius step through
        // its centre.
        view.set_tool(Some(SectionTool::Circle));
        assert!(!view.axis_lock());
        view.circle.pick.vector_origin = Some(DVec2::ZERO);
        assert!(view.axis_lock());
        view.circle.pick.vector_origin = None;
        view.circle.points = vec![DVec2::ZERO];
        view.circle.pick.first = Some(DVec2::ZERO);
        assert!(view.axis_lock(), "the radius step stands on the centre");

        // The arc's point picks read it the same way.
        view.set_tool(Some(SectionTool::Arc));
        assert!(!view.axis_lock());
        view.arc.pick.vector_origin = Some(DVec2::ZERO);
        assert!(view.axis_lock());

        // The fillet only once its two lines make a corner - the point the size step reads.
        view.set_tool(Some(SectionTool::Fillet));
        view.fillet.first = Some(0);
        assert!(!view.axis_lock());
        view.fillet.second = Some(1);
        assert!(view.axis_lock());

        // The modifiers: the symmetry's first axis point, the rotate's centre and the scale's
        // base once taken - never an origin pick or the offset's distance.
        view.set_tool(None);
        view.set_selection(BTreeSet::from([0]), BTreeSet::new(), BTreeSet::new());
        view.arm_modifier(SectionModifier::Symmetry);
        assert!(!view.axis_lock());
        let Some(ModifierEdit::Symmetry(symmetry)) = view.modifier.as_mut() else {
            panic!("the symmetry gesture is in hand");
        };
        symmetry.first = Some(DVec2::ZERO);
        assert!(view.axis_lock());
        view.arm_modifier(SectionModifier::Rotate);
        assert!(!view.axis_lock());
        let Some(ModifierEdit::Rotate(rotate)) = view.modifier.as_mut() else {
            panic!("the rotate gesture is in hand");
        };
        rotate.center = Some(DVec2::ZERO);
        assert!(view.axis_lock());
        view.arm_modifier(SectionModifier::Scale);
        assert!(!view.axis_lock());
        let Some(ModifierEdit::Scale(scale)) = view.modifier.as_mut() else {
            panic!("the scale gesture is in hand");
        };
        scale.base = Some(DVec2::ZERO);
        assert!(view.axis_lock());
        view.arm_modifier(SectionModifier::Offset);
        assert!(!view.axis_lock(), "the offset measures off the geometry");
        view.arm_modifier(SectionModifier::Move);
        assert!(!view.axis_lock(), "an origin pick has no point yet");

        // A move in flight holds the point it grabbed, so the ortho lock follows it.
        view.grab = Some(SectionMove::grab(SectionPivot::Point(0), DVec2::ZERO));
        assert!(view.axis_lock(), "a move in flight holds its grabbed point");

        // The radius edit runs its axis through the centre of the curve it changes.
        view.arm_radius(RadiusTarget::Circle(0))
            .expect("the circle is on the draft");
        assert!(view.axis_lock());
    }

    #[test]
    fn the_point_tool_reads_the_middle_and_beam_locks() {
        // Every drawing tool snaps to a line and to a line's middle - the point tool included:
        // its crosshair captures the middle of a drawn edge and a point along it, exactly like
        // the line tool's far end (the 3D point tool reads the same two locks). Only the ortho
        // axis needs a point the tool holds, so the point tool leaves it off.
        let snap = SnapSettings {
            grid: true,
            node: true,
            middle: true,
            beam: true,
            tangent: false,
            ortho: true,
            radius: 10.0,
        };
        let point = drawing_modes(&snap, 5.0, false);
        assert!(point.node && point.middle && point.line && point.grid);
        assert!(!point.ortho, "the point tool holds no axis origin");
        assert!(drawing_modes(&snap, 5.0, true).ortho);

        // With the point tool's locks a point placed beside a drawn edge lands on its middle or
        // on the edge itself, never on the free pointer.
        let draft = edge();
        let mut tool = LineTool::default();
        tool.capture(&draft, DVec2::new(50.0, 1.0), point);
        assert_eq!(tool.middle, Some(DVec2::new(50.0, 0.0)));
        let live = tool.aim(DVec2::new(50.0, 1.0), point);
        assert_eq!(tool.point(live), Some(DVec2::new(50.0, 0.0)));
        tool.capture(&draft, DVec2::new(30.0, 1.0), point);
        assert!(tool.line.is_some());
        let live = tool.aim(DVec2::new(30.0, 1.0), point);
        assert_eq!(tool.point(live), Some(DVec2::new(30.0, 0.0)));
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
        assert!((line.point() - DVec2::new(30.0, 0.0)).length() < 1e-6);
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
    fn the_line_tool_captures_the_tangent_point_of_a_circle() {
        // A circle of 10 mm about the origin and an edge in hand that starts 20 mm out on +Y.
        let mut draft = SectionDraft::new("C".to_owned());
        draft.push_circle(DVec2::ZERO, 0.01);
        // The tangent points from `(20, 0)` sit at `(5, ±8.660)` millimetres.
        let upper = DVec2::new(5.0, 10.0 * 3.0_f64.sqrt() / 2.0);
        let mode = Modes {
            tangent: true,
            radius: 3.0,
            ..modes()
        };
        let mut tool = LineTool {
            first: Some(DVec2::new(20.0, 0.0)),
            ..LineTool::default()
        };

        // The pointer near the top of the circle takes the upper tangent point, and the crosshair
        // stands on it - the edge in hand would touch the circle instead of crossing it.
        tool.capture(&draft, DVec2::new(5.0, 10.5), mode);
        let tangent = tool.tangent.expect("the tangency is captured");
        assert!((tangent - upper).abs().max_element() < 1e-9, "{tangent:?}");
        assert!(tool.captured(), "a tangent capture is an object snap");
        assert_eq!(
            tool.line, None,
            "the tangent point wins over the whole edge"
        );
        assert_eq!(tool.aim(DVec2::new(5.0, 10.5), mode), tangent);
        assert_eq!(tool.point(tangent), Some(tangent));

        // An object snap wins over the ortho lock: with both on, the crosshair still stands on
        // the tangent point instead of on the axis through the first point.
        let with_ortho = Modes {
            ortho: true,
            ..mode
        };
        tool.hand(with_ortho);
        tool.capture(&draft, DVec2::new(5.0, 10.5), with_ortho);
        assert_eq!(tool.aim(DVec2::new(5.0, 10.5), with_ortho), tangent);

        // `snap tangent` off leaves the circle to the beam lock (its circumference).
        let tangent_off = Modes {
            tangent: false,
            line: true,
            ..mode
        };
        tool.capture(&draft, DVec2::new(5.0, 10.5), tangent_off);
        assert_eq!(tool.tangent, None);
        assert!(tool.line.is_some(), "snap beam takes the circle");
    }

    #[test]
    fn the_tangent_capture_yields_to_nodes_and_middles() {
        // The same circle, and a short edge whose middle and two ends sit right under the pointer
        // at `(5, 10.5)` - so every capture is in reach at once.
        let mut draft = SectionDraft::new("C".to_owned());
        draft.push_circle(DVec2::ZERO, 0.01);
        draft.push_line(DVec2::new(0.004, 0.0105), DVec2::new(0.006, 0.0105));
        let pointer = DVec2::new(5.0, 10.5);
        let mut tool = LineTool {
            first: Some(DVec2::new(20.0, 0.0)),
            ..LineTool::default()
        };
        let tangent = Modes {
            tangent: true,
            radius: 3.0,
            ..modes()
        };

        // `snap tangent` alone captures the tangent point.
        tool.capture(&draft, pointer, tangent);
        assert!(tool.tangent.is_some());
        assert_eq!((tool.node, tool.middle), (None, None));

        // A middle under the pointer wins over the tangent point ...
        let with_middle = Modes {
            middle: true,
            ..tangent
        };
        tool.capture(&draft, pointer, with_middle);
        assert_eq!(tool.middle, Some(pointer));
        assert_eq!(tool.tangent, None);

        // ... and an end wins over both - the precision the user sees on screen.
        let all = Modes {
            node: true,
            ..with_middle
        };
        tool.capture(&draft, pointer, all);
        assert!(tool.node.is_some());
        assert_eq!((tool.middle, tool.tangent), (None, None));
    }

    #[test]
    fn the_tangent_capture_needs_a_first_point_and_a_free_field() {
        let snap = SnapSettings {
            tangent: true,
            ..SnapSettings::default()
        };
        let mode = drawing_modes(&snap, 3.0, true);
        assert!(mode.tangent, "the mode reads `snap tangent`");

        let mut draft = SectionDraft::new("C".to_owned());
        draft.push_circle(DVec2::ZERO, 0.01);
        let pointer = DVec2::new(5.0, 10.5);

        // Nothing is drawn yet: there is no first point to be tangent from.
        let mut tool = LineTool::default();
        tool.capture(&draft, pointer, mode);
        assert_eq!(tool.tangent, None);

        // A locked field still owns its coordinate, so the capture stays off.
        tool.first = Some(DVec2::new(20.0, 0.0));
        tool.fields[0] = Axis::Locked(5.0);
        tool.capture(&draft, pointer, mode);
        assert_eq!(
            (tool.node, tool.middle, tool.tangent, tool.line),
            (None, None, None, None)
        );

        // A line with no circle or arc edge in the draft has nothing to be tangent to.
        let mut straight = SectionDraft::new("L".to_owned());
        straight.push_line(DVec2::ZERO, DVec2::new(0.1, 0.0));
        let mut free = LineTool {
            first: Some(DVec2::new(20.0, 0.0)),
            ..LineTool::default()
        };
        free.capture(&straight, DVec2::new(20.0, 1.0), mode);
        assert_eq!(free.tangent, None);
    }

    #[test]
    fn the_tangent_capture_wears_the_tangent_glyph() {
        // The canvas mark is the status bar's Tangent icon: a circle with a line touching it at
        // 45 degrees, drawn at the captured point.
        let at = egui::pos2(40.0, 50.0);
        let display = CursorDisplay::default();
        let shapes = painted(|ui| paint_tangent_capture(ui.painter(), at, display));
        let circle = shapes.iter().find_map(|shape| match shape {
            egui::Shape::Circle(circle) => Some((circle.center, circle.radius)),
            _ => None,
        });
        let (center, radius) = circle.expect("the tangent mark draws its circle");
        assert_eq!(center, at, "the circle is centred on the captured point");
        assert!((radius - CAPTURE_RING).abs() < 1e-6, "{radius}");
        assert!(
            shapes
                .iter()
                .any(|shape| matches!(shape, egui::Shape::LineSegment { .. })),
            "the tangent mark draws its line"
        );
    }

    #[test]
    fn a_captured_edge_places_a_typed_distance_from_its_start() {
        let mut tool = LineTool {
            line: Some(CurveSnap::Line {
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
    fn the_line_tool_reads_the_far_end_in_the_input_mode() {
        // Once the first point stands, the session's input mode chooses how the far end is
        // read: `!` polar (Dist/θ from the first point), `@` relative (ΔY/ΔZ) or `#` absolute
        // (Y/Z). `Auto` follows the aim geometry (`Y`/`Z` on the free plane).
        let first = DVec2::new(10.0, 20.0);
        let live = DVec2::new(40.0, 60.0); // 30 mm in Y and 40 mm in Z from the first point
        let mut tool = LineTool {
            first: Some(first),
            ..LineTool::default()
        };
        assert_eq!(tool.fields_mode(), LineFields::Absolute);
        assert_eq!(tool.point(live), Some(live));

        // `!` polar: `Dist` + `θ`, the angle in degrees from `+Y` towards `+Z`.
        tool.set_vector_mode(InputMode::Polar);
        assert_eq!(tool.fields_mode(), LineFields::Polar);
        let point = tool.point(live).expect("both polar fields are live");
        assert!((point - live).length() < 1e-9, "{point:?} vs {live:?}");
        // A typed distance and angle place the polar point ...
        tool.fields[0] = Axis::Locked(50.0);
        tool.fields[1] = Axis::Locked(90.0);
        let point = tool.point(live).expect("both polar fields are locked");
        let expected = DVec2::new(first.x, first.y + 50.0);
        assert!((point - expected).length() < 1e-9, "{point:?}");
        // ... and the locked fields hold the crosshair on it.
        assert!((tool.aim(live, modes()) - expected).length() < 1e-9);
        // One locked field leaves the other to the pointer: Dist 50 at the pointer's angle.
        tool.fields[1] = Axis::Entering(None);
        let aimed = tool.aim(live, modes());
        assert!(((aimed - first).length() - 50.0).abs() < 1e-9, "{aimed:?}");
        let point = tool.point(aimed).expect("both polar fields are numbers");
        assert!((point - aimed).length() < 1e-9, "{point:?} vs {aimed:?}");

        // `@` relative: `ΔY` + `ΔZ` from the first point; a typed delta wins for its field.
        tool.fields = fresh();
        tool.set_vector_mode(InputMode::Relative);
        assert_eq!(tool.fields_mode(), LineFields::Relative);
        assert_eq!(tool.point(live), Some(live));
        tool.fields[0] = Axis::Entering(Some("-15".to_owned()));
        assert_eq!(tool.point(live), Some(DVec2::new(first.x - 15.0, live.y)));
        // `,` locks `ΔY` at what is typed and hands over; `,` on `ΔZ` places.
        tool.fields = fresh();
        assert!(!tool.apply(Stroke::Type('7'), live));
        assert!(!tool.apply(Stroke::Next, live));
        assert_eq!(tool.fields[0], Axis::Locked(7.0));
        assert_eq!(tool.fields[1], Axis::Entering(None));
        assert!(tool.apply(Stroke::Next, live));
        let point = tool.point(live).expect("both deltas are locked");
        assert_eq!(point, DVec2::new(first.x + 7.0, live.y));

        // `#` absolute: the `Y`/`Z` block.
        tool.fields = fresh();
        tool.set_vector_mode(InputMode::Absolute);
        assert_eq!(tool.fields_mode(), LineFields::Absolute);
        tool.fields[0] = Axis::Locked(15.0);
        assert_eq!(tool.point(live), Some(DVec2::new(15.0, live.y)));

        // A change of mode restarts the fields once the first point stands; before it there
        // is no origin, so the mode changes nothing and the block stays `Y`/`Z`.
        let mut open = LineTool::default();
        assert!(!open.apply(Stroke::Type('5'), live));
        open.set_vector_mode(InputMode::Polar);
        assert_eq!(open.fields[0], Axis::Entering(Some("5".to_owned())));
        assert_eq!(open.fields_mode(), LineFields::Absolute);
        open.first = Some(first);
        open.set_vector_mode(InputMode::Relative);
        assert_eq!(open.fields, fresh());
        assert_eq!(open.fields_mode(), LineFields::Relative);
    }

    #[test]
    fn a_manual_input_mode_overrides_the_aim_geometry_of_the_line_tool() {
        // `Auto` keeps the line tool's own layouts: `From start` on a captured curve, the ortho
        // field on the axis, and `Y`/`Z` free. A manual mode replaces them, while the pointer
        // still aims through the snapping geometry.
        let first = DVec2::new(10.0, 20.0);
        let mut tool = LineTool {
            first: Some(first),
            line: Some(CurveSnap::Line {
                start: DVec2::ZERO,
                end: DVec2::new(100.0, 0.0),
                point: DVec2::new(30.0, 0.0),
            }),
            ..LineTool::default()
        };
        assert_eq!(tool.fields_mode(), LineFields::FromStart);
        tool.set_vector_mode(InputMode::Polar);
        assert_eq!(tool.fields_mode(), LineFields::Polar);
        tool.set_vector_mode(InputMode::Auto);
        tool.line = None;
        tool.ortho = true;
        tool.direction = AxisDirection::PlusZ;
        assert_eq!(tool.fields_mode(), LineFields::Ortho);

        // `snap ortho` still aims the pointer on its axis under a manual mode; the fields read
        // that aim relative to the first point.
        tool.set_vector_mode(InputMode::Relative);
        assert_eq!(tool.fields_mode(), LineFields::Relative);
        let aimed = tool.aim(DVec2::new(first.x + 25.0, first.y + 40.0), modes());
        assert_eq!(aimed, DVec2::new(first.x, first.y + 40.0));
        assert_eq!(tool.point(aimed), Some(aimed));

        // Without a first point every mode is the plain block: the point tool and the other
        // picks (whose own line tools are never stamped) keep their point block.
        let mut tool = LineTool::default();
        tool.set_vector_mode(InputMode::Polar);
        assert_eq!(tool.fields_mode(), LineFields::Absolute);
        assert_eq!(tool.point(DVec2::new(3.0, 4.0)), Some(DVec2::new(3.0, 4.0)));
    }

    #[test]
    fn the_menu_queues_the_documented_lines() {
        // The menu is a binding, never a back door: each item is the line a user can type.
        assert_eq!(SECTION_CLOSE_COMMAND, "section close");
        assert_eq!(SECTION_MOVE_COMMAND, "section move");
        assert_eq!(SECTION_CENTER_COMMAND, "section center cog");
        assert_eq!(DELETE_COMMAND, "delete");
    }

    /// The canvas widget of the editor in a headless pass: the same `interact` the section view
    /// makes, over the rectangle the test's pointer clicks in.
    fn headless_canvas(ui: &mut egui::Ui) -> egui::Response {
        ui.interact(
            egui::Rect::from_min_max(egui::pos2(10.0, 10.0), egui::pos2(390.0, 290.0)),
            egui::Id::new("test_section_canvas"),
            egui::Sense::click_and_drag(),
        )
    }

    /// The text the fields block paints for `fields` over the point `live`, after the area has
    /// run its passes.
    fn field_captions(fields: Fields<'_>, live: DVec2) -> Vec<String> {
        let ctx = egui::Context::default();
        let area = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 600.0));
        let input = egui::RawInput {
            screen_rect: Some(area),
            ..Default::default()
        };
        let t = Language::English.translations();
        let mut painted = Vec::new();
        for _ in 0..2 {
            let mut output = ctx.run_ui(input.clone(), |ui| {
                paint_fields(
                    ui.ctx(),
                    area,
                    egui::pos2(300.0, 300.0),
                    fields,
                    live,
                    FieldStyle {
                        display: CursorDisplay::default(),
                        colors: GuiColors::default(),
                        from_start: t.cursor_from_start,
                        radius: t.cursor_radius,
                        angle: t.cursor_angle,
                        distance: t.cursor_distance,
                        select_first: t.cursor_select_first_line,
                        select_second: t.cursor_select_second_line,
                    },
                );
            });
            output.textures_delta.clear();
            painted = output
                .shapes
                .iter()
                .filter_map(|clipped| match &clipped.shape {
                    egui::Shape::Text(text) => Some(text.galley.text().to_owned()),
                    _ => None,
                })
                .collect();
        }
        painted
    }

    #[test]
    fn the_line_tool_block_names_the_fields_of_its_input_mode() {
        let first = DVec2::new(10.0, 20.0);
        let live = DVec2::new(40.0, 60.0);
        let mut tool = LineTool {
            first: Some(first),
            ..LineTool::default()
        };
        // `Auto` free: the two absolute coordinates.
        let absolute = field_captions(Fields::Line(&tool), live);
        assert!(absolute.contains(&"Y".to_owned()), "{absolute:?}");
        assert!(absolute.contains(&"Z".to_owned()), "{absolute:?}");

        // `!` polar: `Dist` and `θ`.
        tool.set_vector_mode(InputMode::Polar);
        let polar = field_captions(Fields::Line(&tool), live);
        assert!(polar.contains(&MOVE_DISTANCE.to_owned()), "{polar:?}");
        assert!(polar.contains(&MOVE_ANGLE.to_owned()), "{polar:?}");
        assert!(!polar.contains(&"Y".to_owned()), "{polar:?}");

        // `@` relative: the two deltas.
        tool.set_vector_mode(InputMode::Relative);
        let relative = field_captions(Fields::Line(&tool), live);
        for letter in MOVE_OFFSETS {
            assert!(
                relative.contains(&letter.to_owned()),
                "{letter} is missing: {relative:?}"
            );
        }
        assert!(
            !relative.contains(&MOVE_DISTANCE.to_owned()),
            "{relative:?}"
        );

        // `#` absolute: `Y` and `Z`.
        tool.set_vector_mode(InputMode::Absolute);
        let absolute = field_captions(Fields::Line(&tool), live);
        assert!(absolute.contains(&"Y".to_owned()), "{absolute:?}");
        assert!(absolute.contains(&"Z".to_owned()), "{absolute:?}");

        // The first point has no origin: a manual mode still shows `Y` and `Z` there.
        let mut open = LineTool::default();
        open.set_vector_mode(InputMode::Polar);
        let first_point = field_captions(Fields::Line(&open), live);
        assert!(first_point.contains(&"Y".to_owned()), "{first_point:?}");
        assert!(first_point.contains(&"Z".to_owned()), "{first_point:?}");
    }

    /// The text labels of one headless egui pass, each with the rectangle it took.
    fn painted_text(output: &egui::FullOutput) -> Vec<(String, egui::Rect)> {
        output
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text) => Some((
                    text.galley.text().to_owned(),
                    egui::Rect::from_min_size(text.pos, text.galley.size()),
                )),
                _ => None,
            })
            .collect()
    }

    /// One headless pass with the canvas' right-click menu in `state`, `events` feeding the
    /// pointer: answers the labels the pass painted and the command the menu asked for.
    fn menu_pass(
        ctx: &egui::Context,
        input: &mut egui::RawInput,
        events: Vec<egui::Event>,
        state: SectionMenuState,
    ) -> (Vec<(String, egui::Rect)>, Option<String>) {
        input.events = events;
        let mut asked = None;
        let mut output = ctx.run_ui(input.clone(), |ui| {
            let response = headless_canvas(ui);
            let (_open, command) = section_menu(
                ui.ctx(),
                &response,
                MenuSettings::default(),
                Language::English,
                state,
            );
            asked = command;
        });
        output.textures_delta.clear();
        (painted_text(&output), asked)
    }

    /// The labels of a headless canvas' right-click menu for `state`, opened by a real secondary
    /// click on the canvas.
    fn menu_labels(state: SectionMenuState) -> Vec<String> {
        let ctx = egui::Context::default();
        let at = egui::pos2(100.0, 100.0);
        let modifiers = egui::Modifiers::default();
        let mut input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(400.0, 300.0),
            )),
            ..Default::default()
        };
        // Hover, the right press and its release, then one pass with the menu open.
        let mut labels = Vec::new();
        for events in [
            vec![egui::Event::PointerMoved(at)],
            vec![egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Secondary,
                pressed: true,
                modifiers,
            }],
            vec![egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Secondary,
                pressed: false,
                modifiers,
            }],
            Vec::new(),
        ] {
            let (painted, _) = menu_pass(&ctx, &mut input, events, state);
            labels = painted.into_iter().map(|(text, _)| text).collect();
        }
        labels
    }

    #[test]
    fn the_context_menu_always_offers_center_on_cog() {
        let t = Language::English.translations();
        for state in [
            SectionMenuState {
                selected: false,
                centrable: true,
                fittable: true,
                savable: true,
                radius: None,
            },
            SectionMenuState {
                selected: true,
                centrable: true,
                fittable: true,
                savable: true,
                radius: None,
            },
            SectionMenuState {
                selected: false,
                centrable: false,
                fittable: true,
                savable: true,
                radius: None,
            },
            SectionMenuState {
                selected: true,
                centrable: false,
                fittable: true,
                savable: true,
                radius: None,
            },
        ] {
            let labels = menu_labels(state);
            // The pick shapes the menu...
            let (present, absent): (&[&str], &[&str]) = if state.selected {
                (
                    &[t.menu_node_move, t.menu_node_delete],
                    &[t.section_menu_close_contour],
                )
            } else {
                (
                    &[t.section_menu_close_contour],
                    &[t.menu_node_move, t.menu_node_delete],
                )
            };
            for &item in present {
                assert!(
                    labels.iter().any(|label| label == item),
                    "`{item}` is not painted in {state:?}: {labels:?}"
                );
            }
            for &item in absent {
                assert!(
                    !labels.iter().any(|label| label == item),
                    "`{item}` is painted in {state:?}: {labels:?}"
                );
            }
            // ... and `Center on CoG` is on every shape of it, enabled or not.
            assert!(
                labels.iter().any(|label| label == t.section_center_cog),
                "`{}` is not painted in {state:?}: {labels:?}",
                t.section_center_cog
            );
        }
    }

    #[test]
    fn the_center_item_queues_section_center_cog() {
        let t = Language::English.translations();
        let ctx = egui::Context::default();
        let at = egui::pos2(100.0, 100.0);
        let modifiers = egui::Modifiers::default();
        let state = SectionMenuState {
            selected: true,
            centrable: true,
            fittable: true,
            savable: true,
            radius: None,
        };
        let mut input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(400.0, 300.0),
            )),
            ..Default::default()
        };
        let button = |pos: egui::Pos2, button: egui::PointerButton, pressed: bool| {
            egui::Event::PointerButton {
                pos,
                button,
                pressed,
                modifiers,
            }
        };
        let secondary = egui::PointerButton::Secondary;
        let primary = egui::PointerButton::Primary;
        menu_pass(&ctx, &mut input, vec![egui::Event::PointerMoved(at)], state);
        menu_pass(&ctx, &mut input, vec![button(at, secondary, true)], state);
        let (_, asked) = menu_pass(&ctx, &mut input, vec![button(at, secondary, false)], state);
        assert_eq!(asked, None, "opening the menu asks for nothing");
        let (labels, _) = menu_pass(&ctx, &mut input, Vec::new(), state);
        let target = labels
            .iter()
            .find(|(text, _)| text == t.section_center_cog)
            .map(|(_, rect)| rect.center())
            .expect("the menu offers Center on CoG");
        // A left click on the item asks for the line the user could have typed.
        menu_pass(
            &ctx,
            &mut input,
            vec![egui::Event::PointerMoved(target)],
            state,
        );
        menu_pass(&ctx, &mut input, vec![button(target, primary, true)], state);
        let (_, asked) = menu_pass(
            &ctx,
            &mut input,
            vec![button(target, primary, false)],
            state,
        );
        assert_eq!(asked.as_deref(), Some(SECTION_CENTER_COMMAND));
    }

    #[test]
    fn the_save_items_are_on_every_menu_and_queue_their_lines() {
        let t = Language::English.translations();
        // Both save items are on every shape of the menu - picked or not, enabled or not.
        for state in [
            SectionMenuState {
                selected: false,
                centrable: true,
                fittable: true,
                savable: true,
                radius: None,
            },
            SectionMenuState {
                selected: true,
                centrable: false,
                fittable: true,
                savable: false,
                radius: None,
            },
        ] {
            let labels = menu_labels(state);
            for item in [t.section_menu_save, t.section_menu_save_library] {
                assert!(
                    labels.iter().any(|label| label == item),
                    "`{item}` is not painted in {state:?}: {labels:?}"
                );
            }
        }

        // A left click on an item answers the line the user could have typed, or nothing while
        // the item is disabled.
        fn click_item(state: SectionMenuState, item: &str) -> Option<String> {
            let ctx = egui::Context::default();
            let at = egui::pos2(100.0, 100.0);
            let modifiers = egui::Modifiers::default();
            let mut input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(400.0, 300.0),
                )),
                ..Default::default()
            };
            let button = |pos: egui::Pos2, button: egui::PointerButton, pressed: bool| {
                egui::Event::PointerButton {
                    pos,
                    button,
                    pressed,
                    modifiers,
                }
            };
            let secondary = egui::PointerButton::Secondary;
            let primary = egui::PointerButton::Primary;
            menu_pass(&ctx, &mut input, vec![egui::Event::PointerMoved(at)], state);
            menu_pass(&ctx, &mut input, vec![button(at, secondary, true)], state);
            menu_pass(&ctx, &mut input, vec![button(at, secondary, false)], state);
            let (labels, _) = menu_pass(&ctx, &mut input, Vec::new(), state);
            let target = labels
                .iter()
                .find(|(text, _)| text == item)
                .map(|(_, rect)| rect.center())
                .expect("the menu offers the item");
            menu_pass(
                &ctx,
                &mut input,
                vec![egui::Event::PointerMoved(target)],
                state,
            );
            menu_pass(&ctx, &mut input, vec![button(target, primary, true)], state);
            let (_, asked) = menu_pass(
                &ctx,
                &mut input,
                vec![button(target, primary, false)],
                state,
            );
            asked
        }

        let savable = SectionMenuState {
            selected: false,
            centrable: true,
            fittable: true,
            savable: true,
            radius: None,
        };
        assert_eq!(
            click_item(savable, t.section_menu_save).as_deref(),
            Some(SECTION_SAVE_COMMAND)
        );
        assert_eq!(
            click_item(savable, t.section_menu_save_library).as_deref(),
            Some(SECTION_SAVE_LIBRARY_COMMAND)
        );

        // An open chain: both items are inert - a click queues nothing.
        let unsavable = SectionMenuState {
            savable: false,
            ..savable
        };
        assert_eq!(click_item(unsavable, t.section_menu_save), None);
        assert_eq!(click_item(unsavable, t.section_menu_save_library), None);
    }

    #[test]
    fn the_zoom_all_item_is_on_every_menu_and_queues_its_line() {
        let t = Language::English.translations();
        for state in [
            SectionMenuState {
                selected: false,
                centrable: false,
                fittable: true,
                savable: true,
                radius: None,
            },
            SectionMenuState {
                selected: true,
                centrable: false,
                fittable: true,
                savable: true,
                radius: None,
            },
            SectionMenuState {
                selected: false,
                centrable: true,
                fittable: false,
                savable: true,
                radius: None,
            },
            SectionMenuState {
                selected: true,
                centrable: true,
                fittable: false,
                savable: true,
                radius: None,
            },
        ] {
            let labels = menu_labels(state);
            assert!(
                labels.iter().any(|label| label == t.section_menu_zoom_all),
                "`{}` is not painted in {state:?}: {labels:?}",
                t.section_menu_zoom_all
            );
        }

        // A left click on the item queues the canonical line - the very line the console takes.
        let ctx = egui::Context::default();
        let at = egui::pos2(100.0, 100.0);
        let modifiers = egui::Modifiers::default();
        let state = SectionMenuState {
            selected: false,
            centrable: true,
            fittable: true,
            savable: true,
            radius: None,
        };
        let mut input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(400.0, 300.0),
            )),
            ..Default::default()
        };
        let button = |pos: egui::Pos2, button: egui::PointerButton, pressed: bool| {
            egui::Event::PointerButton {
                pos,
                button,
                pressed,
                modifiers,
            }
        };
        let secondary = egui::PointerButton::Secondary;
        let primary = egui::PointerButton::Primary;
        menu_pass(&ctx, &mut input, vec![egui::Event::PointerMoved(at)], state);
        menu_pass(&ctx, &mut input, vec![button(at, secondary, true)], state);
        menu_pass(&ctx, &mut input, vec![button(at, secondary, false)], state);
        let (labels, _) = menu_pass(&ctx, &mut input, Vec::new(), state);
        let target = labels
            .iter()
            .find(|(text, _)| text == t.section_menu_zoom_all)
            .map(|(_, rect)| rect.center())
            .expect("the menu offers Zoom All");
        menu_pass(
            &ctx,
            &mut input,
            vec![egui::Event::PointerMoved(target)],
            state,
        );
        menu_pass(&ctx, &mut input, vec![button(target, primary, true)], state);
        let (_, asked) = menu_pass(
            &ctx,
            &mut input,
            vec![button(target, primary, false)],
            state,
        );
        assert_eq!(asked.as_deref(), Some(SECTION_ZOOM_ALL_COMMAND));
    }

    #[test]
    fn a_middle_double_click_on_the_canvas_asks_for_zoom_all() {
        let ctx = egui::Context::default();
        let at = egui::pos2(200.0, 150.0);
        let modifiers = egui::Modifiers::default();
        let press = |pressed: bool| {
            vec![egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Middle,
                pressed,
                modifiers,
            }]
        };
        let mut time = 0.0_f64;
        // One pass of the canvas widget: `gap` is the time since the last pass, so the clicks of
        // one round can be kept apart from those of the next. Answers the gesture predicate with
        // the guards the canvas hands it.
        let mut pass = |gap: f64,
                        events: Vec<egui::Event>,
                        fittable: bool,
                        on_gizmo: bool,
                        menu_was_open: bool| {
            time += gap;
            let mut asked = false;
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(400.0, 300.0),
                    )),
                    time: Some(time),
                    events,
                    ..Default::default()
                },
                |ui| {
                    let response = headless_canvas(ui);
                    asked = middle_double_click_zooms(&response, fittable, on_gizmo, menu_was_open);
                },
            );
            output.textures_delta.clear();
            asked
        };

        // A warm-up pass so the hit test knows the canvas widget.
        assert!(!pass(
            0.05,
            vec![egui::Event::PointerMoved(at)],
            true,
            false,
            false
        ));
        // The first click of the pair is an ordinary middle click: it fits nothing.
        assert!(!pass(0.05, press(true), true, false, false));
        assert!(!pass(0.05, press(false), true, false, false));
        // The second click, quickly after at the same spot, is the double click: it asks for
        // the fit line.
        assert!(!pass(0.05, press(true), true, false, false));
        assert!(pass(0.05, press(false), true, false, false));

        // The same double click fits nothing on an empty draft, on the orientation gizmo, or as
        // the click that dismisses the right-click menu. A pause clears egui's click window
        // between the rounds.
        for (fittable, on_gizmo, menu_was_open) in [
            (false, false, false),
            (true, true, false),
            (true, false, true),
        ] {
            assert!(!pass(1.0, Vec::new(), true, false, false));
            assert!(!pass(0.05, press(true), true, false, false));
            assert!(!pass(0.05, press(false), true, false, false));
            assert!(!pass(0.05, press(true), true, false, false));
            assert!(
                !pass(0.05, press(false), fittable, on_gizmo, menu_was_open),
                "fittable {fittable}, on_gizmo {on_gizmo}, menu_was_open {menu_was_open}"
            );
        }
    }

    #[test]
    fn the_canvas_leaves_the_pointer_to_a_menu_of_its_own_or_of_the_chrome() {
        // A menu owns the pointer while it is up: the click that dismisses it is the menu's, not
        // the canvas'.
        assert!(pointer_owned_by_menu(true, false));
        // The `Geometry` frame's method menus are the chrome's: the canvas learns about them from
        // the pointer capture, never from a panel that sits under the pointer.
        assert!(pointer_owned_by_menu(false, true));
        assert!(pointer_owned_by_menu(true, true));
        // No menu: the pointer is the canvas'.
        assert!(!pointer_owned_by_menu(false, false));
    }

    #[test]
    fn the_origin_pick_types_locks_and_snaps_its_two_coordinates() {
        let mut origin = SectionOrigin::default();
        let live = DVec2::new(12.0, -7.0);
        assert_eq!(origin.point(live), Some(live));
        // `,` locks `Y` to the value it shows and hands the keystrokes to `Z`.
        assert!(!origin.apply(Stroke::Next, live));
        assert!(matches!(origin.fields[0], Axis::Locked(_)));
        assert!(matches!(origin.fields[1], Axis::Entering(None)));
        // The locked coordinate keeps owning its axis while `Z` follows the pointer.
        assert_eq!(
            origin.aim(DVec2::new(99.0, 5.0), modes()),
            DVec2::new(12.0, 5.0)
        );
        // `,` on the last field takes the origin, like `Enter`.
        assert!(origin.apply(Stroke::Next, live));
        assert_eq!(origin.point(live), Some(live));
        // `Enter` takes it from anywhere.
        assert!(origin.apply(Stroke::Place, live));

        // The enabled snaps capture a point; a locked field suppresses them.
        let draft = edge();
        let mut snapped = SectionOrigin::default();
        let modes = Modes {
            node: true,
            radius: 8.0,
            ..modes()
        };
        snapped.capture(&draft, DVec2::new(99.0, 1.0), modes);
        assert_eq!(snapped.node, Some(DVec2::new(100.0, 0.0)));
        assert_eq!(
            snapped.aim(DVec2::new(99.0, 1.0), modes),
            DVec2::new(100.0, 0.0)
        );
        snapped.fields[0] = Axis::Locked(50.0);
        snapped.capture(&draft, DVec2::new(99.0, 1.0), modes);
        assert_eq!(snapped.node, None, "a typed coordinate owns its axis");
    }

    #[test]
    fn arming_the_move_drops_the_tool_and_keeps_the_selection_for_the_origin_pick() {
        let mut view = SectionView::default();
        view.open("Bar".to_owned());
        view.push_line(DVec2::ZERO, DVec2::new(0.1, 0.0));
        view.set_selection(BTreeSet::from([0]), BTreeSet::new(), BTreeSet::new());
        view.arm_modifier(SectionModifier::Move);
        assert_eq!(view.armed(), None, "the origin pick is a selection gesture");
        assert!(view.origin_armed());
        assert!(view.moving(), "the status bar names the gesture");
        assert!(!view.selection().is_empty(), "the selection is what moves");
        // `Esc` drops the origin pick without a command ...
        assert!(view.cancel_gesture());
        assert!(!view.origin_armed());
        // ... and so does emptying the selection.
        view.arm_modifier(SectionModifier::Move);
        view.set_selection(BTreeSet::new(), BTreeSet::new(), BTreeSet::new());
        assert!(!view.origin_armed());

        // The move the pick starts keeps the picked origin as its pivot.
        let moved = SectionMove::grab_origin(DVec2::new(10.0, 20.0));
        assert_eq!(moved.pivot, SectionPivot::Origin);
        assert_eq!(moved.origin, DVec2::new(10.0, 20.0));
        assert!(moved.fresh);
    }

    #[test]
    fn the_centre_and_radius_method_previews_and_completes_its_circle() {
        let mut tool = CircleTool::new(CircleMethod::CenterRadius);
        // Before the centre is picked there is no circle to preview and no radius to type.
        assert!(!tool.is_busy());
        assert_eq!(tool.radius_step(), None);
        assert_eq!(tool.ghost(DVec2::new(100.0, 0.0)), None);
        assert_eq!(tool.typed_line(DVec2::new(100.0, 0.0)), None);

        // The first step picks the centre - kept in the tool, not yet a command - and the ghost
        // circle follows the crosshair: the centre and the distance to it.
        assert_eq!(tool.place(DVec2::new(10.0, 20.0)), None);
        assert!(tool.is_busy());
        assert_eq!(tool.points, [DVec2::new(10.0, 20.0)]);
        assert_eq!(tool.radius_step(), Some(DVec2::new(10.0, 20.0)));
        let (center, radius) = tool
            .ghost(DVec2::new(40.0, 60.0))
            .expect("the ghost circle is defined");
        assert_eq!(center, DVec2::new(10.0, 20.0));
        assert!((radius - 50.0).abs() < 1e-12);

        // A click on the view takes the radius from the crosshair's distance.
        assert_eq!(
            tool.place(DVec2::new(40.0, 60.0)),
            Some("section circle center 10 20 50".to_owned())
        );
        // The circle left as one line and the tool starts over for another circle.
        assert!(!tool.is_busy());
        assert!(tool.points.is_empty());
        assert_eq!(tool.ghost(DVec2::new(40.0, 60.0)), None);

        // A typed radius wins over the crosshair, and zero or a non-number makes no circle: the
        // entry stays open so the user can fix it.
        assert_eq!(tool.place(DVec2::new(0.0, 0.0)), None);
        tool.radius = Axis::Entering(Some("25".to_owned()));
        assert_eq!(
            tool.place(DVec2::new(90.0, 0.0)),
            Some("section circle center 0 0 25".to_owned())
        );
        assert_eq!(tool.place(DVec2::new(0.0, 0.0)), None);
        tool.radius = Axis::Entering(Some("0".to_owned()));
        assert_eq!(tool.place(DVec2::new(30.0, 0.0)), None);
        assert_eq!(tool.points.len(), 1, "the centre is still in hand");
        tool.radius = Axis::Entering(Some("ab".to_owned()));
        assert_eq!(tool.place(DVec2::new(30.0, 0.0)), None);
    }

    #[test]
    fn the_diameter_method_takes_two_opposite_points() {
        let mut tool = CircleTool::new(CircleMethod::Diameter);
        assert_eq!(tool.place(DVec2::ZERO), None);
        assert_eq!(tool.points, [DVec2::ZERO]);
        // The ghost circle has the first point and the crosshair as its diameter's ends.
        let (center, radius) = tool
            .ghost(DVec2::new(100.0, 0.0))
            .expect("the ghost circle is defined");
        assert_eq!(center, DVec2::new(50.0, 0.0));
        assert!((radius - 50.0).abs() < 1e-12);
        // A second point on the first makes no diameter: the step stays open.
        assert_eq!(tool.place(DVec2::ZERO), None);
        assert_eq!(tool.points.len(), 1);
        assert_eq!(
            tool.place(DVec2::new(100.0, 0.0)),
            Some("section circle diameter 0 0 100 0".to_owned())
        );
        assert!(!tool.is_busy());
        assert_eq!(tool.ghost(DVec2::new(100.0, 0.0)), None);
    }

    #[test]
    fn the_three_point_method_previews_the_circumcircle() {
        let mut tool = CircleTool::new(CircleMethod::ThreePoints);
        assert_eq!(tool.place(DVec2::ZERO), None);
        assert_eq!(tool.place(DVec2::new(100.0, 0.0)), None);
        // The ghost circle runs through the two picked points and the crosshair.
        let (center, radius) = tool
            .ghost(DVec2::new(0.0, 100.0))
            .expect("the ghost circle is defined");
        assert!((center - DVec2::new(50.0, 50.0)).abs().max_element() < 1e-9);
        assert!((radius - 50.0 * 2.0_f64.sqrt()).abs() < 1e-9);
        // Three points on one line make no circle: no ghost, and the click adds no point.
        assert_eq!(tool.ghost(DVec2::new(200.0, 0.0)), None);
        assert_eq!(tool.place(DVec2::new(200.0, 0.0)), None);
        assert_eq!(tool.points.len(), 2);
        // The third point completes the circle.
        assert_eq!(
            tool.place(DVec2::new(0.0, 100.0)),
            Some("section circle 3points 0 0 100 0 0 100".to_owned())
        );
        assert!(!tool.is_busy());
    }

    #[test]
    fn the_three_point_arc_previews_the_arc_through_its_middle_point() {
        let mut tool = ArcTool::new(ArcMethod::ThreePoints);
        // Before two points are picked there is no arc to preview.
        assert!(!tool.is_busy());
        assert_eq!(tool.ghost(DVec2::new(100.0, 0.0)), None);
        assert_eq!(tool.place(DVec2::new(100.0, 0.0)), None);
        assert_eq!(tool.ghost(DVec2::new(0.0, 100.0)), None);
        assert_eq!(tool.place(DVec2::new(0.0, 100.0)), None);
        assert_eq!(tool.points.len(), 2);
        // A point on the point before it makes no arc: the step stays open.
        assert_eq!(tool.place(DVec2::new(0.0, 100.0)), None);
        assert_eq!(tool.points.len(), 2);
        // The ghost arc runs from the start through the second point to the crosshair.
        let (start, end, arc) = tool
            .ghost(DVec2::new(-100.0, 0.0))
            .expect("the ghost arc is defined");
        assert_eq!(start, DVec2::new(100.0, 0.0));
        assert_eq!(end, DVec2::new(-100.0, 0.0));
        assert!(arc.ccw, "the middle point is on the counter-clockwise half");
        assert!((arc.radius - 100.0).abs() < 1e-9);
        // Three points on one line make no arc: no ghost, and the click adds nothing.
        assert_eq!(tool.ghost(DVec2::new(200.0, -100.0)), None);
        assert_eq!(tool.place(DVec2::new(200.0, -100.0)), None);
        assert_eq!(tool.points.len(), 2);
        // The third point completes the arc, which leaves as one line.
        assert_eq!(
            tool.place(DVec2::new(-100.0, 0.0)),
            Some("section arc 3points 100 0 0 100 -100 0".to_owned())
        );
        assert!(!tool.is_busy());
        assert_eq!(tool.ghost(DVec2::new(-100.0, 0.0)), None);
    }

    #[test]
    fn the_start_centre_end_arc_projects_the_end_onto_the_circle() {
        let mut tool = ArcTool::new(ArcMethod::StartCenterEnd);
        assert_eq!(tool.place(DVec2::new(100.0, 0.0)), None);
        // The centre must differ from the start.
        assert_eq!(tool.place(DVec2::new(100.0, 0.0)), None);
        assert_eq!(tool.points.len(), 1);
        assert_eq!(tool.place(DVec2::ZERO), None);
        assert_eq!(tool.points.len(), 2);
        assert_eq!(
            tool.pick.first,
            Some(DVec2::ZERO),
            "the ortho axis runs through the centre"
        );
        // The end pick stands beyond the circle: the ghost ends on the circle, on the pick's ray.
        let (start, end, arc) = tool
            .ghost(DVec2::new(0.0, 250.0))
            .expect("the ghost arc is defined");
        assert_eq!(start, DVec2::new(100.0, 0.0));
        assert!(
            (end - DVec2::new(0.0, 100.0)).abs().max_element() < 1e-9,
            "{end:?}"
        );
        assert!(arc.ccw);
        // An end pick on the start ray makes no arc: no ghost, no line, the step stays open.
        assert_eq!(tool.ghost(DVec2::new(250.0, 0.0)), None);
        assert_eq!(tool.place(DVec2::new(250.0, 0.0)), None);
        assert_eq!(tool.points.len(), 2);
        // The line carries the pick; the command projects it onto the circle when it runs.
        assert_eq!(
            tool.place(DVec2::new(0.0, 250.0)),
            Some("section arc start center end 100 0 0 0 0 250".to_owned())
        );
        assert!(!tool.is_busy());
    }

    #[test]
    fn the_arc_ghost_is_scaled_to_the_unit_its_circle_is_in() {
        // The tool works in millimetres and `paint_edge` reads metres: the ghost scales its ends
        // and its circle together, so its ends sit on the circle it draws - the very arc the
        // validated line appends.
        let mut tool = ArcTool::new(ArcMethod::StartCenterEnd);
        assert_eq!(tool.place(DVec2::new(100.0, 0.0)), None);
        assert_eq!(tool.place(DVec2::ZERO), None);
        let (start, end, arc) = tool
            .ghost(DVec2::new(0.0, 250.0))
            .expect("the ghost arc is defined");
        let (start, end, arc) = arc_ghost_metres(start, end, arc);
        assert!(
            (start.distance(arc.center) - arc.radius).abs() < 1e-12,
            "{start:?} on {arc:?}"
        );
        assert!(
            (end.distance(arc.center) - arc.radius).abs() < 1e-12,
            "{end:?} on {arc:?}"
        );
        // The ends and the circle are the draft's own: 100 mm about the origin.
        assert!((arc.radius - 0.1).abs() < 1e-12);
        assert!(arc.center.length() < 1e-12);
        assert!((start - DVec2::new(0.1, 0.0)).abs().max_element() < 1e-12);
        assert!((end - DVec2::new(0.0, 0.1)).abs().max_element() < 1e-9);
        // The three-point method scales the same way, and the arc through its middle point is the
        // arc the ghost paints.
        let mut three = ArcTool::new(ArcMethod::ThreePoints);
        assert_eq!(three.place(DVec2::new(100.0, 0.0)), None);
        assert_eq!(three.place(DVec2::new(0.0, 100.0)), None);
        let (start, end, arc) = three
            .ghost(DVec2::new(-100.0, 0.0))
            .expect("the ghost arc is defined");
        let (start, end, arc) = arc_ghost_metres(start, end, arc);
        assert!((start.distance(arc.center) - arc.radius).abs() < 1e-12);
        assert!((end.distance(arc.center) - arc.radius).abs() < 1e-12);
        assert!(arc.center.length() < 1e-9, "{:?}", arc.center);
        assert!((arc.radius - 0.1).abs() < 1e-9);
        let middle = arc_points(arc, start, end, 2)[1];
        assert!(
            (middle - DVec2::new(0.0, 0.1)).abs().max_element() < 1e-9,
            "the painted arc runs through the point it was drawn through: {middle:?}"
        );
    }

    #[test]
    fn the_start_centre_angle_arc_reads_its_sweep_from_the_field_or_the_crosshair() {
        let mut tool = ArcTool::new(ArcMethod::StartCenterAngle);
        assert_eq!(tool.place(DVec2::new(100.0, 0.0)), None);
        assert_eq!(tool.place(DVec2::ZERO), None);
        assert_eq!(
            tool.angle_step(),
            Some((DVec2::new(100.0, 0.0), DVec2::ZERO))
        );
        // The live sweep runs counter-clockwise from the start ray to the crosshair's ray.
        let sweep = |live: DVec2| live_sweep(DVec2::new(100.0, 0.0), DVec2::ZERO, live);
        assert!((sweep(DVec2::new(0.0, 50.0)) - 90.0).abs() < 1e-9);
        assert!((sweep(DVec2::new(0.0, -50.0)) - 270.0).abs() < 1e-9);
        assert_eq!(sweep(DVec2::ZERO), 0.0, "the centre is no direction");
        // The ghost arc is the live sweep about the centre.
        let (start, end, arc) = tool
            .ghost(DVec2::new(0.0, 250.0))
            .expect("the ghost arc is defined");
        assert_eq!(start, DVec2::new(100.0, 0.0));
        assert!(
            (end - DVec2::new(0.0, 100.0)).abs().max_element() < 1e-9,
            "{end:?}"
        );
        assert!(arc.ccw);
        // A typed sweep wins over the crosshair, signed: positive turns counter-clockwise,
        // negative clockwise.
        tool.angle = Axis::Entering(Some("-90".to_owned()));
        let (_, end, arc) = tool
            .ghost(DVec2::new(0.0, 250.0))
            .expect("the typed arc is defined");
        assert!(
            (end - DVec2::new(0.0, -100.0)).abs().max_element() < 1e-9,
            "{end:?}"
        );
        assert!(!arc.ccw, "a negative sweep turns clockwise");
        assert_eq!(
            tool.place(DVec2::new(0.0, 250.0)),
            Some("section arc start center angle 100 0 0 0 -90".to_owned())
        );
        assert!(!tool.is_busy());
        // A zero sweep, a whole turn either way and a non-number make no arc: the entry stays
        // open so the user can fix it.
        assert_eq!(tool.place(DVec2::new(100.0, 0.0)), None);
        assert_eq!(tool.place(DVec2::ZERO), None);
        for text in ["0", "360", "-360", "ab"] {
            tool.angle = Axis::Entering(Some(text.to_owned()));
            assert_eq!(tool.place(DVec2::new(0.0, 250.0)), None, "{text}");
            assert_eq!(tool.points.len(), 2, "{text}");
            assert_eq!(
                tool.angle_step(),
                Some((DVec2::new(100.0, 0.0), DVec2::ZERO)),
                "{text}"
            );
        }
        // With nothing typed the crosshair's sweep completes the arc.
        tool.angle = Axis::Entering(None);
        assert_eq!(
            tool.place(DVec2::new(0.0, 250.0)),
            Some("section arc start center angle 100 0 0 0 90".to_owned())
        );
    }

    #[test]
    fn the_view_holds_the_arc_method_and_appends_the_arc_to_the_draft() {
        let mut view = SectionView::default();
        view.open("Bar".to_owned());
        assert_eq!(view.arc_method(), ArcMethod::ThreePoints);
        view.set_tool(Some(SectionTool::Arc));
        assert_eq!(view.armed(), Some(SectionTool::Arc));

        // Choosing another method drops the arc in hand; the method it already holds is kept.
        view.arc.points = vec![DVec2::new(10.0, 20.0)];
        view.set_arc_method(ArcMethod::StartCenterEnd);
        assert_eq!(view.arc_method(), ArcMethod::StartCenterEnd);
        assert!(view.arc.points.is_empty());

        // A pushed arc becomes an arc edge with its two ends as points - the centre is not a
        // point of the draft - and it is an arc edge of the draft.
        let arc = DraftArc {
            center: DVec2::ZERO,
            radius: 0.1,
            ccw: true,
        };
        view.push_arc(DVec2::new(0.1, 0.0), DVec2::new(0.0, 0.1), arc);
        let draft = view.draft().expect("a draft is open");
        assert_eq!(draft.lines().len(), 1);
        assert_eq!(draft.lines()[0].arc, Some(arc));
        assert_eq!(draft.points().len(), 2);
        assert_eq!(view.arc_lines(), [0]);

        // An arc in hand is something `Esc` drops through the tool's own cancellation, like a
        // circle's; the method survives the cancellation.
        view.arc.points = vec![DVec2::ZERO, DVec2::new(100.0, 0.0)];
        assert!(view.cancel_line());
        assert!(view.arc.points.is_empty());
        assert_eq!(view.arc_method(), ArcMethod::StartCenterEnd);
        assert!(!view.cancel_line());
    }

    #[test]
    fn the_rectangle_tool_previews_and_completes_its_rectangle_from_two_diagonal_corners() {
        let mut tool = RectangleTool::new();
        // Before a corner is picked there is no rectangle to preview.
        assert!(!tool.is_busy());
        assert_eq!(tool.ghost(DVec2::new(100.0, 50.0)), None);
        // The first corner is kept in the tool - not yet a command.
        assert_eq!(tool.place(DVec2::new(10.0, 20.0)), None);
        assert!(tool.is_busy());
        assert_eq!(tool.first, Some(DVec2::new(10.0, 20.0)));
        // The ghost rectangle spans the first corner and the crosshair, whichever way round the
        // crosshair stands: the low corner, +Y, the high corner, +Z.
        assert_eq!(
            tool.ghost(DVec2::new(110.0, 70.0)),
            Some([
                DVec2::new(10.0, 20.0),
                DVec2::new(110.0, 20.0),
                DVec2::new(110.0, 70.0),
                DVec2::new(10.0, 70.0),
            ])
        );
        assert_eq!(
            tool.ghost(DVec2::new(0.0, 0.0)),
            Some([
                DVec2::new(0.0, 0.0),
                DVec2::new(10.0, 0.0),
                DVec2::new(10.0, 20.0),
                DVec2::new(0.0, 20.0),
            ])
        );
        // A second corner on the first corner's Y or Z makes no rectangle: no ghost, no line,
        // and the first corner stays in hand.
        assert_eq!(tool.ghost(DVec2::new(10.0, 70.0)), None);
        assert_eq!(tool.place(DVec2::new(10.0, 70.0)), None);
        assert_eq!(tool.place(DVec2::new(110.0, 20.0)), None);
        assert_eq!(tool.first, Some(DVec2::new(10.0, 20.0)));
        // The second corner completes the rectangle as one line, low corner first, and the
        // gesture then starts over for another rectangle.
        assert_eq!(
            tool.place(DVec2::new(0.0, 0.0)),
            Some("section rectangle 0 0 10 20".to_owned())
        );
        assert!(!tool.is_busy());
        assert_eq!(tool.first, None);
        assert_eq!(tool.ghost(DVec2::new(0.0, 0.0)), None);
    }

    #[test]
    fn the_point_tools_read_their_next_point_in_the_input_mode() {
        // Every multi-point creation tool reads the session's input mode once a point stands as
        // the next point's origin: the rectangle's second corner, the circle's diameter and
        // three-point picks, and the arc's three-point and start-centre picks. The origin is the
        // point just placed, and `Auto` keeps the aim geometry's layouts.
        // --- rectangle: the second corner from the first ---
        let mut rectangle = RectangleTool::new();
        assert_eq!(rectangle.place(DVec2::new(10.0, 20.0)), None);
        assert_eq!(rectangle.pick.vector_origin, Some(DVec2::new(10.0, 20.0)));
        rectangle.pick.set_vector_mode(InputMode::Relative);
        assert_eq!(rectangle.pick.fields_mode(), LineFields::Relative);
        // `ΔY` 30 and `ΔZ` 40 from the first corner land on `(40, 60)`.
        rectangle.pick.fields[0] = Axis::Locked(30.0);
        rectangle.pick.fields[1] = Axis::Locked(40.0);
        assert_eq!(
            rectangle.pick.point(DVec2::new(110.0, 70.0)),
            Some(DVec2::new(40.0, 60.0))
        );
        assert_eq!(
            rectangle.place(DVec2::new(110.0, 70.0)),
            Some("section rectangle 10 20 40 60".to_owned())
        );
        // The rectangle restarts the picker, origin and mode included.
        assert_eq!(rectangle.pick.vector_origin, None);
        assert_eq!(rectangle.pick.vector_mode, InputMode::Auto);

        // --- circle by diameter: the second end from the first ---
        let mut circle = CircleTool::new(CircleMethod::Diameter);
        assert_eq!(circle.place(DVec2::new(10.0, 20.0)), None);
        circle.pick.set_vector_mode(InputMode::Polar);
        assert_eq!(circle.pick.fields_mode(), LineFields::Polar);
        // Dist 50 at 90° from the first point is `(10, 70)`.
        circle.pick.fields[0] = Axis::Locked(50.0);
        circle.pick.fields[1] = Axis::Locked(90.0);
        assert_eq!(
            circle.place(DVec2::new(400.0, -100.0)),
            Some("section circle diameter 10 20 10 70".to_owned())
        );

        // --- circle by three points: every point reads the mode from the one before it ---
        let mut circle = CircleTool::new(CircleMethod::ThreePoints);
        assert_eq!(circle.place(DVec2::ZERO), None);
        circle.pick.set_vector_mode(InputMode::Relative);
        assert_eq!(circle.pick.vector_origin, Some(DVec2::ZERO));
        circle.pick.fields[0] = Axis::Locked(100.0);
        circle.pick.fields[1] = Axis::Locked(0.0);
        assert_eq!(circle.place(DVec2::new(500.0, 500.0)), None);
        assert_eq!(circle.points, [DVec2::ZERO, DVec2::new(100.0, 0.0)]);
        // The origin follows the last placed point: the third reads from `(100, 0)`.
        assert_eq!(circle.pick.vector_origin, Some(DVec2::new(100.0, 0.0)));
        circle.pick.set_vector_mode(InputMode::Polar);
        circle.pick.fields[0] = Axis::Locked(100.0);
        circle.pick.fields[1] = Axis::Locked(90.0);
        assert_eq!(
            circle.place(DVec2::new(-50.0, -50.0)),
            Some("section circle 3points 0 0 100 0 100 100".to_owned())
        );

        // --- arc by three points ---
        let mut arc = ArcTool::new(ArcMethod::ThreePoints);
        assert_eq!(arc.place(DVec2::new(1.0, 1.0)), None);
        arc.pick.set_vector_mode(InputMode::Relative);
        arc.pick.fields[0] = Axis::Locked(99.0);
        arc.pick.fields[1] = Axis::Locked(-1.0);
        assert_eq!(arc.place(DVec2::ZERO), None);
        assert_eq!(arc.points[1], DVec2::new(100.0, 0.0));
        assert_eq!(arc.pick.vector_origin, Some(DVec2::new(100.0, 0.0)));
        arc.pick.set_vector_mode(InputMode::Polar);
        arc.pick.fields[0] = Axis::Locked(100.0);
        arc.pick.fields[1] = Axis::Locked(180.0);
        assert_eq!(
            arc.place(DVec2::ZERO),
            Some("section arc 3points 1 1 100 0 0 0".to_owned())
        );

        // --- arc start, centre, end: the centre from the start, the end from the centre ---
        let mut arc = ArcTool::new(ArcMethod::StartCenterEnd);
        assert_eq!(arc.place(DVec2::new(10.0, 5.0)), None);
        assert_eq!(arc.pick.vector_origin, Some(DVec2::new(10.0, 5.0)));
        arc.pick.set_vector_mode(InputMode::Relative);
        arc.pick.fields[0] = Axis::Locked(-10.0);
        arc.pick.fields[1] = Axis::Locked(-5.0);
        assert_eq!(arc.place(DVec2::new(999.0, 999.0)), None);
        assert_eq!(arc.points[1], DVec2::ZERO);
        // The centre carries both the ortho axis and the input-mode origin for the end pick.
        assert_eq!(arc.pick.first, Some(DVec2::ZERO));
        assert_eq!(arc.pick.vector_origin, Some(DVec2::ZERO));
        arc.pick.set_vector_mode(InputMode::Polar);
        arc.pick.fields[0] = Axis::Locked(100.0);
        arc.pick.fields[1] = Axis::Locked(90.0);
        let line = arc.place(DVec2::ZERO).expect("the arc completes");
        assert!(
            line.starts_with("section arc start center end 10 5 0 0"),
            "{line}"
        );

        // --- arc start, centre, angle: the centre from the start reads the mode too ---
        let mut arc = ArcTool::new(ArcMethod::StartCenterAngle);
        assert_eq!(arc.place(DVec2::ZERO), None);
        arc.pick.set_vector_mode(InputMode::Polar);
        arc.pick.fields[0] = Axis::Locked(50.0);
        arc.pick.fields[1] = Axis::Locked(0.0);
        assert_eq!(arc.place(DVec2::new(200.0, 200.0)), None);
        assert_eq!(arc.points[1], DVec2::new(50.0, 0.0));
        // The last step is the `Angle` field, not a point pick.
        assert!(arc.angle_step().is_some());
    }

    #[test]
    fn the_point_tool_blocks_name_the_fields_of_the_input_mode() {
        let live = DVec2::new(40.0, 60.0);
        // The rectangle's second corner block, the circle's point block and the arc's point
        // block all paint the session input mode's labels once an origin stands.
        let mut rectangle = RectangleTool::new();
        assert_eq!(rectangle.place(DVec2::new(10.0, 20.0)), None);
        rectangle.pick.set_vector_mode(InputMode::Polar);
        let captions = field_captions(Fields::Rectangle(&rectangle), live);
        assert!(captions.contains(&MOVE_DISTANCE.to_owned()), "{captions:?}");
        assert!(captions.contains(&MOVE_ANGLE.to_owned()), "{captions:?}");

        let mut circle = CircleTool::new(CircleMethod::Diameter);
        assert_eq!(circle.place(DVec2::new(10.0, 20.0)), None);
        circle.pick.set_vector_mode(InputMode::Relative);
        let captions = field_captions(Fields::Circle(&circle), live);
        for letter in MOVE_OFFSETS {
            assert!(
                captions.contains(&letter.to_owned()),
                "{letter} is missing: {captions:?}"
            );
        }

        let mut arc = ArcTool::new(ArcMethod::ThreePoints);
        assert_eq!(arc.place(DVec2::new(10.0, 20.0)), None);
        arc.pick.set_vector_mode(InputMode::Absolute);
        let captions = field_captions(Fields::Arc(&arc, None), live);
        assert!(captions.contains(&"Y".to_owned()), "{captions:?}");
        assert!(captions.contains(&"Z".to_owned()), "{captions:?}");
    }

    #[test]
    fn the_view_arms_the_rectangle_tool_and_appends_the_rectangle_to_the_draft() {
        let mut view = SectionView::default();
        view.open("Bar".to_owned());
        view.set_tool(Some(SectionTool::Rectangle));
        assert_eq!(view.armed(), Some(SectionTool::Rectangle));

        // A pushed rectangle becomes four straight lines and four points, and it highlights the
        // draft: a closed rectangle encloses material.
        view.push_rectangle(DVec2::new(0.0, 0.0), DVec2::new(0.1, 0.05));
        let draft = view.draft().expect("a draft is open");
        assert_eq!(draft.lines().len(), 4);
        assert_eq!(draft.points().len(), 4);
        assert!(view.arc_lines().is_empty());
        assert!(view.fill.is_some(), "a closed rectangle encloses material");

        // The axes gizmo describes the section as it was: adding a rectangle puts it away.
        view.set_axes(true);
        view.push_rectangle(DVec2::new(0.2, 0.0), DVec2::new(0.3, 0.1));
        assert!(!view.axes_shown());
        assert_eq!(view.draft().expect("a draft is open").lines().len(), 8);

        // A degenerate pair of corners adds nothing.
        let splits = view.push_rectangle(DVec2::new(0.5, 0.0), DVec2::new(0.5, 0.1));
        assert!(splits.is_empty());
        assert_eq!(view.draft().expect("a draft is open").lines().len(), 8);

        // A corner in hand is something `Esc` drops through the tool's own cancellation.
        view.rectangle.first = Some(DVec2::ZERO);
        assert!(view.cancel_line());
        assert_eq!(view.rectangle.first, None);
        assert!(!view.cancel_line());
    }

    #[test]
    fn the_line_in_hand_is_drawn_as_a_ghost() {
        // The line being drawn is the beams' ghost colour at the draft line's own width, told
        // apart from the lines already drawn.
        let display = SectionDisplay::default();
        let beams = BeamDisplay::default();
        let ghost = line_ghost_stroke(display, beams);
        assert_eq!(ghost.width, display.line_width());
        assert_eq!(ghost.color, beams.ghost_color());
        assert_ne!(ghost.color, display.line_color());
    }

    #[test]
    fn removing_the_pick_clears_it_and_follows_the_edit() {
        let mut view = SectionView::default();
        view.open("Bar".to_owned());
        // A closed square: its material is highlighted and the axes describe it.
        let chain = [
            (DVec2::new(0.0, 0.0), DVec2::new(0.1, 0.0)),
            (DVec2::new(0.1, 0.0), DVec2::new(0.1, 0.1)),
            (DVec2::new(0.1, 0.1), DVec2::new(0.0, 0.1)),
            (DVec2::new(0.0, 0.1), DVec2::ZERO),
        ];
        for (start, end) in chain {
            view.push_line(start, end);
        }
        view.set_selection(BTreeSet::from([0]), BTreeSet::from([1]), BTreeSet::new());
        view.set_axes(true);

        // Removing a picked point takes the lines through it: the closed square opens, so the
        // fill and the axes go, and the pick is cleared because the indices were renumbered.
        view.remove(&BTreeSet::from([0]), &BTreeSet::new(), &BTreeSet::new());
        let draft = view.draft().expect("a draft is open");
        assert_eq!(draft.points().len(), 3);
        assert_eq!(draft.lines().len(), 2);
        assert!(view.selection().is_empty());
        assert!(view.fill.is_none());
        assert!(!view.axes_shown());
    }

    #[test]
    fn the_view_holds_the_circle_method_and_appends_the_circle_to_the_draft() {
        let mut view = SectionView::default();
        view.open("Bar".to_owned());
        assert_eq!(view.circle_method(), CircleMethod::CenterRadius);
        view.set_tool(Some(SectionTool::Circle));
        assert_eq!(view.armed(), Some(SectionTool::Circle));

        // Choosing another method drops the circle in hand; choosing the one it holds keeps it.
        view.circle.points = vec![DVec2::new(10.0, 20.0)];
        view.set_circle_method(CircleMethod::Diameter);
        assert_eq!(view.circle_method(), CircleMethod::Diameter);
        assert!(view.circle.points.is_empty());

        // A pushed circle becomes a point (its centre) and a circle, and it highlights the draft.
        view.set_circle_method(CircleMethod::CenterRadius);
        view.push_circle(DVec2::new(0.05, 0.05), 0.025);
        let draft = view.draft().expect("a draft is open");
        assert_eq!(draft.circles().len(), 1);
        assert_eq!(draft.points(), [DVec2::new(0.05, 0.05)]);
        assert!(view.fill.is_some(), "a circle encloses material");
        // The same circle twice changes nothing: the highlight stays the one loop's.
        view.push_circle(DVec2::new(0.05, 0.05), 0.025);
        assert_eq!(view.draft().expect("a draft is open").circles().len(), 1);

        // The axes gizmo describes the section as it was: adding a circle puts it away.
        view.set_axes(true);
        view.push_circle(DVec2::new(0.2, 0.2), 0.01);
        assert!(!view.axes_shown());

        // A circle in hand is something `Esc` drops through the tool's own cancellation, like a
        // line's first point; the method survives the cancellation.
        view.set_circle_method(CircleMethod::ThreePoints);
        view.circle.points = vec![DVec2::ZERO, DVec2::new(100.0, 0.0)];
        assert!(view.cancel_line());
        assert!(view.circle.points.is_empty());
        assert_eq!(view.circle_method(), CircleMethod::ThreePoints);
        assert!(!view.cancel_line());
    }

    #[test]
    fn centering_the_view_moves_the_whole_section_onto_its_centroid() {
        let mut view = SectionView::default();
        view.open("Bar".to_owned());
        view.draft = Some(corner_draft());
        // A 100 mm right triangle: its centroid sits at (33.33, 33.33) mm - off the origin.
        let measurements = view
            .report()
            .and_then(|report| report.measurements)
            .expect("the triangle encloses an area");
        let units = measurements.units();
        let centroid = measurements.centroid();
        assert!((centroid.x - 0.1 / 3.0).abs() < 1e-12, "{centroid:?}");
        assert!((centroid.y - 0.1 / 3.0).abs() < 1e-12, "{centroid:?}");
        let (area, iy, iz, alpha) = (
            measurements.area(units),
            measurements.iy(units),
            measurements.iz(units),
            measurements.angle_degrees(),
        );
        view.set_axes(true);

        // The centroid lands on the origin: every point moved by the same offset.
        let by = view
            .center_on_centroid()
            .expect("the centroid was off the origin");
        assert!((by + centroid).abs().max_element() < 1e-12, "{by:?}");
        let centered = view
            .report()
            .and_then(|report| report.measurements)
            .expect("the section still encloses an area");
        assert!(
            centered.centroid().length() < 1e-12,
            "{:?}",
            centered.centroid()
        );
        // A translation, not a turn: the area, the moments and the axes angle are what they were.
        assert!((centered.area(units) - area).abs() < 1e-9);
        assert!((centered.iy(units) - iy).abs() < 1e-6);
        assert!((centered.iz(units) - iz).abs() < 1e-6);
        assert!((centered.angle_degrees() - alpha).abs() < 1e-9);
        // An edit of the draft puts the axes gizmo away.
        assert!(!view.axes_shown());

        // A second press has nothing left to move.
        assert_eq!(view.center_on_centroid(), None);

        // A draft with no closed contour has nothing to take a centroid of.
        let mut open = SectionView::default();
        open.open("Open".to_owned());
        open.push_point(DVec2::ZERO);
        assert_eq!(open.center_on_centroid(), None);
        // And so has a view with no draft at all.
        assert_eq!(SectionView::default().center_on_centroid(), None);
    }

    #[test]
    fn a_draft_state_restores_the_outline_and_rebuilds_its_mesh() {
        let mut view = SectionView::default();
        view.open("Bar".to_owned());
        // A 100 mm square, closed: its contour meshes itself as the last line lands, and the
        // 20 mm target edge length is the draft's setting.
        let corners = [
            DVec2::new(0.0, 0.0),
            DVec2::new(0.1, 0.0),
            DVec2::new(0.1, 0.1),
            DVec2::new(0.0, 0.1),
        ];
        for index in 0..4 {
            view.push_line(corners[index], corners[(index + 1) % 4]);
        }
        view.set_mesh_size(0.02).expect("the size is taken");
        let saved = view.draft_state().expect("a draft is open");
        assert!(view.tessellation().is_some());

        // Edits after the snapshot: a moved corner and the axes armed.
        view.move_points(&[2], DVec2::new(0.05, 0.0));
        view.set_axes(true);
        assert_ne!(view.draft_state(), Some(saved.clone()));

        // Restoring brings the outline, the settings, the fill and the mesh back - and the axes
        // gizmo, which described the edited outline, goes away.
        assert!(view.restore_draft(&saved));
        assert_eq!(view.draft_state(), Some(saved.clone()));
        assert!(view.tessellation().is_some(), "the mesh is rebuilt");
        assert!(view.fill.is_some());
        assert!(!view.axes_shown());

        // A state whose contour was still open holds neither fill nor mesh, and restoring it
        // builds none.
        let mut drafting = SectionView::default();
        drafting.open("Draft".to_owned());
        let open_state = drafting.draft_state().expect("a draft is open");
        drafting.push_line(DVec2::new(0.0, 0.0), DVec2::new(0.1, 0.0));
        assert!(drafting.restore_draft(&open_state));
        assert!(drafting.fill.is_none());
        assert!(drafting.tessellation().is_none());

        // Nothing to restore into without a draft: the editor does not open one from the
        // history.
        let mut empty = SectionView::default();
        assert!(!empty.restore_draft(&saved));
        assert!(empty.draft.is_none());
    }

    /// A draft holding a closed right-angle corner `(0, 100) -> (0, 0) -> (100, 0) -> (0, 100)`
    /// millimetres: lines 0 and 1 meet at the origin.
    fn corner_draft() -> SectionDraft {
        let mut draft = SectionDraft::new("C".to_owned());
        let [a, corner, b] = [DVec2::new(0.0, 0.1), DVec2::ZERO, DVec2::new(0.1, 0.0)];
        draft.push_line(a, corner);
        draft.push_line(corner, b);
        draft.push_line(b, a);
        draft
    }

    #[test]
    fn the_fillet_tool_walks_its_two_lines_and_its_size() {
        let draft = corner_draft();
        let mut tool = FilletTool::new(FilletMethod::Fillet);
        assert_eq!(tool.stage(), FilletStage::FirstLine);
        assert!(!tool.is_busy());

        // The first click takes a line of the draft, and asks for the second.
        assert_eq!(tool.pick(&draft, 0), Ok(true));
        assert_eq!(tool.stage(), FilletStage::SecondLine);
        assert!(tool.is_busy());
        // The same line again is not a second line, and a line that shares no point with the
        // first raises the no-intersection refusal and leaves the step where it is.
        assert_eq!(tool.pick(&draft, 0), Ok(false));
        assert_eq!(tool.stage(), FilletStage::SecondLine);
        let mut apart = corner_draft();
        apart.push_line(DVec2::new(0.2, 0.0), DVec2::new(0.2, 0.1));
        assert_eq!(tool.pick(&apart, 3), Err(CornerError::NoIntersection));
        assert_eq!(tool.stage(), FilletStage::SecondLine);

        // A line that meets the first at a point takes the gesture to the size.
        assert_eq!(tool.pick(&draft, 1), Ok(true));
        assert_eq!(tool.stage(), FilletStage::Size);
        // Nothing typed: `,` does nothing and `Enter` validates the live size. Typing edits the
        // field, and `,` then validates what was typed.
        assert!(!tool.apply(Stroke::Next));
        assert!(!tool.apply(Stroke::Type('1')));
        assert!(!tool.apply(Stroke::Type('2')));
        assert_eq!(tool.size, Axis::Entering(Some("12".to_owned())));
        assert!(tool.apply(Stroke::Next), "`,` validates a typed size");
        tool.restart();
        assert_eq!(tool.stage(), FilletStage::FirstLine);
        assert_eq!(tool.method, FilletMethod::Fillet);
        assert!(tool.apply(Stroke::Place), "`Enter` validates the live size");

        // A pick the draft no longer holds is dropped, not aimed at: a second line that went
        // back to waiting, a first one that restarts the gesture.
        tool.pick(&draft, 0).expect("the first line");
        tool.pick(&draft, 1).expect("the second line");
        let mut shorter = corner_draft();
        shorter.remove(&BTreeSet::new(), &BTreeSet::from([2]), &BTreeSet::new());
        tool.prune(&shorter);
        assert_eq!(tool.stage(), FilletStage::Size);
        shorter.remove(&BTreeSet::new(), &BTreeSet::from([1]), &BTreeSet::new());
        tool.prune(&shorter);
        assert_eq!(tool.stage(), FilletStage::SecondLine);
        shorter.remove(&BTreeSet::new(), &BTreeSet::from([0]), &BTreeSet::new());
        tool.prune(&shorter);
        assert_eq!(tool.stage(), FilletStage::FirstLine);
    }

    #[test]
    fn a_selected_corner_takes_the_fillet_tool_straight_to_its_size() {
        let mut view = SectionView::default();
        view.open("Bar".to_owned());
        view.draft = Some(corner_draft());
        // Two selected lines that meet at a point are the corner the fillet tool starts with -
        // and the pick the tool was armed over is cleared all the same.
        view.set_selection(BTreeSet::new(), BTreeSet::from([0, 1]), BTreeSet::new());
        view.set_tool(Some(SectionTool::Fillet));
        assert_eq!(view.fillet.stage(), FilletStage::Size);
        assert_eq!(view.fillet.first, Some(0));
        assert_eq!(view.fillet.second, Some(1));
        assert!(
            view.selection().is_empty(),
            "arming a creation tool clears the pick"
        );

        // Swapping the corner keeps the two lines and reads the other size.
        view.set_fillet_method(FilletMethod::Chamfer);
        assert_eq!(view.fillet_method(), FilletMethod::Chamfer);
        assert_eq!(view.fillet.stage(), FilletStage::Size);
        assert_eq!(view.fillet.method, FilletMethod::Chamfer);

        // Two selected lines that share no point seed nothing: the gesture asks for its first
        // line - and so does a selection of one line.
        view.set_tool(None);
        let mut apart = corner_draft();
        apart.push_line(DVec2::new(0.2, 0.0), DVec2::new(0.2, 0.1));
        view.draft = Some(apart);
        view.set_selection(BTreeSet::new(), BTreeSet::from([0, 3]), BTreeSet::new());
        view.set_tool(Some(SectionTool::Fillet));
        assert_eq!(view.fillet.stage(), FilletStage::FirstLine);
        view.set_tool(None);
        view.set_selection(BTreeSet::new(), BTreeSet::from([0]), BTreeSet::new());
        view.set_tool(Some(SectionTool::Fillet));
        assert_eq!(view.fillet.stage(), FilletStage::FirstLine);
    }

    #[test]
    fn rounding_a_corner_updates_the_draft_and_clears_the_pick() {
        let mut view = SectionView::default();
        view.open("Bar".to_owned());
        view.draft = Some(corner_draft());
        view.set_selection(BTreeSet::new(), BTreeSet::from([0, 1]), BTreeSet::new());
        view.set_tool(Some(SectionTool::Fillet));
        assert_eq!(view.fillet.stage(), FilletStage::Size);

        // A corner the geometry refuses changes nothing and leaves the corner in hand.
        assert_eq!(
            view.round_corner(0, 1, 0.5, FilletMethod::Fillet),
            Err(CornerError::TooLarge)
        );
        assert_eq!(view.draft().map(|draft| draft.lines().len()), Some(3));
        assert_eq!(view.fillet.stage(), FilletStage::Size);
        assert_eq!(view.point_count(), 3);

        // The fillet lands: an arc joins the two cut-back lines, the old corner point is gone, the
        // pick and the gesture are dropped and the closed contour is highlighted.
        view.round_corner(0, 1, 0.02, FilletMethod::Fillet)
            .expect("a 20 mm fillet fits");
        let draft = view.draft().expect("a draft is open");
        assert_eq!(draft.lines().len(), 4);
        assert!(draft.lines()[3].arc.is_some());
        assert_eq!(draft.point_id(DVec2::ZERO), None);
        assert!(view.selection().is_empty());
        assert_eq!(view.fillet.stage(), FilletStage::FirstLine);
        assert!(view.fill.is_some(), "the rounded contour is a closed loop");

        // A chamfer is the same edit with a straight cut.
        view.round_corner(1, 2, 0.02, FilletMethod::Chamfer)
            .expect("a 20 mm chamfer fits");
        let draft = view.draft().expect("a draft is open");
        assert_eq!(draft.lines().len(), 5);
        assert!(draft.lines()[4].arc.is_none());
        assert!(view.fill.is_some());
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
    fn deleting_a_line_and_closing_puts_it_back_between_its_two_open_ends() {
        let mut view = SectionView::default();
        view.open("Bar".to_owned());
        let corners = [
            DVec2::new(0.0, 0.0),
            DVec2::new(0.1, 0.0),
            DVec2::new(0.1, 0.1),
            DVec2::new(0.0, 0.1),
        ];
        for index in 0..4 {
            view.push_line(corners[index], corners[(index + 1) % 4]);
        }
        assert!(view.fill.is_some(), "the square is a closed contour");

        // Delete the second edge: the highlight goes, and closing joins the two points that edge
        // left open - not a corner the remaining chain still meets two lines on.
        view.remove(&BTreeSet::new(), &BTreeSet::from([1]), &BTreeSet::new());
        assert!(view.fill.is_none());
        assert_eq!(
            view.closing_line(),
            Some(ContourClose::Line {
                start: corners[1],
                end: corners[2],
            })
        );
        view.close_contour(corners[1], corners[2]);
        assert_eq!(view.draft().map(|draft| draft.lines().len()), Some(4));
        assert!(view.fill.is_some(), "the square is whole again");
        assert_eq!(view.closing_line(), Some(ContourClose::AlreadyClosed));
    }

    #[test]
    fn closing_the_contour_highlights_it_at_once() {
        let mut view = SectionView::default();
        view.open("Bar".to_owned());
        // A 100 x 100 mm square, drawn as one chain.
        let chain = [
            (DVec2::new(0.0, 0.0), DVec2::new(0.1, 0.0)),
            (DVec2::new(0.1, 0.0), DVec2::new(0.1, 0.1)),
            (DVec2::new(0.1, 0.1), DVec2::new(0.0, 0.1)),
            (DVec2::new(0.0, 0.1), DVec2::ZERO),
        ];
        // Three lines: an open chain, so nothing is enclosed and nothing is highlighted.
        for (start, end) in &chain[..3] {
            view.push_line(*start, *end);
        }
        assert!(view.fill.is_none(), "an open chain encloses nothing yet");
        // The closing edge closes the contour: the highlight appears at once.
        view.push_line(chain[3].0, chain[3].1);
        let fill = view.fill.as_ref().expect("a closed contour is highlighted");
        assert_eq!(fill.triangles.len(), 2);
        assert!((fill.area() - 0.01).abs() < 1e-9);
        assert!(fill.contains(DVec2::new(0.05, 0.05)));
        assert!(view.savable(), "the closed square can be saved");

        // A zero-length line is not an edit; moving a corner keeps the closed contour
        // highlighted, because the highlight follows the geometry.
        view.push_line(DVec2::ZERO, DVec2::ZERO);
        assert!(view.fill.is_some());
        view.move_points(&[0], DVec2::new(-0.01, 0.0));
        assert!(view.fill.is_some());
        // A fresh draft puts the highlight away.
        view.open("Other".to_owned());
        assert!(view.fill.is_none());
    }

    #[test]
    fn an_open_contour_is_not_savable() {
        let mut view = SectionView::default();
        assert!(!view.savable(), "no draft is open");
        view.open("Bar".to_owned());
        assert!(!view.savable(), "an empty draft saves nothing");
        view.push_line(DVec2::ZERO, DVec2::new(0.1, 0.0));
        assert!(!view.savable(), "an open chain is not a section");
        view.push_line(DVec2::new(0.1, 0.0), DVec2::new(0.1, 0.1));
        view.push_line(DVec2::new(0.1, 0.1), DVec2::ZERO);
        assert!(view.savable(), "a closed triangle can be saved");
        assert!(view.fill.is_some());
    }

    #[test]
    fn the_closed_contour_is_filled_with_the_users_colour_and_transparency() {
        // A closed square: its material is highlighted in the fill colour at the fill opacity.
        let mut draft = SectionDraft::new("D".to_owned());
        let corners = [
            DVec2::new(0.0, 0.0),
            DVec2::new(0.1, 0.0),
            DVec2::new(0.1, 0.1),
            DVec2::new(0.0, 0.1),
        ];
        for index in 0..4 {
            draft.push_line(corners[index], corners[(index + 1) % 4]);
        }
        let fill = draft
            .closed_material()
            .expect("the closed square has material");
        // The fill colour carries its own alpha factor, which is the transparency of the
        // highlight.
        let display = SectionDisplay {
            fill_color: egui::Color32::from_rgba_unmultiplied(0x10, 0x80, 0x40, 0x80),
            ..SectionDisplay::default()
        };
        let expected = display.fill_color();
        let view = View2d::default();
        let centre = egui::pos2(200.0, 200.0);
        let mut painted_vertices = 0;
        let mut colors = Vec::new();
        for shape in painted(|ui| paint_fill(ui.painter(), &view, centre, &fill, display)) {
            if let egui::Shape::Mesh(mesh) = shape {
                painted_vertices += mesh.vertices.len();
                colors.extend(mesh.vertices.iter().map(|vertex| vertex.color));
            }
        }
        assert!(painted_vertices > 0, "the closed contour painted nothing");
        assert!(
            colors.iter().all(|color| *color == expected),
            "the highlight is {colors:?}, not {expected:?}"
        );
        // An open chain has no material to highlight at all.
        let mut open = SectionDraft::new("O".to_owned());
        open.push_line(corners[0], corners[1]);
        assert!(open.closed_material().is_none());
    }

    #[test]
    fn the_mesh_is_painted_in_the_mesh_colour_with_only_user_nodes_marked() {
        // The tessellation takes the user's mesh colour - not the line or point colour - and
        // marks only the nodes the user added or refined, as small squares.
        let mut view = square_view();
        view.generate_mesh().expect("the square meshes");
        view.add_mesh_node(DVec2::new(0.03, 0.07), None)
            .expect("the node joins");
        let mesh = view.tessellation().expect("a mesh is held");
        let display = SectionDisplay {
            mesh_color: egui::Color32::from_rgb(0x12, 0x34, 0x56),
            line_color: egui::Color32::from_rgb(0xFA, 0xFA, 0xFA),
            point_color: egui::Color32::from_rgb(0xE1, 0x55, 0x55),
            ..SectionDisplay::default()
        };
        let centre = egui::pos2(200.0, 200.0);
        let mut segments = 0;
        let mut markers = 0;
        for shape in painted(|ui| {
            paint_mesh(ui.painter(), &View2d::default(), centre, mesh, display);
        }) {
            match shape {
                egui::Shape::LineSegment { stroke, .. } => {
                    assert_eq!(stroke.color, display.mesh_color());
                    segments += 1;
                }
                egui::Shape::Rect(rect) => {
                    assert_eq!(rect.fill, display.mesh_color());
                    markers += 1;
                }
                egui::Shape::Circle(_) => panic!("the mesh still marks every vertex"),
                _ => {}
            }
        }
        assert!(segments > 0, "the mesh painted no edges");
        assert_eq!(markers, mesh.settings.fixed.len());
        assert!(markers > 0, "the user's node carries no marker");
    }

    #[test]
    fn putting_the_tool_down_clears_the_crosshair() {
        // The crosshair and its fields belong to a creation tool: the selection mode has none, so
        // nothing of the tool stays where the pointer left it.
        let mut view = SectionView::default();
        view.open("Bar".to_owned());
        view.cursor = Some(DVec2::new(10.0, 20.0));
        view.set_tool(None);
        assert_eq!(view.cursor, None, "the selection mode keeps no crosshair");
        // Arming a tool again starts without one until the pointer is back on the canvas.
        view.set_tool(Some(SectionTool::Point));
        assert_eq!(view.cursor, None);
    }

    #[test]
    fn a_move_ends_on_the_next_click_and_never_on_a_release() {
        // The press that starts the grab does not also end it (`fresh`), a later press - the
        // click that lands the move - does, and a release or an idle frame never does: a drag
        // that is let go stays in hand until the click.
        assert!(!move_lands(true, true), "the grab's own press");
        assert!(move_lands(true, false), "the next click lands it");
        assert!(!move_lands(false, false));
        assert!(!move_lands(false, true));
    }

    #[test]
    fn the_move_gesture_queues_the_dragged_distance_in_millimetres() {
        // The block reads millimetres and `section move by` is written in millimetres too: a drag
        // of (+10, -5) mm is `section move by 10 -5`, not metres printed as if they were mm.
        let draft = line_draft();
        let mut movement = SectionMove::grab(SectionPivot::Point(0), DVec2::ZERO);
        let view = View2d::default();
        let centre = egui::pos2(200.0, 200.0);
        let pointer = DVec2::new(10.0, -5.0);
        aim_move(
            &mut movement,
            view.screen(pointer, centre),
            pointer,
            &view,
            centre,
            &draft,
            modes(),
        );
        let live = MoveLive::of(&movement);
        let delta = movement
            .delta(&live)
            .expect("the free fields read the live delta");
        assert!((delta - pointer).length() < 1e-9, "{delta:?}");
        assert_eq!(section_move_command(delta), "section move by 10 -5");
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

    #[test]
    fn a_picked_construction_object_keeps_its_own_line_type() {
        // One contour line and one construction line, one contour circle and one construction
        // circle: the pick wears the hover or selection colour either way, but a construction
        // object keeps the line type the user chose for construction objects.
        let mut draft = SectionDraft::new("D".to_owned());
        draft.push_line(DVec2::ZERO, DVec2::new(0.1, 0.0));
        draft.push_line(DVec2::new(0.0, 0.1), DVec2::new(0.1, 0.1));
        draft.push_circle(DVec2::new(0.05, 0.2), 0.02);
        draft.push_circle(DVec2::new(0.05, 0.05), 0.02);
        assert!(draft.set_construction(&[1], &[1], true));
        let view = View2d::default();
        let centre = egui::pos2(200.0, 200.0);
        let nodes = NodeDisplay::default();
        let beams = BeamDisplay::default();
        let base = SectionDisplay::default();
        let picked = |lines: &[usize], circles: &[usize], style: ConstructionStyle| {
            let display = SectionDisplay {
                construction_style: style,
                ..base
            };
            painted(|ui| {
                paint_picks(
                    ui.painter(),
                    &view,
                    centre,
                    &draft,
                    std::iter::empty(),
                    lines.iter().copied(),
                    circles.iter().copied(),
                    nodes,
                    beams,
                    display,
                    false,
                )
            })
        };
        let stroke = egui::Stroke::new(
            base.line_width() + beams.selection_width(),
            beams.selection_color(),
        );
        let strokes = |shapes: &[egui::Shape]| -> Vec<(egui::Stroke, f32)> {
            shapes
                .iter()
                .filter_map(|shape| match shape {
                    egui::Shape::LineSegment { points, stroke } => {
                        Some((*stroke, points[1].distance(points[0])))
                    }
                    _ => None,
                })
                .collect()
        };
        let rings = |shapes: &[egui::Shape]| -> Vec<egui::Stroke> {
            shapes
                .iter()
                .filter_map(|shape| match shape {
                    egui::Shape::Circle(circle) if circle.stroke.width > 0.0 => Some(circle.stroke),
                    _ => None,
                })
                .collect()
        };

        // A picked contour edge and circle are highlighted solid, whatever construction style is
        // set: one unbroken stroke, one circle.
        let drawn = strokes(&picked(&[0], &[], ConstructionStyle::Dashed));
        assert_eq!(drawn.len(), 1, "{drawn:?}");
        assert_eq!(drawn[0].0, stroke);
        assert!(drawn[0].1 > 100.0, "the whole edge: {}", drawn[0].1);
        assert_eq!(
            rings(&picked(&[], &[0], ConstructionStyle::Dashed)),
            [stroke]
        );

        // A picked construction edge is highlighted in dashes - the construction line type - in
        // the pick colour and width.
        let drawn = strokes(&picked(&[1], &[], ConstructionStyle::Dashed));
        assert!(drawn.len() > 10, "{drawn:?}");
        for (drawn_stroke, length) in &drawn {
            assert_eq!(*drawn_stroke, stroke);
            assert!(*length <= DASH_LENGTH + 1e-3, "a dash: {length}");
        }
        // A picked construction circle runs along its circumference in dashes too, never as the
        // solid ring of a contour circle.
        let dashed_circle = picked(&[], &[1], ConstructionStyle::Dashed);
        assert!(rings(&dashed_circle).is_empty(), "{dashed_circle:?}");
        let drawn = strokes(&dashed_circle);
        assert!(drawn.len() > 10, "{drawn:?}");
        for (drawn_stroke, length) in &drawn {
            assert_eq!(*drawn_stroke, stroke);
            assert!(*length <= DASH_LENGTH + 1e-3, "a dash: {length}");
        }

        // A dotted construction object is picked as dots in the pick colour, and a solid one as
        // one stroke again - the style the user set, nothing else.
        let dotted = picked(&[1], &[], ConstructionStyle::Dotted);
        assert!(strokes(&dotted).is_empty(), "{dotted:?}");
        let dots: Vec<egui::Color32> = dotted
            .iter()
            .filter_map(|shape| match shape {
                egui::Shape::Circle(circle) => Some(circle.fill),
                _ => None,
            })
            .collect();
        assert!(dots.len() > 10, "{dots:?}");
        assert!(dots.iter().all(|fill| *fill == stroke.color), "{dots:?}");
        let drawn = strokes(&picked(&[1], &[], ConstructionStyle::Solid));
        assert_eq!(drawn.len(), 1, "{drawn:?}");
        assert_eq!(drawn[0].0, stroke);
        assert_eq!(
            rings(&picked(&[], &[1], ConstructionStyle::Solid)),
            [stroke]
        );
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
                handle: None,
                line: Some(0),
                circle: None
            }
        );
        let corner = view.screen(DVec2::ZERO, centre);
        assert_eq!(
            pick_draft(&draft, &view, centre, corner),
            SectionPick {
                point: Some(0),
                handle: None,
                line: None,
                circle: None
            }
        );
        // Far from everything nothing is picked.
        let far = view.screen(DVec2::new(50.0, 50.0), centre);
        assert_eq!(
            pick_draft(&draft, &view, centre, far),
            SectionPick::default()
        );
    }

    /// The right-angle corner of [`corner_draft`], rounded off with a 20 mm fillet arc (line 3).
    fn fillet_draft() -> SectionDraft {
        let mut draft = corner_draft();
        draft
            .round_corner(0, 1, 0.02, CornerKind::Fillet)
            .expect("the fillet fits");
        draft
    }

    #[test]
    fn an_arc_handle_wins_over_the_arc_and_a_point_wins_over_the_handle() {
        let view = View2d::default();
        let centre = egui::pos2(200.0, 200.0);
        let draft = fillet_draft();
        let edge = draft.lines()[3];
        let arc = edge.arc.expect("an arc edge");

        // The middle of the arc picks its middle handle, the circle's centre its centre handle.
        let middle = draft.line_middle(edge);
        assert_eq!(
            pick_draft(
                &draft,
                &view,
                centre,
                view.screen(middle * MM_PER_M, centre)
            ),
            SectionPick {
                point: None,
                handle: Some(ArcHandleSpot {
                    line: 3,
                    handle: ArcHandle::Middle,
                    at: middle
                }),
                line: None,
                circle: None
            }
        );
        assert_eq!(
            pick_draft(
                &draft,
                &view,
                centre,
                view.screen(arc.center * MM_PER_M, centre)
            ),
            SectionPick {
                point: None,
                handle: Some(ArcHandleSpot {
                    line: 3,
                    handle: ArcHandle::Center,
                    at: arc.center
                }),
                line: None,
                circle: None
            }
        );

        // Away from the handles the arc edge is still picked on its curve.
        let on_curve = arc_points(arc, draft.points()[edge.start], draft.points()[edge.end], 4)[1];
        assert_eq!(
            pick_draft(
                &draft,
                &view,
                centre,
                view.screen(on_curve * MM_PER_M, centre)
            )
            .line,
            Some(3)
        );

        // A draft point at the handle's place wins over the handle.
        let mut with_point = draft.clone();
        let id = with_point.push_point(middle);
        let pick = pick_draft(
            &with_point,
            &view,
            centre,
            view.screen(middle * MM_PER_M, centre),
        );
        assert_eq!(pick.point, Some(id));
        assert_eq!(pick.handle, None);
    }

    #[test]
    fn a_handle_move_snaps_the_old_geometry_its_own_included() {
        let view = View2d::default();
        let centre = egui::pos2(200.0, 200.0);
        let draft = fillet_draft();
        let edge = draft.lines()[3];
        let arc = edge.arc.expect("an arc edge");
        let middle = draft.line_middle(edge);
        let modes = Modes {
            node: true,
            middle: false,
            line: false,
            tangent: false,
            ortho: false,
            grid: false,
            radius: 5.0,
        };

        // The middle handle snaps to the circle's centre handle like a draft point...
        let pivot = SectionPivot::ArcMiddle(3);
        let mut movement = SectionMove::grab(pivot, middle * MM_PER_M);
        let near_centre = (arc.center + DVec2::new(0.0002, 0.0)) * MM_PER_M;
        aim_move(
            &mut movement,
            view.screen(near_centre, centre),
            near_centre,
            &view,
            centre,
            &draft,
            modes,
        );
        assert_eq!(movement.mode, SectionMoveMode::Snapped);
        assert!((movement.target - arc.center * MM_PER_M).length() < 1e-9);

        // ... and to the arc's own ends at the positions they still hold: the ghost snaps the old
        // geometry, and the move is what draws it at the offset.
        for end in [draft.points()[edge.start], draft.points()[edge.end]] {
            let mut movement = SectionMove::grab(pivot, middle * MM_PER_M);
            let pointer = (end + DVec2::new(0.0002, 0.0)) * MM_PER_M;
            aim_move(
                &mut movement,
                view.screen(pointer, centre),
                pointer,
                &view,
                centre,
                &draft,
                modes,
            );
            assert_eq!(movement.mode, SectionMoveMode::Snapped, "{end:?}");
            assert!((movement.target - end * MM_PER_M).length() < 1e-9);
        }

        // A capture on the grabbed point itself is dropped: it would only freeze the move where
        // it started.
        let mut movement = SectionMove::grab(pivot, middle * MM_PER_M);
        let pointer = middle * MM_PER_M;
        aim_move(
            &mut movement,
            view.screen(pointer, centre),
            pointer,
            &view,
            centre,
            &draft,
            modes,
        );
        assert_eq!(movement.mode, SectionMoveMode::Free);
        assert_eq!(movement.capture, None);
        assert_eq!(movement.target, pointer);

        // The centre handle carries its whole circle: the arc's middle and its ends are snap
        // targets too, at their old positions, while the grabbed centre is not.
        let pivot = SectionPivot::ArcCenter(3);
        for target in [middle, draft.points()[edge.start], draft.points()[edge.end]] {
            let mut movement = SectionMove::grab(pivot, arc.center * MM_PER_M);
            let pointer = target * MM_PER_M;
            aim_move(
                &mut movement,
                view.screen(pointer, centre),
                pointer,
                &view,
                centre,
                &draft,
                modes,
            );
            assert_eq!(movement.mode, SectionMoveMode::Snapped, "{target:?}");
            assert!((movement.target - target * MM_PER_M).length() < 1e-9);
        }
        let mut movement = SectionMove::grab(pivot, arc.center * MM_PER_M);
        let pointer = arc.center * MM_PER_M;
        aim_move(
            &mut movement,
            view.screen(pointer, centre),
            pointer,
            &view,
            centre,
            &draft,
            modes,
        );
        assert_eq!(movement.mode, SectionMoveMode::Free);

        // The queued line names the handle's landing point in millimetres.
        assert_eq!(
            section_arc_handle_command(2, ArcHandle::Middle, DVec2::new(50.0, 90.0)),
            "section arc line 3 middle 50 90"
        );
        assert_eq!(
            section_arc_handle_command(2, ArcHandle::Center, DVec2::new(60.0, 50.0)),
            "section arc line 3 center 60 50"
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
        let (points, lines, _) = covered(&draft, &view, centre, &enclosing);
        assert!(lines.is_empty(), "the line reaches out of the box");
        assert_eq!(points, vec![1]);

        // The same box drawn the other way is a crossing one: it touches the line.
        let crossing = SectionBand::Rectangle {
            anchor: right,
            current: left,
        };
        let (points, lines, _) = covered(&draft, &view, centre, &crossing);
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
    fn an_object_snap_wins_over_the_ortho_lock_in_a_move() {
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
        // A millimetre off the line's far end with the ortho lock on: the node wins over the
        // lock, so the move lands on the node itself and asks for its `ΔY`/`ΔZ`.
        let near = DVec2::new(101.0, 1.0);
        aim_move(
            &mut movement,
            view.screen(near, centre),
            near,
            &view,
            centre,
            &draft,
            modes,
        );
        assert_eq!(movement.mode, SectionMoveMode::Snapped);
        assert_eq!(movement.capture, Some(DVec2::new(100.0, 0.0)));
        assert!((movement.target - DVec2::new(100.0, 0.0)).length() < 1e-9);

        // A node off the axis is the target all the same: the snap owns the move, the lock only
        // aims the pointer when nothing is under it.
        let mut off = SectionDraft::new("O".to_owned());
        off.push_line(DVec2::ZERO, DVec2::new(0.1, 0.03));
        let at = DVec2::new(101.0, 31.0);
        aim_move(
            &mut movement,
            view.screen(at, centre),
            at,
            &view,
            centre,
            &off,
            modes,
        );
        assert_eq!(movement.mode, SectionMoveMode::Snapped);
        assert_eq!(movement.capture, Some(DVec2::new(100.0, 30.0)));
        assert_eq!(movement.target, DVec2::new(100.0, 30.0));

        // With nothing under the pointer the axis answers, `snap grid` putting the distance along
        // it on the 10 mm lattice.
        let grid = Modes {
            grid: true,
            ..modes
        };
        let away = DVec2::new(54.0, 40.0);
        aim_move(
            &mut movement,
            view.screen(away, centre),
            away,
            &view,
            centre,
            &draft,
            grid,
        );
        assert_eq!(movement.mode, SectionMoveMode::Axis);
        assert_eq!(movement.capture, None);
        assert_eq!(movement.axis, AxisDirection::PlusY);
        assert_eq!(movement.target, DVec2::new(50.0, 0.0));
    }

    #[test]
    fn a_move_snaps_a_point_along_an_edge_its_own_included() {
        let view = View2d::default();
        let centre = egui::pos2(200.0, 200.0);
        // Two lines: the one that travels (`0`) and one beside it (`1`).
        let mut draft = SectionDraft::new("D".to_owned());
        draft.push_line(DVec2::ZERO, DVec2::new(0.1, 0.0));
        draft.push_line(DVec2::new(0.0, 0.05), DVec2::new(0.1, 0.05));
        let modes = Modes {
            line: true,
            radius: 8.0,
            ..modes()
        };
        // `snap beam` on a move: the edge beside it is captured, at the point along it nearest
        // the pointer - the same snap the move's origin pick reads.
        let mut movement = SectionMove::grab(SectionPivot::Line(0), DVec2::new(0.0, 0.1));
        let near = DVec2::new(48.0, 52.0);
        aim_move(
            &mut movement,
            view.screen(near, centre),
            near,
            &view,
            centre,
            &draft,
            modes,
        );
        assert_eq!(movement.mode, SectionMoveMode::Snapped);
        let captured = movement.capture.expect("the edge is captured");
        assert!(
            (captured - DVec2::new(48.0, 50.0)).length() < 1e-6,
            "{captured:?}"
        );
        assert!((movement.target - DVec2::new(48.0, 50.0)).length() < 1e-6);

        // The edge the move carries is a snap target like any other, at the position it still
        // holds: the ghost lands on the old edge and the move draws it at the offset.
        let own = DVec2::new(48.0, 1.0);
        aim_move(
            &mut movement,
            view.screen(own, centre),
            own,
            &view,
            centre,
            &draft,
            modes,
        );
        assert_eq!(movement.mode, SectionMoveMode::Snapped);
        let captured = movement.capture.expect("the carried edge is captured");
        assert!(
            (captured - DVec2::new(48.0, 0.0)).length() < 1e-6,
            "{captured:?}"
        );
    }

    #[test]
    fn the_ortho_move_takes_only_a_distance_along_its_axis() {
        let mut movement = SectionMove::grab(SectionPivot::Point(0), DVec2::ZERO);
        movement.mode = SectionMoveMode::Axis;
        movement.axis = AxisDirection::PlusZ;
        // Whatever input mode the session is in, the block is the one axis distance: `!`, `@` and
        // `#` cannot make the ortho move a diagonal one.
        for input in [
            InputMode::Auto,
            InputMode::Polar,
            InputMode::Relative,
            InputMode::Absolute,
        ] {
            movement.set_vector_mode(input);
            assert_eq!(
                movement.fields_mode(),
                SectionFields::Axis,
                "{input:?} keeps the axis distance"
            );
        }
        // A typed distance lands on the axis, never at the pointer's diagonal offset.
        let live = MoveLive::of(&movement);
        for character in "25".chars() {
            assert!(!movement.apply(Stroke::Type(character), &live));
        }
        assert!(movement.apply(Stroke::Place, &live), "`Enter` applies");
        let delta = movement.delta(&live).expect("a number");
        assert!((delta - DVec2::new(0.0, 25.0)).length() < 1e-9);
        // The pointer's own offset is projected onto the axis too.
        movement.target = DVec2::new(30.0, 40.0);
        let live = MoveLive::of(&movement);
        assert!((live.along - 40.0).abs() < 1e-9);
        assert!(
            (movement.delta(&live).expect("a number") - DVec2::new(0.0, 25.0)).length() < 1e-9,
            "a typed distance owns the field"
        );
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
        let (points, lines, _) = covered(&draft, &view, centre, &band);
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
        picked.replace(BTreeSet::from([0]), BTreeSet::new(), BTreeSet::new());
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
    fn the_ortho_axis_owns_the_move_block_whatever_the_input_mode() {
        // `!`, `@` and `#` override the aim geometry's layout - except under the ortho lock,
        // which is a move along one axis and asks for its one distance whatever the session's
        // mode: no manual mode can turn it into a diagonal translation.
        for aim in [SectionMoveMode::Free, SectionMoveMode::Snapped] {
            assert_eq!(
                SectionFields::of(InputMode::Polar, aim),
                SectionFields::Plane
            );
            assert_eq!(
                SectionFields::of(InputMode::Relative, aim),
                SectionFields::Relative
            );
            assert_eq!(
                SectionFields::of(InputMode::Absolute, aim),
                SectionFields::Absolute
            );
        }
        for input in [
            InputMode::Auto,
            InputMode::Polar,
            InputMode::Relative,
            InputMode::Absolute,
        ] {
            assert_eq!(
                SectionFields::of(input, SectionMoveMode::Axis),
                SectionFields::Axis,
                "{input:?} must not take the ortho move off its axis"
            );
        }
        assert_eq!(
            SectionFields::of(InputMode::Auto, SectionMoveMode::Free),
            SectionFields::Plane
        );
        assert_eq!(
            SectionFields::of(InputMode::Auto, SectionMoveMode::Snapped),
            SectionFields::Relative
        );
    }

    #[test]
    fn a_forced_mode_reads_the_move_vector_relative_to_the_picked_origin() {
        let origin = DVec2::new(10.0, 20.0);
        let offset = DVec2::new(30.0, 40.0);
        let mut movement = SectionMove::grab(SectionPivot::Origin, origin);
        movement.target = origin + offset;
        let live = MoveLive::of(&movement);

        // `!` polar over any aim: distance and angle from the origin reconstruct the offset.
        movement.mode = SectionMoveMode::Snapped;
        movement.set_vector_mode(InputMode::Polar);
        assert_eq!(movement.fields_mode(), SectionFields::Plane);
        let delta = movement.delta(&live).expect("a number");
        assert!((delta - offset).length() < 1e-9);

        // `@` relative over the ortho aim changes nothing: the lock keeps its one distance field,
        // so the move stays a translation along the axis.
        movement.mode = SectionMoveMode::Axis;
        movement.axis = AxisDirection::PlusY;
        movement.set_vector_mode(InputMode::Relative);
        assert_eq!(movement.fields_mode(), SectionFields::Axis);
        let live = MoveLive::of(&movement);
        let delta = movement.delta(&live).expect("a number");
        assert!((delta - DVec2::new(offset.x, 0.0)).length() < 1e-9);

        // `#` absolute: live fields show the origin moved by the offset.
        movement.mode = SectionMoveMode::Free;
        movement.set_vector_mode(InputMode::Absolute);
        assert_eq!(movement.fields_mode(), SectionFields::Absolute);
        assert_eq!(
            movement.reading(0, &live).0,
            origin.x + offset.x,
            "`Y` reads the absolute position"
        );
        assert_eq!(movement.reading(1, &live).0, origin.y + offset.y);
        let delta = movement.delta(&live).expect("a number");
        assert!((delta - offset).length() < 1e-9);

        // Typing an absolute coordinate wins for that field only.
        for character in "35".chars() {
            assert!(!movement.apply(Stroke::Type(character), &live));
        }
        assert!(!movement.apply(Stroke::Next, &live), "`Y` locks");
        let delta = movement.delta(&live).expect("a number");
        assert!((delta - DVec2::new(25.0, 40.0)).length() < 1e-9);

        // The aim changing does not throw the chosen layout away; a new gesture starts from the
        // default mode until the system stamps the session's input mode on it.
        movement.mode = SectionMoveMode::Snapped;
        movement.seed();
        assert_eq!(movement.fields_mode(), SectionFields::Absolute);
        assert_eq!(movement.fields[0], Axis::Locked(35.0));
        let fresh = SectionMove::grab(SectionPivot::Point(0), DVec2::ZERO);
        assert_eq!(fresh.vector_mode, InputMode::Auto);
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
            tangent: false,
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
        );
        assert_eq!(movement.mode, SectionMoveMode::Free);
        assert_eq!(movement.target, DVec2::new(20.0, -20.0));

        // With the ortho lock on the node under the pointer wins over the lock: the move lands on
        // the node itself, as on every other crosshair.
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
        );
        assert_eq!(movement.mode, SectionMoveMode::Snapped);
        assert_eq!(movement.capture, Some(DVec2::new(100.0, 0.0)));
        assert!((movement.target - DVec2::new(100.0, 0.0)).length() < 1e-9);

        // The axis is the pointer's, on the line through the grabbed point.
        let away = DVec2::new(10.0, -40.0);
        aim_move(
            &mut movement,
            view.screen(away, centre),
            away,
            &view,
            centre,
            &draft,
            modes,
        );
        assert_eq!(movement.mode, SectionMoveMode::Axis);
        assert_eq!(movement.capture, None);
        assert_eq!(movement.axis, AxisDirection::MinusZ);
        assert!((movement.target - DVec2::new(0.0, -40.0)).length() < 1e-9);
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
        view.set_selection(BTreeSet::from([2]), BTreeSet::from([1]), BTreeSet::new());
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
            handle: None,
            line: None,
            circle: None,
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

    #[test]
    fn the_axes_gizmo_is_armed_and_put_away_by_an_edit() {
        let mut view = SectionView::default();
        view.open("Bar".to_owned());
        view.set_axes(true);
        assert!(view.axes_shown());
        // Choosing a tool or a selection does not change the outline: the gizmo stays.
        view.set_tool(None);
        view.set_selection(BTreeSet::from([0]), BTreeSet::new(), BTreeSet::new());
        assert!(view.axes_shown());

        // Every real edit of the draft puts it away - a line, a point, a move.
        view.set_axes(true);
        view.push_line(DVec2::ZERO, DVec2::new(0.1, 0.0));
        assert!(!view.axes_shown());
        view.set_axes(true);
        view.push_point(DVec2::new(0.0, 0.1));
        assert!(!view.axes_shown());
        view.set_axes(true);
        view.move_points(&[0], DVec2::new(0.01, 0.0));
        assert!(!view.axes_shown());

        // A draft that changed nothing keeps it (the same point again), and a fresh draft starts
        // with it put away.
        view.set_axes(true);
        view.push_point(DVec2::new(0.0, 0.1));
        assert!(view.axes_shown());
        view.open("Other".to_owned());
        assert!(!view.axes_shown());
    }

    #[test]
    fn the_axes_gizmo_stands_on_the_centroid_along_the_principal_axes() {
        // A 100 x 50 mm plate: its principal axes are horizontal and vertical, so the two arrows
        // paint from the centroid in the gizmo's fixed red and green.
        let mut draft = SectionDraft::new("Plate".to_owned());
        let corners = [
            DVec2::new(0.0, 0.0),
            DVec2::new(0.1, 0.0),
            DVec2::new(0.1, 0.05),
            DVec2::new(0.0, 0.05),
        ];
        for index in 0..4 {
            draft.push_line(corners[index], corners[(index + 1) % 4]);
        }
        let measurements = SectionReport::of(&draft)
            .measurements
            .expect("the plate measures");
        let view = View2d::default();
        let centre = egui::pos2(200.0, 200.0);
        let mut colours = Vec::new();
        let mut segments = 0;
        let mut labels: Vec<(String, egui::Color32)> = Vec::new();
        for shape in painted(|ui| {
            paint_principal_axes(
                ui.painter(),
                &view,
                centre,
                &measurements,
                SectionDisplay::default(),
            );
        }) {
            match shape {
                egui::Shape::LineSegment { stroke, .. } => {
                    segments += 1;
                    if !colours.contains(&stroke.color) {
                        colours.push(stroke.color);
                    }
                }
                egui::Shape::Text(text) => {
                    let color = text
                        .galley
                        .job
                        .sections
                        .first()
                        .map_or(text.fallback_color, |section| section.format.color);
                    labels.push((text.galley.text().to_owned(), color));
                }
                _ => {}
            }
        }
        // Two arrows, each a shaft and its two barbs: three segments per axis.
        assert_eq!(segments, 6);
        let u = crate::ui::gizmo::frame_color(0);
        let v = crate::ui::gizmo::frame_color(1);
        assert!(colours.contains(&u));
        assert!(colours.contains(&v));
        // Each axis carries its letter beyond the arrow tip, painted in the axis' own colour.
        assert!(
            labels.contains(&("u".to_owned(), u)),
            "the u label is missing or not in the axis colour: {labels:?}"
        );
        assert!(
            labels.contains(&("v".to_owned(), v)),
            "the v label is missing or not in the axis colour: {labels:?}"
        );
    }

    /// A view holding the 100 x 100 mm square, drawn as one chain.
    fn square_view() -> SectionView {
        let mut view = SectionView::default();
        view.open("Bar".to_owned());
        for (from, to) in [
            ((0.0, 0.0), (0.1, 0.0)),
            ((0.1, 0.0), (0.1, 0.1)),
            ((0.1, 0.1), (0.0, 0.1)),
            ((0.0, 0.1), (0.0, 0.0)),
        ] {
            view.push_line(DVec2::new(from.0, from.1), DVec2::new(to.0, to.1));
        }
        view
    }

    #[test]
    fn a_closed_contour_is_meshed_the_moment_it_closes() {
        let mut view = SectionView::default();
        view.open("Bar".to_owned());
        // An open chain encloses nothing: neither the fill nor the mesh is there.
        view.push_line(DVec2::new(0.0, 0.0), DVec2::new(0.1, 0.0));
        view.push_line(DVec2::new(0.1, 0.0), DVec2::new(0.1, 0.1));
        view.push_line(DVec2::new(0.1, 0.1), DVec2::new(0.0, 0.1));
        assert!(view.fill.is_none());
        assert!(view.tessellation().is_none(), "an open chain is not meshed");

        // The closing line encloses the square: the highlight and the mesh appear on that very
        // edit, with no command asked for.
        view.push_line(DVec2::new(0.0, 0.1), DVec2::new(0.0, 0.0));
        let closed = view.mesh_summary().expect("the closed square is meshed");
        assert!(closed.nodes > 4, "{}", closed.nodes);
        assert!(closed.min_angle > 20.0, "{}", closed.min_angle);
        assert!(view.fill.is_some());

        // Deleting a line opens the contour again: the fill and the mesh go with it.
        view.remove(&BTreeSet::new(), &BTreeSet::from([3]), &BTreeSet::new());
        assert!(view.fill.is_none());
        assert!(view.tessellation().is_none(), "the mesh is derived");

        // A circle is a closed loop on its own: it is meshed the moment it is drawn.
        view.push_circle(DVec2::new(0.05, 0.05), 0.04);
        assert!(view.tessellation().is_some(), "the circle is meshed");
    }

    #[test]
    fn the_density_gesture_parks_picks_and_ends_through_its_own_line() {
        let mut view = square_view();
        // A pick of any object - a point, a line or a circle - confirms the *select items* step;
        // an empty pick does not.
        assert!(!confirms_selecting(
            SelectingFor::Density,
            &SectionSelection::default()
        ));
        let mut picked = SectionSelection::default();
        picked.replace(BTreeSet::from([0]), BTreeSet::new(), BTreeSet::new());
        assert!(confirms_selecting(SelectingFor::Density, &picked));
        view.set_tool(None);
        // Nothing picked: the gesture parks in its *select items* step, and Esc puts it down
        // through its own line.
        view.set_selection(BTreeSet::new(), BTreeSet::new(), BTreeSet::new());
        view.arm_density_selection();
        assert!(view.densifying());
        assert_eq!(
            view.escape_command().as_deref(),
            Some(SECTION_MESH_DENSITY_OFF)
        );
        assert!(view.cancel_density());
        assert!(!view.densifying());
        assert_eq!(view.escape_command(), None);
        assert!(!view.cancel_density());

        // With a pick in hand the gesture opens its `Factor` field at once (and one armed with
        // nothing picked on a command asks for the items instead).
        view.set_selection(BTreeSet::new(), BTreeSet::from([0]), BTreeSet::new());
        view.arm_density_factor();
        assert!(view.densifying());
        assert_eq!(
            view.escape_command().as_deref(),
            Some(SECTION_MESH_DENSITY_OFF)
        );
        // The `Factor` field shows the default increase until something is typed; `Enter`, `,`/`Tab`
        // take the factor and go on to the `Distance` field, which shows the default six global
        // target lengths and ends the gesture as the line the console could have taken.
        let mut edit = DensityEdit::new();
        assert_eq!(edit.factor(), Some(DEFAULT_DENSITY_FACTOR));
        assert_eq!(
            edit.distance(),
            None,
            "the distance is asked after the factor"
        );
        assert_eq!(edit.command(), None);
        assert!(!edit.apply(Stroke::Type('3')));
        assert_eq!(edit.factor(), Some(3.0));
        assert!(!edit.apply(Stroke::Place), "Enter opens the Distance field");
        assert_eq!(edit.distance(), Some(DEFAULT_DENSITY_DISTANCE));
        assert_eq!(edit.command().as_deref(), Some("section mesh density 3"));
        // Typing the distance sets how far the density reaches; the line carries it.
        assert!(!edit.apply(Stroke::Type('1')));
        assert!(!edit.apply(Stroke::Type('0')));
        assert_eq!(edit.distance(), Some(10.0));
        assert_eq!(edit.command().as_deref(), Some("section mesh density 3 10"));
        assert!(
            edit.apply(Stroke::Next),
            "`,`/`Tab` applies on the Distance field"
        );
        assert!(
            edit.apply(Stroke::Place),
            "Enter applies on the Distance field"
        );
        // A factor of one or less asks for no increase and keeps the `Factor` field in hand; a
        // distance of zero asks for no distance and keeps the `Distance` field in hand.
        let mut one = DensityEdit::new();
        one.apply(Stroke::Type('1'));
        assert_eq!(one.factor(), None);
        assert!(!one.apply(Stroke::Place));
        assert_eq!(one.distance(), None);
        assert_eq!(one.command(), None);
        let mut none = DensityEdit::new();
        assert!(!none.apply(Stroke::Place));
        none.apply(Stroke::Type('0'));
        assert_eq!(none.distance(), None);
        assert_eq!(none.command(), None);
        assert!(
            !none.apply(Stroke::Place),
            "a distance of zero keeps the Distance field in hand"
        );
        // Putting the gesture down leaves the selection mode; the pick stays, so Esc goes on to
        // clear it.
        assert!(view.cancel_density());
        assert!(!view.densifying());
        assert_eq!(
            view.escape_command().as_deref(),
            Some(SECTION_CLEAR_SELECTION)
        );
    }

    #[test]
    fn the_draft_takes_the_name_the_rename_command_gives_it() {
        // The tab is titled with the draft's name (`section custom <name>`, `section name <name>`):
        // renaming the draft renames the tab, and nothing else about the draft changes.
        let mut view = square_view();
        assert_eq!(view.title(), Some("Bar"));
        let lines = view.draft().expect("a draft").lines().len();
        assert!(view.rename_draft("Build".to_owned()));
        assert_eq!(view.title(), Some("Build"));
        assert_eq!(view.draft().expect("a draft").name(), "Build");
        assert_eq!(view.draft().expect("a draft").lines().len(), lines);
        // Without a draft there is nothing to rename.
        let mut empty = SectionView::default();
        assert!(!empty.rename_draft("Build".to_owned()));
        assert_eq!(empty.title(), None);
    }

    #[test]
    fn densifying_the_selection_follows_the_picked_objects() {
        let mut view = square_view();
        let coarse = view.mesh_summary().expect("the closed square is meshed");
        // Pick the bottom edge and densify three times against it.
        view.set_selection(BTreeSet::new(), BTreeSet::from([0]), BTreeSet::new());
        view.arm_density_factor();
        let summary = view
            .densify_selection(3.0, DEFAULT_DENSITY_DISTANCE)
            .expect("the square meshes");
        assert!(
            summary.nodes > coarse.nodes,
            "{} vs {}",
            summary.nodes,
            coarse.nodes
        );
        let settings = view.draft().expect("a draft").tessellation();
        assert_eq!(settings.curves.len(), 1);
        assert!((settings.curves[0].size - 0.005 / 3.0).abs() < 1e-12);
        assert!(!view.densifying(), "the gesture in hand ended on the edit");

        // A picked circle is densified as its two half-turn arcs; a picked point anchors a size
        // site instead of a curve.
        let mut circle = SectionView::default();
        circle.open("C".to_owned());
        circle.push_circle(DVec2::new(0.05, 0.05), 0.04);
        let base = circle.mesh_summary().expect("the circle is meshed");
        circle.set_selection(BTreeSet::new(), BTreeSet::new(), BTreeSet::from([0]));
        let denser = circle
            .densify_selection(2.0, DEFAULT_DENSITY_DISTANCE)
            .expect("the circle meshes");
        assert!(
            denser.nodes > base.nodes,
            "{} vs {}",
            denser.nodes,
            base.nodes
        );
        assert_eq!(
            circle.draft().expect("a draft").tessellation().curves.len(),
            2
        );

        let mut point = square_view();
        point.set_selection(BTreeSet::from([1]), BTreeSet::new(), BTreeSet::new());
        point
            .densify_selection(2.0, DEFAULT_DENSITY_DISTANCE)
            .expect("the square meshes");
        let settings = point.draft().expect("a draft").tessellation();
        assert_eq!(settings.sites.len(), 1);
        assert!(settings.curves.is_empty());
    }

    #[test]
    fn the_local_density_keeps_affecting_the_same_object_when_the_outline_is_edited() {
        let mut view = square_view();
        // Densify the bottom edge (line 0) three times against it.
        view.set_selection(BTreeSet::new(), BTreeSet::from([0]), BTreeSet::new());
        view.densify_selection(3.0, DEFAULT_DENSITY_DISTANCE)
            .expect("the square meshes");
        let start = view.draft().expect("a draft").tessellation().curves[0].points[0];

        // Dragging the bottom edge's right corner (point 1) 100 mm down moves the edge - and the
        // density band travels with it instead of staying where the edge used to be: the edit is
        // attached to the line.
        view.move_points(&[1], DVec2::new(0.0, -0.1));
        let settings = view.draft().expect("a draft").tessellation();
        assert_eq!(settings.curves.len(), 1, "the edit is still there, once");
        let edge = view
            .draft()
            .expect("a draft")
            .line_edge(view.draft().expect("a draft").lines()[0]);
        assert!(settings.curves[0].points[0].distance(edge.from) < 1e-12);
        assert!(settings.curves[0].points[1].distance(edge.to) < 1e-12);
        assert!(
            start.distance(edge.from) < 1e-12,
            "the edge still starts at the same corner"
        );
        assert!((settings.size_at((edge.from + edge.to) / 2.0) - 0.005 / 3.0).abs() < 1e-12);
        assert!(
            (settings.size_at(DVec2::new(0.05, 0.0)) - 0.005).abs() < 1e-12,
            "35 mm above the moved edge is outside the 6 x 5 mm zone"
        );
        // The mesh follows the edit: it is denser around the moved edge than where the old one
        // used to run.
        let mesh = view.tessellation().expect("the moved square meshes");
        let near = |at: DVec2| {
            mesh.vertices
                .iter()
                .filter(|point| point.distance(at) <= 0.01)
                .count()
        };
        let moved = near(DVec2::new(0.05, -0.05));
        let old = near(DVec2::new(0.05, 0.0));
        assert!(moved > old, "{moved} vs {old}");

        // `section save` stores the density as geometry alone: a draft opened from the saved
        // section carries no object attachment.
        let saved = view
            .save_section(SectionId::new(7), "Bar".to_owned())
            .expect("the square saves");
        let stored = &saved
            .tessellation
            .as_ref()
            .expect("the mesh was saved")
            .settings
            .curves;
        assert_eq!(stored.len(), 1);
        assert!(stored[0].target.is_none());
        assert!(
            view.draft().expect("a draft").tessellation().curves[0]
                .target
                .is_some(),
            "the open draft keeps its attachment"
        );
    }

    #[test]
    fn the_tessellation_follows_the_density_and_the_local_edits() {
        let mut view = square_view();
        // A closed contour meshes itself: the tessellation is derived from the draft, so it is
        // there without a command - and `generate` rebuilds the very same mesh.
        let coarse = view.mesh_summary().expect("the closed square is meshed");
        assert!(coarse.nodes > 4, "{}", coarse.nodes);
        assert!(coarse.min_angle > 20.0, "{}", coarse.min_angle);
        assert!(view.mesh_shown());
        assert_eq!(
            view.generate_mesh().expect("the square meshes"),
            coarse,
            "generating again builds the same mesh"
        );

        // A finer target edge length rebuilds the mesh with more nodes.
        let fine = view
            .set_mesh_size(0.0025)
            .expect("the size rebuilds")
            .expect("a mesh exists");
        assert!(
            fine.nodes > coarse.nodes,
            "{} vs {}",
            fine.nodes,
            coarse.nodes
        );
        // An open contour holds no mesh: the size is taken and nothing is meshed.
        let mut open = SectionView::default();
        open.open("Open".to_owned());
        open.push_line(DVec2::new(0.0, 0.0), DVec2::new(0.1, 0.0));
        assert_eq!(
            open.set_mesh_size(0.02).expect("no contour is closed"),
            None
        );
        assert!((open.mesh_size() - 0.02).abs() < 1e-12);
        assert!(open.tessellation().is_none());

        // The local edits work on the mesh: back to a coarse one, so the refinement shows.
        view.set_mesh_size(0.02).expect("the size is taken");
        let base = view.mesh_summary().expect("a mesh is held");
        assert_eq!(
            view.refine_mesh_node(DVec2::new(0.5, 0.5), None),
            Err(TessellationError::NoNode)
        );
        let refined = view
            .refine_mesh_node(DVec2::new(0.05, 0.05), None)
            .expect("the nearest node refines");
        assert!(
            refined.nodes > base.nodes,
            "{} vs {}",
            refined.nodes,
            base.nodes
        );
        // Adding a node puts a vertex there; a point outside the material is refused.
        let added = view
            .add_mesh_node(DVec2::new(0.03, 0.07), None)
            .expect("the node joins");
        assert!(
            added.nodes > refined.nodes,
            "{} vs {}",
            added.nodes,
            refined.nodes
        );
        let at = DVec2::new(0.03, 0.07);
        let held = view.tessellation().expect("a mesh is held");
        assert!(
            held.vertices.iter().any(|point| point.distance(at) < 1e-9),
            "the added node is not a vertex"
        );
        assert_eq!(
            view.add_mesh_node(DVec2::new(0.2, 0.2), None),
            Err(TessellationError::OutsideMaterial)
        );
        // Removing the edit drops it again.
        let removed = view.remove_mesh_node(at).expect("the edit is removed");
        assert!(
            removed.nodes < added.nodes,
            "{} vs {}",
            removed.nodes,
            added.nodes
        );
        // The settings stay on the draft: a mesh built from them again is the same mesh.
        let again = view.generate_mesh().expect("the square meshes again");
        assert_eq!(again, removed);
    }

    #[test]
    fn the_mesh_follows_the_outline() {
        let mut view = square_view();
        let before = view
            .tessellation()
            .cloned()
            .expect("the closed square is meshed");
        // A zero-length line changes nothing and leaves the mesh as it was.
        view.push_line(DVec2::new(0.1, 0.1), DVec2::new(0.1, 0.1));
        assert_eq!(view.tessellation(), Some(&before));
        // Moving a corner of the outline rebuilds the mesh for the new outline.
        view.move_points(&[0], DVec2::new(0.01, 0.0));
        let after = view.tessellation().expect("the mesh follows the outline");
        assert_ne!(after.vertices, before.vertices);
        // Opening a fresh draft drops the mesh with the outline.
        view.open("Other".to_owned());
        assert!(view.tessellation().is_none());
    }

    #[test]
    fn saving_and_reopening_a_custom_section_keeps_its_outline_and_mesh() {
        use crate::model::Shape;

        let mut view = square_view();
        let summary = view.generate_mesh().expect("the square meshes");
        let section = view
            .save_section(SectionId::new(3), "Bar".to_owned())
            .expect("the draft is a section");
        assert_eq!(section.id, SectionId::new(3));
        assert_eq!(section.shape, Shape::Custom);
        assert!((section.properties.area - 0.01).abs() < 1e-12);
        // The torsion constant and shear factors of a drawn outline are pending the torsion FEM.
        assert!(section.properties.text().ends_with("(pending)"));
        assert_eq!(
            section.tessellation.as_ref().map(Tessellation::summary),
            Some(summary)
        );
        // The saved outline is the closed square: four edges of one loop.
        assert_eq!(section.geometry.loops.len(), 1);
        assert_eq!(section.geometry.loops[0].edges.len(), 4);

        // Opening the section in a fresh editor restores the draft and its mesh and settings.
        let mut reopened = SectionView::default();
        assert_eq!(reopened.open_section(&section), None);
        assert_eq!(reopened.title(), Some("Bar"));
        assert_eq!(reopened.tessellation(), section.tessellation.as_ref());
        assert_eq!(
            reopened.armed(),
            None,
            "a loaded section opens in selection mode"
        );
        assert_eq!(reopened.line_count(), 4);
    }

    #[test]
    fn a_section_read_back_from_a_project_document_opens_editable() {
        use crate::io::project::{ProjectFile, ReservedSections};
        use crate::model::{DEFAULT_GROUP_COLOR, Group, GroupId, Model};

        // `file save` writes the section into the project document and `file open` reads it
        // back; `section edit` (the `Edit Section` item of the `Sections` sheet, or a double
        // click on its row) opens that section into the editor's draft.
        let mut view = square_view();
        view.generate_mesh().expect("the square meshes");
        let saved = view
            .save_section(SectionId::new(1), "Bar".to_owned())
            .expect("the draft is a section");
        let model = Model::from_document(
            vec![saved.clone()],
            Vec::new(),
            vec![Group::new(
                GroupId::new(1),
                "Default".to_owned(),
                DEFAULT_GROUP_COLOR,
            )],
            Vec::new(),
            Vec::new(),
            None,
        )
        .expect("the model holds the section");
        let file = ProjectFile::from_model(
            &model,
            crate::app::settings::UnitSettings::default(),
            GridSettings::default(),
            ReservedSections::default(),
        );
        let text = toml::to_string_pretty(&file).expect("the document writes");
        let loaded = toml::from_str::<ProjectFile>(&text)
            .expect("the document parses")
            .load()
            .expect("the document loads");
        let section = loaded
            .model
            .section(SectionId::new(1))
            .cloned()
            .expect("the section is back");
        assert_eq!(section, saved);

        // The reopened section opens in the editor: its outline is the draft, its mesh is kept,
        // and saving it again gives the section back with its outline and its mesh.
        let mut reopened = SectionView::default();
        assert_eq!(reopened.open_section(&section), None);
        assert_eq!(reopened.title(), Some("Bar"));
        assert_eq!(reopened.tessellation(), section.tessellation.as_ref());
        assert_eq!(reopened.line_count(), 4);
        assert_eq!(reopened.point_count(), 4);
        assert!(reopened.savable());
        let again = reopened
            .save_section(SectionId::new(1), "Bar".to_owned())
            .expect("the reopened section saves again");
        assert!((again.properties.area - saved.properties.area).abs() < 1e-12);
        assert_eq!(
            again.geometry.loops.len(),
            saved.geometry.loops.len(),
            "the outline comes back"
        );
        assert_eq!(
            again.tessellation, saved.tessellation,
            "the mesh comes back"
        );
    }

    #[test]
    fn a_section_drawn_clockwise_saves_with_the_area_it_encloses() {
        // The direction the outline is drawn in means nothing: `section save` stores the loops
        // the way a section reads them (outline counter-clockwise, holes clockwise) - a
        // clockwise square used to be refused with "the section encloses no area".
        let mut view = SectionView::default();
        view.open("Clockwise".to_owned());
        for (from, to) in [
            ((0.0, 0.0), (0.0, 0.1)),
            ((0.0, 0.1), (0.1, 0.1)),
            ((0.1, 0.1), (0.1, 0.0)),
            ((0.1, 0.0), (0.0, 0.0)),
        ] {
            view.push_line(DVec2::new(from.0, from.1), DVec2::new(to.0, to.1));
        }
        let section = view
            .save_section(SectionId::new(1), "Clockwise".to_owned())
            .expect("a clockwise square is a section");
        assert!((section.properties.area - 0.01).abs() < 1e-12);
        assert!(
            section.geometry.loops[0].is_ccw(),
            "the outline is wound CCW"
        );

        // A hole drawn the same way round as the outline is still a hole: it is wound against
        // the outline, so its area is cut out and the section saves.
        view.push_circle(DVec2::new(0.05, 0.05), 0.02);
        let ring = view
            .save_section(SectionId::new(2), "Ring".to_owned())
            .expect("the ring is a section");
        let expected = 0.01 - std::f64::consts::PI * 0.02 * 0.02;
        assert!(
            (ring.properties.area - expected).abs() < 1e-12,
            "{}",
            ring.properties.area
        );
        assert_eq!(ring.geometry.loops.len(), 2);
        assert!(!ring.geometry.loops[1].is_ccw(), "the hole is wound CW");
    }

    #[test]
    fn toggling_construction_rebuilds_the_mesh_and_keeps_the_contour() {
        // A circle inside the square is a hole of the contour; toggled into a construction
        // object the contour is the whole square again and the mesh follows the circle's
        // constraint.
        let mut view = square_view();
        view.push_circle(DVec2::new(0.05, 0.05), 0.02);
        view.generate_mesh()
            .expect("the square with a circular hole meshes");
        let ring_mesh = view.tessellation().cloned().expect("a mesh is held");
        // Nothing picked: the toggle icon reads off.
        assert!(!view.pick_is_construction());
        assert!(view.set_construction(&BTreeSet::new(), &BTreeSet::from([0]), true));
        assert_eq!(view.construction_circles(), [true]);
        let regions = view
            .draft()
            .expect("a draft is open")
            .closed_regions()
            .expect("the square is still one region");
        assert_eq!(regions.regions.len(), 1);
        assert!((regions.area() - 0.01).abs() < 1e-12);
        let full_mesh = view
            .tessellation()
            .cloned()
            .expect("the mesh follows the toggle");
        assert_ne!(full_mesh.vertices, ring_mesh.vertices);
        // The material holds triangles inside the circle and outside it, none crossing it.
        let (center, radius) = (DVec2::new(0.05, 0.05), 0.02);
        let (mut inside, mut outside) = (0usize, 0usize);
        for &[a, b, c] in &full_mesh.triangles {
            let corners = [
                full_mesh.vertices[a as usize],
                full_mesh.vertices[b as usize],
                full_mesh.vertices[c as usize],
            ];
            // The circle is a chain of chords whose sagitta is at most `MESH_CHORD`, so a
            // triangle may poke that far across the exact circle - the constraint is the chords.
            let within = corners
                .iter()
                .filter(|point| point.distance(center) < radius - MESH_CHORD)
                .count();
            let beyond = corners
                .iter()
                .filter(|point| point.distance(center) > radius + MESH_CHORD)
                .count();
            assert!(
                within == 0 || beyond == 0,
                "a triangle crosses the construction circle: {corners:?}"
            );
            if within > 0 {
                inside += 1;
            } else {
                outside += 1;
            }
        }
        assert!(
            inside > 0 && outside > 0,
            "{inside} inside, {outside} outside"
        );

        // Toggling the circle back restores the hole and the mesh of the ring.
        assert!(view.set_construction(&BTreeSet::new(), &BTreeSet::from([0]), false));
        assert_eq!(
            view.tessellation().expect("a mesh is held").vertices,
            ring_mesh.vertices
        );
        // A toggle that changes nothing reports so.
        assert!(!view.set_construction(&BTreeSet::new(), &BTreeSet::new(), true));
    }

    #[test]
    fn a_construction_line_guides_the_mesh_through_the_square() {
        // A guide across the square: drawn as a line it is a chord of the contour and makes it
        // a junction (nothing finishes), but toggled into a construction object it leaves the
        // contour as the whole square and guides the mesh.
        let mut view = square_view();
        view.push_line(DVec2::new(-0.05, 0.05), DVec2::new(0.15, 0.05));
        assert!(
            view.draft().expect("a draft is open").loops().is_err(),
            "a chord across the contour is no closed loop"
        );
        let horizontal: BTreeSet<usize> = {
            let draft = view.draft().expect("a draft is open");
            draft
                .lines()
                .iter()
                .enumerate()
                .filter(|(_, line)| {
                    let (start, end) = draft.line_points(**line);
                    (start.y - 0.05).abs() < 1e-12 && (end.y - 0.05).abs() < 1e-12
                })
                .map(|(index, _)| index)
                .collect()
        };
        assert_eq!(horizontal.len(), 3, "two stubs and the chord");
        assert!(view.set_construction(&horizontal, &BTreeSet::new(), true));
        assert_eq!(
            view.construction_lines()
                .iter()
                .filter(|flag| **flag)
                .count(),
            3
        );
        let regions = view
            .draft()
            .expect("a draft is open")
            .closed_regions()
            .expect("the square is one region again");
        assert_eq!(regions.regions.len(), 1);
        assert!((regions.area() - 0.01).abs() < 1e-12);
        view.generate_mesh().expect("the guided square meshes");
        let mesh = view.tessellation().expect("a mesh is held");
        for &[a, b, c] in &mesh.triangles {
            let ys = [
                mesh.vertices[a as usize].y,
                mesh.vertices[b as usize].y,
                mesh.vertices[c as usize].y,
            ];
            let below = ys.iter().filter(|y| **y < 0.05 - 1e-9).count();
            let above = ys.iter().filter(|y| **y > 0.05 + 1e-9).count();
            assert!(
                below == 0 || above == 0,
                "a triangle crosses the construction line: {ys:?}"
            );
        }
    }

    #[test]
    fn saving_and_reopening_a_custom_section_keeps_its_construction_objects() {
        let mut view = square_view();
        view.push_line(DVec2::new(0.02, 0.02), DVec2::new(0.08, 0.02));
        view.push_circle(DVec2::new(0.05, 0.07), 0.01);
        assert!(view.set_construction(&BTreeSet::from([4]), &BTreeSet::from([0]), true));
        view.generate_mesh().expect("the square meshes");
        let section = view
            .save_section(SectionId::new(1), "Guided".to_owned())
            .expect("the draft is a section");
        assert_eq!(
            section.construction.len(),
            3,
            "one construction line and the two halves of the circle"
        );

        let mut reopened = SectionView::default();
        assert_eq!(reopened.open_section(&section), None);
        assert_eq!(reopened.line_count(), 5);
        assert_eq!(reopened.circle_count(), 1);
        assert_eq!(
            reopened.construction_lines(),
            [false, false, false, false, true]
        );
        assert_eq!(reopened.construction_circles(), [true]);
        assert_eq!(reopened.tessellation(), section.tessellation.as_ref());
        // Saving the reopened draft again writes the same construction curves.
        let again = reopened
            .save_section(SectionId::new(2), "Guided".to_owned())
            .expect("the reopened draft is a section");
        assert_eq!(again.construction, section.construction);
    }

    #[test]
    fn a_point_placed_on_a_line_splits_it_and_drops_the_pick() {
        let mut view = SectionView::default();
        view.open("Bar".to_owned());
        view.push_line(DVec2::ZERO, DVec2::new(0.1, 0.0));
        view.set_selection(BTreeSet::new(), BTreeSet::from([0]), BTreeSet::new());
        let splits = view.push_point(DVec2::new(0.05, 0.0));
        assert_eq!(
            splits,
            [Split {
                at: DVec2::new(0.05, 0.0),
                kind: SplitKind::Point
            }]
        );
        assert_eq!(view.line_count(), 2);
        assert_eq!(view.point_count(), 3);
        assert!(view.selection().is_empty(), "a split renumbers the lines");
    }

    #[test]
    fn a_line_crossing_another_splits_both_lines() {
        let mut view = SectionView::default();
        view.open("Bar".to_owned());
        view.push_line(DVec2::ZERO, DVec2::new(0.1, 0.0));
        let splits = view.push_line(DVec2::new(0.05, -0.05), DVec2::new(0.05, 0.05));
        assert_eq!(
            splits,
            [Split {
                at: DVec2::new(0.05, 0.0),
                kind: SplitKind::Crossing
            }]
        );
        assert_eq!(view.line_count(), 4);
        assert_eq!(view.point_count(), 5);
        // The crossing is a junction: no closed contour, and no section to save.
        assert!(view.fill.is_none());
        assert_eq!(
            view.draft().expect("a draft is open").loops(),
            Err(DraftError::Junction)
        );
        assert!(!view.savable());
    }

    #[test]
    fn a_point_on_an_edge_keeps_the_closed_contour_whole() {
        let mut view = SectionView::default();
        view.open("Bar".to_owned());
        for (start, end) in [
            (DVec2::ZERO, DVec2::new(0.1, 0.0)),
            (DVec2::new(0.1, 0.0), DVec2::new(0.1, 0.1)),
            (DVec2::new(0.1, 0.1), DVec2::new(0.0, 0.1)),
            (DVec2::new(0.0, 0.1), DVec2::ZERO),
        ] {
            view.push_line(start, end);
        }
        assert_eq!(view.line_count(), 4);
        assert_eq!(view.push_point(DVec2::new(0.05, 0.0)).len(), 1);
        assert_eq!(view.line_count(), 5);
        assert!(
            view.fill.is_some(),
            "the split edge is still the closed square"
        );
        let fill = view.fill.as_ref().expect("the split square is filled");
        assert!((fill.area() - 0.01).abs() < 1e-9);
    }

    #[test]
    fn a_move_that_drags_a_line_across_another_splits_both() {
        let mut view = SectionView::default();
        view.open("Bar".to_owned());
        view.push_line(DVec2::ZERO, DVec2::new(0.1, 0.0));
        view.push_line(DVec2::new(0.05, 0.05), DVec2::new(0.05, 0.15));
        view.set_selection(BTreeSet::from([2, 3]), BTreeSet::new(), BTreeSet::new());
        let moved = view.moved_points();
        let splits = view.move_points(&moved, DVec2::new(0.0, -0.1));
        assert_eq!(splits.len(), 1);
        assert_eq!(splits[0].kind, SplitKind::Crossing);
        assert!(
            splits[0].at.distance(DVec2::new(0.05, 0.0)) < 1e-12,
            "the lines cross at (0.05, 0), got {:?}",
            splits[0].at
        );
        assert_eq!(view.line_count(), 4);
        assert_eq!(view.point_count(), 5);
        assert!(view.selection().is_empty(), "the split renumbers the lines");
    }

    #[test]
    fn restoring_a_draft_never_re_splits_it() {
        let mut view = SectionView::default();
        view.open("Bar".to_owned());
        // A draft that crosses itself, built raw: the snapshot restores it exactly as it was.
        let draft = view.draft.as_mut().expect("a draft is open");
        draft.push_line(DVec2::ZERO, DVec2::new(0.1, 0.0));
        draft.push_line(DVec2::new(0.05, -0.05), DVec2::new(0.05, 0.05));
        let state = view.draft_state().expect("a draft is open");
        view.push_line(DVec2::new(0.0, 0.1), DVec2::new(0.1, 0.1));
        assert_ne!(view.draft_state().expect("a draft is open"), state);
        assert!(view.restore_draft(&state));
        assert_eq!(
            view.line_count(),
            2,
            "the restore is exact, not re-resolved"
        );
    }

    #[test]
    fn a_draft_is_unsaved_until_the_project_holds_it() {
        let mut view = SectionView::default();
        // No draft: nothing to warn about.
        assert!(!view.unsaved());
        // A fresh `section custom` draft holds nothing until something is drawn.
        let _ = view.open("Sketch".to_owned());
        assert!(!view.unsaved(), "an empty draft is not unsaved work");
        view.push_line(DVec2::ZERO, DVec2::new(0.1, 0.0));
        assert!(view.unsaved(), "drawn geometry the project does not have");
        // A save the project took is the new baseline.
        view.mark_saved();
        assert!(!view.unsaved());
        // A further edit is unsaved work again; an undo back to the saved state is not.
        let saved = view.draft_state().expect("a draft is open");
        view.push_line(DVec2::new(0.1, 0.0), DVec2::new(0.1, 0.1));
        assert!(view.unsaved());
        assert!(view.restore_draft(&saved));
        assert!(!view.unsaved(), "undo back to what the project holds");

        // `section edit`: the draft a model section loads in is what the project holds.
        let section = square_view()
            .save_section(SectionId::new(1), "Bar".to_owned())
            .expect("the square is a section");
        let mut editing = SectionView::default();
        assert_eq!(editing.open_section(&section), None);
        assert!(
            !editing.unsaved(),
            "the section just loaded is the project's"
        );
        editing.push_line(DVec2::new(0.0, 0.1), DVec2::new(0.05, 0.1));
        assert!(editing.unsaved());

        // Closing (`section discard`) drops the draft, hides the pane and names what it held.
        assert_eq!(editing.close().as_deref(), Some("Bar"));
        assert!(!editing.has_draft());
        assert!(!editing.visible);
        assert!(!editing.unsaved());
        // An empty draft closes without a name.
        let mut empty = SectionView::default();
        let _ = empty.open("Sketch".to_owned());
        assert_eq!(empty.close(), None);
    }

    #[test]
    fn a_circle_cuts_the_line_it_crosses_and_two_circles_cut_each_other() {
        let mut view = SectionView::default();
        view.open("Bar".to_owned());
        view.push_line(DVec2::ZERO, DVec2::new(0.1, 0.0));
        // A circle drawn across the line cuts the line at its circumference and is cut into two
        // arcs itself, between the two crossings: the pieces a click or a box can select.
        let splits = view.push_circle(DVec2::new(0.05, 0.0), 0.02);
        assert_eq!(
            splits.iter().map(|split| split.kind).collect::<Vec<_>>(),
            [
                SplitKind::Circle,
                SplitKind::Circle,
                SplitKind::CircleCut(2)
            ]
        );
        assert_eq!(view.line_count(), 5, "three line pieces and two arcs");
        assert!(view.draft().expect("a draft is open").circles().is_empty());
        // Two circles crossing cut each other into arcs: neither stays a circle.
        let mut view = SectionView::default();
        view.open("Bar".to_owned());
        view.push_circle(DVec2::new(0.05, 0.0), 0.02);
        let splits = view.push_circle(DVec2::new(0.08, 0.0), 0.02);
        assert!(
            splits
                .iter()
                .any(|split| matches!(split.kind, SplitKind::Circles(_))),
            "the circle crossing is reported: {splits:?}"
        );
        assert!(view.draft().expect("a draft is open").circles().is_empty());
    }

    #[test]
    fn the_radius_edit_arms_on_a_circle_or_fillet_and_escapes_through_its_own_line() {
        let mut view = SectionView::default();
        view.open("Bar".to_owned());
        view.push_circle(DVec2::new(0.05, 0.05), 0.02);
        // A circle is armed by its index, and the creation tool in hand goes down with it.
        assert_eq!(view.arm_radius(RadiusTarget::Circle(0)), Ok(()));
        assert!(view.editing_radius());
        assert_eq!(view.armed(), None);
        assert_eq!(view.escape_command().as_deref(), Some(SECTION_RADIUS_OFF));
        // The `Radius` field reads the live distance from the centre until something is typed,
        // and the edit ends as the line the console could have taken.
        let mut edit = RadiusEdit::new(RadiusTarget::Circle(0));
        assert_eq!(edit.radius(12.5), Some(12.5));
        assert_eq!(
            edit.command(12.5).as_deref(),
            Some("section radius circle 1 12.5")
        );
        assert!(!edit.apply(Stroke::Type('3')));
        assert!(!edit.apply(Stroke::Type('0')));
        assert_eq!(edit.radius(12.5), Some(30.0));
        assert_eq!(
            edit.command(12.5).as_deref(),
            Some("section radius circle 1 30")
        );
        // `,`/`Tab` after a typed number validates, `Enter` always does, and a typed zero is no
        // radius at all.
        assert!(edit.apply(Stroke::Next));
        assert!(edit.apply(Stroke::Place));
        let mut zero = RadiusEdit::new(RadiusTarget::Line(4));
        zero.apply(Stroke::Type('0'));
        assert_eq!(zero.radius(12.5), None);
        assert_eq!(zero.command(12.5), None);
        // Putting the edit down leaves the selection mode, and nothing is left to escape.
        assert!(view.clear_radius());
        assert!(!view.editing_radius());
        assert_eq!(view.escape_command(), None);
        assert!(!view.clear_radius());
        // A circle or arc the draft does not hold is missing.
        assert_eq!(
            view.arm_radius(RadiusTarget::Circle(1)),
            Err(RadiusError::Missing)
        );
        assert_eq!(
            view.arm_radius(RadiusTarget::Line(0)),
            Err(RadiusError::Missing)
        );
    }

    #[test]
    fn setting_a_radius_sets_a_circle_and_refillets_a_fillet() {
        // A circle: the radius changes about its centre, and the edit in hand drops.
        let mut view = SectionView::default();
        view.open("Bar".to_owned());
        view.push_circle(DVec2::new(0.05, 0.05), 0.02);
        view.arm_radius(RadiusTarget::Circle(0))
            .expect("the circle is there");
        assert_eq!(
            view.set_radius(RadiusTarget::Circle(0), 0.03),
            Ok(Vec::new())
        );
        assert_eq!(view.draft().expect("a draft").circles()[0].radius, 0.03);
        assert!(
            !view.editing_radius(),
            "an outline edit drops the edit in hand"
        );
        // The radius it holds already changes nothing; a zero radius and a missing circle are
        // refused.
        assert_eq!(
            view.set_radius(RadiusTarget::Circle(0), 0.03),
            Ok(Vec::new())
        );
        assert_eq!(
            view.set_radius(RadiusTarget::Circle(0), 0.0),
            Err(RadiusError::NotPositive)
        );
        assert_eq!(
            view.set_radius(RadiusTarget::Circle(1), 0.02),
            Err(RadiusError::Missing)
        );

        // A filleted corner: the arc edge is re-filleted between its two lines, so the rounded
        // contour is still one closed loop, highlighted and ready to finish.
        let mut view = SectionView::default();
        view.open("Bar".to_owned());
        view.draft = Some(corner_draft());
        view.round_corner(0, 1, 0.02, FilletMethod::Fillet)
            .expect("a 20 mm fillet fits");
        assert_eq!(view.arm_radius(RadiusTarget::Line(3)), Ok(()));
        assert_eq!(view.set_radius(RadiusTarget::Line(3), 0.01), Ok(Vec::new()));
        let draft = view.draft().expect("a draft is open");
        let arc = draft.lines()[3].arc.expect("the fillet is still an arc");
        assert!((arc.radius - 0.01).abs() < 1e-12);
        assert!(view.fill.is_some(), "the re-filleted contour is closed");
        assert!(view.savable());
        // A radius too large for the fillet's two lines is refused and leaves the draft alone.
        assert_eq!(
            view.set_radius(RadiusTarget::Line(3), 0.2),
            Err(RadiusError::TooLarge)
        );
        assert_eq!(
            view.draft().expect("a draft").lines()[3]
                .arc
                .expect("an arc")
                .radius,
            0.01
        );
        // A straight line is no arc to re-radius.
        assert_eq!(
            view.arm_radius(RadiusTarget::Line(0)),
            Err(RadiusError::NotAnArc)
        );
    }

    #[test]
    fn the_radius_target_is_the_circle_or_fillet_under_the_pointer() {
        let mut draft = corner_draft();
        draft
            .round_corner(0, 1, 0.02, CornerKind::Fillet)
            .expect("a 20 mm fillet fits");
        draft.push_circle(DVec2::new(0.06, 0.06), 0.01);
        let view = View2d::default();
        let centre = centre();
        let at = |mm: (f64, f64)| view.screen(DVec2::new(mm.0, mm.1), centre);
        // The circle's centre and its circumference both name the circle, and the fillet's curve
        // names its arc edge.
        assert_eq!(
            radius_target_at(&draft, &view, centre, at((60.0, 60.0))),
            Some(RadiusTarget::Circle(0))
        );
        assert_eq!(
            radius_target_at(&draft, &view, centre, at((70.0, 60.0))),
            Some(RadiusTarget::Circle(0))
        );
        assert_eq!(
            radius_target_at(&draft, &view, centre, at((5.858, 5.858))),
            Some(RadiusTarget::Line(3))
        );
        // A straight line and the empty canvas name nothing.
        assert_eq!(
            radius_target_at(&draft, &view, centre, at((50.0, 0.0))),
            None
        );
        assert_eq!(
            radius_target_at(&draft, &view, centre, at((200.0, 200.0))),
            None
        );
    }

    #[test]
    fn the_context_menu_offers_radius_over_a_circle_or_fillet_and_queues_its_edit() {
        let t = Language::English.translations();
        let state = SectionMenuState {
            selected: false,
            centrable: false,
            fittable: true,
            savable: true,
            radius: Some(RadiusTarget::Line(3)),
        };
        let labels = menu_labels(state);
        assert!(
            labels.iter().any(|label| label == t.section_menu_radius),
            "`Radius` is not painted: {labels:?}"
        );
        // Without a circle or fillet arc under the click the item is not there at all.
        let plain = SectionMenuState {
            radius: None,
            ..state
        };
        assert!(
            !menu_labels(plain)
                .iter()
                .any(|label| label == t.section_menu_radius),
            "a menu with nothing to edit offers no Radius"
        );

        // A left click on the item asks for the radius edit of that curve.
        let ctx = egui::Context::default();
        let at = egui::pos2(100.0, 100.0);
        let modifiers = egui::Modifiers::default();
        let mut input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(400.0, 300.0),
            )),
            ..Default::default()
        };
        let button = |pos: egui::Pos2, button: egui::PointerButton, pressed: bool| {
            egui::Event::PointerButton {
                pos,
                button,
                pressed,
                modifiers,
            }
        };
        let secondary = egui::PointerButton::Secondary;
        let primary = egui::PointerButton::Primary;
        menu_pass(&ctx, &mut input, vec![egui::Event::PointerMoved(at)], state);
        menu_pass(&ctx, &mut input, vec![button(at, secondary, true)], state);
        let (_, asked) = menu_pass(&ctx, &mut input, vec![button(at, secondary, false)], state);
        assert_eq!(asked, None, "opening the menu asks for nothing");
        let (labels, _) = menu_pass(&ctx, &mut input, Vec::new(), state);
        let target = labels
            .iter()
            .find(|(text, _)| text == t.section_menu_radius)
            .map(|(_, rect)| rect.center())
            .expect("the menu offers Radius");
        menu_pass(
            &ctx,
            &mut input,
            vec![egui::Event::PointerMoved(target)],
            state,
        );
        menu_pass(&ctx, &mut input, vec![button(target, primary, true)], state);
        let (_, asked) = menu_pass(
            &ctx,
            &mut input,
            vec![button(target, primary, false)],
            state,
        );
        assert_eq!(asked.as_deref(), Some("section radius line 4"));
    }
    #[test]
    fn a_lone_circle_segment_is_radius_editable_and_keeps_its_angles() {
        // Two crossing circles cut into arcs; delete every arc but one of the first circle's, so
        // the remaining arc is a circle segment with free ends.
        let mut view = SectionView::default();
        view.open("Bar".to_owned());
        view.push_circle(DVec2::new(0.05, 0.0), 0.03);
        view.push_circle(DVec2::new(0.07, 0.0), 0.03);
        let draft = view.draft().expect("a draft is open");
        assert!(draft.circles().is_empty(), "the circles cut each other");
        let segment = draft
            .lines()
            .iter()
            .position(|line| {
                line.arc
                    .is_some_and(|arc| arc.center.distance(DVec2::new(0.05, 0.0)) <= 1e-9)
            })
            .expect("an arc of the first circle");
        let others: BTreeSet<usize> = (0..draft.lines().len())
            .filter(|id| *id != segment)
            .collect();
        view.remove(&BTreeSet::new(), &others, &BTreeSet::new());
        let draft = view.draft().expect("a draft is open");
        assert_eq!(draft.lines().len(), 1);
        let edge = draft.lines()[0];
        let arc = edge.arc.expect("the segment is an arc");
        assert_eq!(draft.fillet_corner(0), None, "a segment is no fillet");
        // The pointer on the arc's curve targets the arc edge, and its radius is measured from
        // the circle's own centre.
        let screen = View2d::default();
        let centre = centre();
        let (from, to) = draft.line_points(edge);
        let middle = arc_points(arc, from, to, 2)[1];
        assert_eq!(
            radius_target_at(
                draft,
                &screen,
                centre,
                screen.screen(middle * MM_PER_M, centre)
            ),
            Some(RadiusTarget::Line(0))
        );
        assert_eq!(
            radius_anchor(draft, RadiusTarget::Line(0)),
            Some(arc.center)
        );
        assert_eq!(view.arm_radius(RadiusTarget::Line(0)), Ok(()));
        // The radius edit scales the segment about its centre: the arc keeps its start and end
        // angles.
        let angle = |point: DVec2| (point.y - arc.center.y).atan2(point.x - arc.center.x);
        let (from_angle, to_angle) = (angle(from), angle(to));
        assert_eq!(view.set_radius(RadiusTarget::Line(0), 0.05), Ok(Vec::new()));
        let draft = view.draft().expect("a draft is open");
        let edge = draft.lines()[0];
        let arc = edge.arc.expect("still an arc");
        assert!((arc.radius - 0.05).abs() < 1e-12);
        assert_eq!(arc.center, DVec2::new(0.05, 0.0));
        let (from, to) = draft.line_points(edge);
        assert!((angle(from) - from_angle).abs() < 1e-12);
        assert!((angle(to) - to_angle).abs() < 1e-12);
        assert!((from.distance(arc.center) - 0.05).abs() < 1e-12);
        assert!((to.distance(arc.center) - 0.05).abs() < 1e-12);
    }

    #[test]
    fn a_box_and_a_lasso_cover_an_arc_edge_on_its_curve() {
        // A semicircle above the x axis: from (0, 0) to (100, 0) through (50, 50).
        let arc = DraftArc {
            center: DVec2::new(0.05, 0.0),
            radius: 0.05,
            ccw: false,
        };
        let mut draft = SectionDraft::new("A".to_owned());
        draft.push_edge(DVec2::ZERO, DVec2::new(0.1, 0.0), Some(arc));
        let view = View2d::default();
        let centre = egui::pos2(200.0, 200.0);
        // A leftwards crossing box over the top of the arc: it touches the curve, nowhere near
        // the chord.
        let crossing = SectionBand::Rectangle {
            anchor: view.screen(DVec2::new(60.0, 60.0), centre),
            current: view.screen(DVec2::new(40.0, 40.0), centre),
        };
        let (points, lines, _) = covered(&draft, &view, centre, &crossing);
        assert_eq!(lines, vec![0], "the box covers the arc on its curve");
        assert!(points.is_empty(), "{points:?}");
        // A rightwards enclosing box must hold the whole curve: one round the top of the arc
        // leaves its ends out, so nothing is covered.
        let top = SectionBand::Rectangle {
            anchor: view.screen(DVec2::new(20.0, 20.0), centre),
            current: view.screen(DVec2::new(80.0, 60.0), centre),
        };
        let (points, lines, _) = covered(&draft, &view, centre, &top);
        assert!(lines.is_empty(), "{lines:?}");
        assert!(points.is_empty(), "{points:?}");
        let whole = SectionBand::Rectangle {
            anchor: view.screen(DVec2::new(-10.0, -10.0), centre),
            current: view.screen(DVec2::new(110.0, 60.0), centre),
        };
        let (points, lines, _) = covered(&draft, &view, centre, &whole);
        assert_eq!(lines, vec![0]);
        assert_eq!(points, vec![0, 1]);
        // A lasso round the top of the arc covers the arc edge alone.
        let lasso = SectionBand::Lasso {
            points: [
                view.screen(DVec2::new(40.0, 48.0), centre),
                view.screen(DVec2::new(60.0, 48.0), centre),
                view.screen(DVec2::new(50.0, 60.0), centre),
            ]
            .to_vec(),
        };
        let (points, lines, _) = covered(&draft, &view, centre, &lasso);
        assert_eq!(lines, vec![0]);
        assert!(points.is_empty(), "{points:?}");
    }
    #[test]
    fn the_context_menu_delete_item_queues_delete_when_something_is_picked() {
        let t = Language::English.translations();
        let state = SectionMenuState {
            selected: true,
            centrable: false,
            fittable: true,
            savable: true,
            radius: None,
        };
        // With something picked the menu offers `Move` and `Delete`, whatever the pointer is on.
        let labels = menu_labels(state);
        assert!(
            labels.iter().any(|label| label == t.menu_node_delete),
            "`Delete` is not painted: {labels:?}"
        );
        let ctx = egui::Context::default();
        let at = egui::pos2(100.0, 100.0);
        let modifiers = egui::Modifiers::default();
        let mut input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(400.0, 300.0),
            )),
            ..Default::default()
        };
        let button = |pos: egui::Pos2, button: egui::PointerButton, pressed: bool| {
            egui::Event::PointerButton {
                pos,
                button,
                pressed,
                modifiers,
            }
        };
        let secondary = egui::PointerButton::Secondary;
        let primary = egui::PointerButton::Primary;
        menu_pass(&ctx, &mut input, vec![egui::Event::PointerMoved(at)], state);
        menu_pass(&ctx, &mut input, vec![button(at, secondary, true)], state);
        let (_, asked) = menu_pass(&ctx, &mut input, vec![button(at, secondary, false)], state);
        assert_eq!(asked, None, "opening the menu asks for nothing");
        let (labels, _) = menu_pass(&ctx, &mut input, Vec::new(), state);
        let target = labels
            .iter()
            .find(|(text, _)| text == t.menu_node_delete)
            .map(|(_, rect)| rect.center())
            .expect("the menu offers Delete");
        menu_pass(
            &ctx,
            &mut input,
            vec![egui::Event::PointerMoved(target)],
            state,
        );
        menu_pass(&ctx, &mut input, vec![button(target, primary, true)], state);
        let (_, asked) = menu_pass(
            &ctx,
            &mut input,
            vec![button(target, primary, false)],
            state,
        );
        assert_eq!(asked.as_deref(), Some(DELETE_COMMAND));
    }
    #[test]
    fn a_line_through_a_circle_leaves_selectable_arcs() {
        // A circle, then a line crossing it twice: the circle becomes two arc edges between the
        // crossings, and each arc is picked, deleted and re-radiused like any other edge.
        let mut view = SectionView::default();
        view.open("Bar".to_owned());
        view.push_line(DVec2::new(0.0, 0.05), DVec2::new(0.10, 0.05));
        view.push_circle(DVec2::new(0.05, 0.05), 0.02);
        let draft = view.draft().expect("a draft is open");
        let arcs: Vec<usize> = draft
            .lines()
            .iter()
            .enumerate()
            .filter(|(_, line)| line.arc.is_some())
            .map(|(index, _)| index)
            .collect();
        assert_eq!(arcs.len(), 2, "the circle is cut into two arcs");
        assert!(draft.circles().is_empty());
        // A pointer on the bulge of either arc picks that arc edge and is a radius target.
        let screen = View2d::default();
        let centre = centre();
        for id in &arcs {
            let line = draft.lines()[*id];
            let value = line.arc.expect("an arc edge");
            let (from, to) = draft.line_points(line);
            let middle = arc_points(value, from, to, 4)[1];
            let pointer = screen.screen(middle * MM_PER_M, centre);
            assert_eq!(
                pick_draft(draft, &screen, centre, pointer),
                SectionPick {
                    point: None,
                    handle: None,
                    line: Some(*id),
                    circle: None
                }
            );
            assert_eq!(
                radius_target_at(draft, &screen, centre, pointer),
                Some(RadiusTarget::Line(*id))
            );
        }
        // Deleting one arc leaves the other one; its two ends travel with it when it is moved.
        let removed = arcs[1];
        view.remove(
            &BTreeSet::new(),
            &BTreeSet::from([removed]),
            &BTreeSet::new(),
        );
        assert_eq!(view.line_count(), 4, "three line pieces and the arc left");
        let segment = view
            .draft()
            .expect("a draft is open")
            .lines()
            .iter()
            .position(|line| line.arc.is_some())
            .expect("the arc left");
        view.set_selection(BTreeSet::new(), BTreeSet::from([segment]), BTreeSet::new());
        let moved = view.moved_points();
        let edge = view.draft().expect("a draft").lines()[segment];
        assert!(
            moved.contains(&edge.start) && moved.contains(&edge.end),
            "a picked arc carries both of its ends"
        );
        // The radius edit scales the arc about its centre: its start and end angles stay.
        let arc = edge.arc.expect("an arc");
        let (from, to) = view.draft().expect("a draft").line_points(edge);
        let angle = |point: DVec2| (point.y - arc.center.y).atan2(point.x - arc.center.x);
        let (from_angle, to_angle) = (angle(from), angle(to));
        assert_eq!(view.arm_radius(RadiusTarget::Line(segment)), Ok(()));
        assert_eq!(
            view.set_radius(RadiusTarget::Line(segment), 0.03),
            Ok(Vec::new())
        );
        let draft = view.draft().expect("a draft is open");
        let scaled = draft.lines()[segment].arc.expect("still an arc");
        assert!((scaled.radius - 0.03).abs() < 1e-12);
        assert_eq!(scaled.center, DVec2::new(0.05, 0.05));
        let (from, to) = draft.line_points(draft.lines()[segment]);
        assert!((angle(from) - from_angle).abs() < 1e-12);
        assert!((angle(to) - to_angle).abs() < 1e-12);
    }
    #[test]
    fn a_radius_edit_of_a_cut_circle_leaves_both_arcs_pickable() {
        // A circle and a line crossing it twice: two arcs and a chord. Changing the radius of
        // one arc changes the radius of the circle it runs on, so both arcs stay on their own
        // circle - no arc is drawn kinked with an end off it - and both are still picked on
        // their curve and named by the radius edit.
        let mut view = SectionView::default();
        view.open("Bar".to_owned());
        view.push_line(DVec2::new(0.0, 0.05), DVec2::new(0.10, 0.05));
        view.push_circle(DVec2::new(0.05, 0.05), 0.02);
        let arcs: Vec<usize> = view
            .draft()
            .expect("a draft is open")
            .lines()
            .iter()
            .enumerate()
            .filter(|(_, line)| line.arc.is_some())
            .map(|(index, _)| index)
            .collect();
        assert_eq!(arcs.len(), 2, "the circle is cut into two arcs");
        assert_eq!(
            view.set_radius(RadiusTarget::Line(arcs[0]), 0.03),
            Ok(Vec::new())
        );
        let draft = view.draft().expect("a draft is open");
        let screen = View2d::default();
        let centre = centre();
        for id in &arcs {
            let line = draft.lines()[*id];
            let arc = line.arc.expect("still an arc");
            assert!(
                (arc.radius - 0.03).abs() < 1e-12,
                "arc {id} has radius {}",
                arc.radius
            );
            let (from, to) = draft.line_points(line);
            for end in [from, to] {
                assert!((end.distance(arc.center) - arc.radius).abs() <= 1e-6);
            }
            let middle = arc_points(arc, from, to, 4)[1];
            let pointer = screen.screen(middle * MM_PER_M, centre);
            assert_eq!(
                pick_draft(draft, &screen, centre, pointer),
                SectionPick {
                    point: None,
                    handle: None,
                    line: Some(*id),
                    circle: None
                }
            );
            assert_eq!(
                radius_target_at(draft, &screen, centre, pointer),
                Some(RadiusTarget::Line(*id))
            );
        }
    }

    #[test]
    fn the_modifier_lines_are_the_canonical_forms() {
        assert_eq!(
            section_rotate_command(DVec2::new(10.0, -5.0), 90.0),
            "section rotate 10 -5 90"
        );
        assert_eq!(
            section_scale_command(DVec2::new(0.0, 0.0), 0.5),
            "section scale 0 0 0.5"
        );
        assert_eq!(
            section_symmetry_command(DVec2::ZERO, DVec2::new(0.0, 100.0)),
            "section symmetry 0 0 0 100"
        );
        assert_eq!(
            section_copy_command(DVec2::new(30.0, 20.0)),
            "section copy by 30 20"
        );
        assert_eq!(section_offset_command(5.0), "section offset 5");
        assert_eq!(section_offset_command(-2.5), "section offset -2.5");
    }

    #[test]
    fn the_rotate_angle_is_measured_from_the_reference_ray() {
        let center = DVec2::ZERO;
        // From `+Y` (the reference) to `+Z` is a positive quarter turn; back is negative.
        let reference = Some(DVec2::X);
        assert!((rotate_angle(center, reference, DVec2::new(0.0, 10.0)) - 90.0).abs() < 1e-9);
        assert!((rotate_angle(center, reference, DVec2::new(0.0, -10.0)) + 90.0).abs() < 1e-9);
        assert!((rotate_angle(center, reference, DVec2::new(10.0, 0.0))).abs() < 1e-9);
        // On the centre the angle reads zero: there is no ray to measure.
        assert_eq!(rotate_angle(center, reference, center), 0.0);
        // A reference of `-Y` puts a pointer on `+Y` a half turn away, wrapped into (−180, 180].
        let reverse = Some(DVec2::NEG_X);
        assert!((rotate_angle(center, reverse, DVec2::X) - 180.0).abs() < 1e-9);
        // No reference reads the angle from `+Y`.
        assert!((rotate_angle(center, None, DVec2::new(0.0, 10.0)) - 90.0).abs() < 1e-9);
        // `wrap_degrees` keeps the turn in (−180, 180].
        assert_eq!(wrap_degrees(270.0), -90.0);
        assert_eq!(wrap_degrees(-270.0), 90.0);
        assert_eq!(wrap_degrees(180.0), 180.0);
    }

    #[test]
    fn the_scale_factor_reads_the_crosshair_against_the_picked_extent() {
        let base = DVec2::ZERO;
        // A selection reaching 100 mm from its base reads 1.0 where the pointer is at 100 mm, 2.0
        // at 200 mm and 0.5 at 50 mm; on the base it collapses to zero.
        assert!((scale_factor(DVec2::new(100.0, 0.0), base, 100.0) - 1.0).abs() < 1e-12);
        assert!((scale_factor(DVec2::new(0.0, 200.0), base, 100.0) - 2.0).abs() < 1e-12);
        assert!((scale_factor(DVec2::new(-50.0, 0.0), base, 100.0) - 0.5).abs() < 1e-12);
        assert_eq!(scale_factor(base, base, 100.0), 0.0);
        // A selection with no extent from its base has no factor at all.
        assert_eq!(scale_factor(DVec2::new(10.0, 0.0), base, 0.0), 0.0);
        // A typed factor is a positive number and nothing else.
        assert_eq!(parse_factor("2.5"), Some(2.5));
        assert_eq!(parse_factor("0"), None);
        assert_eq!(parse_factor("-1"), None);
        assert_eq!(parse_factor("x"), None);
    }

    #[test]
    fn arming_a_modifier_drops_the_tool_and_esc_queues_its_off_line() {
        let mut view = SectionView::default();
        view.open("Bar".to_owned());
        view.push_line(DVec2::ZERO, DVec2::new(0.1, 0.0));
        view.set_selection(BTreeSet::from([0]), BTreeSet::new(), BTreeSet::new());
        // The rotate: the creation tool goes down, the gesture is in hand and `Esc` queues its
        // own `off` line.
        view.arm_modifier(SectionModifier::Rotate);
        assert_eq!(view.armed(), None, "a modifier is a selection gesture");
        assert_eq!(view.modifier(), Some(SectionModifier::Rotate));
        assert_eq!(view.escape_command(), Some("section rotate off".to_owned()));
        // Every modifier arms in turn and only its own `off` line puts it down.
        for modifier in [
            SectionModifier::Move,
            SectionModifier::Scale,
            SectionModifier::Symmetry,
            SectionModifier::Copy,
            SectionModifier::Erase,
        ] {
            view.arm_modifier(modifier);
            assert_eq!(view.modifier(), Some(modifier), "{modifier:?}");
            // A move or a copy in flight is dropped without a command, like the 3D move; the
            // gestures that read a field or the erase mode queue their own `off` line.
            if !matches!(modifier, SectionModifier::Move | SectionModifier::Copy) {
                assert_eq!(
                    view.escape_command(),
                    Some(modifier.off_command()),
                    "{modifier:?}"
                );
            }
            assert!(
                !view.cancel_modifier(SectionModifier::Rotate)
                    || modifier == SectionModifier::Rotate,
                "{modifier:?} was put down by another modifier's line"
            );
            assert!(view.cancel_modifier(modifier), "{modifier:?}");
            assert_eq!(view.modifier(), None, "{modifier:?}");
        }
        // A creation tool in hand drops a modifier that was armed.
        view.arm_modifier(SectionModifier::Scale);
        view.set_tool(Some(SectionTool::Line));
        assert_eq!(view.modifier(), None);
    }

    #[test]
    fn esc_puts_the_tool_down_first_and_then_clears_the_selection() {
        let mut view = SectionView::default();
        view.open("Bar".to_owned());
        view.push_line(DVec2::ZERO, DVec2::new(0.1, 0.0));
        view.set_tool(None);
        // In the plain selection mode with nothing picked there is nothing to put down.
        assert_eq!(view.escape_command(), None);
        // With a pick, `Esc` clears it - the twin of the 3D view's `select clear`.
        view.set_selection(BTreeSet::from([0]), BTreeSet::new(), BTreeSet::new());
        assert_eq!(
            view.escape_command().as_deref(),
            Some(SECTION_CLEAR_SELECTION)
        );
        // A creation tool in hand goes first: `Esc` queues its own `off` line. Arming the tool
        // already cleared the pick (a creation tool draws new geometry without one), and putting
        // the tool down keeps whatever pick the console set since.
        view.set_tool(Some(SectionTool::Line));
        assert!(
            view.selection().is_empty(),
            "arming a creation tool clears the pick"
        );
        assert_eq!(
            view.escape_command(),
            Some("section tool line off".to_owned())
        );
        view.set_selection(BTreeSet::from([0]), BTreeSet::new(), BTreeSet::new());
        view.set_tool(None);
        assert_eq!(
            view.escape_command().as_deref(),
            Some(SECTION_CLEAR_SELECTION),
            "putting the tool down keeps the pick"
        );
        // A modifier in hand - its select items step included - goes first too.
        view.set_selection(BTreeSet::new(), BTreeSet::new(), BTreeSet::new());
        view.arm_modifier(SectionModifier::Rotate);
        assert_eq!(
            view.escape_command(),
            Some("section rotate off".to_owned()),
            "the select items step is put down before the selection is cleared"
        );
        view.cancel_modifier(SectionModifier::Rotate);
        assert_eq!(view.escape_command(), None, "nothing is picked");
        view.set_selection(BTreeSet::from([0]), BTreeSet::new(), BTreeSet::new());
        view.arm_modifier(SectionModifier::Rotate);
        assert_eq!(
            view.escape_command(),
            Some("section rotate off".to_owned()),
            "a picked gesture goes first"
        );
        view.cancel_modifier(SectionModifier::Rotate);
        assert_eq!(
            view.escape_command().as_deref(),
            Some(SECTION_CLEAR_SELECTION)
        );
        // A move or a copy in flight is dropped without a command (by `cancel_gesture`), so it
        // never clears the selection underneath it on the same press.
        view.arm_modifier(SectionModifier::Move);
        assert_eq!(view.escape_command(), None);
        view.cancel_modifier(SectionModifier::Move);
        assert_eq!(
            view.escape_command().as_deref(),
            Some(SECTION_CLEAR_SELECTION)
        );
        // A radius edit goes first as well.
        view.push_circle(DVec2::new(0.05, 0.05), 0.02);
        view.set_selection(BTreeSet::from([0]), BTreeSet::new(), BTreeSet::new());
        assert_eq!(view.arm_radius(RadiusTarget::Circle(0)), Ok(()));
        assert_eq!(view.escape_command().as_deref(), Some(SECTION_RADIUS_OFF));
        view.clear_radius();
        assert_eq!(
            view.escape_command().as_deref(),
            Some(SECTION_CLEAR_SELECTION)
        );
    }

    #[test]
    fn arming_a_creation_tool_clears_the_pick_and_putting_it_down_does_not() {
        let mut view = SectionView::default();
        view.open("Bar".to_owned());
        view.push_line(DVec2::ZERO, DVec2::new(0.1, 0.0));
        // Every creation tool clears the pick it was armed over; the mesh tool included.
        for tool in SectionTool::ALL.into_iter().chain([SectionTool::Mesh]) {
            view.set_tool(None);
            view.set_selection(BTreeSet::from([0]), BTreeSet::new(), BTreeSet::new());
            view.set_tool(Some(tool));
            assert!(view.selection().is_empty(), "{tool:?} kept the pick");
        }
        // Arming the very tool already in hand clears the pick too.
        view.set_tool(Some(SectionTool::Line));
        view.set_selection(BTreeSet::from([0]), BTreeSet::new(), BTreeSet::new());
        view.set_tool(Some(SectionTool::Line));
        assert!(
            view.selection().is_empty(),
            "re-arming the tool clears the pick"
        );
        // Putting the tools down - `section tool select` - keeps a pick; it is what the
        // modifiers do to arm their own gesture over it.
        view.set_tool(None);
        view.set_selection(BTreeSet::from([0]), BTreeSet::new(), BTreeSet::new());
        view.set_tool(None);
        assert_eq!(view.selection().points(), &BTreeSet::from([0]));
        view.arm_modifier(SectionModifier::Rotate);
        assert_eq!(view.selection().points(), &BTreeSet::from([0]));
    }

    #[test]
    fn a_modifier_with_nothing_picked_asks_for_the_items_first() {
        let mut view = SectionView::default();
        view.open("Bar".to_owned());
        // An empty draft holds nothing to act on: no modifier arms.
        view.arm_modifier(SectionModifier::Rotate);
        assert_eq!(view.modifier(), None);

        view.push_line(DVec2::ZERO, DVec2::new(0.1, 0.0));
        // With one object drawn and nothing picked the modifier parks in its select items step:
        // the icon reads lit, `Esc` queues its own `off` line and no gesture point is asked yet.
        for modifier in [
            SectionModifier::Move,
            SectionModifier::Rotate,
            SectionModifier::Scale,
            SectionModifier::Symmetry,
            SectionModifier::Copy,
            SectionModifier::Offset,
            SectionModifier::Erase,
        ] {
            view.arm_modifier(modifier);
            assert_eq!(view.modifier(), Some(modifier), "{modifier:?}");
            assert_eq!(
                view.escape_command(),
                Some(modifier.off_command()),
                "{modifier:?}"
            );
            assert!(!view.moving(), "{modifier:?} asks no origin yet");
            assert!(view.cancel_modifier(modifier), "{modifier:?}");
            assert_eq!(view.modifier(), None, "{modifier:?}");
        }

        // `Enter` confirms the pick: the hand-over starts the gesture's own first step - or
        // answers `delete` for the erase gesture.
        let mut move_origin = None;
        let mut copy_origin = None;
        let mut edit = None;
        assert_eq!(
            hand_over_modifier(
                &mut move_origin,
                &mut copy_origin,
                &mut edit,
                SectionModifier::Erase
            ),
            Some(DELETE_COMMAND)
        );
        assert!(move_origin.is_none() && copy_origin.is_none() && edit.is_none());
        assert_eq!(
            hand_over_modifier(
                &mut move_origin,
                &mut copy_origin,
                &mut edit,
                SectionModifier::Move
            ),
            None
        );
        assert!(move_origin.is_some(), "the move asks its origin");
        assert!(copy_origin.is_none() && edit.is_none());
        assert_eq!(
            hand_over_modifier(
                &mut move_origin,
                &mut copy_origin,
                &mut edit,
                SectionModifier::Copy
            ),
            None
        );
        assert!(copy_origin.is_some(), "the copy asks its origin");
        for (modifier, expected) in [
            (SectionModifier::Rotate, "rotate"),
            (SectionModifier::Scale, "scale"),
            (SectionModifier::Symmetry, "symmetry"),
            (SectionModifier::Offset, "offset"),
        ] {
            let mut move_origin = None;
            let mut copy_origin = None;
            let mut edit = None;
            assert_eq!(
                hand_over_modifier(&mut move_origin, &mut copy_origin, &mut edit, modifier),
                None,
                "{expected}"
            );
            assert_eq!(
                edit.as_ref().map(ModifierEdit::modifier),
                Some(modifier),
                "{expected}"
            );
        }

        // The select items step is kept while the pick is cleared and through an emptied
        // selection, while a gesture that acts on a pick goes with it.
        view.arm_modifier(SectionModifier::Scale);
        assert_eq!(view.modifier(), Some(SectionModifier::Scale));
        view.set_selection(BTreeSet::new(), BTreeSet::new(), BTreeSet::new());
        assert_eq!(
            view.modifier(),
            Some(SectionModifier::Scale),
            "the select items step survives an empty pick"
        );
        view.set_selection(BTreeSet::from([0]), BTreeSet::new(), BTreeSet::new());
        view.arm_modifier(SectionModifier::Rotate);
        assert!(view.edit_armed(), "a pick arms the rotate gesture at once");
        view.set_selection(BTreeSet::new(), BTreeSet::new(), BTreeSet::new());
        assert_eq!(view.modifier(), None, "clearing the pick drops the gesture");
    }

    #[test]
    fn the_construction_toggle_asks_for_the_items_when_nothing_is_picked() {
        let mut view = SectionView::default();
        view.open("Bar".to_owned());
        // An empty draft holds nothing to act on: no step arms.
        view.arm_construction(ConstructionAction::Toggle);
        assert!(!view.selecting_construction());
        assert_ne!(
            view.escape_command().as_deref(),
            Some(SECTION_CONSTRUCTION_CANCEL)
        );

        view.push_line(DVec2::ZERO, DVec2::new(0.1, 0.0));
        view.push_line(DVec2::new(0.0, 0.05), DVec2::new(0.1, 0.05));
        // With nothing picked the toggle parks in its select items step: the creation tool goes
        // down, the step is no modifier gesture, and `Esc` queues `section construction cancel`.
        view.set_tool(Some(SectionTool::Line));
        view.arm_construction(ConstructionAction::Toggle);
        assert_eq!(view.armed(), None, "the step puts the creation tool down");
        assert!(view.selecting_construction());
        assert_eq!(view.modifier(), None, "not a modifier gesture");
        assert_eq!(
            view.escape_command().as_deref(),
            Some(SECTION_CONSTRUCTION_CANCEL)
        );

        // Only a line or a circle confirms it: a pick of points alone keeps the step armed. A
        // modifier still confirms on a point alone.
        let pending = SelectingFor::Construction(ConstructionAction::Toggle);
        let pick = |points: &[usize], lines: &[usize], circles: &[usize]| {
            let mut selection = SectionSelection::default();
            selection.replace(
                points.iter().copied().collect(),
                lines.iter().copied().collect(),
                circles.iter().copied().collect(),
            );
            selection
        };
        assert!(!confirms_selecting(pending, &SectionSelection::default()));
        assert!(!confirms_selecting(pending, &pick(&[0], &[], &[])));
        assert!(confirms_selecting(pending, &pick(&[], &[1], &[])));
        assert!(confirms_selecting(pending, &pick(&[], &[], &[0])));
        assert!(confirms_selecting(
            SelectingFor::Modifier(SectionModifier::Move),
            &pick(&[0], &[], &[])
        ));

        // `Enter` hands the pick over by queueing the action's own line: `toggle`, `on` or `off`.
        for (action, line) in [
            (ConstructionAction::Toggle, "section construction toggle"),
            (ConstructionAction::On, "section construction on"),
            (ConstructionAction::Off, "section construction off"),
        ] {
            assert_eq!(action.command(), line);
            // The armed action is remembered, and a second arm replaces it.
            view.arm_construction(action);
            assert!(view.selecting_construction());
        }

        // The step survives an empty pick, a modifier's `off` leaves it alone, and `cancel` puts
        // it down; a modifier armed over it takes the step, and `cancel` leaves the modifier.
        view.arm_construction(ConstructionAction::On);
        view.set_selection(BTreeSet::new(), BTreeSet::new(), BTreeSet::new());
        assert!(view.selecting_construction(), "survives an empty pick");
        assert!(!view.cancel_modifier(SectionModifier::Rotate));
        assert!(view.selecting_construction());
        assert!(view.cancel_construction());
        assert!(!view.selecting_construction());
        assert!(!view.cancel_construction(), "nothing armed any more");
        assert_eq!(view.escape_command(), None);
        view.arm_construction(ConstructionAction::Toggle);
        view.arm_modifier(SectionModifier::Rotate);
        assert!(!view.selecting_construction());
        assert!(!view.cancel_construction());
        assert_eq!(view.modifier(), Some(SectionModifier::Rotate));
    }

    #[test]
    fn a_circle_is_picked_on_its_circumference_and_takes_the_modifiers() {
        let mut view = SectionView::default();
        view.open("Bar".to_owned());
        view.push_circle(DVec2::ZERO, 0.02);
        let draft = view.draft().expect("a draft").clone();
        let centre = egui::pos2(200.0, 200.0);
        let screen = View2d::default();
        // On the circumference the circle is picked; on the centre the centre point wins.
        let on_circle = screen.screen(DVec2::new(0.0, 20.0), centre);
        let pick = pick_draft(&draft, &screen, centre, on_circle);
        assert_eq!(pick.circle, Some(0), "{pick:?}");
        assert_eq!(pick.point, None);
        let at_centre = screen.screen(DVec2::ZERO, centre);
        let pick = pick_draft(&draft, &screen, centre, at_centre);
        assert_eq!(pick.point, Some(0), "{pick:?}");
        assert_eq!(pick.circle, None);
        // The line a click on the second circle queues, and its `Shift` twin.
        let pick = SectionPick {
            circle: Some(1),
            ..SectionPick::default()
        };
        assert_eq!(
            pick.selection_line(false).as_deref(),
            Some("section select circle 2")
        );
        assert_eq!(
            pick.selection_line(true).as_deref(),
            Some("section select circle 2 toggle")
        );

        // The selection's moved set carries the picked circle's centre: every modifier acts on
        // it - the move grabs the centre, the offset measures the circle, and the copy moves the
        // circle with the copied centre.
        view.set_selection(BTreeSet::new(), BTreeSet::new(), BTreeSet::from([0]));
        assert_eq!(view.moved_points(), vec![0]);
        let distance = draft
            .offset_distance(&view.moved_points(), &[], DVec2::new(0.03, 0.0))
            .expect("the circle to measure against");
        assert!((distance - 0.01).abs() < 1e-12, "{distance}");
        let copy = draft.copy_plan(
            &view.moved_points(),
            &[],
            &PlaneTransform::translation(DVec2::new(0.0, 0.05)),
        );
        assert_eq!(copy.circles.len(), 1);
        assert!((copy.circles[0].radius - 0.02).abs() < 1e-12);
    }

    #[test]
    fn a_box_covers_a_circle_on_its_circumference() {
        let mut draft = SectionDraft::new("C".to_owned());
        draft.push_circle(DVec2::ZERO, 0.02);
        let view = View2d::default();
        let centre = egui::pos2(200.0, 200.0);
        // A box drawn leftwards is a crossing one: it touches the right-hand side of the
        // circumference and covers the circle (without its centre, which lies outside the box).
        let crossing = SectionBand::Rectangle {
            anchor: view.screen(DVec2::new(30.0, -30.0), centre),
            current: view.screen(DVec2::new(5.0, 30.0), centre),
        };
        let (points, lines, circles) = covered(&draft, &view, centre, &crossing);
        assert_eq!(circles, vec![0]);
        assert!(lines.is_empty());
        assert!(points.is_empty(), "{points:?}");
        // A rightwards enclosing box must hold the whole circumference: the middle of the disc
        // and its centre alone cover no circle.
        let middle = SectionBand::Rectangle {
            anchor: view.screen(DVec2::new(-5.0, -5.0), centre),
            current: view.screen(DVec2::new(5.0, 5.0), centre),
        };
        let (points, _lines, circles) = covered(&draft, &view, centre, &middle);
        assert_eq!(points, vec![0], "the centre point is in the box");
        assert!(circles.is_empty(), "{circles:?}");
        // A box round the whole circle encloses it.
        let whole = SectionBand::Rectangle {
            anchor: view.screen(DVec2::new(-30.0, -30.0), centre),
            current: view.screen(DVec2::new(30.0, 30.0), centre),
        };
        let (points, _lines, circles) = covered(&draft, &view, centre, &whole);
        assert_eq!(circles, vec![0]);
        assert_eq!(points, vec![0]);
    }
}
