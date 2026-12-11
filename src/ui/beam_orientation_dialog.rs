//! `Orientation…`: a modal that turns the selected beams to a typed angle.
//!
//! The dialog decides nothing by itself: on `OK` it sends one `model beam orientation
//! <id> <angle>` line per selected beam, in the project's angle unit - so the bus applies
//! the turn and the undo history records one entry per beam, exactly as if the lines had
//! been typed. A beam already at that angle gets no line, so a stray `OK` is not an
//! entry on the history.
//!
//! It turns the selection **as it was when it opened**, so a click in the viewport behind
//! the dialog cannot change what `OK` will do. `model beam orientation` with no beam opens
//! it - the line the context menu's `Orientation…` queues - and it is centred, carried by
//! its title bar like the other dialogs, and never persisted.

use bevy::prelude::*;
use bevy::window::RequestRedraw;
use bevy_egui::{EguiContexts, egui};

use crate::app::settings::{GuiColors, UnitSettings};
use crate::command::{CommandRequest, beam_orientation_command};
use crate::i18n::Language;
use crate::model::units::{from_radians, to_radians};
use crate::model::{BeamId, Model};
use crate::viewport::Selection;

use super::chrome;
use super::modal_drag;

/// Width of the dialog contents, in egui points.
const DIALOG_WIDTH: f32 = 170.0;

/// Id of the modal, used by egui to key the dialog area.
const MODAL_ID: &str = "rfea_beam_orientation_modal";

/// Project units a drag of the angle field adds or removes per point.
const ANGLE_STEP: f64 = 0.01;

/// How far two angles may differ and still count as the same one, in radians.
///
/// The field is seeded with the beam's own angle, converted to the project unit and back;
/// that round trip can move the last bit of the `f64`, so an untouched `OK` must compare
/// with a tolerance instead of `==` to stay a no-op.
const SAME_ANGLE: f64 = 1e-9;

/// Open state plus the pending edit of the `Orientation…` dialog.
#[derive(Resource, Debug, Default)]
pub(crate) struct BeamOrientationDialog {
    /// Whether the dialog is currently shown.
    open: bool,
    /// Where the dialog sits, as a displacement from the centre of the view.
    ///
    /// Widget-owned transient state: the title-bar drag writes it and [`Self::open`] puts
    /// it back to `ZERO`, so the dialog always opens centred. It is never persisted.
    offset: egui::Vec2,
    /// Where the pointer grabbed the title bar, as a displacement from the centre of the
    /// dialog; `None` unless a drag is running.
    grab: Option<egui::Vec2>,
    /// Beams the dialog turns, in id order: the selection when it opened.
    beams: Vec<BeamId>,
    /// Angle being typed, in the project's angle unit.
    angle: f64,
}

impl BeamOrientationDialog {
    /// Opens the dialog on the beams selected right now, on their own angle.
    pub(crate) fn open(&mut self, selection: &Selection, model: &Model, units: UnitSettings) {
        self.open = true;
        self.offset = egui::Vec2::ZERO;
        self.grab = None;
        self.beams = selection.iter_beams().collect();
        // The field starts on the angle the first selected beam already has, so opening
        // the dialog and accepting it changes nothing.
        let radians = self
            .beams
            .first()
            .and_then(|id| model.beam(*id))
            .map(|beam| beam.orientation)
            .unwrap_or(0.0);
        self.angle = from_radians(units.angle, radians);
    }

    /// Closes the dialog; the turn travels as commands, not through here.
    fn accept(&mut self) {
        self.open = false;
    }

    /// Closes the dialog without turning anything.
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

    /// The lines that turn every selected beam to the typed angle, in id order.
    ///
    /// One line per beam the angle really turns, so each beam is an entry of its own on
    /// the undo history, and a beam the model no longer holds is skipped instead of
    /// failing the whole dialog.
    fn orientation_commands(&self, model: &Model, units: UnitSettings) -> Vec<String> {
        let radians = to_radians(units.angle, self.angle);
        self.beams
            .iter()
            .filter_map(|id| {
                let beam = model.beam(*id)?;
                ((beam.orientation - radians).abs() > SAME_ANGLE)
                    .then(|| beam_orientation_command(*id, radians, units.angle))
            })
            .collect()
    }
}

/// Draws the `Orientation…` dialog while it is open.
#[allow(clippy::too_many_arguments)]
pub(crate) fn beam_orientation_dialog(
    mut contexts: EguiContexts,
    mut dialog: ResMut<BeamOrientationDialog>,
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
            modal_drag::drag_title(ui, handle_id, t.beam_orientation_title);
            ui.separator();

            // The form is the body of the dialog: the raised surface.
            chrome::body(ui, *colors, |ui| {
                // The angle is typed in the project unit, like every other value the user
                // sees; the field shows the unit, the commands carry it.
                let suffix = format!(" {}", units.angle.name());
                ui.horizontal(|ui| {
                    ui.label(t.label_angle);
                    ui.add(
                        egui::DragValue::new(&mut dialog.angle)
                            .speed(ANGLE_STEP)
                            .max_decimals(6)
                            .suffix(&suffix),
                    );
                });

                ui.separator();

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    accept = ui.button(t.button_ok).clicked();
                    cancel = ui.button(t.button_cancel).clicked();
                });
            });
        });

    // `Esc` and a click on the backdrop both close the modal without turning anything.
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
        // One `model beam orientation` per beam, in the project unit: the log holds the
        // exact lines that reproduce the turn, and `undo` steps through them beam by beam.
        for line in dialog.orientation_commands(&model, *units) {
            requests.write(CommandRequest::new(line));
        }
        dialog.accept();
    } else if cancel {
        dialog.close();
    }
}

#[cfg(test)]
mod tests {
    use bevy::math::DVec3;

    use super::*;
    use crate::app::settings::AngleUnit;
    use crate::model::{Beam, ModelEdit, Node, NodeId};

    /// A model with two nodes and one beam between them, at `0.5 rad`.
    fn model_with_a_beam() -> Model {
        let mut model = Model::default();
        for (id, x) in [(1, 0.0), (2, 1.0)] {
            model
                .apply(&ModelEdit::Add(Node::at(
                    NodeId::new(id),
                    DVec3::new(x, 0.0, 0.0),
                )))
                .expect("the id is free");
        }
        model
            .apply(&ModelEdit::AddBeam(Beam::new(
                BeamId::new(1),
                NodeId::new(1),
                NodeId::new(2),
                0.5,
            )))
            .expect("both ends exist");
        model
    }

    /// A selection of the given beam ids.
    fn selected(ids: &[u64]) -> Selection {
        let mut selection = Selection::default();
        selection.replace(
            Default::default(),
            ids.iter().copied().map(BeamId::new).collect(),
        );
        selection
    }

    #[test]
    fn open_takes_the_selection_and_starts_on_its_own_angle() {
        let model = model_with_a_beam();
        let mut dialog = BeamOrientationDialog::default();
        dialog.open(&selected(&[1]), &model, UnitSettings::default());

        assert!(dialog.open);
        assert_eq!(dialog.beams, [BeamId::new(1)]);
        // The field shows the beam's own angle, and the dialog opens centred.
        assert!((dialog.angle - 0.5).abs() < 1e-12);
        assert_eq!(dialog.offset, egui::Vec2::ZERO);
        assert_eq!(dialog.grab, None);

        // A previous edit is forgotten: the dialog opens on the beam again.
        dialog.angle = 2.0;
        dialog.offset = egui::vec2(-40.0, 12.0);
        dialog.open(&selected(&[1]), &model, UnitSettings::default());
        assert!((dialog.angle - 0.5).abs() < 1e-12);
        assert_eq!(dialog.offset, egui::Vec2::ZERO);
    }

    #[test]
    fn an_untouched_dialog_turns_nothing() {
        let model = model_with_a_beam();
        let mut dialog = BeamOrientationDialog::default();
        dialog.open(&selected(&[1]), &model, UnitSettings::default());
        // `OK` on an untouched dialog is not an edit: the field holds the beam's own
        // angle through a unit round trip, and nothing is queued.
        assert!(
            dialog
                .orientation_commands(&model, UnitSettings::default())
                .is_empty()
        );
    }

    #[test]
    fn the_typed_angle_turns_every_selected_beam_in_the_project_unit() {
        let model = model_with_a_beam();
        let mut dialog = BeamOrientationDialog::default();
        dialog.open(&selected(&[1]), &model, UnitSettings::default());
        dialog.angle = 0.25;
        assert_eq!(
            dialog.orientation_commands(&model, UnitSettings::default()),
            ["model beam orientation 1 0.25"]
        );

        // In a project measured in degrees the line carries the degrees it was typed in.
        let degrees = UnitSettings {
            angle: AngleUnit::Degree,
            ..UnitSettings::default()
        };
        dialog.open(&selected(&[1]), &model, degrees);
        dialog.angle = 90.0;
        assert_eq!(
            dialog.orientation_commands(&model, degrees),
            ["model beam orientation 1 90"]
        );
    }

    #[test]
    fn a_beam_the_model_lost_is_skipped() {
        let model = model_with_a_beam();
        let mut dialog = BeamOrientationDialog::default();
        // Beam 7 is gone (or was never there): the rest of the selection still turns.
        dialog.open(&selected(&[1, 7]), &model, UnitSettings::default());
        dialog.angle = 0.25;
        assert_eq!(
            dialog.orientation_commands(&model, UnitSettings::default()),
            ["model beam orientation 1 0.25"]
        );
    }

    #[test]
    fn accept_and_close_both_hide_the_dialog() {
        let model = model_with_a_beam();
        let mut dialog = BeamOrientationDialog::default();

        dialog.open(&selected(&[1]), &model, UnitSettings::default());
        dialog.accept();
        assert!(!dialog.open);

        dialog.open(&selected(&[1]), &model, UnitSettings::default());
        dialog.close();
        assert!(!dialog.open);
    }
}
