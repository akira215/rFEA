//! `Move…`: a modal that moves the selected nodes by a typed offset.
//!
//! The dialog decides nothing by itself: on `OK` it sends one `model node move <id> <x> <y>
//! <z>` line per selected node - in the project unit, from the position the node has at that
//! moment - so the bus applies the move and the undo history records one entry per node,
//! exactly as if the lines had been typed. A zero offset queues nothing, so a stray `OK` is
//! not an entry on the history.
//!
//! It moves the selection **as it was when it opened**, so a click in the viewport behind the
//! dialog cannot change what `OK` will do. `model node move` with no node opens it - the line
//! the node context menu queues - and it is centred, carried by its title bar like the other
//! dialogs, and never persisted.

use bevy::math::DVec3;
use bevy::prelude::*;
use bevy::window::RequestRedraw;
use bevy_egui::{EguiContexts, egui};

use crate::app::settings::{GuiColors, UnitSettings};
use crate::command::{CommandRequest, node_move_command};
use crate::i18n::Language;
use crate::model::units::to_metres;
use crate::model::{Model, NodeId};
use crate::viewport::Selection;

use super::chrome;
use super::modal_drag;

/// Width of the dialog contents, in egui points.
///
/// One short form - three numbers and the two buttons - so it stays narrow: the panel
/// dialogs are 380 points wide because they hold tables and previews, this one does not.
const DIALOG_WIDTH: f32 = 170.0;

/// Id of the modal, used by egui to key the dialog area.
const MODAL_ID: &str = "rfea_move_nodes_modal";

/// Project units a drag of an offset field adds or removes per point.
const OFFSET_STEP: f64 = 0.01;

/// The axes an offset is typed on, in the order the dialog lists them.
const AXES: [&str; 3] = ["X", "Y", "Z"];

/// Open state plus the pending edit of the `Move…` dialog.
#[derive(Resource, Debug, Default)]
pub(crate) struct MoveNodesDialog {
    /// Whether the dialog is currently shown.
    open: bool,
    /// Where the dialog sits, as a displacement from the centre of the view.
    ///
    /// Widget-owned transient state: the title-bar drag writes it and [`Self::open`] puts it
    /// back to `ZERO`, so the dialog always opens centred. It is never persisted.
    offset: egui::Vec2,
    /// Where the pointer grabbed the title bar, as a displacement from the centre of the
    /// dialog; `None` unless a drag is running.
    grab: Option<egui::Vec2>,
    /// Nodes the dialog moves, in id order: the selection when it opened.
    nodes: Vec<NodeId>,
    /// Offset being typed, in the project unit, one value per axis.
    delta: [f64; 3],
}

impl MoveNodesDialog {
    /// Opens the dialog on the nodes selected right now, with a zero offset.
    pub(crate) fn open(&mut self, selection: &Selection) {
        self.open = true;
        self.offset = egui::Vec2::ZERO;
        self.grab = None;
        self.nodes = selection.iter_nodes().collect();
        self.delta = [0.0; 3];
    }

    /// Closes the dialog; the move travels as commands, not through here.
    fn accept(&mut self) {
        self.open = false;
    }

    /// Closes the dialog without moving anything.
    fn close(&mut self) {
        self.open = false;
    }

    /// Whether the dialog is currently shown.
    pub(crate) fn is_open(&self) -> bool {
        self.open
    }

    /// The offset that places the dialog in this frame, as a displacement from the centre
    /// of the view.
    fn placement(&self, pointer: Option<egui::Pos2>, view_centre: egui::Pos2) -> egui::Vec2 {
        modal_drag::placement(self.offset, self.grab, pointer, view_centre)
    }

    /// Records where the frame put the dialog and re-anchors a running drag on it.
    fn follow(&mut self, centre: egui::Pos2, view_centre: egui::Pos2, pointer: Option<egui::Pos2>) {
        modal_drag::follow(
            &mut self.offset,
            &mut self.grab,
            centre,
            view_centre,
            pointer,
        );
    }

    /// The lines that move every node of the selection by the typed offset, in id order.
    ///
    /// One line per node the offset actually moves, so each node is an entry of its own on
    /// the undo history, and a node the model no longer holds is skipped instead of failing
    /// the whole dialog.
    fn move_commands(&self, model: &Model, units: UnitSettings) -> Vec<String> {
        let delta = DVec3::new(
            to_metres(units.length, self.delta[0]),
            to_metres(units.length, self.delta[1]),
            to_metres(units.length, self.delta[2]),
        );
        self.nodes
            .iter()
            .filter_map(|id| {
                let node = model.node(*id)?;
                let target = node.position + delta;
                (target != node.position).then(|| node_move_command(*id, target, units.length))
            })
            .collect()
    }
}

/// Draws the `Move…` dialog while it is open.
#[allow(clippy::too_many_arguments)]
pub(crate) fn move_nodes_dialog(
    mut contexts: EguiContexts,
    mut dialog: ResMut<MoveNodesDialog>,
    model: Res<Model>,
    units: Res<UnitSettings>,
    language: Res<Language>,
    colors: Res<GuiColors>,
    mut requests: MessageWriter<CommandRequest>,
    mut redraw: MessageWriter<RequestRedraw>,
) {
    if !dialog.open {
        return;
    }
    let Ok(ctx) = contexts.ctx_mut() else {
        return;
    };
    let t = language.translations();

    // Button presses are collected instead of acted on inside the closure, so the resource
    // is only mutated once the egui pass is over.
    let mut accept = false;
    let mut cancel = false;

    // The title bar is the move handle. The running drag is read *before* the modal is laid
    // out, so the placement can come from the pointer in the same frame.
    let handle_id = modal_drag::drag_handle_id(egui::Id::new(MODAL_ID));
    let dragging = ctx.is_being_dragged(handle_id);
    let gesture_changed = dragging != dialog.grab.is_some();
    if !dragging {
        dialog.grab = None;
    }
    let pointer = ctx.input(|i| i.pointer.latest_pos());
    let view_centre = ctx.content_rect().center();
    let placement = dialog.placement(pointer, view_centre);
    let before = dialog.offset;

    let modal = egui::Modal::new(MODAL_ID.into())
        .area(modal_drag::modal_area(egui::Id::new(MODAL_ID), placement))
        .frame(modal_drag::modal_frame(ctx, *colors))
        .show(ctx, |ui| {
            ui.set_width(DIALOG_WIDTH);
            ui.visuals_mut().override_text_color =
                Some(chrome::foregrounds(colors.background_frame).strong);
            modal_drag::drag_title(ui, handle_id, t.move_nodes_title);
            ui.separator();

            // The form is the body of the dialog: the raised surface.
            chrome::body(ui, *colors, |ui| {
                // The offset is typed in the project unit, like every coordinate the user
                // sees; the field shows the unit, the commands carry it.
                let suffix = format!(" {}", units.length.name());
                for (axis, value) in AXES.into_iter().zip(dialog.delta.iter_mut()) {
                    ui.horizontal(|ui| {
                        ui.label(format!("{axis}:"));
                        ui.add(
                            egui::DragValue::new(value)
                                .speed(OFFSET_STEP)
                                .max_decimals(6)
                                .suffix(&suffix),
                        );
                    });
                }

                ui.separator();

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    accept = ui.button(t.button_ok).clicked();
                    cancel = ui.button(t.button_cancel).clicked();
                });
            });
        });

    // `Esc` and a click on the backdrop both close the modal without moving anything.
    if modal.should_close() {
        cancel = true;
    }

    // Settle the frame: remember where the dialog ended up and, while held, where the
    // pointer grabbed it.
    if dragging {
        dialog.follow(modal.response.rect.center(), view_centre, pointer);
    }
    if gesture_changed || dialog.offset != before {
        redraw.write(RequestRedraw);
    }

    if accept {
        // One `model node move` per node, in the project unit: the log holds the exact lines
        // that reproduce the move, and `undo` steps through them node by node.
        for line in dialog.move_commands(&model, *units) {
            requests.write(CommandRequest::new(line));
        }
        dialog.accept();
    } else if cancel {
        dialog.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::settings::LengthUnit;
    use crate::model::{ModelEdit, Node};

    /// A model holding one node per `(id, position)` pair.
    fn model_with(nodes: [(u64, DVec3); 2]) -> Model {
        let mut model = Model::default();
        for (id, position) in nodes {
            model
                .apply(&ModelEdit::Add(Node::at(NodeId::new(id), position)))
                .expect("the id is free");
        }
        model
    }

    /// A selection of the given node ids.
    fn selected(ids: &[u64]) -> Selection {
        let mut selection = Selection::default();
        selection.replace(
            ids.iter().copied().map(NodeId::new).collect(),
            Default::default(),
        );
        selection
    }

    #[test]
    fn open_takes_the_selection_and_starts_from_a_zero_offset() {
        let mut dialog = MoveNodesDialog::default();
        dialog.open(&selected(&[3, 1]));

        assert!(dialog.open);
        // The nodes are taken in id order, with no offset and centred on the view.
        assert_eq!(dialog.nodes, [NodeId::new(1), NodeId::new(3)]);
        assert_eq!(dialog.delta, [0.0; 3]);
        assert_eq!(dialog.offset, egui::Vec2::ZERO);
        assert_eq!(dialog.grab, None);

        // A previous edit is forgotten: the dialog always opens on a zero offset.
        dialog.delta = [1.0, 2.0, 3.0];
        dialog.offset = egui::vec2(-40.0, 12.0);
        dialog.open(&selected(&[2]));
        assert_eq!(dialog.delta, [0.0; 3]);
        assert_eq!(dialog.offset, egui::Vec2::ZERO);
    }

    #[test]
    fn a_zero_offset_moves_nothing() {
        let model = model_with([(1, DVec3::ZERO), (2, DVec3::new(1.0, 0.0, 0.0))]);
        let mut dialog = MoveNodesDialog::default();
        dialog.open(&selected(&[1, 2]));

        // `OK` on an untouched dialog is not an edit: nothing is queued, so nothing lands
        // on the undo history.
        assert!(
            dialog
                .move_commands(&model, UnitSettings::default())
                .is_empty()
        );
    }

    #[test]
    fn the_offset_moves_every_selected_node_in_the_project_unit() {
        let model = model_with([
            (1, DVec3::new(1.0, 2.0, 0.0)),
            (2, DVec3::new(-1.0, 0.0, 2.0)),
        ]);
        let mut dialog = MoveNodesDialog::default();
        dialog.open(&selected(&[2, 1]));
        dialog.delta = [1.0, 0.5, 0.0];

        // One line per node, in id order, in metres for a project measured in metres.
        assert_eq!(
            dialog.move_commands(&model, UnitSettings::default()),
            ["model node move 1 2 2.5 0", "model node move 2 0 0.5 2"]
        );

        // The offset is typed in the project unit, so a project measured in millimetres
        // takes `1000` for the same metre: the lines carry the unit it was typed in.
        let millimetres = UnitSettings {
            length: LengthUnit::Millimeter,
            ..UnitSettings::default()
        };
        dialog.delta = [1000.0, 500.0, 0.0];
        assert_eq!(
            dialog.move_commands(&model, millimetres),
            [
                "model node move 1 2000 2500 0",
                "model node move 2 0 500 2000",
            ]
        );
    }

    #[test]
    fn a_node_the_model_lost_is_skipped() {
        let model = model_with([(1, DVec3::ZERO), (2, DVec3::new(1.0, 0.0, 0.0))]);
        let mut dialog = MoveNodesDialog::default();
        // Node 7 is gone (or was never there): the rest of the selection still moves.
        dialog.open(&selected(&[1, 7]));
        dialog.delta = [1.0, 0.0, 0.0];

        assert_eq!(
            dialog.move_commands(&model, UnitSettings::default()),
            ["model node move 1 1 0 0"]
        );
    }

    #[test]
    fn accept_and_close_both_hide_the_dialog() {
        let mut dialog = MoveNodesDialog::default();

        dialog.open(&selected(&[1]));
        dialog.accept();
        assert!(!dialog.open);

        dialog.open(&selected(&[1]));
        dialog.close();
        assert!(!dialog.open);
    }
}
