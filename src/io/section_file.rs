//! The **user section library**: beam profiles the user saved, one TOML file each.
//!
//! The library lives in a folder next to the settings (`user_settings/sections/`), one
//! `<slug>.toml` per entry: the same record a project document writes under `[[sections]]`, with
//! the `id` the model attributed left out and a `version` on top. [`SectionFile`] is that record
//! and [`UserSections`] is the folder, read once at startup and re-read by the dispatcher after
//! every write - listing the library is a command over memory, never disk I/O on the path the
//! GUI draws on.
//!
//! `section user save` writes the open draft there (outline, mesh and construction curves
//! together), `section user add` restores an entry into the model under a fresh id (the mesh is
//! checked against the outline on the way in, exactly as a project document's is),
//! `section user export` stores a section of the model and `section user delete` removes the
//! file. `docs/sections.md` is the user-facing reference.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{Result, anyhow};
use bevy::prelude::Resource;
use serde::{Deserialize, Serialize};

use crate::app::persist::{one_line, sections_folder, write_text};
use crate::command::{LogKind, LogLine};
use crate::io::project::{
    EdgeRecord, LoopRecord, MeshRecord, ProjectError, SectionRecord, section_of,
};
use crate::model::units::{SECTION_UNIT, format_length};
use crate::model::{Section, SectionId, Shape};

/// Version of a section file's schema.
///
/// Version 1 is the first one: `name`, the `shape` + `definition` recipe, the `contours` outline
/// and the optional `mesh` and `construction` records of a project section, without its `id`.
pub(crate) const SECTION_FILE_VERSION: u32 = 1;

/// Extension every library entry carries.
const SECTION_FILE_EXTENSION: &str = "toml";

/// Comment a section file starts with.
const FILE_HEADER: &str = "# rFEA user section - see docs/sections.md\n\
                           # One file per section of the user library; `section user` in rFEA\n\
                           # lists, adds and deletes them.\n\n";

/// What `section user list` says while the library holds nothing.
pub(crate) const NO_USER_SECTIONS: &str = "no user section in the library";

/// One section of the user library, as a command sees it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LibraryEntry {
    /// The name the file carries - unique in the library.
    pub(crate) name: String,
    /// The profile as the console spells it, e.g. `round d=20` or `custom`.
    pub(crate) profile: String,
}

/// One file of the user library: the section a project document would write, minus its `id`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub(crate) struct SectionFile {
    /// Schema version, so a file from a newer rFEA is refused instead of misread.
    pub(crate) version: u32,
    /// The name the user saved it under - unique in the library.
    pub(crate) name: String,
    /// The parametric family it was built from, e.g. `pipe`, or `custom`.
    pub(crate) shape: Option<String>,
    /// The dimension table, in metres, spelled as the command spells it.
    pub(crate) definition: BTreeMap<String, f64>,
    /// The outline, in metres.
    pub(crate) contours: Vec<LoopRecord>,
    /// The tessellation of the outline, when it carries one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) mesh: Option<MeshRecord>,
    /// The construction curves of a custom section, in metres.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(crate) construction: Vec<EdgeRecord>,
}

impl SectionFile {
    /// The library entry of `section`, as the user library stores it.
    pub(crate) fn of(section: &Section) -> Self {
        let record = SectionRecord::from(section);
        Self {
            version: SECTION_FILE_VERSION,
            name: record.name,
            shape: record.shape,
            definition: record.definition,
            contours: record.contours,
            mesh: record.mesh,
            construction: record.construction,
        }
    }

    /// The section this entry describes, under `id` and `name`.
    ///
    /// The entry goes through the project document's own reader (`section_of`), so a section
    /// that comes from the library is validated exactly like one that comes from a file: a known
    /// shape, its dimensions, an outline that encloses an area, and a stored mesh that covers it.
    ///
    /// # Errors
    ///
    /// [`ProjectError`] when the entry does not describe a section this build reads.
    pub(crate) fn restore_section(
        &self,
        id: SectionId,
        name: String,
    ) -> Result<Section, ProjectError> {
        section_of(SectionRecord {
            id: id.get(),
            name,
            shape: self.shape.clone(),
            definition: self.definition.clone(),
            contours: self.contours.clone(),
            mesh: self.mesh.clone(),
            construction: self.construction.clone(),
        })
    }

    /// The profile as the console spells it: the family token with its dimensions in millimetres,
    /// e.g. `round d=20`, or `custom` for a drawn outline.
    pub(crate) fn profile_text(&self) -> String {
        let Some(token) = self.shape.as_deref() else {
            return "section".to_owned();
        };
        let mut text = token.to_owned();
        let pairs: Vec<(&str, f64)> = match Shape::from_token(token) {
            Some(shape) => shape
                .dimensions()
                .iter()
                .filter_map(|dimension| {
                    self.definition
                        .get(dimension.name)
                        .map(|value| (dimension.name, *value))
                })
                .collect(),
            None => self
                .definition
                .iter()
                .map(|(name, value)| (name.as_str(), *value))
                .collect(),
        };
        for (name, value) in pairs {
            text.push(' ');
            text.push_str(name);
            text.push('=');
            text.push_str(&format_length(SECTION_UNIT, value));
        }
        text
    }
}

/// The text of the section file that records `file`, with the header and this build's version.
fn to_text(file: &SectionFile) -> Result<String> {
    let mut file = file.clone();
    file.version = SECTION_FILE_VERSION;
    let body = toml::to_string_pretty(&file)
        .map_err(|error| anyhow!("serializing the section: {error}"))?;
    Ok(format!("{FILE_HEADER}{body}"))
}

/// Reads `text` into a section file, refusing one from a newer rFEA or one without a name.
fn parse(text: &str) -> Result<SectionFile> {
    let file = toml::from_str::<SectionFile>(text)
        .map_err(|error| anyhow!("{}", one_line(&format!("{error:#}"))))?;
    if file.version > SECTION_FILE_VERSION {
        return Err(anyhow!(
            "the section file is from a newer rFEA (version {}, this build reads \
             {SECTION_FILE_VERSION})",
            file.version
        ));
    }
    if file.name.trim().is_empty() {
        return Err(anyhow!("the section file carries no name"));
    }
    Ok(file)
}

/// The file stem a section name is stored under: lowercase ASCII letters and digits, runs of
/// anything else as one `-` (`IPE 200` -> `ipe-200`). A name that is a Windows device name is
/// prefixed so it can be a file on every platform.
pub(crate) fn slug(name: &str) -> String {
    let mut out = String::new();
    for ch in name.trim().chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
    }
    while out.ends_with('-') {
        out.pop();
    }
    if out.is_empty() {
        out.push_str("section");
    }
    if is_device_name(&out) {
        out.insert_str(0, "section-");
    }
    out
}

/// Whether `stem` is a device name Windows refuses as a file stem.
fn is_device_name(stem: &str) -> bool {
    const RESERVED: [&str; 4] = ["con", "prn", "aux", "nul"];
    if RESERVED.contains(&stem) {
        return true;
    }
    let digits = stem
        .strip_prefix("com")
        .or_else(|| stem.strip_prefix("lpt"));
    matches!(digits, Some(digits) if digits.len() == 1 && digits.as_bytes()[0].is_ascii_digit())
}

/// One entry of the library as it sits on disk.
#[derive(Debug, Clone)]
struct Stored {
    /// What a command sees of it.
    entry: LibraryEntry,
    /// The file it lives in.
    file: PathBuf,
}

/// The user's section library: the `sections/` folder beside `current.toml` and what it holds.
///
/// Loaded once at startup and re-read by the dispatcher after every write, so the command layer
/// lists it from `CommandContext` and the dialog draws it from memory. Nothing here is part of
/// the model: saving a section into the library changes no project, and is never an undo entry.
#[derive(Resource, Debug, Default)]
pub(crate) struct UserSections {
    /// The `user_settings/sections/` folder, `None` when the platform gave no configuration
    /// folder.
    folder: Option<PathBuf>,
    /// What the folder holds, by name.
    entries: Vec<Stored>,
}

impl UserSections {
    /// Reads the library of `folder` (the settings folder of the user).
    pub(crate) fn load(folder: Option<&Path>) -> Self {
        let mut library = Self {
            folder: folder.map(sections_folder),
            entries: Vec::new(),
        };
        let _ = library.refresh();
        library
    }

    /// The entries of the library, by name.
    pub(crate) fn entries(&self) -> Vec<LibraryEntry> {
        self.entries
            .iter()
            .map(|stored| stored.entry.clone())
            .collect()
    }

    /// Re-reads the folder, answering one console line per file that could not be read.
    pub(crate) fn refresh(&mut self) -> Vec<LogLine> {
        self.entries.clear();
        let mut notes = Vec::new();
        let Some(folder) = self.folder.clone() else {
            return notes;
        };
        let listing = match std::fs::read_dir(&folder) {
            Ok(listing) => listing,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return notes,
            Err(error) => {
                notes.push(LogLine::new(
                    LogKind::Error,
                    format!(
                        "the section library {} is unreadable: {error}",
                        folder.display()
                    ),
                ));
                return notes;
            }
        };
        for item in listing.flatten() {
            let path = item.path();
            if path.extension().and_then(|ext| ext.to_str()) != Some(SECTION_FILE_EXTENSION)
                || !path.is_file()
            {
                continue;
            }
            let text = match std::fs::read_to_string(&path) {
                Ok(text) => text,
                Err(error) => {
                    notes.push(LogLine::new(
                        LogKind::Error,
                        format!("user section {} is unreadable: {error}", path.display()),
                    ));
                    continue;
                }
            };
            match parse(&text) {
                Ok(file) => {
                    if let Some(taken) = self
                        .entries
                        .iter()
                        .find(|stored| stored.entry.name == file.name)
                    {
                        notes.push(LogLine::new(
                            LogKind::Error,
                            format!(
                                "user section {} skipped: \"{}\" is already in {}",
                                path.display(),
                                file.name,
                                taken.file.display()
                            ),
                        ));
                        continue;
                    }
                    let profile = file.profile_text();
                    self.entries.push(Stored {
                        entry: LibraryEntry {
                            name: file.name,
                            profile,
                        },
                        file: path,
                    });
                }
                Err(error) => notes.push(LogLine::new(
                    LogKind::Error,
                    format!("user section {} skipped: {error}", path.display()),
                )),
            }
        }
        self.entries.sort_by(|a, b| {
            a.entry
                .name
                .to_lowercase()
                .cmp(&b.entry.name.to_lowercase())
                .then_with(|| a.entry.name.cmp(&b.entry.name))
        });
        notes
    }

    /// The entry named `name`, or why the library holds none.
    fn stored(&self, name: &str) -> Result<&Stored> {
        self.entries
            .iter()
            .find(|stored| stored.entry.name == name)
            .ok_or_else(|| missing(name))
    }

    /// Reads the entry named `name`.
    ///
    /// # Errors
    ///
    /// Fails when the library holds no such section or its file cannot be read back.
    pub(crate) fn read(&self, name: &str) -> Result<SectionFile> {
        let stored = self.stored(name)?;
        let text = std::fs::read_to_string(&stored.file)
            .map_err(|error| anyhow!("{} is unreadable: {error}", stored.file.display()))?;
        parse(&text)
    }

    /// The file `name` is written to: the one its entry already lives in, or a fresh
    /// `<slug>.toml` - with the next free suffix when that slug belongs to another entry.
    fn file_for(&self, folder: &Path, name: &str) -> PathBuf {
        if let Some(stored) = self.entries.iter().find(|stored| stored.entry.name == name) {
            return stored.file.clone();
        }
        let stem = slug(name);
        let mut candidate = folder.join(format!("{stem}.{SECTION_FILE_EXTENSION}"));
        let mut suffix = 2;
        while candidate.exists() || self.entries.iter().any(|stored| stored.file == candidate) {
            candidate = folder.join(format!("{stem}-{suffix}.{SECTION_FILE_EXTENSION}"));
            suffix += 1;
        }
        candidate
    }

    /// Writes `file` into the library under `name`, replacing the entry that name already has.
    ///
    /// Answers the file it wrote and whether it replaced an entry of that name.
    ///
    /// # Errors
    ///
    /// Fails when there is no user folder, the folder cannot be created or the file cannot be
    /// written.
    pub(crate) fn save(&mut self, name: &str, file: &SectionFile) -> Result<(PathBuf, bool)> {
        let folder = self.folder.clone().ok_or_else(no_folder)?;
        std::fs::create_dir_all(&folder).map_err(|error| {
            anyhow!(
                "the section folder {} cannot be created: {error}",
                folder.display()
            )
        })?;
        let replaced = self.entries.iter().any(|stored| stored.entry.name == name);
        let mut stored = file.clone();
        stored.name = name.to_owned();
        let text = to_text(&stored)?;
        let path = self.file_for(&folder, name);
        write_text(&path, &text)?;
        let _ = self.refresh();
        Ok((path, replaced))
    }

    /// Removes the entry named `name` from the library.
    ///
    /// # Errors
    ///
    /// Fails when the library holds no such section or its file cannot be removed.
    pub(crate) fn delete(&mut self, name: &str) -> Result<()> {
        let file = self.stored(name)?.file.clone();
        std::fs::remove_file(&file)
            .map_err(|error| anyhow!("{} cannot be removed: {error}", file.display()))?;
        let _ = self.refresh();
        Ok(())
    }
}

/// Why the library holds no entry named `name`.
fn missing(name: &str) -> anyhow::Error {
    anyhow!("no user section \"{name}\" - type \"section user list\" to read the library")
}

/// Why a section cannot be saved: the platform gave no configuration folder.
fn no_folder() -> anyhow::Error {
    anyhow!("no user folder is available to hold the section library")
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU32, Ordering};

    use bevy::math::DVec2;

    use super::*;
    use crate::model::{Contours, Dimensions, Edge, Loop, Tessellation, TessellationSettings};

    /// A folder the test owns and removes when it is dropped.
    struct TempFolder(PathBuf);

    impl TempFolder {
        fn new(name: &str) -> Self {
            static COUNTER: AtomicU32 = AtomicU32::new(0);
            let unique = COUNTER.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "rfea-sections-{name}-{}-{unique}",
                std::process::id()
            ));
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir_all(&path).expect("the temporary folder is writable");
            Self(path)
        }
    }

    impl Drop for TempFolder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// The 100 x 100 mm square as the closed loop a custom section stores.
    fn square_contours() -> Contours {
        let corners = [
            DVec2::new(0.0, 0.0),
            DVec2::new(0.1, 0.0),
            DVec2::new(0.1, 0.1),
            DVec2::new(0.0, 0.1),
        ];
        let edges = (0..4)
            .map(|index| Edge::line(corners[index], corners[(index + 1) % 4]))
            .collect();
        Contours::of(vec![Loop { edges }])
    }

    /// The square as a custom section with its tessellation and one construction curve.
    fn square_section() -> Section {
        let contours = square_contours();
        let mesh = Tessellation::from_contours(&contours, &TessellationSettings::new(0.02))
            .expect("the square meshes");
        Section::new_custom(
            SectionId::new(7),
            "Drawn".to_owned(),
            contours,
            Some(mesh),
            vec![Edge::line(DVec2::new(0.0, 0.05), DVec2::new(0.1, 0.05))],
        )
        .expect("a drawn square is a section")
    }

    /// A round bar section named `name`.
    fn round_section(name: &str) -> Section {
        Section::new(
            SectionId::new(1),
            name.to_owned(),
            Shape::Round,
            Dimensions::of(Shape::Round, [("d", 0.02)]).expect("the dimensions fit"),
        )
        .expect("a round bar is a section")
    }

    #[test]
    fn a_custom_section_round_trips_through_the_library_with_its_mesh() {
        let folder = TempFolder::new("round-trip");
        let mut library = UserSections::load(Some(&folder.0));
        assert!(library.entries().is_empty(), "a fresh library is empty");

        let section = square_section();
        let (path, replaced) = library
            .save("Drawn", &SectionFile::of(&section))
            .expect("the section is saved");
        assert!(!replaced);
        assert_eq!(
            path.file_name().and_then(|name| name.to_str()),
            Some("drawn.toml")
        );

        // A second reader sees the entry with its profile, and reads the mesh back.
        let mut reread = UserSections::load(Some(&folder.0));
        assert!(reread.refresh().is_empty());
        assert_eq!(
            reread.entries(),
            [LibraryEntry {
                name: "Drawn".to_owned(),
                profile: "custom".to_owned(),
            }]
        );
        let file = reread.read("Drawn").expect("the entry reads back");
        let restored = file
            .restore_section(SectionId::new(9), "Drawn".to_owned())
            .expect("the entry is a section");
        assert_eq!(restored.geometry, section.geometry);
        assert_eq!(restored.tessellation, section.tessellation);
        assert_eq!(restored.construction, section.construction);
        assert_eq!(restored.shape, section.shape);

        // The file carries the mesh record and no id: it is a library entry, not a model record.
        let text = std::fs::read_to_string(&path).expect("the file is readable");
        assert!(text.contains("[mesh]"), "{text}");
        assert!(text.contains("triangles"), "{text}");
        assert!(!text.contains("id ="), "{text}");
        assert!(text.starts_with("# rFEA user section"), "{text}");
    }

    #[test]
    fn saving_the_same_name_replaces_its_file_and_a_taken_slug_takes_the_next_suffix() {
        let folder = TempFolder::new("slugs");
        let mut library = UserSections::load(Some(&folder.0));
        let bar = SectionFile::of(&round_section("Bar"));

        let (first, replaced) = library.save("Bar", &bar).expect("Bar is saved");
        assert!(!replaced);
        assert_eq!(
            first.file_name().and_then(|name| name.to_str()),
            Some("bar.toml")
        );

        // The same name replaces its own file - the library still holds one entry.
        let (again, replaced) = library.save("Bar", &bar).expect("Bar is replaced");
        assert!(replaced);
        assert_eq!(again, first);
        assert_eq!(library.entries().len(), 1);

        // Another name with the same slug gets the next free file, and both stay.
        let (second, replaced) = library.save("BAR", &bar).expect("BAR is saved");
        assert!(!replaced);
        assert_eq!(
            second.file_name().and_then(|name| name.to_str()),
            Some("bar-2.toml")
        );
        assert_eq!(library.entries().len(), 2);
        let bar = library
            .entries()
            .into_iter()
            .find(|entry| entry.name == "Bar")
            .expect("Bar is still in the library");
        assert_eq!(bar.profile, "round d=20");
    }

    #[test]
    fn deleting_removes_the_entry_and_an_unknown_name_is_refused() {
        let folder = TempFolder::new("delete");
        let mut library = UserSections::load(Some(&folder.0));
        let bar = SectionFile::of(&round_section("Bar"));
        library.save("Bar", &bar).expect("Bar is saved");

        library.delete("Bar").expect("Bar is deleted");
        assert!(library.entries().is_empty());
        assert!(!folder.0.join("bar.toml").exists());
        let error = library
            .delete("Bar")
            .expect_err("there is nothing left to delete");
        assert!(
            error.to_string().contains("no user section \"Bar\""),
            "{error}"
        );
        assert!(library.read("Bar").is_err());
    }

    #[test]
    fn a_newer_version_or_a_nameless_file_is_skipped_with_a_note() {
        let folder = TempFolder::new("versions");
        let sections = folder.0.join("sections");
        std::fs::create_dir_all(&sections).expect("the library folder is writable");
        std::fs::write(
            sections.join("future.toml"),
            "version = 99\nname = \"Future\"\n",
        )
        .expect("the file is written");
        std::fs::write(sections.join("nameless.toml"), "version = 1\n")
            .expect("the file is written");
        std::fs::write(sections.join("notes.txt"), "not a section").expect("the file is written");

        let mut library = UserSections::load(Some(&folder.0));
        let notes = library.refresh();
        assert!(library.entries().is_empty());
        assert_eq!(notes.len(), 2, "{notes:?}");
        assert!(
            notes.iter().any(|note| note.text.contains("newer rFEA")),
            "{notes:?}"
        );
        assert!(
            notes.iter().any(|note| note.text.contains("no name")),
            "{notes:?}"
        );
    }

    #[test]
    fn a_parametric_entry_restores_its_shape_and_a_torn_mesh_is_refused() {
        // A parametric profile keeps its family: `section user export` stores it and
        // `section user add` opens the section dialog on it again.
        let file = SectionFile::of(&round_section("Bar"));
        let restored = file
            .restore_section(SectionId::new(4), "Bar".to_owned())
            .expect("a round bar is a section");
        assert_eq!(restored.shape, Shape::Round);
        assert!((restored.properties.area - std::f64::consts::PI * 1e-4).abs() < 1e-12);

        // A stored mesh is checked against the outline exactly like a project document's: a
        // record that no longer covers the material is refused.
        let mut torn = SectionFile::of(&square_section());
        let triangles = &mut torn
            .mesh
            .as_mut()
            .expect("the square carries a mesh")
            .triangles;
        triangles.truncate(triangles.len() / 2);
        let error = torn
            .restore_section(SectionId::new(3), "Torn".to_owned())
            .expect_err("a torn mesh is refused");
        assert!(format!("{error}").contains("section 3"), "{error}");
    }

    #[test]
    fn a_name_that_is_a_windows_device_name_still_makes_a_file() {
        assert_eq!(slug("IPE 200"), "ipe-200");
        assert_eq!(slug("  Bar  "), "bar");
        assert_eq!(slug("!!!"), "section");
        assert_eq!(slug("con"), "section-con");
        assert_eq!(slug("Com1"), "section-com1");
        assert_eq!(slug("Console"), "console");
    }
}
