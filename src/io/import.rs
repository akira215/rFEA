//! `file import`: the drawing -> model plan.
//!
//! Reading is a straight dispatch to the `acadrust` reader of the file's extension;
//! the planning itself ([`plan`]) is pure - it takes the drawing and the model and
//! answers the [`ModelEdit`] that adds what the model represents, so it is tested
//! without a single file on disk.
//!
//! The rules (`docs/cad-exchange.md`):
//! - a **line** is one member; a **polyline** is split into its elementary segments,
//!   the closing one included when it is closed - each segment is one member;
//! - a **point** is a node;
//! - a **layer** is a group: an existing group of that name takes the members, a new
//!   one is created with the layer's colour;
//! - endpoints are shared: two members meeting on one point share one node, so an
//!   import never stacks a second node on a point the model already holds.
//!
//! Everything is one `ModelEdit::Batch` (the nodes, then the groups, then the
//! members - the model only needs a group to exist before the member that names it),
//! so the whole import is one history entry and one `undo` takes it back - including
//! the groups it created.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::Path;

use acadrust::{CadDocument, Color, DwgReader, DxfReader, EntityType};
use bevy::math::DVec3;

use crate::app::settings::LengthUnit;
use crate::model::units::to_metres;
use crate::model::{
    Beam, BeamId, DEFAULT_GROUP_COLOR, Group, GroupId, Model, ModelEdit, Node, NodeId,
};

use super::{CadError, CadFormat, insunits_metres};

/// What one import would do to the model.
pub(crate) struct ImportPlan {
    /// The batch that adds the groups, the nodes and the members.
    pub(crate) edit: ModelEdit,
    /// The line the history records; `undo` echoes it.
    pub(crate) label: String,
    /// Everything the console prints, the label first.
    pub(crate) lines: Vec<String>,
}

/// Reads `path` and plans the import into `model`.
///
/// The drawing unit comes from the file's `$INSUNITS`; a file that carries none
/// (or an unknown code) is read in the project length unit, which is what the user
/// typed the model in.
///
/// # Errors
///
/// [`CadError::UnsupportedFormat`] when the name is neither `.dxf` nor `.dwg`,
/// [`CadError::Read`] when the file cannot be read, and the planning errors of
/// [`plan`].
pub(crate) fn plan_file(
    model: &Model,
    path: &Path,
    unit: LengthUnit,
) -> Result<ImportPlan, CadError> {
    let format = CadFormat::from_path(path).ok_or(CadError::UnsupportedFormat)?;
    let document = read(path, format)?;
    let scale =
        insunits_metres(document.header.insertion_units).unwrap_or_else(|| to_metres(unit, 1.0));
    plan(model, &document, scale, &source_name(path), unit)
}

/// Reads the drawing at `path` in `format`.
fn read(path: &Path, format: CadFormat) -> Result<CadDocument, CadError> {
    let read_error = |source| CadError::Read {
        path: path.to_path_buf(),
        source,
    };
    match format {
        CadFormat::Dxf => DxfReader::from_file(path)
            .map_err(read_error)?
            .read()
            .map_err(read_error),
        CadFormat::Dwg => DwgReader::from_file(path)
            .map_err(read_error)?
            .read()
            .map_err(read_error),
    }
}

/// The file name a log line names the drawing by.
fn source_name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

/// Plans the import of `document` into `model`.
///
/// `metres_per_unit` is the length of one drawing unit in metres; `fallback_unit`
/// only names the unit in the log when the drawing carries no `$INSUNITS`.
///
/// # Errors
///
/// [`CadError::NothingToImport`] when the drawing holds no line, polyline or point,
/// and [`CadError::NothingNew`] when everything it holds is already in the model.
pub(crate) fn plan(
    model: &Model,
    document: &CadDocument,
    metres_per_unit: f64,
    source: &str,
    fallback_unit: LengthUnit,
) -> Result<ImportPlan, CadError> {
    let mut drawing = Drawing::default();
    for entity in document.entities() {
        drawing.absorb(entity, metres_per_unit);
    }
    if drawing.segments.is_empty() && drawing.points.is_empty() {
        return Err(CadError::NothingToImport);
    }

    let mut edits: Vec<ModelEdit> = Vec::new();
    let mut lines: Vec<String> = Vec::new();

    // One node per point: the model's own nodes seed the map, so an endpoint the
    // model already holds reuses it instead of stacking a second node on the point.
    let mut nodes: HashMap<PositionKey, NodeId> = HashMap::new();
    for node in model.nodes() {
        nodes.entry(position_key(node.position)).or_insert(node.id);
    }
    let mut pairs: HashSet<(NodeId, NodeId)> = model
        .beams()
        .map(|beam| node_pair(beam.start, beam.end))
        .collect();
    let mut next_node = model.next_id().get();
    let mut next_beam = model.next_beam_id().get();
    let mut created_nodes = 0;

    // The points first, so a member's end that is also a point entity resolves to
    // the same node the point created.
    for point in &drawing.points {
        resolve_node(
            *point,
            &mut nodes,
            &mut edits,
            &mut next_node,
            &mut created_nodes,
        );
    }

    // Both ends of every segment are resolved, and the segments that add a member are
    // kept: a zero-length one is no member, and one between two nodes a member already
    // joins would duplicate it - the cleaner would only delete it again.
    let mut members: Vec<Member> = Vec::new();
    for (index, segment) in drawing.segments.iter().enumerate() {
        if position_key(segment.start) == position_key(segment.end) {
            continue;
        }
        let start = resolve_node(
            segment.start,
            &mut nodes,
            &mut edits,
            &mut next_node,
            &mut created_nodes,
        );
        let end = resolve_node(
            segment.end,
            &mut nodes,
            &mut edits,
            &mut next_node,
            &mut created_nodes,
        );
        let pair = node_pair(start, end);
        if !pairs.insert(pair) {
            continue;
        }
        members.push(Member {
            segment: index,
            start,
            end,
        });
    }

    // A group is only created for a layer a member really joined.
    let layers = member_layers(&drawing, &members);
    let groups = plan_groups(model, document, &layers, &mut edits, &mut lines);
    for member in &members {
        let segment = &drawing.segments[member.segment];
        let Some(group) = groups.get(&segment.layer.to_lowercase()).copied() else {
            continue;
        };
        edits.push(ModelEdit::AddBeam(Beam::new(
            BeamId::new(next_beam),
            member.start,
            member.end,
            0.0,
            group,
        )));
        next_beam += 1;
    }

    if edits.is_empty() {
        return Err(CadError::NothingNew);
    }

    let created_beams = members.len();
    let label = format!(
        "imported {} and {} from {source}",
        count(created_beams, "beam"),
        count(created_nodes, "node")
    );
    let mut all = vec![label.clone()];
    all.append(&mut lines);
    all.push(unit_line(document, fallback_unit));
    if drawing.ignored > 0 {
        let kinds: Vec<&str> = drawing.ignored_kinds.into_iter().collect();
        all.push(format!(
            "ignored {} the model does not represent ({})",
            count(drawing.ignored, "entity"),
            kinds.join(", ")
        ));
    }
    Ok(ImportPlan {
        edit: ModelEdit::Batch(edits),
        label,
        lines: all,
    })
}

/// The position key two endpoints share when they stand on the same point.
///
/// The model stores metres in `f64`; a drawing is quantised to the model's geometric
/// tolerance, one micrometre (`Beam::is_on_segment` works within the same order of
/// magnitude), so two coordinates that differ only by the last digits of a conversion
/// still land on one node.
type PositionKey = (i64, i64, i64);

/// One segment of the drawing that becomes a member.
struct Member {
    /// Index of the segment in [`Drawing::segments`].
    segment: usize,
    /// The node the member starts at.
    start: NodeId,
    /// The node the member ends at.
    end: NodeId,
}

/// One straight piece of the drawing that becomes a member.
struct Segment {
    /// The layer the entity was drawn on - the group the member joins.
    layer: String,
    /// Where the piece starts, in metres.
    start: DVec3,
    /// Where the piece ends, in metres.
    end: DVec3,
}

/// Everything the drawing holds that the model can take.
#[derive(Default)]
struct Drawing {
    /// Line entities and the segments of polylines.
    segments: Vec<Segment>,
    /// Point entities.
    points: Vec<DVec3>,
    /// How many entities the model does not represent.
    ignored: usize,
    /// The kinds of those entities, for the log line.
    ignored_kinds: BTreeSet<&'static str>,
}

impl Drawing {
    /// Adds one entity to the drawing, positions converted to metres.
    fn absorb(&mut self, entity: &EntityType, scale: f64) {
        match entity {
            EntityType::Line(line) => {
                self.segment(
                    &line.common.layer,
                    point(line.start),
                    point(line.end),
                    scale,
                );
            }
            EntityType::LwPolyline(polyline) => {
                let points: Vec<DVec3> = polyline
                    .vertices
                    .iter()
                    .map(|vertex| {
                        DVec3::new(vertex.location.x, vertex.location.y, polyline.elevation)
                    })
                    .collect();
                self.polyline(&polyline.common.layer, &points, polyline.is_closed, scale);
            }
            EntityType::Polyline(polyline) => {
                let points: Vec<DVec3> = polyline
                    .vertices
                    .iter()
                    .map(|v| point(v.location))
                    .collect();
                self.polyline(&polyline.common.layer, &points, polyline.is_closed(), scale);
            }
            EntityType::Polyline2D(polyline) => {
                let points: Vec<DVec3> = polyline
                    .vertices
                    .iter()
                    .map(|vertex| {
                        // A 2D polyline carries its height on the vertices when it has
                        // one, and on the entity when they are flat.
                        let z = if vertex.location.z == 0.0 {
                            polyline.elevation
                        } else {
                            vertex.location.z
                        };
                        DVec3::new(vertex.location.x, vertex.location.y, z)
                    })
                    .collect();
                self.polyline(&polyline.common.layer, &points, polyline.is_closed(), scale);
            }
            EntityType::Polyline3D(polyline) => {
                let points: Vec<DVec3> = polyline
                    .vertices
                    .iter()
                    .map(|vertex| point(vertex.position))
                    .collect();
                self.polyline(&polyline.common.layer, &points, polyline.is_closed(), scale);
            }
            EntityType::Point(entity) => {
                self.points.push(point(entity.location) * scale);
            }
            other => {
                self.ignored += 1;
                self.ignored_kinds.insert(kind_of(other));
            }
        }
    }

    /// Adds one straight segment, scaled to metres.
    fn segment(&mut self, layer: &str, start: DVec3, end: DVec3, scale: f64) {
        self.segments.push(Segment {
            layer: layer.to_owned(),
            start: start * scale,
            end: end * scale,
        });
    }

    /// Splits a polyline into elementary segments, the closing one included.
    fn polyline(&mut self, layer: &str, points: &[DVec3], closed: bool, scale: f64) {
        for window in points.windows(2) {
            self.segment(layer, window[0], window[1], scale);
        }
        if let (true, Some(first), Some(last)) = (closed, points.first(), points.last()) {
            // A drawing that repeats the first point at the end already closed it.
            if first != last {
                self.segment(layer, *last, *first, scale);
            }
        }
    }
}

/// One position of the drawing, as the model's `DVec3`.
fn point(value: acadrust::types::Vector3) -> DVec3 {
    DVec3::new(value.x, value.y, value.z)
}

/// The layers the members joined, sorted and deduplicated.
///
/// Sorted so the group ids a drawing creates and the log lines that announce them are
/// the same on every import of the same file.
fn member_layers<'a>(drawing: &'a Drawing, members: &[Member]) -> Vec<&'a str> {
    let mut layers: Vec<&str> = members
        .iter()
        .map(|member| drawing.segments[member.segment].layer.as_str())
        .collect();
    layers.sort_unstable();
    layers.dedup();
    layers
}

/// Resolves every layer a member came from to a group, creating the missing ones.
///
/// A layer is matched to an existing group by name, case-insensitively (DXF layer
/// names are case-insensitive too), and that group keeps its colour: importing into a
/// model that already has `Walls` paints the new members with the group's colour, it
/// never recolours it. A layer no group holds becomes a group painted with the
/// layer's colour. The layers are visited sorted, so a drawing always produces the
/// same ids and the same log lines.
fn plan_groups(
    model: &Model,
    document: &CadDocument,
    layers: &[&str],
    edits: &mut Vec<ModelEdit>,
    lines: &mut Vec<String>,
) -> HashMap<String, GroupId> {
    let mut groups: HashMap<String, GroupId> = HashMap::new();
    let mut taken: Vec<String> = model.groups().map(|group| group.name.clone()).collect();
    let mut next_group = model.next_group_id().get();
    for layer in layers {
        let layer = *layer;
        let key = layer.to_lowercase();
        if groups.contains_key(&key) {
            continue;
        }
        if let Some(existing) = model
            .groups()
            .find(|group| group.name.eq_ignore_ascii_case(layer))
        {
            groups.insert(key, existing.id);
            continue;
        }
        let name = unique_group_name(&taken, &group_name_of(layer));
        taken.push(name.clone());
        let id = GroupId::new(next_group);
        next_group += 1;
        let color = layer_colour(document, layer);
        edits.push(ModelEdit::AddGroup(Group::new(id, name.clone(), color)));
        groups.insert(key, id);
        lines.push(format!("group {} added: {} #{}", id, name, hex(color)));
    }
    groups
}

/// The node at `position`, created in `edits` when no node is there yet.
fn resolve_node(
    position: DVec3,
    nodes: &mut HashMap<PositionKey, NodeId>,
    edits: &mut Vec<ModelEdit>,
    next_node: &mut u64,
    created: &mut usize,
) -> NodeId {
    let key = position_key(position);
    if let Some(id) = nodes.get(&key) {
        return *id;
    }
    let id = NodeId::new(*next_node);
    *next_node += 1;
    edits.push(ModelEdit::Add(Node::new(id, position)));
    nodes.insert(key, id);
    *created += 1;
    id
}

/// A layer name as a group name: trimmed, and without the double quote the command
/// line could not carry.
fn group_name_of(layer: &str) -> String {
    let name = layer.trim().replace('"', "'");
    if name.is_empty() {
        "Layer".to_owned()
    } else {
        name
    }
}

/// `wanted`, made unique among `taken` by appending a number.
///
/// The same rule `model group add` applies, so an imported layer named like an
/// existing group does not create a group the model would refuse.
fn unique_group_name(taken: &[String], wanted: &str) -> String {
    if !taken.iter().any(|name| name == wanted) {
        return wanted.to_owned();
    }
    let mut suffix = 2;
    loop {
        let candidate = format!("{wanted} {suffix}");
        if !taken.iter().any(|name| name == &candidate) {
            return candidate;
        }
        suffix += 1;
    }
}

/// The colour a group created from `layer` is painted with.
///
/// The layer's own colour, opaque: a drawing has no alpha for a layer colour. AutoCAD's
/// colour 7 is the default pen - white on a dark background, black on a light one - so it
/// takes rFEA's default group colour instead; a layer without a usable colour does too.
fn layer_colour(document: &CadDocument, layer: &str) -> [u8; 4] {
    let Some(entry) = document.layers.get(layer) else {
        return DEFAULT_GROUP_COLOR;
    };
    match entry.color {
        Color::Rgb { r, g, b } => [r, g, b, 255],
        Color::Index(7) => DEFAULT_GROUP_COLOR,
        other => other
            .rgb()
            .map(|(r, g, b)| [r, g, b, 255])
            .unwrap_or(DEFAULT_GROUP_COLOR),
    }
}

/// The quantised key of `position` (see [`PositionKey`]).
fn position_key(position: DVec3) -> PositionKey {
    (
        micrometres(position.x),
        micrometres(position.y),
        micrometres(position.z),
    )
}

/// One coordinate in micrometres, rounded to the nearest one.
fn micrometres(value: f64) -> i64 {
    // A float-to-integer cast saturates and maps NaN to zero, so even a coordinate a
    // drawing made no sense of cannot panic here.
    (value * 1e6).round() as i64
}

/// Both ids of a member, in one order, so `a -> b` and `b -> a` compare equal.
fn node_pair(first: NodeId, second: NodeId) -> (NodeId, NodeId) {
    (first.min(second), first.max(second))
}

/// `n` and its noun, singular or plural.
fn count(n: usize, noun: &str) -> String {
    if n == 1 {
        format!("1 {noun}")
    } else {
        format!("{n} {noun}s")
    }
}

/// The line the console prints after an import, naming the unit it was read in.
fn unit_line(document: &CadDocument, fallback: LengthUnit) -> String {
    let code = document.header.insertion_units;
    match insunits_metres(code) {
        Some(_) => format!("units: $INSUNITS {code}"),
        None => format!("units: {} (project unit, no $INSUNITS)", fallback.name()),
    }
}

/// A colour as the `#RRGGBB` the console prints - or `#RRGGBBAA` while it is translucent.
fn hex(color: [u8; 4]) -> String {
    if color[3] == 255 {
        format!("{:02X}{:02X}{:02X}", color[0], color[1], color[2])
    } else {
        format!(
            "{:02X}{:02X}{:02X}{:02X}",
            color[0], color[1], color[2], color[3]
        )
    }
}

/// The name an ignored entity is logged under.
fn kind_of(entity: &EntityType) -> &'static str {
    match entity {
        EntityType::Circle(_) => "Circle",
        EntityType::Arc(_) => "Arc",
        EntityType::Ellipse(_) => "Ellipse",
        EntityType::Text(_) => "Text",
        EntityType::MText(_) => "MText",
        EntityType::Spline(_) => "Spline",
        EntityType::Hatch(_) => "Hatch",
        EntityType::Solid(_) | EntityType::Solid3D(_) | EntityType::Region(_) => "Solid",
        EntityType::Insert(_) => "Block reference",
        EntityType::Dimension(_) => "Dimension",
        EntityType::Ray(_) | EntityType::XLine(_) => "Construction line",
        _ => "Other",
    }
}

#[cfg(test)]
mod tests {
    use acadrust::types::{Vector2, Vector3};
    use acadrust::{Circle, Layer, Line, LwPolyline, Point};

    use super::*;

    /// A drawing holding `layers`.
    fn drawing(layers: &[(&str, [u8; 3])]) -> CadDocument {
        let mut document = CadDocument::new();
        for (name, [red, green, blue]) in layers {
            document.layers.add_or_replace(Layer::with_color(
                *name,
                Color::from_rgb(*red, *green, *blue),
            ));
        }
        document
    }

    /// Adds a `LINE` on `layer`.
    fn add_line(document: &mut CadDocument, layer: &str, from: DVec3, to: DVec3) {
        let mut line = Line::from_points(
            Vector3::new(from.x, from.y, from.z),
            Vector3::new(to.x, to.y, to.z),
        );
        line.common.layer = layer.to_owned();
        document
            .add_entity(EntityType::Line(line))
            .expect("the line is added");
    }

    /// Adds a lightweight polyline on `layer`.
    fn add_polyline(document: &mut CadDocument, layer: &str, points: &[(f64, f64)], closed: bool) {
        let mut polyline =
            LwPolyline::from_points(points.iter().map(|(x, y)| Vector2::new(*x, *y)).collect());
        polyline.is_closed = closed;
        polyline.common.layer = layer.to_owned();
        document
            .add_entity(EntityType::LwPolyline(polyline))
            .expect("the polyline is added");
    }

    /// Adds a `POINT` on `layer`.
    fn add_point(document: &mut CadDocument, layer: &str, at: DVec3) {
        let mut point = Point::at(Vector3::new(at.x, at.y, at.z));
        point.common.layer = layer.to_owned();
        document
            .add_entity(EntityType::Point(point))
            .expect("the point is added");
    }

    /// Plans and applies the import of `document` into `model`.
    fn import(model: &Model, document: &CadDocument, scale: f64) -> (Model, ImportPlan) {
        let plan = plan(model, document, scale, "drawing.dxf", LengthUnit::Meter)
            .expect("the drawing plans");
        let mut model = model.clone();
        model.apply(&plan.edit).expect("the batch applies");
        (model, plan)
    }

    #[test]
    fn two_lines_sharing_an_end_share_one_node() {
        let mut document = drawing(&[("Walls", [255, 0, 0])]);
        add_line(
            &mut document,
            "Walls",
            DVec3::ZERO,
            DVec3::new(1.0, 0.0, 0.0),
        );
        add_line(
            &mut document,
            "Walls",
            DVec3::new(1.0, 0.0, 0.0),
            DVec3::new(1.0, 1.0, 0.0),
        );

        let (model, plan) = import(&Model::default(), &document, 1.0);
        assert_eq!(model.nodes().count(), 3);
        assert_eq!(model.beams().count(), 2);
        assert!(plan.label.starts_with("imported 2 beams and 3 nodes"));

        // The layer became a group painted with its colour, and both members are in it.
        let group = model.group_named("Walls").expect("the layer made a group");
        assert_eq!(group.color, [255, 0, 0, 255]);
        assert_eq!(model.beams_in(group.id), 2);
    }

    #[test]
    fn a_polyline_is_split_into_elementary_segments() {
        let mut document = drawing(&[("Beams", [0, 0, 255])]);
        add_polyline(
            &mut document,
            "Beams",
            &[(0.0, 0.0), (2.0, 0.0), (2.0, 2.0)],
            false,
        );
        let (open, _) = import(&Model::default(), &document, 1.0);
        assert_eq!(open.nodes().count(), 3);
        assert_eq!(open.beams().count(), 2);

        let mut document = drawing(&[("Beams", [0, 0, 255])]);
        add_polyline(
            &mut document,
            "Beams",
            &[(0.0, 0.0), (2.0, 0.0), (2.0, 2.0), (0.0, 2.0)],
            true,
        );
        let (closed, _) = import(&Model::default(), &document, 1.0);
        // Four vertices, four sides: the closing segment is a member too.
        assert_eq!(closed.nodes().count(), 4);
        assert_eq!(closed.beams().count(), 4);
    }

    #[test]
    fn a_point_becomes_a_node_and_nothing_else() {
        let mut document = drawing(&[("Markers", [0, 255, 0])]);
        add_point(&mut document, "Markers", DVec3::new(3.0, 4.0, 0.0));

        let (model, plan) = import(&Model::default(), &document, 1.0);
        assert_eq!(model.nodes().count(), 1);
        assert_eq!(model.beams().count(), 0);
        // A node has no group, so a layer of points creates none.
        assert!(model.group_named("Markers").is_none());
        assert!(plan.label.contains("1 node"));
    }

    #[test]
    fn an_existing_group_takes_the_members_and_keeps_its_colour() {
        let mut model = Model::default();
        let walls = model.next_group_id();
        model
            .apply(&ModelEdit::AddGroup(Group::new(
                walls,
                "Walls".to_owned(),
                [1, 2, 3, 255],
            )))
            .expect("the group is added");

        // The layer differs in case only: DXF layer names are case-insensitive.
        let mut document = drawing(&[("WALLS", [255, 0, 0])]);
        add_line(
            &mut document,
            "WALLS",
            DVec3::ZERO,
            DVec3::new(1.0, 0.0, 0.0),
        );

        let (model, plan) = import(&model, &document, 1.0);
        assert_eq!(model.groups().count(), 2);
        let group = model.group_named("Walls").expect("the group is reused");
        assert_eq!(
            group.color,
            [1, 2, 3, 255],
            "an import never recolours a group"
        );
        assert_eq!(model.beams_in(walls), 1);
        // No group was created, so the log says nothing about one.
        assert!(!plan.lines.iter().any(|line| line.starts_with("group ")));
    }

    #[test]
    fn importing_the_same_drawing_twice_adds_nothing() {
        let mut document = drawing(&[("Walls", [255, 0, 0])]);
        add_line(
            &mut document,
            "Walls",
            DVec3::ZERO,
            DVec3::new(1.0, 0.0, 0.0),
        );
        add_line(
            &mut document,
            "Walls",
            DVec3::new(1.0, 0.0, 0.0),
            DVec3::new(2.0, 0.0, 0.0),
        );
        let (model, _) = import(&Model::default(), &document, 1.0);

        // The nodes are reused and the members already join them.
        let error = match plan(&model, &document, 1.0, "drawing.dxf", LengthUnit::Meter) {
            Err(error) => error,
            Ok(_) => panic!("a second import has nothing to add"),
        };
        assert!(matches!(error, CadError::NothingNew), "{error}");
    }

    #[test]
    fn an_empty_drawing_is_refused() {
        let error = match plan(
            &Model::default(),
            &CadDocument::new(),
            1.0,
            "empty.dxf",
            LengthUnit::Meter,
        ) {
            Err(error) => error,
            Ok(_) => panic!("an empty drawing has nothing to import"),
        };
        assert!(matches!(error, CadError::NothingToImport), "{error}");
    }

    #[test]
    fn one_undo_takes_the_whole_import_back() {
        let mut document = drawing(&[("Walls", [255, 0, 0]), ("Slab", [0, 255, 0])]);
        add_line(
            &mut document,
            "Walls",
            DVec3::ZERO,
            DVec3::new(1.0, 0.0, 0.0),
        );
        add_line(
            &mut document,
            "Slab",
            DVec3::ZERO,
            DVec3::new(0.0, 1.0, 0.0),
        );
        let (mut model, plan) = import(&Model::default(), &document, 1.0);
        assert_eq!(model.groups().count(), 3);

        model
            .apply(&plan.edit.inverted())
            .expect("the inverse applies");
        // The groups the import created are gone with the geometry.
        assert!(model.is_empty());
        assert_eq!(model.groups().count(), 1);
    }

    #[test]
    fn the_drawing_unit_scales_the_geometry_and_is_logged() {
        let mut document = drawing(&[("Walls", [255, 0, 0])]);
        document.header.insertion_units = 4; // millimetres
        add_line(
            &mut document,
            "Walls",
            DVec3::ZERO,
            DVec3::new(1000.0, 0.0, 0.0),
        );
        let first = plan(
            &Model::default(),
            &document,
            0.001,
            "walls.dxf",
            LengthUnit::Meter,
        )
        .expect("the drawing plans");
        let mut model = Model::default();
        model.apply(&first.edit).expect("the batch applies");
        let far = model
            .nodes()
            .map(|node| node.position.x)
            .fold(0.0, f64::max);
        assert!((far - 1.0).abs() < 1e-12, "{far}");
        assert!(first.lines.iter().any(|line| line.contains("$INSUNITS 4")));

        // A drawing without a unit falls back to the project unit, and says so.
        document.header.insertion_units = 0;
        let fallback = plan(
            &Model::default(),
            &document,
            0.001,
            "walls.dxf",
            LengthUnit::Meter,
        )
        .expect("the drawing plans");
        assert!(
            fallback
                .lines
                .iter()
                .any(|line| line.contains("project unit, no $INSUNITS"))
        );
    }

    #[test]
    fn an_entity_the_model_does_not_represent_is_counted() {
        let mut document = drawing(&[("Walls", [255, 0, 0])]);
        add_line(
            &mut document,
            "Walls",
            DVec3::ZERO,
            DVec3::new(1.0, 0.0, 0.0),
        );
        let mut circle = Circle::default();
        circle.common.layer = "Walls".to_owned();
        document
            .add_entity(EntityType::Circle(circle))
            .expect("the circle is added");

        let (model, plan) = import(&Model::default(), &document, 1.0);
        assert_eq!(model.beams().count(), 1);
        assert!(
            plan.lines
                .iter()
                .any(|line| line.contains("ignored 1 entity") && line.contains("Circle")),
            "{:?}",
            plan.lines
        );
    }
}
