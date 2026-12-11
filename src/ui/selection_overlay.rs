//! The selection overlay: what the pointer is on and what the user picked, drawn over the
//! 3D view.
//!
//! A ring and an id mark every selected **node**, a thicker line and an id mark every
//! selected **beam**, the beam being drawn is previewed as a line from the point the first
//! click landed on to the point the next one would use, and every selected beam carries its
//! **local frame** - three arrows from its start node: `x` along the member, `y` the
//! reference axis the orientation angle turns and `z` normal to both, standing up at zero.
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
use crate::app::settings::{BeamDisplay, BeamTool, FontSettings, NodeDisplay};
use crate::model::{Beam, BeamId, Model, Node, NodeId};
use crate::viewport::{OrbitCamera, Selection, ViewProjection, world, world_of};

/// Id of the egui layer the overlay paints in.
const LAYER_ID: &str = "rfea_selection_overlay";

/// Width of the ring of a hovered node, in points.
const HOVER_RING_WIDTH: f32 = 1.2;

/// Width of the ring of a selected node, in points.
const SELECTED_RING_WIDTH: f32 = 2.0;

/// Space between a ring and the id of a selected node above it, in points.
const TAG_GAP: f32 = 6.0;

/// Size of an id, relative to the menu font.
const TAG_SCALE: f32 = 0.85;

/// Radius a ring is drawn at for a marker too small to project, in points.
///
/// `nodes size 0` scales a marker to nothing; the ring then still marks the node instead
/// of collapsing onto it.
const MIN_MARKER_RADIUS: f32 = 2.0;

/// Smallest width the highlight line of a beam is drawn with, in points.
///
/// `beams size 0` hides the members; their highlight still has to be visible, or a hidden
/// beam could not be seen to be selected.
const MIN_BEAM_WIDTH: f32 = 1.0;

/// Width of the line previewing the beam being drawn, in points.
const PREVIEW_WIDTH: f32 = 1.6;

/// Length of one axis of a beam's local frame, in points.
///
/// A fixed screen length, so the frame reads the same at any zoom - the angle it shows is a
/// direction, not a measurement.
const LOCAL_AXIS: f32 = 34.0;

/// Stroke width of an axis of a local frame, in points.
const LOCAL_AXIS_WIDTH: f32 = 1.6;

/// Length of the arrowhead of an axis, in points.
const LOCAL_ARROW: f32 = 7.0;

/// Half-angle of an arrowhead, in radians.
const LOCAL_ARROW_ANGLE: f32 = 0.45;

/// Radius of the dot on the origin of a local frame, in points.
const LOCAL_ORIGIN_DOT: f32 = 2.0;

/// Shortest axis that is still drawn, in points.
///
/// An axis pointing at the viewer projects onto its origin; there is nothing to draw then,
/// and a stroke shorter than this would only smear the dot.
const MIN_AXIS_LENGTH: f32 = 0.5;

/// How a node's ring marks it.
///
/// The two states read their extra diameter and their colour from the display settings
/// (`nodes hover|selection diameter|color`), so the user decides how the two circles look.
/// The stroke width is what tells them apart at a glance when both use one colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Emphasis {
    /// The pointer is on the node.
    Hovered,
    /// The user selected the node.
    Selected,
}

impl Emphasis {
    /// Extra diameter of the circle this state is drawn with, in points.
    fn diameter(self, display: NodeDisplay) -> f32 {
        match self {
            Self::Hovered => display.hover_diameter(),
            Self::Selected => display.selection_diameter(),
        }
    }

    /// Colour of the circle - and, for a selected node, of its id.
    fn color(self, display: NodeDisplay) -> egui::Color32 {
        match self {
            Self::Hovered => display.hover_color(),
            Self::Selected => display.selection_color(),
        }
    }

    /// Width of the ring's stroke, in points.
    fn width(self) -> f32 {
        match self {
            Self::Hovered => HOVER_RING_WIDTH,
            Self::Selected => SELECTED_RING_WIDTH,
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
}

impl Line {
    /// Extra width added to the beam's own on-screen width, in points.
    fn extra_width(self, display: BeamDisplay) -> f32 {
        match self {
            Self::Hovered => display.hover_width(),
            Self::Selected => display.selection_width(),
        }
    }

    /// Colour of the line - and, for a selected beam, of its id.
    fn color(self, display: BeamDisplay) -> egui::Color32 {
        match self {
            Self::Hovered => display.hover_color(),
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
    /// Radius the ring is drawn at, in points.
    ///
    /// The extra diameter of the state is added to the marker's own, so the circle is a
    /// constant amount larger than the node at any zoom instead of drifting off it.
    fn ring_radius(self, display: NodeDisplay) -> f32 {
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
    /// Where the id of the beam is centred: halfway along it.
    fn middle(self) -> egui::Pos2 {
        self.start + (self.end - self.start) * 0.5
    }
}

/// The local frame of one selected beam, as the overlay draws it.
///
/// `x` runs from the start node towards the end node, `y` is the reference axis the
/// orientation angle turns and `z = x × y` closes the frame - see [`Beam::local_axes`].
#[derive(Debug, Clone, Copy, PartialEq)]
struct LocalFrame {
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
    cameras: Query<&OrbitCamera>,
) {
    let drawing = tool.pending.is_some() && tool.cursor.is_some();
    if selection.is_empty()
        && selection.hovered_node().is_none()
        && selection.hovered_beam().is_none()
        && !drawing
        && tool.snap.is_none()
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
    // ring, line or id can ever be painted over the console, the tool bar or a table.
    let window = ctx.viewport_rect();
    let area = bands.view_area(window, *fonts);
    let look = Look {
        screen: Screen { window, area },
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

    // The beams first: a node's ring and id stay on top of a line they share an end with.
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

    // The local frame of every selected beam, drawn after the rings so a selected start node
    // never covers the axes: `x` along the member, `y` the reference axis the orientation
    // angle turns and `z` normal to both, so `z` stands up at zero orientation.
    for id in selection.iter_beams() {
        if let Some(beam) = model.beam(id)
            && let Some(frame) = local_frame(beam, &model, camera, look)
        {
            draw_local_frame(&painter, frame, look);
        }
    }

    // The beam being drawn: from the point the first click landed on to the point the next
    // click would use - which is what the tool is about to turn into a member.
    if let (Some(from), Some(to)) = (tool.pending, tool.cursor) {
        draw_preview(&painter, from, to, camera, look);
    }
    // The node the beam tool is snapped to: the same ring a hover paints, so the user sees
    // which node the member is about to end on.
    if let Some(point) = tool.snap {
        draw_snap(&painter, point, camera, look);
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
        paint_tag(
            painter,
            span.middle(),
            span.id.to_string(),
            line.color(look.beams),
            look,
        );
    }
}

/// The local frame of `beam`, or `None` when its start node is behind the camera or its
/// origin is outside the band the 3D view keeps.
///
/// The frame is `x` along the member, `y` the reference axis the orientation angle turns and
/// `z = x × y`, all projected on the camera basis at a fixed screen length - so an axis
/// pointing at the viewer collapses onto the origin instead of lying about the depth.
fn local_frame(beam: &Beam, model: &Model, camera: &OrbitCamera, look: Look) -> Option<LocalFrame> {
    let (from, to) = model.beam_ends(beam)?;
    let axis = Beam::axis(from, to)?;
    let origin = camera.project(world(from), look.screen.size(), look.mode)?;
    let origin = look.screen.at(origin.position);
    if !look.screen.area.contains(origin) {
        return None;
    }
    let (y, z) = beam.local_axes(axis);
    let tips = [axis, y, z].map(|direction| origin + axis_offset(camera, direction, LOCAL_AXIS));
    Some(LocalFrame { origin, tips })
}

/// Offset of the tip of a world direction from the origin, in points.
///
/// The direction is dotted against the camera's right and up vectors - the corner gizmo's
/// projection - so the frame is foreshortened by the view and never scaled by the member's
/// distance or its length.
fn axis_offset(camera: &OrbitCamera, direction: DVec3, length: f32) -> egui::Vec2 {
    let (right, up, _) = camera.basis();
    let direction = world(direction);
    // Clip space has `+Y` up, a screen has it down.
    egui::vec2(direction.dot(right), -direction.dot(up)) * length
}

/// Draws `frame`: a dot on its origin and one arrow per axis, in the fixed axis palette.
fn draw_local_frame(painter: &egui::Painter, frame: LocalFrame, look: Look) {
    painter.circle_filled(frame.origin, LOCAL_ORIGIN_DOT, look.beams.selection_color());
    for (index, tip) in frame.tips.into_iter().enumerate() {
        paint_arrow(painter, frame.origin, tip, frame_color(index));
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

/// Draws the hover ring around the node the beam tool is snapped to, at `point`.
///
/// It is the ring a hover paints - same colour, same extra diameter - because it means the same
/// thing: this is the node the next click will use.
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
    let radius = radius.max(MIN_MARKER_RADIUS) + 0.5 * emphasis.diameter(look.nodes);
    paint_ring(painter, centre, radius, emphasis, look);
}

/// The line previewing the beam between `from` and `to`, in the beam colour.
fn draw_preview(
    painter: &egui::Painter,
    from: bevy::math::DVec3,
    to: bevy::math::DVec3,
    camera: &OrbitCamera,
    look: Look,
) {
    let (Some(start), Some(end)) = (
        camera.project(world(from), look.screen.size(), look.mode),
        camera.project(world(to), look.screen.size(), look.mode),
    ) else {
        return;
    };
    painter.line_segment(
        [look.screen.at(start.position), look.screen.at(end.position)],
        egui::Stroke::new(PREVIEW_WIDTH, look.beams.hover_color()),
    );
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
        radius: radius.max(MIN_MARKER_RADIUS),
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
    let above = glyph.center.y - glyph.ring_radius(look.nodes) - TAG_GAP - size.y * 0.5;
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
        glyph.ring_radius(look.nodes),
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

/// Draws one circle of `radius` around `centre`, in the colour and width of `emphasis`.
fn paint_ring(
    painter: &egui::Painter,
    centre: egui::Pos2,
    radius: f32,
    emphasis: Emphasis,
    look: Look,
) {
    painter.circle_stroke(
        centre,
        radius,
        egui::Stroke::new(emphasis.width(), emphasis.color(look.nodes)),
    );
}

/// Draws the id of a selected beam at `at`, kept inside the band.
fn paint_tag(
    painter: &egui::Painter,
    at: egui::Pos2,
    text: String,
    color: egui::Color32,
    look: Look,
) {
    let font = egui::FontId::proportional(look.font_size * TAG_SCALE);
    let galley = painter.layout_no_wrap(text, font, color);
    let centre = clamp_to_band(at, galley.size(), look.screen.area);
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

    #[test]
    fn a_ring_sits_on_the_marker_it_marks() {
        let camera = OrbitCamera::default_pose();
        let look = look();
        let glyph = glyph(&focused(), &camera, look, Emphasis::Selected).expect("on screen");

        assert!((glyph.center - egui::pos2(400.0, 300.0)).length() < 1e-3);
        assert!(glyph.radius > 0.0);
        // The circle is drawn outside the marker it belongs to, by half the extra diameter
        // the settings hold.
        let expected = glyph.radius + 0.5 * look.nodes.selection_diameter();
        assert!((glyph.ring_radius(look.nodes) - expected).abs() < 1e-6);
        assert_eq!(Emphasis::Selected.width(), SELECTED_RING_WIDTH);
        assert!(Emphasis::Hovered.width() < Emphasis::Selected.width());
    }

    #[test]
    fn both_circles_take_their_diameter_and_colour_from_the_settings() {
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

        // A larger extra diameter is a larger circle around the same marker ...
        assert!((hovered.ring_radius(nodes) - hovered.radius - 6.0).abs() < 1e-6);
        assert!((selected.ring_radius(nodes) - selected.radius - 12.0).abs() < 1e-6);
        // ... and each state paints with the colour of its own row.
        assert_eq!(Emphasis::Hovered.color(nodes), nodes.hover_color());
        assert_eq!(Emphasis::Selected.color(nodes), nodes.selection_color());
        // The marker colour is a setting of its own and never leaks into the circles.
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
    fn the_node_the_beam_tool_snapped_to_is_ringed_like_a_hover() {
        let camera = OrbitCamera::default_pose();
        let look = look();
        let point = DVec3::new(0.0, 0.0, 0.9);

        let shapes = painted(|painter| draw_snap(painter, point, &camera, look));
        let ringed = rings(&shapes);
        assert_eq!(ringed.len(), 1, "the snapped node was not ringed");
        // The ring is the one a hover paints - same centre, same radius, same colour - because
        // it means the same thing: this is the node the next click will use.
        let hovered = glyph(&focused(), &camera, look, Emphasis::Hovered).expect("on screen");
        assert!((ringed[0].center - hovered.center).length() < 1e-3);
        assert!((ringed[0].radius - hovered.ring_radius(look.nodes)).abs() < 1e-3);
        assert_eq!(ringed[0].stroke.color, Emphasis::Hovered.color(look.nodes));
        // ... and no id: the ring marks where the member ends, not what is selected.
        assert!(texts(&shapes).is_empty());

        // A point behind the camera has no marker to ring.
        let behind =
            painted(|painter| draw_snap(painter, DVec3::new(0.0, 0.0, -10.0), &camera, look));
        assert!(rings(&behind).is_empty());
    }

    #[test]
    fn a_selected_node_paints_its_ring_and_its_id_with_no_plate() {
        let camera = OrbitCamera::default_pose();
        let look = look();
        let glyph = glyph(&focused(), &camera, look, Emphasis::Selected).expect("on screen");
        let shapes = painted(|painter| paint(painter, glyph, look));

        // One ring, in the colour and at the radius the settings ask for.
        let rings = rings(&shapes);
        assert_eq!(rings.len(), 1, "one ring and no filled disc");
        assert_eq!(rings[0].stroke.color, look.nodes.selection_color());
        assert_eq!(rings[0].stroke.width, SELECTED_RING_WIDTH);
        assert!((rings[0].radius - glyph.ring_radius(look.nodes)).abs() < 1e-3);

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
    fn a_hovered_node_shows_its_circle_and_no_id() {
        let camera = OrbitCamera::default_pose();
        let look = look();
        let glyph = glyph(&focused(), &camera, look, Emphasis::Hovered).expect("on screen");
        let shapes = painted(|painter| paint(painter, glyph, look));

        let rings = rings(&shapes);
        assert_eq!(rings.len(), 1);
        assert_eq!(rings[0].stroke.color, look.nodes.hover_color());
        assert_eq!(rings[0].stroke.width, HOVER_RING_WIDTH);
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
        // One line - the member itself. Its local frame is a pass of its own, drawn after the
        // node rings so a selected start node never covers it.
        let segments = segments(&shapes);
        assert_eq!(segments.len(), 1, "the member line");
        for (points, stroke) in &segments {
            assert_eq!(points.len(), 2);
            // ... in the selection colour, at least as wide as the setting asks ...
            assert_eq!(stroke.color, look.beams.selection_color());
            assert!(stroke.width >= look.beams.selection_width());
        }
        // ... and the id of the beam, at its middle, in the same colour.
        assert_eq!(
            texts(&shapes),
            [("1".to_owned(), look.beams.selection_color())]
        );
        let middle = line.start + (line.end - line.start) * 0.5;
        assert!((line.middle() - middle).length() < 1e-6);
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
    fn a_world_direction_is_projected_on_the_camera_basis() {
        let camera = OrbitCamera::default_pose();
        let (right, up, forward) = camera.basis();
        let offset = |direction: Vec3| axis_offset(&camera, direction.as_dvec3(), LOCAL_AXIS);

        // Along the camera's own right vector the tip is a full axis to the right ...
        let along_right = offset(right);
        assert!((along_right.x - LOCAL_AXIS).abs() < 1e-3, "{along_right:?}");
        assert!(along_right.y.abs() < 1e-3, "{along_right:?}");
        // ... along its up vector it goes up the screen, whose `y` grows downwards ...
        let along_up = offset(up);
        assert!(along_up.x.abs() < 1e-3, "{along_up:?}");
        assert!((along_up.y + LOCAL_AXIS).abs() < 1e-3, "{along_up:?}");
        // ... and straight at the viewer it collapses onto the origin.
        assert!(offset(forward).length() < 1e-3);
    }

    #[test]
    fn the_local_frame_starts_on_the_start_node_with_x_along_the_member() {
        let model = model_with_a_vertical_beam();
        let camera = OrbitCamera::default_pose();
        let look = look();
        let beam = model.beam(BeamId::new(1)).expect("the beam exists");

        let frame = local_frame(beam, &model, &camera, look).expect("on screen");
        // The origin is the start node, drawn where the camera draws it.
        let start = camera
            .project(world(DVec3::ZERO), look.screen.size(), look.mode)
            .expect("in front of the camera");
        assert_eq!(frame.origin, look.screen.at(start.position));

        // `x` runs from the start towards the end - up the screen for a vertical member -
        // foreshortened by the view, so it is at most one whole axis long.
        let along = frame.tips[0] - frame.origin;
        assert!(along.y < 0.0, "x does not run towards the end: {along:?}");
        assert!(
            (1.0..=LOCAL_AXIS + 1e-3).contains(&along.length()),
            "{along:?}"
        );
        // Every axis of the frame is drawn, and `y` and `z` are not the same line.
        for tip in frame.tips {
            assert!((tip - frame.origin).length() > 1.0, "{tip:?}");
        }
        assert_ne!(frame.tips[1], frame.tips[2]);
    }

    #[test]
    fn a_selected_beam_carries_its_local_frame_in_the_axis_colours() {
        let model = model_with_a_vertical_beam();
        let camera = OrbitCamera::default_pose();
        let look = look();
        let beam = model.beam(BeamId::new(1)).expect("the beam exists");
        let frame = local_frame(beam, &model, &camera, look).expect("on screen");

        let shapes = painted(|painter| {
            draw_beam(painter, beam, Line::Selected, &model, &camera, look);
            draw_local_frame(painter, frame, look);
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
        let tip = at + egui::vec2(LOCAL_AXIS, 0.0);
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
}
