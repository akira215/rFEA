//! The selection context menu: right-clicking the 3D view while something is selected.
//!
//! The menu is a widget and decides nothing: its items queue the commands the user could
//! have typed, so a right-click and a typed line are the same action and the console
//! records both the same way.
//!
//! It has **three shapes**, taken from what the selection holds:
//!
//! - nodes only: `Move` and `Delete`;
//! - beams only: `Move`, `Delete` and `Orientation…`;
//! - nodes and beams together: the multiple-selection menu - `Move` and `Delete`, since a
//!   move is a move of the nodes the beams hang from.
//!
//! `Move` arms the graphical move: the crosshair asks for its origin point first, then the
//! move block asks for the displacement. It is drawn with the contextual-menu look
//! (`MenuSettings`), like the gizmo's menu, and it goes away with its own item, with `Esc`,
//! with a click outside it, or when the selection empties - a deleted object prunes it.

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
    ///
    /// `Move` comes first in every shape - it is the gesture the menu is mostly for - and
    /// `Orientation…` is the third item of a beam-only selection.
    fn items(self) -> &'static [MenuItem] {
        match self {
            Self::Nodes => &[MenuItem::Move, MenuItem::Delete],
            Self::Beams => &[MenuItem::Move, MenuItem::Delete, MenuItem::Orientation],
            Self::Mixed => &[MenuItem::Move, MenuItem::Delete],
        }
    }
}

/// What one item of the menu does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MenuItem {
    /// Deletes every selected object, through the `delete` verb.
    Delete,
    /// Arms the graphical move of the selection (its origin pick).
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

    /// The lines this item queues.
    ///
    /// `Delete` is the one `delete` line: the verb itself expands the selection (beams
    /// first, one change per object, so `undo` steps through it object by object), which is
    /// also what the `Del` key queues - one owner of the expansion, not three. `Move` arms
    /// the graphical move (`model node move`, whose origin pick comes first) and
    /// `Orientation…` opens its dialog.
    fn commands(self) -> Vec<String> {
        match self {
            Self::Delete => vec!["delete".to_owned()],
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
        for line in item.commands() {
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
                // A menu item is one line: the frame sizes to its widest label instead of
                // wrapping a longer one (`Orientation…`) onto a second line at the width a
                // previous, narrower menu left on the reused area.
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                let font = egui::FontId::proportional(settings.font_size());
                let widest = kind
                    .items()
                    .iter()
                    .map(|item| {
                        ui.painter()
                            .layout_no_wrap(item.label(t).to_owned(), font.clone(), settings.text)
                            .size()
                            .x
                    })
                    .fold(0.0_f32, f32::max);
                let padding = 2.0 * ui.spacing().button_padding.x;
                ui.set_min_width(widest + padding);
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

    #[test]
    fn the_menu_follows_what_the_selection_holds() {
        assert_eq!(MenuKind::of(&Selection::default()), None);
        assert_eq!(MenuKind::of(&selected(&[1, 2], &[])), Some(MenuKind::Nodes));
        assert_eq!(MenuKind::of(&selected(&[], &[3])), Some(MenuKind::Beams));
        // Both kinds at once is the multiple-selection menu.
        assert_eq!(MenuKind::of(&selected(&[1], &[3])), Some(MenuKind::Mixed));
    }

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
    fn every_kind_offers_delete_and_one_dialog() {
        assert_eq!(MenuKind::Nodes.items(), [MenuItem::Move, MenuItem::Delete]);
        // Beams are also turned: `Orientation…` is the third item of that shape.
        assert_eq!(
            MenuKind::Beams.items(),
            [MenuItem::Move, MenuItem::Delete, MenuItem::Orientation]
        );
        // A mixed selection is moved or deleted: the beams follow the nodes they hang from.
        assert_eq!(MenuKind::Mixed.items(), [MenuItem::Move, MenuItem::Delete]);
    }

    #[test]
    fn every_item_queues_the_line_the_user_could_type() {
        // `Delete` is the `delete` verb: the verb expands the selection itself (beams
        // first, one change per object), which is also what the `Del` key queues.
        assert_eq!(MenuItem::Delete.commands(), ["delete"]);
        // `Move` arms the graphical move; `Orientation…` opens its dialog.
        assert_eq!(MenuItem::Move.commands(), ["model node move"]);
        assert_eq!(MenuItem::Orientation.commands(), ["model beam orientation"]);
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

    /// The text shapes and the menu rect the selection menu paints for `kind` after the same
    /// menu was first opened for `opening` - the state the reused area carries between right
    /// clicks.
    fn painted_menu(opening: MenuKind, kind: MenuKind) -> (Vec<(String, egui::Rect)>, egui::Rect) {
        let ctx = egui::Context::default();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 600.0));
        let input = egui::RawInput {
            screen_rect: Some(screen),
            ..Default::default()
        };
        let t = Language::English.translations();
        let mut texts = Vec::new();
        let mut rect = egui::Rect::NOTHING;
        // The transition frame itself is read: the menu is drawn on the right click, and the
        // reactive shell may sleep before another frame.
        for pass in [opening, opening, kind] {
            let mut output = ctx.run_ui(input.clone(), |ui| {
                let (_, menu_rect) = draw_menu(
                    ui.ctx(),
                    egui::pos2(100.0, 100.0),
                    pass,
                    t,
                    MenuSettings::default(),
                );
                rect = menu_rect;
            });
            output.textures_delta.clear();
            if pass != kind {
                continue;
            }
            texts = output
                .shapes
                .iter()
                .filter_map(|clipped| match &clipped.shape {
                    egui::Shape::Text(text) => {
                        Some((text.galley.text().to_owned(), text.galley.size()))
                    }
                    _ => None,
                })
                .map(|(text, size)| (text, egui::Rect::from_min_size(egui::Pos2::ZERO, size)))
                .collect();
        }
        (texts, rect)
    }

    #[test]
    fn every_item_is_painted_on_one_line_inside_the_menu() {
        // The area is reused between right clicks: a narrow menu (nodes) opened first must not
        // leave its width on the wider beam menu, which would fold `Orientation…` onto a second
        // line.
        let (texts, rect) = painted_menu(MenuKind::Nodes, MenuKind::Beams);
        let size_of = |label: &str| {
            texts
                .iter()
                .find(|(text, _)| text == label)
                .map(|(_, size)| *size)
                .unwrap_or_else(|| panic!("{label} was not painted: {texts:?}"))
        };
        let t = Language::English.translations();
        let mut single_line = None;
        for item in MenuKind::Beams.items() {
            let size = size_of(item.label(t));
            let height = size.height();
            let reference = *single_line.get_or_insert(height);
            assert!(
                (height - reference).abs() < 0.5,
                "{} wraps onto another line: {texts:?}",
                item.label(t)
            );
        }
        // The frame is at least as wide as its longest item and its padding.
        let longest = MenuKind::Beams
            .items()
            .iter()
            .map(|item| size_of(item.label(t)).width())
            .fold(0.0_f32, f32::max);
        assert!(
            rect.width() > longest,
            "the menu ({}) is narrower than its longest item ({longest})",
            rect.width()
        );
    }
}
