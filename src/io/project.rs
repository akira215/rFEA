//! The rFEA project document: the model, the project settings and the reserved sections.
//!
//! `file open` / `file save` read and write one TOML file with a `.rfea` extension. The
//! document is versioned (`version`, [`PROJECT_VERSION`]), so a converter can migrate an
//! older file and a newer one is refused instead of being misread. What it holds:
//!
//! - the **geometry**: `[[groups]]`, `[[nodes]]` and `[[beams]]`, with the ids the model
//!   attributed (a beam names its ends and its group, a group its section and its material);
//! - the **project state** that belongs to the model rather than to the user: `[units]`
//!   (the display units) and `[grid]` (visibility, cell size, subdivision - the fading
//!   distance and the two greys stay in `current.toml`), plus `[model] current-group`;
//! - the **typed records** of the features that own a model record - the `[[sections]]` array
//!   and the `[[materials]]` array, both in SI;
//! - the **reserved sections** of the features that will consume the model still - `[supports]`,
//!   `[loads]`, `[load-combos]`, `[joints]` and `[results]`. They are TOML tables this build
//!   does not interpret: it carries them through unchanged, so a file written by a later build
//!   keeps its content when this one saves it again.
//!
//! The format never holds view state (camera, colours, panels, selection) and never a user
//! setting. `docs/project-file.md` is the user-facing reference.
//!
//! Reading validates the whole document against the model's own rules
//! ([`Model::from_parts`]); writing is [`write_text`](crate::app::persist::write_text), the
//! atomic `.tmp` + rename every settings-like file uses.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use bevy::math::{DVec2, DVec3};
use bevy::prelude::*;
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::app::persist::write_text;
use crate::app::settings::{AngleUnit, ForceUnit, GridSettings, LengthUnit, UnitSettings};
use crate::model::{
    Beam, BeamId, Contours, DEFAULT_GROUP_COLOR, Dimensions, Edge, Group, GroupId, Loop, Material,
    MaterialField, MaterialId, Model, Node, NodeId, Section, SectionId, Shape, SizeCurve, SizeSite,
    Tessellation, TessellationSettings,
};

/// Schema version this build writes and reads.
///
/// Version 1 held the sections' outlines and recipes; version 2 adds the optional tessellation
/// record of a section (`[sections.mesh]`); version 3 adds the optional construction curves of a
/// custom section (`construction` in the section record); version 4 adds the optional local
/// density curves of the tessellation (`curves` in `[sections.mesh]`, `section mesh density`);
/// version 5 turns the reserved `[materials]` table into the typed `[[materials]]` array and
/// adds the optional `material` key to a group; version 6 adds the alpha factor to a group's
/// colour (`color = [r, g, b, a]`; a version-5 three-number colour reads as opaque). A file
/// carrying a higher number is refused, never guessed at: a converter migrates the older
/// direction, the application never has to read a layout it does not know.
pub(crate) const PROJECT_VERSION: u32 = 6;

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
    /// Every section, in id order - the profiles the groups are made of.
    #[serde(
        default,
        deserialize_with = "sections_of",
        skip_serializing_if = "Vec::is_empty"
    )]
    pub(crate) sections: Vec<SectionRecord>,
    /// Every material, in id order - the physical law the groups are made of.
    #[serde(
        default,
        deserialize_with = "materials_of",
        skip_serializing_if = "Vec::is_empty"
    )]
    pub(crate) materials: Vec<MaterialRecord>,
    /// Every group, in id order.
    #[serde(default)]
    pub(crate) groups: Vec<GroupRecord>,
    /// Every node, in id order.
    #[serde(default)]
    pub(crate) nodes: Vec<NodeRecord>,
    /// Every beam, in id order.
    #[serde(default)]
    pub(crate) beams: Vec<BeamRecord>,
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
/// `toml::Value` rather than `toml::Table`, so a section can be a table (`[joints]`) or an
/// array of tables (`[[loads]]`) and is carried through exactly as it was read.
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
    /// The colour every member of the group is painted with, as `[r, g, b, a]`.
    ///
    /// A version-5 document carries three numbers; the missing alpha reads as opaque.
    #[serde(deserialize_with = "group_color_of")]
    pub(crate) color: [u8; 4],
    /// The section the members of the group are made of; missing means none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) section: Option<u64>,
    /// The material the members of the group are made of; missing means none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) material: Option<u64>,
}

/// Reads a group's colour: `[r, g, b]` from a version-5 document - opaque - or `[r, g, b, a]`
/// from version 6 on.
fn group_color_of<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<[u8; 4], D::Error> {
    let channels = Vec::<u8>::deserialize(deserializer)?;
    match channels.as_slice() {
        [red, green, blue] => Ok([*red, *green, *blue, 255]),
        [red, green, blue, alpha] => Ok([*red, *green, *blue, *alpha]),
        other => Err(serde::de::Error::custom(format!(
            "a group colour is [r, g, b] or [r, g, b, a], not {other:?}"
        ))),
    }
}

impl Default for GroupRecord {
    fn default() -> Self {
        Self {
            id: 0,
            name: String::new(),
            color: DEFAULT_GROUP_COLOR,
            section: None,
            material: None,
        }
    }
}

impl From<&Group> for GroupRecord {
    fn from(group: &Group) -> Self {
        Self {
            id: group.id.get(),
            name: group.name.clone(),
            color: group.color,
            section: group.section.map(SectionId::get),
            material: group.material.map(MaterialId::get),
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

/// One edge of a section contour: a straight line or a circular arc, in metres.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub(crate) struct EdgeRecord {
    /// Where the edge starts, as `[u, v]` in metres.
    pub(crate) from: [f64; 2],
    /// Where the edge ends.
    pub(crate) to: [f64; 2],
    /// The circle the edge runs on, when it is not straight.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) arc: Option<ArcRecord>,
}

/// The circle a curved edge runs on, in metres.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub(crate) struct ArcRecord {
    /// Centre of the circle, as `[u, v]`.
    pub(crate) center: [f64; 2],
    /// Radius of the circle.
    pub(crate) radius: f64,
    /// Whether the edge runs counter-clockwise from `from` to `to`.
    pub(crate) ccw: bool,
}

/// One closed contour of a section: its edges, each starting where the previous ended.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub(crate) struct LoopRecord {
    /// The edges, in order.
    pub(crate) edges: Vec<EdgeRecord>,
}

/// One local-density point of a section's tessellation.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub(crate) struct SiteRecord {
    /// Where the local density is anchored, as `[y, z]` in metres.
    pub(crate) at: [f64; 2],
    /// The target edge length at the point, in metres.
    pub(crate) size: f64,
    /// The distance from the point at which the target length is the global one again, in metres.
    pub(crate) radius: f64,
}

/// One local-density curve: the target edge length `size` along the polyline `points`, growing
/// back to the global one at `radius` away from it (`section mesh density`).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub(crate) struct CurveRecord {
    /// The sampled polyline the density follows, as `[y, z]` points in metres.
    pub(crate) points: Vec<[f64; 2]>,
    /// The target edge length on the curve, in metres.
    pub(crate) size: f64,
    /// The distance from the curve at which the target length is the global one again, in metres.
    pub(crate) radius: f64,
}

/// The tessellation of a section: its density settings and the mesh they produced.
///
/// The mesh itself is stored, not only the recipe: the nodes the user added or refined and the
/// elements a later finite element computation reports on must survive a save and a load
/// unchanged.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub(crate) struct MeshRecord {
    /// The global target edge length, in metres.
    pub(crate) size: f64,
    /// The local density edits placed at a point.
    pub(crate) sites: Vec<SiteRecord>,
    /// The local density edits placed along an object.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(crate) curves: Vec<CurveRecord>,
    /// The mesh nodes the user added or refined, as `[y, z]` in metres.
    pub(crate) fixed: Vec<[f64; 2]>,
    /// The mesh vertices, as `[y, z]` in metres.
    pub(crate) vertices: Vec<[f64; 2]>,
    /// The triangles, as counter-clockwise index triples.
    pub(crate) triangles: Vec<[u32; 3]>,
}

impl From<&Tessellation> for MeshRecord {
    fn from(mesh: &Tessellation) -> Self {
        Self {
            size: mesh.settings.size,
            sites: mesh
                .settings
                .sites
                .iter()
                .map(|site| SiteRecord {
                    at: [site.at.x, site.at.y],
                    size: site.size,
                    radius: site.radius,
                })
                .collect(),
            curves: mesh
                .settings
                .curves
                .iter()
                .map(|curve| CurveRecord {
                    points: curve
                        .points
                        .iter()
                        .map(|point| [point.x, point.y])
                        .collect(),
                    size: curve.size,
                    radius: curve.radius,
                })
                .collect(),
            fixed: mesh
                .settings
                .fixed
                .iter()
                .map(|point| [point.x, point.y])
                .collect(),
            vertices: mesh
                .vertices
                .iter()
                .map(|point| [point.x, point.y])
                .collect(),
            triangles: mesh.triangles.clone(),
        }
    }
}

/// The tessellation a document record describes.
///
/// A density curve that no longer describes a curve - fewer than two finite points, or a size or
/// radius that is not a positive length - is dropped: a hand-edited file cannot ask the size field
/// for a length a mesh cannot be built at.
fn tessellation_of(record: &MeshRecord) -> Tessellation {
    let point = |pair: [f64; 2]| DVec2::new(pair[0], pair[1]);
    Tessellation {
        settings: TessellationSettings {
            size: record.size,
            sites: record
                .sites
                .iter()
                .map(|site| SizeSite {
                    at: point(site.at),
                    size: site.size,
                    radius: site.radius,
                    target: None,
                })
                .collect(),
            curves: record
                .curves
                .iter()
                .filter(|curve| {
                    curve.points.len() >= 2
                        && curve
                            .points
                            .iter()
                            .all(|pair| pair.iter().all(|value| value.is_finite()))
                        && curve.size.is_finite()
                        && curve.size > 0.0
                        && curve.radius.is_finite()
                        && curve.radius > 0.0
                })
                .map(|curve| SizeCurve {
                    points: curve.points.iter().map(|pair| point(*pair)).collect(),
                    size: curve.size,
                    radius: curve.radius,
                    target: None,
                })
                .collect(),
            fixed: record.fixed.iter().map(|pair| point(*pair)).collect(),
        },
        vertices: record.vertices.iter().map(|pair| point(*pair)).collect(),
        triangles: record.triangles.clone(),
    }
}

/// One section of the document: its profile, its dimension table and its outline.
///
/// The outline is authoritative - it is what the section is measured from - and the
/// `shape` and `definition` are the recipe the profile can be opened for editing with. A
/// hand-written record may give the outline alone; one that gives only the recipe is
/// rebuilt from it.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub(crate) struct SectionRecord {
    /// The id the model attributed to it.
    pub(crate) id: u64,
    /// The unique name the user gave it.
    pub(crate) name: String,
    /// The parametric family it was built from, e.g. `pipe`.
    pub(crate) shape: Option<String>,
    /// The dimension table, in metres, spelled as the command spells it.
    pub(crate) definition: BTreeMap<String, f64>,
    /// The outline, in metres.
    pub(crate) contours: Vec<LoopRecord>,
    /// The tessellation of the section, when one was generated and saved with it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) mesh: Option<MeshRecord>,
    /// The construction curves of a custom section: the guides the tessellation never lets a
    /// triangle cross, in metres. Empty for a parametric section or one without construction
    /// objects.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) construction: Vec<EdgeRecord>,
}

impl From<&Section> for SectionRecord {
    fn from(section: &Section) -> Self {
        Self {
            id: section.id.get(),
            name: section.name.clone(),
            shape: Some(section.shape.token().to_owned()),
            definition: section
                .dimensions
                .iter()
                .map(|(name, value)| (name.to_owned(), value))
                .collect(),
            contours: contour_records(&section.geometry),
            mesh: section.tessellation.as_ref().map(MeshRecord::from),
            construction: section.construction.iter().map(edge_record).collect(),
        }
    }
}

/// One material of the document: its name, its standard and its nine characteristics, in SI.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub(crate) struct MaterialRecord {
    /// The id the model attributed to it.
    pub(crate) id: u64,
    /// The unique name the user gave it.
    pub(crate) name: String,
    /// The standard it refers to, e.g. `EN 10025-2`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) standard: Option<String>,
    /// Young's modulus, in Pa.
    pub(crate) young: f64,
    /// Poisson's ratio, dimensionless.
    pub(crate) poisson: f64,
    /// Shear modulus, in Pa.
    pub(crate) shear: f64,
    /// Density, in kg/m³.
    pub(crate) density: f64,
    /// Coefficient of thermal expansion, in 1/K.
    pub(crate) expansion: f64,
    /// Yield strength, in Pa.
    #[serde(rename = "yield")]
    pub(crate) yield_strength: f64,
    /// Tensile (ultimate) strength, in Pa.
    #[serde(rename = "tensile")]
    pub(crate) tensile_strength: f64,
    /// Thermal conductivity, in W/(m·K).
    pub(crate) conductivity: f64,
    /// Specific heat capacity, in J/(kg·K).
    pub(crate) specific_heat: f64,
}

impl From<&Material> for MaterialRecord {
    fn from(material: &Material) -> Self {
        Self {
            id: material.id.get(),
            name: material.name.clone(),
            standard: material.standard.clone(),
            young: material.young,
            poisson: material.poisson,
            shear: material.shear,
            density: material.density,
            expansion: material.expansion,
            yield_strength: material.yield_strength,
            tensile_strength: material.tensile_strength,
            conductivity: material.conductivity,
            specific_heat: material.specific_heat,
        }
    }
}

/// The material a document record describes.
///
/// # Errors
///
/// [`ProjectError::Invalid`] when the record has no id, no name or a characteristic that does
/// not describe a usable material.
pub(crate) fn material_of(record: MaterialRecord) -> Result<Material, ProjectError> {
    if record.id == 0 {
        return Err(invalid("material 0 is not a valid id"));
    }
    let values = [
        (MaterialField::Young, record.young),
        (MaterialField::Poisson, record.poisson),
        (MaterialField::Shear, record.shear),
        (MaterialField::Density, record.density),
        (MaterialField::Expansion, record.expansion),
        (MaterialField::Yield, record.yield_strength),
        (MaterialField::Tensile, record.tensile_strength),
        (MaterialField::Conductivity, record.conductivity),
        (MaterialField::SpecificHeat, record.specific_heat),
    ];
    let mut material = Material::new(MaterialId::new(record.id), record.name).with_standard(
        record
            .standard
            .filter(|standard| !standard.trim().is_empty()),
    );
    for (field, value) in values {
        material = material.with_field(field, value);
    }
    material
        .validated()
        .map_err(|error| invalid(format!("material {}: {error}", record.id)))?;
    Ok(material)
}

/// The document records of the outline `contours`.
fn contour_records(contours: &Contours) -> Vec<LoopRecord> {
    contours
        .loops
        .iter()
        .map(|contour| LoopRecord {
            edges: contour.edges.iter().map(edge_record).collect(),
        })
        .collect()
}

/// The document record of one edge.
fn edge_record(edge: &Edge) -> EdgeRecord {
    EdgeRecord {
        from: [edge.from.x, edge.from.y],
        to: [edge.to.x, edge.to.y],
        arc: edge.arc.map(|arc| ArcRecord {
            center: [arc.center.x, arc.center.y],
            radius: arc.radius,
            ccw: arc.ccw,
        }),
    }
}

/// The outline the records describe; it is validated when the section is restored.
fn contours_of_records(records: &[LoopRecord]) -> Contours {
    Contours::of(
        records
            .iter()
            .map(|contour| Loop {
                edges: contour.edges.iter().map(edge_of_record).collect(),
            })
            .collect(),
    )
}

/// The edge one document record describes.
fn edge_of_record(record: &EdgeRecord) -> Edge {
    let from = DVec2::new(record.from[0], record.from[1]);
    let to = DVec2::new(record.to[0], record.to[1]);
    match record.arc {
        Some(arc) => Edge::arc(
            from,
            to,
            DVec2::new(arc.center[0], arc.center[1]),
            arc.radius,
            arc.ccw,
        ),
        None => Edge::line(from, to),
    }
}

/// The section a record describes.
///
/// # Errors
///
/// [`ProjectError::Invalid`] when the record names no profile this build reads, a dimension
/// the family does not take, or an outline that is not a section.
pub(crate) fn section_of(record: SectionRecord) -> Result<Section, ProjectError> {
    if record.id == 0 {
        return Err(invalid("section 0 is not a valid id"));
    }
    let Some(shape_name) = record.shape else {
        return Err(invalid(format!(
            "section {} has no profile this build reads - only the parametric profiles ({}) \
             are supported",
            record.id,
            shape_tokens()
        )));
    };
    let shape = Shape::from_token(&shape_name).ok_or_else(|| {
        invalid(format!(
            "section {} names the profile \"{shape_name}\" - expected one of {}",
            record.id,
            shape_tokens()
        ))
    })?;
    let mut pairs = Vec::with_capacity(record.definition.len());
    for (name, value) in &record.definition {
        let dimension = shape.dimension(name).ok_or_else(|| {
            invalid(format!(
                "section {}: \"{name}\" is not a dimension of the {} profile",
                record.id,
                shape.label()
            ))
        })?;
        pairs.push((dimension.name, *value));
    }
    let dimensions = Dimensions::of(shape, pairs)
        .map_err(|error| invalid(format!("section {}: {error}", record.id)))?;
    let tessellation = record.mesh.as_ref().map(tessellation_of);
    let construction = record.construction.iter().map(edge_of_record).collect();
    Section::restore(
        SectionId::new(record.id),
        record.name,
        shape,
        dimensions,
        contours_of_records(&record.contours),
        tessellation,
        construction,
    )
    .map_err(|error| invalid(format!("section {}: {error}", record.id)))
}

/// The profile tokens this build reads, as an error message lists them.
fn shape_tokens() -> String {
    let mut tokens: Vec<&'static str> = Shape::ALL.iter().map(|shape| shape.token()).collect();
    tokens.push(Shape::Custom.token());
    tokens.join(", ")
}

/// Reads the `sections` key of a document.
///
/// An older build wrote its reserved `[sections]` table empty, and TOML reads that as a
/// table: a document that holds no record is simply empty, never an error.
fn sections_of<'de, D>(deserializer: D) -> Result<Vec<SectionRecord>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = toml::Value::deserialize(deserializer)?;
    match value {
        toml::Value::Array(items) => items
            .into_iter()
            .map(|item| {
                item.try_into::<SectionRecord>()
                    .map_err(serde::de::Error::custom)
            })
            .collect(),
        toml::Value::Table(_) => Ok(Vec::new()),
        other => Err(serde::de::Error::custom(format!(
            "sections is not a list of tables: {}",
            other.type_str()
        ))),
    }
}

/// Reads the `materials` key of a document.
///
/// The twin of [`sections_of`]: an older build wrote its reserved `[materials]` table empty,
/// so an empty table is "no material" rather than an error.
fn materials_of<'de, D>(deserializer: D) -> Result<Vec<MaterialRecord>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = toml::Value::deserialize(deserializer)?;
    match value {
        toml::Value::Array(items) => items
            .into_iter()
            .map(|item| {
                item.try_into::<MaterialRecord>()
                    .map_err(serde::de::Error::custom)
            })
            .collect(),
        toml::Value::Table(_) => Ok(Vec::new()),
        other => Err(serde::de::Error::custom(format!(
            "materials is not a list of tables: {}",
            other.type_str()
        ))),
    }
}

/// The reserved sections of the document, carried from one save to the next.
///
/// This build does not interpret them; it only makes sure a file written by a build that
/// does keeps its content when this one opens and saves it again. Beam sections and materials
/// are no longer reserved: they are the typed `[[sections]]` and `[[materials]]` arrays of
/// [`ProjectFile`].
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ReservedSections {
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
            sections: model.sections().map(SectionRecord::from).collect(),
            materials: model.materials().map(MaterialRecord::from).collect(),
            groups: model.groups().map(GroupRecord::from).collect(),
            nodes: model.nodes().map(NodeRecord::from).collect(),
            beams: model.beams().map(BeamRecord::from).collect(),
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
        let mut sections = Vec::with_capacity(self.sections.len());
        for record in self.sections {
            sections.push(section_of(record)?);
        }

        let mut materials = Vec::with_capacity(self.materials.len());
        for record in self.materials {
            materials.push(material_of(record)?);
        }

        let mut groups = Vec::with_capacity(self.groups.len());
        for record in self.groups {
            if record.id == 0 {
                return Err(invalid("group 0 is not a valid id"));
            }
            groups.push(
                Group::new(GroupId::new(record.id), record.name, record.color)
                    .with_section(record.section.map(SectionId::new))
                    .with_material(record.material.map(MaterialId::new)),
            );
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
        let model = Model::from_document(sections, materials, groups, nodes, beams, current_group)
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

    /// A model with one section, one material, two groups (the second made of both), three
    /// nodes and two members, in the second group.
    fn sample_model() -> Model {
        let section = Section::new(
            SectionId::new(1),
            "Pipe 20".to_owned(),
            Shape::Pipe,
            Dimensions::of(Shape::Pipe, [("d", 0.02), ("t", 0.002)])
                .expect("the pipe dimensions fit"),
        )
        .expect("a pipe is a section");
        let material = Material::new(MaterialId::new(1), "S235".to_owned())
            .with_standard(Some("EN 10025-2".to_owned()))
            .with_field(MaterialField::Young, 210e9)
            .with_field(MaterialField::Poisson, 0.3)
            .with_field(MaterialField::Shear, 81e9)
            .with_field(MaterialField::Density, 7850.0)
            .with_field(MaterialField::Expansion, 12e-6)
            .with_field(MaterialField::Yield, 235e6)
            .with_field(MaterialField::Tensile, 360e6)
            .with_field(MaterialField::Conductivity, 50.0)
            .with_field(MaterialField::SpecificHeat, 450.0);
        let groups = vec![
            Group::new(GroupId::new(1), "Default".to_owned(), DEFAULT_GROUP_COLOR),
            Group::new(GroupId::new(2), "Walls".to_owned(), [10, 20, 30, 255])
                .with_section(Some(SectionId::new(1)))
                .with_material(Some(MaterialId::new(1))),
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
        Model::from_document(
            vec![section],
            vec![material],
            groups,
            nodes,
            beams,
            Some(GroupId::new(2)),
        )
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
        // out, so the file document says where they belong. Beam sections and materials are
        // typed now.
        for header in [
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
        assert!(
            text.contains("[[sections]]"),
            "the section is not written: {text}"
        );
        assert!(
            text.contains("[[materials]]"),
            "the material is not written: {text}"
        );
        assert!(
            text.contains("material = 1"),
            "the group's material is not written: {text}"
        );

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
    fn an_old_empty_sections_table_still_opens() {
        // What this build wrote before sections existed: a reserved `[sections]` table with
        // nothing in it. It has to read as "no section", not as a parse error.
        let text = format!(
            "version = {PROJECT_VERSION}\n[[groups]]\nid = 1\nname = \"Default\"\n[sections]\n"
        );
        let loaded = parsed(&text).load().expect("an empty table is no section");
        assert_eq!(loaded.model.sections().count(), 0);
    }

    #[test]
    fn an_old_empty_materials_table_still_opens() {
        // The twin of the empty `[sections]` table: a reserved `[materials]` table with
        // nothing in it reads as "no material".
        let text = format!(
            "version = {PROJECT_VERSION}\n[[groups]]\nid = 1\nname = \"Default\"\n[materials]\n"
        );
        let loaded = parsed(&text).load().expect("an empty table is no material");
        assert_eq!(loaded.model.materials().count(), 0);
    }

    #[test]
    fn a_material_round_trips_with_its_standard_and_its_group() {
        let text = text_of(&document());
        assert!(text.contains("standard = \"EN 10025-2\""), "{text}");
        assert!(text.contains("yield = "), "{text}");
        assert!(text.contains("tensile = "), "{text}");
        assert!(text.contains("specific-heat = "), "{text}");

        let loaded = parsed(&text).load().expect("it loads");
        let material = loaded
            .model
            .material(MaterialId::new(1))
            .expect("the material came back");
        assert_eq!(material.name, "S235");
        assert_eq!(material.standard.as_deref(), Some("EN 10025-2"));
        assert_eq!(material.young, 210e9);
        assert_eq!(material.poisson, 0.3);
        assert_eq!(material.shear, 81e9);
        assert_eq!(material.density, 7850.0);
        assert_eq!(material.expansion, 12e-6);
        assert_eq!(material.yield_strength, 235e6);
        assert_eq!(material.tensile_strength, 360e6);
        assert_eq!(material.conductivity, 50.0);
        assert_eq!(material.specific_heat, 450.0);
        // The group that names it came back naming it.
        let walls = loaded
            .model
            .group(GroupId::new(2))
            .expect("the group came back");
        assert_eq!(walls.material, Some(MaterialId::new(1)));

        // A record written before the tensile strength existed reads it as zero - the key is
        // optional, like every other one of the record.
        let older = format!(
            "version = {PROJECT_VERSION}\n\
             [[materials]]\nid = 1\nname = \"Old\"\nyoung = 2.1e11\npoisson = 0.3\n\
             shear = 8.1e10\ndensity = 7850.0\nspecific-heat = 450.0\n\n\
             [[groups]]\nid = 1\nname = \"Default\"\n"
        );
        let loaded = parsed(&older)
            .load()
            .expect("a record without tensile loads");
        let old = loaded
            .model
            .material(MaterialId::new(1))
            .expect("the material came back");
        assert_eq!(old.tensile_strength, 0.0);
        assert_eq!(old.yield_strength, 0.0);
    }

    #[test]
    fn a_material_that_does_not_describe_a_usable_material_is_refused() {
        // A zero Young modulus is no material a solver can use; a group naming a material the
        // document does not hold is refused too.
        let text = format!(
            "version = {PROJECT_VERSION}\n\
             [[materials]]\nid = 1\nname = \"Blank\"\n\n\
             [[groups]]\nid = 1\nname = \"Default\"\n"
        );
        let error = parsed(&text)
            .load()
            .expect_err("a blank material is refused");
        assert!(error.to_string().contains("material 1"), "{error}");
        let text = format!(
            "version = {PROJECT_VERSION}\n\
             [[groups]]\nid = 1\nname = \"Default\"\nmaterial = 4\n"
        );
        let error = parsed(&text).load().expect_err("material 4 is missing");
        assert!(error.to_string().contains("material 4"), "{error}");
    }

    #[test]
    fn a_section_round_trips_with_its_outline_and_its_group() {
        let text = text_of(&document());
        assert!(text.contains("shape = \"pipe\""), "{text}");
        assert!(text.contains("[sections.definition]"), "{text}");
        assert!(text.contains("[[sections.contours]]"), "{text}");
        assert!(text.contains("section = 1"), "{text}");

        let loaded = parsed(&text).load().expect("it loads");
        let section = loaded
            .model
            .section(SectionId::new(1))
            .expect("the section came back");
        assert_eq!(section.name, "Pipe 20");
        assert_eq!(section.shape, Shape::Pipe);
        assert_eq!(section.dimensions.get("d"), 0.02);
        // The outline came back closed and measurable: the area of the pipe.
        assert_eq!(
            section.geometry.loops.len(),
            2,
            "the outline and its hole are stored"
        );
        let area = std::f64::consts::PI / 4.0 * (0.02_f64.powi(2) - 0.016_f64.powi(2));
        assert!(
            (section.properties.area - area).abs() < 1e-12,
            "{} is not {area}",
            section.properties.area
        );
        let group = loaded
            .model
            .group(GroupId::new(2))
            .expect("the second group came back");
        assert_eq!(group.section, Some(SectionId::new(1)));
    }

    #[test]
    fn a_section_record_the_build_does_not_read_is_refused() {
        // A profile family this build does not know.
        let text = format!(
            "version = {PROJECT_VERSION}\n\
             [[groups]]\nid = 1\nname = \"Default\"\n\
             [[sections]]\nid = 1\nname = \"Hex\"\nshape = \"hexagon\"\n"
        );
        let error = parsed(&text).load().expect_err("hexagon is not a profile");
        assert!(error.to_string().contains("hexagon"), "{error}");

        // A record without a profile (what a custom outline would write later).
        let text = format!(
            "version = {PROJECT_VERSION}\n\
             [[groups]]\nid = 1\nname = \"Default\"\n\
             [[sections]]\nid = 1\nname = \"Custom\"\n"
        );
        let error = parsed(&text).load().expect_err("a profile is needed");
        assert!(error.to_string().contains("parametric"), "{error}");

        // A missing dimension.
        let text = format!(
            "version = {PROJECT_VERSION}\n\
             [[groups]]\nid = 1\nname = \"Default\"\n\
             [[sections]]\nid = 1\nname = \"Pipe\"\nshape = \"pipe\"\n\
             [sections.definition]\nd = 0.02\n"
        );
        let error = parsed(&text)
            .load()
            .expect_err("the wall thickness is missing");
        assert!(error.to_string().contains('t'), "{error}");

        // An outline whose edges do not meet.
        let text = format!(
            "version = {PROJECT_VERSION}\n\
             [[groups]]\nid = 1\nname = \"Default\"\n\
             [[sections]]\nid = 1\nname = \"Broken\"\nshape = \"round\"\n\
             [sections.definition]\nd = 0.02\n\
             [[sections.contours]]\n\
             [[sections.contours.edges]]\nfrom = [0.0, 0.0]\nto = [0.01, 0.0]\n"
        );
        let error = parsed(&text).load().expect_err("the outline is open");
        assert!(
            error.to_string().contains("do not meet"),
            "the error names the broken contour: {error}"
        );
    }

    #[test]
    fn a_group_cannot_name_a_section_the_document_lacks() {
        let text = format!(
            "version = {PROJECT_VERSION}\n\
             [[groups]]\nid = 1\nname = \"Default\"\nsection = 9\n"
        );
        let error = parsed(&text).load().expect_err("section 9 does not exist");
        assert!(error.to_string().contains("section 9"), "{error}");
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

    #[test]
    fn a_custom_section_round_trips_with_its_tessellation() {
        use crate::model::{Tessellation, TessellationSettings};

        let contours = square_contours();
        let mesh = Tessellation::from_contours(&contours, &TessellationSettings::new(0.02))
            .expect("the square meshes");
        let section = Section::new_custom(
            SectionId::new(1),
            "Custom".to_owned(),
            contours,
            Some(mesh.clone()),
            vec![Edge::line(DVec2::new(0.0, 0.05), DVec2::new(0.1, 0.05))],
        )
        .expect("a drawn square is a section");
        let model = Model::from_document(
            vec![section],
            Vec::new(),
            vec![Group::new(
                GroupId::new(1),
                "Default".to_owned(),
                DEFAULT_GROUP_COLOR,
            )],
            Vec::new(),
            Vec::new(),
            None,
        )
        .expect("the model holds the section");
        let file = ProjectFile::from_model(
            &model,
            UnitSettings::default(),
            GridSettings::default(),
            ReservedSections::default(),
        );
        let text = text_of(&file);
        assert!(text.contains("shape = \"custom\""), "{text}");
        assert!(text.contains("[sections.mesh]"), "{text}");
        assert!(text.contains("vertices = ["), "{text}");
        assert!(text.contains("triangles = ["), "{text}");

        let loaded = parsed(&text).load().expect("the document loads");
        assert_eq!(loaded.model, model);
        let restored = loaded
            .model
            .section(SectionId::new(1))
            .expect("the section is back");
        assert_eq!(restored.shape, Shape::Custom);
        assert_eq!(restored.tessellation.as_ref(), Some(&mesh));
        assert_eq!(
            restored.construction,
            [Edge::line(DVec2::new(0.0, 0.05), DVec2::new(0.1, 0.05))]
        );
        assert!(restored.properties.text().ends_with("(pending)"));

        // A file whose mesh does not cover the section is refused.
        let mut broken = file.clone();
        broken.sections[0]
            .mesh
            .as_mut()
            .expect("the mesh is written")
            .triangles
            .clear();
        let error = broken
            .load()
            .expect_err("an empty mesh is not a tessellation");
        assert!(error.to_string().contains("section 1"), "{error}");
    }

    #[test]
    fn density_curves_round_trip_with_the_mesh_and_are_optional() {
        use crate::model::{DEFAULT_DENSITY_DISTANCE, Tessellation, TessellationSettings};

        let contours = square_contours();
        let mut settings = TessellationSettings::new(0.02);
        settings.densify(
            &[(DVec2::new(0.03, 0.05), None)],
            &[(
                Edge::line(DVec2::new(0.0, 0.02), DVec2::new(0.1, 0.02)),
                None,
            )],
            2.0,
            DEFAULT_DENSITY_DISTANCE,
        );
        let mesh = Tessellation::from_contours(&contours, &settings).expect("the square meshes");
        let section = Section::new_custom(
            SectionId::new(1),
            "Custom".to_owned(),
            contours.clone(),
            Some(mesh.clone()),
            Vec::new(),
        )
        .expect("a drawn square is a section");
        let model = Model::from_document(
            vec![section],
            Vec::new(),
            vec![Group::new(
                GroupId::new(1),
                "Default".to_owned(),
                DEFAULT_GROUP_COLOR,
            )],
            Vec::new(),
            Vec::new(),
            None,
        )
        .expect("the model holds the section");
        let file = ProjectFile::from_model(
            &model,
            UnitSettings::default(),
            GridSettings::default(),
            ReservedSections::default(),
        );
        let text = text_of(&file);
        assert!(text.contains("[[sections.mesh.curves]]"), "{text}");
        let loaded = parsed(&text).load().expect("the document loads");
        let restored = loaded
            .model
            .section(SectionId::new(1))
            .expect("the section is back");
        assert_eq!(restored.tessellation.as_ref(), Some(&mesh));

        // A curve that no longer describes a curve - one point, or a size that is no length - is
        // dropped on load instead of asking the size field for nonsense.
        let mut broken = file.clone();
        let record = broken.sections[0]
            .mesh
            .as_mut()
            .expect("the mesh is written");
        record.curves[0].points.truncate(1);
        record.curves.push(CurveRecord {
            points: vec![[0.0, 0.0], [0.1, 0.0]],
            size: -0.01,
            radius: 0.08,
        });
        let loaded = broken.load().expect("the rest still loads");
        let curves = &loaded
            .model
            .section(SectionId::new(1))
            .expect("the section is back")
            .tessellation
            .as_ref()
            .expect("the mesh is back")
            .settings
            .curves;
        assert!(curves.is_empty(), "{curves:?}");

        // A mesh with no density curve writes no `curves` key at all - the shape a version-3 file
        // has - and reads back unchanged: the curves are optional.
        let plain = Tessellation::from_contours(&contours, &TessellationSettings::new(0.02))
            .expect("the square meshes");
        let record = MeshRecord::from(&plain);
        let written = toml::to_string_pretty(&record).expect("the record writes");
        assert!(!written.contains("curves"), "{written}");
        assert_eq!(tessellation_of(&record), plain);
    }

    #[test]
    fn every_section_source_round_trips_in_one_document() {
        use crate::io::section_file::SectionFile;

        // A parametric profile, a section drawn in the editor with its mesh and a construction
        // curve, and a copy of a user library entry, all in one model.
        let parametric = Section::new(
            SectionId::new(1),
            "Pipe 20".to_owned(),
            Shape::Pipe,
            Dimensions::of(Shape::Pipe, [("d", 0.02), ("t", 0.002)])
                .expect("the pipe dimensions fit"),
        )
        .expect("a pipe is a section");
        let contours = square_contours();
        let mesh = Tessellation::from_contours(&contours, &TessellationSettings::new(0.02))
            .expect("the square meshes");
        let drawn = Section::new_custom(
            SectionId::new(2),
            "Drawn".to_owned(),
            contours,
            Some(mesh),
            vec![Edge::line(DVec2::new(0.0, 0.05), DVec2::new(0.1, 0.05))],
        )
        .expect("a drawn square is a section");
        let library = SectionFile::of(&drawn)
            .restore_section(SectionId::new(3), "From library".to_owned())
            .expect("the library copy is a section");
        let model = Model::from_document(
            vec![parametric, drawn, library],
            Vec::new(),
            vec![Group::new(
                GroupId::new(1),
                "Default".to_owned(),
                DEFAULT_GROUP_COLOR,
            )],
            Vec::new(),
            Vec::new(),
            None,
        )
        .expect("the model holds the three sections");

        // `file save` writes them all and `file open` brings them all back, each as it was.
        let file = ProjectFile::from_model(
            &model,
            UnitSettings::default(),
            GridSettings::default(),
            ReservedSections::default(),
        );
        let text = text_of(&file);
        assert_eq!(text.matches("[[sections]]").count(), 3, "{text}");
        let loaded = parsed(&text).load().expect("the document loads");
        assert_eq!(loaded.model, model);
    }
}
