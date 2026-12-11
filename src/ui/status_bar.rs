//! Status bar: the strip along the bottom edge of the window.
//!
//! It belongs to the chrome - the same frame surface and the same height as the
//! application bar - and holds the display units of the project on its right edge,
//! followed by the icon-only controls that switch a mode on and off.
//! A control never changes the application itself: it queues the command the user
//! could have typed, so the control and the console prompt are the same action and the
//! log stays the truth.
//!
//! The glyphs are painted with egui primitives, like the tool sidedock's: they stay
//! crisp at any DPI, follow the theme colour and cost no asset loading inside the UI
//! pass.

use bevy::prelude::*;
use bevy_egui::{EguiContexts, egui};

use super::app_bar::bar_height;
use super::chrome;
use crate::app::input::UiPointerCapture;
use crate::app::settings::{FontSettings, GuiColors, NodeTool, SnapSettings, UnitSettings};
use crate::command::CommandRequest;
use crate::i18n::{Language, Translations};
use crate::viewport::NodeSelection;

/// Id of the root ui the bar is built in.
const ROOT_UI_ID: &str = "rfea_status_bar_root";

/// Id of the bottom panel itself, used by egui to persist its layout state.
const PANEL_ID: &str = "rfea_status_bar";

/// Smallest side of an icon button, in egui points.
const ICON_MIN: f32 = 8.0;

/// Corner radius of an icon button, in egui points.
const ICON_ROUNDING: u8 = 4;

/// Space between two icons, in egui points.
const ICON_SPACING: f32 = 4.0;

/// Side of the square a glyph is painted in, as a fraction of its button.
///
/// The inset keeps a margin between the glyph and the highlight of the button.
const GLYPH_FRACTION: f32 = 0.7;

/// Stroke width of the glyphs, in egui points.
const GLYPH_STROKE: f32 = 1.2;

/// The command the grid-snap icon queues: the mode it shows, flipped.
const SNAP_GRID_COMMAND: &str = "snap grid toggle";

/// The command the display-units section queues: the `Settings ▸ Units…` item, whose
/// `OK` then sends the three `units …` lines.
const UNITS_DIALOG_COMMAND: &str = "units dialog";

/// Space between the text of a section and the edge of its plate, in egui points.
const SECTION_PADDING: f32 = 6.0;

/// Height of the status bar for `fonts`, in egui points.
///
/// The two strips of the shell match - the application bar on top, the status bar at
/// the bottom - and both scale with the menu font size, so the console and the tool
/// sidedock dock above the bar at any text size.
pub(super) fn status_height(fonts: FontSettings) -> f32 {
    bar_height(fonts)
}

/// One icon-only control of the status bar.
///
/// [`Self::ALL`] is the order the icons are placed in, running in from the right edge
/// of the window after the display-units section, so a new control is added there and
/// painted by [`paint_icon`]. The translated name is its tooltip and [`Self::command`]
/// is the line a click queues - the control has no behaviour of its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum StatusIcon {
    /// Toggles the grid snapping mode.
    GridSnap,
}

impl StatusIcon {
    /// Every icon, in the order they are placed from the right edge.
    pub(crate) const ALL: [Self; 1] = [Self::GridSnap];

    /// The command a click queues.
    pub(crate) fn command(self) -> &'static str {
        match self {
            Self::GridSnap => SNAP_GRID_COMMAND,
        }
    }

    /// The translated name of the control, drawn as its hover text.
    fn label(self, t: &Translations) -> &'static str {
        match self {
            Self::GridSnap => t.status_snap_grid,
        }
    }

    /// Whether the mode this icon stands for is on.
    fn is_on(self, snap: SnapSettings) -> bool {
        match self {
            Self::GridSnap => snap.grid,
        }
    }
}

/// Draws the status bar: the active tool on its left edge and the display units plus
/// its icon-only controls on the right.
#[allow(clippy::too_many_arguments)]
pub(crate) fn status_bar(
    mut contexts: EguiContexts,
    colors: Res<GuiColors>,
    fonts: Res<FontSettings>,
    language: Res<Language>,
    snap: Res<SnapSettings>,
    tool: Res<NodeTool>,
    selection: Res<NodeSelection>,
    units: Res<UnitSettings>,
    mut requests: MessageWriter<CommandRequest>,
    mut capture: ResMut<UiPointerCapture>,
) {
    let Ok(ctx) = contexts.ctx_mut() else {
        return;
    };
    let ctx = ctx.clone();
    // Only the tooltip and the words around the unit symbols are translated; the
    // command a click queues stays English.
    let t = language.translations();

    let (clicked, bar) = draw_status_bar(
        &ctx,
        status_height(*fonts),
        *snap,
        *tool,
        selection.len(),
        *units,
        t,
        *colors,
    );
    if let Some(line) = clicked {
        requests.write(CommandRequest::new(line));
    }

    // The bar sits on top of the 3D viewport, so the camera must not react to
    // pointers that land on it.
    let hovered = ctx
        .input(|input| input.pointer.hover_pos())
        .is_some_and(|pos| bar.contains(pos));
    capture.capture(hovered);
}

/// The line the bar shows on its left edge: the tool in the user's hand, or `Select`
/// while none is armed - the mode of the pointer when no tool is.
///
/// Every editing tool contributes its own line here, so the strip always answers "what
/// is the next click going to do?" (`.clinerules/20-bevy.md` -> *Editing Tools*).
fn active_tool_text(tool: NodeTool, t: &Translations) -> &'static str {
    if tool.armed {
        t.status_creating_node
    } else {
        t.status_select
    }
}

/// The read-out of the selection: how many objects are selected, or `None` while none
/// is.
///
/// A read-out, not a control: it shows what the command bus put in `NodeSelection` and
/// nothing else. It disappears with the selection, so an empty bar stays bare.
fn selection_text(selected: usize, t: &Translations) -> Option<String> {
    match selected {
        0 => None,
        1 => Some(format!("1 {}", t.status_selected_one)),
        count => Some(format!("{count} {}", t.status_selected)),
    }
}

/// The read-out of the project's display units: `Unit: m | rad | kN`.
///
/// The word in front belongs to the chrome and is translated; the symbols are SI, so
/// they are the same in every language - like the ones the `units` command takes.
fn units_text(units: UnitSettings, t: &Translations) -> String {
    format!(
        "{} {} | {} | {}",
        t.status_units,
        units.length.name(),
        units.angle.name(),
        units.force.name()
    )
}

/// Draws the bar into `ctx` and returns the command the user asked for by clicking a
/// control, with the rectangle of the strip it took.
///
/// Split from the system so a headless test can draw it: the bar is the bottom strip
/// of the viewport, filled with the chrome frame surface like the application bar at
/// the top, its read-out on the left edge and, running in from the right edge, the
/// display units of the project followed by the icon-only controls.
#[allow(clippy::too_many_arguments)]
fn draw_status_bar(
    ctx: &egui::Context,
    height: f32,
    snap: SnapSettings,
    tool: NodeTool,
    selected: usize,
    units: UnitSettings,
    t: &Translations,
    colors: GuiColors,
) -> (Option<&'static str>, egui::Rect) {
    // The bar is a strip of its own, so it is built in a root ui spanning the window;
    // the bottom panel then reserves its height there, exactly like the application
    // bar does at the top.
    let mut root = egui::Ui::new(
        ctx.clone(),
        ROOT_UI_ID.into(),
        egui::UiBuilder::new()
            .layer_id(egui::LayerId::background())
            .max_rect(ctx.viewport_rect()),
    );

    // Filled inside the closure, so the caller queues one command per click.
    let mut clicked: Option<&'static str> = None;
    let response = egui::Panel::bottom(PANEL_ID)
        .exact_size(height)
        .show_separator_line(false)
        // The same frame as the application bar, so the two strips of the shell are
        // drawn on the chrome frame surface.
        .frame(egui::Frame::side_top_panel(&ctx.global_style()).fill(colors.background_frame))
        .show(&mut root, |ui| {
            ui.visuals_mut().override_text_color =
                Some(chrome::foregrounds(colors.background_frame).strong);
            // The controls sit against the right edge, so the state of the session reads
            // from there; the read-out of the tool in hand runs from the left one.
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = ICON_SPACING;
                // The display units are the outermost element: the frame of reference the
                // whole model is measured in reads at the very edge of the window, and the
                // icon-only controls follow it towards the middle.
                if units_section(ui, units, t, colors) {
                    clicked = Some(UNITS_DIALOG_COMMAND);
                }
                for icon in StatusIcon::ALL {
                    if status_icon(ui, icon, icon.is_on(snap), t, colors) {
                        clicked = Some(icon.command());
                    }
                }
                // In the room the controls left, laid out from the left edge.
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    // Read-outs, not selectable text: dragging them must not take the
                    // pointer from the camera.
                    ui.add(egui::Label::new(active_tool_text(tool, t)).selectable(false));
                    // How many objects are selected, quieter than the tool in hand, and
                    // absent while the selection is empty.
                    if let Some(count) = selection_text(selected, t) {
                        ui.add_space(ICON_SPACING * 2.0);
                        let idle = chrome::foregrounds(colors.background_frame).idle;
                        ui.add(
                            egui::Label::new(egui::RichText::new(count).color(idle))
                                .selectable(false),
                        );
                    }
                });
            });
        });

    (clicked, response.response.rect)
}

/// Draws the display-units section - the three symbols the project is measured in, e.g.
/// `Unit: m | rad | kN` - and returns whether it was clicked.
///
/// A control, not a read-out: it shows the units the command bus applied and a click
/// queues [`UNITS_DIALOG_COMMAND`], so the section and `Settings ▸ Units…` are the same
/// action. The plate it is painted on reads like a tab: the frame surface at rest, the
/// raised one under the pointer.
fn units_section(
    ui: &mut egui::Ui,
    units: UnitSettings,
    t: &Translations,
    colors: GuiColors,
) -> bool {
    let text = units_text(units, t);
    // Measured first, so the plate hugs the text at any menu font size.
    let font = egui::TextStyle::Body.resolve(ui.style());
    let galley = ui.painter().layout_no_wrap(
        text,
        font,
        chrome::foregrounds(colors.background_frame).strong,
    );
    let height = ui.available_height().max(ICON_MIN);
    let size = egui::vec2(
        galley.size().x + SECTION_PADDING * 2.0,
        height.max(galley.size().y),
    );
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());

    // The plate lights up like a tab under the pointer, and its lettering is derived
    // from the surface it ends up on.
    let fill = chrome::tab_fill(false, response.hovered(), colors);
    let color = chrome::foregrounds(fill).strong;
    ui.painter()
        .rect_filled(rect, egui::CornerRadius::same(ICON_ROUNDING), fill);
    let origin = rect.center() - galley.size() * 0.5;
    ui.painter()
        .galley_with_override_text_color(origin, galley, color);
    response.clicked()
}

/// Draws one icon-only control and returns whether it was clicked.
///
/// A control whose mode is on is drawn the way an open tab is - the raised surface -
/// so the state reads at a glance; everything else stays flat on the frame colour.
fn status_icon(
    ui: &mut egui::Ui,
    icon: StatusIcon,
    on: bool,
    t: &Translations,
    colors: GuiColors,
) -> bool {
    // The frame margin of the bar already keeps the button off the edges, so it takes
    // the full height the bar leaves for it.
    let side = ui.available_height().max(ICON_MIN);
    let (rect, response) = ui.allocate_exact_size(egui::Vec2::splat(side), egui::Sense::click());

    let fill = chrome::tab_fill(on, response.hovered(), colors);
    let on_frame = chrome::foregrounds(colors.background_frame);
    let on_raised = chrome::foregrounds(colors.background_dialog);
    let color = if on {
        on_raised.strong
    } else if response.hovered() {
        on_frame.hovered
    } else {
        on_frame.idle
    };
    ui.painter()
        .rect_filled(rect, egui::CornerRadius::same(ICON_ROUNDING), fill);

    let glyph = rect.shrink(side * (1.0 - GLYPH_FRACTION) * 0.5);
    paint_icon(ui.painter(), icon, glyph, color);
    // An icon-only control: the label is the hover text.
    response.on_hover_text(icon.label(t)).clicked()
}

/// Paints the glyph of `icon` inside `glyph`, in `color`.
///
/// Every coordinate is a fraction of the box, so one implementation serves any bar
/// height the menu font size produces.
fn paint_icon(painter: &egui::Painter, icon: StatusIcon, glyph: egui::Rect, color: egui::Color32) {
    let point = |x: f32, y: f32| glyph.lerp_inside(egui::vec2(x, y));
    let stroke = egui::Stroke::new(GLYPH_STROKE, color);
    let dot = glyph.width() * 0.06;
    match icon {
        StatusIcon::GridSnap => {
            // A snapped node: a lattice of three by three grid points with the one the
            // tools land on ringed and filled.
            for x in [0.16_f32, 0.50, 0.84] {
                for y in [0.16_f32, 0.50, 0.84] {
                    painter.circle_filled(point(x, y), dot, color);
                }
            }
            painter.circle_stroke(point(0.50, 0.50), dot * 2.6, stroke);
            painter.circle_filled(point(0.50, 0.50), dot * 1.5, color);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::settings::{AngleUnit, ForceUnit, LengthUnit};

    /// The viewport a headless pass draws the bar into.
    const SCREEN: egui::Rect = egui::Rect {
        min: egui::Pos2 { x: 0.0, y: 0.0 },
        max: egui::Pos2 { x: 800.0, y: 600.0 },
    };

    /// One headless pass of the bar: the command it reported, the strip it took and the
    /// shapes it painted.
    fn pass(
        ctx: &egui::Context,
        events: Vec<egui::Event>,
        snap: SnapSettings,
    ) -> (Option<&'static str>, egui::Rect, Vec<egui::Shape>) {
        pass_with(ctx, events, snap, NodeTool::default())
    }

    /// One headless pass of the bar with a given tool in hand.
    fn pass_with(
        ctx: &egui::Context,
        events: Vec<egui::Event>,
        snap: SnapSettings,
        tool: NodeTool,
    ) -> (Option<&'static str>, egui::Rect, Vec<egui::Shape>) {
        pass_selected(ctx, events, snap, tool, 0)
    }

    /// One headless pass of the bar with a given tool in hand and `selected` objects.
    fn pass_selected(
        ctx: &egui::Context,
        events: Vec<egui::Event>,
        snap: SnapSettings,
        tool: NodeTool,
        selected: usize,
    ) -> (Option<&'static str>, egui::Rect, Vec<egui::Shape>) {
        pass_units(ctx, events, snap, tool, selected, UnitSettings::default())
    }

    /// One headless pass of the bar with the given tool, selection and display units.
    fn pass_units(
        ctx: &egui::Context,
        events: Vec<egui::Event>,
        snap: SnapSettings,
        tool: NodeTool,
        selected: usize,
        units: UnitSettings,
    ) -> (Option<&'static str>, egui::Rect, Vec<egui::Shape>) {
        let input = egui::RawInput {
            screen_rect: Some(SCREEN),
            events,
            ..Default::default()
        };
        let colors = GuiColors::default();
        let t = Language::English.translations();
        let height = status_height(FontSettings::default());
        let mut hit = None;
        let mut strip = egui::Rect::NOTHING;
        let mut output = ctx.run_ui(input, |ui| {
            let (clicked, rect) =
                draw_status_bar(ui.ctx(), height, snap, tool, selected, units, t, colors);
            hit = clicked;
            strip = rect;
        });
        // The delta belongs to a renderer this test does not have.
        output.textures_delta.clear();
        let shapes = output
            .shapes
            .into_iter()
            .map(|clipped| clipped.shape)
            .collect();
        (hit, strip, shapes)
    }

    /// The text the bar painted, with the position each line starts at.
    fn captions(shapes: &[egui::Shape]) -> Vec<(String, egui::Pos2)> {
        shapes
            .iter()
            .filter_map(|shape| match shape {
                egui::Shape::Text(text) => Some((text.galley.text().to_owned(), text.pos)),
                _ => None,
            })
            .collect()
    }

    /// The rectangle the bar painted `text` in.
    fn text_rect(shapes: &[egui::Shape], text: &str) -> Option<egui::Rect> {
        shapes.iter().find_map(|shape| match shape {
            egui::Shape::Text(written) if written.galley.text() == text => Some(
                egui::Rect::from_min_size(written.pos, written.galley.size()),
            ),
            _ => None,
        })
    }

    /// The rectangle of the control the bar painted with the raised surface - the one
    /// lit control on a bar whose pointer is elsewhere.
    fn lit_control(shapes: &[egui::Shape]) -> Option<egui::Rect> {
        shapes.iter().find_map(|shape| match shape {
            egui::Shape::Rect(rect) if rect.fill == GuiColors::default().background_dialog => {
                Some(rect.rect)
            }
            _ => None,
        })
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
    fn the_bar_is_the_bottom_strip_on_the_frame_surface() {
        let ctx = egui::Context::default();
        let (clicked, strip, shapes) = pass(&ctx, Vec::new(), SnapSettings::default());

        // The strip is the bottom of the window and as tall as the application bar,
        // so the two shell strips match.
        let height = status_height(FontSettings::default());
        assert!(
            (strip.height() - height).abs() < 0.5,
            "the bar is {} tall, expected {height}",
            strip.height()
        );
        assert!((strip.max.y - SCREEN.max.y).abs() < 0.5, "{strip:?}");
        assert!((strip.min.x - SCREEN.min.x).abs() < 0.5, "{strip:?}");
        assert!((strip.max.x - SCREEN.max.x).abs() < 0.5, "{strip:?}");

        // ... and it is painted on the chrome frame surface, like the app bar.
        let frame = GuiColors::default().background_frame;
        assert!(
            shapes.iter().any(|shape| match shape {
                egui::Shape::Rect(rect) => rect.fill == frame,
                _ => false,
            }),
            "the bar is not drawn on the frame surface"
        );
        // Nothing was clicked, so no command is due.
        assert!(clicked.is_none());
    }

    #[test]
    fn a_lit_control_takes_the_raised_surface() {
        let ctx = egui::Context::default();
        let colors = GuiColors::default();
        // With the mode off the control stays flat on the frame colour; with it on it
        // is the only dialog-coloured rect on the bar - the open-tab look.
        let (_, _, off) = pass(&ctx, Vec::new(), SnapSettings::default());
        assert!(
            !off.iter().any(|shape| matches!(shape,
                egui::Shape::Rect(rect) if rect.fill == colors.background_dialog)),
            "an off control is painted with the raised surface"
        );
        let (_, _, on) = pass(&ctx, Vec::new(), SnapSettings { grid: true });
        assert!(
            on.iter().any(|shape| matches!(shape,
                egui::Shape::Rect(rect) if rect.fill == colors.background_dialog)),
            "a lit control does not take the raised surface"
        );
    }

    #[test]
    fn clicking_the_grid_snap_icon_queues_its_command() {
        let ctx = egui::Context::default();
        // The mode is on, so its button is the only dialog-coloured rect: that is the
        // control a user aims at.
        let on = SnapSettings { grid: true };
        let (_, _, shapes) = pass(&ctx, Vec::new(), on);
        let target = lit_control(&shapes).expect("the bar drew no lit control");
        // The control sits on the right half of the bar.
        assert!(
            target.min.x > SCREEN.center().x,
            "{target:?} is not on the right"
        );
        let pos = target.center();

        // egui hit-tests against the previous pass, so the pointer needs a warm-up
        // before the press can land.
        assert_eq!(pass(&ctx, Vec::new(), on).0, None);
        pass(&ctx, vec![egui::Event::PointerMoved(pos)], on);
        pass(&ctx, vec![button(pos, true)], on);
        let (hit, _, _) = pass(&ctx, vec![button(pos, false)], on);
        // A click is a command line, never a behaviour of its own.
        assert_eq!(
            hit,
            Some(StatusIcon::GridSnap.command()),
            "the click on the first icon was not reported"
        );
        assert_eq!(hit, Some("snap grid toggle"));
    }

    #[test]
    fn the_bar_reads_the_display_units_of_the_project() {
        let en = Language::English.translations();
        assert_eq!(
            units_text(UnitSettings::default(), en),
            "Unit: m | rad | kN",
            "the read-out is not the units the project is measured in"
        );

        // Every family follows the resource the command bus writes.
        let millimetres = UnitSettings {
            length: LengthUnit::Millimeter,
            angle: AngleUnit::Degree,
            force: ForceUnit::DecaNewton,
        };
        assert_eq!(units_text(millimetres, en), "Unit: mm | deg | daN");

        // The symbols are SI and identical in every language; only the word in front of
        // them is translated chrome.
        for language in Language::ALL {
            let t = language.translations();
            assert!(!t.status_units.is_empty(), "{language:?}");
            let text = units_text(millimetres, t);
            assert!(text.starts_with(t.status_units), "{language:?}: {text}");
            assert!(text.ends_with("mm | deg | daN"), "{language:?}: {text}");
        }
        assert_ne!(
            Language::English.translations().status_units,
            Language::French.translations().status_units
        );
    }

    #[test]
    fn the_units_section_is_on_the_right_edge_and_opens_the_units_dialog() {
        let ctx = egui::Context::default();
        let t = Language::English.translations();
        // The snapping mode is on, so the icon is the one lit control on the bar.
        let on = SnapSettings { grid: true };

        let (_, _, shapes) = pass(&ctx, Vec::new(), on);
        let section = text_rect(&shapes, &units_text(UnitSettings::default(), t))
            .expect("the bar drew no unit read-out");
        let icon = lit_control(&shapes).expect("the bar drew no lit control");
        // The section is the outermost element: against the right edge of the window,
        // with the icon-only controls to its left.
        assert!(
            SCREEN.max.x - section.max.x < 24.0,
            "{section:?} is not on the right edge"
        );
        assert!(
            icon.max.x < section.min.x,
            "the units section is not the rightmost control: {section:?} vs {icon:?}"
        );
        let pos = section.center();

        // A left click opens the dialog through the command the `Settings ▸ Units…`
        // item queues - the same line the user can type.
        assert_eq!(pass(&ctx, Vec::new(), on).0, None);
        pass(&ctx, vec![egui::Event::PointerMoved(pos)], on);
        pass(&ctx, vec![button(pos, true)], on);
        let (hit, _, _) = pass(&ctx, vec![button(pos, false)], on);
        assert_eq!(hit, Some(UNITS_DIALOG_COMMAND));
        assert_eq!(UNITS_DIALOG_COMMAND, "units dialog");
    }

    /// The points a glyph paints, in a headless paint pass.
    fn glyph(icon: StatusIcon) -> (egui::Rect, Vec<egui::Pos2>) {
        let ctx = egui::Context::default();
        let box_ = egui::Rect::from_min_size(egui::pos2(4.0, 6.0), egui::Vec2::splat(20.0));
        let mut output = ctx.run_ui(Default::default(), |ui| {
            paint_icon(ui.painter(), icon, box_, egui::Color32::WHITE);
        });
        // The delta belongs to a renderer this test does not have; dropping it
        // without clearing it trips epaint's debug assertion.
        output.textures_delta.clear();

        let mut points = Vec::new();
        for clipped in &output.shapes {
            match &clipped.shape {
                egui::Shape::Circle(circle) => {
                    // A circle is bounded by its four extreme points.
                    let radius = egui::vec2(circle.radius, circle.radius);
                    points.push(circle.center - radius);
                    points.push(circle.center + radius);
                }
                egui::Shape::LineSegment { points: ends, .. } => points.extend_from_slice(ends),
                egui::Shape::Path(path) => points.extend_from_slice(&path.points),
                _ => {}
            }
        }
        (box_, points)
    }

    #[test]
    fn the_bar_is_the_height_of_the_application_bar() {
        for fonts in [
            FontSettings {
                menu: 8.0,
                console: 13.0,
            },
            FontSettings::default(),
            FontSettings {
                menu: 32.0,
                console: 8.0,
            },
        ] {
            assert_eq!(status_height(fonts), bar_height(fonts));
        }
        // The console font size does not move the bar: the two strips of the shell
        // follow the menu text, like every other chrome surface.
        assert_eq!(
            status_height(FontSettings {
                menu: 13.0,
                console: 30.0
            }),
            status_height(FontSettings::default())
        );
    }

    #[test]
    fn the_grid_snap_icon_queues_a_typeable_command() {
        assert_eq!(StatusIcon::ALL, [StatusIcon::GridSnap]);
        // An icon is a control, not an implementation: it sends the line the user can
        // type, and that line is the one the command reference documents.
        assert_eq!(StatusIcon::GridSnap.command(), "snap grid toggle");
        assert!(StatusIcon::GridSnap.command().starts_with("snap"));
    }

    #[test]
    fn the_icon_shows_the_mode_the_command_toggles() {
        assert!(!StatusIcon::GridSnap.is_on(SnapSettings::default()));
        assert!(StatusIcon::GridSnap.is_on(SnapSettings { grid: true }));
    }

    #[test]
    fn every_icon_is_named_in_every_language() {
        for icon in StatusIcon::ALL {
            for language in Language::ALL {
                let label = icon.label(language.translations());
                assert!(!label.is_empty(), "{icon:?} has no name in {language:?}");
            }
        }
        // The name is translated chrome, not a copy of the English one.
        assert_ne!(
            Language::English.translations().status_snap_grid,
            Language::French.translations().status_snap_grid
        );
    }

    #[test]
    fn the_grid_snap_glyph_stays_inside_its_box() {
        for icon in StatusIcon::ALL {
            let (box_, points) = glyph(icon);
            assert!(!points.is_empty(), "{icon:?} painted nothing");
            let painted = egui::Rect::from_points(&points);
            assert!(
                box_.expand(0.01).contains_rect(painted),
                "{icon:?} paints outside its box: {painted:?} vs {box_:?}"
            );
            // ... and it is a glyph, not a dot: it fills most of the box it is given,
            // which is what makes it readable at 20 points.
            assert!(
                painted.width() > box_.width() * 0.6,
                "{icon:?} only paints {painted:?}"
            );
            assert!(
                painted.height() > box_.height() * 0.6,
                "{icon:?} only paints {painted:?}"
            );
        }
    }

    #[test]
    fn the_bar_names_the_tool_in_hand_on_its_left_edge() {
        let ctx = egui::Context::default();
        let t = Language::English.translations();

        // No tool: the strip says the pointer selects.
        let (_, _, shapes) = pass_with(
            &ctx,
            Vec::new(),
            SnapSettings::default(),
            NodeTool::default(),
        );
        let lines = captions(&shapes);
        let (selecting, selecting_at) = lines
            .iter()
            .find(|(text, _)| text == t.status_select)
            .unwrap_or_else(|| panic!("no select line in {lines:?}"));
        assert_eq!(selecting, t.status_select);
        // ... on the left edge of the strip, well clear of the icons on the right.
        assert!(
            selecting_at.x < 120.0 && selecting_at.x > SCREEN.min.x,
            "the read-out is not on the left edge: {selecting_at:?}"
        );

        // The node tool armed: the same place says what the next click will do.
        let armed = NodeTool { armed: true };
        let (_, _, shapes) = pass_with(&ctx, Vec::new(), SnapSettings::default(), armed);
        let lines = captions(&shapes);
        let (creating, creating_at) = lines
            .iter()
            .find(|(text, _)| text == t.status_creating_node)
            .unwrap_or_else(|| panic!("no tool line in {lines:?}"));
        assert_eq!(creating, t.status_creating_node);
        assert!(
            creating_at.x < 120.0 && creating_at.x > SCREEN.min.x,
            "the tool line is not on the left edge: {creating_at:?}"
        );
        assert!(
            !lines.iter().any(|(text, _)| text == t.status_select),
            "a tool in hand still says the pointer selects: {lines:?}"
        );
    }

    #[test]
    fn the_read_out_is_translated_for_every_tool_state() {
        for tool in [NodeTool::default(), NodeTool { armed: true }] {
            for language in Language::ALL {
                let text = active_tool_text(tool, language.translations());
                assert!(!text.is_empty(), "{tool:?} has no line in {language:?}");
            }
        }
        // The two states are told apart, in every language.
        for language in Language::ALL {
            let t = language.translations();
            assert_ne!(
                active_tool_text(NodeTool::default(), t),
                active_tool_text(NodeTool { armed: true }, t),
                "{language:?}"
            );
        }
        // The English lines are the documented ones.
        let t = Language::English.translations();
        assert_eq!(active_tool_text(NodeTool::default(), t), "Select");
        assert_eq!(
            active_tool_text(NodeTool { armed: true }, t),
            "Creating Node"
        );
    }

    #[test]
    fn the_selection_read_out_counts_the_selected_objects() {
        // Nothing selected: nothing is said about a selection.
        let en = Language::English.translations();
        assert_eq!(selection_text(0, en), None);
        assert_eq!(selection_text(1, en).as_deref(), Some("1 selected"));
        assert_eq!(selection_text(7, en).as_deref(), Some("7 selected"));

        // The singular and the plural are translated on their own.
        let fr = Language::French.translations();
        assert_eq!(selection_text(1, fr).as_deref(), Some("1 sélectionné"));
        assert_eq!(selection_text(4, fr).as_deref(), Some("4 sélectionnés"));
        for language in Language::ALL {
            let t = language.translations();
            assert!(!t.status_selected_one.is_empty(), "{language:?}");
            assert!(!t.status_selected.is_empty(), "{language:?}");
        }
    }

    #[test]
    fn the_bar_shows_the_count_right_of_the_tool_in_hand() {
        let ctx = egui::Context::default();
        let t = Language::English.translations();

        // An empty selection paints no count at all.
        let (_, _, shapes) = pass_selected(
            &ctx,
            Vec::new(),
            SnapSettings::default(),
            NodeTool::default(),
            0,
        );
        let lines = captions(&shapes);
        assert!(
            !lines.iter().any(|(text, _)| text.contains("selected")),
            "an empty selection is counted: {lines:?}"
        );

        // One, then several: the count follows the tool read-out on the left edge.
        for selected in [1_usize, 3] {
            let expected = format!("{selected} selected");
            let (_, _, shapes) = pass_selected(
                &ctx,
                Vec::new(),
                SnapSettings::default(),
                NodeTool::default(),
                selected,
            );
            let lines = captions(&shapes);
            let tool_at = lines
                .iter()
                .find(|(text, _)| text == t.status_select)
                .unwrap_or_else(|| panic!("no tool line in {lines:?}"))
                .1;
            let (count, count_at) = lines
                .iter()
                .find(|(text, _)| *text == expected)
                .unwrap_or_else(|| panic!("no `{expected}` line in {lines:?}"));
            assert_eq!(count, &expected);
            assert!(
                count_at.x > tool_at.x && count_at.x < 120.0,
                "the count is not beside the tool read-out: {count_at:?} vs {tool_at:?}"
            );
        }
    }
}
