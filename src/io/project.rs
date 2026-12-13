//! The rFEA project document: the model, the project settings and the reserved sections.
//!
//! `file open` / `file save` read and write one TOML file with a `.rfea` extension. The
//! document is versioned (`version`, [`PROJECT_VERSION`]), so a converter can migrate an
//! older file and a newer one is refused instead of being misread. What it holds:
//!
//! - the **geometry**: `[[groups]]`, `[[nodes]]` and `[[beams]]`, with the ids the model
//!   attributed (a beam names its ends and its group);
//! - the **project state** that belongs to the model rather than to the user: `[units]`
//!   (the display units) and `[grid]` (visibility, cell size, subdivision - the fading
//!   distance and the two greys stay in `current.toml`), plus `[model] current-group`;
//! - the **reserved sections** of the features that will consume the model - `[sections]`,
//!   `[materials]`, `[supports]`, `[loads]`, `[load-combos]`, `[joints]` and `[results]`.
//!   They are TOML tables this build does not interpret: it carries them through unchanged,
//!   so a file written by a later build keeps its content when this one saves it again.
//!
//! The format never holds view state (camera, colours, panels, selection) and never a user
//! setting. `docs/project-file.md` is the user-facing reference.
//!
//! Reading validates the whole document against the model's own rules
//! ([`Model::from_parts`]); writing is [`write_text`](crate::app::persist::write_text), the
//! atomic `.tmp` + rename every settings-like file uses.

use std::path::{Path, PathBuf};

use bevy::math::DVec3;
use bevy::prelude::*;
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::app::persist::write_text;
use crate::app::settings::{AngleUnit, ForceUnit, GridSettings, LengthUnit, UnitSettings};
use crate::model::{Beam, BeamId, DEFAULT_GROUP_COLOR, Group, GroupId, Model, Node, NodeId};

/// Schema version this build writes and reads.
///
/// A file carrying a higher number is refused, never guessed at: a converter migrates the
/// older direction, the application never has to read a layout it does not know.
pub(crate) const PROJECT_VERSION: u32 = 1;

/// The file extension of a project document, without the dot.
pub(crate) const PROJECT_EXTENSION: &str = "rfea";

/// The name the save dialog starts from.
pub(crate) const PROJECT_FILE_NAME: &str = "project.rfea";

/// Header written above the TOML body, like the settings file's.
const PROJECT_HEADER: &str = "# rFEA project document - see docs/project-file.md\n";

/// Everything a project document holds.
///
/// Every field but `version` is optional in the file: an older document simply lacks the
/// keys that arrived later, and the reserved sections are written out empty until a feature
/// fills them (a file that never carried one simply omits it).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) struct ProjectFile {
    /// Schema version, so a file from a newer rFEA is refused instead of misread.
    pub(crate) version: u32,
    /// The display units of the project.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) units: Option<ProjectUnits>,
    /// The project-level part of the ground grid.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) grid: Option<ProjectGrid>,
    /// The model-wide values that are not geometry.
    #[serde(default)]
    pub(crate) model: ProjectModel,
    /// Every group, in id order.
    #[serde(default)]
    pub(crate) groups: Vec<GroupRecord>,
    /// Every node, in id order.
    #[serde(default)]
    pub(crate) nodes: Vec<NodeRecord>,
    /// Every beam, in id order.
    #[serde(default)]
    pub(crate) beams: Vec<BeamRecord>,
    /// Reserved: the future beam section records. Carried through unchanged.
    #[serde(default = "empty_table")]
    pub(crate) sections: toml::Value,
    /// Reserved: the future material records. Carried through unchanged.
    #[serde(default = "empty_table")]
    pub(crate) materials: toml::Value,
    /// Reserved: the future node supports. Carried through unchanged.
    #[serde(default = "empty_table")]
    pub(crate) supports: toml::Value,
    /// Reserved: the future loads. Carried through unchanged.
    #[serde(default = "empty_table")]
    pub(crate) loads: toml::Value,
    /// Reserved: the future load combinations. Carried through unchanged.
    #[serde(default = "empty_table")]
    pub(crate) load_combos: toml::Value,
    /// Reserved: the future joints. Carried through unchanged.
    #[serde(default = "empty_table")]
    pub(crate) joints: toml::Value,
    /// Reserved: the future solver results. Carried through unchanged.
    #[serde(default = "empty_table")]
    pub(crate) results: toml::Value,
}

/// The empty table a reserved section starts as.
///
/// `toml::Value` rather than `toml::Table`, so a section can be a table (`[materials]`) or
/// an array of tables (`[[loads]]`) and is carried through exactly as it was read.
fn empty_table() -> toml::Value {
    toml::Value::Table(toml::Table::new())
}

/// The display units of a project, as the file spells them (`m`, `deg`, `kN`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub(crate) struct ProjectUnits {
    /// Length unit (`m`, `cm` or `mm`).
    pub(crate) length: String,
    /// Angle unit (`deg` or `rad`).
    pub(crate) angle: String,
    /// Force unit (`N`, `daN` or `kN`).
    pub(crate) force: String,
}

impl Default for ProjectUnits {
    fn default() -> Self {
        let units = UnitSettings::default();
        Self {
            length: units.length.name().to_owned(),
            angle: units.angle.name().to_owned(),
            force: units.force.name().to_owned(),
        }
    }
}

impl ProjectUnits {
    /// The units as the application holds them.
    ///
    /// # Errors
    ///
    /// [`ProjectError::Invalid`] naming the key and the accepted symbols when the file
    /// carries a unit the application does not know.
    fn into_settings(self) -> Result<UnitSettings, ProjectError> {
        let length = LengthUnit::from_name(&self.length).ok_or_else(|| {
            invalid(format!(
                "units length \"{}\" - expected {}",
                self.length,
                LengthUnit::EXPECTED_NAMES
            ))
        })?;
        let angle = AngleUnit::from_name(&self.angle).ok_or_else(|| {
            invalid(format!(
                "units angle \"{}\" - expected {}",
                self.angle,
                AngleUnit::EXPECTED_NAMES
            ))
        })?;
        let force = ForceUnit::from_name(&self.force).ok_or_else(|| {
            invalid(format!(
                "units force \"{}\" - expected {}",
                self.force,
                ForceUnit::EXPECTED_NAMES
            ))
        })?;
        Ok(UnitSettings {
            length,
            angle,
            force,
        })
    }
}

/// The project-level part of the ground grid: what is drawn and how, not how it looks.
///
/// The fading distance and the two line greys are user settings (`[grid]` of
/// `current.toml`); opening a project therefore merges these three values into the grid
/// the session already had.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub(crate) struct ProjectGrid {
    /// Whether the grid is drawn at all.
    pub(crate) visible: bool,
    /// Size of one minor cell in world units.
    pub(crate) cell: f32,
    /// Number of minor cells between two major lines.
    pub(crate) subdivision: u32,
}

impl Default for ProjectGrid {
    fn default() -> Self {
        let grid = GridSettings::default();
        Self {
            visible: grid.visible,
            cell: grid.scale(),
            subdivision: grid.subdivision(),
        }
    }
}

impl ProjectGrid {
    /// The project-level fields of the live grid.
    fn of(grid: GridSettings) -> Self {
        Self {
            visible: grid.visible,
            cell: grid.scale(),
            subdivision: grid.subdivision(),
        }
    }
}

/// The model-wide values a document holds beside the geometry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub(crate) struct ProjectModel {
    /// The group a member created next joins; a missing or unknown id falls back to the
    /// lowest group.
    pub(crate) current_group: Option<u64>,
}

/// One group of the document.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub(crate) struct GroupRecord {
    /// The id the model attributed to it.
    pub(crate) id: u64,
    /// The unique name the user gave it.
    pub(crate) name: String,
    /// The colour every member of the group is painted with.
    pub(crate) color: [u8; 3],
}

impl Default for GroupRecord {
    fn default() -> Self {
        Self {
            id: 0,
            name: String::new(),
            color: DEFAULT_GROUP_COLOR,
        }
    }
}

impl From<&Group> for GroupRecord {
    fn from(group: &Group) -> Self {
        Self {
            id: group.id.get(),
            name: group.name.clone(),
            color: group.color,
        }
    }
}

/// One node of the document, in SI metres.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub(crate) struct NodeRecord {
    /// The id the model attributed to it.
    pub(crate) id: u64,
    /// Position along `X`, in metres.
    pub(crate) x: f64,
    /// Position along `Y`, in metres.
    pub(crate) y: f64,
    /// Position along `Z`, in metres.
    pub(crate) z: f64,
}

impl From<&Node> for NodeRecord {
    fn from(node: &Node) -> Self {
        Self {
            id: node.id.get(),
            x: node.position.x,
            y: node.position.y,
            z: node.position.z,
        }
    }
}

/// One member of the document: two node ids, a group and an orientation.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub(crate) struct BeamRecord {
    /// The id the model attributed to it.
    pub(crate) id: u64,
    /// The node it starts at.
    pub(crate) start: u64,
    /// The node it ends at.
    pub(crate) end: u64,
    /// The group whose colour paints it.
    pub(crate) group: u64,
    /// Rotation about its own axis, in radians, measured from the horizontal.
    pub(crate) orientation: f64,
}

impl From<&Beam> for BeamRecord {
    fn from(beam: &Beam) -> Self {
        Self {
            id: beam.id.get(),
            start: beam.start.get(),
            end: beam.end.get(),
            group: beam.group.get(),
            orientation: beam.orientation,
        }
    }
}

/// The reserved sections of the document, carried from one save to the next.
///
/// This build does not interpret them; it only makes sure a file written by a build that
/// does keeps its content when this one opens and saves it again.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ReservedSections {
    /// Future beam section records.
    pub(crate) sections: toml::Value,
    /// Future material records.
    pub(crate) materials: toml::Value,
    /// Future node supports.
    pub(crate) supports: toml::Value,
    /// Future loads.
    pub(crate) loads: toml::Value,
    /// Future load combinations.
    pub(crate) load_combos: toml::Value,
    /// Future joints.
    pub(crate) joints: toml::Value,
    /// Future solver results.
    pub(crate) results: toml::Value,
}

impl Default for ReservedSections {
    fn default() -> Self {
        Self {
            sections: empty_table(),
            materials: empty_table(),
            supports: empty_table(),
            loads: empty_table(),
            load_combos: empty_table(),
            joints: empty_table(),
            results: empty_table(),
        }
    }
}

impl ProjectFile {
    /// The document of `model`, with the project state and the reserved sections to keep.
    pub(crate) fn from_model(
        model: &Model,
        units: UnitSettings,
        grid: GridSettings,
        reserved: ReservedSections,
    ) -> Self {
        Self {
            version: PROJECT_VERSION,
            units: Some(ProjectUnits {
                length: units.length.name().to_owned(),
                angle: units.angle.name().to_owned(),
                force: units.force.name().to_owned(),
            }),
            grid: Some(ProjectGrid::of(grid)),
            model: ProjectModel {
                current_group: Some(model.current_group().get()),
            },
            groups: model.groups().map(GroupRecord::from).collect(),
            nodes: model.nodes().map(NodeRecord::from).collect(),
            beams: model.beams().map(BeamRecord::from).collect(),
            sections: reserved.sections,
            materials: reserved.materials,
            supports: reserved.supports,
            loads: reserved.loads,
            load_combos: reserved.load_combos,
            joints: reserved.joints,
            results: reserved.results,
        }
    }

    /// The reserved tables, to hand to [`Self::from_model`] on the next save.
    pub(crate) fn reserved(&self) -> ReservedSections {
        ReservedSections {
            sections: self.sections.clone(),
            materials: self.materials.clone(),
            supports: self.supports.clone(),
            loads: self.loads.clone(),
            load_combos: self.load_combos.clone(),
            joints: self.joints.clone(),
            results: self.results.clone(),
        }
    }

    /// Checks the version and turns the document into what the application holds.
    ///
    /// # Errors
    ///
    /// [`ProjectError::Newer`] for a file this build does not read, and
    /// [`ProjectError::Invalid`] for a document the model refuses.
    pub(crate) fn load(self) -> Result<LoadedProject, ProjectError> {
        if self.version > PROJECT_VERSION {
            return Err(ProjectError::Newer {
                version: self.version,
            });
        }
        let reserved = self.reserved();
        let (model, units, grid) = self.into_parts()?;
        Ok(LoadedProject {
            model,
            units,
            grid,
            reserved,
        })
    }

    /// The model the records describe, with the project state beside it.
    fn into_parts(
        self,
    ) -> Result<(Model, Option<UnitSettings>, Option<ProjectGrid>), ProjectError> {
        let mut groups = Vec::with_capacity(self.groups.len());
        for record in self.groups {
            if record.id == 0 {
                return Err(invalid("group 0 is not a valid id"));
            }
            groups.push(Group::new(
                GroupId::new(record.id),
                record.name,
                record.color,
            ));
        }

        let mut nodes = Vec::with_capacity(self.nodes.len());
        for record in self.nodes {
            if record.id == 0 {
                return Err(invalid("node 0 is not a valid id"));
            }
            let position = DVec3::new(record.x, record.y, record.z);
            if !position.is_finite() {
                return Err(invalid(format!(
                    "node {} has a coordinate that is not a finite number",
                    record.id
                )));
            }
            nodes.push(Node::new(NodeId::new(record.id), position));
        }

        let mut beams = Vec::with_capacity(self.beams.len());
        for record in self.beams {
            if record.id == 0 {
                return Err(invalid("beam 0 is not a valid id"));
            }
            if !record.orientation.is_finite() {
                return Err(invalid(format!(
                    "beam {} has an orientation that is not a finite number",
                    record.id
                )));
            }
            beams.push(Beam::new(
                BeamId::new(record.id),
                NodeId::new(record.start),
                NodeId::new(record.end),
                record.orientation,
                GroupId::new(record.group),
            ));
        }

        let current_group = self.model.current_group.map(GroupId::new);
        let model = Model::from_parts(groups, nodes, beams, current_group)
            .map_err(|error| invalid(error.to_string()))?;
        let units = match self.units {
            Some(units) => Some(units.into_settings()?),
            None => None,
        };
        Ok((model, units, self.grid))
    }
}

/// What a read produced: the model, the project state to apply and the sections to keep.
#[derive(Debug)]
pub(crate) struct LoadedProject {
    /// The geometry the document describes.
    pub(crate) model: Model,
    /// The display units the document names, or `None` while it carries no `[units]`.
    pub(crate) units: Option<UnitSettings>,
    /// The grid fields the document names, or `None` while it carries no `[grid]`.
    pub(crate) grid: Option<ProjectGrid>,
    /// The reserved tables to write back on the next save.
    pub(crate) reserved: ReservedSections,
}

/// Why a project document could not be read, written or turned into a model.
#[derive(Debug, Error)]
pub(crate) enum ProjectError {
    /// The file name does not carry the `.rfea` extension.
    #[error("the file name needs a .rfea extension")]
    UnsupportedFormat,
    /// The file could not be read.
    #[error("cannot read {}: {source}", path.display())]
    Read {
        /// The file that was read.
        path: PathBuf,
        /// What the file system reported.
        source: std::io::Error,
    },
    /// The file is not a project document.
    #[error("cannot read {}: {source}", path.display())]
    Parse {
        /// The file that was read.
        path: PathBuf,
        /// What the reader reported.
        source: toml::de::Error,
    },
    /// The document was written by a newer rFEA.
    #[error(
        "the project file is from a newer rFEA (version {version}, this build reads \
         {PROJECT_VERSION})"
    )]
    Newer {
        /// The version the file carries.
        version: u32,
    },
    /// The document is not consistent with the model's rules.
    #[error("the project is not valid: {reason}")]
    Invalid {
        /// What is wrong, in the user's words.
        reason: String,
    },
    /// The document could not be assembled from the model.
    #[error("cannot build the project file: {reason}")]
    Serialize {
        /// What the serializer reported.
        reason: String,
    },
    /// The file could not be written.
    #[error("cannot write {}: {reason}", path.display())]
    Write {
        /// The file that was written.
        path: PathBuf,
        /// What the file system reported.
        reason: String,
    },
}

/// The `invalid document` error with its reason.
fn invalid(reason: impl Into<String>) -> ProjectError {
    ProjectError::Invalid {
        reason: reason.into(),
    }
}

/// Whether `path` carries the project extension, ignoring case.
pub(crate) fn has_project_extension(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case(PROJECT_EXTENSION))
}

/// Reads the project document at `path`.
///
/// Nothing is applied here: the caller owns the session ([`ProjectState`], the model, the
/// units and the grid), so a refused document changes nothing.
///
/// # Errors
///
/// [`ProjectError`] when the name is not a `.rfea` file, the file cannot be read or parsed,
/// it comes from a newer rFEA, or it is not consistent.
pub(crate) fn read(path: &Path) -> Result<LoadedProject, ProjectError> {
    if !has_project_extension(path) {
        return Err(ProjectError::UnsupportedFormat);
    }
    let text = std::fs::read_to_string(path).map_err(|source| ProjectError::Read {
        path: path.to_path_buf(),
        source,
    })?;
    let file: ProjectFile = toml::from_str(&text).map_err(|source| ProjectError::Parse {
        path: path.to_path_buf(),
        source,
    })?;
    file.load()
}

/// Writes `file` to `path`, replacing the file atomically.
///
/// # Errors
///
/// [`ProjectError`] when the name is not a `.rfea` file, the document cannot be serialized,
/// or the file cannot be written.
pub(crate) fn write(path: &Path, file: &ProjectFile) -> Result<(), ProjectError> {
    if !has_project_extension(path) {
        return Err(ProjectError::UnsupportedFormat);
    }
    let body = toml::to_string_pretty(file).map_err(|error| ProjectError::Serialize {
        reason: error.to_string(),
    })?;
    write_text(path, &format!("{PROJECT_HEADER}{body}")).map_err(|error| ProjectError::Write {
        path: path.to_path_buf(),
        reason: format!("{error:#}"),
    })
}

/// What a project action asked for while the session has unsaved changes.
///
/// `file new` and a `file open` with a path do not run straight away when the document has
/// unsaved work: the request is held here while the "Unsaved changes" dialog asks what to do,
/// and the choice either performs it (Discard) or lets a successful save perform it (Save).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum PendingProjectAction {
    /// Open this document once the user has answered.
    Open(PathBuf),
    /// Start an empty project once the user has answered.
    New,
}

/// The project document the session is editing.
///
/// `path` is where `file save` writes without asking; `reserved` is what the opened document
/// carried, so a save never drops a section a later build wrote; `dirty` says whether the
/// model (or a value the document holds) changed since it was opened, saved or created, and
/// `pending` is the `file new` / `file open` the unsaved-changes prompt is holding back.
#[derive(Resource, Debug, Default)]
pub(crate) struct ProjectState {
    /// The file the session was opened from or last saved to.
    path: Option<PathBuf>,
    /// The reserved tables to write back.
    reserved: ReservedSections,
    /// Whether the document holds work that is not on disk.
    dirty: bool,
    /// The action the unsaved-changes prompt is asking about.
    pending: Option<PendingProjectAction>,
}

impl ProjectState {
    /// The file the session is attached to, if any.
    pub(crate) fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    /// The reserved tables to write back on the next save.
    pub(crate) fn reserved(&self) -> &ReservedSections {
        &self.reserved
    }

    /// Whether the document holds unsaved work.
    pub(crate) fn dirty(&self) -> bool {
        self.dirty
    }

    /// Records that the document changed: a `file open` / `file new` must now ask first.
    pub(crate) fn mark_dirty(&mut self) {
        self.dirty = true;
    }

    /// Holds `pending` back until the user answers the prompt.
    pub(crate) fn set_pending(&mut self, pending: PendingProjectAction) {
        self.pending = Some(pending);
    }

    /// Takes the held-back action, if any.
    pub(crate) fn take_pending(&mut self) -> Option<PendingProjectAction> {
        self.pending.take()
    }

    /// Drops the held-back action without performing it.
    pub(crate) fn clear_pending(&mut self) {
        self.pending = None;
    }

    /// Attaches the session to `path` after a save: the document is on disk again.
    pub(crate) fn set_path(&mut self, path: PathBuf) {
        self.path = Some(path);
        self.dirty = false;
    }

    /// Attaches the session to `path` after an open, with the sections the file carried.
    ///
    /// Opening replaces the model, so the previous document's unsaved work is gone and its
    /// held-back action (if any) has been answered.
    pub(crate) fn set_loaded(&mut self, path: PathBuf, reserved: ReservedSections) {
        self.path = Some(path);
        self.reserved = reserved;
        self.dirty = false;
        self.pending = None;
    }

    /// Starts a new, empty project: no file, no reserved sections, nothing unsaved.
    pub(crate) fn reset(&mut self) {
        *self = Self::default();
    }
}

/// Registers the project document state.
///
/// One resource and no systems: the file itself is read and written by the command bus,
/// next to the history reset an open performs.
pub struct ProjectPlugin;

impl Plugin for ProjectPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<ProjectState>();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::settings::{AngleUnit, ForceUnit, LengthUnit};

    /// A model with two groups, three nodes and two members, in the second group.
    fn sample_model() -> Model {
        let groups = vec![
            Group::new(GroupId::new(1), "Default".to_owned(), DEFAULT_GROUP_COLOR),
            Group::new(GroupId::new(2), "Walls".to_owned(), [10, 20, 30]),
        ];
        let nodes = vec![
            Node::new(NodeId::new(1), DVec3::new(0.0, 0.0, 0.0)),
            Node::new(NodeId::new(2), DVec3::new(3.0, 0.0, 0.0)),
            Node::new(NodeId::new(3), DVec3::new(3.0, 4.0, 0.0)),
        ];
        let beams = vec![
            Beam::new(
                BeamId::new(1),
                NodeId::new(1),
                NodeId::new(2),
                0.0,
                GroupId::new(1),
            ),
            Beam::new(
                BeamId::new(2),
                NodeId::new(2),
                NodeId::new(3),
                0.75,
                GroupId::new(2),
            ),
        ];
        Model::from_parts(groups, nodes, beams, Some(GroupId::new(2)))
            .expect("the sample document is consistent")
    }

    /// Units that differ from the defaults, so a lost section is visible.
    fn sample_units() -> UnitSettings {
        UnitSettings {
            length: LengthUnit::Millimeter,
            angle: AngleUnit::Radian,
            force: ForceUnit::Newton,
        }
    }

    /// A grid whose three project-level fields differ from the defaults.
    fn sample_grid() -> GridSettings {
        GridSettings {
            visible: false,
            scale: 0.25,
            subdivision: 4,
            ..GridSettings::default()
        }
    }

    /// The document of the sample session.
    fn document() -> ProjectFile {
        ProjectFile::from_model(
            &sample_model(),
            sample_units(),
            sample_grid(),
            ReservedSections::default(),
        )
    }

    /// The TOML text of `file`, as `write` would produce it.
    fn text_of(file: &ProjectFile) -> String {
        toml::to_string_pretty(file).expect("the document serializes")
    }

    /// Parses the text exactly like `read` does.
    fn parsed(text: &str) -> ProjectFile {
        toml::from_str(text).expect("the document parses")
    }

    #[test]
    fn a_model_round_trips_through_the_project_text() {
        let text = text_of(&document());
        // The reserved sections of the features that will consume the model are written
        // out, so the file document says where they belong.
        for header in [
            "[sections]",
            "[materials]",
            "[supports]",
            "[loads]",
            "[load-combos]",
            "[joints]",
            "[results]",
        ] {
            assert!(
                text.contains(header),
                "{header} is missing from the document"
            );
        }

        let loaded = parsed(&text).load().expect("it loads");

        assert_eq!(loaded.model, sample_model());
        assert_eq!(loaded.units, Some(sample_units()));
        let grid = loaded.grid.expect("the grid is written");
        assert!(!grid.visible);
        assert_eq!(grid.cell, 0.25);
        assert_eq!(grid.subdivision, 4);
    }

    #[test]
    fn a_newer_version_is_refused() {
        let text = format!("version = {}\n", PROJECT_VERSION + 1);
        assert!(matches!(
            parsed(&text).load(),
            Err(ProjectError::Newer { version }) if version == PROJECT_VERSION + 1
        ));
        // The current version loads, even with nothing in it: the defaults answer.
        let empty = parsed(&format!("version = {PROJECT_VERSION}\n"));
        assert!(matches!(empty.load(), Err(ProjectError::Invalid { .. })));
    }

    #[test]
    fn the_reserved_sections_are_carried_through_a_save() {
        // Fill the reserved `[loads]` table the way a later build would write it.
        let text =
            text_of(&document()).replace("[loads]\n", "[[loads]]\nnode = 2\nmagnitude = 12.5\n");
        let file = parsed(&text);
        let reserved = file.reserved();
        assert_eq!(reserved.loads.as_array().map(Vec::len), Some(1));

        // Opening and saving again keeps the section: the build does not interpret it.
        let saved = ProjectFile::from_model(
            &sample_model(),
            sample_units(),
            sample_grid(),
            reserved.clone(),
        );
        let reloaded = parsed(&text_of(&saved));
        assert_eq!(reloaded.reserved(), reserved);
    }

    #[test]
    fn an_inconsistent_document_is_refused() {
        let text = format!(
            "version = {PROJECT_VERSION}\n\
             [[groups]]\nid = 1\nname = \"Default\"\n\n\
             [[nodes]]\nid = 1\n\n\
             [[beams]]\nid = 1\nstart = 1\nend = 9\ngroup = 1\n"
        );
        let error = parsed(&text).load().expect_err("node 9 does not exist");
        assert!(error.to_string().contains("node 9"), "{error}");

        // A coordinate that is not finite is refused too.
        let text = format!(
            "version = {PROJECT_VERSION}\n\
             [[groups]]\nid = 1\nname = \"Default\"\n\n\
             [[nodes]]\nid = 1\nx = nan\n"
        );
        let error = parsed(&text).load().expect_err("nan is not a position");
        assert!(error.to_string().contains("finite"), "{error}");

        // So is a unit the application does not know.
        let text = format!(
            "version = {PROJECT_VERSION}\n\
             [units]\nlength = \"ft\"\n\n\
             [[groups]]\nid = 1\nname = \"Default\"\n"
        );
        let error = parsed(&text).load().expect_err("ft is not a project unit");
        assert!(error.to_string().contains("units length"), "{error}");
    }

    #[test]
    fn a_document_without_units_or_grid_keeps_the_session_values() {
        let text = format!("version = {PROJECT_VERSION}\n[[groups]]\nid = 1\nname = \"Default\"\n");
        let loaded = parsed(&text).load().expect("a group is enough");
        assert_eq!(loaded.units, None);
        assert_eq!(loaded.grid, None);
        assert_eq!(loaded.model.groups().count(), 1);
    }

    #[test]
    fn a_project_extension_is_required() {
        assert!(has_project_extension(Path::new("frame.rfea")));
        assert!(has_project_extension(Path::new(r"C:\jobs\FRAME.RFEA")));
        for name in ["frame.toml", "frame", "frame.rfea.bak", "frame.rfea2"] {
            assert!(!has_project_extension(Path::new(name)), "{name}");
        }
        assert!(matches!(
            read(Path::new("frame.toml")),
            Err(ProjectError::UnsupportedFormat)
        ));
        assert!(matches!(
            write(Path::new("frame.toml"), &document()),
            Err(ProjectError::UnsupportedFormat)
        ));
    }

    #[test]
    fn the_file_is_written_atomically_and_reads_back() {
        let folder = std::env::temp_dir().join(format!("rfea-project-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).expect("a temporary folder");
        let path = folder.join("frame.rfea");

        write(&path, &document()).expect("the document is written");
        // The temporary file the atomic replace used is gone.
        assert!(!folder.join("frame.rfea.tmp").exists());

        let loaded = read(&path).expect("the document reads back");
        assert_eq!(loaded.model, sample_model());
        assert_eq!(loaded.units, Some(sample_units()));

        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn the_current_group_of_the_document_is_the_models() {
        let file = document();
        assert_eq!(file.model.current_group, Some(2));
        let loaded = file.load().expect("it loads");
        assert_eq!(loaded.model.current_group(), GroupId::new(2));
    }

    #[test]
    fn the_project_state_tracks_unsaved_work_and_the_held_back_action() {
        let mut state = ProjectState::default();
        assert!(!state.dirty(), "a fresh session has nothing to save");

        state.mark_dirty();
        assert!(state.dirty());

        // Opening a document replaces the model and starts a clean session attached to it.
        state.mark_dirty();
        state.set_loaded(PathBuf::from("frame.rfea"), ReservedSections::default());
        assert!(!state.dirty());
        assert_eq!(state.path(), Some(Path::new("frame.rfea")));
        assert_eq!(state.take_pending(), None);

        // The prompt holds an open/new back until it is answered.
        state.set_pending(PendingProjectAction::Open(PathBuf::from("hall.rfea")));
        assert_eq!(
            state.take_pending(),
            Some(PendingProjectAction::Open(PathBuf::from("hall.rfea")))
        );
        assert_eq!(state.take_pending(), None);

        // A save re-attaches the file and clears the flag.
        state.mark_dirty();
        state.set_path(PathBuf::from("hall.rfea"));
        assert!(!state.dirty());
        assert_eq!(state.path(), Some(Path::new("hall.rfea")));

        // A new project detaches the session and forgets everything held back.
        state.mark_dirty();
        state.set_pending(PendingProjectAction::New);
        state.reset();
        assert!(!state.dirty());
        assert_eq!(state.path(), None);
        assert_eq!(state.take_pending(), None);
    }
}
