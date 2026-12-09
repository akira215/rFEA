//! `Settings ▸ Units…`: a modal that selects the display units of the project.
//!
//! Units are **project** state, not user settings, so the dialog only edits a
//! draft and, on `OK`, sends the canonical `units length …` / `units angle …` /
//! `units force …` lines to the command bus - nothing is written to
//! `current.toml`. The bus rebuilds the [`UnitSettings`] resource, so the console
//! log always holds the exact lines that reproduce the chosen units.
//!
//! The dialog is centred by egui and can be carried out of the way by dragging its
//! title bar (the shared [`super::modal_drag`] move, like `ui settings`). The
//! offset is a widget-owned transient, so the dialog reopens centred.

use bevy::prelude::*;
use bevy::window::RequestRedraw;
use bevy_egui::{EguiContexts, egui};

use crate::app::settings::{AngleUnit, ForceUnit, GuiColors, LengthUnit, UnitSettings};
use crate::command::{CommandRequest, unit_commands};
use crate::i18n::Language;

use super::chrome;
use super::modal_drag;

/// Width of the dialog contents, in egui points.
const DIALOG_WIDTH: f32 = 380.0;

/// Id of the modal, used by egui to key the dialog area.
const MODAL_ID: &str = "rfea_units_modal";

/// Open state plus the pending edit of the Units dialog.
#[derive(Resource, Debug, Default)]
pub(crate) struct UnitsDialog {
    /// Whether the dialog is currently shown.
    open: bool,
    /// Where the dialog sits, as a displacement from the centre of the view.
    ///
    /// Widget-owned transient state: the title-bar drag writes it and
    /// [`Self::open`] puts it back to `ZERO`, so the dialog always opens centred.
    /// It is never persisted.
    offset: egui::Vec2,
    /// Where the pointer grabbed the title bar, as a displacement from the centre
    /// of the dialog; `None` unless a drag is running.
    grab: Option<egui::Vec2>,
    /// Units being edited; sent to the bus as commands on `OK`.
    draft: UnitSettings,
}

impl UnitsDialog {
    /// Opens the dialog on a copy of the units currently applied.
    pub(crate) fn open(&mut self, units: UnitSettings) {
        self.open = true;
        self.offset = egui::Vec2::ZERO;
        self.grab = None;
        self.draft = units;
    }

    /// Closes the dialog; the accepted units travel as commands, not through here.
    fn accept(&mut self) {
        self.open = false;
    }

    /// Closes the dialog without changing anything.
    fn close(&mut self) {
        self.open = false;
    }

    /// Whether the dialog is currently shown.
    pub(crate) fn is_open(&self) -> bool {
        self.open
    }

    /// The offset that places the dialog in this frame, as a displacement from the
    /// centre of the view.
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
}

/// Draws the Units dialog while it is open.
pub(crate) fn units_dialog(
    mut contexts: EguiContexts,
    mut dialog: ResMut<UnitsDialog>,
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

    // Button presses are collected instead of acted on inside the closure, so the
    // resource is only mutated once the egui pass is over.
    let mut accept = false;
    let mut cancel = false;

    // The title bar is the move handle. The running drag is read *before* the modal
    // is laid out, so the placement can come from the pointer in the same frame.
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
            modal_drag::drag_title(ui, handle_id, t.units_title);
            ui.separator();

            // The form is the body of the dialog: the raised surface.
            chrome::body(ui, *colors, |ui| {
                ui.label(t.units_description);
                ui.add_space(4.0);

                // One radio row per family: the symbols are SI, so they are the same
                // in every language and are drawn straight from the enum.
                ui.horizontal(|ui| {
                    ui.label(t.label_units_length);
                    for unit in LengthUnit::ALL {
                        ui.radio_value(&mut dialog.draft.length, unit, unit.name());
                    }
                });
                ui.horizontal(|ui| {
                    ui.label(t.label_units_angle);
                    for unit in AngleUnit::ALL {
                        ui.radio_value(&mut dialog.draft.angle, unit, unit.name());
                    }
                });
                ui.horizontal(|ui| {
                    ui.label(t.label_units_force);
                    for unit in ForceUnit::ALL {
                        ui.radio_value(&mut dialog.draft.force, unit, unit.name());
                    }
                });

                ui.separator();
                ui.label(t.units_project_note);
                ui.separator();

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    accept = ui.button(t.button_ok).clicked();
                    cancel = ui.button(t.button_cancel).clicked();
                });
            });
        });

    // `Esc` and a click on the backdrop both close the modal without applying.
    if modal.should_close() {
        cancel = true;
    }

    // Settle the frame: remember where the dialog ended up and, while held, where
    // the pointer grabbed it.
    if dragging {
        dialog.follow(modal.response.rect.center(), view_centre, pointer);
    }
    // Only a move - or the start/end of the gesture - needs a repaint.
    if gesture_changed || dialog.offset != before {
        redraw.write(RequestRedraw);
    }

    if accept {
        // The accepted units are recorded as commands, so the log always holds the
        // exact lines that reproduce them; the bus applies them.
        for command in unit_commands(dialog.draft) {
            requests.write(CommandRequest::new(command));
        }
        dialog.accept();
    } else if cancel {
        dialog.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_starts_from_the_applied_units_and_centres_the_dialog() {
        let mut dialog = UnitsDialog::default();
        let units = UnitSettings {
            length: LengthUnit::Centimeter,
            angle: AngleUnit::Degree,
            force: ForceUnit::Newton,
        };

        dialog.open(units);

        assert!(dialog.open);
        assert_eq!(dialog.draft, units);
        // The dialog opens centred and is not held.
        assert_eq!(dialog.offset, egui::Vec2::ZERO);
        assert_eq!(dialog.grab, None);
    }

    #[test]
    fn accept_and_close_both_hide_the_dialog() {
        let mut dialog = UnitsDialog::default();

        dialog.open(UnitSettings::default());
        dialog.accept();
        assert!(!dialog.open);

        dialog.open(UnitSettings::default());
        dialog.close();
        assert!(!dialog.open);
    }

    #[test]
    fn reopening_forgets_where_the_dialog_was_left() {
        let mut dialog = UnitsDialog::default();
        dialog.open(UnitSettings::default());
        dialog.offset = egui::vec2(-120.0, 40.0);
        dialog.grab = Some(egui::vec2(5.0, -3.0));

        // Opening again re-centres it, like `ui settings`.
        dialog.open(UnitSettings::default());
        assert_eq!(dialog.offset, egui::Vec2::ZERO);
        assert_eq!(dialog.grab, None);
    }
}
