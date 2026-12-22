//! The **user section library dialog** (`section user`): the profiles the user saved, one row
//! each, with the two commands a row queues - add the section to the project, remove it from
//! the library.
//!
//! The dialog draws the entries from [`UserSections`] (read from memory - the folder is read at
//! startup and by the dispatcher, never in this pass) and knows only whether a draft is open, so
//! `Save draft` is enabled while there is one. Every button queues the command line the user
//! could have typed (`section user add "<name>"`, `section user delete "<name>"`,
//! `section user save`), so the console records what the dialog did.

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use bevy::window::RequestRedraw;
use bevy_egui::{EguiContexts, egui};

use crate::app::settings::GuiColors;
use crate::command::{CommandRequest, section_user_add_command, section_user_delete_command};
use crate::i18n::{Language, Translations};
use crate::io::section_file::{LibraryEntry, UserSections};

use super::chrome;
use super::modal_drag;

/// Width of the dialog contents, in egui points.
const DIALOG_WIDTH: f32 = 380.0;

/// Tallest the list of entries is drawn before it scrolls, in egui points.
const LIST_HEIGHT: f32 = 220.0;

/// Id of the modal, used by egui to key the dialog area.
const MODAL_ID: &str = "rfea_section_user_modal";

/// Open state of the user section library dialog and where it sits.
#[derive(Resource, Debug, Default)]
pub(crate) struct SectionUserDialog {
    /// Whether the dialog is currently shown.
    open: bool,
    /// Where the dialog sits, as a displacement from the centre of the view.
    offset: egui::Vec2,
    /// Where the pointer grabbed the title bar, as a displacement from the centre of the
    /// dialog; `None` unless a drag is running.
    grab: Option<egui::Vec2>,
}

impl SectionUserDialog {
    /// Opens the dialog, centred.
    pub(crate) fn open(&mut self) {
        self.open = true;
        self.offset = egui::Vec2::ZERO;
        self.grab = None;
    }

    /// Closes the dialog.
    pub(crate) fn close(&mut self) {
        self.open = false;
    }

    /// Whether the dialog is currently shown.
    pub(crate) fn is_open(&self) -> bool {
        self.open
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

/// What one pass of the dialog's body asked for: the command lines to queue and `Close`.
#[derive(Debug, Default, PartialEq, Eq)]
struct UserDialogAnswer {
    /// The lines the buttons queued, in the order they were pressed.
    commands: Vec<String>,
    /// `Close` pressed, or the dialog dismissed.
    close: bool,
}

/// Draws the dialog's body: the library entries and the buttons, answering what the pass asked
/// for.
fn user_dialog_body(
    ui: &mut egui::Ui,
    entries: &[LibraryEntry],
    draft_open: bool,
    t: &Translations,
    colors: GuiColors,
) -> UserDialogAnswer {
    let mut answer = UserDialogAnswer::default();
    chrome::body(ui, colors, |ui| {
        egui::ScrollArea::vertical()
            .max_height(LIST_HEIGHT)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                for entry in entries {
                    ui.horizontal(|ui| {
                        ui.label(&entry.name);
                        ui.label(&entry.profile);
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.button(t.button_delete).clicked() {
                                answer
                                    .commands
                                    .push(section_user_delete_command(&entry.name));
                            }
                            if ui.button(t.button_add).clicked() {
                                answer.commands.push(section_user_add_command(&entry.name));
                            }
                        });
                    });
                }
            });

        ui.separator();
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.button(t.button_close).clicked() {
                answer.close = true;
            }
            if ui
                .add_enabled(draft_open, egui::Button::new(t.section_user_save))
                .clicked()
            {
                answer.commands.push("section user save".to_owned());
            }
        });
    });
    answer
}

/// The interface language and the chrome colours the dialog is drawn with.
///
/// One `SystemParam`, like [`super::Modals`]: the dialog system already reads the library, the
/// draft and the two message writers, and a system takes only so many parameters.
#[derive(SystemParam)]
pub(crate) struct DialogLook<'w> {
    /// The language the chrome is translated from.
    pub(crate) language: Res<'w, Language>,
    /// The chrome colours.
    pub(crate) colors: Res<'w, GuiColors>,
}

/// Draws the user section library dialog while it is open.
pub(crate) fn section_user_dialog(
    mut contexts: EguiContexts,
    mut dialog: ResMut<SectionUserDialog>,
    library: Res<UserSections>,
    draft: Res<crate::ui::section_view::SectionView>,
    look: DialogLook,
    mut requests: MessageWriter<CommandRequest>,
    mut redraw: MessageWriter<RequestRedraw>,
) {
    if !dialog.open {
        return;
    }
    let Ok(ctx) = contexts.ctx_mut() else {
        return;
    };
    let t = look.language.translations();
    let colors = *look.colors;
    let entries = library.entries();
    let draft_open = draft.has_draft();

    let mut answer = UserDialogAnswer::default();

    let handle_id = modal_drag::drag_handle_id(egui::Id::new(MODAL_ID));
    let dragging = ctx.is_being_dragged(handle_id);
    let gesture_changed = dragging != dialog.grab.is_some();
    if !dragging {
        dialog.grab = None;
    }
    let pointer = ctx.input(|i| i.pointer.latest_pos());
    let view_centre = ctx.content_rect().center();
    let placement = modal_drag::placement(dialog.offset, dialog.grab, pointer, view_centre);
    let before = dialog.offset;

    let modal = egui::Modal::new(MODAL_ID.into())
        .area(modal_drag::modal_area(egui::Id::new(MODAL_ID), placement))
        .frame(modal_drag::modal_frame(ctx, colors))
        .show(ctx, |ui| {
            ui.set_width(DIALOG_WIDTH);
            ui.visuals_mut().override_text_color =
                Some(chrome::foregrounds(colors.background_frame).strong);
            modal_drag::drag_title(ui, handle_id, t.section_user_dialog_title);
            ui.separator();
            answer = user_dialog_body(ui, &entries, draft_open, t, colors);
        });

    // `Esc` and a click on the backdrop both close the dialog.
    if modal.should_close() {
        answer.close = true;
    }

    if dragging {
        dialog.follow(modal.response.rect.center(), view_centre, pointer);
    }

    // A row act changes what the list holds: the dialog is done with it and closes.
    let acted = !answer.commands.is_empty();
    for line in answer.commands {
        requests.write(CommandRequest::new(line));
    }
    if answer.close || acted {
        dialog.close();
    }
    if gesture_changed || dialog.offset != before || answer.close || acted {
        redraw.write(RequestRedraw);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opening_centres_the_dialog_and_closing_hides_it() {
        let mut dialog = SectionUserDialog {
            open: false,
            offset: egui::vec2(-40.0, 12.0),
            grab: Some(egui::vec2(1.0, 2.0)),
        };
        dialog.open();
        assert!(dialog.is_open());
        assert_eq!(dialog.offset, egui::Vec2::ZERO);
        assert_eq!(dialog.grab, None);
        dialog.close();
        assert!(!dialog.is_open());
    }

    /// One pass of the dialog body, answering what it asked for.
    fn pass(entries: &[LibraryEntry], draft_open: bool) -> UserDialogAnswer {
        let ctx = egui::Context::default();
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(420.0, 320.0),
            )),
            ..Default::default()
        };
        let t = Language::English.translations();
        let mut answer = UserDialogAnswer::default();
        let mut output = ctx.run_ui(input, |ui| {
            answer = user_dialog_body(ui, entries, draft_open, t, GuiColors::default());
        });
        // The delta belongs to a renderer this test does not have.
        output.textures_delta.clear();
        answer
    }

    #[test]
    fn the_body_lists_the_entries_and_queues_nothing_without_a_click() {
        let entries = [
            LibraryEntry {
                name: "IPE 200".to_owned(),
                profile: "custom".to_owned(),
            },
            LibraryEntry {
                name: "Bar".to_owned(),
                profile: "round d=20".to_owned(),
            },
        ];
        for draft_open in [false, true] {
            let answer = pass(&entries, draft_open);
            assert_eq!(answer, UserDialogAnswer::default());
        }
        // An empty library draws the same body - no placeholder text, no command.
        assert_eq!(pass(&[], false), UserDialogAnswer::default());
    }

    #[test]
    fn the_row_buttons_queue_the_quoted_section_user_lines() {
        // What `Add` and `Delete` on a row queue: the very lines a typed command would be.
        assert_eq!(
            section_user_add_command("IPE 200"),
            "section user add \"IPE 200\""
        );
        assert_eq!(
            section_user_delete_command("IPE 200"),
            "section user delete \"IPE 200\""
        );
    }
}
