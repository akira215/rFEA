//! The selection overlay: what the pointer is on and what the user picked, drawn over the
//! 3D view.
//!
//! A ring and an id mark every selected **node**, a thicker line and an id **beside it** mark
//! every selected **beam**, the beam being drawn is previewed as a line from the point the first
//! click landed on to the point the next one would use, and every selected beam carries its
//! **local gizmo** - three arrows from its start node: `x` along the member, `y` the
//! reference axis the orientation angle turns and `z` normal to both, standing up at zero.
//!
//! The overlay also paints the points an action is about to use, as the marks the user already
//! knows: the hover ring a node snapping paints (on the node a creation tool snapped to, on the node
//! the move captured, and on the **middle of the member in hand**, which rides on the ghost), the
//! mid handle's triangle, and the snap handle's hourglass.
//!
//! The **selection window** is drawn here too, because it belongs over the 3D view like the rest:
//! its translucent fill under the highlights, the objects it currently covers in the **hover**
//! highlight (the look of what the pointer is about to pick, without ids), and its dashed perimeter
//! above them; only the validating click, which applies the real selection, turns them into the
//! selected look. The rectangle takes the crossing colour when the pointer went left of the anchor
//! and the enclosing one when it went right; the lasso always uses the crossing colour, and its
//! surface is triangulated so a concave path fills only what it encloses.
//!
//! It is an egui overlay on the background layer, like the orientation gizmo, and for the
//! same reasons: the text is crisp at any DPI without loading a font asset, nothing has to
//! be added to the scene, a ring cannot z-fight with the marker it surrounds, and the
//! whole thing follows the pointer without a picking pass. The projection comes from
//! [`OrbitCamera::project`], the very pose the frame is rendered with, so a ring sits on
//! its marker instead of trailing it.
//!
//! The overlay never interacts: it publishes no response, queues no command and asks for
//! no redraw. It only draws what the selection, the hovers and the beam tool already say.

use bevy::math::DVec3;
use bevy::prelude::*;
use bevy_egui::{EguiContexts, egui};

use super::gizmo::{PanelBands, frame_color};
use crate::app::settings::{
    BeamDisplay, BeamTool, FontSettings, NodeDisplay, NodeTool, SelectionWindowDisplay,
};
use crate::model::{Beam, BeamId, Model, Node, NodeId};
use crate::viewport::{
    Band, MoveCapture, MoveTool, OrbitCamera, SelectMode, Selection, SelectionWindow,
    ViewProjection, world, world_of,
};

/// Id of the egui layer the overlay paints in.
const LAYER_ID: &str = "rfea_selection_overlay";

/// Space between a ring and the id of a selected node above it, in points.
const TAG_GAP: f32 = 6.0;

/// Space between a member and the id of a selected beam, in points.
///
/// The id is never lettered on the member: it is pushed off the line along the member's
/// **screen perpendicular** by this gap, plus half the width the highlight line is drawn with
/// and the text's own half extent across it.
const BEAM_TAG_GAP: f32 = 6.0;

/// Size of an id, relative to the menu font.
const TAG_SCALE: f32 = 0.85;

/// Smallest width the highlight line of a beam is drawn with, in points.
///
/// `beams size 0` hides the members; their highlight still has to be visible, or a hidden
/// beam could not be seen to be selected.
const MIN_BEAM_WIDTH: f32 = 1.0;

/// Stroke width of an axis of a local gizmo, in points.
const LOCAL_AXIS_WIDTH: f32 = 1.6;

/// Length of the arrowhead of an axis, in points.
const LOCAL_ARROW: f32 = 7.0;

/// Half-angle of an arrowhead, in radians.
const LOCAL_ARROW_ANGLE: f32 = 0.45;

/// Radius of the dot on the origin of a local gizmo, in points.
const LOCAL_ORIGIN_DOT: f32 = 2.0;

/// Shortest axis that is still drawn, in points.
///
/// An axis pointing at the viewer projects onto its origin; there is nothing to draw then,
/// and a stroke shorter than this would only smear the dot.
const MIN_AXIS_LENGTH: f32 = 0.5;

/// Stroke width of a snap handle - the mid handle's triangle and the snap handle's hourglass - in
/// points.
///
/// Thinner than a node highlight: the mark is small, so a band as thick as the hover ring would fill
/// most of the shape it only outlines.
const HANDLE_STROKE: f32 = 1.5;

/// How a node's highlight ring marks it.
///
/// The two states read their extra diameter and their colour from the display settings
/// (`nodes hover|selection diameter|color`), so the user decides how the two rings look.
/// The ring is a **filled band around the marker**, not a disc over it: its inner edge is
/// the marker's own edge, so the node stays visible in the middle. The hover ring is the
/// smaller, sand-gold one; the selection ring is wider and near-white.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Emphasis {
    /// The pointer is on the node.
    Hovered,
    /// The user selected the node.
    Selected,
    /// The selection window currently covers the node.
    ///
    /// It takes the **hover** look - the state of an object the user is about to pick - so the
    /// picture the box paints is the promise of a pick; only the validating click, which applies
    /// the real selection, turns it into the selected look.
    Preview,
}

impl Emphasis {
    /// Extra diameter of the ring this state is drawn with, in points.
    fn diameter(self, display: NodeDisplay) -> f32 {
        match self {
            Self::Hovered | Self::Preview => display.hover_diameter(),
            Self::Selected => display.selection_diameter(),
        }
    }

    /// Colour of the ring - and, for a selected node, of its id.
    fn color(self, display: NodeDisplay) -> egui::Color32 {
        match self {
            Self::Hovered | Self::Preview => display.hover_color(),
            Self::Selected => display.selection_color(),
        }
    }
}

/// How a beam's highlight line marks it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Line {
    /// The pointer is on the beam.
    Hovered,
    /// The user selected the beam.
    Selected,
    /// The selection window currently covers the beam.
    ///
    /// The sibling of [`Emphasis::Preview`]: the **hover** look until the box is validated.
    Preview,
}

impl Line {
    /// Extra width added to the beam's own on-screen width, in points.
    fn extra_width(self, display: BeamDisplay) -> f32 {
        match self {
            Self::Hovered | Self::Preview => display.hover_width(),
            Self::Selected => display.selection_width(),
        }
    }

    /// Colour of the line - and, for a selected beam, of its id.
    fn color(self, display: BeamDisplay) -> egui::Color32 {
        match self {
            Self::Hovered | Self::Preview => display.hover_color(),
            Self::Selected => display.selection_color(),
        }
    }
}

/// One node marker as the overlay draws it.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Glyph {
    /// The node it stands for.
    id: NodeId,
    /// Centre of its marker, in points from the top-left corner of the window.
    center: egui::Pos2,
    /// Radius of its marker on screen, in points.
    radius: f32,
    /// Whether it is hovered or selected.
    emphasis: Emphasis,
}

impl Glyph {
    /// Outer radius of the highlight ring, in points.
    ///
    /// The extra diameter of the state is added to the marker's own, so the ring is a
    /// constant amount larger than the node at any zoom instead of drifting off it. The
    /// ring starts at [`Self::radius`] - the marker's own screen edge - so the node it
    /// marks stays visible in the middle instead of being hidden by its highlight.
    fn ring_outer(self, display: NodeDisplay) -> f32 {
        self.radius + 0.5 * self.emphasis.diameter(display)
    }
}

/// One beam as the overlay draws it.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Span {
    /// The beam it stands for.
    id: BeamId,
    /// Screen position of its start node, in points from the top-left of the window.
    start: egui::Pos2,
    /// Screen position of its end node.
    end: egui::Pos2,
}

impl Span {
    /// The middle of the member on screen, which its id is pushed away from.
    fn middle(self) -> egui::Pos2 {
        self.start + (self.end - self.start) * 0.5
    }

    /// Unit vector across the member on the screen.
    ///
    /// It is the member's own screen direction turned a quarter turn, on the side that reads
    /// as **above** the member. A member standing straight up on the screen has no such side,
    /// so its id goes to its right; a member pointing at the viewer collapses onto a point and
    /// has no direction at all, so its id is simply put above it.
    fn normal(self) -> egui::Vec2 {
        let along = self.end - self.start;
        let length = along.length();
        if length <= f32::EPSILON {
            return egui::vec2(0.0, -1.0);
        }
        let normal = egui::vec2(-along.y, along.x) / length;
        // Screen `y` grows downwards, so "above" is the negative `y`.
        if normal.y < 0.0 || (normal.y == 0.0 && normal.x > 0.0) {
            normal
        } else {
            -normal
        }
    }

    /// Where the id of the beam is centred, in points from the top-left of the window.
    ///
    /// The id never sits on the member: it is moved off the middle along [`Self::normal`] by
    /// half the highlight line's width, [`BEAM_TAG_GAP`] and half the text's own extent across
    /// that direction, then kept inside `area`.
    fn tag_centre(self, size: egui::Vec2, line_width: f32, area: egui::Rect) -> egui::Pos2 {
        let normal = self.normal();
        let half_extent = 0.5 * (size.x * normal.x.abs() + size.y * normal.y.abs());
        let offset = 0.5 * line_width + BEAM_TAG_GAP + half_extent;
        clamp_to_band(self.middle() + normal * offset, size, area)
    }
}

/// The local gizmo of one selected beam, as the overlay draws it.
///
/// `x` runs from the start node towards the end node, `y` is the reference axis the
/// orientation angle turns and `z = x × y` closes the frame - see [`Beam::local_axes`].
#[derive(Debug, Clone, Copy, PartialEq)]
struct LocalGizmo {
    /// The start node of the member, where the three axes meet, in points.
    origin: egui::Pos2,
    /// The tips of `x`, `y` and `z`, in that order, in points.
    tips: [egui::Pos2; 3],
}

/// Where the overlay projects into.
#[derive(Debug, Clone, Copy)]
struct Screen {
    /// The whole viewport, in points: what the camera renders into.
    window: egui::Rect,
    /// The part of the window the docked panels leave to the 3D view.
    area: egui::Rect,
}

impl Screen {
    /// Size of the camera's viewport, in points.
    fn size(self) -> Vec2 {
        Vec2::new(self.window.width(), self.window.height())
    }

    /// The window position a projected point is drawn at.
    fn at(self, point: Vec2) -> egui::Pos2 {
        egui::pos2(self.window.min.x + point.x, self.window.min.y + point.y)
    }
}

/// What one pass of the overlay draws with.
#[derive(Debug, Clone, Copy)]
struct Look {
    /// The window and the band the 3D view keeps.
    screen: Screen,
    /// The projection in use.
    mode: ViewProjection,
    /// How large the node markers are drawn, and in which colour.
    nodes: NodeDisplay,
    /// How thick the beams are drawn, and in which colours they are highlighted.
    beams: BeamDisplay,
    /// The menu font size, which the ids scale with.
    font_size: f32,
}

/// Draws the rings and ids of the selected nodes, the highlight lines and ids of the
/// selected beams, and the beam being drawn.
#[allow(clippy::too_many_arguments)]
pub(crate) fn selection_overlay(
    mut contexts: EguiContexts,
    fonts: Res<FontSettings>,
    nodes: Res<NodeDisplay>,
    beams: Res<BeamDisplay>,
    model: Res<Model>,
    selection: Res<Selection>,
    projection: Res<ViewProjection>,
    bands: PanelBands,
    tool: Res<BeamTool>,
    node_tool: Res<NodeTool>,
    move_tool: Res<MoveTool>,
    window: Res<SelectionWindow>,
    window_look: Res<SelectionWindowDisplay>,
    cameras: Query<&OrbitCamera>,
) {
    // The three captures of the creation tools: the node the beam tool snapped to, the middle of
    // the member either tool snapped to, and the point of the member either tool captured.
    let snapped = tool.snap;
    let middle = tool.middle.or(node_tool.middle);
    let beam_snap = tool.beam_snap.or(node_tool.beam_snap);
    // ... and the point the graphical move captured, which marks itself the same way: a ring for a
    // node, the mid handle's triangle for a member's middle.
    let move_capture = move_tool.grab_ref().and_then(|grab| grab.capture);
    // The handle of the member in hand: a node ring on the middle of the ghost, while the gesture runs.
    let move_handle = move_tool.handle_point();
    let drawing = snapped.is_some()
        || middle.is_some()
        || beam_snap.is_some()
        || move_capture.is_some()
        || move_handle.is_some();
    if selection.is_empty()
        && selection.hovered_node().is_none()
        && selection.hovered_beam().is_none()
        && !drawing
        && !window.is_active()
    {
        return;
    }
    let Ok(ctx) = contexts.ctx_mut() else {
        return;
    };
    let Ok(camera) = cameras.single() else {
        return;
    };

    // The overlay stays inside the part of the window the 3D view really shows, so no
    // disc, line or id can ever be painted over the console, the tool bar or a table.
    // The camera viewport is that rectangle now, so it is also the projection's origin
    // and size.
    let area = bands.view_area(ctx.viewport_rect(), *fonts);
    let look = Look {
        screen: Screen { window: area, area },
        mode: *projection,
        nodes: *nodes,
        beams: *beams,
        font_size: fonts.menu(),
    };

    let painter = ctx
        .layer_painter(egui::LayerId::new(
            egui::Order::Background,
            egui::Id::new(LAYER_ID),
        ))
        .with_clip_rect(area);

    // The selection window is drawn **under** the highlights: its translucent fill first, so the
    // rings and lines of what it covers stay fully readable, then its dashed outline above them.
    let band = window.band();
    if let Some(band) = band {
        draw_band_fill(&painter, band, *window_look, look);
    }

    // While a node of the selection is being moved, its markers and members are drawn **only** as
    // ghosts (the move's preview stands in their place, `crate::viewport::move_tool`), so the
    // rings, the ids, the highlight lines and the local gizmos of the selection are not painted:
    // they would circle geometry the user no longer sees, at the place it is leaving.
    if !move_tool.is_previewing() {
        // The beams first: a node's disc and id stay on top of a line they share an end with.
        for id in selection.iter_beams() {
            if let Some(beam) = model.beam(id) {
                draw_beam(&painter, beam, Line::Selected, &model, camera, look);
            }
        }
        let hovered_beam = selection
            .hovered_beam()
            .filter(|id| !selection.contains_beam(*id))
            .and_then(|id| model.beam(id));
        if let Some(beam) = hovered_beam {
            draw_beam(&painter, beam, Line::Hovered, &model, camera, look);
        }

        for id in selection.iter_nodes() {
            if let Some(node) = model.node(id) {
                draw(&painter, node, Emphasis::Selected, camera, look);
            }
        }
        // A hovered node that is also selected keeps its selected look: the stronger state
        // wins, so the ring does not change as the pointer leaves.
        let hovered_node = selection
            .hovered_node()
            .filter(|id| !selection.contains_node(*id))
            .and_then(|id| model.node(id));
        if let Some(node) = hovered_node {
            draw(&painter, node, Emphasis::Hovered, camera, look);
        }

        // The local gizmo of every selected beam, drawn after the rings so a selected start node
        // never covers the axes: `x` along the member, `y` the reference axis the orientation
        // angle turns and `z` normal to both, so `z` stands up at zero orientation.
        for id in selection.iter_beams() {
            if let Some(beam) = model.beam(id)
                && let Some(gizmo) = local_gizmo(beam, &model, camera, look)
            {
                draw_local_gizmo(&painter, gizmo, look);
            }
        }

        // What the selection window currently covers: the **hover** highlight without the ids,
        // so the preview reads as "this is what the box would pick" - only the validating click,
        // which applies the real selection, turns them into the selected look. Objects already
        // selected keep their own highlight.
        for id in window.preview_beams() {
            if !selection.contains_beam(*id)
                && let Some(beam) = model.beam(*id)
            {
                draw_beam(&painter, beam, Line::Preview, &model, camera, look);
            }
        }
        for id in window.preview_nodes() {
            if !selection.contains_node(*id)
                && let Some(node) = model.node(*id)
            {
                draw(&painter, node, Emphasis::Preview, camera, look);
            }
        }
    }

    // The dashed outline sits above the highlights so the surface the box covers always reads.
    if let Some(band) = band {
        draw_band_outline(&painter, band, *window_look, look);
    }

    // The **middle of the member in hand**: a member is grabbed where no node stands, so the move
    // marks the point every field is measured from with the ring the node snapping paints - and it
    // rides on the ghost member, so it follows the pointer with the geometry it belongs to. A node
    // grab needs none: that node's own marker is the handle.
    if let Some(point) = move_handle {
        draw_snap(&painter, point, camera, look);
    }

    // The node the beam tool is snapped to: the same ring a hover paints, so the user sees
    // which node the member is about to end on.
    if let Some(point) = snapped {
        draw_snap(&painter, point, camera, look);
    }
    // The middle of the member a creation tool snapped to: a small triangle in the node hover
    // colour - the same mark the status bar's middle-snap icon carries.
    if let Some(point) = middle {
        draw_middle(&painter, point, camera, look);
    }
    // The point of the member a creation tool snapped to: the snap handle - an hourglass - in the
    // same colour, sized by the user (`beams snap size`).
    if let Some(snap) = beam_snap {
        draw_snap_handle(&painter, snap.point, camera, look);
    }
    // The point the move's object snapping captured: the node's hover ring, or the mid handle's
    // triangle - the same marks the creation tools draw for the same captures.
    match move_capture {
        Some(MoveCapture::Node(point)) => draw_snap(&painter, point, camera, look),
        Some(MoveCapture::Middle(point)) => draw_middle(&painter, point, camera, look),
        None => {}
    }
}

/// Draws `node` as `emphasis`, unless it is behind the camera or out of view.
fn draw(
    painter: &egui::Painter,
    node: &Node,
    emphasis: Emphasis,
    camera: &OrbitCamera,
    look: Look,
) {
    let Some(glyph) = glyph(node, camera, look, emphasis) else {
        return;
    };
    paint(painter, glyph, look);
}

/// Draws `beam` as `line`, unless an end is behind the camera or out of view.
fn draw_beam(
    painter: &egui::Painter,
    beam: &Beam,
    line: Line,
    model: &Model,
    camera: &OrbitCamera,
    look: Look,
) {
    let Some(span) = span(beam, model, camera, look) else {
        return;
    };
    let width = beam_width(beam, model, camera, look) + line.extra_width(look.beams);
    painter.line_segment(
        [span.start, span.end],
        egui::Stroke::new(width.max(MIN_BEAM_WIDTH), line.color(look.beams)),
    );
    if line == Line::Selected {
        paint_span_tag(painter, span, width, line.color(look.beams), look);
    }
}

/// Stroke width of the selection window's dashed outline, in points.
const BAND_STROKE: f32 = 1.0;

/// Length of one dash of the selection window's outline, in points.
const BAND_DASH: f32 = 5.0;

/// Gap between two dashes of the selection window's outline, in points.
const BAND_GAP: f32 = 4.0;

/// The outline and the fill colour of a band.
///
/// A rectangle selects **crossing** when the pointer went left (light green) and **enclosing**
/// when it went right (light blue); the lasso is a crossing selection too. The fill is the
/// outline colour at the transparency the user chose, so the two always match.
fn band_colors(band: Band<'_>, display: SelectionWindowDisplay) -> (egui::Color32, egui::Color32) {
    let color = match band {
        Band::Rectangle {
            mode: SelectMode::Window,
            ..
        } => display.window_color(),
        Band::Rectangle {
            mode: SelectMode::Crossing,
            ..
        }
        | Band::Lasso { .. } => display.crossing_color(),
    };
    let fill = egui::Color32::from_rgba_unmultiplied(
        color.r(),
        color.g(),
        color.b(),
        display.fill_alpha(),
    );
    (color, fill)
}

/// The rectangle of a band, in points from the top-left of the window.
fn band_rect(anchor: Vec2, current: Vec2, look: Look) -> egui::Rect {
    egui::Rect::from_two_pos(look.screen.at(anchor), look.screen.at(current))
}

/// Paints the translucent surface inside the band.
fn draw_band_fill(
    painter: &egui::Painter,
    band: Band<'_>,
    display: SelectionWindowDisplay,
    look: Look,
) {
    let (_, fill) = band_colors(band, display);
    if fill.a() == 0 {
        return;
    }
    match band {
        Band::Rectangle {
            anchor, current, ..
        } => {
            painter.rect_filled(band_rect(anchor, current, look), 0.0, fill);
        }
        Band::Lasso { points } => {
            let path: Vec<egui::Pos2> = points.iter().map(|point| look.screen.at(*point)).collect();
            let mesh = filled_polygon(&path, fill);
            if !mesh.is_empty() {
                painter.add(egui::Shape::from(mesh));
            }
        }
    }
}

/// Paints the dashed perimeter of the band.
fn draw_band_outline(
    painter: &egui::Painter,
    band: Band<'_>,
    display: SelectionWindowDisplay,
    look: Look,
) {
    let (color, _) = band_colors(band, display);
    let stroke = egui::Stroke::new(BAND_STROKE, color);
    let mut shapes = Vec::new();
    match band {
        Band::Rectangle {
            anchor, current, ..
        } => {
            let rect = band_rect(anchor, current, look);
            let corners = [
                rect.left_top(),
                rect.right_top(),
                rect.right_bottom(),
                rect.left_bottom(),
            ];
            for index in 0..corners.len() {
                egui::Shape::dashed_line_many(
                    &[corners[index], corners[(index + 1) % corners.len()]],
                    stroke,
                    BAND_DASH,
                    BAND_GAP,
                    &mut shapes,
                );
            }
        }
        Band::Lasso { points } => {
            let Some(first) = points.first() else {
                return;
            };
            let mut path: Vec<egui::Pos2> =
                points.iter().map(|point| look.screen.at(*point)).collect();
            // The lasso is a closed surface: its outline returns to where it started.
            path.push(look.screen.at(*first));
            egui::Shape::dashed_line_many(&path, stroke, BAND_DASH, BAND_GAP, &mut shapes);
        }
    }
    painter.extend(shapes);
}

/// A filled mesh for the closed polygon `points`, empty for fewer than three.
///
/// egui can only fill a **convex** path, so the lasso - which may double back and is rarely
/// convex - is triangulated first. Ear clipping keeps the surface inside the outline, which a
/// fan from the first vertex would not.
fn filled_polygon(points: &[egui::Pos2], color: egui::Color32) -> egui::Mesh {
    let mut mesh = egui::Mesh::default();
    if points.len() < 3 {
        return mesh;
    }
    for point in points {
        mesh.colored_vertex(*point, color);
    }
    for [a, b, c] in ear_clip(points) {
        mesh.add_triangle(a, b, c);
    }
    mesh
}

/// Ear-clipping triangulation of the simple polygon `points`, as index triples.
fn ear_clip(points: &[egui::Pos2]) -> Vec<[u32; 3]> {
    let mut triangles = Vec::new();
    if points.len() < 3 {
        return triangles;
    }
    let mut ring: Vec<usize> = (0..points.len()).collect();
    if signed_area(points) < 0.0 {
        ring.reverse();
    }
    let mut guard = 0;
    while ring.len() > 3 && guard <= points.len() * points.len() {
        guard += 1;
        let mut ear = None;
        for index in 0..ring.len() {
            let previous = ring[(index + ring.len() - 1) % ring.len()];
            let current = ring[index];
            let next = ring[(index + 1) % ring.len()];
            let (a, b, c) = (points[previous], points[current], points[next]);
            if cross(a, b, c) <= 0.0 {
                continue;
            }
            let contains = ring.iter().any(|&other| {
                other != previous
                    && other != current
                    && other != next
                    && point_in_triangle(points[other], a, b, c)
            });
            if !contains {
                triangles.push([previous as u32, current as u32, next as u32]);
                ear = Some(index);
                break;
            }
        }
        let Some(index) = ear else {
            break;
        };
        ring.remove(index);
    }
    if ring.len() > 3 {
        // A lasso that crosses itself has no ear to clip: fill a fan instead of nothing.
        for index in 1..ring.len() - 1 {
            triangles.push([ring[0] as u32, ring[index] as u32, ring[index + 1] as u32]);
        }
    } else if ring.len() == 3 {
        triangles.push([ring[0] as u32, ring[1] as u32, ring[2] as u32]);
    }
    triangles
}

/// Twice the signed area of the polygon `points`; its sign is the winding.
fn signed_area(points: &[egui::Pos2]) -> f32 {
    let mut area = 0.0;
    let mut previous = points.len() - 1;
    for current in 0..points.len() {
        area += points[previous].x * points[current].y - points[current].x * points[previous].y;
        previous = current;
    }
    0.5 * area
}

/// Twice the signed area of the triangle `a`, `b`, `c`; positive when the turn is left.
fn cross(a: egui::Pos2, b: egui::Pos2, c: egui::Pos2) -> f32 {
    (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x)
}

/// Whether `point` is inside the positively wound triangle `a`, `b`, `c`.
fn point_in_triangle(point: egui::Pos2, a: egui::Pos2, b: egui::Pos2, c: egui::Pos2) -> bool {
    cross(a, b, point) >= 0.0 && cross(b, c, point) >= 0.0 && cross(c, a, point) >= 0.0
}

/// The local gizmo of `beam`, or `None` when its start node is behind the camera or its
/// origin is outside the band the 3D view keeps.
///
/// The gizmo is `x` along the member, `y` the reference axis the orientation angle turns and
/// `z = x × y`. Each tip is the **projection of a world point** on that axis, at the world
/// length the camera draws `beams gizmo size` points long at the origin - not the direction
/// dotted against the camera basis. That is what keeps `x` exactly on the drawn member: under
/// a perspective view the member's screen direction is not the basis projection of its
/// direction, so a gizmo built from dots visibly leaves the member as soon as the view is
/// turned. An axis pointing at the viewer still collapses onto the origin instead of lying
/// about the depth.
fn local_gizmo(beam: &Beam, model: &Model, camera: &OrbitCamera, look: Look) -> Option<LocalGizmo> {
    let (from, to) = model.beam_ends(beam)?;
    let axis = Beam::axis(from, to)?;
    let origin = camera.project(world(from), look.screen.size(), look.mode)?;
    let origin = look.screen.at(origin.position);
    if !look.screen.area.contains(origin) {
        return None;
    }
    let (y, z) = beam.local_axes(axis);
    let length = gizmo_length(camera, world(from), look)?;
    let tips =
        [axis, y, z].map(|direction| tip(camera, from, direction, length, look).unwrap_or(origin));
    Some(LocalGizmo { origin, tips })
}

/// The world length one axis of a local gizmo stands for.
///
/// `beams gizmo size` is a screen length, so the gizmo keeps its size at any zoom: the world
/// length is the one the camera draws that many points long at the origin's distance.
fn gizmo_length(camera: &OrbitCamera, origin: Vec3, look: Look) -> Option<f32> {
    let points_per_metre = camera.project_radius(origin, 1.0, look.screen.size(), look.mode)?;
    (points_per_metre > f32::EPSILON).then(|| look.beams.gizmo_size() / points_per_metre)
}

/// Where `length` metres along `direction` from `from` are drawn, or `None` when that tip is
/// behind the camera.
fn tip(
    camera: &OrbitCamera,
    from: DVec3,
    direction: DVec3,
    length: f32,
    look: Look,
) -> Option<egui::Pos2> {
    let point = from + direction * f64::from(length);
    let point = camera.project(world(point), look.screen.size(), look.mode)?;
    Some(look.screen.at(point.position))
}

/// Draws `gizmo`: a dot on its origin and one arrow per axis, in the fixed axis palette.
fn draw_local_gizmo(painter: &egui::Painter, gizmo: LocalGizmo, look: Look) {
    painter.circle_filled(gizmo.origin, LOCAL_ORIGIN_DOT, look.beams.selection_color());
    for (index, tip) in gizmo.tips.into_iter().enumerate() {
        paint_arrow(painter, gizmo.origin, tip, frame_color(index));
    }
}

/// Draws one arrow from `origin` to `tip`, with a two-stroke head at its end.
fn paint_arrow(painter: &egui::Painter, origin: egui::Pos2, tip: egui::Pos2, color: egui::Color32) {
    let along = tip - origin;
    let length = along.length();
    if length < MIN_AXIS_LENGTH {
        return;
    }
    let stroke = egui::Stroke::new(LOCAL_AXIS_WIDTH, color);
    painter.line_segment([origin, tip], stroke);

    // The head: two strokes of `LOCAL_ARROW` back from the tip, at ±`LOCAL_ARROW_ANGLE`.
    let back = along / length;
    let wing = LOCAL_ARROW.min(length);
    let (sin, cos) = LOCAL_ARROW_ANGLE.sin_cos();
    for side in [-1.0, 1.0] {
        let (sin, cos) = (sin * side, cos);
        let arm = egui::vec2(back.x * cos - back.y * sin, back.x * sin + back.y * cos);
        painter.line_segment([tip, tip - arm * wing], stroke);
    }
}

/// Draws the hover ring around `point` - the circle a node's snapping paints.
///
/// It is the ring a hover paints - same colour, same extra diameter, same band around the marker -
/// because it means the same thing: this is the point the next action will use. The beam tool draws
/// it on the node it snapped to, the move on the node its snapping captured, and on the **middle of
/// the member in hand**, where no marker stands.
fn draw_snap(painter: &egui::Painter, point: DVec3, camera: &OrbitCamera, look: Look) {
    let world = world(point);
    let (Some(centre), Some(radius)) = (
        camera.project(world, look.screen.size(), look.mode),
        camera.project_radius(world, look.nodes.radius(), look.screen.size(), look.mode),
    ) else {
        return;
    };
    let centre = look.screen.at(centre.position);
    if !look.screen.area.contains(centre) {
        return;
    }
    let emphasis = Emphasis::Hovered;
    paint_ring(
        painter,
        centre,
        radius,
        radius + 0.5 * emphasis.diameter(look.nodes),
        emphasis,
        look,
    );
}

/// Draws the **mid handle** - a small outlined triangle - that marks the middle of the member a
/// creation tool snapped to, at `point`.
///
/// It is painted in the user's **node hover** colour (`nodes hover color`), because it says the same
/// thing a hover ring says: this is the point the next click will use. It is an **outline** - only its
/// three edges, nothing filled, [`HANDLE_STROKE`] thick - because there is no marker under it to keep
/// visible, only a point on a member, and its size is the user's (`beams middle size`, in points); a
/// size of `0` draws nothing, which is how the mark is turned off without turning the capture off.
fn draw_middle(painter: &egui::Painter, point: DVec3, camera: &OrbitCamera, look: Look) {
    let size = look.beams.middle_size();
    if size <= 0.0 {
        return;
    }
    let Some(centre) = camera.project(world(point), look.screen.size(), look.mode) else {
        return;
    };
    let centre = look.screen.at(centre.position);
    if !look.screen.area.contains(centre) {
        return;
    }
    let half = size * 0.5;
    painter.add(egui::Shape::closed_line(
        vec![
            centre + egui::vec2(0.0, -half),
            centre + egui::vec2(-half, half),
            centre + egui::vec2(half, half),
        ],
        egui::Stroke::new(HANDLE_STROKE, look.nodes.hover_color()),
    ));
}

/// Draws the **snap handle** - an outlined hourglass - that marks the point of the member a creation
/// tool snapped to, at `point`.
///
/// The sibling of [`draw_middle`], with the same colour and the same thin outline (`nodes hover color`,
/// [`HANDLE_STROKE`]): both marks say the point the next click will use, one halfway along the member
/// and one wherever the crosshair slides. It is two **outlined** triangles meeting at the captured
/// point - an hourglass stood on end, nothing filled - and its size is the user's (`beams snap size`, in
/// points); a size of `0` draws nothing.
fn draw_snap_handle(painter: &egui::Painter, point: DVec3, camera: &OrbitCamera, look: Look) {
    let size = look.beams.snap_size();
    if size <= 0.0 {
        return;
    }
    let Some(centre) = camera.project(world(point), look.screen.size(), look.mode) else {
        return;
    };
    let centre = look.screen.at(centre.position);
    if !look.screen.area.contains(centre) {
        return;
    }
    let half = size * 0.5;
    let wing = size * 0.32;
    let stroke = egui::Stroke::new(HANDLE_STROKE, look.nodes.hover_color());
    for side in [-1.0_f32, 1.0] {
        painter.add(egui::Shape::closed_line(
            vec![
                centre + egui::vec2(-wing, half * side),
                centre + egui::vec2(wing, half * side),
                centre,
            ],
            stroke,
        ));
    }
}

/// `node` as the overlay draws it, or `None` when it has no screen position or its marker
/// is outside the band the 3D view keeps.
fn glyph(node: &Node, camera: &OrbitCamera, look: Look, emphasis: Emphasis) -> Option<Glyph> {
    let world = world_of(node);
    let centre = camera.project(world, look.screen.size(), look.mode)?;
    let radius =
        camera.project_radius(world, look.nodes.radius(), look.screen.size(), look.mode)?;
    let glyph = Glyph {
        id: node.id,
        center: look.screen.at(centre.position),
        // The marker's own edge, which is what the ring starts on: no floor here, or the
        // highlight would stand off a marker it is too large for.
        radius,
        emphasis,
    };
    look.screen.area.contains(glyph.center).then_some(glyph)
}

/// `beam` as the overlay draws it, or `None` when an end is behind the camera or both ends
/// are outside the band the 3D view keeps.
fn span(beam: &Beam, model: &Model, camera: &OrbitCamera, look: Look) -> Option<Span> {
    let (from, to) = model.beam_ends(beam)?;
    let start = camera.project(world(from), look.screen.size(), look.mode)?;
    let end = camera.project(world(to), look.screen.size(), look.mode)?;
    let span = Span {
        id: beam.id,
        start: look.screen.at(start.position),
        end: look.screen.at(end.position),
    };
    let area = look.screen.area;
    (area.contains(span.start) || area.contains(span.end)).then_some(span)
}

/// How wide a beam is on screen, in points.
fn beam_width(beam: &Beam, model: &Model, camera: &OrbitCamera, look: Look) -> f32 {
    let Some((from, _)) = model.beam_ends(beam) else {
        return MIN_BEAM_WIDTH;
    };
    camera
        .project_radius(
            world(from),
            look.beams.radius(),
            look.screen.size(),
            look.mode,
        )
        .unwrap_or_default()
        .max(MIN_BEAM_WIDTH)
}

/// Where the id of `glyph` is centred: above its ring.
fn tag_position(glyph: Glyph, look: Look, size: egui::Vec2) -> egui::Pos2 {
    let above = glyph.center.y - glyph.ring_outer(look.nodes) - TAG_GAP - size.y * 0.5;
    clamp_to_band(egui::pos2(glyph.center.x, above), size, look.screen.area)
}

/// Keeps a text of `size` centred on `at` inside `area`.
fn clamp_to_band(at: egui::Pos2, size: egui::Vec2, area: egui::Rect) -> egui::Pos2 {
    let half = size * 0.5;
    egui::pos2(
        at.x.clamp(area.min.x + half.x, area.max.x - half.x),
        at.y.clamp(area.min.y + half.y, area.max.y - half.y),
    )
}

/// Draws one ring, and the id of a selected node.
fn paint(painter: &egui::Painter, glyph: Glyph, look: Look) {
    paint_ring(
        painter,
        glyph.center,
        glyph.radius,
        glyph.ring_outer(look.nodes),
        glyph.emphasis,
        look,
    );

    if glyph.emphasis != Emphasis::Selected {
        return;
    }
    // The id is a bare number with **no plate behind it**, so the viewport shows through:
    // it is lettered in the selection colour, which is what the user picks to read on
    // their own background.
    let color = glyph.emphasis.color(look.nodes);
    let font = egui::FontId::proportional(look.font_size * TAG_SCALE);
    let galley = painter.layout_no_wrap(glyph.id.to_string(), font, color);
    let centre = tag_position(glyph, look, galley.size());
    painter.galley(centre - galley.size() * 0.5, galley, color);
}

/// Fills the band between `inner` and `outer` around `centre`, in the colour of `emphasis`.
///
/// The band starts at the marker's own edge (`inner`), so the node is never hidden by its
/// own highlight. A zero extra diameter (`inner == outer`) draws nothing.
fn paint_ring(
    painter: &egui::Painter,
    centre: egui::Pos2,
    inner: f32,
    outer: f32,
    emphasis: Emphasis,
    look: Look,
) {
    let width = outer - inner;
    if width <= f32::EPSILON {
        return;
    }
    painter.circle_stroke(
        centre,
        inner + 0.5 * width,
        egui::Stroke::new(width, emphasis.color(look.nodes)),
    );
}

/// Draws the id of the beam `span` stands for: beside the member, never on it.
///
/// `line_width` is how thick the highlight line is drawn, which the id clears along with
/// [`BEAM_TAG_GAP`] - see [`Span::tag_centre`].
fn paint_span_tag(
    painter: &egui::Painter,
    span: Span,
    line_width: f32,
    color: egui::Color32,
    look: Look,
) {
    let font = egui::FontId::proportional(look.font_size * TAG_SCALE);
    let galley = painter.layout_no_wrap(span.id.to_string(), font, color);
    let centre = span.tag_centre(galley.size(), line_width, look.screen.area);
    painter.galley(centre - galley.size() * 0.5, galley, color);
}

#[cfg(test)]
mod tests {
    use bevy::math::DVec3;

    use super::*;
    use crate::model::ModelEdit;

    /// A look over an 800x600 window whose whole area is free for the 3D view.
    fn look() -> Look {
        let whole = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 600.0));
        Look {
            screen: Screen {
                window: whole,
                area: whole,
            },
            mode: ViewProjection::Perspective,
            nodes: NodeDisplay::default(),
            beams: BeamDisplay::default(),
            font_size: 13.0,
        }
    }

    /// A node at the camera's focus, which projects to the middle of the view.
    fn focused() -> Node {
        Node::at(NodeId::new(3), DVec3::new(0.0, 0.0, 0.9))
    }

    /// A model with nodes 1 and 2 and the beam that joins them.
    fn model_with_a_beam() -> Model {
        let mut model = Model::default();
        for (id, position) in [
            (1, DVec3::new(0.0, 0.0, 0.9)),
            (2, DVec3::new(0.0, 2.0, 0.9)),
        ] {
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

    /// A model with nodes 1 and 2 and the beam that joins them, both **off the focus** of the
    /// default camera - which is where a gizmo built from dots against the camera basis left
    /// the member.
    fn model_with_an_offset_beam() -> Model {
        let mut model = Model::default();
        for (id, position) in [
            (1, DVec3::new(2.0, 0.0, 0.9)),
            (2, DVec3::new(2.0, 2.0, 0.9)),
        ] {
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

    /// A model with a vertical member from the origin up to `(0, 0, 2)`.
    fn model_with_a_vertical_beam() -> Model {
        let mut model = Model::default();
        for (id, position) in [(1, DVec3::ZERO), (2, DVec3::new(0.0, 0.0, 2.0))] {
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

    /// The shapes a paint pass produced, without the texture uploads.
    fn painted(mut paint: impl FnMut(&egui::Painter)) -> Vec<egui::Shape> {
        let ctx = egui::Context::default();
        let mut output = ctx.run_ui(Default::default(), |ui| paint(ui.painter()));
        let shapes = std::mem::take(&mut output.shapes);
        output.textures_delta.clear();
        shapes.into_iter().map(|clipped| clipped.shape).collect()
    }

    /// The ring shapes of a paint pass: a circle with a stroke and no fill.
    fn rings(shapes: &[egui::Shape]) -> Vec<egui::epaint::CircleShape> {
        shapes
            .iter()
            .filter_map(|shape| match shape {
                egui::Shape::Circle(circle) if circle.stroke != egui::Stroke::NONE => Some(*circle),
                _ => None,
            })
            .collect()
    }

    /// The straight lines a paint pass drew, as their points and their stroke.
    fn segments(shapes: &[egui::Shape]) -> Vec<(Vec<egui::Pos2>, egui::Stroke)> {
        shapes
            .iter()
            .filter_map(|shape| match shape {
                egui::Shape::LineSegment { points, stroke } => Some((points.to_vec(), *stroke)),
                _ => None,
            })
            .collect()
    }

    /// The texts a paint pass drew, with their colour.
    fn texts(shapes: &[egui::Shape]) -> Vec<(String, egui::Color32)> {
        shapes
            .iter()
            .filter_map(|shape| match shape {
                egui::Shape::Text(text) => {
                    Some((text.galley.text().to_owned(), text.fallback_color))
                }
                _ => None,
            })
            .collect()
    }

    /// The texts a paint pass drew, with their centre and their size, in points.
    fn placed_texts(shapes: &[egui::Shape]) -> Vec<(String, egui::Pos2, egui::Vec2)> {
        shapes
            .iter()
            .filter_map(|shape| match shape {
                egui::Shape::Text(text) => Some((
                    text.galley.text().to_owned(),
                    text.pos + text.galley.size() * 0.5,
                    text.galley.size(),
                )),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn a_ring_surrounds_the_marker_it_marks() {
        let camera = OrbitCamera::default_pose();
        let look = look();
        let glyph = glyph(&focused(), &camera, look, Emphasis::Selected).expect("on screen");

        assert!((glyph.center - egui::pos2(400.0, 300.0)).length() < 1e-3);
        assert!(glyph.radius > 0.0);
        // The band starts on the marker's own edge and reaches half the extra diameter the
        // settings hold beyond it.
        let extra = look.nodes.selection_diameter();
        let outer = glyph.ring_outer(look.nodes);
        assert!((outer - (glyph.radius + 0.5 * extra)).abs() < 1e-6);

        let shapes = painted(|painter| paint(painter, glyph, look));
        let drawn = rings(&shapes);
        assert_eq!(drawn.len(), 1, "one ring");
        let ring = drawn[0];
        assert!((ring.stroke.width - 0.5 * extra).abs() < 1e-6);
        // Neither edge of the band reaches inside the marker: the node stays visible in
        // the middle instead of being covered by its own highlight.
        assert!((ring.radius - 0.5 * ring.stroke.width - glyph.radius).abs() < 1e-3);
        assert!((ring.radius + 0.5 * ring.stroke.width - outer).abs() < 1e-3);
        // The selection ring is the wider of the two.
        assert!(Emphasis::Hovered.diameter(look.nodes) < Emphasis::Selected.diameter(look.nodes));
    }

    #[test]
    fn both_rings_take_their_diameter_and_colour_from_the_settings() {
        let camera = OrbitCamera::default_pose();
        let nodes = NodeDisplay {
            hover_diameter: 12.0,
            hover_color: egui::Color32::from_rgb(0x00, 0x80, 0xFF),
            selection_diameter: 24.0,
            selection_color: egui::Color32::from_rgb(0xFF, 0x40, 0x00),
            ..NodeDisplay::default()
        };
        let look = Look { nodes, ..look() };
        let hovered = glyph(&focused(), &camera, look, Emphasis::Hovered).expect("on screen");
        let selected = glyph(&focused(), &camera, look, Emphasis::Selected).expect("on screen");

        // A larger extra diameter is a wider band outside the same marker ...
        assert!((hovered.ring_outer(nodes) - hovered.radius - 6.0).abs() < 1e-6);
        assert!((selected.ring_outer(nodes) - selected.radius - 12.0).abs() < 1e-6);
        // ... and each state paints with the colour of its own row.
        assert_eq!(Emphasis::Hovered.color(nodes), nodes.hover_color());
        assert_eq!(Emphasis::Selected.color(nodes), nodes.selection_color());
        // The marker colour is a setting of its own and never leaks into the rings.
        assert_ne!(nodes.hover_color(), nodes.color());
    }

    #[test]
    fn nodes_behind_the_camera_or_out_of_the_band_are_not_drawn() {
        let camera = OrbitCamera::default_pose();
        // Behind the camera, which looks along `-X` from the default pose.
        let behind = Node::at(NodeId::new(1), DVec3::new(30.0, 0.0, 0.0));
        assert_eq!(glyph(&behind, &camera, look(), Emphasis::Hovered), None);

        // The focus is in view, but a band that stops above it excludes it.
        let narrow = Look {
            screen: Screen {
                window: look().screen.window,
                area: egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(800.0, 200.0)),
            },
            ..look()
        };
        assert_eq!(glyph(&focused(), &camera, narrow, Emphasis::Selected), None);
        assert!(glyph(&focused(), &camera, look(), Emphasis::Selected).is_some());
    }

    #[test]
    fn a_tag_stays_inside_the_band_it_belongs_to() {
        let look = look();
        let size = egui::vec2(20.0, 14.0);
        let glyph = Glyph {
            id: NodeId::new(1),
            center: egui::pos2(400.0, 2.0),
            radius: 4.0,
            emphasis: Emphasis::Selected,
        };

        // A node at the very top edge cannot float its id above the band.
        assert!(tag_position(glyph, look, size).y >= look.screen.area.min.y + size.y * 0.5);
        // ... and one at the right edge keeps the whole id on screen.
        let edge = Glyph {
            center: egui::pos2(799.0, 300.0),
            ..glyph
        };
        assert!(tag_position(edge, look, size).x + size.x * 0.5 <= look.screen.area.max.x);
    }

    #[test]
    fn the_node_the_beam_tool_snapped_to_is_marked_like_a_hover() {
        let camera = OrbitCamera::default_pose();
        let look = look();
        let point = DVec3::new(0.0, 0.0, 0.9);

        let shapes = painted(|painter| draw_snap(painter, point, &camera, look));
        let drawn = rings(&shapes);
        assert_eq!(drawn.len(), 1, "the snapped node was not marked");
        // The ring is the one a hover paints - same centre, same edges, same colour - because
        // it means the same thing: this is the node the next click will use.
        let hovered = glyph(&focused(), &camera, look, Emphasis::Hovered).expect("on screen");
        assert!((drawn[0].center - hovered.center).length() < 1e-3);
        let half = 0.5 * drawn[0].stroke.width;
        assert!((drawn[0].radius - half - hovered.radius).abs() < 1e-3);
        assert!((drawn[0].radius + half - hovered.ring_outer(look.nodes)).abs() < 1e-3);
        assert_eq!(drawn[0].stroke.color, Emphasis::Hovered.color(look.nodes));
        // The node stays visible: the ring has no fill.
        assert_eq!(drawn[0].fill, egui::Color32::TRANSPARENT);
        // ... and no id: the ring marks where the member ends, not what is selected.
        assert!(texts(&shapes).is_empty());

        // A point behind the camera has no marker to mark.
        let behind =
            painted(|painter| draw_snap(painter, DVec3::new(0.0, 0.0, -10.0), &camera, look));
        assert!(rings(&behind).is_empty());
    }

    #[test]
    fn the_mid_handle_a_tool_snapped_to_is_a_triangle_in_the_hover_colour() {
        let camera = OrbitCamera::default_pose();
        let look = look();
        let point = DVec3::new(0.0, 0.0, 0.9);

        let shapes = painted(|painter| draw_middle(painter, point, &camera, look));
        // One outlined triangle, in the colour the user gave the node hover ring and with the
        // thickness of that highlight: it says the same thing a hover says - this is the point the
        // next click will use.
        let Some(egui::Shape::Path(path)) = shapes.first() else {
            panic!("the middle was not marked: {shapes:?}");
        };
        assert!(path.closed);
        assert_eq!(path.points.len(), 3, "a triangle");
        assert_eq!(path.fill, egui::Color32::TRANSPARENT, "the mark is filled");
        assert_eq!(
            path.stroke,
            egui::Stroke::new(HANDLE_STROKE, look.nodes.hover_color()).into(),
            "the outline is not the thin hover one"
        );
        // ... and it is thinner than the highlight it stands in for.
        assert!(HANDLE_STROKE < Emphasis::Hovered.diameter(look.nodes));
        // It is small, and it is centred on the projected middle.
        let centre = camera
            .project(world(point), look.screen.size(), look.mode)
            .expect("the point is in front of the camera")
            .position;
        let centre = look.screen.at(centre);
        let bounds = egui::Rect::from_points(&path.points);
        let size = look.beams.middle_size();
        assert!((bounds.width() - size).abs() < 1e-3, "{bounds:?}");
        assert!((bounds.height() - size).abs() < 1e-3, "{bounds:?}");
        assert!(bounds.center().distance(centre) < 1e-3, "{bounds:?}");
        // Nothing is lettered: the triangle marks a point on a member, not an object.
        assert!(texts(&shapes).is_empty());

        // Its size is the user's (`beams middle size`): a larger setting draws a larger triangle.
        let larger = Look {
            beams: BeamDisplay {
                middle_size: 24.0,
                ..BeamDisplay::default()
            },
            ..look
        };
        let shapes = painted(|painter| draw_middle(painter, point, &camera, larger));
        let Some(egui::Shape::Path(path)) = shapes.first() else {
            panic!("the middle was not marked: {shapes:?}");
        };
        assert!((egui::Rect::from_points(&path.points).width() - 24.0).abs() < 1e-3);
        // ... and `beams middle size 0` marks nothing at all.
        let hidden = Look {
            beams: BeamDisplay {
                middle_size: 0.0,
                ..BeamDisplay::default()
            },
            ..look
        };
        assert!(painted(|painter| draw_middle(painter, point, &camera, hidden)).is_empty());

        // A middle behind the camera has no mark.
        let behind =
            painted(|painter| draw_middle(painter, DVec3::new(0.0, 0.0, -10.0), &camera, look));
        assert!(behind.is_empty());
    }

    #[test]
    fn the_snap_handle_a_tool_captured_is_an_hourglass_in_the_hover_colour() {
        let camera = OrbitCamera::default_pose();
        let look = look();
        let point = DVec3::new(0.0, 0.0, 0.9);

        let shapes = painted(|painter| draw_snap_handle(painter, point, &camera, look));
        // Two outlined triangles meeting at the captured point - an hourglass stood on end - in the
        // colour the user gave the node hover ring and with that highlight's thickness: this is the
        // point the next click will use, and nothing is filled in.
        assert_eq!(shapes.len(), 2, "{shapes:?}");
        let mut bounds: Option<egui::Rect> = None;
        for shape in &shapes {
            let egui::Shape::Path(path) = shape else {
                panic!("the snap handle is not drawn as a path: {shape:?}");
            };
            assert!(path.closed);
            assert_eq!(path.points.len(), 3, "a triangle");
            assert_eq!(path.fill, egui::Color32::TRANSPARENT, "the mark is filled");
            assert_eq!(
                path.stroke,
                egui::Stroke::new(HANDLE_STROKE, look.nodes.hover_color()).into(),
                "the outline is not the thin hover one"
            );
            assert!(HANDLE_STROKE < Emphasis::Hovered.diameter(look.nodes));
            let rect = egui::Rect::from_points(&path.points);
            bounds = Some(bounds.map_or(rect, |all| all.union(rect)));
        }
        let bounds = bounds.expect("two triangles were painted");
        // It is as tall as the user asked (`beams snap size`) and centred on the captured point.
        let size = look.beams.snap_size();
        assert!((bounds.height() - size).abs() < 1e-3, "{bounds:?}");
        let centre = camera
            .project(world(point), look.screen.size(), look.mode)
            .expect("the point is in front of the camera")
            .position;
        let centre = look.screen.at(centre);
        assert!(bounds.center().distance(centre) < 1e-3, "{bounds:?}");
        // Nothing is lettered: the hourglass marks a point on a member, not an object.
        assert!(texts(&shapes).is_empty());

        // The size follows the setting, and `beams snap size 0` marks nothing at all.
        let larger = Look {
            beams: BeamDisplay {
                snap_size: 24.0,
                ..BeamDisplay::default()
            },
            ..look
        };
        let shapes = painted(|painter| draw_snap_handle(painter, point, &camera, larger));
        let mut taller: Option<egui::Rect> = None;
        for shape in &shapes {
            let egui::Shape::Path(path) = shape else {
                panic!("the snap handle is not filled: {shape:?}");
            };
            let rect = egui::Rect::from_points(&path.points);
            taller = Some(taller.map_or(rect, |all| all.union(rect)));
        }
        let taller = taller.expect("two triangles were painted");
        assert!((taller.height() - 24.0).abs() < 1e-3, "{taller:?}");
        let hidden = Look {
            beams: BeamDisplay {
                snap_size: 0.0,
                ..BeamDisplay::default()
            },
            ..look
        };
        assert!(painted(|painter| draw_snap_handle(painter, point, &camera, hidden)).is_empty());

        // A point behind the camera has no mark.
        let behind = painted(|painter| {
            draw_snap_handle(painter, DVec3::new(0.0, 0.0, -10.0), &camera, look)
        });
        assert!(behind.is_empty());
    }

    #[test]
    fn a_selected_node_paints_its_ring_and_its_id_with_no_plate() {
        let camera = OrbitCamera::default_pose();
        let look = look();
        let glyph = glyph(&focused(), &camera, look, Emphasis::Selected).expect("on screen");
        let shapes = painted(|painter| paint(painter, glyph, look));

        // One filled band around the marker, in the colour and at the width the settings
        // ask for: half the extra diameter, starting on the marker's own edge.
        let drawn = rings(&shapes);
        assert_eq!(drawn.len(), 1, "one ring");
        assert_eq!(drawn[0].stroke.color, look.nodes.selection_color());
        let extra = look.nodes.selection_diameter();
        assert!((drawn[0].stroke.width - 0.5 * extra).abs() < 1e-6);
        assert!((drawn[0].radius - 0.5 * drawn[0].stroke.width - glyph.radius).abs() < 1e-3);
        // The node is not hidden by its own highlight: nothing fills the ring.
        assert!(
            !shapes.iter().any(|shape| matches!(shape,
                egui::Shape::Circle(circle) if circle.fill != egui::Color32::TRANSPARENT)),
            "a filled disc covers the node"
        );

        // The id has no background, and it is lettered in the selection colour.
        assert!(
            !shapes
                .iter()
                .any(|shape| matches!(shape, egui::Shape::Rect(_))),
            "the id must not be given a background"
        );
        assert_eq!(
            texts(&shapes),
            [("3".to_owned(), look.nodes.selection_color())],
            "the bare id, in the selection colour"
        );
    }

    #[test]
    fn a_hovered_node_shows_its_ring_and_no_id() {
        let camera = OrbitCamera::default_pose();
        let look = look();
        let glyph = glyph(&focused(), &camera, look, Emphasis::Hovered).expect("on screen");
        let shapes = painted(|painter| paint(painter, glyph, look));

        let drawn = rings(&shapes);
        assert_eq!(drawn.len(), 1);
        assert_eq!(drawn[0].stroke.color, look.nodes.hover_color());
        assert!((drawn[0].stroke.width - 0.5 * look.nodes.hover_diameter()).abs() < 1e-6);
        assert_eq!(drawn[0].fill, egui::Color32::TRANSPARENT);
        assert!((drawn[0].radius - 0.5 * drawn[0].stroke.width - glyph.radius).abs() < 1e-3);
        assert!(texts(&shapes).is_empty(), "a hover is not a selection");
    }

    #[test]
    fn a_selected_beam_paints_a_line_along_it_and_its_id() {
        let model = model_with_a_beam();
        let camera = OrbitCamera::default_pose();
        let look = look();
        let beam = model.beam(BeamId::new(1)).expect("the beam exists");
        let line = span(beam, &model, &camera, look).expect("on screen");

        let shapes =
            painted(|painter| draw_beam(painter, beam, Line::Selected, &model, &camera, look));
        // One line - the member itself. Its local gizmo is a pass of its own, drawn after the
        // node rings so a selected start node never covers it.
        let segments = segments(&shapes);
        assert_eq!(segments.len(), 1, "the member line");
        for (points, stroke) in &segments {
            assert_eq!(points.len(), 2);
            // ... in the selection colour, at least as wide as the setting asks ...
            assert_eq!(stroke.color, look.beams.selection_color());
            assert!(stroke.width >= look.beams.selection_width());
        }
        // ... and the id of the beam, in the same colour, **beside** the member.
        assert_eq!(
            texts(&shapes),
            [("1".to_owned(), look.beams.selection_color())]
        );
        let middle = line.start + (line.end - line.start) * 0.5;
        assert!((line.middle() - middle).length() < 1e-6);

        let placed = placed_texts(&shapes);
        assert_eq!(placed.len(), 1, "one id");
        let (text, centre, size) = &placed[0];
        assert_eq!(text, "1");
        let offset = *centre - middle;
        // The id never sits on the member: it is displaced along the perpendicular alone ...
        let along = offset.dot((line.end - line.start).normalized());
        assert!(
            along.abs() < 1e-3,
            "the id slid along the member: {offset:?}"
        );
        assert!(
            offset.length() > BEAM_TAG_GAP,
            "the id sits on the member: {offset:?}"
        );
        // ... on the side that reads as "above" it on the screen ...
        assert!(offset.y <= 0.0, "the id is below the member: {offset:?}");
        // ... by the gap, the text's own half extent and half the highlight line.
        let normal = offset.normalized();
        let expected = 0.5 * segments[0].1.width
            + BEAM_TAG_GAP
            + 0.5 * (size.x * normal.x.abs() + size.y * normal.y.abs());
        assert!(
            (offset.length() - expected).abs() < 1e-3,
            "{offset:?} {size:?}"
        );
    }

    #[test]
    fn the_id_of_a_selected_beam_is_pushed_across_the_member() {
        let area = look().screen.area;
        let size = egui::vec2(18.0, 12.0);
        let across = Span {
            id: BeamId::new(1),
            start: egui::pos2(100.0, 300.0),
            end: egui::pos2(500.0, 300.0),
        };

        // A member running across the screen gets its id above it, never on it.
        let normal = across.normal();
        assert!(normal.y < 0.0 && normal.x.abs() < 1e-6, "{normal:?}");
        let tag = across.tag_centre(size, 0.0, area);
        assert!((tag.x - across.middle().x).abs() < 1e-3);
        assert!(tag.y < across.middle().y - BEAM_TAG_GAP);

        // A member standing straight up on the screen has no "above" side, so its id goes to
        // its right - whichever end is the start.
        for (start, end) in [
            (egui::pos2(300.0, 500.0), egui::pos2(300.0, 100.0)),
            (egui::pos2(300.0, 100.0), egui::pos2(300.0, 500.0)),
        ] {
            let up = Span {
                id: BeamId::new(1),
                start,
                end,
            };
            let tag = up.tag_centre(size, 0.0, area);
            assert!(tag.x > up.middle().x, "{tag:?}");
            assert!((tag.y - up.middle().y).abs() < 1e-3, "{tag:?}");
        }

        // The offset is the gap, the text's own half extent across the member and half the
        // highlight line's width - so a thick line is cleared too.
        let offset = across.tag_centre(size, 4.0, area) - across.middle();
        let expected = 2.0 + BEAM_TAG_GAP + 0.5 * size.y;
        assert!((offset.length() - expected).abs() < 1e-6, "{offset:?}");

        // A member pointing at the viewer collapses onto a point: its id still stands above
        // it instead of vanishing with the direction.
        let collapsed = Span {
            end: across.start,
            ..across
        };
        assert_eq!(collapsed.normal(), egui::vec2(0.0, -1.0));
        let tag = collapsed.tag_centre(size, 0.0, area);
        assert!(tag.y < collapsed.middle().y);
    }

    #[test]
    fn a_hovered_beam_shows_its_line_and_no_id() {
        let model = model_with_a_beam();
        let camera = OrbitCamera::default_pose();
        let look = look();
        let beam = model.beam(BeamId::new(1)).expect("the beam exists");

        let shapes =
            painted(|painter| draw_beam(painter, beam, Line::Hovered, &model, &camera, look));
        let segments = segments(&shapes);
        assert_eq!(segments.len(), 1);
        assert_eq!(segments[0].1.color, look.beams.hover_color());
        assert!(texts(&shapes).is_empty(), "a hover is not a selection");
    }

    #[test]
    fn a_preview_takes_the_hover_look_until_the_selection_is_validated() {
        let model = model_with_a_beam();
        let camera = OrbitCamera::default_pose();
        let look = look();
        let beam = model.beam(BeamId::new(1)).expect("the beam exists");
        let hovered =
            painted(|painter| draw_beam(painter, beam, Line::Hovered, &model, &camera, look));

        // The box previews what it would pick with the **hover** look: the same colour and the
        // same extra width as the object under the pointer, and no id.
        let preview =
            painted(|painter| draw_beam(painter, beam, Line::Preview, &model, &camera, look));
        let drawn = segments(&preview);
        assert_eq!(drawn.len(), 1);
        assert_eq!(drawn[0].1.color, look.beams.hover_color());
        assert_ne!(drawn[0].1.color, look.beams.selection_color());
        assert_eq!(drawn[0].1.width, segments(&hovered)[0].1.width);
        assert!(texts(&preview).is_empty(), "a preview is not a selection");

        // The selected look - colour, wider line, id - only comes with the validated selection.
        let selected =
            painted(|painter| draw_beam(painter, beam, Line::Selected, &model, &camera, look));
        let drawn = segments(&selected);
        assert_eq!(drawn[0].1.color, look.beams.selection_color());
        assert_eq!(texts(&selected).len(), 1, "a selected beam carries its id");

        // The same rule for a node's ring: the hover band in the hover colour, no id.
        let node = model.node(NodeId::new(1)).expect("the node exists");
        let preview = painted(|painter| draw(painter, node, Emphasis::Preview, &camera, look));
        let ring = preview.iter().find_map(|shape| match shape {
            egui::Shape::Circle(circle) if !circle.stroke.is_empty() => Some(circle.stroke.color),
            _ => None,
        });
        assert_eq!(ring, Some(look.nodes.hover_color()));
        assert!(texts(&preview).is_empty(), "a preview is not a selection");
    }

    #[test]
    fn the_x_axis_lies_on_the_member_it_describes() {
        // A perspective view turned away from the axes, with the member **off the focus**:
        // that is where a gizmo built by dotting the direction against the camera basis left
        // the member, because that dot is the perspective tangent at the screen centre only.
        let model = model_with_an_offset_beam();
        let camera = OrbitCamera::default_pose();
        let look = look();
        let beam = model.beam(BeamId::new(1)).expect("the beam exists");
        let gizmo = local_gizmo(beam, &model, &camera, look).expect("on screen");
        let span = span(beam, &model, &camera, look).expect("on screen");

        let member = span.end - span.start;
        let to_tip = gizmo.tips[0] - span.start;
        let cross = (member.x * to_tip.y - member.y * to_tip.x).abs();
        assert!(
            cross < 1e-2 * member.length() * to_tip.length(),
            "the x axis leaves the member: {cross}"
        );
        // ... and it runs from the start node towards the end node, not the other way.
        assert!(to_tip.dot(member) > 0.0, "x runs backwards: {to_tip:?}");
    }

    #[test]
    fn the_gizmo_size_is_the_screen_length_of_its_axes() {
        let model = model_with_a_vertical_beam();
        let camera = OrbitCamera::default_pose();
        let beam = model.beam(BeamId::new(1)).expect("the beam exists");

        // In the parallel view a world length projects at one scale everywhere, so doubling
        // `beams gizmo size` exactly doubles the length every axis is drawn with.
        let parallel = Look {
            mode: ViewProjection::Parallel,
            ..look()
        };
        let doubled = Look {
            beams: BeamDisplay {
                gizmo_size: 2.0 * parallel.beams.gizmo_size(),
                ..parallel.beams
            },
            ..parallel
        };
        let small = local_gizmo(beam, &model, &camera, parallel).expect("on screen");
        let large = local_gizmo(beam, &model, &camera, doubled).expect("on screen");
        for index in 0..3 {
            let one = (small.tips[index] - small.origin).length();
            let two = (large.tips[index] - large.origin).length();
            assert!(
                (two - 2.0 * one).abs() < 1e-2 * one,
                "axis {index}: {one} -> {two}"
            );
        }
    }

    #[test]
    fn the_local_gizmo_starts_on_the_start_node_with_x_along_the_member() {
        let model = model_with_a_vertical_beam();
        let camera = OrbitCamera::default_pose();
        let look = look();
        let beam = model.beam(BeamId::new(1)).expect("the beam exists");

        let gizmo = local_gizmo(beam, &model, &camera, look).expect("on screen");
        // The origin is the start node, drawn where the camera draws it.
        let start = camera
            .project(world(DVec3::ZERO), look.screen.size(), look.mode)
            .expect("in front of the camera");
        assert_eq!(gizmo.origin, look.screen.at(start.position));

        // `x` runs from the start towards the end - up the screen for a vertical member -
        // foreshortened by the view, so it is at most one whole axis long.
        let along = gizmo.tips[0] - gizmo.origin;
        assert!(along.y < 0.0, "x does not run towards the end: {along:?}");
        assert!(
            (1.0..=look.beams.gizmo_size() + 1e-3).contains(&along.length()),
            "{along:?}"
        );
        // Every axis of the gizmo is drawn, and `y` and `z` are not the same line.
        for tip in gizmo.tips {
            assert!((tip - gizmo.origin).length() > 1.0, "{tip:?}");
        }
        assert_ne!(gizmo.tips[1], gizmo.tips[2]);
    }

    #[test]
    fn a_selected_beam_carries_its_local_gizmo_in_the_axis_colours() {
        let model = model_with_a_vertical_beam();
        let camera = OrbitCamera::default_pose();
        let look = look();
        let beam = model.beam(BeamId::new(1)).expect("the beam exists");
        let gizmo = local_gizmo(beam, &model, &camera, look).expect("on screen");

        let shapes = painted(|painter| {
            draw_beam(painter, beam, Line::Selected, &model, &camera, look);
            draw_local_gizmo(painter, gizmo, look);
        });
        // The member first, then three arrows of a stroke and a two-stroke head each.
        let segments = segments(&shapes);
        assert_eq!(segments.len(), 1 + 3 * 3, "the member and its three axes");
        assert_eq!(segments[0].1.color, look.beams.selection_color());
        for (index, color) in [0_usize, 1, 2].map(frame_color).into_iter().enumerate() {
            let drawn = segments[1 + index * 3..4 + index * 3]
                .iter()
                .filter(|(_, stroke)| stroke.color == color)
                .count();
            assert_eq!(drawn, 3, "axis {index} is not drawn in its colour");
        }
        // A dot marks the origin, in the selection colour, and nothing is lettered there.
        let dots = shapes
            .iter()
            .filter(|shape| {
                matches!(shape, egui::Shape::Circle(circle)
                    if circle.fill == look.beams.selection_color())
            })
            .count();
        assert_eq!(dots, 1, "the origin dot");
        // ... the only text is the id of the member, at its middle.
        assert_eq!(texts(&shapes).len(), 1);
    }

    #[test]
    fn an_axis_pointing_at_the_viewer_paints_nothing() {
        let at = egui::pos2(100.0, 120.0);
        let tip = at + egui::vec2(look().beams.gizmo_size(), 0.0);
        let color = frame_color(0);

        // An axis that collapsed onto its origin is a dot, and a dot is not an arrow.
        let collapsed = painted(|painter| {
            paint_arrow(painter, at, at + egui::vec2(0.1, 0.0), color);
        });
        assert!(
            segments(&collapsed).is_empty(),
            "a collapsed axis was drawn"
        );

        // A whole axis is one stroke from the origin to the tip, and a head hanging off the
        // tip: two wings of `LOCAL_ARROW`, back along the shaft.
        let arrow = painted(|painter| paint_arrow(painter, at, tip, color));
        let drawn = segments(&arrow);
        assert_eq!(drawn.len(), 3, "an arrow is a shaft and two head strokes");
        assert!(drawn.iter().all(|(_, stroke)| stroke.color == color));
        assert_eq!(drawn[0].0, [at, tip]);
        for (points, _) in &drawn[1..] {
            assert_eq!(points[0], tip, "a head stroke does not start on the tip");
            let wing = points[1] - tip;
            assert!((wing.length() - LOCAL_ARROW).abs() < 1e-3, "{wing:?}");
            assert!(wing.x < 0.0, "a wing does not point back: {wing:?}");
        }
    }

    /// The area covered by `triangles` of `points`.
    fn triangle_area(points: &[egui::Pos2], triangles: &[[u32; 3]]) -> f32 {
        triangles
            .iter()
            .map(|[a, b, c]| {
                let (a, b, c) = (
                    points[*a as usize],
                    points[*b as usize],
                    points[*c as usize],
                );
                0.5 * ((b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x)).abs()
            })
            .sum()
    }

    #[test]
    fn the_lasso_is_triangulated_inside_its_outline() {
        let square = [
            egui::pos2(0.0, 0.0),
            egui::pos2(10.0, 0.0),
            egui::pos2(10.0, 10.0),
            egui::pos2(0.0, 10.0),
        ];
        let triangles = ear_clip(&square);
        assert_eq!(triangles.len(), 2);
        assert!((triangle_area(&square, &triangles) - 100.0).abs() < 1e-3);

        // An L-shape is concave: the fill must be exactly its own area, which a fan from the
        // first vertex would overshoot.
        let l_shape = [
            egui::pos2(0.0, 0.0),
            egui::pos2(10.0, 0.0),
            egui::pos2(10.0, 4.0),
            egui::pos2(4.0, 4.0),
            egui::pos2(4.0, 10.0),
            egui::pos2(0.0, 10.0),
        ];
        let triangles = ear_clip(&l_shape);
        assert_eq!(triangles.len(), 4);
        assert!((triangle_area(&l_shape, &triangles) - 64.0).abs() < 1e-3);

        // A point or a line encloses no surface.
        assert!(ear_clip(&square[..2]).is_empty());
    }
}
