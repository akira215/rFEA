//! The node context menu: right-clicking the 3D view while nodes are selected.
//!
//! The menu is a widget and decides nothing: its items queue the commands the user could
//! have typed - one `model node delete <id>` per selected node, or `model node move`, which
//! opens the dialog that moves the whole selection. A right-click and a typed line are
//! therefore the same action, and the console records both the same way.
//!
//! It is drawn with the contextual-menu look (`MenuSettings`), like the gizmo's menu, and it
//! goes away with its own item, with `Esc`, with a click outside it, or when the selection
//! empties - a deleted node prunes it.

use bevy::prelude::*;
use bevy::window::RequestRedraw;
use bevy_egui::{EguiContexts, egui};

use super::gizmo::context_menu_style;
use crate::app::input::UiPointerCapture;
use crate::app::settings::MenuSettings;
use crate::command::CommandRequest;
use crate::i18n::{Language, Translations};
use crate::viewport::NodeSelection;

/// Id of the area the menu is drawn in.
const MENU_ID: &str = "rfea_node_menu";

/// What one item of the node menu does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NodeMenuAction {
    /// Deletes every selected node, one command each.
    Delete,
    /// Opens the dialog that moves the selection.
    Move,
}

impl NodeMenuAction {
    /// Every item, in the order the menu draws them.
    const ALL: [Self; 2] = [Self::Delete, Self::Move];

    /// The translated name of the item.
    fn label(self, t: &Translations) -> &'static str {
        match self {
            Self::Delete => t.menu_node_delete,
            Self::Move => t.menu_node_move,
        }
    }

    /// The lines this item queues for `selection`.
    ///
    /// A deletion is one line per node - `undo` then steps through the selection one node at
    /// a time, exactly like a fill in the node table - while `Move` is the one line that
    /// opens the dialog.
    fn commands(self, selection: &NodeSelection) -> Vec<String> {
        match self {
            Self::Delete => selection
                .iter()
                .map(|id| format!("model node delete {id}"))
                .collect(),
            Self::Move => vec!["model node move".to_owned()],
        }
    }
}

/// Where the node menu is open, if anywhere.
#[derive(Resource, Debug, Default)]
pub(crate) struct NodeMenu {
    /// Position the menu was opened at; `None` while it is closed.
    open_at: Option<egui::Pos2>,
}

impl NodeMenu {
    /// Whether the menu is on screen.
    pub(crate) fn is_open(&self) -> bool {
        self.open_at.is_some()
    }

    /// Opens the menu at `position`.
    fn open(&mut self, position: egui::Pos2) {
        self.open_at = Some(position);
    }

    /// Puts the menu away.
    fn close(&mut self) {
        self.open_at = None;
    }
}

/// Where a right-click opens the menu, if it does.
///
/// It needs a pointer and a click of the secondary button, on a view the UI does not already
/// own: a panel, a dialog and the orientation gizmo all answer their own right-clicks.
fn opening_click(
    pointer: Option<egui::Pos2>,
    modal_open: bool,
    over_ui: bool,
    secondary_clicked: bool,
) -> Option<egui::Pos2> {
    pointer.filter(|_| secondary_clicked && !modal_open && !over_ui)
}

/// Draws the node menu and turns a right-click into it.
#[allow(clippy::too_many_arguments)]
pub(crate) fn node_menu(
    mut contexts: EguiContexts,
    settings: Res<MenuSettings>,
    language: Res<Language>,
    selection: Res<NodeSelection>,
    mut menu: ResMut<NodeMenu>,
    mut capture: ResMut<UiPointerCapture>,
    mut requests: MessageWriter<CommandRequest>,
    mut redraw: MessageWriter<RequestRedraw>,
) {
    let Ok(ctx) = contexts.ctx_mut() else {
        return;
    };
    let t = language.translations();

    // Nothing selected: there is nothing for the menu to act on, so it goes away.
    if selection.is_empty() {
        if menu.is_open() {
            menu.close();
            redraw.write(RequestRedraw);
        }
        return;
    }

    let modal_open = ctx.memory(|memory| memory.top_modal_layer().is_some());
    let pointer = ctx.input(|input| input.pointer.latest_pos());
    let clicked = ctx.input(|input| input.pointer.any_click());
    let pressed = ctx.input(|input| input.pointer.secondary_clicked());
    if let Some(position) = opening_click(pointer, modal_open, capture.over_ui(), pressed) {
        menu.open(position);
        redraw.write(RequestRedraw);
    }
    let Some(position) = menu.open_at else {
        return;
    };

    let (chosen, rect) = draw_menu(ctx, position, t, *settings);
    let over_menu = pointer.is_some_and(|pos| rect.contains(pos));

    // `Esc`, or a click outside the menu, puts it away without doing anything.
    let dismissed =
        ctx.input(|input| input.key_pressed(egui::Key::Escape)) || (clicked && !over_menu);
    if dismissed {
        menu.close();
        redraw.write(RequestRedraw);
    }
    if let Some(action) = chosen {
        for line in action.commands(&selection) {
            requests.write(CommandRequest::new(line));
        }
        menu.close();
        redraw.write(RequestRedraw);
    }

    // The 3D view must not act on a pointer that sits on the menu.
    capture.capture(over_menu);
}

/// Draws the menu at `position`, and returns the item that was clicked with the rectangle it
/// took.
///
/// egui builds a popup's frame and widgets from the **global** style, so the user's
/// contextual-menu look is swapped in for this pass and restored right after: no other egui
/// surface ever sees it.
fn draw_menu(
    ctx: &egui::Context,
    position: egui::Pos2,
    t: &Translations,
    settings: MenuSettings,
) -> (Option<NodeMenuAction>, egui::Rect) {
    let previous = ctx.global_style();
    let theme = ctx.theme();
    ctx.set_style_of(theme, context_menu_style(&previous, settings));

    let mut chosen = None;
    let response = egui::Area::new(egui::Id::new(MENU_ID))
        .order(egui::Order::Foreground)
        .fixed_pos(position)
        .show(ctx, |ui| {
            egui::Frame::menu(ui.style()).show(ui, |ui| {
                for action in NodeMenuAction::ALL {
                    if ui.button(action.label(t)).clicked() {
                        chosen = Some(action);
                    }
                }
            });
        });

    ctx.set_style_of(theme, previous);
    (chosen, response.response.rect)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::NodeId;

    /// The viewport a headless pass draws into.
    const SCREEN: egui::Rect = egui::Rect {
        min: egui::Pos2 { x: 0.0, y: 0.0 },
        max: egui::Pos2 { x: 800.0, y: 600.0 },
    };

    /// A selection of the given node ids.
    fn selected(ids: &[u64]) -> NodeSelection {
        let mut selection = NodeSelection::default();
        selection.replace(ids.iter().copied().map(NodeId::new).collect());
        selection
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

    /// A headless pass of the menu: the item it returned, its rect, and the text it painted
    /// with where each line starts.
    fn pass(
        ctx: &egui::Context,
        events: Vec<egui::Event>,
        t: &Translations,
    ) -> (
        Option<NodeMenuAction>,
        egui::Rect,
        Vec<(String, egui::Pos2)>,
    ) {
        let input = egui::RawInput {
            screen_rect: Some(SCREEN),
            events,
            ..Default::default()
        };
        let mut hit = None;
        let mut rect = egui::Rect::NOTHING;
        let mut output = ctx.run_ui(input, |ui| {
            let (chosen, area) = draw_menu(
                ui.ctx(),
                egui::pos2(100.0, 100.0),
                t,
                MenuSettings::default(),
            );
            hit = chosen;
            rect = area;
        });
        // The delta belongs to a renderer this test does not have.
        output.textures_delta.clear();
        let lines = output
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text) => Some((text.galley.text().to_owned(), text.pos)),
                _ => None,
            })
            .collect();
        (hit, rect, lines)
    }

    #[test]
    fn delete_queues_one_line_per_selected_node_and_move_the_dialog() {
        let selection = selected(&[3, 1]);
        assert_eq!(
            NodeMenuAction::Delete.commands(&selection),
            ["model node delete 1", "model node delete 3"]
        );
        // The move is the one line that opens the dialog of the selection.
        assert_eq!(
            NodeMenuAction::Move.commands(&selection),
            ["model node move"]
        );
        // Nothing selected: nothing to queue.
        assert!(
            NodeMenuAction::Delete
                .commands(&NodeSelection::default())
                .is_empty()
        );
    }

    #[test]
    fn every_item_is_named_in_every_language() {
        for action in NodeMenuAction::ALL {
            for language in Language::ALL {
                let label = action.label(language.translations());
                assert!(!label.is_empty(), "{action:?} has no name in {language:?}");
            }
        }
        // The two items are told apart, in every language.
        for language in Language::ALL {
            let t = language.translations();
            assert_ne!(t.menu_node_delete, t.menu_node_move, "{language:?}");
        }
    }

    #[test]
    fn a_right_click_opens_the_menu_only_over_a_free_view() {
        let at = egui::pos2(40.0, 50.0);
        assert_eq!(opening_click(Some(at), false, false, true), Some(at));
        // An ordinary click - or no pointer at all - opens nothing.
        assert_eq!(opening_click(Some(at), false, false, false), None);
        assert_eq!(opening_click(None, false, false, true), None);
        // A dialog, or a panel or the gizmo under the pointer, owns its own right-click.
        assert_eq!(opening_click(Some(at), true, false, true), None);
        assert_eq!(opening_click(Some(at), false, true, true), None);
    }

    #[test]
    fn the_menu_lists_delete_above_move_and_a_click_queues_that_item() {
        let ctx = egui::Context::default();
        let t = Language::English.translations();

        // A brand-new area is painted from the second pass on, and egui hit-tests against
        // the previous pass, so both need a warm-up frame before anything can be read or
        // clicked.
        let (chosen, _, _) = pass(&ctx, Vec::new(), t);
        assert_eq!(chosen, None);
        let (_, rect, lines) = pass(&ctx, Vec::new(), t);
        assert_eq!(chosen, None);
        let delete_at = lines
            .iter()
            .find(|(text, _)| text == t.menu_node_delete)
            .unwrap_or_else(|| panic!("no `Delete` item in {lines:?}"))
            .1;
        let move_at = lines
            .iter()
            .find(|(text, _)| text == t.menu_node_move)
            .unwrap_or_else(|| panic!("no `Move` item in {lines:?}"))
            .1;
        assert!(delete_at.y < move_at.y, "Delete is not above Move");
        // Both items sit inside the box the menu painted.
        assert!(
            rect.contains(delete_at) && rect.contains(move_at),
            "an item is painted outside the menu: {rect:?}"
        );

        // A click on `Delete` reports that item ...
        let at = delete_at + egui::vec2(4.0, 4.0);
        pass(&ctx, vec![egui::Event::PointerMoved(at)], t);
        pass(&ctx, vec![button(at, true)], t);
        assert_eq!(
            pass(&ctx, vec![button(at, false)], t).0,
            Some(NodeMenuAction::Delete)
        );

        // ... and a click on `Move` reports the other one.
        let at = move_at + egui::vec2(4.0, 4.0);
        pass(&ctx, vec![egui::Event::PointerMoved(at)], t);
        pass(&ctx, vec![button(at, true)], t);
        assert_eq!(
            pass(&ctx, vec![button(at, false)], t).0,
            Some(NodeMenuAction::Move)
        );
    }

    #[test]
    fn the_menu_opens_and_closes_on_its_state() {
        let mut menu = NodeMenu::default();
        assert!(!menu.is_open());

        menu.open(egui::pos2(12.0, 34.0));
        assert!(menu.is_open());
        assert_eq!(menu.open_at, Some(egui::pos2(12.0, 34.0)));

        menu.close();
        assert!(!menu.is_open());
        assert_eq!(menu.open_at, None);
    }
}
