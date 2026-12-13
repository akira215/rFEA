//! `File ▸ Open… / Save / Save as…`, `File ▸ Import… / Export…`: the operating system's
//! file dialogs.
//!
//! The browser is the OS's own: `rfd` opens `IFileDialog` on Windows, `NSOpenPanel` /
//! `NSSavePanel` on macOS and the XDG Desktop Portal on Linux (no GTK build
//! dependency; zenity is rfd's fallback). The dialog is a *picker*, not a file
//! manager: it asks for one path and the OS keeps the folder it was left on.
//!
//! It owns no behaviour. A path the user accepts is turned into the line they could
//! have typed - `file import "<path>"` / `file export "<path>"` - and queued on the
//! command bus, which reads the drawing or writes it. Cancelling queues nothing.
//!
//! The call is **synchronous on the main thread**, like every native modal: the frame
//! it runs in does not repaint until the dialog is dismissed, and the queued line is
//! drawn on the next one. That is the conventional winit behaviour and the only one
//! macOS supports for a file panel; a worker thread would need a different design per
//! platform for no user-visible gain.

use std::path::{Path, PathBuf};

use bevy::prelude::*;
use bevy::window::RequestRedraw;

use crate::app::persist::ConfigStore;
use crate::command::{
    CommandRequest, DrawingDialogMode, OpenDrawingDialog, OpenProjectDialog, OpenSettingsDialog,
    ProjectDialogMode, SettingsDialogMode,
};
use crate::i18n::Language;
use crate::io::project::{PROJECT_EXTENSION, PROJECT_FILE_NAME};
use crate::io::{CadFormat, DrawingVersion};

/// The extension the export dialog appends when the user types none.
///
/// `rfd` cannot report which of its filters was selected, and the save dialog appends
/// its first filter's extension; DXF is therefore the default, and a `.dwg` name (or
/// the DWG filter with a typed `.dwg`) is what selects the other format.
const DEFAULT_EXTENSION: &str = "dxf";

/// The extension every settings file uses, and the filter its dialog shows.
const SETTINGS_EXTENSION: &str = "toml";

/// The answer a dismissed `SavePending` dialog queues: the prompt's Save asks for a file name,
/// and closing that dialog without one leaves the project as it was.
const UNSAVED_CANCEL_COMMAND: &str = "file unsaved cancel";

/// The name the settings save dialog starts from - a snapshot, never `current.toml`.
const SETTINGS_FILE_NAME: &str = "settings.toml";

/// Opens the OS dialog the bare `file import` / `file export` asked for.
///
/// An import picks an existing drawing; an export asks for a new name, in the format
/// and release the command named (or both filters at 2018 when it named none). The
/// path is queued as the line a typed path sends - the export line carries the
/// release, so the file it writes and the command in the log agree.
///
/// Runs after `dispatch_commands` so a click on the menu opens the dialog in the
/// frame the command was received, not one later.
pub(crate) fn open_drawing_dialog(
    mut requests: MessageReader<OpenDrawingDialog>,
    language: Res<Language>,
    mut commands: MessageWriter<CommandRequest>,
    mut redraw: MessageWriter<RequestRedraw>,
) {
    let t = language.translations();
    for request in requests.read() {
        let line = match request.mode {
            DrawingDialogMode::Import => {
                let dialog = rfd::FileDialog::new()
                    .set_title(t.cad_import_title)
                    .add_filter("DXF (*.dxf)", &[CadFormat::Dxf.extension()])
                    .add_filter("DWG (*.dwg)", &[CadFormat::Dwg.extension()]);
                dialog.pick_file().and_then(|path| import_command(&path))
            }
            DrawingDialogMode::Export => {
                let (dialog, extension) =
                    export_dialog(t.cad_export_title, request.format, request.version);
                dialog
                    .set_file_name(format!("drawing.{extension}"))
                    .save_file()
                    .map(|path| ensure_export_extension(path, extension))
                    .and_then(|path| export_command(request.version, &path))
            }
        };
        if let Some(line) = line {
            commands.write(CommandRequest::new(line));
            redraw.write(RequestRedraw);
        }
    }
}

/// Opens the OS dialog the bare `file open` / `file save as` asked for.
///
/// An open picks an existing `.rfea` project document; a save asks for the name to write it
/// to (starting from `project.rfea`). The path is queued as the line a typed path sends -
/// `file open "<path>"` / `file save as "<path>"` - so a click and a typed name are one
/// action and one entry on the log.
///
/// Runs after `dispatch_commands` so a click on the menu opens the dialog in the frame the
/// command was received, not one later.
pub(crate) fn open_project_dialog(
    mut requests: MessageReader<OpenProjectDialog>,
    language: Res<Language>,
    mut commands: MessageWriter<CommandRequest>,
    mut redraw: MessageWriter<RequestRedraw>,
) {
    let t = language.translations();
    for OpenProjectDialog(mode) in requests.read() {
        let title = match mode {
            ProjectDialogMode::Open => t.project_open_title,
            ProjectDialogMode::Save | ProjectDialogMode::SavePending => t.project_save_title,
        };
        let dialog = rfd::FileDialog::new()
            .set_title(title)
            .add_filter("rFEA project (*.rfea)", &[PROJECT_EXTENSION]);
        let chosen = match mode {
            ProjectDialogMode::Open => dialog.pick_file(),
            ProjectDialogMode::Save | ProjectDialogMode::SavePending => {
                dialog.set_file_name(PROJECT_FILE_NAME).save_file()
            }
        };
        let line = match (mode, chosen) {
            (_, Some(path)) => {
                let path = with_extension(path, PROJECT_EXTENSION);
                // A path the command line cannot carry (it holds a quote) would queue
                // nothing; when the prompt started the save, that is a cancel.
                project_command(*mode, &path).or_else(|| {
                    (*mode == ProjectDialogMode::SavePending)
                        .then(|| UNSAVED_CANCEL_COMMAND.to_owned())
                })
            }
            // A save the unsaved-changes prompt started was dismissed: the prompt's Save
            // cannot go through, so the held-back open/new is cancelled with it.
            (ProjectDialogMode::SavePending, None) => Some(UNSAVED_CANCEL_COMMAND.to_owned()),
            (_, None) => None,
        };
        if let Some(line) = line {
            commands.write(CommandRequest::new(line));
            redraw.write(RequestRedraw);
        }
    }
}

/// The line the project dialog queues for `path`.
fn project_command(mode: ProjectDialogMode, path: &Path) -> Option<String> {
    match mode {
        ProjectDialogMode::Open => quoted("file open", path),
        ProjectDialogMode::Save | ProjectDialogMode::SavePending => quoted("file save as", path),
    }
}

/// The save dialog an export opens, and the extension its default name carries.
///
/// A format the menu chose gets one filter naming its release (`DWG 2013 (*.dwg)`);
/// without one the dialog offers both, and the file name's extension decides.
fn export_dialog(
    title: &str,
    format: Option<CadFormat>,
    version: DrawingVersion,
) -> (rfd::FileDialog, &'static str) {
    let dialog = rfd::FileDialog::new().set_title(title);
    match format {
        Some(format) => (
            dialog.add_filter(
                format!(
                    "{} {} (*.{})",
                    format.name(),
                    version.name(),
                    format.extension()
                ),
                &[format.extension()],
            ),
            format.extension(),
        ),
        None => (
            dialog
                .add_filter(
                    format!("DXF {} (*.dxf)", version.name()),
                    &[CadFormat::Dxf.extension()],
                )
                .add_filter(
                    format!("DWG {} (*.dwg)", version.name()),
                    &[CadFormat::Dwg.extension()],
                ),
            DEFAULT_EXTENSION,
        ),
    }
}

/// The line the import dialog queues for `path`.
fn import_command(path: &Path) -> Option<String> {
    quoted("file import", path)
}

/// The line the export dialog queues for `path`, with the release it was written as.
fn export_command(version: DrawingVersion, path: &Path) -> Option<String> {
    let text = path.to_string_lossy();
    if text.contains('"') {
        return None;
    }
    Some(format!("file export \"{text}\" {}", version.name()))
}

/// Opens the OS settings-file dialog the bare `settings load` / `settings save as`
/// asked for.
///
/// The dialog starts in the settings folder, shows `*.toml` and queues the same
/// `settings load "<file>"` / `settings save as "<file>"` line a typed path sends.
/// The command refuses the read-only `defaults.toml` on save, so the dialog never has
/// to know about it.
pub(crate) fn open_settings_dialog(
    mut requests: MessageReader<OpenSettingsDialog>,
    language: Res<Language>,
    store: Res<ConfigStore>,
    mut commands: MessageWriter<CommandRequest>,
    mut redraw: MessageWriter<RequestRedraw>,
) {
    let t = language.translations();
    for OpenSettingsDialog(mode) in requests.read() {
        // The command refuses a session without a configuration folder, so this is
        // only the shape of the answer.
        let Some(folder) = store.folder() else {
            continue;
        };
        let title = match mode {
            SettingsDialogMode::Load => t.settings_file_load_title,
            SettingsDialogMode::Save => t.settings_file_save_title,
        };
        let dialog = rfd::FileDialog::new()
            .set_title(title)
            .set_directory(folder)
            .add_filter("Settings (*.toml)", &[SETTINGS_EXTENSION]);
        let chosen = match mode {
            SettingsDialogMode::Load => dialog.pick_file(),
            // A snapshot needs a name of its own: the live file is never the default.
            SettingsDialogMode::Save => dialog.set_file_name(SETTINGS_FILE_NAME).save_file(),
        };
        let Some(path) = chosen else {
            continue;
        };
        let path = with_extension(path, SETTINGS_EXTENSION);
        if let Some(line) = settings_file_command(*mode, &path) {
            commands.write(CommandRequest::new(line));
            redraw.write(RequestRedraw);
        }
    }
}

/// The line the settings dialog queues for `path`.
fn settings_file_command(mode: SettingsDialogMode, path: &Path) -> Option<String> {
    quoted(&format!("settings {}", mode.verb()), path)
}

/// `verb "path"`, or `None` for a path holding a double quote: the command line keeps
/// one argument together with `"…"`, so such a name could not be replayed from the
/// console - the same refusal the settings picker applied.
fn quoted(verb: &str, path: &Path) -> Option<String> {
    let text = path.to_string_lossy();
    if text.contains('"') {
        return None;
    }
    Some(format!("{verb} \"{text}\""))
}

/// `path` with the default extension when it carries neither `.dxf` nor `.dwg`.
/// `path` with `default` when it carries neither `.dxf` nor `.dwg`.
fn ensure_export_extension(path: PathBuf, default: &str) -> PathBuf {
    if CadFormat::from_path(&path).is_some() {
        return path;
    }
    // Any other extension is left as typed: `file export` refuses it, exactly like the
    // same line typed by hand.
    with_extension(path, default)
}

/// `path` with `extension` when it carries none (or an empty one).
fn with_extension(mut path: PathBuf, extension: &str) -> PathBuf {
    let has_extension = path.extension().is_some_and(|value| !value.is_empty());
    if !has_extension {
        path.set_extension(extension);
    }
    path
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    #[test]
    fn a_chosen_path_becomes_the_line_the_user_could_have_typed() {
        let path = Path::new(r"C:\jobs\frame.dwg");
        assert_eq!(
            import_command(path).as_deref(),
            Some(r#"file import "C:\jobs\frame.dwg""#)
        );
        assert_eq!(
            export_command(DrawingVersion::R2013, path).as_deref(),
            Some(r#"file export "C:\jobs\frame.dwg" 2013"#)
        );
        assert_eq!(
            export_command(DrawingVersion::R14, path).as_deref(),
            Some(r#"file export "C:\jobs\frame.dwg" R14"#)
        );
        // A quote cannot be carried by the command line, so no line is queued.
        assert_eq!(import_command(Path::new("/tmp/a\"b.dxf")), None);
        assert_eq!(
            export_command(DrawingVersion::R2018, Path::new("/tmp/a\"b.dxf")),
            None
        );
    }

    #[test]
    fn a_name_without_an_extension_takes_the_default() {
        assert_eq!(
            ensure_export_extension(PathBuf::from("frame"), DEFAULT_EXTENSION),
            PathBuf::from("frame.dxf")
        );
        // A format the menu chose appends its own extension.
        assert_eq!(
            ensure_export_extension(PathBuf::from("frame"), CadFormat::Dwg.extension()),
            PathBuf::from("frame.dwg")
        );
        // The two drawing extensions are kept, whatever their case.
        for name in ["frame.dxf", "frame.DXF", "frame.dwg", "frame.DWG"] {
            assert_eq!(
                ensure_export_extension(PathBuf::from(name), CadFormat::Dwg.extension()),
                PathBuf::from(name),
                "{name}"
            );
        }
        // Anything else is left for the command to refuse, like a typed line.
        assert_eq!(
            ensure_export_extension(PathBuf::from("frame.txt"), DEFAULT_EXTENSION),
            PathBuf::from("frame.txt")
        );
    }

    #[test]
    fn a_settings_path_becomes_the_line_the_user_could_have_typed() {
        let path = Path::new(r"C:\profiles\ada.toml");
        assert_eq!(
            settings_file_command(SettingsDialogMode::Load, path).as_deref(),
            Some(r#"settings load "C:\profiles\ada.toml""#)
        );
        assert_eq!(
            settings_file_command(SettingsDialogMode::Save, path).as_deref(),
            Some(r#"settings save as "C:\profiles\ada.toml""#)
        );
        assert_eq!(
            settings_file_command(SettingsDialogMode::Save, Path::new("/tmp/a\"b.toml")),
            None
        );
    }

    #[test]
    fn a_settings_name_without_an_extension_takes_toml() {
        assert_eq!(
            with_extension(PathBuf::from("ada"), SETTINGS_EXTENSION),
            PathBuf::from("ada.toml")
        );
        assert_eq!(
            with_extension(PathBuf::from("ada.toml"), SETTINGS_EXTENSION),
            PathBuf::from("ada.toml")
        );
        // Any other extension is left as typed, like the command line would.
        assert_eq!(
            with_extension(PathBuf::from("ada.txt"), SETTINGS_EXTENSION),
            PathBuf::from("ada.txt")
        );
    }

    #[test]
    fn a_project_path_becomes_the_line_the_user_could_have_typed() {
        let path = Path::new(r"C:\jobs\frame.rfea");
        assert_eq!(
            project_command(ProjectDialogMode::Open, path).as_deref(),
            Some(r#"file open "C:\jobs\frame.rfea""#)
        );
        assert_eq!(
            project_command(ProjectDialogMode::Save, path).as_deref(),
            Some(r#"file save as "C:\jobs\frame.rfea""#)
        );
        // A save the unsaved-changes prompt started writes the same line, and dismissing
        // its dialog answers the prompt.
        assert_eq!(
            project_command(ProjectDialogMode::SavePending, path).as_deref(),
            Some(r#"file save as "C:\jobs\frame.rfea""#)
        );
        assert_eq!(UNSAVED_CANCEL_COMMAND, "file unsaved cancel");
        // A quote cannot be carried by the command line, so no line is queued.
        assert_eq!(
            project_command(ProjectDialogMode::Open, Path::new("/tmp/a\"b.rfea")),
            None
        );
        // A name without an extension takes the project one.
        assert_eq!(
            with_extension(PathBuf::from("frame"), PROJECT_EXTENSION),
            PathBuf::from("frame.rfea")
        );
        assert_eq!(
            with_extension(PathBuf::from("frame.rfea"), PROJECT_EXTENSION),
            PathBuf::from("frame.rfea")
        );
    }

    #[test]
    fn the_dialog_title_is_the_mode_it_asks_for() {
        let t = Language::English.translations();
        assert_ne!(t.cad_import_title, t.cad_export_title);
        // The export filter names the format and the release the menu chose.
        assert_eq!(
            format!("{} {}", CadFormat::Dwg.name(), DrawingVersion::R2013.name()),
            "DWG 2013"
        );
    }
}
