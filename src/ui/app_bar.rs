//! Top application bar: the window-wide menu strip.
//!
//! The bar is an egui panel rather than a native menu: Bevy 0.20 has no OS menu
//! API, and a panel keeps the menu inside the same input/redraw path as the rest
//! of the UI.
//!
//! Menu items never change the application themselves; they queue a command, so
//! `File ▸ Load user settings…` and typing `settings load` do exactly the same
//! thing, `Edit ▸ Undo` and typing `undo` alike, `Settings ▸ UI Settings…` and
//! `ui settings` alike, and `View ▸ Perspective mode ▸ Orthographic|Perspective`
//! sends `view projection parallel` / `view projection perspective`.

use std::path::Path;

use bevy::prelude::*;
use bevy_egui::{EguiContexts, egui};

use crate::app::input::UiPointerCapture;
use crate::app::persist::ConfigStore;
use crate::app::settings::{
    ConsoleLayout, FontSettings, GuiColors, PropertiesLayout, SidebarLayout,
};
use crate::command::{CommandRequest, projection_command};
use crate::i18n::{Language, Translations};
use crate::io::project::ProjectState;
use crate::io::{CadFormat, DrawingVersion};
use crate::viewport::ViewProjection;

use super::chrome;

/// Id of the root [`egui::Ui`] the bar is drawn in.
const ROOT_UI_ID: &str = "rfea_app_bar_root";

/// Id of the top panel itself, used by egui to persist its layout state.
const PANEL_ID: &str = "rfea_app_bar";

/// Space the bar adds around its text, in egui points.
///
/// The default 13-point text gives the 24-point bar the UI was designed with.
const BAR_PADDING: f32 = 11.0;

/// Height of the bar for the chosen `fonts`, in egui points.
///
/// The bar is menu text, so it follows the menu font size; the console panel
/// starts right below the bar, so both derive the height from the same value
/// instead of hard-coding one.
pub(super) fn bar_height(fonts: FontSettings) -> f32 {
    fonts.menu() + BAR_PADDING
}

/// The command `Edit ▸ Undo` queues.
///
/// The history only holds model changes, so this never reverts a camera move or a
/// panel resize; the console prompt runs the same verb.
const UNDO_COMMAND: &str = "undo";

/// The command `Edit ▸ Redo` queues.
const REDO_COMMAND: &str = "redo";

/// The command `File ▸ Import…` queues.
///
/// The bare form opens the import picker; picking a file in it queues the same
/// command with the path the user chose.
const IMPORT_COMMAND: &str = "file import";

/// The command `File ▸ Export… ▸ <format> <release>` queues, e.g. `file export dwg 2013`.
///
/// Naming the format and the release opens the OS save dialog on that one filter (with
/// the release in its name) and writes the file as that release; the same line can be
/// typed, and `file export` without them offers both formats at the newest release.
fn export_command(format: CadFormat, version: DrawingVersion) -> String {
    format!("file export {} {}", format.extension(), version.name())
}

/// The command `File ▸ New` queues.
///
/// It starts an empty project: the model, the project units, the grid's project-level fields
/// and the current group go back to their defaults.
const NEW_PROJECT_COMMAND: &str = "file new";

/// The command `File ▸ Open…` queues.
///
/// The bare form opens the OS open dialog; picking a file in it queues the same
/// command with the path the user chose.
const OPEN_PROJECT_COMMAND: &str = "file open";

/// The command `File ▸ Save` queues.
///
/// It writes the project the session is attached to, or asks for a file name when the
/// session has none yet.
const SAVE_PROJECT_COMMAND: &str = "file save";

/// The command `File ▸ Save as…` queues.
///
/// Always asks for a file name, which then becomes the project the session is attached to.
const SAVE_PROJECT_AS_COMMAND: &str = "file save as";

/// The command `File ▸ Load user settings…` queues.
///
/// The bare form opens the load picker; picking a file in it queues the same
/// command with the path the user chose.
const LOAD_SETTINGS_COMMAND: &str = "settings load";

/// The command `File ▸ Save user settings…` queues.
///
/// The bare form opens the save picker, whose `Save` makes the chosen file the
/// active one.
const SAVE_SETTINGS_COMMAND: &str = "settings save as";

/// The command `Settings ▸ Units…` queues.
///
/// The `dialog` form opens the Units dialog; its `OK` then sends the three
/// `units …` lines. Units are project state, not a user setting.
const UNITS_COMMAND: &str = "units dialog";

/// The command `Help ▸ Keyboard Shortcuts…` queues.
///
/// The `dialog` form opens the Keyboard Shortcuts dialog; its `OK` then sends one
/// `shortcut set …` (or `shortcut reset …`) line per row that changed.
const SHORTCUTS_COMMAND: &str = "shortcut dialog";

/// The command `View ▸ Tool bar` queues.
///
/// The checkbox only shows the state the pass started from: the command is what
/// flips it, so the menu item and the console prompt are the same action.
const SIDEBAR_TOGGLE_COMMAND: &str = "sidebar toggle";

/// The command `View ▸ Properties` queues.
///
/// The panel holds both model sheets as its tabs, so this is the only switch that shows or
/// hides them: the console prompt runs the same verb.
const PROPERTIES_TOGGLE_COMMAND: &str = "properties toggle";

/// Draws the application bar with its `File`, `Edit`, `View`, `Settings` and `Help`
/// menus.
///
/// The parameter list is the bar's data flow - the resources it reads and the two
/// queues it writes - so it is left visible instead of grouped.
#[allow(clippy::too_many_arguments)]
pub(crate) fn app_bar(
    mut contexts: EguiContexts,
    console: Res<ConsoleLayout>,
    sidebar_layout: Res<SidebarLayout>,
    properties_layout: Res<PropertiesLayout>,
    colors: Res<GuiColors>,
    fonts: Res<FontSettings>,
    language: Res<Language>,
    projection: Res<ViewProjection>,
    store: Res<ConfigStore>,
    project: Res<ProjectState>,
    mut requests: MessageWriter<CommandRequest>,
    mut capture: ResMut<UiPointerCapture>,
) {
    let Ok(ctx) = contexts.ctx_mut() else {
        return;
    };
    let height = bar_height(*fonts);
    // Menu labels are the only translatable strings here; the command strings the
    // items send stay English.
    let t = language.translations();

    // egui 0.36 hosts panels inside a `Ui`, so the bar needs a root one; the panel
    // then reserves its own height at the top of that strip.
    let viewport = ctx.viewport_rect();
    let mut root = egui::Ui::new(
        ctx.clone(),
        ROOT_UI_ID.into(),
        egui::UiBuilder::new()
            .layer_id(egui::LayerId::background())
            // Only the bar strip belongs to egui, so hovering the 3D viewport is
            // never reported as "pointer over UI".
            .max_rect(egui::Rect::from_min_size(
                viewport.min,
                egui::vec2(viewport.width(), height),
            )),
    );

    let response = egui::Panel::top(PANEL_ID)
        .exact_size(height)
        // The bar is the chrome frame surface, like the tool sidedock strip and the
        // dialog frames; only the fill changes, the panel keeps its margins.
        .frame(egui::Frame::side_top_panel(&ctx.global_style()).fill(colors.background_frame))
        .show(&mut root, |ui| {
            ui.visuals_mut().override_text_color =
                Some(chrome::foregrounds(colors.background_frame).strong);
            egui::MenuBar::new().ui(ui, |ui| {
                ui.menu_button(t.menu_file, |ui| {
                    // The project the session is editing, as context for the items below:
                    // a label, not a control.
                    let project_name = project
                        .path()
                        .and_then(Path::file_name)
                        .map(|name| name.to_string_lossy().into_owned());
                    let shown = project_name.as_deref().unwrap_or(t.file_untitled);
                    ui.add_enabled(
                        false,
                        egui::Button::new(format!("{} {shown}", t.file_current)),
                    );
                    ui.separator();

                    // The project document comes first: it is the file a session opens,
                    // saves and closes with.
                    if ui.button(t.file_new).clicked() {
                        requests.write(CommandRequest::new(NEW_PROJECT_COMMAND));
                        ui.close();
                    }
                    if ui.button(t.file_open).clicked() {
                        requests.write(CommandRequest::new(OPEN_PROJECT_COMMAND));
                        ui.close();
                    }
                    if ui.button(t.file_save).clicked() {
                        requests.write(CommandRequest::new(SAVE_PROJECT_COMMAND));
                        ui.close();
                    }
                    if ui.button(t.file_save_as).clicked() {
                        requests.write(CommandRequest::new(SAVE_PROJECT_AS_COMMAND));
                        ui.close();
                    }
                    // The last files this user opened or saved: one item per project, most
                    // recent first, each queueing the `file open` line a typed path sends.
                    ui.menu_button(t.file_recent, |ui| {
                        if store.recent().is_empty() {
                            ui.add_enabled(false, egui::Button::new(t.file_no_recent));
                        } else {
                            for path in store.recent().paths() {
                                let Some(line) = recent_command(path) else {
                                    continue;
                                };
                                let name = path
                                    .file_name()
                                    .map(|name| name.to_string_lossy().into_owned())
                                    .unwrap_or_else(|| path.display().to_string());
                                if ui.button(name).clicked() {
                                    requests.write(CommandRequest::new(line));
                                    ui.close();
                                }
                            }
                        }
                    });
                    ui.separator();

                    // The drawings come next: they are what a session usually exchanges
                    // with other tools, while the settings files are housekeeping.
                    if ui.button(t.file_import).clicked() {
                        requests.write(CommandRequest::new(IMPORT_COMMAND));
                        ui.close();
                    }
                    // The release is part of the command the item queues, so the save
                    // dialog opens on the matching filter and the file is written as
                    // that release - one list of the two formats and their seven
                    // releases, newest first.
                    ui.menu_button(t.file_export, |ui| {
                        for (index, format) in CadFormat::ALL.into_iter().enumerate() {
                            if index > 0 {
                                ui.separator();
                            }
                            for version in DrawingVersion::ALL {
                                let label = format!("{} {}", format.name(), version.name());
                                if ui.button(label).clicked() {
                                    requests.write(CommandRequest::new(export_command(
                                        format, version,
                                    )));
                                    ui.close();
                                }
                            }
                        }
                    });
                    ui.separator();

                    // Without a configuration folder there is nothing to browse, so
                    // the items are shown but disabled; the command would say the
                    // same thing.
                    let available = store.folder().is_some();
                    if ui
                        .add_enabled(available, egui::Button::new(t.file_load_user_settings))
                        .clicked()
                    {
                        requests.write(CommandRequest::new(LOAD_SETTINGS_COMMAND));
                        ui.close();
                    }
                    if ui
                        .add_enabled(available, egui::Button::new(t.file_save_user_settings))
                        .clicked()
                    {
                        requests.write(CommandRequest::new(SAVE_SETTINGS_COMMAND));
                        ui.close();
                    }
                });
                // `Edit` sits right after `File`, with the two history verbs in the
                // order every desktop application teaches: undo first, then redo.
                ui.menu_button(t.menu_edit, |ui| {
                    if ui.button(t.edit_undo).clicked() {
                        requests.write(CommandRequest::new(UNDO_COMMAND));
                        ui.close();
                    }
                    if ui.button(t.edit_redo).clicked() {
                        requests.write(CommandRequest::new(REDO_COMMAND));
                        ui.close();
                    }
                });
                ui.menu_button(t.menu_view, |ui| {
                    // The command toggles the panel, so the checkbox only shows
                    // the state this layout pass started from.
                    let mut visible = console.visible;
                    if ui.checkbox(&mut visible, t.command_line).changed() {
                        requests.write(CommandRequest::new("console toggle"));
                    }
                    let mut tool_sidedock = sidebar_layout.visible;
                    if ui.checkbox(&mut tool_sidedock, t.tool_sidedock).changed() {
                        requests.write(CommandRequest::new(SIDEBAR_TOGGLE_COMMAND));
                    }
                    let mut properties = properties_layout.visible;
                    if ui.checkbox(&mut properties, t.pane_properties).changed() {
                        requests.write(CommandRequest::new(PROPERTIES_TOGGLE_COMMAND));
                    }
                    ui.separator();
                    // A submenu of radio items, one per projection mode: the filled
                    // one is the mode in use, and picking one queues the command
                    // that switches to it.
                    ui.menu_button(t.projection_mode, |ui| {
                        for mode in ViewProjection::ALL {
                            let selected = *projection == mode;
                            if ui.radio(selected, projection_label(t, mode)).clicked() {
                                requests.write(CommandRequest::new(projection_command(mode)));
                                ui.close();
                            }
                        }
                    });
                });
                ui.menu_button(t.menu_settings, |ui| {
                    if ui.button(t.units_item).clicked() {
                        requests.write(CommandRequest::new(UNITS_COMMAND));
                        ui.close();
                    }
                    if ui.button(t.ui_settings_item).clicked() {
                        requests.write(CommandRequest::new("ui settings"));
                        ui.close();
                    }
                });
                ui.menu_button(t.menu_help, |ui| {
                    // Same string the user can type: the dialog is the command's
                    // display, not a second implementation of it.
                    if ui.button(t.command_reference).clicked() {
                        requests.write(CommandRequest::new("help"));
                        ui.close();
                    }
                    // The key mapping is edited in its own dialog, not in a tab of
                    // `ui settings`: it is a table of actions, not a look setting.
                    if ui.button(t.keyboard_shortcuts_item).clicked() {
                        requests.write(CommandRequest::new(SHORTCUTS_COMMAND));
                        ui.close();
                    }
                });
            });
        });

    // The bar sits on top of the 3D viewport, so the camera must not react to
    // pointers that land on it.
    let bar = response.response.rect;
    let hovered = ctx
        .input(|input| input.pointer.hover_pos())
        .is_some_and(|pos| bar.contains(pos));
    capture.capture(hovered);
}

/// The line a recent-project item queues: `file open "<path>"`.
///
/// `None` for a path holding a double quote, which the command line cannot carry - the same
/// refusal the native file dialogs apply, so a hand-edited settings file cannot produce a line
/// that would not replay.
fn recent_command(path: &Path) -> Option<String> {
    let text = path.to_string_lossy();
    if text.contains('"') {
        return None;
    }
    Some(format!("file open \"{text}\""))
}

/// The translated label of a projection mode.
///
/// The `View ▸ <mode menu>` submenu and the contextual menu of the orientation gizmo
/// name the modes the same way, so the interface never offers two spellings for one
/// setting; the command line still spells them `perspective` / `parallel`.
fn projection_label(t: &Translations, mode: ViewProjection) -> &'static str {
    match mode {
        ViewProjection::Perspective => t.projection_perspective,
        ViewProjection::Parallel => t.projection_parallel,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_view_menu_toggles_the_tool_sidedock_through_the_command() {
        let t = Language::English.translations();

        // The item is translated ...
        assert_eq!(t.tool_sidedock, "Tool sidedock");
        assert_ne!(t.tool_sidedock, t.command_line);
        // ... and queues the command, not a direct write.
        assert_eq!(SIDEBAR_TOGGLE_COMMAND, "sidebar toggle");
    }

    #[test]
    fn the_file_menu_offers_every_export_release() {
        let t = Language::English.translations();

        // The submenu is named like every other item ...
        assert_eq!(t.file_export, "Export…");
        // ... and each of its 14 lines queues the format and release it names, so the
        // same file dialog and the same writer are told the release up front.
        assert_eq!(
            export_command(CadFormat::Dxf, DrawingVersion::R2018),
            "file export dxf 2018"
        );
        assert_eq!(
            export_command(CadFormat::Dwg, DrawingVersion::R2013),
            "file export dwg 2013"
        );
        assert_eq!(
            export_command(CadFormat::Dwg, DrawingVersion::R14),
            "file export dwg R14"
        );
        // Two formats, seven releases each - the list the menu shows.
        assert_eq!(CadFormat::ALL.len(), 2);
        assert_eq!(DrawingVersion::ALL.len(), 7);
        let names: Vec<&str> = DrawingVersion::ALL.iter().map(|v| v.name()).collect();
        assert_eq!(
            names,
            ["2018", "2013", "2010", "2007", "2004", "2000", "R14"]
        );
    }

    #[test]
    fn the_file_menu_opens_and_saves_the_project_through_the_commands() {
        let t = Language::English.translations();
        let french = Language::French.translations();

        // The three items are labelled in the interface language ...
        assert_eq!(t.file_open, "Open…");
        assert_eq!(t.file_save, "Save");
        assert_eq!(t.file_save_as, "Save as…");
        assert_eq!(french.file_open, "Ouvrir…");
        assert_ne!(t.file_open, t.file_save);
        assert_ne!(t.file_save, t.file_save_as);
        // ... and queue the verbs the user can type, never a direct write.
        assert_eq!(NEW_PROJECT_COMMAND, "file new");
        assert_eq!(OPEN_PROJECT_COMMAND, "file open");
        assert_eq!(SAVE_PROJECT_COMMAND, "file save");
        assert_eq!(SAVE_PROJECT_AS_COMMAND, "file save as");
        // A session with no project shows the untitled label.
        assert_eq!(t.file_untitled, "Untitled");
        assert_eq!(t.file_new, "New");
        assert_eq!(french.file_new, "Nouveau");
    }

    #[test]
    fn open_recents_queues_the_open_line_of_each_project() {
        let t = Language::English.translations();
        let french = Language::French.translations();

        // The submenu is labelled in the interface language, and an empty list still says
        // what it is.
        assert_eq!(t.file_recent, "Open recents");
        assert_eq!(french.file_recent, "Ouvrir récents");
        assert_eq!(t.file_no_recent, "No recent project");

        // An item queues the line the user could have typed ...
        assert_eq!(
            recent_command(Path::new(r"C:\jobs\frame.rfea")).as_deref(),
            Some(r#"file open "C:\jobs\frame.rfea""#)
        );
        // ... and a path the command line cannot carry queues nothing.
        assert_eq!(recent_command(Path::new("/tmp/a\"b.rfea")), None);
    }

    #[test]
    fn the_file_menu_queues_the_settings_file_commands() {
        let t = Language::English.translations();

        // Both items are labelled in the interface language ...
        assert_eq!(t.menu_file, "File");
        assert_ne!(t.file_load_user_settings, t.file_save_user_settings);
        // ... and queue the bare command forms, which open the picker. The picker
        // then queues the same verb with the path the user chose.
        assert_eq!(LOAD_SETTINGS_COMMAND, "settings load");
        assert_eq!(SAVE_SETTINGS_COMMAND, "settings save as");
    }

    #[test]
    fn the_edit_menu_queues_the_history_commands() {
        let t = Language::English.translations();
        let french = Language::French.translations();

        // The menu sits between `File` and `View` and is translated like them ...
        assert_eq!(t.menu_edit, "Edit");
        assert_eq!(french.menu_edit, "Édition");
        assert_ne!(t.menu_edit, t.menu_file);
        assert_ne!(t.menu_edit, t.menu_view);
        // ... its two items are named like every other item, in both languages ...
        assert_eq!(t.edit_undo, "Undo");
        assert_eq!(t.edit_redo, "Redo");
        assert_ne!(french.edit_undo, french.edit_redo);
        // ... and they queue the verbs the user can type, never a direct write.
        assert_eq!(UNDO_COMMAND, "undo");
        assert_eq!(REDO_COMMAND, "redo");
    }

    #[test]
    fn the_help_menu_opens_the_shortcuts_dialog_through_the_command() {
        let t = Language::English.translations();
        let french = Language::French.translations();

        // The item is translated like every other one ...
        assert_eq!(t.keyboard_shortcuts_item, "Keyboard Shortcuts…");
        assert_eq!(french.keyboard_shortcuts_item, "Raccourcis clavier…");
        assert_ne!(t.keyboard_shortcuts_item, t.command_reference);
        // ... and opens the dialog with the line the user can type.
        assert_eq!(SHORTCUTS_COMMAND, "shortcut dialog");
    }

    #[test]
    fn the_settings_menu_opens_the_units_dialog() {
        let t = Language::English.translations();

        // The entry is translated, and it queues the dialog-opening command.
        assert_eq!(t.units_item, "Units…");
        assert_eq!(UNITS_COMMAND, "units dialog");
        // Units and UI Settings are distinct entries.
        assert_ne!(t.units_item, t.ui_settings_item);
    }

    #[test]
    fn the_projection_submenu_offers_both_modes_with_canonical_commands() {
        let t = Language::English.translations();

        // One entry per mode, each with its own label...
        assert_eq!(
            projection_label(t, ViewProjection::Perspective),
            "Perspective"
        );
        assert_eq!(
            projection_label(t, ViewProjection::Parallel),
            "Orthographic"
        );
        assert_ne!(
            projection_label(t, ViewProjection::Perspective),
            projection_label(t, ViewProjection::Parallel)
        );

        // ... and picking one sends the line the user could have typed.
        assert_eq!(
            projection_command(ViewProjection::Perspective),
            "view projection perspective"
        );
        assert_eq!(
            projection_command(ViewProjection::Parallel),
            "view projection parallel"
        );
    }
}
