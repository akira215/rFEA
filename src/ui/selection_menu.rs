//! The selection context menu: right-clicking the 3D view while something is selected.
//!
//! The menu is a widget and decides nothing: its items queue the commands the user could
//! have typed, so a right-click and a typed line are the same action and the console
//! records both the same way.
//!
//! It has **three shapes**, taken from what the selection holds:
//!
//! - nodes only: `Delete` and `Move…`;
//! - beams only: `Delete` and `Orientation…`;
//! - nodes and beams together: the multiple-selection menu - `Delete` and `Move…`, since a
//!   move is a move of the nodes the beams hang from.
//!
//! It is drawn with the contextual-menu look (`MenuSettings`), like the gizmo's menu, and it
//! goes away with its own item, with `Esc`, with a click outside it, or when the selection
//! empties - a deleted object prunes it.

use bevy::prelude::*;
use bevy::window::RequestRedraw;
use bevy_egui::{EguiContexts, egui};

use super::gizmo::context_menu_style;
use crate::app::input::UiPointerCapture;
use crate::app::settings::MenuSettings;
use crate::command::CommandRequest;
use crate::i18n::{Language, Translations};
use crate::viewport::Selection;

/// Id of the area the menu is drawn in.
const MENU_ID: &str = "rfea_selection_menu";

/// What the selection holds, and therefore which menu it gets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MenuKind {
    /// Only nodes are selected.
    Nodes,
    /// Only beams are selected.
    Beams,
    /// Both kinds are selected: the multiple-selection menu.
    Mixed,
}

impl MenuKind {
    /// The menu `selection` asks for, or `None` while nothing is selected.
    pub(crate) fn of(selection: &Selection) -> Option<Self> {
        match (selection.node_count() > 0, selection.beam_count() > 0) {
            (false, false) => None,
            (true, false) => Some(Self::Nodes),
            (false, true) => Some(Self::Beams),
            (true, true) => Some(Self::Mixed),
        }
    }

    /// The items this menu offers, in the order it draws them.
    fn items(self) -> &'static [MenuItem] {
        match self {
            Self::Nodes => &[MenuItem::Delete, MenuItem::Move],
            Self::Beams => &[MenuItem::Delete, MenuItem::Orientation],
            Self::Mixed => &[MenuItem::Delete, MenuItem::Move],
        }
    }
}

/// What one item of the menu does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MenuItem {
    /// Deletes every selected object, one command each.
    Delete,
    /// Opens the dialog that moves the selected nodes.
    Move,
    /// Opens the dialog that turns the selected beams.
    Orientation,
}

impl MenuItem {
    /// The translated name of the item.
    fn label(self, t: &Translations) -> &'static str {
        match self {
            Self::Delete => t.menu_node_delete,
            Self::Move => t.menu_node_move,
            Self::Orientation => t.menu_beam_orientation,
        }
    }

    /// The lines this item queues for `selection`.
    ///
    /// A deletion is one line per object - `undo` then steps through the selection one
    /// object at a time - and the **beams go first**: deleting a node takes its beams with
    /// it, so a beam deleted after its node would name a beam the model no longer holds.
    /// `Move…` and `Orientation…` are the one line each that opens their dialog.
    fn commands(self, selection: &Selection) -> Vec<String> {
        match self {
            Self::Delete => selection
                .iter_beams()
                .map(|id| format!("model beam delete {id}"))
                .chain(
                    selection
                        .iter_nodes()
                        .map(|id| format!("model node delete {id}")),
                )
                .collect(),
            Self::Move => vec!["model node move".to_owned()],
            Self::Orientation => vec!["model beam orientation".to_owned()],
        }
    }
}

/// Where the menu is open, if anywhere.
#[derive(Resource, Debug, Default)]
pub(crate) struct SelectionMenu {
    /// Position the menu was opened at; `None` while it is closed.
    open_at: Option<egui::Pos2>,
}

impl SelectionMenu {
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

/// Draws the selection menu and turns a right-click into it.
#[allow(clippy::too_many_arguments)]
pub(crate) fn selection_menu(
    mut contexts: EguiContexts,
    settings: Res<MenuSettings>,
    language: Res<Language>,
    selection: Res<Selection>,
    mut menu: ResMut<SelectionMenu>,
    mut capture: ResMut<UiPointerCapture>,
    mut requests: MessageWriter<CommandRequest>,
    mut redraw: MessageWriter<RequestRedraw>,
) {
    let Ok(ctx) = contexts.ctx_mut() else {
        return;
    };
    let t = language.translations();

    // Nothing selected: there is nothing for the menu to act on, so it goes away.
    let Some(kind) = MenuKind::of(&selection) else {
        if menu.is_open() {
            menu.close();
            redraw.write(RequestRedraw);
        }
        return;
    };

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

    let (chosen, rect) = draw_menu(ctx, position, kind, t, *settings);
    let over_menu = pointer.is_some_and(|pos| rect.contains(pos));

    // `Esc`, or a click outside the menu, puts it away without doing anything.
    let dismissed =
        ctx.input(|input| input.key_pressed(egui::Key::Escape)) || (clicked && !over_menu);
    if dismissed {
        menu.close();
        redraw.write(RequestRedraw);
    }
    if let Some(item) = chosen {
        for line in item.commands(&selection) {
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
    kind: MenuKind,
    t: &Translations,
    settings: MenuSettings,
) -> (Option<MenuItem>, egui::Rect) {
    let previous = ctx.global_style();
    let theme = ctx.theme();
    ctx.set_style_of(theme, context_menu_style(&previous, settings));

    let mut chosen = None;
    let response = egui::Area::new(egui::Id::new(MENU_ID))
        .order(egui::Order::Foreground)
        .fixed_pos(position)
        .show(ctx, |ui| {
            egui::Frame::menu(ui.style()).show(ui, |ui| {
                for item in kind.items() {
                    if ui.button(item.label(t)).clicked() {
                        chosen = Some(*item);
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
    use crate::model::{BeamId, NodeId};

    /// A selection of the given objects.
    fn selected(nodes: &[u64], beams: &[u64]) -> Selection {
        let mut selection = Selection::default();
        selection.replace(
            nodes.iter().copied().map(NodeId::new).collect(),
            beams.iter().copied().map(BeamId::new).collect(),
        );
        selection
    }

    #[test]
    fn the_menu_follows_what_the_selection_holds() {
        assert_eq!(MenuKind::of(&Selection::default()), None);
        assert_eq!(MenuKind::of(&selected(&[1, 2], &[])), Some(MenuKind::Nodes));
        assert_eq!(MenuKind::of(&selected(&[], &[3])), Some(MenuKind::Beams));
        // Both kinds at once is the multiple-selection menu.
        assert_eq!(MenuKind::of(&selected(&[1], &[3])), Some(MenuKind::Mixed));
    }

    #[test]
    fn every_kind_offers_delete_and_one_dialog() {
        assert_eq!(MenuKind::Nodes.items(), [MenuItem::Delete, MenuItem::Move]);
        assert_eq!(
            MenuKind::Beams.items(),
            [MenuItem::Delete, MenuItem::Orientation]
        );
        // A mixed selection is deleted or moved: the beams follow the nodes they hang from.
        assert_eq!(MenuKind::Mixed.items(), [MenuItem::Delete, MenuItem::Move]);
    }

    #[test]
    fn delete_queues_one_line_per_object_and_the_beams_go_first() {
        let selection = selected(&[3, 1], &[5, 2]);
        assert_eq!(
            MenuItem::Delete.commands(&selection),
            [
                "model beam delete 2",
                "model beam delete 5",
                "model node delete 1",
                "model node delete 3",
            ]
        );
        // The dialogs are the one line each that opens them.
        assert_eq!(MenuItem::Move.commands(&selection), ["model node move"]);
        assert_eq!(
            MenuItem::Orientation.commands(&selection),
            ["model beam orientation"]
        );
        // Nothing selected: nothing to queue.
        assert!(MenuItem::Delete.commands(&Selection::default()).is_empty());
    }

    #[test]
    fn every_item_is_named_in_every_language() {
        for item in [MenuItem::Delete, MenuItem::Move, MenuItem::Orientation] {
            for language in Language::ALL {
                let label = item.label(language.translations());
                assert!(!label.is_empty(), "{item:?} has no name in {language:?}");
            }
        }
        // The three items are told apart, in every language.
        for language in Language::ALL {
            let t = language.translations();
            assert_ne!(t.menu_node_delete, t.menu_node_move, "{language:?}");
            assert_ne!(t.menu_node_delete, t.menu_beam_orientation, "{language:?}");
            assert_ne!(t.menu_node_move, t.menu_beam_orientation, "{language:?}");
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
    fn the_menu_opens_and_closes_on_its_state() {
        let mut menu = SelectionMenu::default();
        assert!(!menu.is_open());

        menu.open(egui::pos2(12.0, 34.0));
        assert!(menu.is_open());
        assert_eq!(menu.open_at, Some(egui::pos2(12.0, 34.0)));

        menu.close();
        assert!(!menu.is_open());
        assert_eq!(menu.open_at, None);
    }
}
