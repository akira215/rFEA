//! The user's shortcut file, and the text of the shipped default one.
//!
//! `shortcuts.toml` lives in the user settings folder next to `current.toml`: it is
//! the file the application owns and rewrites, and it holds **only** which key each
//! action has - the commands belong to the action, in code. The default file
//! (`res/shortcuts/default.toml`) is shipped, read-only and compiled into the
//! binary; the test at the bottom of this module keeps it equal to the defaults of
//! the code, so it documents the mapping without ever being written by the
//! application.
//!
//! Loading reads the file once, at startup. A keystroke never touches it.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{Result, anyhow};
use bevy::prelude::Resource;
use serde::{Deserialize, Serialize};

use crate::app::persist::{keep_backup, one_line, write_text};
use crate::command::{LogKind, LogLine};

use super::action::{ShortcutAction, ShortcutBindings};
use super::chord::ShortcutChord;

/// Version of the shortcut file schema.
const SHORTCUTS_VERSION: u32 = 1;

/// Name of the user's shortcut file, inside the settings folder.
const SHORTCUTS_FILE: &str = "shortcuts.toml";

/// The default file of this build, compiled in.
///
/// Reading it at runtime is never needed - [`ShortcutAction`] owns the defaults - so
/// the shipped file is documentation, and the test below is what keeps it honest.
#[cfg(test)]
const DEFAULT_FILE: &str = include_str!("../../res/shortcuts/default.toml");

/// Comment a shortcut file starts with.
const FILE_HEADER: &str = "# rFEA keyboard shortcuts - restored on the next start.\n\
                           # One line per action: <action> = \"<keys>\". Delete a line to get its\n\
                           # default back; an action this build does not know is ignored.\n\
                           \n";

/// What a shortcut file holds: the schema version and one chord per action id.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct ShortcutFile {
    /// Schema version, so a file from a newer rFEA is not mistaken for this one.
    version: u32,
    /// The chord of each action, keyed by the action's English id.
    shortcuts: BTreeMap<String, String>,
}

/// Reads `text` into a shortcut file, refusing one from a newer rFEA.
fn read_file(text: &str) -> Result<ShortcutFile> {
    let file = toml::from_str::<ShortcutFile>(text)
        .map_err(|error| anyhow!("{}", one_line(&format!("{error:#}"))))?;
    if file.version > SHORTCUTS_VERSION {
        return Err(anyhow!(
            "the file is from a newer rFEA (version {}, this build writes {SHORTCUTS_VERSION})",
            file.version
        ));
    }
    Ok(file)
}

/// The bindings `text` describes, starting from the defaults.
///
/// A missing action keeps its default chord; an unknown action, a chord that cannot
/// be read and a key another action already holds are skipped and reported as one
/// console line each - a shortcut file never stops the application.
pub(crate) fn parse(text: &str) -> Result<(ShortcutBindings, Vec<LogLine>)> {
    let file = read_file(text)?;
    let mut bindings = ShortcutBindings::defaults();
    let mut notes = Vec::new();

    for (id, chord_text) in &file.shortcuts {
        let Some(action) = ShortcutAction::from_id(id) else {
            notes.push(LogLine::new(
                LogKind::Error,
                format!("shortcut \"{id}\" is not an action of this build - ignored"),
            ));
            continue;
        };
        let Some(chord) = ShortcutChord::parse(chord_text) else {
            notes.push(LogLine::new(
                LogKind::Error,
                format!(
                    "shortcut {id} = \"{chord_text}\" is not a key chord - {id} keeps {}",
                    bindings.chord(action).to_text()
                ),
            ));
            continue;
        };
        match bindings.with(action, chord) {
            Ok(next) => bindings = next,
            Err(owner) => notes.push(LogLine::new(
                LogKind::Error,
                format!(
                    "shortcut {id} = \"{chord_text}\" is already the shortcut of {} - {id} keeps {}",
                    owner.id(),
                    bindings.chord(action).to_text()
                ),
            )),
        }
    }

    Ok((bindings, notes))
}

/// The text of the shortcut file that records `bindings`.
pub(crate) fn to_text(bindings: ShortcutBindings) -> Result<String> {
    let file = ShortcutFile {
        version: SHORTCUTS_VERSION,
        shortcuts: bindings
            .entries()
            .map(|(action, chord)| (action.id().to_owned(), chord.to_text()))
            .collect(),
    };
    let body = toml::to_string_pretty(&file)
        .map_err(|error| anyhow!("serializing the keyboard shortcuts: {error}"))?;
    Ok(format!("{FILE_HEADER}{body}"))
}

/// The user's shortcut file: what it holds, where it is, and how to write it.
///
/// Loaded once, before the window exists. Only the command bus writes it - through
/// `Effect::Shortcuts`, when a binding really changed - so a `shortcut set` line and
/// an edit in the dialog end up in the file the same way.
#[derive(Resource, Debug)]
pub(crate) struct ShortcutStore {
    /// The live file, `None` when the platform gave no configuration folder.
    file: Option<PathBuf>,
    /// The bindings the file holds.
    bindings: ShortcutBindings,
    /// What reading the file found, reported once in the console.
    status: Vec<LogLine>,
}

impl ShortcutStore {
    /// Reads the shortcut file of `folder`, creating it from the defaults on the
    /// first start.
    pub(crate) fn load(folder: Option<&Path>) -> Self {
        let mut store = Self {
            file: None,
            bindings: ShortcutBindings::defaults(),
            status: Vec::new(),
        };
        let Some(folder) = folder else {
            return store;
        };
        let path = folder.join(SHORTCUTS_FILE);
        store.file = Some(path.clone());

        match std::fs::read_to_string(&path) {
            Ok(text) => match parse(&text) {
                Ok((bindings, notes)) => {
                    store.bindings = bindings;
                    store.status = notes;
                }
                Err(error) => {
                    let kept = keep_backup(&path);
                    let kept = if kept {
                        " - the previous file was kept next to it as .bak"
                    } else {
                        ""
                    };
                    store.status.push(LogLine::new(
                        LogKind::Error,
                        format!("keyboard shortcuts unreadable, defaults in use: {error}{kept}"),
                    ));
                }
            },
            // The first start: the file is created from the defaults, so the mapping
            // exists on disk and can be edited by hand.
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                let created = to_text(store.bindings)
                    .and_then(|text| write_text(&path, &text))
                    .map(|()| {
                        LogLine::new(
                            LogKind::Info,
                            format!("keyboard shortcuts created in {}", path.display()),
                        )
                    })
                    .unwrap_or_else(|error| {
                        LogLine::new(
                            LogKind::Error,
                            format!("keyboard shortcuts not saved: {error:#}"),
                        )
                    });
                store.status.push(created);
            }
            Err(error) => store.status.push(LogLine::new(
                LogKind::Error,
                format!("keyboard shortcuts unreadable, defaults in use: {error}"),
            )),
        }

        store
    }

    /// The bindings the file holds, as the application starts with them.
    pub(crate) fn bindings(&self) -> ShortcutBindings {
        self.bindings
    }

    /// What reading the file found, one line per problem.
    pub(crate) fn status(&self) -> &[LogLine] {
        &self.status
    }

    /// Records `bindings` and writes the file.
    ///
    /// The write happens with the change instead of on the save throttle: a binding
    /// is a discrete gesture, never a value dragged over frames.
    ///
    /// # Errors
    ///
    /// Fails when the platform has no configuration folder or the file cannot be
    /// written; the caller prints the line.
    pub(crate) fn save(&mut self, bindings: ShortcutBindings) -> Result<PathBuf> {
        self.bindings = bindings;
        let Some(path) = self.file.clone() else {
            return Err(anyhow!(
                "keyboard shortcuts are not saved: this platform has no configuration folder"
            ));
        };
        write_text(&path, &to_text(bindings)?)?;
        Ok(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shipped_default_file_names_every_action_with_its_default_chord() {
        // The file a user reads is the table the code runs with: every action, its
        // default chord, and nothing else.
        let file = read_file(DEFAULT_FILE).expect("the shipped default file parses");
        assert_eq!(file.version, SHORTCUTS_VERSION);
        assert_eq!(file.shortcuts.len(), ShortcutAction::COUNT);
        for action in ShortcutAction::ALL {
            assert_eq!(
                file.shortcuts.get(action.id()),
                Some(&action.default_chord().to_text()),
                "the default file disagrees with {}",
                action.id()
            );
        }

        // ... and reading it produces exactly the defaults, with nothing to report.
        let (bindings, notes) = parse(DEFAULT_FILE).expect("the default file loads");
        assert_eq!(bindings, ShortcutBindings::defaults());
        assert!(notes.is_empty(), "{notes:?}");
    }

    #[test]
    fn a_file_overrides_the_defaults_and_reports_what_it_cannot_read() {
        let text = "version = 1\n\
                    \n\
                    [shortcuts]\n\
                    toggle-ortho = \"Ctrl+F8\"\n\
                    make-coffee = \"F9\"\n";
        let (bindings, notes) = parse(text).expect("the text parses");

        assert_eq!(
            bindings.chord(ShortcutAction::ToggleOrtho),
            ShortcutChord::parse("Ctrl+F8").unwrap()
        );
        // The unknown action is reported, and changes nothing else.
        assert_eq!(notes.len(), 1);
        assert_eq!(
            notes[0].text,
            "shortcut \"make-coffee\" is not an action of this build - ignored"
        );
    }

    #[test]
    fn an_unreadable_chord_keeps_the_default_and_says_so() {
        let text = "[shortcuts]\ntoggle-ortho = \"Hyper+F8\"\n";
        let (bindings, notes) = parse(text).expect("the text parses");

        assert_eq!(bindings, ShortcutBindings::defaults());
        assert_eq!(notes.len(), 1);
        assert!(
            notes[0].text.contains("is not a key chord"),
            "{:?}",
            notes[0]
        );
    }

    #[test]
    fn a_file_without_a_version_or_an_entry_keeps_the_defaults() {
        let (bindings, notes) = parse("").expect("an empty file parses");
        assert_eq!(bindings, ShortcutBindings::defaults());
        assert!(notes.is_empty());
    }

    #[test]
    fn the_text_of_the_bindings_reads_back() {
        let rebound = ShortcutBindings::defaults()
            .with(
                ShortcutAction::ToggleOrtho,
                ShortcutChord::parse("Ctrl+Shift+O").unwrap(),
            )
            .expect("the chord is free");

        let text = to_text(rebound).expect("serializing the bindings");
        assert!(text.starts_with('#'), "the file starts with its header");
        assert!(text.contains("toggle-ortho = \"Ctrl+Shift+O\""), "{text}");

        let (read, notes) = parse(&text).expect("the text reads back");
        assert_eq!(read, rebound);
        assert!(notes.is_empty());
    }

    #[test]
    fn the_store_creates_reads_and_rewrites_the_user_file() {
        let dir = TempDir::new("store");
        let path = dir.path().join(SHORTCUTS_FILE);

        // First start: the file is created from the defaults, and one line says so.
        let mut store = ShortcutStore::load(Some(dir.path()));
        assert_eq!(store.bindings(), ShortcutBindings::defaults());
        assert_eq!(store.status().len(), 1);
        assert_eq!(store.status()[0].kind, LogKind::Info);
        assert!(
            store.status()[0].text.contains("created"),
            "{:?}",
            store.status()
        );
        assert!(path.is_file(), "the file was not created");

        // A change is written with the change.
        let rebound = ShortcutBindings::defaults()
            .with(
                ShortcutAction::ToggleOrtho,
                ShortcutChord::parse("Ctrl+F8").unwrap(),
            )
            .expect("the chord is free");
        assert_eq!(store.save(rebound).expect("the file is written"), path);

        // ... and read back by the next start.
        let store = ShortcutStore::load(Some(dir.path()));
        assert_eq!(store.bindings(), rebound);
        assert!(store.status().is_empty(), "{:?}", store.status());
    }

    #[test]
    fn a_broken_user_file_keeps_a_copy_and_falls_back_to_the_defaults() {
        let dir = TempDir::new("broken");
        let path = dir.path().join(SHORTCUTS_FILE);
        std::fs::write(&path, "this is [ not toml").expect("writing the broken file");

        let store = ShortcutStore::load(Some(dir.path()));
        assert_eq!(store.bindings(), ShortcutBindings::defaults());
        assert_eq!(store.status().len(), 1);
        assert_eq!(store.status()[0].kind, LogKind::Error);
        // The text the user wrote is kept next to the file.
        assert!(dir.path().join("shortcuts.toml.bak").is_file());
    }

    /// A folder of this test's own, removed when the test ends.
    struct TempDir(PathBuf);

    impl TempDir {
        /// Creates a folder named after the test and the process.
        fn new(tag: &str) -> Self {
            let unique = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("the clock is after the epoch")
                .as_nanos();
            let path = std::env::temp_dir().join(format!(
                "rfea-shortcuts-{tag}-{}-{unique}",
                std::process::id()
            ));
            std::fs::create_dir_all(&path).expect("creating the temporary folder");
            Self(path)
        }

        /// The folder itself.
        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
}
