//! The **material libraries**: the default library shipped with rFEA and the user's own file.
//!
//! Two files, one format ([`MaterialLibraryFile`], `version = 1`):
//!
//! - the **default library** ([`DefaultMaterials`]), shipped in the asset root
//!   (`res/materials/default.toml`) with the software. It is **read-only**: the application
//!   reads it and never writes it;
//! - the **user library** ([`UserMaterials`]), the user's own file next to the settings
//!   (`user_settings/materials.toml`), editable by hand in the same format and written by
//!   `material user save|delete|export`. The folder is created on the first save.
//!
//! Both files are read once at startup and re-read by the dispatcher after every write, so
//! the command layer and the dialogs list a library from memory, never from disk on the path
//! the GUI draws on. Saving into the user library changes no project: it is never an undo
//! entry and never marks the document dirty. `docs/materials.md` is the user-facing reference.

use std::path::{Path, PathBuf};

use anyhow::{Result, anyhow};
use bevy::prelude::Resource;
use serde::{Deserialize, Serialize};

use crate::app::persist::{materials_file, one_line, write_text};
use crate::command::{LogKind, LogLine};
use crate::model::{Material, MaterialError, MaterialField, MaterialId};

/// Version of a material library file's schema.
///
/// Version 1 is the first one: `[[materials]]` records, each a name, an optional standard and
/// the nine characteristics in their engineering units.
pub(crate) const MATERIAL_LIBRARY_VERSION: u32 = 1;

/// File the shipped default library lives in, relative to the asset root (`res/`).
pub(crate) const DEFAULT_LIBRARY_FILE: &str = "materials/default.toml";

/// Comment every material library file starts with.
const FILE_HEADER: &str = "# rFEA material library - see docs/materials.md\n\
                           # Units: yield MPa, tensile MPa, young GPa, poisson -, shear GPa,\n\
                           #        density kg/m3, expansion 1e-6/K, conductivity W/(m*K),\n\
                           #        specific-heat J/(kg*K)\n\n";

/// What `material default list` says while the default library holds nothing.
pub(crate) const NO_DEFAULT_MATERIALS: &str = "no material in the default library";

/// What `material user list` says while the user library holds nothing.
pub(crate) const NO_USER_MATERIALS: &str = "no material in the user library";

/// Which of the two libraries a line or a dialog works on.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum MaterialLibrary {
    /// The library shipped with the software, read-only.
    #[default]
    Default,
    /// The user's own file beside the settings.
    User,
}

impl MaterialLibrary {
    /// Both libraries, in the order `help` and the menu list them.
    pub(crate) const ALL: [Self; 2] = [Self::Default, Self::User];

    /// Name used on the command line (`material library default`).
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Default => "default",
            Self::User => "user",
        }
    }

    /// Parses a [`Self::name`], ignoring case.
    pub(crate) fn from_name(text: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|library| library.name().eq_ignore_ascii_case(text))
    }
}

/// One entry of a library, as a command or a dialog sees it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LibraryEntry {
    /// The name the entry carries - unique in its library.
    pub(crate) name: String,
    /// The standard the material refers to, e.g. `EN 10025-2`.
    pub(crate) standard: Option<String>,
}

/// One material of a library file, in the engineering units the file documents.
///
/// The model keeps SI ([`Material`]); this record is what the file spells - the units the
/// `Materials` tab and `material set` use - so the numbers a user edits by hand in the file
/// are the numbers the fields show.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub(crate) struct MaterialEntry {
    /// Name of the material, unique in its library.
    pub(crate) name: String,
    /// The standard the material refers to, when it names one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) standard: Option<String>,
    /// Young's modulus, in GPa.
    pub(crate) young: f64,
    /// Poisson's ratio, dimensionless.
    pub(crate) poisson: f64,
    /// Shear modulus, in GPa.
    pub(crate) shear: f64,
    /// Density, in kg/m³.
    pub(crate) density: f64,
    /// Coefficient of thermal expansion, in 10⁻⁶/K.
    pub(crate) expansion: f64,
    /// Yield strength, in MPa.
    #[serde(rename = "yield")]
    pub(crate) yield_strength: f64,
    /// Tensile (ultimate) strength, in MPa.
    #[serde(rename = "tensile")]
    pub(crate) tensile_strength: f64,
    /// Thermal conductivity, in W/(m·K).
    pub(crate) conductivity: f64,
    /// Specific heat capacity, in J/(kg·K).
    pub(crate) specific_heat: f64,
}

impl MaterialEntry {
    /// The library entry of `material`, converted to the units the file spells.
    pub(crate) fn of(material: &Material) -> Self {
        Self {
            name: material.name.clone(),
            standard: material.standard.clone(),
            young: MaterialField::Young.to_unit(material.young),
            poisson: MaterialField::Poisson.to_unit(material.poisson),
            shear: MaterialField::Shear.to_unit(material.shear),
            density: MaterialField::Density.to_unit(material.density),
            expansion: MaterialField::Expansion.to_unit(material.expansion),
            yield_strength: MaterialField::Yield.to_unit(material.yield_strength),
            tensile_strength: MaterialField::Tensile.to_unit(material.tensile_strength),
            conductivity: MaterialField::Conductivity.to_unit(material.conductivity),
            specific_heat: MaterialField::SpecificHeat.to_unit(material.specific_heat),
        }
    }

    /// The material this entry describes, under `id`.
    ///
    /// The entry goes through [`Material::validated`], so a library file whose characteristics
    /// do not describe a usable material is refused instead of being loaded as one.
    ///
    /// # Errors
    ///
    /// [`MaterialError`] when the entry has no name or a characteristic fails its rule.
    pub(crate) fn to_material(&self, id: MaterialId) -> Result<Material, MaterialError> {
        let mut material = Material::new(id, self.name.clone()).with_standard(
            self.standard
                .clone()
                .filter(|standard| !standard.trim().is_empty()),
        );
        let values = [
            (MaterialField::Young, self.young),
            (MaterialField::Poisson, self.poisson),
            (MaterialField::Shear, self.shear),
            (MaterialField::Density, self.density),
            (MaterialField::Expansion, self.expansion),
            (MaterialField::Yield, self.yield_strength),
            (MaterialField::Tensile, self.tensile_strength),
            (MaterialField::Conductivity, self.conductivity),
            (MaterialField::SpecificHeat, self.specific_heat),
        ];
        for (field, typed) in values {
            material = material.with_field(field, field.to_si(typed));
        }
        material.validated()?;
        Ok(material)
    }

    /// The engineering-unit value of `field` - the number the library table shows, filters and
    /// sorts by.
    pub(crate) fn value(&self, field: MaterialField) -> f64 {
        match field {
            MaterialField::Young => self.young,
            MaterialField::Poisson => self.poisson,
            MaterialField::Shear => self.shear,
            MaterialField::Density => self.density,
            MaterialField::Expansion => self.expansion,
            MaterialField::Yield => self.yield_strength,
            MaterialField::Tensile => self.tensile_strength,
            MaterialField::Conductivity => self.conductivity,
            MaterialField::SpecificHeat => self.specific_heat,
        }
    }

    /// What a command or a dialog sees of the entry.
    pub(crate) fn entry(&self) -> LibraryEntry {
        LibraryEntry {
            name: self.name.clone(),
            standard: self.standard.clone(),
        }
    }
}

/// One material library file: the shipped default library and the user file share this record.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub(crate) struct MaterialLibraryFile {
    /// Schema version, so a file from a newer rFEA is refused instead of misread.
    pub(crate) version: u32,
    /// Every material of the library, in file order.
    pub(crate) materials: Vec<MaterialEntry>,
}

impl Default for MaterialLibraryFile {
    fn default() -> Self {
        Self {
            version: MATERIAL_LIBRARY_VERSION,
            materials: Vec::new(),
        }
    }
}

/// Why a library holds no entry named `name`.
fn missing(name: &str) -> anyhow::Error {
    anyhow!(
        "no material \"{name}\" in the library - list it with `material default list` or \
         `material user list`"
    )
}

/// The text of the library file that records `materials`, with the header and this build's
/// version.
fn to_text(materials: &[MaterialEntry]) -> Result<String> {
    let file = MaterialLibraryFile {
        version: MATERIAL_LIBRARY_VERSION,
        materials: materials.to_vec(),
    };
    let body = toml::to_string_pretty(&file)
        .map_err(|error| anyhow!("serializing the material library: {error}"))?;
    Ok(format!("{FILE_HEADER}{body}"))
}

/// Reads `text` into the entries of a library file, refusing one from a newer rFEA or an
/// unusable entry.
///
/// Every entry must carry a name, names must be unique in the file and the characteristics
/// must describe a material [`Material::validated`] accepts - checked on the way in, so a
/// typo in a hand-edited file is reported once instead of breaking `material load`.
fn parse(text: &str) -> Result<Vec<MaterialEntry>> {
    let file = toml::from_str::<MaterialLibraryFile>(text)
        .map_err(|error| anyhow!("{}", one_line(&format!("{error:#}"))))?;
    if file.version > MATERIAL_LIBRARY_VERSION {
        return Err(anyhow!(
            "the material file is from a newer rFEA (version {}, this build reads \
             {MATERIAL_LIBRARY_VERSION})",
            file.version
        ));
    }
    let mut entries: Vec<MaterialEntry> = Vec::with_capacity(file.materials.len());
    for entry in file.materials {
        if entry.name.trim().is_empty() {
            return Err(anyhow!("a material entry carries no name"));
        }
        if entries.iter().any(|other| other.name == entry.name) {
            return Err(anyhow!("\"{}\" is in the file twice", entry.name));
        }
        entry
            .to_material(MaterialId::new(1))
            .map_err(|error| anyhow!("material \"{}\": {error}", entry.name))?;
        entries.push(entry);
    }
    Ok(entries)
}

/// Sorts the entries the way the lists print them: by lowercase name, then by name, so
/// `A572 Gr 42` comes before `S235` whatever the file order is.
fn sort_entries(entries: &mut [MaterialEntry]) {
    entries.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then_with(|| a.name.cmp(&b.name))
    });
}

/// The default material library shipped with the software (`res/materials/default.toml`).
///
/// **Read-only**: the application never writes this file. It is read once at startup from the
/// asset root (so a packaged build uses the copy next to its executable) and re-read by
/// `material library default`, so a file the installation changed shows up.
#[derive(Resource, Debug, Default)]
pub(crate) struct DefaultMaterials {
    /// The file the library lives in (`<asset root>/materials/default.toml`).
    file: Option<PathBuf>,
    /// What the file holds, sorted by name.
    entries: Vec<MaterialEntry>,
}

impl DefaultMaterials {
    /// Reads the default library of the asset root `root`.
    pub(crate) fn load(root: &Path) -> Self {
        let mut library = Self {
            file: Some(root.join(DEFAULT_LIBRARY_FILE)),
            entries: Vec::new(),
        };
        let _ = library.refresh();
        library
    }

    /// The entries of the library, sorted by name.
    pub(crate) fn entries(&self) -> Vec<LibraryEntry> {
        self.entries.iter().map(MaterialEntry::entry).collect()
    }

    /// Every entry with all its characteristics, sorted by name - the table the material library
    /// dialog draws, borrowed rather than cloned on the pass.
    pub(crate) fn records(&self) -> &[MaterialEntry] {
        &self.entries
    }

    /// Re-reads the file, answering one console line when it is missing or unreadable.
    pub(crate) fn refresh(&mut self) -> Vec<LogLine> {
        self.entries.clear();
        let mut notes = Vec::new();
        let Some(file) = self.file.clone() else {
            return notes;
        };
        let text = match std::fs::read_to_string(&file) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                notes.push(LogLine::new(
                    LogKind::Error,
                    format!(
                        "the default material library {} is missing: {error}",
                        file.display()
                    ),
                ));
                return notes;
            }
            Err(error) => {
                notes.push(LogLine::new(
                    LogKind::Error,
                    format!(
                        "the default material library {} is unreadable: {error}",
                        file.display()
                    ),
                ));
                return notes;
            }
        };
        match parse(&text) {
            Ok(mut entries) => {
                sort_entries(&mut entries);
                self.entries = entries;
            }
            Err(error) => notes.push(LogLine::new(
                LogKind::Error,
                format!(
                    "the default material library {} is skipped: {error}",
                    file.display()
                ),
            )),
        }
        notes
    }

    /// The entry named `name`.
    ///
    /// # Errors
    ///
    /// Fails when the library holds no entry under that name.
    pub(crate) fn read(&self, name: &str) -> Result<MaterialEntry> {
        self.entries
            .iter()
            .find(|entry| entry.name == name)
            .cloned()
            .ok_or_else(|| missing(name))
    }
}

/// The user's material library: one editable file beside the settings
/// (`user_settings/materials.toml`), in the format the default library uses.
///
/// Loaded once at startup and re-read by the dispatcher after every write, so the command
/// layer lists it from `CommandContext` and the dialogs draw it from memory. Nothing here is
/// part of the model: saving a material into the library changes no project, and is never an
/// undo entry.
#[derive(Resource, Debug, Default)]
pub(crate) struct UserMaterials {
    /// The `user_settings/materials.toml` file, `None` when the platform gave no configuration
    /// folder.
    file: Option<PathBuf>,
    /// What the file holds, sorted by name.
    entries: Vec<MaterialEntry>,
}

impl UserMaterials {
    /// Reads the library file of the settings folder `folder`.
    pub(crate) fn load(folder: Option<&Path>) -> Self {
        let mut library = Self {
            file: folder.map(materials_file),
            entries: Vec::new(),
        };
        let _ = library.refresh();
        library
    }

    /// The entries of the library, sorted by name.
    pub(crate) fn entries(&self) -> Vec<LibraryEntry> {
        self.entries.iter().map(MaterialEntry::entry).collect()
    }

    /// Every entry with all its characteristics, sorted by name - the table the material library
    /// dialog draws, borrowed rather than cloned on the pass.
    pub(crate) fn records(&self) -> &[MaterialEntry] {
        &self.entries
    }

    /// Re-reads the file, answering one console line when it cannot be read.
    ///
    /// A file that does not exist yet is an empty library, not an error: the folder is created
    /// on the first save.
    pub(crate) fn refresh(&mut self) -> Vec<LogLine> {
        self.entries.clear();
        let mut notes = Vec::new();
        let Some(file) = self.file.clone() else {
            return notes;
        };
        let text = match std::fs::read_to_string(&file) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return notes,
            Err(error) => {
                notes.push(LogLine::new(
                    LogKind::Error,
                    format!(
                        "the user material library {} is unreadable: {error}",
                        file.display()
                    ),
                ));
                return notes;
            }
        };
        match parse(&text) {
            Ok(mut entries) => {
                sort_entries(&mut entries);
                self.entries = entries;
            }
            Err(error) => notes.push(LogLine::new(
                LogKind::Error,
                format!(
                    "the user material library {} is skipped: {error}",
                    file.display()
                ),
            )),
        }
        notes
    }

    /// The entry named `name`.
    ///
    /// # Errors
    ///
    /// Fails when the library holds no entry under that name.
    pub(crate) fn read(&self, name: &str) -> Result<MaterialEntry> {
        self.entries
            .iter()
            .find(|entry| entry.name == name)
            .cloned()
            .ok_or_else(|| missing(name))
    }

    /// Writes `entry` into the library under `name`, replacing the entry that name already has.
    ///
    /// Answers the file it wrote and whether it replaced an entry of that name.
    ///
    /// # Errors
    ///
    /// Fails when there is no user folder, the folder cannot be created or the file cannot be
    /// written.
    pub(crate) fn save(&mut self, name: &str, entry: &MaterialEntry) -> Result<(PathBuf, bool)> {
        let file = self.file.clone().ok_or_else(no_folder)?;
        let folder = file
            .parent()
            .ok_or_else(|| anyhow!("the material library {} has no folder", file.display()))?;
        std::fs::create_dir_all(folder).map_err(|error| {
            anyhow!(
                "the material folder {} cannot be created: {error}",
                folder.display()
            )
        })?;
        let mut stored = entry.clone();
        stored.name = name.to_owned();
        let replaced = match self
            .entries
            .iter_mut()
            .find(|existing| existing.name == name)
        {
            Some(existing) => {
                *existing = stored;
                true
            }
            None => {
                self.entries.push(stored);
                false
            }
        };
        sort_entries(&mut self.entries);
        write_text(&file, &to_text(&self.entries)?)?;
        let _ = self.refresh();
        Ok((file, replaced))
    }

    /// Removes the entry named `name` from the library file.
    ///
    /// # Errors
    ///
    /// Fails when the library holds no such entry or the file cannot be written.
    pub(crate) fn delete(&mut self, name: &str) -> Result<()> {
        let file = self.file.clone().ok_or_else(no_folder)?;
        let Some(index) = self.entries.iter().position(|entry| entry.name == name) else {
            return Err(missing(name));
        };
        self.entries.remove(index);
        write_text(&file, &to_text(&self.entries)?)?;
        let _ = self.refresh();
        Ok(())
    }
}

/// Why a material cannot be saved: the platform gave no configuration folder.
fn no_folder() -> anyhow::Error {
    anyhow!("no user folder is available to hold the material library")
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU32, Ordering};

    use super::*;

    /// A folder the test owns and removes when it is dropped.
    struct TempFolder(PathBuf);

    impl TempFolder {
        fn new(name: &str) -> Self {
            static COUNTER: AtomicU32 = AtomicU32::new(0);
            let unique = COUNTER.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "rfea-materials-{name}-{}-{unique}",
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

    /// A steel-like entry for the tests.
    fn steel_entry(name: &str) -> MaterialEntry {
        MaterialEntry {
            name: name.to_owned(),
            standard: Some("EN 10025-2".to_owned()),
            young: 210.0,
            poisson: 0.3,
            shear: 81.0,
            density: 7850.0,
            expansion: 12.0,
            yield_strength: 235.0,
            tensile_strength: 360.0,
            conductivity: 50.0,
            specific_heat: 450.0,
        }
    }

    #[test]
    fn the_shipped_default_library_holds_the_structural_steels() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("res")
            .join(DEFAULT_LIBRARY_FILE);
        let text = std::fs::read_to_string(&path).expect("the default library ships with rFEA");
        let entries = parse(&text).expect("the default library reads");
        let names: Vec<&str> = entries.iter().map(|entry| entry.name.as_str()).collect();
        for name in [
            "S235",
            "S275",
            "S355",
            "S420",
            "S460",
            "A572 Gr 42",
            "A572 Gr 50",
            "A572 Gr 55",
            "A572 Gr 60",
            "A572 Gr 65",
        ] {
            assert!(names.contains(&name), "{name} is missing from the library");
        }
        for entry in &entries {
            assert!(
                entry.standard.as_deref().is_some_and(|s| !s.is_empty()),
                "{} carries no standard",
                entry.name
            );
            // Every shipped grade carries both strengths, the tensile one above the yield one.
            assert!(
                entry.tensile_strength > entry.yield_strength,
                "{} has no tensile strength above its yield strength",
                entry.name
            );
        }

        let s235 = entries
            .iter()
            .find(|entry| entry.name == "S235")
            .expect("S235 is listed");
        let material = s235
            .to_material(MaterialId::new(1))
            .expect("S235 is usable");
        assert_eq!(material.standard.as_deref(), Some("EN 10025-2"));
        assert_eq!(material.young, 210e9);
        assert_eq!(material.yield_strength, 235e6);
        assert_eq!(material.tensile_strength, 360e6);
        assert!((material.expansion - 12e-6).abs() < 1e-15);

        let gr50 = entries
            .iter()
            .find(|entry| entry.name == "A572 Gr 50")
            .expect("A572 Gr 50 is listed");
        let material = gr50
            .to_material(MaterialId::new(2))
            .expect("Gr 50 is usable");
        assert_eq!(material.standard.as_deref(), Some("ASTM A572/A572M"));
        assert_eq!(material.young, 200e9);
        assert_eq!(material.yield_strength, 345e6);
        assert_eq!(material.tensile_strength, 450e6);
    }

    #[test]
    fn an_entry_round_trips_through_its_material_record() {
        let entry = steel_entry("S235");
        let material = entry.to_material(MaterialId::new(4)).expect("usable");
        assert_eq!(material.id, MaterialId::new(4));
        assert_eq!(material.name, "S235");
        assert_eq!(material.standard.as_deref(), Some("EN 10025-2"));
        assert_eq!(material.density, 7850.0);
        assert_eq!(material.conductivity, 50.0);
        assert_eq!(material.specific_heat, 450.0);
        let back = MaterialEntry::of(&material);
        assert_eq!(back.name, entry.name);
        assert_eq!(back.standard, entry.standard);
        assert!((back.young - entry.young).abs() < 1e-9);
        assert!((back.shear - entry.shear).abs() < 1e-9);
        assert!((back.expansion - entry.expansion).abs() < 1e-9);
        assert!((back.yield_strength - entry.yield_strength).abs() < 1e-9);
    }

    #[test]
    fn a_material_round_trips_through_the_user_library_file() {
        let folder = TempFolder::new("user-file");
        let mut library = UserMaterials::load(Some(&folder.0));
        assert!(library.entries().is_empty(), "a fresh library is empty");

        let (path, replaced) = library
            .save("MySteel", &steel_entry("Ignored"))
            .expect("the material is saved");
        assert!(!replaced);
        assert_eq!(path, materials_file(&folder.0));
        let text = std::fs::read_to_string(&path).expect("the file is readable");
        assert!(text.starts_with("# rFEA material library"), "{text}");
        assert!(text.contains("[[materials]]"), "{text}");
        assert!(text.contains("name = \"MySteel\""), "{text}");
        assert!(text.contains("yield = 235.0"), "{text}");
        assert!(text.contains("tensile = 360.0"), "{text}");
        assert!(text.contains("specific-heat = 450.0"), "{text}");

        // Another reader sees the entry and converts it to SI.
        let reread = UserMaterials::load(Some(&folder.0));
        assert_eq!(
            reread.entries(),
            [LibraryEntry {
                name: "MySteel".to_owned(),
                standard: Some("EN 10025-2".to_owned()),
            }]
        );
        let material = reread
            .read("MySteel")
            .expect("the entry reads back")
            .to_material(MaterialId::new(1))
            .expect("the entry is usable");
        assert_eq!(material.young, 210e9);
        assert_eq!(material.yield_strength, 235e6);

        // The same name replaces its entry; another name is appended.
        let (again, replaced) = library
            .save("MySteel", &steel_entry("MySteel"))
            .expect("MySteel is replaced");
        assert!(replaced);
        assert_eq!(again, path);
        assert_eq!(library.entries().len(), 1);
        library
            .save("A-Steel", &steel_entry("A-Steel"))
            .expect("A-Steel is saved");
        let names: Vec<String> = library
            .entries()
            .into_iter()
            .map(|entry| entry.name)
            .collect();
        assert_eq!(names, ["A-Steel", "MySteel"]);
    }

    #[test]
    fn deleting_removes_the_entry_from_the_file_and_an_unknown_name_is_refused() {
        let folder = TempFolder::new("user-delete");
        let mut library = UserMaterials::load(Some(&folder.0));
        library
            .save("MySteel", &steel_entry("MySteel"))
            .expect("MySteel is saved");
        library.delete("MySteel").expect("MySteel is deleted");
        assert!(library.entries().is_empty());
        let text = std::fs::read_to_string(materials_file(&folder.0)).expect("the file stays");
        assert!(!text.contains("MySteel"), "{text}");
        let error = library
            .delete("MySteel")
            .expect_err("there is nothing left to delete");
        assert!(
            error.to_string().contains("no material \"MySteel\""),
            "{error}"
        );
        assert!(library.read("MySteel").is_err());
    }

    #[test]
    fn a_newer_version_or_a_broken_entry_is_skipped_with_a_note() {
        // A newer schema, a nameless entry, a duplicate name and a zero Young modulus: each is
        // refused, with a note that names what is wrong.
        let cases = [
            (
                "version = 99\n[[materials]]\nname = \"Future\"\n",
                "newer rFEA",
            ),
            ("version = 1\n[[materials]]\nname = \"\"\n", "no name"),
            (
                "version = 1\n[[materials]]\nname = \"A\"\nyoung = 210.0\npoisson = 0.3\n\
                 shear = 81.0\ndensity = 7850.0\nspecific-heat = 450.0\n\
                 [[materials]]\nname = \"A\"\nyoung = 210.0\npoisson = 0.3\nshear = 81.0\n\
                 density = 7850.0\nspecific-heat = 450.0\n",
                "twice",
            ),
            (
                "version = 1\n[[materials]]\nname = \"A\"\nyoung = 0.0\npoisson = 0.3\n\
                 shear = 81.0\ndensity = 7850.0\nspecific-heat = 450.0\n",
                "must be greater than zero",
            ),
        ];
        for (text, needle) in cases {
            let error = parse(text).expect_err("the file is refused");
            assert!(error.to_string().contains(needle), "{needle}: {error}");
        }

        // The same note comes through the library: a broken file loads nothing and says why.
        let folder = TempFolder::new("user-broken");
        std::fs::write(materials_file(&folder.0), "version = 7\n").expect("the file is written");
        let mut library = UserMaterials::load(Some(&folder.0));
        let notes = library.refresh();
        assert!(library.entries().is_empty());
        assert_eq!(notes.len(), 1, "{notes:?}");
        assert!(notes[0].text.contains("newer rFEA"), "{notes:?}");
    }

    #[test]
    fn the_default_library_reports_a_missing_or_unreadable_file() {
        let folder = TempFolder::new("default-missing");
        let mut library = DefaultMaterials::load(&folder.0);
        assert!(library.entries().is_empty());
        let notes = library.refresh();
        assert_eq!(notes.len(), 1, "{notes:?}");
        assert!(notes[0].text.contains("is missing"), "{notes:?}");
        assert!(library.read("S235").is_err());

        // A broken default file is skipped whole, with its path in the note.
        std::fs::create_dir_all(folder.0.join("materials")).expect("the folder is writable");
        std::fs::write(folder.0.join(DEFAULT_LIBRARY_FILE), "version = 42\n")
            .expect("the file is written");
        let notes = library.refresh();
        assert_eq!(notes.len(), 1, "{notes:?}");
        assert!(notes[0].text.contains("is skipped"), "{notes:?}");
    }

    #[test]
    fn the_library_tokens_round_trip() {
        for library in MaterialLibrary::ALL {
            assert_eq!(MaterialLibrary::from_name(library.name()), Some(library));
        }
        assert_eq!(
            MaterialLibrary::from_name("USER"),
            Some(MaterialLibrary::User)
        );
        assert_eq!(MaterialLibrary::from_name("mine"), None);
        assert_eq!(
            MaterialLibrary::ALL.map(MaterialLibrary::name),
            ["default", "user"]
        );
    }
}
