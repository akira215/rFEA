//! The properties panel: the three sheets of the model as the tabs of one pane.
//!
//! The panel is one pane of the tiled workspace - stacked **under the tool sidedock** by
//! default. Its **tab strip** - `Nodes`, `Beams`, `Groups` - picks which sheet the body holds,
//! and the sheet draws itself into the rectangle this panel publishes ([`PropertiesPanel`]):
//! the node table, the beam table or the group table, never more than one.
//!
//! The sheets have **no switch of their own**: `properties show|hide` is the only way a
//! panel is put down or brought back, while `properties tab <nodes|beams|groups>`, the tabs
//! themselves, the `Nodes`/`Beams` icons of the tool sidedock and arming the beam tool all
//! pick the list. Every control queues the line the user could have typed, so the console
//! records a tab click like any other action.

use bevy::prelude::*;
use bevy_egui::{EguiContexts, egui};

use super::chrome;
use super::tiles::PaneSlot;
use crate::app::input::UiPointerCapture;
use crate::app::settings::{FontSettings, GuiColors, PropertiesLayout, PropertiesTab};
use crate::command::CommandRequest;
use crate::i18n::Language;

/// Id of the root ui the tab strip is drawn in.
const ROOT_UI_ID: &str = "rfea_properties_root";

/// Vertical space a tab adds above and below its label, in egui points.
const TAB_MARGIN: f32 = 6.0;

/// Space between two tabs, in egui points.
const TAB_GAP: f32 = 2.0;

/// Corner radius of a tab, matching the workspace's own tabs.
const TAB_RADIUS: u8 = 4;

/// The properties panel: where the pane is, where the open sheet draws, and the width a
/// command asked for.
#[derive(Resource, Default)]
pub(crate) struct PropertiesPanel {
    /// The pane rectangle the tile tree gave this panel.
    pub(crate) pane: PaneSlot,
    /// The rectangle the open sheet draws into - the pane minus its tab strip.
    pub(crate) sheet: PaneSlot,
    /// The rectangle the panel took in the last pass.
    pub(crate) rect: Option<egui::Rect>,
    /// A width a command asked for, applied by the sheet on its next pass.
    pub(crate) apply_width: Option<f32>,
}

impl PropertiesPanel {
    /// Asks the panel for `points` of width on its next pass.
    pub(crate) fn request_width(&mut self, points: f32) {
        self.apply_width = Some(points);
    }

    /// The rectangle the panel took in the last pass.
    pub(crate) fn rect(&self) -> Option<egui::Rect> {
        self.rect
    }
}

/// Draws the tab strip at the top of `area` and returns the rectangle the open sheet draws
/// into.
///
/// The tabs are the only controls: a click queues `properties tab <name>`, the line that
/// picks the sheet, so the console records it like any other action.
fn draw_properties_strip(
    ctx: &egui::Context,
    area: egui::Rect,
    layout: PropertiesLayout,
    colors: GuiColors,
    fonts: FontSettings,
    t: &crate::i18n::Translations,
    commands: &mut Vec<String>,
) -> egui::Rect {
    let strip_height = fonts.menu() + 2.0 * TAB_MARGIN;
    let strip =
        egui::Rect::from_min_max(area.min, egui::pos2(area.max.x, area.min.y + strip_height));
    let body =
        egui::Rect::from_min_max(egui::pos2(area.min.x, area.min.y + strip_height), area.max);

    let root = egui::Ui::new(
        ctx.clone(),
        ROOT_UI_ID.into(),
        egui::UiBuilder::new()
            .layer_id(egui::LayerId::background())
            .max_rect(strip),
    );
    // The strip sits on the frame surface, like the workspace's own tab bar above it.
    root.painter()
        .rect_filled(strip, 0.0, colors.background_frame);
    let font = egui::FontId::proportional(fonts.menu());
    let mut x = strip.min.x + TAB_GAP;
    for tab in PropertiesTab::ALL {
        let active = layout.tab == tab;
        let galley = root.painter().layout_no_wrap(
            t.properties_tab(tab).to_owned(),
            font.clone(),
            chrome::foregrounds(colors.background_frame).idle,
        );
        let width = galley.size().x + 2.0 * TAB_MARGIN;
        let rect =
            egui::Rect::from_min_size(egui::pos2(x, strip.min.y), egui::vec2(width, strip_height));
        let response = root
            .interact(
                rect,
                egui::Id::new(("rfea_properties_tab", tab.name())),
                egui::Sense::click(),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        let fill = chrome::tab_fill(active, response.hovered(), colors);
        root.painter()
            .rect_filled(rect, chrome::tab_rounding(active, TAB_RADIUS), fill);
        // The label is lettered in the colour of the tab it sits on, so it reads on the
        // open (dialog) tab as well as on a closed (frame) one - a light surface letters
        // itself dark.
        let color = chrome::foregrounds(fill).strong;
        let galley =
            root.painter()
                .layout_no_wrap(t.properties_tab(tab).to_owned(), font.clone(), color);
        let at = rect.center() - galley.size() * 0.5;
        root.painter().galley(at, galley, color);
        if response.clicked() {
            commands.push(format!("properties tab {}", tab.name()));
        }
        x += width + TAB_GAP;
    }

    body
}

/// Draws the tab strip and publishes the body the open sheet draws into.
///
/// Runs before the two sheets in the egui pass: the strip decides the body rectangle, the
/// sheet then fills it. A panel drawn without a tree (the headless sheet tests) has no
/// strip - the sheet keeps its own docked layout.
#[allow(clippy::too_many_arguments)]
pub(crate) fn properties_panel(
    mut contexts: EguiContexts,
    colors: Res<GuiColors>,
    fonts: Res<FontSettings>,
    language: Res<Language>,
    layout: Res<PropertiesLayout>,
    mut panel: ResMut<PropertiesPanel>,
    mut requests: MessageWriter<CommandRequest>,
    mut capture: ResMut<UiPointerCapture>,
) {
    if !layout.visible || panel.pane == PaneSlot::Hidden {
        panel.rect = None;
        panel.sheet = PaneSlot::Hidden;
        return;
    }
    let PaneSlot::At(area) = panel.pane else {
        // A panel drawn on its own: the sheet keeps its own dock, and there is no strip.
        panel.rect = None;
        panel.sheet = PaneSlot::Unmanaged;
        return;
    };
    let Ok(ctx) = contexts.ctx_mut() else {
        return;
    };
    let ctx = ctx.clone();

    let mut commands = Vec::new();
    let body = draw_properties_strip(
        &ctx,
        area,
        *layout,
        *colors,
        *fonts,
        language.translations(),
        &mut commands,
    );
    for line in commands {
        requests.write(CommandRequest::new(line));
    }

    // The panel sits on top of the 3D viewport, so the camera must not react to pointers
    // that land on it.
    let hovered = ctx
        .input(|input| input.pointer.hover_pos())
        .is_some_and(|pos| area.contains(pos));
    capture.capture(hovered);

    panel.sheet = PaneSlot::At(body);
    panel.rect = Some(area);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::Language;

    /// The pane the strip is drawn in by the tests.
    fn pane() -> egui::Rect {
        egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(320.0, 400.0))
    }

    /// A pointer button event at `pos`.
    fn click_at(pos: egui::Pos2, pressed: bool) -> egui::Event {
        egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::default(),
        }
    }

    /// What one headless pass of the strip painted and queued.
    struct Pass {
        /// Every caption painted, with where it was painted and its colour.
        captions: Vec<(String, egui::Pos2, egui::Color32)>,
        /// The lines the strip queued.
        commands: Vec<String>,
        /// The rectangle the open sheet draws into.
        body: egui::Rect,
        /// Every filled rect, with its colour.
        fills: Vec<(egui::Color32, egui::Rect)>,
    }

    /// One headless frame of the strip with the default colours.
    fn frame(ctx: &egui::Context, layout: PropertiesLayout, events: Vec<egui::Event>) -> Pass {
        frame_with(ctx, layout, GuiColors::default(), events)
    }

    /// One headless frame of the strip with `colors`.
    fn frame_with(
        ctx: &egui::Context,
        layout: PropertiesLayout,
        colors: GuiColors,
        events: Vec<egui::Event>,
    ) -> Pass {
        let input = egui::RawInput {
            screen_rect: Some(pane()),
            events,
            ..Default::default()
        };
        let t = Language::English.translations();
        let mut commands = Vec::new();
        let mut body = egui::Rect::NOTHING;
        let mut output = ctx.run_ui(input, |ui| {
            body = draw_properties_strip(
                ui.ctx(),
                pane(),
                layout,
                colors,
                FontSettings::default(),
                t,
                &mut commands,
            );
        });
        let mut captions = Vec::new();
        let mut fills = Vec::new();
        for shape in &output.shapes {
            match &shape.shape {
                egui::Shape::Text(text) => captions.push((
                    text.galley.text().to_owned(),
                    text.pos + text.galley.size() * 0.5,
                    text.fallback_color,
                )),
                egui::Shape::Rect(rect) => fills.push((rect.fill, rect.rect)),
                _ => {}
            }
        }
        output.textures_delta.clear();
        Pass {
            captions,
            commands,
            body,
            fills,
        }
    }

    #[test]
    fn the_strip_lists_the_materials_tab_inside_the_default_pane_width() {
        // Five tabs at the default pane width: the last one must sit inside the pane, not be
        // clipped away behind its right edge.
        let ctx = egui::Context::default();
        let pass = frame(&ctx, PropertiesLayout::default(), Vec::new());
        let t = Language::English.translations();
        let (_, centre, _) = pass
            .captions
            .iter()
            .find(|(text, _, _)| text == t.properties_tab(PropertiesTab::Materials))
            .expect("the `Materials` tab is painted");
        assert!(
            centre.x < pane().max.x - 4.0,
            "the `Materials` tab is clipped: {centre:?} in {:?}",
            pane()
        );
    }

    #[test]
    fn the_strip_lists_both_sheets_and_leaves_the_body_below_it() {
        let ctx = egui::Context::default();
        let pass = frame(&ctx, PropertiesLayout::default(), Vec::new());
        let t = Language::English.translations();
        for tab in PropertiesTab::ALL {
            assert!(
                pass.captions
                    .iter()
                    .any(|(text, _, _)| text == t.properties_tab(tab)),
                "the `{}` tab is not painted: {:?}",
                tab.name(),
                pass.captions
            );
        }
        // The sheet gets the pane minus the strip, and drawing alone queues nothing.
        assert!(
            pass.body.min.y > pane().min.y,
            "the strip is above the body"
        );
        assert_eq!(pass.body.min.x, pane().min.x);
        assert_eq!(pass.body.max, pane().max);
        assert!(pass.commands.is_empty(), "{:?}", pass.commands);
    }

    #[test]
    fn the_strip_is_a_tab_bar_on_the_frame_colour() {
        let ctx = egui::Context::default();
        let colors = GuiColors::default();
        let pass = frame(&ctx, PropertiesLayout::default(), Vec::new());

        // The strip is the workspace's own tab bar idiom: one frame-coloured rect across
        // the whole pane, the way the tab bar above it is drawn.
        let strip = egui::Rect::from_min_max(pane().min, egui::pos2(pane().max.x, pass.body.min.y));
        assert!(
            pass.fills
                .iter()
                .any(|(fill, rect)| *fill == colors.background_frame
                    && rect.min == strip.min
                    && rect.max == strip.max),
            "the strip is not on the frame colour: {:?}",
            pass.fills
        );
        // The open sheet (`Nodes` by default) is a dialog-coloured tab on that bar, and
        // the closed one stays frame coloured - both narrower than the pane.
        assert!(
            pass.fills
                .iter()
                .any(|(fill, rect)| *fill == colors.background_dialog
                    && rect.width() < pane().width() / 2.0),
            "the open tab is not a dialog-coloured tab: {:?}",
            pass.fills
        );
        assert!(
            pass.fills
                .iter()
                .filter(|(fill, rect)| *fill == colors.background_frame
                    && rect.width() < pane().width() / 2.0)
                .count()
                >= 1,
            "the closed tab is not a frame-coloured tab: {:?}",
            pass.fills
        );
    }

    #[test]
    fn a_tab_label_is_lettered_in_the_colour_of_its_tab() {
        let ctx = egui::Context::default();
        // A light dialog surface: the open tab must letter itself dark, the closed one
        // (on the dark frame) light - the label takes the colour of the tab it sits on.
        let colors = GuiColors {
            background_dialog: egui::Color32::from_gray(0xE0),
            ..GuiColors::default()
        };
        let pass = frame_with(&ctx, PropertiesLayout::default(), colors, Vec::new());
        let t = Language::English.translations();
        let colour = |text: &str| {
            pass.captions
                .iter()
                .find(|(painted, _, _)| painted == text)
                .map(|(_, _, colour)| *colour)
                .unwrap_or_else(|| panic!("`{text}` is not painted: {:?}", pass.captions))
        };
        let open = colour(t.properties_tab(PropertiesTab::Nodes));
        let closed = colour(t.properties_tab(PropertiesTab::Beams));
        assert_eq!(
            open,
            chrome::foregrounds(colors.background_dialog).strong,
            "the open tab's label does not follow its tab"
        );
        assert_eq!(
            closed,
            chrome::foregrounds(colors.background_frame).strong,
            "the closed tab's label does not follow its tab"
        );
        assert_ne!(open, closed, "a light tab letters itself dark");
    }

    #[test]
    fn a_click_on_a_tab_queues_the_line_that_picks_it() {
        let ctx = egui::Context::default();
        let layout = PropertiesLayout::default();
        // Where the sheets are painted, read back from the strip's own pass.
        let pass = frame(&ctx, layout, Vec::new());
        let t = Language::English.translations();
        let at = |text: &str| {
            pass.captions
                .iter()
                .find(|(painted, _, _)| painted == text)
                .map(|(_, center, _)| *center)
                .unwrap_or_else(|| panic!("`{text}` is not painted: {:?}", pass.captions))
        };

        // A press and a release on the `Beams` tab; egui resolves the click while the
        // pointer is down and on the frame the release lands.
        let beams = at(t.properties_tab(PropertiesTab::Beams));
        let mut commands = Vec::new();
        for events in [
            vec![egui::Event::PointerMoved(beams)],
            vec![click_at(beams, true)],
            vec![click_at(beams, false)],
            Vec::new(),
        ] {
            commands.extend(frame(&ctx, layout, events).commands);
        }
        assert_eq!(commands, ["properties tab beams"]);
    }

    #[test]
    fn a_panel_without_a_pane_keeps_the_sheet_on_its_own_dock() {
        let panel = PropertiesPanel::default();
        assert_eq!(panel.pane, PaneSlot::Unmanaged);
        assert_eq!(panel.sheet, PaneSlot::Unmanaged);
        assert_eq!(panel.rect(), None);
    }
}
