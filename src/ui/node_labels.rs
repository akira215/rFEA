//! The node overlay: a ring around the node under the pointer and around every selected
//! node, plus the id tag of each selected node.
//!
//! It is an egui overlay on the background layer, like the orientation gizmo, and for the
//! same reasons: the text is crisp at any DPI without loading a font asset, nothing has to
//! be added to the scene, a ring cannot z-fight with the marker it surrounds, and the
//! whole thing follows the pointer without a picking pass. The projection comes from
//! [`OrbitCamera::project`], the very pose the frame is rendered with, so a ring sits on
//! its marker instead of trailing it.
//!
//! The overlay never interacts: it publishes no response, queues no command and asks for
//! no redraw. It only draws what the selection and the hover already say.

use bevy::prelude::*;
use bevy_egui::{EguiContexts, egui};

use super::gizmo::PanelBands;
use crate::app::settings::{FontSettings, NodeDisplay};
use crate::model::{Model, Node, NodeId};
use crate::viewport::{NodeSelection, OrbitCamera, ViewProjection, world_of};

/// Id of the egui layer the overlay paints in.
const LAYER_ID: &str = "rfea_node_labels";

/// Width of the ring of a hovered node, in points.
const HOVER_RING_WIDTH: f32 = 1.2;

/// Width of the ring of a selected node, in points.
const SELECTED_RING_WIDTH: f32 = 2.0;

/// Space between a ring and the id of a selected node above it, in points.
const TAG_GAP: f32 = 6.0;

/// Size of the id, relative to the menu font.
const TAG_SCALE: f32 = 0.85;

/// Radius a ring is drawn at for a marker too small to project, in points.
///
/// `nodes size 0` scales a marker to nothing; the ring then still marks the node instead
/// of collapsing onto it.
const MIN_MARKER_RADIUS: f32 = 2.0;

/// How a ring marks its node.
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

/// One node as the overlay draws it.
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
    /// How large the markers are drawn, and in which colour.
    display: NodeDisplay,
    /// The menu font size, which the id tags scale with.
    font_size: f32,
}

/// Draws the rings and the id tags of the hovered and the selected nodes.
#[allow(clippy::too_many_arguments)]
pub(crate) fn node_labels(
    mut contexts: EguiContexts,
    fonts: Res<FontSettings>,
    display: Res<NodeDisplay>,
    model: Res<Model>,
    selection: Res<NodeSelection>,
    projection: Res<ViewProjection>,
    bands: PanelBands,
    cameras: Query<&OrbitCamera>,
) {
    if selection.is_empty() && selection.hovered().is_none() {
        return;
    }
    let Ok(ctx) = contexts.ctx_mut() else {
        return;
    };
    let Ok(camera) = cameras.single() else {
        return;
    };

    // The overlay stays inside the part of the window the 3D view really shows, so no
    // ring and no id can ever be painted over the console, the tool bar or the table.
    let window = ctx.viewport_rect();
    let area = bands.view_area(window, *fonts);
    let look = Look {
        screen: Screen { window, area },
        mode: *projection,
        display: *display,
        font_size: fonts.menu(),
    };

    let painter = ctx
        .layer_painter(egui::LayerId::new(
            egui::Order::Background,
            egui::Id::new(LAYER_ID),
        ))
        .with_clip_rect(area);

    for id in selection.iter() {
        if let Some(node) = model.node(id) {
            draw(&painter, node, Emphasis::Selected, camera, look);
        }
    }
    // A hovered node that is also selected keeps its selected look: the stronger state
    // wins, so the ring does not change as the pointer leaves.
    let hovered = selection
        .hovered()
        .filter(|id| !selection.contains(*id))
        .and_then(|id| model.node(id));
    if let Some(node) = hovered {
        draw(&painter, node, Emphasis::Hovered, camera, look);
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

/// `node` as the overlay draws it, or `None` when it has no screen position or its marker
/// is outside the band the 3D view keeps.
fn glyph(node: &Node, camera: &OrbitCamera, look: Look, emphasis: Emphasis) -> Option<Glyph> {
    let world = world_of(node);
    let centre = camera.project(world, look.screen.size(), look.mode)?;
    let radius =
        camera.project_radius(world, look.display.radius(), look.screen.size(), look.mode)?;
    let glyph = Glyph {
        id: node.id,
        center: look.screen.at(centre.position),
        radius: radius.max(MIN_MARKER_RADIUS),
        emphasis,
    };
    look.screen.area.contains(glyph.center).then_some(glyph)
}

/// Where the id of `glyph` is centred: above its ring, kept inside the band.
fn tag_position(glyph: Glyph, look: Look, size: egui::Vec2) -> egui::Pos2 {
    let above = glyph.center.y - glyph.ring_radius(look.display) - TAG_GAP - size.y * 0.5;
    let half = size * 0.5;
    let area = look.screen.area;
    egui::pos2(
        glyph
            .center
            .x
            .clamp(area.min.x + half.x, area.max.x - half.x),
        above.clamp(area.min.y + half.y, area.max.y - half.y),
    )
}

/// Draws one ring, and the id of a selected node.
fn paint(painter: &egui::Painter, glyph: Glyph, look: Look) {
    let color = glyph.emphasis.color(look.display);
    painter.circle_stroke(
        glyph.center,
        glyph.ring_radius(look.display),
        egui::Stroke::new(glyph.emphasis.width(), color),
    );

    if glyph.emphasis != Emphasis::Selected {
        return;
    }
    // The id is a bare number with **no plate behind it**, so the viewport shows through:
    // it is lettered in the selection colour, which is what the user picks to read on
    // their own background.
    let font = egui::FontId::proportional(look.font_size * TAG_SCALE);
    let galley = painter.layout_no_wrap(glyph.id.to_string(), font, color);
    let centre = tag_position(glyph, look, galley.size());
    painter.galley(centre - galley.size() * 0.5, galley, color);
}

#[cfg(test)]
mod tests {
    use bevy::math::DVec3;

    use super::*;

    /// A look over an 800x600 window whose whole area is free for the 3D view.
    fn look() -> Look {
        let whole = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 600.0));
        Look {
            screen: Screen {
                window: whole,
                area: whole,
            },
            mode: ViewProjection::Perspective,
            display: NodeDisplay::default(),
            font_size: 13.0,
        }
    }

    /// A node at the camera's focus, which projects to the middle of the view.
    fn focused() -> Node {
        Node::at(NodeId::new(3), DVec3::new(0.0, 0.0, 0.9))
    }

    /// The shapes a paint pass produced, without the texture uploads.
    fn painted(glyph: Glyph, look: Look) -> Vec<egui::Shape> {
        let ctx = egui::Context::default();
        let mut output = ctx.run_ui(Default::default(), |ui| paint(ui.painter(), glyph, look));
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

    #[test]
    fn a_ring_sits_on_the_marker_it_marks() {
        let camera = OrbitCamera::default_pose();
        let look = look();
        let glyph = glyph(&focused(), &camera, look, Emphasis::Selected).expect("on screen");

        assert!((glyph.center - egui::pos2(400.0, 300.0)).length() < 1e-3);
        assert!(glyph.radius > 0.0);
        // The circle is drawn outside the marker it belongs to, by half the extra diameter
        // the settings hold.
        assert!(glyph.ring_radius(look.display) > glyph.radius);
        let expected = glyph.radius + 0.5 * look.display.selection_diameter();
        assert!((glyph.ring_radius(look.display) - expected).abs() < 1e-6);
        assert_eq!(Emphasis::Selected.width(), SELECTED_RING_WIDTH);
        assert!(Emphasis::Hovered.width() < Emphasis::Selected.width());
    }

    #[test]
    fn both_circles_take_their_diameter_and_colour_from_the_settings() {
        let camera = OrbitCamera::default_pose();
        let display = NodeDisplay {
            hover_diameter: 12.0,
            hover_color: egui::Color32::from_rgb(0x00, 0x80, 0xFF),
            selection_diameter: 24.0,
            selection_color: egui::Color32::from_rgb(0xFF, 0x40, 0x00),
            ..NodeDisplay::default()
        };
        let look = Look { display, ..look() };
        let hovered = glyph(&focused(), &camera, look, Emphasis::Hovered).expect("on screen");
        let selected = glyph(&focused(), &camera, look, Emphasis::Selected).expect("on screen");

        // A larger extra diameter is a larger circle around the same marker ...
        assert!((hovered.ring_radius(display) - hovered.radius - 6.0).abs() < 1e-6);
        assert!((selected.ring_radius(display) - selected.radius - 12.0).abs() < 1e-6);
        // ... and each state paints with the colour of its own row.
        assert_eq!(Emphasis::Hovered.color(display), display.hover_color());
        assert_eq!(Emphasis::Selected.color(display), display.selection_color());
        // The marker colour is a setting of its own and never leaks into the circles.
        assert_ne!(display.hover_color(), display.color());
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
    fn a_selected_node_paints_its_ring_and_its_id_with_no_plate() {
        let camera = OrbitCamera::default_pose();
        let look = look();
        let node = focused();
        let glyph = glyph(&node, &camera, look, Emphasis::Selected).expect("on screen");
        let shapes = painted(glyph, look);

        // One ring, in the colour and at the radius the settings ask for.
        let rings = rings(&shapes);
        assert_eq!(rings.len(), 1, "one ring and no filled disc");
        assert_eq!(rings[0].stroke.color, look.display.selection_color());
        assert_eq!(rings[0].stroke.width, SELECTED_RING_WIDTH);
        assert!((rings[0].radius - glyph.ring_radius(look.display)).abs() < 1e-3);

        // The id has no background: no plate is painted behind it, and it is lettered in
        // the selection colour so the viewport shows through.
        assert!(
            !shapes
                .iter()
                .any(|shape| matches!(shape, egui::Shape::Rect(_))),
            "the id must not be given a background"
        );
        let texts: Vec<(String, egui::Color32)> = shapes
            .iter()
            .filter_map(|shape| match shape {
                egui::Shape::Text(text) => {
                    Some((text.galley.text().to_owned(), text.fallback_color))
                }
                _ => None,
            })
            .collect();
        assert_eq!(
            texts,
            [("3".to_owned(), look.display.selection_color())],
            "the bare id, in the selection colour"
        );
    }

    #[test]
    fn a_hovered_node_shows_its_circle_and_no_id() {
        let camera = OrbitCamera::default_pose();
        let look = look();
        let glyph = glyph(&focused(), &camera, look, Emphasis::Hovered).expect("on screen");
        let shapes = painted(glyph, look);

        let rings = rings(&shapes);
        assert_eq!(rings.len(), 1);
        assert_eq!(rings[0].stroke.color, look.display.hover_color());
        assert_eq!(rings[0].stroke.width, HOVER_RING_WIDTH);
        // A hover is not a selection: no id is painted for it.
        assert!(
            !shapes
                .iter()
                .any(|shape| matches!(shape, egui::Shape::Text(_)))
        );
    }
}
