//! `File ▸ Load user settings…` / `File ▸ Save user settings…`: the settings file
//! picker.
//!
//! A modal listing the `user_settings/` folder, filtered on the extension of the
//! layout (`*.toml`), with a name field for saving. It is a *picker*, not a file
//! manager: it reads one folder when it opens or when the user navigates, and it
//! owns nothing but its own transient state (folder, listing, typed name, error).
//!
//! Accepting only queues the command the user could have typed
//! (`settings load "<file>"` / `settings save as "<file>"`), so the store stays the
//! only writer and the console log stays the truth.

use std::path::{Path, PathBuf};

use bevy::prelude::*;
use bevy::window::RequestRedraw;
use bevy_egui::{EguiContexts, egui};

use crate::app::persist::same_file;
use crate::app::settings::GuiColors;
use crate::command::CommandRequest;
use crate::i18n::{Language, Translations};

use super::chrome;
use super::modal_drag;

/// Preferred width of the dialog contents, in egui points.
const DIALOG_WIDTH: f32 = 520.0;

/// Preferred height of the entry list, in egui points.
const LIST_HEIGHT: f32 = 220.0;

/// Id of the modal, used by egui to key the dialog area.
const MODAL_ID: &str = "rfea_settings_file_modal";

/// Id of the entry list, so its scroll offset survives a redraw.
const LIST_ID: &str = "rfea_settings_file_list";

/// Extension the picker lists and keeps - the one every file of the settings
/// layout uses, the persistent data file included.
const EXTENSION: &str = "toml";

/// What the dialog is being used for.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum SettingsFileDialogMode {
    /// Pick a file to read and make active.
    #[default]
    Load,
    /// Pick a file (or type a name) to write the settings to.
    Save,
}

impl SettingsFileDialogMode {
    /// The translated title of the dialog.
    fn title(self, t: &Translations) -> &'static str {
        match self {
            Self::Load => t.settings_file_load_title,
            Self::Save => t.settings_file_save_title,
        }
    }

    /// The verb of the command the dialog queues, e.g. `load` / `save as`.
    fn verb(self) -> &'static str {
        match self {
            Self::Load => "load",
            Self::Save => "save as",
        }
    }

    /// The label of the button that accepts the dialog.
    fn accept_label(self, t: &Translations) -> &'static str {
        match self {
            Self::Load => t.button_open,
            Self::Save => t.button_save,
        }
    }
}

/// Open state and transient state of the settings file picker.
///
/// Everything here is widget-owned: the folder, the listing and the typed name are
/// never persisted, and the dialog reopens from the store every time.
#[derive(Resource, Debug, Default)]
pub(crate) struct SettingsFileDialog {
    /// Whether the dialog is currently shown.
    open: bool,
    /// What accepting the dialog does.
    mode: SettingsFileDialogMode,
    /// Where the dialog sits, as a displacement from the centre of the view.
    ///
    /// Widget-owned transient state, like the listing: the title-bar drag writes it
    /// and [`Self::open`] puts it back to `ZERO`, so the picker always opens centred
    /// and its position is never persisted.
    offset: egui::Vec2,
    /// Where the pointer grabbed the title bar, as a displacement from the centre of
    /// the dialog; `None` unless a drag is running.
    ///
    /// The drag is *not* an accumulated per-frame delta: keeping the grab point lets
    /// the dialog be placed from the pointer before it is laid out, so it is drawn
    /// where the pointer is in the same frame - like a desktop window.
    grab: Option<egui::Vec2>,
    /// The folder being listed.
    folder: PathBuf,
    /// The read-only defaults file, refused when saving.
    defaults: PathBuf,
    /// File name of the live settings file, framed as such in the listing.
    current: Option<String>,
    /// File name typed for saving, or picked for loading.
    name: String,
    /// Sub-folders of `folder`, listed when it opens or navigates.
    folders: Vec<String>,
    /// Settings files (`*.toml`) of `folder`.
    files: Vec<String>,
    /// Why the folder could not be listed, or why the name is refused.
    error: Option<String>,
}

impl SettingsFileDialog {
    /// Opens the dialog on `folder`.
    ///
    /// `defaults` and `current` are only used to frame those two entries in the
    /// listing: the live file is named as such and the defaults file is the one the
    /// picker refuses to overwrite. The name field starts empty - a new snapshot
    /// needs a name of its own.
    pub(crate) fn open(
        &mut self,
        mode: SettingsFileDialogMode,
        folder: PathBuf,
        defaults: PathBuf,
        current: Option<PathBuf>,
    ) {
        self.open = true;
        self.mode = mode;
        // A dialog always opens centred: where it was left is not a setting.
        self.offset = egui::Vec2::ZERO;
        self.grab = None;
        self.name.clear();
        self.defaults = defaults;
        self.current = current
            .as_deref()
            .and_then(Path::file_name)
            .map(|name| name.to_string_lossy().into_owned());
        self.error = None;
        self.navigate(folder);
    }

    /// Hides the dialog.
    fn close(&mut self) {
        self.open = false;
        self.error = None;
    }

    /// Whether the dialog is currently shown.
    pub(crate) fn is_open(&self) -> bool {
        self.open
    }

    /// Lists `folder` and makes it the current one.
    fn navigate(&mut self, folder: PathBuf) {
        match list_entries(&folder) {
            Ok((folders, files)) => {
                self.folders = folders;
                self.files = files;
                self.folder = folder;
                self.error = None;
            }
            Err(error) => self.error = Some(error),
        }
    }

    /// The file the dialog would act on, `None` while the name is empty.
    fn target(&self) -> Option<PathBuf> {
        let name = self.name.trim();
        if name.is_empty() {
            return None;
        }
        let typed = Path::new(name);
        Some(if typed.is_absolute() {
            typed.to_path_buf()
        } else {
            self.folder.join(with_extension(name))
        })
    }
}

/// `name` with the extension of the layout appended when it has none.
fn with_extension(name: &str) -> String {
    if Path::new(name).extension().is_some() {
        name.to_owned()
    } else {
        format!("{name}.{EXTENSION}")
    }
}

/// Lists the sub-folders and the settings files of `folder`, by name.
fn list_entries(folder: &Path) -> Result<(Vec<String>, Vec<String>), String> {
    let read =
        std::fs::read_dir(folder).map_err(|error| format!("{}: {error}", folder.display()))?;
    let mut folders = Vec::new();
    let mut files = Vec::new();
    for entry in read.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        match entry.file_type() {
            Ok(kind) if kind.is_dir() => folders.push(name),
            // Only the extension of the layout is listed: the picker cannot offer a
            // file the store would refuse.
            Ok(_)
                if Path::new(&name)
                    .extension()
                    .is_some_and(|extension| extension.eq_ignore_ascii_case(EXTENSION)) =>
            {
                files.push(name);
            }
            _ => {}
        }
    }
    folders.sort_by_key(|name| name.to_lowercase());
    files.sort_by_key(|name| name.to_lowercase());
    Ok((folders, files))
}

/// Draws the settings file picker while it is open.
pub(crate) fn settings_file_dialog(
    mut contexts: EguiContexts,
    language: Res<Language>,
    colors: Res<GuiColors>,
    mut dialog: ResMut<SettingsFileDialog>,
    mut requests: MessageWriter<CommandRequest>,
    mut redraw: MessageWriter<RequestRedraw>,
) {
    if !dialog.is_open() {
        return;
    }
    let mode = dialog.mode;
    let Ok(ctx) = contexts.ctx_mut() else {
        return;
    };
    let t = language.translations();

    // Button presses are collected instead of acted on inside the closure, so the
    // resource is only mutated once the egui pass is over.
    let mut open_folder: Option<PathBuf> = None;
    let mut up = false;
    let mut accept = false;
    let mut cancel = false;

    // The title bar is the move handle - the same mechanism as `ui settings` (see
    // `modal_drag`). A running drag is read here, *before* the modal is laid out,
    // and the placement comes from the pointer: that is what makes the picker follow
    // the pointer in the frame it moves instead of trailing it by one.
    let handle_id = modal_drag::drag_handle_id(egui::Id::new(MODAL_ID));
    let dragging = ctx.is_being_dragged(handle_id);
    // The gesture started or ended this frame, so the paint has to be refreshed once
    // even when the dialog does not move. A running drag is what `grab` remembers
    // between frames, so it is also how the previous frame is read.
    let gesture_changed = dragging != dialog.grab.is_some();
    if !dragging {
        // The gesture is over (or has not started): it no longer owns the position.
        dialog.grab = None;
    }
    let pointer = ctx.input(|i| i.pointer.latest_pos());
    let view_centre = ctx.content_rect().center();
    let placement = modal_drag::placement(dialog.offset, dialog.grab, pointer, view_centre);
    let before = dialog.offset;

    // The fields are borrowed apart from the whole resource, so the name field can
    // be edited while the listing is read in the same layout pass.
    let defaults = dialog
        .defaults
        .file_name()
        .map(|name| name.to_string_lossy().into_owned());
    let current = dialog.current.clone();
    let SettingsFileDialog {
        folder,
        folders,
        files,
        name,
        error,
        ..
    } = &mut *dialog;

    let modal = egui::Modal::new(MODAL_ID.into())
        .area(modal_drag::modal_area(egui::Id::new(MODAL_ID), placement))
        .frame(modal_drag::modal_frame(ctx, *colors))
        .show(ctx, |ui| {
            ui.set_width(DIALOG_WIDTH);
            ui.visuals_mut().override_text_color =
                Some(chrome::foregrounds(colors.background_frame).strong);
            modal_drag::drag_title(ui, handle_id, mode.title(t));
            ui.separator();

            // The listing and the name field are the body of the picker.
            chrome::body(ui, *colors, |ui| {
                ui.horizontal(|ui| {
                    if ui.button(t.button_up).clicked() {
                        up = true;
                    }
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(folder.display().to_string()).monospace(),
                        )
                        .truncate(),
                    );
                });
                ui.separator();

                egui::ScrollArea::vertical()
                    .id_salt(LIST_ID)
                    .auto_shrink([false, false])
                    .max_height(LIST_HEIGHT)
                    .show(ui, |ui| {
                        for entry in folders.iter() {
                            if ui.selectable_label(false, format!("[{entry}]")).clicked() {
                                open_folder = Some(folder.join(entry));
                            }
                        }
                        for entry in files.iter() {
                            // The live file and the read-only defaults are listed as
                            // what they are, so neither is mistaken for just another
                            // snapshot.
                            let is_defaults = defaults.as_deref() == Some(entry.as_str());
                            let is_current = current.as_deref() == Some(entry.as_str());
                            let label = if is_defaults {
                                format!("{entry} ({})", t.settings_file_read_only)
                            } else if is_current {
                                format!("{entry} ({})", t.settings_file_current)
                            } else {
                                entry.clone()
                            };
                            let selected = name.trim() == entry;
                            if ui.selectable_label(selected, label).clicked() {
                                *name = entry.clone();
                            }
                        }
                    });

                ui.horizontal(|ui| {
                    ui.label(t.label_file_name);
                    ui.add(egui::TextEdit::singleline(name).desired_width(f32::INFINITY));
                });
                match error.as_deref() {
                    Some(message) => {
                        ui.label(egui::RichText::new(message).color(egui::Color32::LIGHT_RED));
                    }
                    None => {
                        ui.label(egui::RichText::new(t.settings_file_filter).weak());
                    }
                }

                ui.separator();
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button(mode.accept_label(t)).clicked() {
                        accept = true;
                    }
                    if ui.button(t.button_cancel).clicked() {
                        cancel = true;
                    }
                });
            });
        });

    // `Esc` and a click on the backdrop both close the picker.
    if modal.should_close() {
        cancel = true;
    }

    // Settle the frame. While the title bar is held the picker remembers where it
    // ended up and where the pointer grabbed it (re-anchored on the position egui's
    // constrain allowed, so an overshoot at the window edge leaves nothing to drag
    // back through); on release the grab is forgotten, so the stored offset is what
    // the next move starts from.
    if dragging {
        // One mutable borrow of the resource, then its two disjoint fields.
        let dialog = &mut *dialog;
        modal_drag::follow(
            &mut dialog.offset,
            &mut dialog.grab,
            modal.response.rect.center(),
            view_centre,
            pointer,
        );
    }
    // Only a move - or the start/end of the gesture - needs a repaint: a reactive
    // app must not spin while the title bar is merely held.
    if gesture_changed || dialog.offset != before {
        redraw.write(RequestRedraw);
    }

    if up {
        let parent = dialog.folder.parent().map(Path::to_path_buf);
        if let Some(parent) = parent {
            dialog.navigate(parent);
            redraw.write(RequestRedraw);
        }
    }
    if let Some(folder) = open_folder {
        dialog.navigate(folder);
        redraw.write(RequestRedraw);
    }
    if cancel {
        dialog.close();
        redraw.write(RequestRedraw);
    }
    if accept {
        match dialog.target() {
            None => dialog.error = Some(t.settings_file_name_required.to_owned()),
            // A quote would break the command line this picker queues.
            Some(path) if path.to_string_lossy().contains('"') => {
                dialog.error = Some(t.settings_file_invalid_name.to_owned());
            }
            Some(path)
                if mode == SettingsFileDialogMode::Save && same_file(&path, &dialog.defaults) =>
            {
                dialog.error = Some(t.settings_file_read_only_note.to_owned());
            }
            Some(path) => {
                // The picker owns no behaviour: it queues the line the user could
                // have typed, and the command bus does the rest.
                requests.write(CommandRequest::new(format!(
                    "settings {} \"{}\"",
                    mode.verb(),
                    path.display()
                )));
                dialog.close();
                redraw.write(RequestRedraw);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU32, Ordering};

    use super::*;

    /// A throw-away folder in the temporary directory.
    struct TempDir {
        /// Folder created by [`TempDir::new`] and removed on drop.
        path: PathBuf,
    }

    impl TempDir {
        /// Creates an empty folder whose name is unique to this process and call.
        fn new(name: &str) -> Self {
            static COUNTER: AtomicU32 = AtomicU32::new(0);
            let unique = COUNTER.fetch_add(1, Ordering::Relaxed);
            let path =
                std::env::temp_dir().join(format!("rfea-{name}-{}-{unique}", std::process::id()));
            std::fs::create_dir_all(&path).expect("the temporary directory is writable");
            Self { path }
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.path);
        }
    }

    #[test]
    fn a_typed_name_keeps_the_extension_of_the_layout() {
        assert_eq!(with_extension("ada"), "ada.toml");
        assert_eq!(with_extension("ada.toml"), "ada.toml");
        // A name that already carries an extension is left alone.
        assert_eq!(with_extension("ada.bak"), "ada.bak");
    }

    #[test]
    fn only_folders_and_settings_files_are_listed() {
        let dir = TempDir::new("listing");
        std::fs::create_dir(dir.path.join("archive")).unwrap();
        std::fs::write(dir.path.join("ada.toml"), "").unwrap();
        std::fs::write(dir.path.join("Bea.TOML"), "").unwrap();
        std::fs::write(dir.path.join("notes.txt"), "").unwrap();

        let (folders, files) = list_entries(&dir.path).expect("the folder is readable");
        assert_eq!(folders, ["archive"]);
        // Sorted case-insensitively, and the extension filter ignores case.
        assert_eq!(files, ["ada.toml", "Bea.TOML"]);
    }

    #[test]
    fn an_unreadable_folder_is_reported_instead_of_panicking() {
        let dir = TempDir::new("unreadable");
        let missing = dir.path.join("gone");
        let error = list_entries(&missing).unwrap_err();
        assert!(error.contains("gone"), "{error}");
    }

    #[test]
    fn a_snapshot_name_starts_empty_and_resolves_in_the_listed_folder() {
        let dir = TempDir::new("dialog-open");
        let folder = dir.path.join("user_settings");
        std::fs::create_dir_all(&folder).unwrap();
        let current = folder.join("current.toml");

        let mut dialog = SettingsFileDialog::default();
        dialog.open(
            SettingsFileDialogMode::Save,
            folder.clone(),
            folder.join("defaults.toml"),
            Some(current.clone()),
        );
        assert!(dialog.is_open());
        // Nothing is prefilled: a snapshot needs a name of its own.
        assert!(dialog.name.is_empty());
        assert_eq!(dialog.target(), None);
        // The live file is recognised from its name, so the listing can frame it.
        assert_eq!(dialog.current.as_deref(), Some("current.toml"));

        // A bare name is resolved in the listed folder, with the extension added.
        dialog.name = "ada".to_owned();
        assert_eq!(dialog.target(), Some(folder.join("ada.toml")));

        // An absolute path is used as typed.
        let absolute = if cfg!(windows) {
            r"C:\profiles\ada.toml"
        } else {
            "/profiles/ada.toml"
        };
        dialog.name = absolute.to_owned();
        assert_eq!(dialog.target(), Some(PathBuf::from(absolute)));

        // An empty name has no target at all.
        dialog.name = "   ".to_owned();
        assert_eq!(dialog.target(), None);
    }

    #[test]
    fn loading_starts_with_an_empty_name() {
        let dir = TempDir::new("dialog-load");
        let mut dialog = SettingsFileDialog::default();
        dialog.open(
            SettingsFileDialogMode::Load,
            dir.path.clone(),
            dir.path.join("defaults.toml"),
            Some(dir.path.join("current.toml")),
        );
        assert!(dialog.is_open());
        assert!(dialog.name.is_empty());
        assert_eq!(dialog.target(), None);

        // Picking a listed file fills the field with it.
        dialog.name = "ada.toml".to_owned();
        assert_eq!(dialog.target(), Some(dir.path.join("ada.toml")));

        dialog.close();
        assert!(!dialog.is_open());
    }

    #[test]
    fn the_defaults_file_is_recognised_so_saving_can_refuse_it() {
        let dir = TempDir::new("dialog-defaults");
        let folder = dir.path.clone();
        let defaults = folder.join("defaults.toml");
        std::fs::write(&defaults, "").unwrap();

        let mut dialog = SettingsFileDialog::default();
        dialog.open(
            SettingsFileDialogMode::Save,
            folder.clone(),
            defaults.clone(),
            None,
        );
        // Both spellings of the name resolve to the read-only file.
        for name in ["defaults", "defaults.toml"] {
            dialog.name = name.to_owned();
            let target = dialog.target().expect("the name resolves");
            assert!(same_file(&target, &dialog.defaults), "{name}");
        }
        // Any other profile is a normal target.
        dialog.name = "ada".to_owned();
        let target = dialog.target().expect("the name resolves");
        assert!(!same_file(&target, &dialog.defaults));
    }

    #[test]
    fn the_modes_name_their_command_and_their_button() {
        let t = Language::English.translations();
        assert_eq!(SettingsFileDialogMode::Load.verb(), "load");
        assert_eq!(SettingsFileDialogMode::Save.verb(), "save as");
        assert_eq!(SettingsFileDialogMode::Load.accept_label(t), "Open");
        assert_eq!(SettingsFileDialogMode::Save.accept_label(t), "Save");
        assert_ne!(
            SettingsFileDialogMode::Load.title(t),
            SettingsFileDialogMode::Save.title(t)
        );
    }

    #[test]
    fn opening_the_picker_centres_it_again() {
        let dir = TempDir::new("dialog-centre");
        let mut dialog = SettingsFileDialog::default();
        let open = |dialog: &mut SettingsFileDialog| {
            dialog.open(
                SettingsFileDialogMode::Load,
                dir.path.clone(),
                dir.path.join("defaults.toml"),
                Some(dir.path.join("current.toml")),
            );
        };

        open(&mut dialog);
        // The user carried the picker out of the way by its title bar ...
        dialog.offset = egui::vec2(-180.0, 120.0);
        dialog.grab = Some(egui::vec2(-20.0, -10.0));
        dialog.close();

        // ... and it opens centred the next time: where it was left is not a
        // setting, so it is neither remembered nor persisted.
        open(&mut dialog);
        assert_eq!(dialog.offset, egui::Vec2::ZERO);
        assert_eq!(dialog.grab, None);
    }
}
