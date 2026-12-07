//! Orientation gizmo: Blender's six-axis ball, drawn in a corner of the 3D view.
//!
//! Each axis shows two balls: a labelled, coloured one on the positive side -
//! joined to the centre by a coloured spoke - and a hollow one on the negative
//! side. Hovering a ball lights it up (the negative side reveals its `-X` label),
//! hovering the disc shows the grey circle, dragging orbits the camera and
//! clicking a ball glides the camera onto that axis.
//!
//! The gizmo is an egui overlay rather than 3D geometry: it needs no camera of its
//! own, no extra render pass and no picking, and its hover and click handling use
//! the same input path as the rest of the interface. It is drawn from
//! [`OrbitCamera::basis`], the same basis `Transform::look_at` derives, so it can
//! never disagree with what is rendered.

use bevy::prelude::*;
use bevy::window::RequestRedraw;
use bevy_egui::{EguiContexts, egui};

use crate::app::input::UiPointerCapture;
use crate::app::settings::{ConsoleLayout, DockSide, FontSettings, GizmoCorner, GizmoSettings};
use crate::command::CommandRequest;
use crate::viewport::{OrbitCamera, ViewAxis, ViewTransition};

use super::app_bar::bar_height;
use super::console::ConsolePanel;

/// Id of the egui area the gizmo is drawn in.
const GIZMO_ID: &str = "rfea_orientation_gizmo";

/// Gap between the gizmo and the edge of the 3D view, in egui points.
const MARGIN: f32 = 12.0;

/// Smallest gizmo the overlay still draws; below this it would be a smudge.
const MIN_DRAW_SIZE: f32 = 32.0;

/// Ball centre distance from the gizmo centre, as a fraction of the disc radius.
const BALL_DISTANCE: f32 = 0.64;

/// Radius of one ball, as a fraction of the disc radius.
const BALL_RADIUS: f32 = 0.20;

/// How much bigger a hovered ball gets.
const HOVER_GROWTH: f32 = 1.12;

/// Hit-test radius, as a multiple of [`BALL_RADIUS`]: no dead zones between balls.
const HIT_RADIUS: f32 = 1.25;

/// Letter height, as a fraction of the disc radius.
const LETTER_SIZE: f32 = 0.30;

/// Where a coloured spoke starts, as a fraction of the disc radius.
///
/// A little away from the centre, so the three spokes do not melt together at the
/// hub.
const SPOKE_INNER: f32 = 0.08;

/// Width of a spoke, as a fraction of the disc radius.
const SPOKE_WIDTH: f32 = 0.030;

/// Width of a spoke whose ball is hovered, as a fraction of the disc radius.
const SPOKE_HOVER_WIDTH: f32 = 0.042;

/// Minimum stroke width of anything in the gizmo, in egui points.
const MIN_STROKE: f32 = 1.2;

/// Extra width of the dark underlay that keeps a spoke readable on any background.
const UNDERLAY: f32 = 1.2;

/// Alpha of the grey disc shown while the pointer is on the gizmo.
const DISC_ALPHA: u8 = 70;

/// Alpha of a negative ball at rest.
const NEGATIVE_ALPHA: u8 = 45;

/// Alpha of a negative ball whose `-X` label is showing.
const NEGATIVE_HOVERED_ALPHA: u8 = 140;

/// Colour of the letter on a labelled ball at rest.
const LETTER_REST: egui::Color32 = egui::Color32::from_rgb(20, 20, 20);

/// Colour of the positive ball and spoke of `axis`.
///
/// The three axes keep their Blender colours, so the letters are recognisable at a
/// glance on any background.
fn axis_color(axis: ViewAxis) -> egui::Color32 {
    match axis {
        ViewAxis::PosX | ViewAxis::NegX => egui::Color32::from_rgb(226, 64, 84),
        ViewAxis::PosY | ViewAxis::NegY => egui::Color32::from_rgb(120, 200, 80),
        ViewAxis::PosZ | ViewAxis::NegZ => egui::Color32::from_rgb(58, 132, 220),
    }
}

/// Transient gizmo state: which ball the pointer sits on.
///
/// Widget-owned, like the console's prompt buffer: it is not a setting and is
/// never persisted.
#[derive(Resource, Debug, Default)]
pub(crate) struct ViewportGizmo {
    /// Ball currently under the pointer.
    hovered: Option<ViewAxis>,
}

impl ViewportGizmo {
    /// Records the hovered ball, reporting whether that changed.
    ///
    /// The caller only asks for a redraw when this returns `true`, so moving the
    /// pointer elsewhere does not repaint the view.
    pub(crate) fn set_hovered(&mut self, hovered: Option<ViewAxis>) -> bool {
        if self.hovered == hovered {
            false
        } else {
            self.hovered = hovered;
            true
        }
    }
}

/// One drawn element of the gizmo.
///
/// Everything is collected first and sorted by [`Glyph::depth`], so elements
/// further from the viewer are painted first and the near ones cover them.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Glyph {
    /// Coloured line from the hub to a positive ball.
    Spoke {
        /// Axis the spoke belongs to; always a positive one.
        axis: ViewAxis,
        /// Depth of the positive direction along the view axis.
        depth: f32,
    },
    /// One of the six end circles.
    Ball {
        /// Axis and side this ball stands for.
        axis: ViewAxis,
        /// Depth of the ball's direction along the view axis.
        depth: f32,
    },
}

impl Glyph {
    /// Depth along the view direction: larger is closer to the viewer.
    fn depth(self) -> f32 {
        match self {
            Self::Spoke { depth, .. } | Self::Ball { depth, .. } => depth,
        }
    }

    /// Axis this element belongs to.
    fn axis(self) -> ViewAxis {
        match self {
            Self::Spoke { axis, .. } | Self::Ball { axis, .. } => axis,
        }
    }
}

/// Screen offset of an axis end from the gizmo centre, in points, with its depth.
///
/// The offset is the world direction projected on the camera basis, so a ball
/// pointing straight at the viewer collapses onto the centre and one lying in the
/// screen plane sits furthest out. The depth is measured towards the viewer, so it
/// can be sorted: larger is nearer and is painted last.
fn project(camera: &OrbitCamera, axis: ViewAxis, radius: f32) -> (egui::Vec2, f32) {
    let (right, up, forward) = camera.basis();
    let direction = axis.direction();
    let offset = egui::vec2(direction.dot(right), -direction.dot(up)) * (BALL_DISTANCE * radius);
    (offset, -direction.dot(forward))
}

/// The nine elements of the gizmo: six balls and the three positive spokes.
fn glyphs(camera: &OrbitCamera) -> [Glyph; 9] {
    let (_, _, forward) = camera.basis();
    let mut list = [Glyph::Ball {
        axis: ViewAxis::PosX,
        depth: 0.0,
    }; 9];

    for (index, axis) in ViewAxis::ALL.into_iter().enumerate() {
        let depth = -axis.direction().dot(forward);
        list[index] = Glyph::Ball { axis, depth };
        // The positive axes of `ALL` are at 0, 2 and 4, i.e. index / 2.
        if axis.is_positive() {
            list[6 + index / 2] = Glyph::Spoke { axis, depth };
        }
    }
    list
}

/// The ball under `pointer`, if any.
///
/// The closest ball wins, except where two overlap - looking down an axis puts its
/// two balls on top of each other - in which case the one nearer the viewer does.
fn hit_test(
    center: egui::Pos2,
    radius: f32,
    camera: &OrbitCamera,
    pointer: egui::Pos2,
) -> Option<ViewAxis> {
    let reach = BALL_RADIUS * HIT_RADIUS * radius;
    let mut best: Option<(f32, f32, ViewAxis)> = None;

    for axis in ViewAxis::ALL {
        let (offset, depth) = project(camera, axis, radius);
        let distance = (center + offset - pointer).length();
        if distance > reach {
            continue;
        }
        let better = match best {
            None => true,
            Some((best_depth, best_distance, _)) => {
                depth > best_depth + 1e-4
                    || ((depth - best_depth).abs() <= 1e-4 && distance < best_distance)
            }
        };
        if better {
            best = Some((depth, distance, axis));
        }
    }

    best.map(|(_, _, axis)| axis)
}

/// The command line that snaps the camera to `axis`.
///
/// One constant per axis, so clicking a ball never allocates; a unit test checks
/// each one parses back to the axis it came from.
fn axis_command(axis: ViewAxis) -> &'static str {
    match axis {
        ViewAxis::PosX => "view axis x",
        ViewAxis::NegX => "view axis -x",
        ViewAxis::PosY => "view axis y",
        ViewAxis::NegY => "view axis -y",
        ViewAxis::PosZ => "view axis z",
        ViewAxis::NegZ => "view axis -z",
    }
}

/// Top-left corner of the gizmo square, inside `area`.
fn corner_anchor(area: egui::Rect, corner: GizmoCorner, size: f32) -> egui::Pos2 {
    // A window too small for the full margin keeps the gizmo on screen.
    let margin = MARGIN.min(area.width() * 0.25).min(area.height() * 0.25);
    let x = if corner.is_left() {
        area.min.x + margin
    } else {
        area.max.x - margin - size
    };
    let y = if corner.is_top() {
        area.min.y + margin
    } else {
        area.max.y - margin - size
    };
    egui::pos2(x, y)
}

/// The part of the window the 3D view really shows.
///
/// The gizmo anchors inside it, so a docked console or the menu bar never ends up
/// underneath: it starts below the bar and stops at the console's edge.
fn view_area(
    viewport: egui::Rect,
    fonts: FontSettings,
    layout: ConsoleLayout,
    console: Option<egui::Rect>,
) -> egui::Rect {
    let mut area = egui::Rect::from_min_max(
        egui::pos2(viewport.min.x, viewport.min.y + bar_height(fonts)),
        viewport.max,
    );
    let Some(console) = console.filter(|_| layout.visible) else {
        return area;
    };

    match layout.dock {
        DockSide::Top => area.min.y = area.min.y.max(console.max.y),
        DockSide::Bottom => area.max.y = area.max.y.min(console.min.y),
        DockSide::Left => area.min.x = area.min.x.max(console.max.x),
        DockSide::Right => area.max.x = area.max.x.min(console.min.x),
    }
    area
}

/// `color` mixed 35 % towards white, for a hovered ball and its spoke.
fn brighten(color: egui::Color32) -> egui::Color32 {
    let mix = |channel: u8| {
        let channel = u16::from(channel);
        (channel + (255 - channel) * 35 / 100) as u8
    };
    egui::Color32::from_rgb(mix(color.r()), mix(color.g()), mix(color.b()))
}

/// Paints the disc, the six balls and the three spokes into `rect`.
fn paint(
    ui: &egui::Ui,
    rect: egui::Rect,
    camera: &OrbitCamera,
    hovered: Option<ViewAxis>,
    disc: bool,
) {
    let painter = ui.painter();
    let center = rect.center();
    let radius = rect.width().min(rect.height()) * 0.5;

    if disc {
        // The grey circle Blender shows while the pointer is on the gizmo: it says
        // "this area orbits the view".
        painter.circle_filled(
            center,
            radius,
            egui::Color32::from_rgba_unmultiplied(150, 150, 150, DISC_ALPHA),
        );
        painter.circle_stroke(
            center,
            radius,
            egui::Stroke::new(
                MIN_STROKE * 0.8,
                egui::Color32::from_rgba_unmultiplied(210, 210, 210, 130),
            ),
        );
    }

    // Farthest first, so the near elements cover the far ones.
    let mut list = glyphs(camera);
    list.sort_by(|a, b| a.depth().total_cmp(&b.depth()));

    for glyph in list {
        let axis = glyph.axis();
        match glyph {
            Glyph::Spoke { .. } => paint_spoke(painter, center, radius, camera, axis, hovered),
            Glyph::Ball { .. } => paint_ball(painter, center, radius, camera, axis, hovered),
        }
    }
}

/// Paints the coloured line that ties a positive ball to the hub.
fn paint_spoke(
    painter: &egui::Painter,
    center: egui::Pos2,
    radius: f32,
    camera: &OrbitCamera,
    axis: ViewAxis,
    hovered: Option<ViewAxis>,
) {
    let (offset, _) = project(camera, axis, radius);
    // `offset` already reaches the ball; the spoke starts a little away from the
    // hub and ends under the ball.
    let start = center + offset * (SPOKE_INNER / BALL_DISTANCE);
    let end = center + offset;

    let active = hovered == Some(axis);
    let width = if active {
        SPOKE_HOVER_WIDTH
    } else {
        SPOKE_WIDTH
    } * radius;
    let width = width.max(MIN_STROKE);
    let color = axis_color(axis);
    let color = if active { brighten(color) } else { color };

    // A dark underlay keeps the spoke readable on a light background too.
    painter.line_segment(
        [start, end],
        egui::Stroke::new(width + UNDERLAY, egui::Color32::from_black_alpha(120)),
    );
    painter.line_segment([start, end], egui::Stroke::new(width, color));
}

/// Paints one end ball: labelled and filled on the positive side, hollow on the
/// far side, where the letter only appears while hovered.
fn paint_ball(
    painter: &egui::Painter,
    center: egui::Pos2,
    radius: f32,
    camera: &OrbitCamera,
    axis: ViewAxis,
    hovered: Option<ViewAxis>,
) {
    let (offset, _) = project(camera, axis, radius);
    let position = center + offset;
    let active = hovered == Some(axis);
    let ball_radius = BALL_RADIUS * radius * if active { HOVER_GROWTH } else { 1.0 };
    let color = axis_color(axis);
    let letter = egui::FontId::proportional(LETTER_SIZE * radius);

    if axis.is_positive() {
        let fill = if active { brighten(color) } else { color };
        painter.circle_filled(position, ball_radius, fill);
        painter.circle_stroke(
            position,
            ball_radius,
            egui::Stroke::new(MIN_STROKE * 0.8, egui::Color32::from_black_alpha(110)),
        );
        // The letter is dark at rest and turns white when the ball lights up.
        let text = if active {
            egui::Color32::WHITE
        } else {
            LETTER_REST
        };
        painter.text(
            position,
            egui::Align2::CENTER_CENTER,
            axis.label(),
            letter,
            text,
        );
    } else {
        let alpha = if active {
            NEGATIVE_HOVERED_ALPHA
        } else {
            NEGATIVE_ALPHA
        };
        painter.circle_filled(
            position,
            ball_radius,
            egui::Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), alpha),
        );
        painter.circle_stroke(position, ball_radius, egui::Stroke::new(MIN_STROKE, color));
        if active {
            painter.text(
                position,
                egui::Align2::CENTER_CENTER,
                axis.label(),
                letter,
                egui::Color32::WHITE,
            );
        }
    }
}

/// Draws the orientation gizmo and routes its pointer to the camera.
///
/// This is the one place a view click becomes an orbit drag without a command, in
/// the same spirit as the console's resize handle: dragging is a continuous
/// gesture and one command per frame would flood the log. Everything a single
/// action can do - snapping the view onto an axis - is still queued as the command
/// the user could have typed.
#[allow(clippy::too_many_arguments)]
pub(crate) fn orientation_gizmo(
    mut contexts: EguiContexts,
    settings: Res<GizmoSettings>,
    fonts: Res<FontSettings>,
    layout: Res<ConsoleLayout>,
    panel: Res<ConsolePanel>,
    mut gizmo: ResMut<ViewportGizmo>,
    mut transition: ResMut<ViewTransition>,
    mut cameras: Query<&mut OrbitCamera>,
    mut capture: ResMut<UiPointerCapture>,
    mut requests: MessageWriter<CommandRequest>,
    mut redraw: MessageWriter<RequestRedraw>,
) {
    let Ok(ctx) = contexts.ctx_mut() else {
        return;
    };

    // The gizmo lives in the free part of the 3D view, and never grows past it.
    let area = view_area(ctx.viewport_rect(), *fonts, *layout, panel.rect());
    let size = settings.size().min(area.width()).min(area.height());
    if size < MIN_DRAW_SIZE {
        return;
    }
    let Some(mut orbit) = cameras.iter_mut().next() else {
        return;
    };
    // The pose is copied out: the disc is drawn from it and the same camera is
    // turned when the pointer drags.
    let camera = *orbit;

    let top_left = corner_anchor(area, settings.corner, size);
    // A modal owns the pointer while it is open, exactly like the console prompt:
    // the gizmo keeps drawing, but it neither lights up nor takes a drag.
    let modal_open = ctx.memory(|memory| memory.top_modal_layer().is_some());
    let pointer = if modal_open {
        None
    } else {
        ctx.input(|input| input.pointer.hover_pos())
    };

    let mut hovered: Option<ViewAxis> = None;
    let response = egui::Area::new(GIZMO_ID.into())
        // The same layer as the console panel, so a modal always covers the gizmo.
        .order(egui::Order::Background)
        .fixed_pos(top_left)
        .show(ctx, |ui| {
            let (rect, response) =
                ui.allocate_exact_size(egui::Vec2::splat(size), egui::Sense::click_and_drag());
            let center = rect.center();
            let radius = rect.width().min(rect.height()) * 0.5;

            hovered = pointer
                .filter(|position| rect.contains(*position))
                .and_then(|position| hit_test(center, radius, &camera, position));
            paint(
                ui,
                rect,
                &camera,
                hovered,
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

    if gizmo.set_hovered(hovered) {
        redraw.write(RequestRedraw);
    }

    if response.dragged_by(egui::PointerButton::Primary) {
        // Dragging anywhere on the gizmo orbits the view, like the viewport itself.
        let delta = response.drag_delta();
        if delta != egui::Vec2::ZERO {
            orbit.orbit_by(Vec2::new(delta.x, delta.y));
            // The user took over: a running `view axis` flight must not fight them.
            transition.cancel();
            redraw.write(RequestRedraw);
        }
    } else if response.clicked_by(egui::PointerButton::Primary) {
        // A click (no drag) snaps the view; the widget only queues the command.
        if let Some(axis) = hovered {
            requests.write(CommandRequest::new(axis_command(axis)));
        }
    }

    // The viewport camera must not also act on a pointer that sits on the gizmo.
    capture.capture(response.hovered() || response.dragged());
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The pose a fresh viewport uses.
    fn camera() -> OrbitCamera {
        OrbitCamera::default_pose()
    }

    #[test]
    fn only_the_positive_axes_have_a_spoke() {
        let list = glyphs(&camera());
        let spokes: Vec<ViewAxis> = list
            .iter()
            .filter_map(|glyph| match glyph {
                Glyph::Spoke { axis, .. } => Some(*axis),
                Glyph::Ball { .. } => None,
            })
            .collect();

        assert_eq!(spokes.len(), 3, "one spoke per positive axis");
        assert!(spokes.iter().all(|axis| axis.is_positive()));
        assert_eq!(
            list.iter()
                .filter(|glyph| matches!(glyph, Glyph::Ball { .. }))
                .count(),
            6,
            "six end balls, labelled and hollow"
        );
        // Every glyph names a distinct element.
        assert_eq!(spokes, [ViewAxis::PosX, ViewAxis::PosY, ViewAxis::PosZ]);
    }

    #[test]
    fn glyphs_are_painted_far_to_near() {
        // Looking straight down, `-Z` sits behind the `+Z` ball.
        let top = OrbitCamera::default_pose().with_view_axis(ViewAxis::PosZ);
        let mut list = glyphs(&top);
        list.sort_by(|a, b| a.depth().total_cmp(&b.depth()));

        let position = |axis: ViewAxis| {
            list.iter()
                .position(|glyph| glyph.axis() == axis && matches!(glyph, Glyph::Ball { .. }))
                .expect("every axis has a ball")
        };
        assert!(
            position(ViewAxis::NegZ) < position(ViewAxis::PosZ),
            "the far ball must be painted first"
        );
    }

    #[test]
    fn the_axes_project_where_the_camera_says_they_are() {
        // Front view (camera on -Y): `+X` right, `+Z` up, `+Y` towards the viewer.
        let front = OrbitCamera::default_pose().with_view_axis(ViewAxis::NegY);
        let (x, x_depth) = project(&front, ViewAxis::PosX, 100.0);
        assert!(x.x > 0.0, "+X should be right of the hub: {x:?}");
        assert!(x_depth.abs() < 1e-4, "+X lies in the screen plane");
        let (z, _) = project(&front, ViewAxis::PosZ, 100.0);
        assert!(z.y < 0.0, "+Z should be above the hub: {z:?}");
        let (_, y_depth) = project(&front, ViewAxis::PosY, 100.0);
        assert!(
            y_depth < 0.0,
            "+Y points away from the viewer in a front view"
        );

        // The two ends of an axis are opposite on screen.
        let (neg, neg_depth) = project(&front, ViewAxis::NegX, 100.0);
        assert!((x + neg).length() < 1e-4);
        assert!(neg_depth.abs() < 1e-4);

        // A top view lays the ground plane flat on the screen.
        let top = OrbitCamera::default_pose().with_view_axis(ViewAxis::PosZ);
        let (y, _) = project(&top, ViewAxis::PosY, 100.0);
        assert!(
            (y.y + BALL_DISTANCE * 100.0).abs() < 1e-3,
            "+Y is up in a top view: {y:?}"
        );

        // The spawn pose looks from between `+X` and `+Y`, so `+X` is on the left.
        let spawn = OrbitCamera::default_pose();
        let (x, _) = project(&spawn, ViewAxis::PosX, 100.0);
        assert!(x.x < 0.0, "+X is left of the hub in the spawn view: {x:?}");
    }

    #[test]
    fn the_hit_test_finds_the_ball_under_the_pointer() {
        let orbit = camera();
        let center = egui::pos2(200.0, 200.0);
        let radius = 48.0;

        for axis in ViewAxis::ALL {
            let (offset, _) = project(&orbit, axis, radius);
            // The default pose separates all six balls, so each is reachable.
            assert_eq!(
                hit_test(center, radius, &orbit, center + offset),
                Some(axis),
                "{axis:?}"
            );
        }

        // Far outside the gizmo nothing is hit.
        assert_eq!(hit_test(center, radius, &orbit, egui::pos2(0.0, 0.0)), None);
    }

    #[test]
    fn the_nearer_of_two_overlapping_balls_wins() {
        // A top view stacks `+Z` and `-Z` on the hub; the viewer sees `+Z`.
        let top = OrbitCamera::default_pose().with_view_axis(ViewAxis::PosZ);
        let center = egui::pos2(100.0, 100.0);
        assert_eq!(hit_test(center, 60.0, &top, center), Some(ViewAxis::PosZ));

        // The bottom view sees the other one.
        let bottom = OrbitCamera::default_pose().with_view_axis(ViewAxis::NegZ);
        assert_eq!(
            hit_test(center, 60.0, &bottom, center),
            Some(ViewAxis::NegZ)
        );
    }

    #[test]
    fn every_axis_command_matches_the_documented_form() {
        for axis in ViewAxis::ALL {
            assert_eq!(axis_command(axis), format!("view axis {}", axis.name()));
        }
        // The far side is spelled with a minus, like the ball's label.
        assert_eq!(axis_command(ViewAxis::NegZ), "view axis -z");
    }

    #[test]
    fn the_hover_state_reports_changes_only_once() {
        let mut gizmo = ViewportGizmo::default();
        assert_eq!(gizmo.hovered, None);

        assert!(gizmo.set_hovered(Some(ViewAxis::PosX)));
        assert_eq!(gizmo.hovered, Some(ViewAxis::PosX));
        // Staying on the same ball must not repaint the view.
        assert!(!gizmo.set_hovered(Some(ViewAxis::PosX)));
        assert!(gizmo.set_hovered(Some(ViewAxis::NegX)));
        assert!(gizmo.set_hovered(None));
        assert_eq!(gizmo.hovered, None);
    }

    #[test]
    fn a_hovered_colour_is_lighter_than_the_resting_one() {
        for axis in ViewAxis::ALL {
            let color = axis_color(axis);
            let light = brighten(color);
            assert!(light.r() >= color.r() && light.g() >= color.g() && light.b() >= color.b());
            assert_ne!(light, color, "{axis:?}");
        }
        // The three axes keep three distinct colours.
        assert_ne!(axis_color(ViewAxis::PosX), axis_color(ViewAxis::PosY));
        assert_ne!(axis_color(ViewAxis::PosY), axis_color(ViewAxis::PosZ));
    }

    #[test]
    fn the_corner_anchor_keeps_the_gizmo_inside_the_view() {
        let area = egui::Rect::from_min_max(egui::pos2(0.0, 24.0), egui::pos2(800.0, 600.0));
        for corner in GizmoCorner::ALL {
            let position = corner_anchor(area, corner, 96.0);
            let rect = egui::Rect::from_min_size(position, egui::Vec2::splat(96.0));
            assert!(area.contains_rect(rect), "{corner:?} left the view");
        }

        let top_right = corner_anchor(area, GizmoCorner::TopRight, 96.0);
        assert!(top_right.x > 400.0 && top_right.y < 300.0);
        let bottom_left = corner_anchor(area, GizmoCorner::BottomLeft, 96.0);
        assert!(bottom_left.x < 400.0 && bottom_left.y > 300.0);
    }

    #[test]
    fn the_view_area_leaves_room_for_the_bar_and_the_console() {
        let viewport = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(800.0, 600.0));
        let fonts = FontSettings::default();
        let console = egui::Rect::from_min_max(egui::pos2(0.0, 480.0), egui::pos2(800.0, 600.0));
        let layout = ConsoleLayout {
            visible: true,
            dock: DockSide::Bottom,
            size: 120.0,
        };

        let area = view_area(viewport, fonts, layout, Some(console));
        assert!((area.min.y - bar_height(fonts)).abs() < f32::EPSILON);
        assert!((area.max.y - 480.0).abs() < f32::EPSILON);

        // A hidden console gives the strip back to the view.
        let hidden = view_area(
            viewport,
            fonts,
            ConsoleLayout {
                visible: false,
                ..layout
            },
            Some(console),
        );
        assert!((hidden.max.y - 600.0).abs() < f32::EPSILON);

        // A left dock shrinks the area horizontally instead.
        let left = view_area(
            viewport,
            fonts,
            ConsoleLayout {
                dock: DockSide::Left,
                ..layout
            },
            Some(egui::Rect::from_min_max(
                egui::pos2(0.0, 24.0),
                egui::pos2(200.0, 600.0),
            )),
        );
        assert!((left.min.x - 200.0).abs() < f32::EPSILON);
        assert!((left.max.y - 600.0).abs() < f32::EPSILON);
    }
}
