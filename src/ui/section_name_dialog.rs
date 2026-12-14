//! The Custom section name dialog: asks for the name the editor tab will carry.
//!
//! The dialog only edits a draft name. `OK` queues one `section custom "<name>"` line - the
//! command makes the name unique in the model (`Bar` becomes `Bar 2` while it is taken) and
//! opens the 2D editor - so the console records the creation exactly as a typed line would.
//! It is carried out of the way by dragging its title bar ([`super::modal_drag`]) and reopens
//! centred with an empty name.

use bevy::prelude::*;
use bevy::window::RequestRedraw;
use bevy_egui::{EguiContexts, egui};

use crate::app::settings::GuiColors;
use crate::command::{CommandRequest, section_custom_command};
use crate::i18n::Language;

use super::chrome;
use super::modal_drag;

/// Width of the dialog contents, in egui points.
const DIALOG_WIDTH: f32 = 320.0;

/// Id of the modal, used by egui to key the dialog area.
const MODAL_ID: &str = "rfea_section_name_modal";

/// Open state plus the name being typed of the Custom section dialog.
#[derive(Resource, Debug, Default)]
pub(crate) struct SectionNameDialog {
    /// Whether the dialog is currently shown.
    open: bool,
    /// Where the dialog sits, as a displacement from the centre of the view.
    offset: egui::Vec2,
    /// Where the pointer grabbed the title bar, as a displacement from the centre of the
    /// dialog; `None` unless a drag is running.
    grab: Option<egui::Vec2>,
    /// The name being typed; sent to the bus as a command on `OK`.
    name: String,
}

impl SectionNameDialog {
    /// Opens the dialog on an empty name.
    pub(crate) fn open(&mut self) {
        self.open = true;
        self.offset = egui::Vec2::ZERO;
        self.grab = None;
        self.name.clear();
    }

    /// Closes the dialog; the accepted name travels as a command, not through here.
    fn accept(&mut self) {
        self.open = false;
    }

    /// Closes the dialog without opening the editor.
    fn close(&mut self) {
        self.open = false;
    }

    /// Whether the dialog is currently shown.
    pub(crate) fn is_open(&self) -> bool {
        self.open
    }

    /// The offset that places the dialog in this frame.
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

/// Draws the Custom section name dialog while it is open.
pub(crate) fn section_name_dialog(
    mut contexts: EguiContexts,
    mut dialog: ResMut<SectionNameDialog>,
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

    // Button presses are collected instead of acted on inside the closure, so the resource is
    // only mutated once the egui pass is over.
    let mut accept = false;
    let mut cancel = false;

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
            modal_drag::drag_title(ui, handle_id, t.section_name_dialog_title);
            ui.separator();

            chrome::body(ui, *colors, |ui| {
                ui.horizontal(|ui| {
                    ui.label(t.label_section_name);
                    let response = ui.add(
                        egui::TextEdit::singleline(&mut dialog.name).desired_width(f32::INFINITY),
                    );
                    // The dialog opens to be typed in: the field takes the keyboard until
                    // something else does.
                    if !response.has_focus() && ctx.memory(|memory| memory.focused().is_none()) {
                        response.request_focus();
                    }
                    if response.lost_focus()
                        && ui.input(|input| input.key_pressed(egui::Key::Enter))
                    {
                        accept = true;
                    }
                });

                ui.separator();
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let ready = !dialog.name.trim().is_empty();
                    accept |= ui
                        .add_enabled(ready, egui::Button::new(t.button_ok))
                        .clicked();
                    cancel = ui.button(t.button_cancel).clicked();
                });
            });
        });

    // `Esc` and a click on the backdrop both close the modal without opening the editor.
    if modal.should_close() {
        cancel = true;
    }

    if dragging {
        dialog.follow(modal.response.rect.center(), view_centre, pointer);
    }
    if gesture_changed || dialog.offset != before {
        redraw.write(RequestRedraw);
    }

    if accept && !dialog.name.trim().is_empty() {
        requests.write(CommandRequest::new(section_custom_command(
            dialog.name.trim(),
        )));
        dialog.accept();
    } else if cancel {
        dialog.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opening_starts_from_an_empty_name_and_centres_the_dialog() {
        let mut dialog = SectionNameDialog {
            name: "Left over".to_owned(),
            offset: egui::vec2(-80.0, 30.0),
            grab: Some(egui::vec2(2.0, 3.0)),
            ..SectionNameDialog::default()
        };

        dialog.open();

        assert!(dialog.is_open());
        assert!(dialog.name.is_empty(), "a stale name is not kept");
        assert_eq!(dialog.offset, egui::Vec2::ZERO);
        assert_eq!(dialog.grab, None);
    }

    #[test]
    fn accept_and_close_both_hide_the_dialog() {
        let mut dialog = SectionNameDialog::default();
        dialog.open();
        dialog.accept();
        assert!(!dialog.is_open());

        dialog.open();
        dialog.close();
        assert!(!dialog.is_open());
    }
}
