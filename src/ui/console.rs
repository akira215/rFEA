//! Docked command-line console: a scrollable log plus a one-line prompt.
//!
//! The panel is the only resizable edge in the window. Its outline is a single
//! point wide, while the invisible band that drags it is thick, so the console
//! stays easy to resize without a heavy bezel. Everything it draws comes from
//! [`GuiColors`] and [`FontSettings`] and everything it runs goes through the
//! command bus.

use bevy::prelude::*;
use bevy::window::RequestRedraw;
use bevy_egui::{EguiContexts, egui};

use super::app_bar::bar_height;
use super::beam_table::BeamTablePanel;
use super::node_table::NodeTablePanel;
use super::sidebar::{self, SidebarPanel};
use super::status_bar::status_height;
use super::tiles::PaneSlot;
use crate::app::input::UiPointerCapture;
use crate::app::settings::{
    BeamTableLayout, CONSOLE_MAX_FRACTION, CONSOLE_MIN_SIZE, ConsoleLayout, DockSide, FontSettings,
    GuiColors, NodeTableLayout, SidebarLayout, SidebarSide,
};
use crate::command::{CommandLog, CommandRequest, LogKind};
use crate::i18n::Language;

/// Width of the outline drawn around the console, in egui points.
const EDGE_WIDTH: f32 = 1.0;

/// Thickness of the invisible band that drags the panel edge, in egui points.
///
/// egui expands its resize handle by this much on both sides of the panel edge,
/// so a thick band makes the thin outline easy to grab without drawing a bezel.
const GRAB_WIDTH: f32 = 10.0;

/// Space between the outline and the console content.
///
/// Kept at least as wide as the inner half of the grab band, so no line of text
/// ever sits under the resize handle.
const INNER_MARGIN: egui::Margin = egui::Margin::symmetric(12, 10);

/// Height of the prompt row beyond the font size, in egui points.
const PROMPT_PADDING: f32 = 9.0;

/// Space reserved above the prompt for the separator, beyond the font size.
///
/// egui derives the separator's padding from the style, so the reservation is
/// generous: the log is clipped at the panel edge, and the prompt must never be
/// pushed out of it.
const SEPARATOR_PADDING: f32 = 1.0;

/// Color of failed command lines.
const ERROR_COLOR: egui::Color32 = egui::Color32::from_rgb(255, 110, 110);

/// How many submitted lines the prompt remembers for the arrow keys.
const HISTORY_CAPACITY: usize = 200;

/// Id of the root ui the panel is built in.
const ROOT_UI_ID: &str = "rfea_console_root";

/// Id of the prompt text edit, so its state can be reached after a history recall.
const PROMPT_ID: &str = "rfea_console_prompt";

/// Id of the log scroll area, so its offset survives a redock.
const LOG_ID: &str = "rfea_console_log";

/// Monospace font shared by the log and the prompt, at the chosen `size`.
fn monospace(size: f32) -> egui::FontId {
    egui::FontId::monospace(size)
}

/// Transient console widget state: the prompt buffer, its history, and the
/// one-shot requests the command bus raises on the widget.
#[derive(Resource, Debug, Default)]
pub(crate) struct ConsolePanel {
    /// Text being typed in the prompt.
    input: String,
    /// Previously submitted lines, oldest first.
    history: Vec<String>,
    /// Index into `history` while browsing it with the arrow keys.
    history_index: Option<usize>,
    /// Set when the prompt should take keyboard focus on the next layout pass.
    focus_requested: bool,
    /// Thickness the panel should enforce on the next layout pass.
    apply_size: Option<f32>,
    /// Whether the prompt had focus at the end of the last layout pass.
    focused: bool,
    /// Whether the panel was drawn last frame; used to focus it when it opens.
    shown: bool,
    /// Set when the prompt text was replaced and the caret has to move to its end.
    caret_to_end: bool,
    /// Outer rectangle the panel occupied in the last layout pass, `None` while it
    /// is hidden. The orientation gizmo anchors inside the room this leaves.
    rect: Option<egui::Rect>,
    /// Where the tile workspace put the pane this frame; [`PaneSlot::Unmanaged`]
    /// keeps the panel computing its own docked strip.
    pub(crate) pane: PaneSlot,
}

impl ConsolePanel {
    /// Asks the prompt to take keyboard focus on the next layout pass.
    pub(crate) fn request_focus(&mut self) {
        self.focus_requested = true;
    }

    /// Asks the panel to take exactly `size` points on the next layout pass.
    pub(crate) fn request_size(&mut self, size: f32) {
        self.apply_size = Some(size);
    }

    /// Outer rectangle the panel took in the last layout pass.
    ///
    /// `None` while the panel is hidden, so an overlay that wants to stay clear of
    /// the console (the orientation gizmo) knows the whole view is free.
    pub(crate) fn rect(&self) -> Option<egui::Rect> {
        self.rect
    }

    /// Remembers `line` as the most recent command.
    ///
    /// Repeating the previous command is not stored twice, so `Up` never gets
    /// stuck on the line the user just sent.
    fn remember(&mut self, line: &str) {
        if self.history.last().is_none_or(|last| last != line) {
            self.history.push(line.to_owned());
            if self.history.len() > HISTORY_CAPACITY {
                self.history.remove(0);
            }
        }
        self.history_index = None;
    }

    /// Recalls the newest, then older commands into the prompt.
    fn history_previous(&mut self) {
        let Some(last) = self.history.len().checked_sub(1) else {
            return;
        };
        let index = match self.history_index {
            None => last,
            Some(index) => index.saturating_sub(1),
        };
        self.history_index = Some(index);
        self.input.clone_from(&self.history[index]);
        self.caret_to_end = true;
    }

    /// Recalls newer commands again, and finally the empty draft.
    fn history_next(&mut self) {
        let Some(index) = self.history_index else {
            return;
        };
        if index + 1 < self.history.len() {
            self.history_index = Some(index + 1);
            self.input.clone_from(&self.history[index + 1]);
        } else {
            self.history_index = None;
            self.input.clear();
        }
        self.caret_to_end = true;
    }
}

/// Draws the console panel and routes its prompt input to the command bus.
///
/// The panel is built inside its own root [`egui::Ui`] on the background layer,
/// below the application bar, so it can be docked to any edge without fighting
/// the bar for the top strip.
#[allow(clippy::too_many_arguments)]
pub(crate) fn console_panel(
    mut contexts: EguiContexts,
    colors: Res<GuiColors>,
    fonts: Res<FontSettings>,
    language: Res<Language>,
    mut layout: ResMut<ConsoleLayout>,
    mut panel: ResMut<ConsolePanel>,
    sidebar_layout: Res<SidebarLayout>,
    sidebar: Res<SidebarPanel>,
    table_layout: Res<NodeTableLayout>,
    table: Res<NodeTablePanel>,
    beam_table_layout: Res<BeamTableLayout>,
    beam_table: Res<BeamTablePanel>,
    log: Res<CommandLog>,
    mut requests: MessageWriter<CommandRequest>,
    mut redraw: MessageWriter<RequestRedraw>,
    mut capture: ResMut<UiPointerCapture>,
) {
    if !layout.visible || panel.pane == PaneSlot::Hidden {
        panel.shown = false;
        panel.focused = false;
        panel.rect = None;
        return;
    }
    let Ok(ctx) = contexts.ctx_mut() else {
        return;
    };
    let ctx = ctx.clone();
    // The console is drawn at its own size, independent of the menu text.
    let font_size = fonts.console();
    // Only the prompt hint is translated; the log lines are command output and
    // stay English.
    let t = language.translations();

    // The bar owns the top strip and the status bar the bottom one; the console is
    // built in the rest of the window, minus the column the docked tool bar takes.
    // The tool bar and the status bar are drawn before this system, so the rectangle
    // the bar reports is this frame's.
    // The tile workspace owns the rectangle when it is running; only a panel drawn
    // on its own (a headless test, the old dock) computes the strip itself.
    let tiled = panel.pane.is_tiled();
    let strip = match panel.pane {
        PaneSlot::At(rect) => rect,
        _ => {
            let viewport = ctx.viewport_rect();
            let strip = egui::Rect::from_min_max(
                egui::pos2(viewport.min.x, viewport.min.y + bar_height(*fonts)),
                egui::pos2(viewport.max.x, viewport.max.y - status_height(*fonts)),
            );
            let strip = sidebar::clear_of(
                sidebar_layout.side,
                sidebar_layout.visible,
                sidebar.rect(),
                strip,
            );
            // The node table is docked to the left edge, so a docked console gives it room too.
            let strip =
                sidebar::clear_of(SidebarSide::Left, table_layout.visible, table.rect(), strip);
            // ... and so is the beam table, which shares that band.
            sidebar::clear_of(
                SidebarSide::Left,
                beam_table_layout.visible,
                beam_table.rect(),
                strip,
            )
        }
    };
    let dock = layout.dock;
    // A window too small to hold the minimum panel is left to the 3D viewport
    // instead of squeezing a clipped console into it.
    if strip.size_along(dock.axis()) <= CONSOLE_MIN_SIZE && !tiled {
        panel.shown = false;
        panel.rect = None;
        return;
    }
    if tiled && (strip.width() <= 1.0 || strip.height() <= 1.0) {
        panel.shown = false;
        panel.rect = None;
        return;
    }

    let palette = colors.console;
    // The panel id is per dock side: egui remembers the outer rect per id, and a
    // height from a bottom dock would be a nonsensical width for a left dock.
    let panel_id = egui::Id::new(("rfea_console_panel", dock.name()));
    let max_size = (strip.size_along(dock.axis()) * CONSOLE_MAX_FRACTION).max(CONSOLE_MIN_SIZE);

    let mut root = egui::Ui::new(
        ctx.clone(),
        ROOT_UI_ID.into(),
        egui::UiBuilder::new()
            .layer_id(egui::LayerId::background())
            .max_rect(strip),
    );
    // Thin outline, thick grab band: the handle covers the whole band around the
    // outline, which is where the pointer aims anyway. The style is cloned only
    // for this root ui, so no other egui surface inherits it. The edge lights up to
    // the drag edge colour while it is hovered or dragged - the same colour the tool
    // sidedock edge uses.
    let edge = egui::Stroke::new(EDGE_WIDTH, colors.drag_edge);
    let style = root.style_mut();
    style.interaction.resize_grab_radius_side = GRAB_WIDTH;
    style.visuals.widgets.hovered.fg_stroke = edge;
    style.visuals.widgets.active.fg_stroke = edge;

    let mut builder = if tiled {
        // The pane rectangle is the whole panel: a left panel sized to the whole
        // width fills it, and the tile separators own resizing.
        egui::Panel::left(panel_id)
            .exact_size(strip.width())
            .resizable(false)
    } else {
        match dock {
            DockSide::Bottom => egui::Panel::bottom(panel_id),
            DockSide::Top => egui::Panel::top(panel_id),
            DockSide::Left => egui::Panel::left(panel_id),
            DockSide::Right => egui::Panel::right(panel_id),
        }
        .resizable(true)
        .default_size(layout.size)
        .size_range(CONSOLE_MIN_SIZE..=max_size)
    }
    .show_separator_line(false)
    .frame(
        egui::Frame::NONE
            .fill(palette.background)
            .stroke(egui::Stroke::new(EDGE_WIDTH, palette.edge()))
            .inner_margin(INNER_MARGIN),
    );

    if let Some(size) = panel.apply_size.take() {
        // A tiled pane takes its size from the tree, not from the panel request.
        if !tiled {
            builder = builder.exact_size(size);
        }
    }
    if !panel.shown {
        // A console that just opened is ready for typing.
        panel.focus_requested = true;
    }
    // A modal owns the keyboard while it is open, and egui reports it one pass
    // late, which is exactly when the dialog opened from the prompt appears.
    let modal_open = ctx.memory(|memory| memory.top_modal_layer().is_some());

    let response = builder.show(&mut root, |ui| {
        // One style clone for the whole panel; everything below reuses it.
        ui.style_mut().visuals.override_text_color = Some(palette.text);
        ui.visuals_mut().widgets.noninteractive.bg_stroke =
            egui::Stroke::new(EDGE_WIDTH, palette.edge());
        ui.spacing_mut().item_spacing.y = 2.0;

        let log_height = (ui.available_height()
            - (font_size + PROMPT_PADDING)
            - (font_size + SEPARATOR_PADDING))
            .max(0.0);
        egui::ScrollArea::vertical()
            .id_salt(LOG_ID)
            .stick_to_bottom(true)
            .auto_shrink([false, false])
            .max_height(log_height)
            .show(ui, |ui| {
                for line in log.lines() {
                    let color = match line.kind {
                        LogKind::Error => ERROR_COLOR,
                        LogKind::Input => palette.edge(),
                        LogKind::Output | LogKind::Info => palette.text,
                    };
                    let text = format!("{}{}", line.kind.prefix(), line.text);
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(text)
                                .font(monospace(font_size))
                                .color(color),
                        )
                        .selectable(true),
                    );
                }
            });

        ui.separator();

        // History navigation runs before the widget, so a recalled line is laid
        // out in this same frame with the caret at its end.
        if panel.focused {
            let (previous, next) = ui.input(|input| {
                (
                    input.key_pressed(egui::Key::ArrowUp),
                    input.key_pressed(egui::Key::ArrowDown),
                )
            });
            if previous {
                panel.history_previous();
            }
            if next {
                panel.history_next();
            }
        }

        let response = ui.add(
            egui::TextEdit::singleline(&mut panel.input)
                .id(PROMPT_ID.into())
                .font(monospace(font_size))
                .frame(egui::Frame::NONE)
                .margin(egui::Margin::ZERO)
                .prefix("> ")
                .hint_text(t.console_hint)
                .desired_width(f32::INFINITY),
        );

        if modal_open {
            // Typing must never reach the prompt hidden behind a dialog; the
            // request is kept, so the prompt takes focus back once it closes.
            if response.has_focus() {
                response.surrender_focus();
                panel.focus_requested = true;
            }
        } else if std::mem::take(&mut panel.focus_requested) {
            response.request_focus();
        }
        if panel.caret_to_end {
            panel.caret_to_end = false;
            move_caret_to_end(ui.ctx(), response.id, panel.input.chars().count());
        }

        // `Esc` hands the keyboard back to the viewport.
        if response.has_focus() && ui.input(|input| input.key_pressed(egui::Key::Escape)) {
            response.surrender_focus();
        }

        // `singleline` gives up focus when Enter is pressed, which is the signal
        // to run what was typed.
        let submitted =
            response.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
        panel.focused = response.has_focus();
        if !submitted {
            return None;
        }

        let line = panel.input.trim().to_owned();
        panel.input.clear();
        panel.caret_to_end = true;
        if line.is_empty() {
            return None;
        }
        panel.remember(&line);
        // A console stays focused after running a line, like a terminal.
        panel.focus_requested = true;
        Some(line)
    });

    if let Some(line) = response.inner {
        requests.write(CommandRequest::new(line));
    }

    // Mirror the size the user dragged back into the layout, so a later
    // `console size` command and a redock both start from the real value.
    //
    // Only a gesture writes it: `Panel::default_size` is laid out a frame margin
    // (~11 points) larger than the rect `show` reports, so mirroring the measured
    // size on every pass would shrink the panel by that margin per frame - and
    // the size is persisted, which would make the shrinkage permanent.
    let outer = response.response.rect;
    // The panel keeps its own thickness in step while the user drags a tile
    // separator: the pane is taller or wider than it is thick, so the short side is
    // the console's thickness whatever edge the tile ended up on.
    let actual = outer.width().min(outer.height());
    let dragging = ctx.input(|input| input.pointer.any_down());
    if dragging && (layout.size - actual).abs() > 0.5 {
        layout.size = actual;
        redraw.write(RequestRedraw);
    }

    // Publish the hit test so the viewport ignores pointers that sit on the
    // console - otherwise the wheel that scrolls the log would zoom the camera.
    let hovered = ctx
        .input(|input| input.pointer.hover_pos())
        .is_some_and(|pos| outer.contains(pos));
    capture.capture(hovered);

    panel.shown = true;
    panel.rect = Some(outer);
}

/// Puts the prompt caret at the end of its text, after a history recall.
fn move_caret_to_end(ctx: &egui::Context, id: egui::Id, chars: usize) {
    let Some(mut state) = egui::TextEdit::load_state(ctx, id) else {
        return;
    };
    state
        .cursor
        .set_char_range(Some(egui::text::CCursorRange::one(
            egui::text::CCursor::new(chars),
        )));
    egui::TextEdit::store_state(ctx, id, state);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history_recalls_the_newest_line_first() {
        let mut panel = ConsolePanel::default();
        panel.remember("one");
        panel.remember("two");

        panel.history_previous();
        assert_eq!(panel.input, "two");
        panel.history_previous();
        assert_eq!(panel.input, "one");
        // The oldest line stays put instead of wrapping around.
        panel.history_previous();
        assert_eq!(panel.input, "one");

        panel.history_next();
        assert_eq!(panel.input, "two");
        panel.history_next();
        assert_eq!(panel.input, "");
        // Past the newest line the empty draft stays.
        panel.history_next();
        assert_eq!(panel.input, "");
    }

    #[test]
    fn history_does_nothing_while_it_is_empty() {
        let mut panel = ConsolePanel::default();
        panel.history_previous();
        panel.history_next();
        assert_eq!(panel.input, "");
        assert_eq!(panel.history_index, None);
    }

    #[test]
    fn history_ignores_repeated_lines_and_keeps_its_capacity() {
        let mut panel = ConsolePanel::default();
        panel.remember("same");
        panel.remember("same");
        assert_eq!(panel.history.len(), 1);

        for index in 0..HISTORY_CAPACITY + 5 {
            panel.remember(&index.to_string());
        }
        assert_eq!(panel.history.len(), HISTORY_CAPACITY);
        assert_eq!(panel.history.first().map(String::as_str), Some("5"));
    }

    #[test]
    fn submitting_a_line_forgets_the_history_position() {
        let mut panel = ConsolePanel::default();
        panel.remember("older");
        panel.remember("newer");
        panel.history_previous();
        assert_eq!(panel.history_index, Some(1));

        panel.remember("fresh");
        assert_eq!(panel.history_index, None);
        // The prompt buffer is cleared by the widget on submit, not by the history.
        assert_eq!(panel.input, "newer");
    }

    #[test]
    fn requests_are_one_shot() {
        let mut panel = ConsolePanel::default();
        panel.request_focus();
        panel.request_size(240.0);
        assert!(panel.focus_requested);
        assert_eq!(panel.apply_size, Some(240.0));
    }
}
