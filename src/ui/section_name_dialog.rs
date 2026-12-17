//! The Custom section name dialog: asks for the name the editor tab will carry.
//!
//! The dialog only edits a draft name. `OK` - or `Enter` in the name field, the same action -
//! queues one `section custom "<name>"` line: the command makes the name unique in the model
//! (`Bar` becomes `Bar 2` while it is taken) and opens the 2D editor, so the console records the
//! creation exactly as a typed line would. A name the line cannot carry - blank, or holding a
//! double quote - changes nothing: the dialog stays open and the status bar says why. It is
//! carried out of the way by dragging its title bar ([`super::modal_drag`]) and reopens centred
//! with an empty name.

use bevy::prelude::*;
use bevy::window::RequestRedraw;
use bevy_egui::{EguiContexts, egui};

use crate::app::settings::GuiColors;
use crate::command::{CommandRequest, section_custom_command};
use crate::i18n::{Language, Translations};

use super::chrome;
use super::modal_drag;

/// Width of the dialog contents, in egui points.
const DIALOG_WIDTH: f32 = 320.0;

/// Id of the modal, used by egui to key the dialog area.
const MODAL_ID: &str = "rfea_section_name_modal";

/// Why the name in the field cannot be the section's name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NameWarning {
    /// The field is blank - a section needs a name.
    Empty,
    /// The name holds a double quote, which the `section custom "<name>"` line cannot carry.
    Quoted,
}

/// Why `name` cannot be the section's name, or `None` while it can: `section custom` refuses a
/// blank name and one holding a double quote (`section_name` in the command layer).
fn name_warning(name: &str) -> Option<NameWarning> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        Some(NameWarning::Empty)
    } else if trimmed.contains('"') {
        Some(NameWarning::Quoted)
    } else {
        None
    }
}

/// What one pass of the dialog's body asked for: `OK` or `Enter` (both accept), and `Cancel`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct NameDialogAnswer {
    /// `OK` pressed, or `Enter` in the name field.
    accept: bool,
    /// `Cancel` pressed.
    cancel: bool,
}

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
    /// Why the last `OK`/`Enter` changed nothing, while the name still cannot be used: the status
    /// bar prints it. `None` while the dialog is closed or the name is valid.
    warning: Option<NameWarning>,
}

impl SectionNameDialog {
    /// Opens the dialog on an empty name.
    pub(crate) fn open(&mut self) {
        self.open = true;
        self.offset = egui::Vec2::ZERO;
        self.grab = None;
        self.name.clear();
        self.warning = None;
    }

    /// Closes the dialog on an accepted name; the line travels as a command, not through here.
    fn accept(&mut self) {
        self.open = false;
        self.warning = None;
    }

    /// Closes the dialog without opening the editor.
    fn close(&mut self) {
        self.open = false;
        self.warning = None;
    }

    /// Whether the dialog is currently shown.
    pub(crate) fn is_open(&self) -> bool {
        self.open
    }

    /// The warning the status bar prints while the dialog raised one, translated, or `None` while
    /// the name it asks for is valid (or no attempt has been made).
    pub(crate) fn warning(&self, t: &Translations) -> Option<&'static str> {
        match self.warning? {
            NameWarning::Empty => Some(t.section_warning_no_name),
            NameWarning::Quoted => Some(t.section_warning_no_quote),
        }
    }

    /// Applies the answer of a pass: answers the command line to queue, if any.
    ///
    /// An `accept` of a name `section custom` refuses changes nothing - the dialog stays open and
    /// raises its warning, which the status bar shows. A `cancel` closes the dialog, and a valid
    /// name typed since takes the warning away: it describes the field, not the past.
    fn settle(&mut self, accept: bool, cancel: bool) -> Option<String> {
        if accept {
            if let Some(warning) = name_warning(&self.name) {
                self.warning = Some(warning);
                return None;
            }
            let line = section_custom_command(self.name.trim());
            self.accept();
            return Some(line);
        }
        if cancel {
            self.close();
        } else if self.warning.is_some() && name_warning(&self.name).is_none() {
            self.warning = None;
        }
        None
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

/// Draws the dialog's body - the name field and the two buttons - and answers what the pass asked
/// for.
///
/// `Enter` in the field is the `OK` button. The `TextEdit` surrenders the focus on `Enter`, so the
/// submission is read **before** the field takes the keyboard back underneath: read afterwards,
/// `lost_focus()` would already see the focus it had just asked for and the key would be lost. An
/// `OK` that is not enabled cannot be clicked; `Enter` still answers `accept`, and the dialog
/// decides what an invalid name is worth.
fn name_dialog_body(
    ui: &mut egui::Ui,
    dialog: &mut SectionNameDialog,
    t: &Translations,
    colors: GuiColors,
) -> NameDialogAnswer {
    let mut answer = NameDialogAnswer::default();
    chrome::body(ui, colors, |ui| {
        ui.horizontal(|ui| {
            ui.label(t.label_section_name);
            let response =
                ui.add(egui::TextEdit::singleline(&mut dialog.name).desired_width(f32::INFINITY));
            // `Enter` submits the name, exactly like a press on `OK`.
            answer.accept =
                response.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
            // The dialog opens to be typed in: the field takes the keyboard until something else
            // does - and keeps it after an `Enter`, which surrendered it.
            if !response.has_focus() && ui.ctx().memory(|memory| memory.focused().is_none()) {
                response.request_focus();
            }
        });

        ui.separator();
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let ready = name_warning(&dialog.name).is_none();
            answer.accept |= ui
                .add_enabled(ready, egui::Button::new(t.button_ok))
                .clicked();
            answer.cancel = ui.button(t.button_cancel).clicked();
        });
    });
    answer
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
    let colors = *colors;

    // The answer is collected instead of acted on inside the closure, so the resource is only
    // mutated once the egui pass is over.
    let mut answer = NameDialogAnswer::default();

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
    let warning_before = dialog.warning;

    let modal = egui::Modal::new(MODAL_ID.into())
        .area(modal_drag::modal_area(egui::Id::new(MODAL_ID), placement))
        .frame(modal_drag::modal_frame(ctx, colors))
        .show(ctx, |ui| {
            ui.set_width(DIALOG_WIDTH);
            ui.visuals_mut().override_text_color =
                Some(chrome::foregrounds(colors.background_frame).strong);
            modal_drag::drag_title(ui, handle_id, t.section_name_dialog_title);
            ui.separator();
            let body = name_dialog_body(ui, &mut dialog, t, colors);
            answer.accept |= body.accept;
            answer.cancel |= body.cancel;
        });

    // `Esc` and a click on the backdrop both close the modal without opening the editor.
    if modal.should_close() {
        answer.cancel = true;
    }

    if dragging {
        dialog.follow(modal.response.rect.center(), view_centre, pointer);
    }

    // `OK` (and `Enter`) submits the name; a name the command refuses changes nothing - the dialog
    // stays open and raises its warning for the status bar. `Cancel` closes the dialog.
    if let Some(line) = dialog.settle(answer.accept, answer.cancel) {
        requests.write(CommandRequest::new(line));
    }
    // The status bar is drawn before this dialog in the pass, so a warning raised - or taken
    // away - here is shown on the next frame, which has to be presented.
    if gesture_changed || dialog.offset != before || dialog.warning != warning_before {
        redraw.write(RequestRedraw);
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
            warning: Some(NameWarning::Empty),
            ..SectionNameDialog::default()
        };

        dialog.open();

        assert!(dialog.is_open());
        assert!(dialog.name.is_empty(), "a stale name is not kept");
        assert_eq!(dialog.offset, egui::Vec2::ZERO);
        assert_eq!(dialog.grab, None);
        assert_eq!(dialog.warning, None, "a stale warning is not kept");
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

    #[test]
    fn a_name_is_valid_unless_it_is_blank_or_quoted() {
        // The rule `section custom "<name>"` applies: a name, and no double quote in it.
        assert_eq!(name_warning("Bar"), None);
        assert_eq!(name_warning("  Bar  "), None);
        assert_eq!(name_warning(""), Some(NameWarning::Empty));
        assert_eq!(name_warning("   "), Some(NameWarning::Empty));
        assert_eq!(name_warning("Bar \"1\""), Some(NameWarning::Quoted));
    }

    #[test]
    fn cancel_closes_the_dialog_and_takes_its_warning_away() {
        let english = Language::English.translations();
        let mut dialog = SectionNameDialog::default();
        dialog.open();
        // An `OK`/`Enter` on the blank name changes nothing and raises the warning ...
        assert_eq!(dialog.settle(true, false), None);
        assert_eq!(
            dialog.warning(english),
            Some(english.section_warning_no_name)
        );
        assert!(dialog.is_open());
        // ... and `Cancel` closes the dialog and drops it.
        assert_eq!(dialog.settle(false, true), None);
        assert!(!dialog.is_open());
        assert_eq!(dialog.warning(english), None);
    }

    /// The dialog's body driven headlessly: the name field, its focus and the two buttons.
    struct DialogHarness {
        ctx: egui::Context,
        dialog: SectionNameDialog,
        /// The lines an accepted name queued.
        lines: Vec<String>,
    }

    impl DialogHarness {
        fn new() -> Self {
            let mut dialog = SectionNameDialog::default();
            dialog.open();
            Self {
                ctx: egui::Context::default(),
                dialog,
                lines: Vec::new(),
            }
        }

        /// One pass of the body with `events` as its input, settling the answer.
        fn pass(&mut self, events: Vec<egui::Event>) {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(420.0, 240.0),
                )),
                events,
                ..Default::default()
            };
            let t = Language::English.translations();
            let dialog = &mut self.dialog;
            let mut answer = NameDialogAnswer::default();
            let mut output = self.ctx.run_ui(input, |ui| {
                answer = name_dialog_body(ui, dialog, t, GuiColors::default());
            });
            // The delta belongs to a renderer this test does not have.
            output.textures_delta.clear();
            if let Some(line) = dialog.settle(answer.accept, answer.cancel) {
                self.lines.push(line);
            }
        }

        /// Types `text` into the name field (focused on the pass before).
        fn type_text(&mut self, text: &str) {
            self.pass(vec![egui::Event::Text(text.to_owned())]);
        }

        /// Presses `Enter` in the name field.
        fn press_enter(&mut self) {
            self.pass(vec![egui::Event::Key {
                key: egui::Key::Enter,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }]);
        }
    }

    #[test]
    fn enter_in_the_name_field_validates_a_name_like_ok() {
        let english = Language::English.translations();
        let mut harness = DialogHarness::new();
        // The dialog opens to be typed in: the field takes the keyboard on its first pass.
        harness.pass(Vec::new());
        harness.type_text("  Bar  ");
        assert_eq!(harness.dialog.name, "  Bar  ");
        harness.press_enter();

        // `Enter` is `OK`: the one command line, the dialog closed, nothing left to warn about.
        assert_eq!(harness.lines, ["section custom \"Bar\""]);
        assert!(!harness.dialog.is_open());
        assert_eq!(harness.dialog.warning(english), None);
    }

    #[test]
    fn enter_with_a_blank_name_changes_nothing_and_raises_the_warning() {
        let english = Language::English.translations();
        let mut harness = DialogHarness::new();
        harness.pass(Vec::new());

        // Nothing typed: `Enter` queues nothing, the dialog stays open and warns.
        harness.press_enter();
        assert!(harness.lines.is_empty(), "{:?}", harness.lines);
        assert!(harness.dialog.is_open());
        assert_eq!(
            harness.dialog.warning(english),
            Some(english.section_warning_no_name)
        );

        // Whitespace is still no name: the warning stays.
        harness.type_text("   ");
        assert_eq!(
            harness.dialog.warning(english),
            Some(english.section_warning_no_name)
        );

        // Typing a name takes the warning away, and then `Enter` accepts it.
        harness.type_text("Bar");
        assert_eq!(harness.dialog.warning(english), None);
        harness.press_enter();
        assert_eq!(harness.lines, ["section custom \"Bar\""]);
        assert!(!harness.dialog.is_open());
    }

    #[test]
    fn a_name_with_a_double_quote_is_refused_with_its_own_warning() {
        let english = Language::English.translations();
        let mut harness = DialogHarness::new();
        harness.pass(Vec::new());
        harness.type_text("Bar \"1");
        harness.press_enter();
        assert!(harness.lines.is_empty(), "{:?}", harness.lines);
        assert!(harness.dialog.is_open());
        assert_eq!(
            harness.dialog.warning(english),
            Some(english.section_warning_no_quote)
        );
    }
}
