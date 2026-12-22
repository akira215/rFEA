//! `file export`: the model as a DXF or DWG drawing.
//!
//! Every group becomes a layer carrying the group's colour, every member one straight
//! `LINE` on the layer of its group, and the coordinates are written in the project
//! length unit (`$INSUNITS` says which). Nodes are not written: a node is one end of a
//! member, not a `POINT` entity, which is what `docs/cad-exchange.md` pins.
//!
//! [`document`] is pure - it is the whole mapping and is tested without a file.

use std::path::Path;

use acadrust::types::Vector3;
use acadrust::{CadDocument, Color, DwgWriter, DxfWriter, EntityType, Layer, Line};

use crate::app::settings::LengthUnit;
use crate::model::units::from_metres;
use crate::model::{GroupId, Model};

use super::{CadError, CadFormat, DrawingVersion, insunits_code};

/// What one export wrote.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ExportSummary {
    /// How many members the drawing holds.
    pub(crate) beams: usize,
    /// How many layers the drawing holds - one per group.
    pub(crate) layers: usize,
}

/// Writes the members of `model` to `path`, in the format its extension names and
/// the drawing release `version` asks for.
///
/// # Errors
///
/// [`CadError::UnsupportedFormat`] when the name is neither `.dxf` nor `.dwg`,
/// [`CadError::Build`] when the document cannot be assembled and [`CadError::Write`]
/// when the file cannot be written.
pub(crate) fn write(
    model: &Model,
    path: &Path,
    unit: LengthUnit,
    version: DrawingVersion,
) -> Result<ExportSummary, CadError> {
    let format = CadFormat::from_path(path).ok_or(CadError::UnsupportedFormat)?;
    let mut document = document(model, unit)?;
    // The DWG writer reads the release from the document; the DXF writer is told
    // explicitly (the same value), so a down-save is requested in one place.
    document.version = version.dxf_version();
    let write = match format {
        CadFormat::Dxf => DxfWriter::new(&document)
            .with_version(version.dxf_version())
            .write_to_file(path),
        CadFormat::Dwg => DwgWriter::write_to_file(path, &document),
    };
    write.map_err(|source| CadError::Write {
        path: path.to_path_buf(),
        source,
    })?;
    Ok(ExportSummary {
        beams: model.beams().count(),
        layers: model.groups().count(),
    })
}

/// The drawing `model` becomes: one layer per group, one line per member.
///
/// # Errors
///
/// [`CadError::Build`] when the drawing cannot take an entity.
pub(crate) fn document(model: &Model, unit: LengthUnit) -> Result<CadDocument, CadError> {
    let mut document = CadDocument::new();
    document.header.insertion_units = insunits_code(unit);

    // One layer per group, named after it. The name is a group name, so it is
    // sanitised to DXF's symbol-table rules and made unique case-insensitively (DXF
    // stores table names that way). A name the drawing already holds - the built-in
    // `0` layer, say - is reused: the group's colour replaces the layer's.
    let mut layers: Vec<(GroupId, String)> = Vec::new();
    let mut claimed: Vec<String> = Vec::new();
    for group in model.groups() {
        let name = unique_layer_name(&claimed, &group.name);
        claimed.push(name.clone());
        // A DXF/DWG layer colour has no alpha: the group's RGB goes out, its alpha stays in rFEA.
        document.layers.add_or_replace(Layer::with_color(
            name.clone(),
            Color::from_rgb(group.color[0], group.color[1], group.color[2]),
        ));
        layers.push((group.id, name));
    }

    for beam in model.beams() {
        let Some((start, end)) = model.beam_ends(beam) else {
            continue;
        };
        let layer = layers
            .iter()
            .find(|(id, _)| *id == beam.group)
            .map(|(_, name)| name.clone())
            .unwrap_or_default();
        let mut line = Line::from_points(cad_point(start, unit), cad_point(end, unit));
        line.common.layer = layer;
        // The group's colour is the layer's colour: the member itself is ByLayer.
        line.common.color = Color::ByLayer;
        document
            .add_entity(EntityType::Line(line))
            .map_err(CadError::Build)?;
    }
    Ok(document)
}

/// `position` in the project length unit.
fn cad_point(position: bevy::math::DVec3, unit: LengthUnit) -> Vector3 {
    Vector3::new(
        from_metres(unit, position.x),
        from_metres(unit, position.y),
        from_metres(unit, position.z),
    )
}

/// `wanted`, made unique among the names the groups before it `claimed`, by appending a
/// number.
///
/// DXF compares table names case-insensitively, so a group named `Walls` and one named
/// `WALLS` would be one layer: the second one takes a number.
fn unique_layer_name(claimed: &[String], wanted: &str) -> String {
    let base = layer_name_of(wanted);
    let is_taken = |name: &str| claimed.iter().any(|other| other.eq_ignore_ascii_case(name));
    if !is_taken(&base) {
        return base;
    }
    let mut suffix = 2;
    loop {
        let candidate = format!("{base} {suffix}");
        if !is_taken(&candidate) {
            return candidate;
        }
        suffix += 1;
    }
}

/// A group name as a DXF layer name.
///
/// DXF symbol-table names may not hold `< > / \ " : ; ? * | =` or a control character,
/// so each becomes `_`; an empty name becomes `Layer`. A name is at most 255
/// characters - counted in characters, so a truncated name never splits one.
fn layer_name_of(name: &str) -> String {
    const FORBIDDEN: [char; 11] = ['<', '>', '/', '\\', '"', ':', ';', '?', '*', '|', '='];
    let cleaned: String = name
        .trim()
        .chars()
        .map(|character| {
            if FORBIDDEN.contains(&character) || character.is_control() {
                '_'
            } else {
                character
            }
        })
        .collect();
    let name = if cleaned.is_empty() {
        "Layer".to_owned()
    } else {
        cleaned
    };
    name.chars().take(255).collect()
}

#[cfg(test)]
mod tests {
    use bevy::math::DVec3;

    use super::*;
    use crate::model::{Beam, BeamId, Group, ModelEdit, Node, NodeId};

    /// A model with two groups and two members: `1 -> 2` in `Walls`, `2 -> 3` in
    /// `Steel beams`.
    fn model() -> Model {
        let mut model = Model::default();
        let walls = GroupId::new(model.next_group_id().get());
        let steel = GroupId::new(walls.get() + 1);
        let first = NodeId::new(model.next_id().get());
        let second = NodeId::new(first.get() + 1);
        let third = NodeId::new(first.get() + 2);
        let batch = ModelEdit::Batch(vec![
            ModelEdit::AddGroup(Group::new(walls, "Walls".to_owned(), [255, 0, 0, 255])),
            ModelEdit::AddGroup(Group::new(
                steel,
                "Steel beams".to_owned(),
                [0, 128, 255, 255],
            )),
            ModelEdit::Add(Node::new(first, DVec3::ZERO)),
            ModelEdit::Add(Node::new(second, DVec3::new(4.0, 0.0, 0.0))),
            ModelEdit::Add(Node::new(third, DVec3::new(4.0, 3.0, 0.0))),
            ModelEdit::AddBeam(Beam::new(BeamId::new(1), first, second, 0.0, walls)),
            ModelEdit::AddBeam(Beam::new(BeamId::new(2), second, third, 0.0, steel)),
        ]);
        model
            .apply(&batch)
            .expect("the model holds one member per group");
        model
    }

    /// The layer every `LINE` of `document` is drawn on, in entity order.
    fn line_layers(document: &CadDocument) -> Vec<&str> {
        document
            .entities()
            .filter_map(|entity| match entity {
                EntityType::Line(line) => Some(line.common.layer.as_str()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn the_members_of_a_group_are_lines_on_its_layer() {
        let document = document(&model(), LengthUnit::Meter).expect("the drawing is built");
        assert_eq!(line_layers(&document), ["Walls", "Steel beams"]);

        // The group's colour is the layer's colour; the line itself is ByLayer.
        let walls = document.layers.get("Walls").expect("the layer is there");
        assert_eq!(walls.color, Color::from_rgb(255, 0, 0));
        let first = document
            .entities()
            .find_map(|entity| match entity {
                EntityType::Line(line) => Some(line),
                _ => None,
            })
            .expect("the first member is a line");
        assert_eq!(first.common.color, Color::ByLayer);

        // The drawing says its coordinates are metres.
        assert_eq!(document.header.insertion_units, 6);
    }

    #[test]
    fn no_node_is_written_as_a_point() {
        let document = document(&model(), LengthUnit::Meter).expect("the drawing is built");
        assert!(
            !document
                .entities()
                .any(|entity| matches!(entity, EntityType::Point(_))),
            "a node is one end of a member, not a POINT entity"
        );
        assert_eq!(document.entities().count(), 2);
    }

    #[test]
    fn the_coordinates_are_written_in_the_project_unit() {
        let document = document(&model(), LengthUnit::Millimeter).expect("the drawing is built");
        assert_eq!(document.header.insertion_units, 4);
        let mut ends: Vec<f64> = document
            .entities()
            .filter_map(|entity| match entity {
                EntityType::Line(line) => Some(line.end.x.max(line.start.x)),
                _ => None,
            })
            .collect();
        ends.sort_by(f64::total_cmp);
        // Four metres are 4000 millimetres.
        assert!(
            ends.iter().any(|value| (value - 4000.0).abs() < 1e-9),
            "{ends:?}"
        );
    }

    #[test]
    fn a_layer_name_is_sanitised_and_made_unique() {
        let mut model = Model::default();
        let first = GroupId::new(model.next_group_id().get());
        let second = GroupId::new(first.get() + 1);
        let start = NodeId::new(model.next_id().get());
        let end = NodeId::new(start.get() + 1);
        model
            .apply(&ModelEdit::Batch(vec![
                ModelEdit::AddGroup(Group::new(first, "A/B".to_owned(), [1, 2, 3, 255])),
                ModelEdit::AddGroup(Group::new(second, "A_B".to_owned(), [4, 5, 6, 255])),
                ModelEdit::Add(Node::new(start, DVec3::ZERO)),
                ModelEdit::Add(Node::new(end, DVec3::new(1.0, 0.0, 0.0))),
                ModelEdit::AddBeam(Beam::new(BeamId::new(1), start, end, 0.0, first)),
                ModelEdit::AddBeam(Beam::new(BeamId::new(2), end, start, 0.0, second)),
            ]))
            .expect("the model applies");
        let document = document(&model, LengthUnit::Meter).expect("the drawing is built");
        assert!(document.layers.contains("A_B"));
        // The second name would collide case-insensitively, so it takes a number.
        assert!(
            document.layers.contains("A_B 2"),
            "{:?}",
            document.layers.names().collect::<Vec<_>>()
        );
    }

    #[test]
    fn a_group_named_like_the_default_layer_reuses_it() {
        let mut model = Model::default();
        let zero = model.next_group_id();
        let start = NodeId::new(model.next_id().get());
        let end = NodeId::new(start.get() + 1);
        model
            .apply(&ModelEdit::Batch(vec![
                ModelEdit::AddGroup(Group::new(zero, "0".to_owned(), [10, 20, 30, 255])),
                ModelEdit::Add(Node::new(start, DVec3::ZERO)),
                ModelEdit::Add(Node::new(end, DVec3::new(1.0, 0.0, 0.0))),
                ModelEdit::AddBeam(Beam::new(BeamId::new(1), start, end, 0.0, zero)),
            ]))
            .expect("the model applies");
        let document = document(&model, LengthUnit::Meter).expect("the drawing is built");
        // The built-in `0` layer takes the group's colour; no `0 2` is invented.
        let built_in = document.layers.get("0").expect("the built-in layer");
        assert_eq!(built_in.color, Color::from_rgb(10, 20, 30));
        assert!(!document.layers.contains("0 2"));
        assert!(line_layers(&document).contains(&"0"));
    }

    use std::sync::atomic::{AtomicU32, Ordering};

    /// A throw-away folder in the temporary directory.
    struct TempDir {
        /// Folder created by [`TempDir::new`] and removed on drop.
        path: std::path::PathBuf,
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

    /// Writes `model` to a drawing and reads it back into a fresh model.
    fn round_trip(extension: &str, version: DrawingVersion) -> Model {
        let dir = TempDir::new("cad-roundtrip");
        let path = dir.path.join(format!("frame.{extension}"));
        let model = model();
        let summary =
            write(&model, &path, LengthUnit::Meter, version).expect("the drawing is written");
        assert_eq!(summary.beams, 2);
        // One layer per group: `Default`, `Walls` and `Steel beams`.
        assert_eq!(summary.layers, 3);

        let fresh = Model::default();
        let plan = super::super::import::plan_file(&fresh, &path, LengthUnit::Meter)
            .expect("the drawing is read");
        let mut fresh = fresh;
        fresh.apply(&plan.edit).expect("the import applies");
        fresh
    }

    #[test]
    fn a_dxf_round_trip_keeps_the_members_and_the_layers() {
        let fresh = round_trip("dxf", DrawingVersion::default());
        assert_eq!(fresh.beams().count(), 2);
        assert_eq!(fresh.nodes().count(), 3);
        let walls = fresh
            .group_named("Walls")
            .expect("the layer became a group");
        assert_eq!(walls.color, [255, 0, 0, 255]);
        assert_eq!(fresh.beams_in(walls.id), 1);
    }

    #[test]
    fn a_dwg_round_trip_keeps_the_members_and_the_layers() {
        let fresh = round_trip("dwg", DrawingVersion::default());
        assert_eq!(fresh.beams().count(), 2);
        assert_eq!(fresh.nodes().count(), 3);
        let walls = fresh
            .group_named("Walls")
            .expect("the layer became a group");
        assert_eq!(walls.color, [255, 0, 0, 255]);
    }

    #[test]
    fn every_export_version_writes_the_requested_release() {
        use acadrust::{DwgReader, DxfReader};

        let dir = TempDir::new("cad-versions");
        for format in CadFormat::ALL {
            for version in DrawingVersion::ALL {
                let path = dir.path.join(format!(
                    "frame-{}-{}.{}",
                    format.extension(),
                    version.name(),
                    format.extension()
                ));
                let model = model();
                write(&model, &path, LengthUnit::Meter, version).expect("the drawing is written");
                let document = match format {
                    CadFormat::Dxf => DxfReader::from_file(&path)
                        .expect("the DXF opens")
                        .read()
                        .expect("the DXF is read"),
                    CadFormat::Dwg => DwgReader::from_file(&path)
                        .expect("the DWG opens")
                        .read()
                        .expect("the DWG is read"),
                };
                assert_eq!(
                    document.version,
                    version.dxf_version(),
                    "{} {}",
                    format.name(),
                    version.name()
                );
                assert_eq!(document.entities().count(), 2);
            }
        }
    }
}
