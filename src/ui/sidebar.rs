//! Docked tool bar: a vertical strip of icon-only tabs with a content pane.
//!
//! Blender-style, the bar is a column of square icon buttons on one vertical edge
//! of the 3D view, and the pane beside the strip shows the tool the highlighted
//! tab stands for. A tab is identified by its icon alone: the translated tab name
//! is the hover text and a click only queues `sidebar tab <name>`, so the bar has
//! no behaviour of its own.
//!
//! The glyphs are painted with egui primitives instead of being loaded from
//! `res/icons/gui/`: they have to stay crisp at any DPI and at any menu font size,
//! follow the theme colour, and cost no asset loading inside the UI pass.

use bevy::prelude::*;
use bevy::window::RequestRedraw;
use bevy_egui::{EguiContexts, egui};

use super::app_bar::bar_height;
use super::chrome;
use super::status_bar::status_height;
use crate::app::input::UiPointerCapture;
use crate::app::settings::{
    FontSettings, GuiColors, SIDEBAR_MAX_FRACTION, SIDEBAR_WIDTH_MIN, SidebarLayout, SidebarSide,
    SidebarTab, clamp_sidebar_width,
};
use crate::command::{CommandRequest, sidebar_tab_command};
use crate::i18n::{Language, Translations};

/// Id of the root ui the bar is built in.
const ROOT_UI_ID: &str = "rfea_sidebar_root";

/// Space between the icons and the edges of the strip, in egui points.
const STRIP_PADDING: f32 = 3.0;

/// Space between two icons, in egui points.
const ICON_SPACING: f32 = 2.0;

/// Smallest icon box, in egui points.
const ICON_MIN: f32 = 20.0;

/// Side of the square a glyph is painted in, as a fraction of its button.
///
/// The inset keeps a margin between the glyph and the highlight of the button.
const GLYPH_FRACTION: f32 = 0.66;

/// Stroke width of the glyphs, in egui points.
const GLYPH_STROKE: f32 = 1.3;

/// Width of the drag edge line, in egui points.
const EDGE_WIDTH: f32 = 1.0;

/// Size of a tab title, as a multiple of the menu font size.
///
/// Smaller than egui's `Heading` style (1.38x the body size): a tab title labels a
/// panel, it does not title a page.
const TITLE_SCALE: f32 = 1.15;

/// Corner radius of an icon button, in egui points.
const ICON_ROUNDING: u8 = 4;

/// Space above the title of the content pane, in egui points.
const CONTENT_TOP_SPACE: f32 = 8.0;

/// Horizontal margin of the content pane, in egui points.
///
/// Keeps the pane text off the tab strip, which is flush against it so the
/// selected tab can run into the pane.
const PANE_MARGIN: i8 = 8;

/// Space between the tab title and the first frame of the `geometry` pane, in egui
/// points.
const FRAMES_TOP_GAP: f32 = 6.0;

/// Space between two frames of the `geometry` pane, in egui points.
///
/// None: the frames are one flush column, kept apart by their own 1 pt border instead of
/// by a gutter.
const FRAME_GAP: f32 = 0.0;

/// Id of the scroll area that holds the frames of the `geometry` pane.
const FRAMES_AREA_ID: &str = "rfea_sidebar_geometry_frames";

/// Side of one icon box for `fonts`, in egui points.
///
/// The strip scales with the menu font size, like the application bar: a user who
/// enlarges the interface gets a bar that still reads instead of a row of dots.
pub(super) fn icon_size(fonts: FontSettings) -> f32 {
    (fonts.menu() * 1.7).max(ICON_MIN)
}

/// Width of the icon strip for `fonts`, in egui points.
///
/// Kept deliberately narrow - a column of icons, not a pane: the tab strip hugs
/// the edge of the 3D view and the content pane does the talking.
pub(super) fn strip_width(fonts: FontSettings) -> f32 {
    icon_size(fonts) + 2.0 * STRIP_PADDING
}

/// One collapsible frame of the `geometry` pane.
///
/// The frames group the editor of the tab - the nodes of the model, its members, the
/// drawing helpers and the settings of the tab - and each one is opened and closed on
/// its own. [`Self::ALL`] is the order the pane stacks them in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum GeometryFrame {
    /// The nodes of the model.
    Nodes = 0,
    /// The members of the model.
    Beams = 1,
    /// Drawing helpers of the tab.
    Helpers = 2,
    /// Settings of the tab.
    Settings = 3,
}

impl GeometryFrame {
    /// Every frame, in the order the pane stacks them.
    pub(crate) const ALL: [Self; 4] = [Self::Nodes, Self::Beams, Self::Helpers, Self::Settings];
}

/// Which frames of the `geometry` pane are open, in [`GeometryFrame::ALL`] order.
///
/// Widget-owned transient state: the frames of a tool pane are view state of the
/// panel itself, so no command sets them and they are not written to `current.toml`
/// (`.clinerules/40-command-first.md`, *allowed direct writes*).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct GeometryFrames([bool; GeometryFrame::ALL.len()]);

impl GeometryFrames {
    /// Every frame open: the pane starts with the whole tab expanded.
    fn all_open() -> Self {
        Self([true; GeometryFrame::ALL.len()])
    }

    /// Whether `frame` is open.
    pub(crate) fn is_open(self, frame: GeometryFrame) -> bool {
        self.0[frame as usize]
    }

    /// Closes `frame` if it is open and opens it if it is closed.
    pub(crate) fn toggle(&mut self, frame: GeometryFrame) {
        let open = &mut self.0[frame as usize];
        *open = !*open;
    }
}

impl Default for GeometryFrames {
    fn default() -> Self {
        Self::all_open()
    }
}

/// Transient widget state of the bar: the width a command asked for, the rectangle
/// the last layout pass reported and which frames of the `geometry` pane are open.
#[derive(Resource, Debug, Default)]
pub(crate) struct SidebarPanel {
    /// Width the bar should enforce on the next layout pass.
    apply_width: Option<f32>,
    /// Outer rectangle the bar occupied in the last layout pass, `None` while it
    /// is hidden. The console and the orientation gizmo stay clear of it.
    rect: Option<egui::Rect>,
    /// Frames of the `geometry` pane, open or closed.
    frames: GeometryFrames,
}

impl SidebarPanel {
    /// Asks the bar to take exactly `width` points on the next layout pass.
    pub(crate) fn request_width(&mut self, width: f32) {
        self.apply_width = Some(width);
    }

    /// Outer rectangle the bar took in the last layout pass.
    ///
    /// `None` while the bar is hidden, so an overlay that wants to stay clear of
    /// it knows the whole view is free.
    pub(crate) fn rect(&self) -> Option<egui::Rect> {
        self.rect
    }
}

/// The part of `area` the tool bar leaves free.
///
/// One implementation shared by the console and the orientation gizmo, so neither
/// of them ever draws under the bar. `band` is the rectangle the bar reported in
/// this pass, and it is ignored while the bar is hidden.
pub(crate) fn clear_of(
    side: SidebarSide,
    visible: bool,
    band: Option<egui::Rect>,
    area: egui::Rect,
) -> egui::Rect {
    let Some(band) = band.filter(|_| visible) else {
        return area;
    };
    let mut area = area;
    match side {
        SidebarSide::Left => area.min.x = area.min.x.max(band.max.x),
        SidebarSide::Right => area.max.x = area.max.x.min(band.min.x),
    }
    area
}

/// Draws the tool bar: the icon strip and the content pane of the highlighted tab.
///
/// The bar is built inside its own root [`egui::Ui`] on the background layer,
/// below the application bar, so it can be docked to either vertical edge without
/// fighting the menu strip for the top row.
#[allow(clippy::too_many_arguments)]
pub(crate) fn sidebar_panel(
    mut contexts: EguiContexts,
    mut layout: ResMut<SidebarLayout>,
    colors: Res<GuiColors>,
    fonts: Res<FontSettings>,
    language: Res<Language>,
    mut panel: ResMut<SidebarPanel>,
    mut requests: MessageWriter<CommandRequest>,
    mut redraw: MessageWriter<RequestRedraw>,
    mut capture: ResMut<UiPointerCapture>,
) {
    if !layout.visible {
        panel.rect = None;
        return;
    }
    let Ok(ctx) = contexts.ctx_mut() else {
        return;
    };
    let ctx = ctx.clone();
    // Only the chrome is translated; the command a click queues stays English.
    let t = language.translations();

    // The app bar owns the top strip and the status bar the bottom one; the tool bar
    // is built in the rest of the window.
    let viewport = ctx.viewport_rect();
    let strip = egui::Rect::from_min_max(
        egui::pos2(viewport.min.x, viewport.min.y + bar_height(*fonts)),
        egui::pos2(viewport.max.x, viewport.max.y - status_height(*fonts)),
    );
    let columns = strip_width(*fonts);
    // A window too narrow to hold the bar is left to the 3D viewport instead of
    // squeezing a clipped strip into it.
    if strip.width() <= columns {
        panel.rect = None;
        return;
    }

    let side = layout.side;
    let active = layout.tab;
    // The panel id is per dock side: egui remembers the outer rect per id, and a
    // width from one edge is a nonsensical one for the other.
    let panel_id = egui::Id::new(("rfea_sidebar_panel", side.name()));
    let max_width = (strip.width() * SIDEBAR_MAX_FRACTION).max(SIDEBAR_WIDTH_MIN);

    let mut root = egui::Ui::new(
        ctx.clone(),
        ROOT_UI_ID.into(),
        egui::UiBuilder::new()
            .layer_id(egui::LayerId::background())
            .max_rect(strip),
    );

    // The bar paints its own surfaces - the strip is the chrome frame colour, the
    // tabs and the pane are the dialog colour - so the panel frame is only asked for
    // the pane fill, with no margin: the strip has to reach the edges of the bar. The
    // resize edge lights up to the drag edge colour, which `Panel` reads from the
    // style of the ui it is shown in.
    let chrome_colors = *colors;
    let edge = egui::Stroke::new(EDGE_WIDTH, chrome_colors.drag_edge);
    let style = root.style_mut();
    style.visuals.widgets.hovered.fg_stroke = edge;
    style.visuals.widgets.active.fg_stroke = edge;

    let mut builder = match side {
        SidebarSide::Left => egui::Panel::left(panel_id),
        SidebarSide::Right => egui::Panel::right(panel_id),
    }
    .resizable(true)
    .default_size(layout.width())
    .size_range(SIDEBAR_WIDTH_MIN..=max_width)
    .frame(
        egui::Frame::NONE
            .fill(chrome_colors.background_dialog)
            .inner_margin(egui::Margin::ZERO),
    );
    if let Some(width) = panel.apply_width.take() {
        // A width command can name more than a narrow window can hold.
        builder = builder.exact_size(width.min(max_width));
    }

    // Filled inside the closure; sent once the egui pass is over, so the bar only
    // ever queues the command the user could have typed.
    let mut clicked: Option<SidebarTab> = None;
    // A frame of the pane is view state of the panel, so the click is applied to
    // `SidebarPanel` below instead of queueing a command.
    let mut toggled: Option<GeometryFrame> = None;
    let frames = panel.frames;
    let response = builder.show(&mut root, |ui| {
        // `Frame::show` returns the rect of what it *contains*, so a bar whose
        // content is narrower than the panel reports a smaller rect than it
        // occupies - and the width written back below would shrink the panel to
        // its minimum, one frame after every drag. Filling the panel first makes
        // the reported rect the panel's own (and lets the pane use its width).
        ui.set_min_size(ui.available_size());
        // No gutter between the two columns: the selected tab has to run straight
        // into the pane.
        ui.spacing_mut().item_spacing.x = 0.0;
        ui.horizontal_top(|ui| {
            ui.allocate_ui_with_layout(
                egui::vec2(columns, ui.available_height()),
                egui::Layout::top_down(egui::Align::Center),
                |ui| {
                    // The strip is the chrome frame surface; the tabs and the pane
                    // next to it are the dialog colour.
                    ui.painter().rect_filled(
                        ui.max_rect(),
                        egui::CornerRadius::ZERO,
                        chrome_colors.background_frame,
                    );
                    clicked = icon_strip(ui, *fonts, active, t, chrome_colors);
                },
            );
            // The pane is a column of its own: it takes the room the strip left, so
            // the title stays inside the bar, with a margin that keeps it off the
            // tab strip.
            ui.allocate_ui_with_layout(
                ui.available_size(),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    egui::Frame::NONE
                        .inner_margin(egui::Margin::symmetric(PANE_MARGIN, 0))
                        .show(ui, |ui| {
                            toggled = tab_content(ui, active, frames, t, *fonts, chrome_colors);
                        });
                },
            );
        });
    });

    if let Some(tab) = clicked {
        requests.write(CommandRequest::new(sidebar_tab_command(tab)));
    }

    // Opening or closing a frame is a widget-owned transient: the panel writes it
    // itself and asks for the redraw that shows it, one frame later at most.
    if let Some(frame) = toggled {
        panel.frames.toggle(frame);
        redraw.write(RequestRedraw);
    }

    // Mirror the width the user dragged back into the layout, so a later
    // `sidebar width` command and a redock both start from the real value.
    //
    // Only a gesture writes it: `Panel::default_size` is laid out slightly wider
    // than the rect `show` reports, so mirroring the measured width on every pass
    // would shrink the bar by that margin per frame - and the width is persisted,
    // which would make the shrinkage permanent.
    let outer = response.response.rect;
    let actual = outer.width();
    let dragging = ctx.input(|input| input.pointer.any_down());
    if dragging && (layout.width() - actual).abs() > 0.5 {
        layout.width = clamp_sidebar_width(actual);
        redraw.write(RequestRedraw);
    }

    // The bar sits on top of the 3D viewport, so the camera must not react to
    // pointers that land on it.
    let hovered = ctx
        .input(|input| input.pointer.hover_pos())
        .is_some_and(|pos| outer.contains(pos));
    capture.capture(hovered);

    panel.rect = Some(outer);
}

/// Draws the icon strip and returns the tab whose icon was clicked.
///
/// The highlighted button is the tab whose pane is shown, which is the layout the
/// last command produced - the strip never decides that itself. It is filled with
/// the dialog colour and reaches the edge of the strip, so it merges with the pane
/// beside it; a hovered tab takes the same fill, and the idle glyphs step back.
fn icon_strip(
    ui: &mut egui::Ui,
    fonts: FontSettings,
    active: SidebarTab,
    t: &Translations,
    colors: GuiColors,
) -> Option<SidebarTab> {
    let size = icon_size(fonts);
    let on_frame = chrome::foregrounds(colors.background_frame);
    let on_tab = chrome::foregrounds(colors.background_dialog);
    let mut clicked = None;
    ui.spacing_mut().item_spacing.y = ICON_SPACING;
    ui.add_space(STRIP_PADDING);
    for tab in SidebarTab::ALL {
        let (rect, response) =
            ui.allocate_exact_size(egui::Vec2::splat(size), egui::Sense::click());
        let selected = tab == active;
        // The open tab is drawn as the pane it belongs to: same fill, square
        // corners on the pane side, bright glyph. Everything else steps back.
        let (fill_rect, rounding) = if selected {
            let edge = ui.max_rect().max.x;
            (
                egui::Rect::from_min_max(rect.min, egui::pos2(edge, rect.max.y)),
                egui::CornerRadius {
                    nw: ICON_ROUNDING,
                    sw: ICON_ROUNDING,
                    ne: 0,
                    se: 0,
                },
            )
        } else {
            (rect, egui::CornerRadius::same(ICON_ROUNDING))
        };
        let fill = chrome::tab_fill(selected, response.hovered(), colors);
        let color = if selected {
            on_tab.strong
        } else if response.hovered() {
            on_frame.hovered
        } else {
            on_frame.idle
        };
        ui.painter().rect_filled(fill_rect, rounding, fill);
        let glyph =
            egui::Rect::from_center_size(rect.center(), egui::Vec2::splat(size * GLYPH_FRACTION));
        paint_icon(ui.painter(), tab, glyph, color);
        if response.clicked() {
            clicked = Some(tab);
        }
        // A tab is identified by its icon alone, so the label is the tooltip.
        response.on_hover_text(t.sidebar_tab(tab));
    }
    clicked
}

/// Draws the content pane of the highlighted tab and reports the frame whose header
/// was clicked.
///
/// Only the tab's own title and its controls are drawn - no explanation, no
/// placeholder prose: the chrome names the control and nothing else
/// (`.clinerules/20-bevy.md`). The `geometry` tab is the one that has an editor
/// today: its pane is a column of collapsible frames.
fn tab_content(
    ui: &mut egui::Ui,
    tab: SidebarTab,
    frames: GeometryFrames,
    t: &Translations,
    fonts: FontSettings,
    colors: GuiColors,
) -> Option<GeometryFrame> {
    ui.add_space(CONTENT_TOP_SPACE);
    ui.add(egui::Label::new(
        egui::RichText::new(t.sidebar_tab(tab))
            .font(egui::FontId::proportional(fonts.menu() * TITLE_SCALE))
            .color(chrome::foregrounds(colors.background_dialog).strong),
    ));

    match tab {
        SidebarTab::Geometry => geometry_frames(ui, frames, t, colors),
        _ => None,
    }
}

/// Draws the four collapsible frames of the `geometry` pane and returns the frame
/// whose header was clicked.
///
/// The frames scroll when the bar is shorter than they are. Their bodies are empty on
/// purpose: they are the room the `model/` editors will fill, and nothing is written
/// there before that editor exists.
fn geometry_frames(
    ui: &mut egui::Ui,
    frames: GeometryFrames,
    t: &Translations,
    colors: GuiColors,
) -> Option<GeometryFrame> {
    let mut toggled = None;
    egui::ScrollArea::vertical()
        .id_salt(FRAMES_AREA_ID)
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.add_space(FRAMES_TOP_GAP);
            for frame in GeometryFrame::ALL {
                let title = t.geometry_frame(frame);
                if chrome::collapsible(ui, colors, frames.is_open(frame), title, |_body| {}) {
                    toggled = Some(frame);
                }
                ui.add_space(FRAME_GAP);
            }
        });
    toggled
}

/// Paints the icon of `tab` inside `glyph`, in `color`.
///
/// The glyphs are plain painter primitives - no textures - so they stay crisp at
/// any DPI and follow the theme and the highlight. Every coordinate is a fraction
/// of the box, which is why one implementation serves a 24-point and a 60-point
/// bar.
fn paint_icon(painter: &egui::Painter, tab: SidebarTab, glyph: egui::Rect, color: egui::Color32) {
    let point = |x: f32, y: f32| glyph.lerp_inside(egui::vec2(x, y));
    let stroke = egui::Stroke::new(GLYPH_STROKE, color);
    let dot = glyph.width() * 0.09;
    match tab {
        SidebarTab::Geometry => {
            // A frame: three nodes joined by two members.
            let (left, apex, right) = (point(0.16, 0.84), point(0.50, 0.16), point(0.84, 0.84));
            painter.line_segment([left, apex], stroke);
            painter.line_segment([apex, right], stroke);
            painter.line_segment([left, right], stroke);
            for node in [left, apex, right] {
                painter.circle_filled(node, dot, color);
            }
        }
        SidebarTab::Transform => {
            // A move handle: one arrow along each axis, hub in the middle.
            for (from, to) in [
                (point(0.14, 0.50), point(0.86, 0.50)),
                (point(0.50, 0.14), point(0.50, 0.86)),
            ] {
                painter.line_segment([from, to], stroke);
            }
            // Arrow heads, drawn as two short segments each.
            for (tip, back) in [
                (point(0.14, 0.50), point(0.30, 0.36)),
                (point(0.14, 0.50), point(0.30, 0.64)),
                (point(0.86, 0.50), point(0.70, 0.36)),
                (point(0.86, 0.50), point(0.70, 0.64)),
                (point(0.50, 0.14), point(0.36, 0.30)),
                (point(0.50, 0.14), point(0.64, 0.30)),
                (point(0.50, 0.86), point(0.36, 0.70)),
                (point(0.50, 0.86), point(0.64, 0.70)),
            ] {
                painter.line_segment([tip, back], stroke);
            }
            painter.circle_filled(point(0.50, 0.50), dot * 0.6, color);
        }
        SidebarTab::Materials => {
            // Three stacked plates: the isometric "layers" symbol.
            for index in 0..3 {
                let y = 0.18 + 0.26 * index as f32;
                painter.add(egui::Shape::convex_polygon(
                    vec![
                        point(0.50, y),
                        point(0.88, y + 0.12),
                        point(0.50, y + 0.24),
                        point(0.12, y + 0.12),
                    ],
                    egui::Color32::TRANSPARENT,
                    stroke,
                ));
            }
        }
        SidebarTab::Sections => {
            // An I-beam profile: two flanges and the web between them.
            for (min, max) in [
                (point(0.16, 0.14), point(0.84, 0.30)),
                (point(0.42, 0.30), point(0.58, 0.70)),
                (point(0.16, 0.70), point(0.84, 0.86)),
            ] {
                painter.rect_filled(
                    egui::Rect::from_min_max(min, max),
                    egui::CornerRadius::ZERO,
                    color,
                );
            }
        }
        SidebarTab::Joints => {
            // Two members meeting at a pin.
            painter.line_segment([point(0.12, 0.50), point(0.88, 0.50)], stroke);
            painter.line_segment([point(0.50, 0.50), point(0.50, 0.88)], stroke);
            painter.circle_filled(point(0.50, 0.50), dot * 1.4, color);
            painter.circle_stroke(point(0.50, 0.50), dot * 2.8, stroke);
        }
        SidebarTab::Supports => {
            // A pinned support standing on hatched ground.
            painter.line_segment([point(0.10, 0.84), point(0.90, 0.84)], stroke);
            painter.line_segment([point(0.50, 0.18), point(0.22, 0.84)], stroke);
            painter.line_segment([point(0.50, 0.18), point(0.78, 0.84)], stroke);
            painter.circle_filled(point(0.50, 0.18), dot, color);
            for x in [0.24_f32, 0.44, 0.64] {
                painter.line_segment([point(x, 0.94), point(x + 0.10, 0.84)], stroke);
            }
        }
        SidebarTab::Loads => {
            // A member carrying a distributed load: three parallel arrows.
            painter.line_segment([point(0.10, 0.84), point(0.90, 0.84)], stroke);
            for x in [0.24_f32, 0.50, 0.76] {
                painter.line_segment([point(x, 0.14), point(x, 0.72)], stroke);
                painter.line_segment([point(x, 0.72), point(x - 0.10, 0.58)], stroke);
                painter.line_segment([point(x, 0.72), point(x + 0.10, 0.58)], stroke);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// State of the headless drag simulation below.
    struct Harness {
        ctx: egui::Context,
        viewport: egui::Rect,
        panel_id: egui::Id,
        /// Width the layout asks for, mirrored back while the pointer is down -
        /// exactly what `sidebar_panel` does with `SidebarLayout::width`.
        layout_width: f32,
        /// Width the panel really took in the last pass.
        measured: f32,
    }

    impl Harness {
        fn new(width: f32) -> Self {
            Self {
                ctx: egui::Context::default(),
                viewport: egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1000.0, 600.0)),
                panel_id: egui::Id::new("test_sidebar_panel"),
                layout_width: width,
                measured: width,
            }
        }

        /// One frame of the app's sidebar pass (panel + width write-back).
        fn frame(&mut self, events: Vec<egui::Event>, pointer_down: bool) {
            let input = egui::RawInput {
                screen_rect: Some(self.viewport),
                events,
                ..Default::default()
            };
            let mut measured = self.layout_width;
            let panel_id = self.panel_id;
            let layout_width = self.layout_width;
            let mut output = self.ctx.run_ui(input, |root| {
                let response = egui::Panel::right(panel_id)
                    .resizable(true)
                    .default_size(layout_width)
                    .size_range(160.0..=600.0)
                    .frame(
                        egui::Frame::NONE
                            .fill(egui::Color32::DARK_GRAY)
                            .inner_margin(egui::Margin::ZERO),
                    )
                    .show(root, |ui| {
                        let columns = 28.0;
                        // The app fills the panel first (see `sidebar_panel`).
                        ui.set_min_size(ui.available_size());
                        ui.horizontal_top(|ui| {
                            ui.spacing_mut().item_spacing.x = 0.0;
                            ui.allocate_ui_with_layout(
                                egui::vec2(columns, ui.available_height()),
                                egui::Layout::top_down(egui::Align::Center),
                                |ui| {
                                    ui.add_space(3.0);
                                    let (rect, response) = ui.allocate_exact_size(
                                        egui::Vec2::splat(22.0),
                                        egui::Sense::click(),
                                    );
                                    ui.painter().rect_filled(rect, 4, egui::Color32::RED);
                                    response.on_hover_text("tab");
                                },
                            );
                            ui.allocate_ui_with_layout(
                                ui.available_size(),
                                egui::Layout::top_down(egui::Align::Min),
                                |ui| {
                                    ui.label("pane");
                                },
                            );
                        });
                    });
                measured = response.response.rect.width();
            });
            output.textures_delta.clear();

            self.measured = measured;
            if pointer_down {
                self.layout_width = measured.clamp(160.0, 600.0);
            }
        }
    }

    /// A pointer move event to `pos`.
    fn moved(pos: egui::Pos2) -> egui::Event {
        egui::Event::PointerMoved(pos)
    }

    /// A primary-button event at `pos`.
    fn button(pos: egui::Pos2, pressed: bool) -> egui::Event {
        egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::default(),
        }
    }

    #[test]
    fn dragging_the_inner_edge_resizes_the_panel() {
        let mut harness = Harness::new(300.0);
        let edge = egui::pos2(700.0, 300.0);

        // Warm-up, then hover the inner edge and press on it.
        harness.frame(Vec::new(), false);
        harness.frame(vec![moved(edge)], false);
        harness.frame(vec![button(edge, true)], true);

        // Drag 150 points to the left: the panel must grow, the 3D view shrink.
        for x in [680.0, 640.0, 600.0, 560.0, 550.0] {
            harness.frame(vec![moved(egui::pos2(x, 300.0))], true);
        }
        assert!(
            harness.measured > 380.0,
            "the panel did not grow while dragging: {}",
            harness.measured
        );

        // Release: the width stays where the drag left it, and the value written
        // back has to be the panel's own - a smaller one would resize it again.
        harness.frame(vec![button(egui::pos2(550.0, 300.0), false)], false);
        harness.frame(Vec::new(), false);
        assert!(
            (harness.measured - 450.0).abs() < 6.0,
            "the panel should be ~450 wide, it is {}",
            harness.measured
        );
        assert!(
            (harness.layout_width - harness.measured).abs() < 1.0,
            "the width written back ({}) does not match the panel ({})",
            harness.layout_width,
            harness.measured
        );

        // Dragging back to the right shrinks it again.
        let inner = egui::pos2(550.0, 300.0);
        harness.frame(vec![moved(inner)], false);
        harness.frame(vec![button(inner, true)], true);
        for x in [580.0, 650.0, 700.0, 780.0] {
            harness.frame(vec![moved(egui::pos2(x, 300.0))], true);
        }
        harness.frame(vec![button(egui::pos2(780.0, 300.0), false)], false);
        harness.frame(Vec::new(), false);
        assert!(
            (harness.measured - 220.0).abs() < 8.0,
            "the panel should have shrunk to ~220, it is {}",
            harness.measured
        );
    }

    /// The box the glyph of `tab` is painted in, and every point it paints.
    fn glyph(tab: SidebarTab) -> (egui::Rect, Vec<egui::Pos2>) {
        // A headless paint pass: what the painter records is what the user sees.
        let ctx = egui::Context::default();
        let box_ = egui::Rect::from_min_size(egui::pos2(4.0, 6.0), egui::Vec2::splat(28.0));
        let mut output = ctx.run_ui(Default::default(), |ui| {
            paint_icon(ui.painter(), tab, box_, egui::Color32::WHITE);
        });
        // The delta belongs to a renderer this test does not have; dropping it
        // without clearing it trips epaint's debug assertion.
        output.textures_delta.clear();

        let mut points = Vec::new();
        for clipped in &output.shapes {
            match &clipped.shape {
                egui::Shape::LineSegment { points: ends, .. } => points.extend_from_slice(ends),
                egui::Shape::Circle(circle) => {
                    // A circle is bounded by its four extreme points.
                    let radius = egui::vec2(circle.radius, circle.radius);
                    points.push(circle.center - radius);
                    points.push(circle.center + radius);
                }
                egui::Shape::Rect(rect) => {
                    points.push(rect.rect.min);
                    points.push(rect.rect.max);
                }
                egui::Shape::Path(path) => points.extend_from_slice(&path.points),
                _ => {}
            }
        }
        (box_, points)
    }

    #[test]
    fn the_icon_and_strip_grow_with_the_menu_font() {
        let small = FontSettings {
            menu: 8.0,
            console: 13.0,
        };
        let body = FontSettings::default();
        let large = FontSettings {
            menu: 32.0,
            console: 13.0,
        };

        // The strip scales with the interface, but never under the minimum box.
        assert_eq!(icon_size(small), ICON_MIN);
        assert!(icon_size(body) > ICON_MIN);
        assert!(icon_size(large) > icon_size(body));
        // The strip is the icon plus its padding on both sides, so the icons never
        // touch the edge of the bar.
        for fonts in [small, body, large] {
            assert_eq!(strip_width(fonts), icon_size(fonts) + 2.0 * STRIP_PADDING);
        }
        // The console font size does not move the bar.
        assert_eq!(
            icon_size(FontSettings {
                menu: 13.0,
                console: 30.0
            }),
            icon_size(FontSettings::default())
        );
    }

    #[test]
    fn the_bar_is_a_dark_strip_beside_lighter_tabs() {
        let fonts = FontSettings::default();
        // Narrow on purpose: a column of icons, not a second pane.
        assert!(
            strip_width(fonts) <= 30.0,
            "the strip is {} points wide",
            strip_width(fonts)
        );

        // The two surfaces come from the settings, with the designed defaults: a
        // near-black frame and a lighter dialog surface that the open tab shares
        // with the pane.
        let colors = GuiColors::default();
        assert_eq!(
            colors.background_frame,
            egui::Color32::from_rgb(0x18, 0x18, 0x18)
        );
        assert_eq!(
            colors.background_dialog,
            egui::Color32::from_rgb(0x30, 0x30, 0x30)
        );
        assert!(colors.background_frame.r() < colors.background_dialog.r());
        assert_eq!(colors.drag_edge, egui::Color32::from_rgb(0xCC, 0xCC, 0xCC));

        // The foregrounds read on those surfaces, and step back when idle.
        let on_frame = chrome::foregrounds(colors.background_frame);
        let on_tab = chrome::foregrounds(colors.background_dialog);
        assert!(on_tab.strong.r() > colors.background_dialog.r());
        assert!(on_frame.hovered.r() < on_tab.strong.r());
        assert!(on_frame.idle.r() < on_frame.hovered.r());
        assert!(on_frame.idle.r() > colors.background_frame.r());
    }

    #[test]
    fn the_bar_only_takes_room_from_its_own_edge() {
        let area = egui::Rect::from_min_max(egui::pos2(0.0, 24.0), egui::pos2(1000.0, 600.0));
        let band = egui::Rect::from_min_max(egui::pos2(0.0, 24.0), egui::pos2(280.0, 600.0));

        let left_free = clear_of(SidebarSide::Left, true, Some(band), area);
        assert!((left_free.min.x - 280.0).abs() < f32::EPSILON);
        assert!((left_free.max.x - 1000.0).abs() < f32::EPSILON);

        // The same band on the right edge cuts the other side.
        let right_band =
            egui::Rect::from_min_max(egui::pos2(720.0, 24.0), egui::pos2(1000.0, 600.0));
        let right_free = clear_of(SidebarSide::Right, true, Some(right_band), area);
        assert!((right_free.min.x - 0.0).abs() < f32::EPSILON);
        assert!((right_free.max.x - 720.0).abs() < f32::EPSILON);

        // A hidden bar - or one that has not been drawn yet - takes nothing.
        assert_eq!(clear_of(SidebarSide::Left, false, Some(band), area), area);
        assert_eq!(clear_of(SidebarSide::Left, true, None, area), area);
    }

    /// The captions the content pane paints for `tab`, headlessly.
    fn pane_captions(tab: SidebarTab, frames: GeometryFrames) -> Vec<String> {
        let ctx = egui::Context::default();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(280.0, 600.0));
        let input = egui::RawInput {
            screen_rect: Some(screen),
            ..Default::default()
        };
        let t = Language::default().translations();
        let mut output = ctx.run_ui(input, |ui| {
            ui.set_min_width(272.0);
            let _ = tab_content(
                ui,
                tab,
                frames,
                t,
                FontSettings::default(),
                GuiColors::default(),
            );
        });
        // The delta belongs to a renderer this test does not have.
        output.textures_delta.clear();
        output
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text) => Some(text.galley.text().to_owned()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn the_geometry_pane_draws_its_four_frames_and_the_other_tabs_do_not() {
        let t = Language::default().translations();
        let captions = pane_captions(SidebarTab::Geometry, GeometryFrames::default());
        for frame in GeometryFrame::ALL {
            assert!(
                captions.iter().any(|text| text == t.geometry_frame(frame)),
                "{frame:?} has no caption in {captions:?}"
            );
        }
        // The tab's own title plus the four frames, and nothing else: no frame
        // carries prose (`.clinerules/20-bevy.md`).
        assert_eq!(captions.len(), 5, "{captions:?}");

        // Every other tab keeps its title alone.
        for tab in SidebarTab::ALL
            .into_iter()
            .filter(|tab| *tab != SidebarTab::Geometry)
        {
            assert_eq!(
                pane_captions(tab, GeometryFrames::default()),
                [t.sidebar_tab(tab).to_owned()],
                "{tab:?}"
            );
        }
    }

    #[test]
    fn every_frame_starts_open_and_toggles_on_its_own() {
        let mut frames = GeometryFrames::default();
        for frame in GeometryFrame::ALL {
            assert!(frames.is_open(frame), "{frame:?} does not start open");
        }

        frames.toggle(GeometryFrame::Helpers);
        assert!(!frames.is_open(GeometryFrame::Helpers));
        for frame in [
            GeometryFrame::Nodes,
            GeometryFrame::Beams,
            GeometryFrame::Settings,
        ] {
            assert!(frames.is_open(frame), "closing one frame closed {frame:?}");
        }

        frames.toggle(GeometryFrame::Helpers);
        assert!(frames.is_open(GeometryFrame::Helpers));
    }

    #[test]
    fn a_width_request_is_one_shot() {
        let mut panel = SidebarPanel::default();
        assert_eq!(panel.rect(), None);
        panel.request_width(320.0);
        assert_eq!(panel.apply_width, Some(320.0));
        // The layout pass takes it, so it is not re-applied on the next one.
        assert_eq!(panel.apply_width.take(), Some(320.0));
        assert_eq!(panel.apply_width, None);
    }

    #[test]
    fn every_tab_paints_a_glyph_inside_its_own_box() {
        for tab in SidebarTab::ALL {
            let (box_, points) = glyph(tab);
            assert!(!points.is_empty(), "{tab:?} painted nothing");
            let painted = egui::Rect::from_points(&points);
            assert!(
                box_.expand(0.01).contains_rect(painted),
                "{tab:?} paints outside its box: {painted:?} vs {box_:?}"
            );
            // ... and it is a glyph, not a dot: it fills most of the box it is
            // given, which is what makes it readable at 24 points.
            assert!(
                painted.width() > box_.width() * 0.5,
                "{tab:?} only paints {painted:?}"
            );
            assert!(
                painted.height() > box_.height() * 0.5,
                "{tab:?} only paints {painted:?}"
            );
        }
    }

    #[test]
    fn the_seven_icons_are_told_apart() {
        let painted: Vec<Vec<egui::Pos2>> =
            SidebarTab::ALL.iter().map(|tab| glyph(*tab).1).collect();
        for (index, points) in painted.iter().enumerate() {
            for other in &painted[index + 1..] {
                // An icon-only tab is only identifiable if its glyph is its own.
                assert_ne!(points, other, "two tabs paint the same glyph (tab {index})");
            }
        }
    }
}
