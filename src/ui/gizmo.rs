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

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use bevy::window::RequestRedraw;
use bevy_egui::{EguiContexts, egui};

use crate::app::input::UiPointerCapture;
use crate::app::settings::{
    ConsoleLayout, DockSide, FontSettings, GizmoCorner, GizmoSettings, MenuSettings,
    PropertiesLayout, SidebarLayout, SidebarSide,
};
use crate::command::{CommandRequest, projection_command};
use crate::i18n::Language;
use crate::viewport::{OrbitCamera, ViewAxis, ViewProjection, ViewTransition};

use super::app_bar::bar_height;
use super::console::ConsolePanel;
use super::properties::PropertiesPanel;
use super::sidebar::SidebarPanel;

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

/// Width of a spoke, as a fraction of the disc radius.
///
/// The three spokes start exactly at the hub - the way Blender's do - and run to
/// the near edge of their ball.
const SPOKE_WIDTH: f32 = 0.030;

/// Width of a spoke whose ball is hovered, as a fraction of the disc radius.
const SPOKE_HOVER_WIDTH: f32 = 0.042;

/// Minimum stroke width of anything in the gizmo, in egui points.
const MIN_STROKE: f32 = 1.2;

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
    let index = match axis {
        ViewAxis::PosX | ViewAxis::NegX => 0,
        ViewAxis::PosY | ViewAxis::NegY => 1,
        ViewAxis::PosZ | ViewAxis::NegZ => 2,
    };
    frame_color(index)
}

/// Colour of one axis of a **local** frame, `0` = x, `1` = y, `2` = z.
///
/// The same fixed palette the corner gizmo paints the world axes with, so a member's local
/// frame and the orientation gizmo can never disagree about what red, green and blue mean.
/// Anything outside `0 … 2` falls back to the first colour, which keeps the painter total.
pub(crate) const fn frame_color(index: usize) -> egui::Color32 {
    match index {
        1 => egui::Color32::from_rgb(120, 200, 80),
        2 => egui::Color32::from_rgb(58, 132, 220),
        _ => egui::Color32::from_rgb(226, 64, 84),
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

/// One axis a gizmo draws: the [`ViewAxis`] it stands for, the screen offset of its **positive**
/// end from the hub in points, and the depth used to paint the far elements first.
///
/// The 3D orientation gizmo draws the three world axes `OrbitCamera::basis` projects; the section
/// editor's canvas draws the two axes of its Y–Z plane turned by its roll ([`Self::on_plane`]).
/// Both hand the same list to [`paint_gizmo`], so the two gizmos can never look different.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct DrawnAxis {
    /// The axis, for its colour, its letter and the click that snaps the view to it.
    pub(crate) axis: ViewAxis,
    /// Offset of the **positive** ball from the hub, in points; the negative ball is its
    /// opposite.
    pub(crate) offset: egui::Vec2,
    /// Depth towards the viewer: larger is nearer and is painted last.
    pub(crate) depth: f32,
}

impl DrawnAxis {
    /// An axis of a **planar** gizmo - the section editor's Y–Z canvas - whose plane is turned
    /// by `roll` radians, `+Y` to the right and `+Z` up at `roll = 0`.
    ///
    /// The ball distance is the one the 3D gizmo uses, so both gizmos are the same size for the
    /// same `GizmoSettings::size`. Both axes lie in the plane, so neither is nearer.
    pub(crate) fn on_plane(axis: ViewAxis, roll: f32, radius: f32) -> Self {
        let (sin, cos) = roll.sin_cos();
        let direction = match axis {
            ViewAxis::PosY => egui::vec2(cos, -sin),
            ViewAxis::NegY => egui::vec2(-cos, sin),
            ViewAxis::PosZ => egui::vec2(-sin, -cos),
            ViewAxis::NegZ => egui::vec2(sin, cos),
            _ => egui::Vec2::ZERO,
        };
        Self {
            axis,
            offset: direction * (BALL_DISTANCE * radius),
            depth: 0.0,
        }
    }
}

/// One drawn element of the gizmo.
///
/// Everything is collected first and sorted with [`paint_order`], so elements
/// further from the viewer are painted first and the near ones cover them.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Glyph {
    /// Coloured line from the hub to a positive ball.
    Spoke {
        /// Axis the spoke belongs to; always a positive one.
        axis: ViewAxis,
        /// Offset of the positive ball from the hub, in points.
        offset: egui::Vec2,
        /// Depth of the positive direction along the view axis.
        depth: f32,
    },
    /// One of the end circles.
    Ball {
        /// Axis and side this ball stands for.
        axis: ViewAxis,
        /// Offset of this ball from the hub, in points.
        offset: egui::Vec2,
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
    #[cfg(test)]
    fn axis(self) -> ViewAxis {
        match self {
            Self::Spoke { axis, .. } | Self::Ball { axis, .. } => axis,
        }
    }

    /// Which of two elements at the same depth is painted first.
    ///
    /// A spoke always gives way to its own ball, so the line can never show inside
    /// the circle.
    fn layer(self) -> u8 {
        match self {
            Self::Spoke { .. } => 0,
            Self::Ball { .. } => 1,
        }
    }
}

/// Painter's order: farthest first, and a spoke under the ball it points at.
fn paint_order(a: &Glyph, b: &Glyph) -> core::cmp::Ordering {
    a.depth()
        .total_cmp(&b.depth())
        .then_with(|| a.layer().cmp(&b.layer()))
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

/// The three positive world axes, as the 3D gizmo draws them for a gizmo of `radius` points.
fn camera_axes(camera: &OrbitCamera, radius: f32) -> [DrawnAxis; 3] {
    let mut axes = [DrawnAxis {
        axis: ViewAxis::PosX,
        offset: egui::Vec2::ZERO,
        depth: 0.0,
    }; 3];
    let mut count = 0;
    for axis in ViewAxis::ALL {
        if !axis.is_positive() {
            continue;
        }
        let (offset, depth) = project(camera, axis, radius);
        axes[count] = DrawnAxis {
            axis,
            offset,
            depth,
        };
        count += 1;
    }
    axes
}

/// Screen offset from the hub where the spoke of the positive ball at `offset` stops.
///
/// It ends exactly on the near edge of the ball - one ball radius short of the
/// ball centre, measured along the axis - so the coloured line never reaches inside
/// the circle. The spoke itself always starts at the hub. An axis pointing straight
/// at the viewer collapses onto the hub, so its spoke disappears with it.
fn spoke_end(offset: egui::Vec2, radius: f32) -> egui::Vec2 {
    let length = offset.length();
    if length <= f32::EPSILON {
        return egui::Vec2::ZERO;
    }
    let end = (length - BALL_RADIUS * radius).max(0.0);
    offset * (end / length)
}

/// The elements of a gizmo: both end balls of every axis, and the spoke of each positive one.
///
/// The list is always nine long; `axes.len() * 3` of it is filled.
fn glyphs(axes: &[DrawnAxis]) -> ([Glyph; 9], usize) {
    let mut list = [Glyph::Ball {
        axis: ViewAxis::PosX,
        offset: egui::Vec2::ZERO,
        depth: 0.0,
    }; 9];
    let mut count = 0;
    for drawn in axes {
        if drawn.axis.is_positive() {
            list[count] = Glyph::Spoke {
                axis: drawn.axis,
                offset: drawn.offset,
                depth: drawn.depth,
            };
            count += 1;
        }
        list[count] = Glyph::Ball {
            axis: drawn.axis,
            offset: drawn.offset,
            depth: drawn.depth,
        };
        count += 1;
        list[count] = Glyph::Ball {
            axis: drawn.axis.opposite(),
            offset: -drawn.offset,
            depth: -drawn.depth,
        };
        count += 1;
    }
    (list, count)
}

/// The ball under `pointer`, if any.
///
/// The closest ball wins, except where two overlap - looking down an axis puts its
/// two balls on top of each other - in which case the one nearer the viewer does.
fn hit_test(
    center: egui::Pos2,
    radius: f32,
    axes: &[DrawnAxis],
    pointer: egui::Pos2,
) -> Option<ViewAxis> {
    let reach = BALL_RADIUS * HIT_RADIUS * radius;
    let mut best: Option<(f32, f32, ViewAxis)> = None;

    let (list, count) = glyphs(axes);
    for glyph in &list[..count] {
        let Glyph::Ball {
            axis,
            offset,
            depth,
        } = *glyph
        else {
            continue;
        };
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
/// The gizmo anchors inside it, so a docked console, the docked tool bar or the
/// menu bar never ends up underneath: it starts below the bar and stops at the
/// edge of whichever panel is closest. `sidebar` is the tool bar's dock side
/// together with the rectangle it reported this pass, or `None` while it is
/// hidden.
fn view_area(
    viewport: egui::Rect,
    fonts: FontSettings,
    layout: ConsoleLayout,
    console: Option<egui::Rect>,
    sidebar: Option<(SidebarSide, egui::Rect)>,
) -> egui::Rect {
    let area = egui::Rect::from_min_max(
        egui::pos2(viewport.min.x, viewport.min.y + bar_height(fonts)),
        viewport.max,
    );
    // The tool bar is the outermost panel - it is the column of tabs - so it is
    // cleared first and the console only ever takes the room that is left.
    let mut area = match sidebar {
        Some((side, band)) => super::sidebar::clear_of(side, true, Some(band), area),
        None => area,
    };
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

/// `color` mixed 35 % towards white, for a hovered thing - a gizmo ball and its spoke, or
/// the ring of the node under the pointer.
pub(crate) fn brighten(color: egui::Color32) -> egui::Color32 {
    let mix = |channel: u8| {
        let channel = u16::from(channel);
        (channel + (255 - channel) * 35 / 100) as u8
    };
    egui::Color32::from_rgb(mix(color.r()), mix(color.g()), mix(color.b()))
}

/// Paints the disc, the balls and the spokes of `axes` into `rect`.
///
/// This is the one painter of every orientation gizmo: the 3D overlay hands it the world axes
/// `camera_axes` projects, the section editor the two axes of its plane; the look - the Blender
/// balls, the plain coloured spokes and the grey disc while the pointer is on the gizmo - is
/// therefore the same in both views.
pub(crate) fn paint_gizmo(
    ui: &egui::Ui,
    rect: egui::Rect,
    axes: &[DrawnAxis],
    hovered: Option<ViewAxis>,
    disc: bool,
) {
    let painter = ui.painter();
    let center = rect.center();
    let radius = rect.width().min(rect.height()) * 0.5;

    if disc {
        // The grey circle Blender shows while the pointer is on the gizmo: it says
        // "this area turns the view".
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
    let (mut list, count) = glyphs(axes);
    list[..count].sort_by(paint_order);

    for glyph in &list[..count] {
        match *glyph {
            Glyph::Spoke { axis, offset, .. } => {
                paint_spoke(painter, center, radius, offset, axis, hovered)
            }
            Glyph::Ball { axis, offset, .. } => {
                paint_ball(painter, center, radius, offset, axis, hovered)
            }
        }
    }
}

/// The rectangle a gizmo of `size` points takes inside `area`, in `corner`.
///
/// One placement rule for the 3D overlay and the section editor's canvas, so `gizmo corner` and
/// `gizmo size` mean the same thing in both views.
pub(crate) fn gizmo_rect(area: egui::Rect, corner: GizmoCorner, size: f32) -> egui::Rect {
    egui::Rect::from_min_size(corner_anchor(area, corner, size), egui::Vec2::splat(size))
}

/// The ball under `pointer`, for a gizmo of `radius` points drawn from `axes`.
pub(crate) fn gizmo_hit(
    center: egui::Pos2,
    radius: f32,
    axes: &[DrawnAxis],
    pointer: egui::Pos2,
) -> Option<ViewAxis> {
    hit_test(center, radius, axes, pointer)
}

/// Paints the coloured line that ties a positive ball to the hub.
///
/// One plain stroke, starting at the hub and stopping on the near edge of the
/// ball, with no dark underlay: the Blender look.
fn paint_spoke(
    painter: &egui::Painter,
    center: egui::Pos2,
    radius: f32,
    offset: egui::Vec2,
    axis: ViewAxis,
    hovered: Option<ViewAxis>,
) {
    let end = center + spoke_end(offset, radius);
    let active = hovered == Some(axis);
    let width = if active {
        SPOKE_HOVER_WIDTH
    } else {
        SPOKE_WIDTH
    } * radius;
    let width = width.max(MIN_STROKE);
    let color = axis_color(axis);
    let color = if active { brighten(color) } else { color };

    painter.line_segment([center, end], egui::Stroke::new(width, color));
}

/// Paints one end ball: labelled and filled on the positive side, hollow on the
/// far side, where the letter only appears while hovered.
fn paint_ball(
    painter: &egui::Painter,
    center: egui::Pos2,
    radius: f32,
    offset: egui::Vec2,
    axis: ViewAxis,
    hovered: Option<ViewAxis>,
) {
    let position = center + offset;
    let active = hovered == Some(axis);
    let ball_radius = BALL_RADIUS * radius * if active { HOVER_GROWTH } else { 1.0 };
    let color = axis_color(axis);
    let letter = egui::FontId::proportional(LETTER_SIZE * radius);

    if axis.is_positive() {
        let fill = if active { brighten(color) } else { color };
        // A plain filled circle, no rim: Blender's balls have no outline.
        painter.circle_filled(position, ball_radius, fill);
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

/// The docked panels the gizmo has to stay clear of, as they were laid out this pass.
///
/// Bundled into one [`SystemParam`] because the overlay already takes more parameters
/// than a plain function system allows - and because it names what the gizmo keeps out
/// of: the console, the tool bar and the node table.
#[derive(SystemParam)]
pub(crate) struct PanelBands<'w> {
    /// The rectangle the tile workspace gave the 3D view this frame.
    view: Res<'w, crate::app::input::TilesView>,
    /// Where the console sits and how thick it is.
    console_layout: Res<'w, ConsoleLayout>,
    /// The rectangle the console reported, `None` while it is hidden.
    console: Res<'w, ConsolePanel>,
    /// Where the tool bar is docked and whether it is shown.
    sidebar_layout: Res<'w, SidebarLayout>,
    /// The rectangle the tool bar reported.
    sidebar: Res<'w, SidebarPanel>,
    /// Whether the properties panel is shown.
    properties_layout: Res<'w, PropertiesLayout>,
    /// The rectangle the properties panel reported.
    properties: Res<'w, PropertiesPanel>,
}

impl PanelBands<'_> {
    /// The part of the window the 3D view really shows, as the panels were laid out
    /// in this pass.
    ///
    /// One implementation for every overlay that has to stay clear of the chrome - the
    /// orientation gizmo and the node rings - so a new overlay cannot drift from the
    /// band the others use.
    pub(crate) fn view_area(&self, viewport: egui::Rect, fonts: FontSettings) -> egui::Rect {
        // The tile workspace is the truth while it runs: the 3D pane is whatever
        // rectangle the tree gave it - and nothing at all when it is on an inactive
        // tab, so no overlay draws over another pane. The band arithmetic below is
        // the fallback for a panel drawn without a tree (the headless overlay tests).
        if self.view.is_managed() {
            return self.view.viewport().unwrap_or(egui::Rect::NOTHING);
        }
        let band = self
            .sidebar
            .rect()
            .filter(|_| self.sidebar_layout.visible)
            .map(|rect| (self.sidebar_layout.side, rect));
        let area = view_area(
            viewport,
            fonts,
            *self.console_layout,
            self.console.rect(),
            band,
        );
        // The properties panel is another left band, drawn after the bar.
        let table = self
            .properties
            .rect()
            .filter(|_| self.properties_layout.visible);
        super::sidebar::clear_of(SidebarSide::Left, table.is_some(), table, area)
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
    menu: Res<MenuSettings>,
    bands: PanelBands,
    language: Res<Language>,
    projection: Res<ViewProjection>,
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
    let t = language.translations();

    // The gizmo lives in the free part of the 3D view, and never grows past it: the
    // docked panels - the tool bar's column, the console and the node table - are
    // excluded.
    let area = bands.view_area(ctx.viewport_rect(), *fonts);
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
    // Filled by the contextual menu; sent once the egui pass is over.
    let mut menu_command: Option<String> = None;
    // Whether the menu was already open when this frame started, so a click that
    // only dismisses it does not also snap the view.
    let mut menu_was_open = false;
    let response = egui::Area::new(GIZMO_ID.into())
        // The same layer as the console panel, so a modal always covers the gizmo.
        .order(egui::Order::Background)
        .fixed_pos(top_left)
        .show(ctx, |ui| {
            let (rect, response) =
                ui.allocate_exact_size(egui::Vec2::splat(size), egui::Sense::click_and_drag());
            let center = rect.center();
            let radius = rect.width().min(rect.height()) * 0.5;
            let axes = camera_axes(&camera, radius);

            hovered = pointer
                .filter(|position| rect.contains(*position))
                .and_then(|position| hit_test(center, radius, &axes, position));
            paint_gizmo(
                ui,
                rect,
                &axes,
                hovered,
                response.hovered() || response.dragged(),
            );

            menu_was_open = response.context_menu_opened();
            // Only touch the popup when it is (or should be) open: a popup left on the
            // ui makes egui ask for repaints, which would stop the app from sleeping
            // while nothing happens.
            if menu_was_open || response.secondary_clicked() {
                // egui draws a popup from the *global* style, so the appearance is
                // swapped in for the duration of the popup and restored right after:
                // the menu gets the user's colour, transparency and font size, and no
                // other egui surface ever sees them.
                let ctx = ui.ctx();
                let previous = ctx.global_style();
                let theme = ctx.theme();
                let styled = context_menu_style(&previous, *menu);
                ctx.set_style_of(theme, styled);

                // The first item is the projection toggle; its label names the mode
                // the click would switch to, and the line it sends is the command the
                // user could have typed.
                let (next, label) = match *projection {
                    ViewProjection::Perspective => {
                        (ViewProjection::Parallel, t.projection_parallel)
                    }
                    ViewProjection::Parallel => {
                        (ViewProjection::Perspective, t.projection_perspective)
                    }
                };
                let _ = response.context_menu(|ui| {
                    if ui.button(label).clicked() {
                        menu_command = Some(projection_command(next));
                        ui.close();
                    }
                });

                ctx.set_style_of(theme, previous);
            }

            let cursor = if response.dragged() {
                egui::CursorIcon::Grabbing
            } else {
                egui::CursorIcon::Grab
            };
            response.on_hover_cursor(cursor)
        })
        .inner;

    if let Some(command) = menu_command {
        requests.write(CommandRequest::new(command));
    }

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
    } else if !menu_was_open && response.clicked_by(egui::PointerButton::Primary) {
        // A click (no drag) snaps the view; the widget only queues the command. A
        // click that only dismisses the menu must not also snap the view.
        if let Some(axis) = hovered {
            requests.write(CommandRequest::new(axis_command(axis)));
        }
    }

    // The viewport camera must not also act on a pointer that sits on the gizmo,
    // nor on one that is using the menu the gizmo opened.
    let menu_open = response.context_menu_opened();
    capture.capture(menu_open || response.hovered() || response.dragged());
}

/// The style a contextual menu is drawn with, derived from `base`.
///
/// egui builds a popup's frame and its widgets from the **global** style, which a
/// widget's own style cannot reach, so the caller swaps this in for the duration
/// of the popup instead of styling the area that owns the response. The gizmo's menu
/// and the node menu share it.
pub(crate) fn context_menu_style(base: &egui::Style, menu: MenuSettings) -> egui::Style {
    let mut style = base.clone();
    let background = menu.background;

    // The frame: the user's colour, its own alpha factor included, without a rim.
    style.visuals.window_fill = background;
    style.visuals.window_stroke = egui::Stroke::NONE;

    // Flat items - the frame is the menu, not the buttons - with a faint hover
    // overlay that reads on any background colour.
    style.visuals.widgets.inactive.weak_bg_fill = egui::Color32::TRANSPARENT;
    style.visuals.widgets.inactive.bg_stroke = egui::Stroke::NONE;
    style.visuals.widgets.open.bg_stroke = egui::Stroke::NONE;
    style.visuals.widgets.active.bg_stroke = egui::Stroke::NONE;
    style.visuals.widgets.hovered.bg_stroke = egui::Stroke::NONE;
    style.visuals.widgets.hovered.weak_bg_fill = hover_overlay(background);

    // The text: the menu's own colour and size.
    style.override_font_id = Some(egui::FontId::proportional(menu.font_size()));
    style.visuals.override_text_color = Some(menu.text);

    style
}

/// A faint hover overlay that stays visible on `background`.
fn hover_overlay(background: egui::Color32) -> egui::Color32 {
    if luma(background) > 140.0 {
        egui::Color32::from_black_alpha(28)
    } else {
        egui::Color32::from_white_alpha(28)
    }
}

/// Rec. 601 luma of `color`, in `0 … 255`.
fn luma(color: egui::Color32) -> f32 {
    0.299 * f32::from(color.r()) + 0.587 * f32::from(color.g()) + 0.114 * f32::from(color.b())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The pose a fresh viewport uses.
    fn camera() -> OrbitCamera {
        OrbitCamera::default_pose()
    }

    /// The world axes the 3D gizmo draws for a gizmo of radius `radius`.
    fn axes(radius: f32) -> [DrawnAxis; 3] {
        camera_axes(&camera(), radius)
    }

    #[test]
    fn only_the_positive_axes_have_a_spoke() {
        let (list, count) = glyphs(&axes(100.0));
        let spokes: Vec<ViewAxis> = list[..count]
            .iter()
            .filter_map(|glyph| match glyph {
                Glyph::Spoke { axis, .. } => Some(*axis),
                Glyph::Ball { .. } => None,
            })
            .collect();

        assert_eq!(spokes.len(), 3, "one spoke per positive axis");
        assert!(spokes.iter().all(|axis| axis.is_positive()));
        assert_eq!(
            list[..count]
                .iter()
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
        let (mut list, count) = glyphs(&camera_axes(&top, 100.0));
        list[..count].sort_by(paint_order);

        let position = |axis: ViewAxis| {
            list[..count]
                .iter()
                .position(|glyph| glyph.axis() == axis && matches!(glyph, Glyph::Ball { .. }))
                .expect("every axis has a ball")
        };
        assert!(
            position(ViewAxis::NegZ) < position(ViewAxis::PosZ),
            "the far ball must be painted first"
        );
    }

    #[test]
    fn a_spoke_starts_at_the_hub_and_stops_before_its_ball() {
        let orbit = camera();
        let radius = 48.0;

        for axis in [ViewAxis::PosX, ViewAxis::PosY, ViewAxis::PosZ] {
            let (ball, _) = project(&orbit, axis, radius);
            let end = spoke_end(ball, radius);

            // The line points at the ball: same direction, shorter.
            assert!(end.length() > 0.0);
            assert!(
                (end.x * ball.y - end.y * ball.x).abs() < 1e-4,
                "the {axis:?} spoke left its axis"
            );
            assert!(end.length() < ball.length());

            // It stops on the near edge: one ball radius short of the centre.
            let expected = ball.length() - BALL_RADIUS * radius;
            assert!(
                (end.length() - expected).abs() < 1e-3,
                "the {axis:?} spoke ends {} points out, expected {expected}",
                end.length()
            );
        }
    }

    #[test]
    fn a_spoke_is_painted_under_its_own_ball() {
        let (mut list, count) = glyphs(&axes(100.0));
        list[..count].sort_by(paint_order);

        for axis in [ViewAxis::PosX, ViewAxis::PosY, ViewAxis::PosZ] {
            let spoke = list[..count]
                .iter()
                .position(
                    |glyph| matches!(glyph, Glyph::Spoke { axis: other, .. } if *other == axis),
                )
                .expect("the positive axis has a spoke");
            let ball = list[..count]
                .iter()
                .position(
                    |glyph| matches!(glyph, Glyph::Ball { axis: other, .. } if *other == axis),
                )
                .expect("every axis has a ball");
            assert!(
                spoke < ball,
                "the {axis:?} spoke must be painted before its ball"
            );
        }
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
        let axes = camera_axes(&orbit, radius);

        for axis in ViewAxis::ALL {
            let (offset, _) = project(&orbit, axis, radius);
            // The default pose separates all six balls, so each is reachable.
            assert_eq!(
                hit_test(center, radius, &axes, center + offset),
                Some(axis),
                "{axis:?}"
            );
        }

        // Far outside the gizmo nothing is hit.
        assert_eq!(hit_test(center, radius, &axes, egui::pos2(0.0, 0.0)), None);
    }

    #[test]
    fn the_nearer_of_two_overlapping_balls_wins() {
        // A top view stacks `+Z` and `-Z` on the hub; the viewer sees `+Z`.
        let top = OrbitCamera::default_pose().with_view_axis(ViewAxis::PosZ);
        let center = egui::pos2(100.0, 100.0);
        let axes = camera_axes(&top, 60.0);
        assert_eq!(hit_test(center, 60.0, &axes, center), Some(ViewAxis::PosZ));

        // The bottom view sees the other one.
        let bottom = OrbitCamera::default_pose().with_view_axis(ViewAxis::NegZ);
        let axes = camera_axes(&bottom, 60.0);
        assert_eq!(hit_test(center, 60.0, &axes, center), Some(ViewAxis::NegZ));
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
    fn a_local_gizmo_reads_the_same_palette_as_the_world_axes() {
        // A member's local `x`, `y` and `z` take the very colours the corner gizmo gives the
        // world axes, so "red is the first axis" holds in both frames.
        assert_eq!(frame_color(0), axis_color(ViewAxis::PosX));
        assert_eq!(frame_color(1), axis_color(ViewAxis::PosY));
        assert_eq!(frame_color(2), axis_color(ViewAxis::PosZ));
        // The painter is total: an index outside the frame still gets a colour.
        assert_eq!(frame_color(9), frame_color(0));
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

        let area = view_area(viewport, fonts, layout, Some(console), None);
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
            None,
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
            None,
        );
        assert!((left.min.x - 200.0).abs() < f32::EPSILON);
        assert!((left.max.y - 600.0).abs() < f32::EPSILON);
    }

    #[test]
    fn the_view_area_leaves_room_for_the_docked_tool_bar() {
        let viewport = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(800.0, 600.0));
        let fonts = FontSettings::default();
        // Nothing docked but the tool bar: a 280-point column on the left.
        let layout = ConsoleLayout {
            visible: false,
            ..ConsoleLayout::default()
        };
        let band = egui::Rect::from_min_max(egui::pos2(0.0, 24.0), egui::pos2(280.0, 600.0));

        let area = view_area(
            viewport,
            fonts,
            layout,
            None,
            Some((SidebarSide::Left, band)),
        );
        assert!((area.min.x - 280.0).abs() < f32::EPSILON, "{area:?}");
        assert!((area.max.x - 800.0).abs() < f32::EPSILON, "{area:?}");
        // The bar does not reach into the top strip the menu bar owns.
        assert!(
            (area.min.y - bar_height(fonts)).abs() < f32::EPSILON,
            "{area:?}"
        );

        // The same column docked right cuts the other edge.
        let right_band =
            egui::Rect::from_min_max(egui::pos2(520.0, 24.0), egui::pos2(800.0, 600.0));
        let area = view_area(
            viewport,
            fonts,
            layout,
            None,
            Some((SidebarSide::Right, right_band)),
        );
        assert!((area.max.x - 520.0).abs() < f32::EPSILON, "{area:?}");

        // A console docked to the same edge only gets the room the bar leaves, so
        // the gizmo never sits under either of them.
        let console = egui::Rect::from_min_max(egui::pos2(280.0, 24.0), egui::pos2(480.0, 600.0));
        let area = view_area(
            viewport,
            fonts,
            ConsoleLayout {
                visible: true,
                dock: DockSide::Left,
                size: 200.0,
            },
            Some(console),
            Some((SidebarSide::Left, band)),
        );
        assert!((area.min.x - 480.0).abs() < f32::EPSILON, "{area:?}");
    }

    #[test]
    fn the_gizmo_paints_only_coloured_spokes_and_no_rims() {
        // A headless paint pass: what the painter records is what the user sees.
        let ctx = egui::Context::default();
        let rect = egui::Rect::from_min_size(egui::pos2(10.0, 10.0), egui::Vec2::splat(200.0));

        let mut output = ctx.run_ui(Default::default(), |ui| {
            paint_gizmo(ui, rect, &axes(100.0), None, false);
        });

        let mut segments = Vec::new();
        let mut circles = Vec::new();
        let mut letters = 0;
        for clipped in &output.shapes {
            match &clipped.shape {
                egui::Shape::LineSegment { points, stroke } => {
                    segments.push((points[0], points[1], *stroke));
                }
                egui::Shape::Circle(circle) => circles.push(*circle),
                egui::Shape::Text(_) => letters += 1,
                _ => {}
            }
        }
        output.textures_delta.clear();

        // One plain stroke per positive axis - no dark underlay - and every one of
        // them starts exactly at the hub.
        assert_eq!(
            segments.len(),
            3,
            "one stroke per positive axis, nothing else"
        );
        for (start, _, stroke) in &segments {
            assert!(
                (*start - rect.center()).length() < 0.01,
                "a spoke does not start at the hub"
            );
            assert!(stroke.width > 0.0);
        }
        for axis in [ViewAxis::PosX, ViewAxis::PosY, ViewAxis::PosZ] {
            assert!(
                segments
                    .iter()
                    .any(|(_, _, stroke)| stroke.color == axis_color(axis)),
                "the {axis:?} spoke is missing"
            );
        }

        // Six balls: the three positive ones are plain filled circles without a
        // rim, the three hollow ones keep their coloured ring.
        let filled = circles
            .iter()
            .filter(|circle| circle.fill != egui::Color32::TRANSPARENT)
            .count();
        assert_eq!(filled, 6, "one filled circle per ball");
        let rimmed = circles
            .iter()
            .filter(|circle| circle.stroke != egui::Stroke::NONE)
            .count();
        assert_eq!(rimmed, 3, "only the hollow balls may have a ring");
        for circle in &circles {
            if circle.stroke != egui::Stroke::NONE {
                assert!(
                    [ViewAxis::NegX, ViewAxis::NegY, ViewAxis::NegZ]
                        .iter()
                        .any(|axis| circle.stroke.color == axis_color(*axis)),
                    "a ball rim is not an axis colour"
                );
            }
        }

        // Three letters, one per labelled ball.
        assert_eq!(letters, 3);
    }

    #[test]
    fn the_context_menu_style_follows_the_menu_settings() {
        let base = egui::Style::default();
        let menu = MenuSettings {
            background: egui::Color32::from_rgba_unmultiplied(0x10, 0x20, 0x30, 128),
            text: egui::Color32::from_rgb(0xF0, 0xE0, 0xD0),
            font_size: 22.0,
        };

        let style = context_menu_style(&base, menu);

        // The frame: the chosen colour, its alpha factor included, without a rim.
        assert_eq!(style.visuals.window_fill, menu.background);
        assert_eq!(style.visuals.window_fill.a(), 128);
        assert_eq!(style.visuals.window_stroke, egui::Stroke::NONE);
        // The items: the chosen text colour and size.
        assert_eq!(style.visuals.override_text_color, Some(menu.text));
        assert_eq!(
            style.override_font_id.as_ref().map(|font| font.size),
            Some(22.0)
        );
        // A dark background gets a light hover overlay, a light one a dark overlay.
        assert_eq!(
            style.visuals.widgets.hovered.weak_bg_fill,
            egui::Color32::from_white_alpha(28)
        );
        let light = context_menu_style(
            &base,
            MenuSettings {
                background: egui::Color32::WHITE,
                ..menu
            },
        );
        assert_eq!(
            light.visuals.widgets.hovered.weak_bg_fill,
            egui::Color32::from_black_alpha(28)
        );

        // The base style is untouched, so restoring it is a no-op.
        assert_eq!(
            base.visuals.window_fill,
            egui::Style::default().visuals.window_fill
        );
        assert!(base.override_font_id.is_none());
        assert!(base.visuals.override_text_color.is_none());
    }

    #[test]
    fn the_popup_frame_takes_the_swapped_global_style() {
        // A real context: the popup builds its frame from `Context::global_style()`,
        // so that is what the gizmo swaps for the duration of the menu.
        let ctx = egui::Context::default();
        let menu = MenuSettings {
            background: egui::Color32::from_rgba_unmultiplied(0x40, 0x10, 0x10, 102),
            text: egui::Color32::from_rgb(0xC0, 0xD0, 0xE0),
            font_size: 20.0,
        };
        let original = ctx.global_style();
        let theme = ctx.theme();

        ctx.set_style_of(theme, context_menu_style(&original, menu));
        let current = ctx.global_style();
        // What `Popup::show` does with the style it finds.
        let frame = egui::Frame::popup(&current);
        assert_eq!(
            frame.fill, menu.background,
            "the menu frame ignores the colour"
        );
        assert_eq!(frame.fill.a(), 102, "the alpha factor is not applied");
        assert_eq!(
            current.visuals.override_text_color,
            Some(menu.text),
            "the menu text ignores the chosen colour"
        );
        assert_eq!(
            current.override_font_id.as_ref().map(|font| font.size),
            Some(20.0),
            "the menu text ignores the chosen size"
        );

        // Restoring puts the application's own style back.
        ctx.set_style_of(theme, original);
        assert_eq!(
            ctx.global_style().visuals.window_fill,
            egui::Style::default().visuals.window_fill
        );
    }
}
