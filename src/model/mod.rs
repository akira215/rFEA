//! Domain model of the structure: the single source of truth of the geometry.
//!
//! The model lives in one resource ([`Model`]) and the scene is *derived* from it
//! (`crate::viewport::nodes`), never the other way round: no ECS transform is
//! authoritative geometry. Every change goes through [`Model::apply`], which takes a
//! [`ModelEdit`] - the reversible vocabulary the command bus records on the undo
//! history (`crate::command::history`), so one model change is one stack entry and
//! `undo` always has an exact inverse to apply.
//!
//! Coordinates are SI metres in `f64` ([`DVec3`]): the solver that will consume this
//! model needs the precision, and the project's display unit is applied at the
//! command line and in the tool bar only (see [`units`]).
//!
//! Only nodes, beams and the groups the members are painted with exist so far. Materials,
//! sections, supports and loads arrive as new [`ModelEdit`] variants beside the node, beam and
//! group ones and as new maps beside [`Model::nodes`], [`Model::beams`] and [`Model::groups`].
//!
//! The document format that stores the model is [`crate::io::project`]: it reads a file into
//! [`Model::from_parts`] - the one door that validates a whole document against the same rules
//! [`Model::apply`] enforces - and writes it back out of the iterators below.

mod beam;
mod edit;
mod group;
mod material;
mod node;
mod section;
pub(crate) mod triangulate;
pub(crate) mod units;

use std::collections::BTreeMap;

use bevy::math::DVec3;
use bevy::prelude::*;

pub(crate) use beam::{Beam, BeamId, ON_BEAM_TOLERANCE};
pub(crate) use edit::ModelEdit;
pub(crate) use group::{DEFAULT_GROUP_COLOR, DEFAULT_GROUP_NAME, Group, GroupId};
pub(crate) use material::{Material, MaterialError, MaterialField, MaterialId};
pub(crate) use node::{Node, NodeId};
#[cfg(test)]
pub(crate) use section::MESH_CHORD;
pub(crate) use section::{
    ArcHandle, ArcHandleError, ArcHandleSpot, CENTRED_TOLERANCE, ContourClose, Contours, CopyPlan,
    Corner, CornerError, CornerKind, CurveSnap, DEFAULT_DENSITY_DISTANCE, DEFAULT_DENSITY_FACTOR,
    DEFAULT_MESH_SIZE, DensityTarget, Dimensions, DraftArc, DraftError, DraftLine, Edge, Loop,
    MESH_MIN_SIZE, OffsetError, PlaneTransform, Profile, RadiusError, Section, SectionDraft,
    SectionError, SectionId, SectionMeasurements, SectionMesh, SectionProperties, SectionReport,
    Shape, SizeCurve, SizeSite, Split, SplitKind, Tessellation, TessellationError,
    TessellationSettings, TessellationSummary, arc_by_center_angle, arc_by_center_end, arc_points,
    arc_steps, arc_through, circle_steps, circumcircle, rectangle_corners,
};

/// The structure being edited.
///
/// The model is **project** state: it is never written to the user settings file.
/// `file save` writes it with the project document (`crate::io::project`), and a session
/// starts with the one `Default` group (and no geometry) until a document is opened.
#[derive(Resource, Debug, Clone, PartialEq)]
pub(crate) struct Model {
    /// Every section, ordered by id - the profiles the groups' members are made of.
    sections: BTreeMap<SectionId, Section>,
    /// Every material, ordered by id - the physical law the groups' members are made of.
    materials: BTreeMap<MaterialId, Material>,
    /// Every group, ordered by id - the command list, the group table and the derived
    /// scene therefore iterate in the same, stable order.
    groups: BTreeMap<GroupId, Group>,
    /// Every node, ordered by id - the command list, the tool pane and the derived
    /// scene therefore iterate in the same, stable order.
    nodes: BTreeMap<NodeId, Node>,
    /// Every beam, ordered by id.
    beams: BTreeMap<BeamId, Beam>,
    /// The group a member created now joins - the one the status bar names and the group table
    /// marks as chosen.
    ///
    /// **Project** state, written by a command (`model group current`) but never recorded on the
    /// undo history: picking a group is not a change to the geometry. The model keeps it pointing
    /// at a group it holds - removing the current one falls back to [`Self::default_group`].
    current_group: GroupId,
    /// Id the next section created by the user gets. Ids are never reused, so this only
    /// ever grows.
    next_section_id: u64,
    /// Id the next material created by the user gets, under the same rule.
    next_material_id: u64,
    /// Id the next group created by the user gets. Ids are never reused, so this only
    /// ever grows.
    next_group_id: u64,
    /// Id the next node created by the user gets, under the same rule.
    next_id: u64,
    /// Id the next beam created by the user gets, under the same rule.
    next_beam_id: u64,
}

impl Default for Model {
    /// A model with the one group every member takes its colour from and no geometry.
    fn default() -> Self {
        let default_group = Group::new(
            GroupId::new(1),
            DEFAULT_GROUP_NAME.to_owned(),
            DEFAULT_GROUP_COLOR,
        );
        Self {
            sections: BTreeMap::new(),
            materials: BTreeMap::new(),
            groups: BTreeMap::from([(default_group.id, default_group)]),
            nodes: BTreeMap::new(),
            beams: BTreeMap::new(),
            current_group: GroupId::new(1),
            next_section_id: 1,
            next_material_id: 1,
            next_group_id: 2,
            next_id: 1,
            next_beam_id: 1,
        }
    }
}

impl Model {
    /// The group a member created now joins.
    pub(crate) fn current_group(&self) -> GroupId {
        self.current_group
    }

    /// Makes `group` the group new members join, or answers `false` while the model holds no such
    /// group.
    ///
    /// Not a [`ModelEdit`]: the history records changes to the geometry, and picking the group a
    /// command creates into is a project setting, like the display units.
    pub(crate) fn set_current_group(&mut self, group: GroupId) -> bool {
        if !self.groups.contains_key(&group) {
            return false;
        }
        self.current_group = group;
        true
    }
    /// Every group, in id order.
    pub(crate) fn groups(&self) -> impl Iterator<Item = &Group> {
        self.groups.values()
    }

    /// The group `id`, or `None` when the model has no such group.
    pub(crate) fn group(&self, id: GroupId) -> Option<&Group> {
        self.groups.get(&id)
    }

    /// The group named `name`, if the model holds one.
    ///
    /// Names are unique (the model enforces it), so this answers at most one group. The commands
    /// look a group up by id - this is the read-out the model tests use.
    #[cfg(test)]
    pub(crate) fn group_named(&self, name: &str) -> Option<&Group> {
        self.groups.values().find(|group| group.is_named(name))
    }

    /// The model's oldest group: the lowest id, which is the `Default` group of a fresh model.
    ///
    /// It is where a new member joins while the user has not picked another group
    /// ([`Self::current_group`]), and the one the current group falls back to when the group it
    /// named is removed.
    ///
    /// The model always holds at least one group (`RemoveGroup` refuses the last one), so the
    /// fallback below is only the shape of the answer, never a state the user can reach.
    pub(crate) fn default_group(&self) -> GroupId {
        self.groups
            .keys()
            .next()
            .copied()
            .unwrap_or_else(|| GroupId::new(1))
    }

    /// How many members belong to group `id`.
    pub(crate) fn beams_in(&self, id: GroupId) -> usize {
        self.beams.values().filter(|beam| beam.group == id).count()
    }

    /// Every section, in id order.
    pub(crate) fn sections(&self) -> impl Iterator<Item = &Section> {
        self.sections.values()
    }

    /// The section `id`, or `None` when the model has no such section.
    pub(crate) fn section(&self, id: SectionId) -> Option<&Section> {
        self.sections.get(&id)
    }

    /// The id the next section created by the user takes.
    pub(crate) fn next_section_id(&self) -> SectionId {
        SectionId::new(self.next_section_id)
    }

    /// How many groups are made of section `id`.
    pub(crate) fn groups_using(&self, id: SectionId) -> usize {
        self.groups
            .values()
            .filter(|group| group.section == Some(id))
            .count()
    }

    /// `wanted`, made unique among the sections of the model by appending a number.
    ///
    /// `IPE 200` becomes `IPE 200 2` while `IPE 200` is taken, then `IPE 200 3`, and so
    /// on; `except` is the section a rename is about, which does not clash with its own
    /// name. The loop ends because a model holds a finite number of sections.
    pub(crate) fn unique_section_name(&self, wanted: &str, except: Option<SectionId>) -> String {
        let taken = |name: &str| {
            self.sections()
                .any(|section| Some(section.id) != except && section.is_named(name))
        };
        if !taken(wanted) {
            return wanted.to_owned();
        }
        let mut suffix = 2;
        loop {
            let candidate = format!("{wanted} {suffix}");
            if !taken(&candidate) {
                return candidate;
            }
            suffix += 1;
        }
    }

    /// Every material, in id order.
    pub(crate) fn materials(&self) -> impl Iterator<Item = &Material> {
        self.materials.values()
    }

    /// The material `id`, or `None` when the model has no such material.
    pub(crate) fn material(&self, id: MaterialId) -> Option<&Material> {
        self.materials.get(&id)
    }

    /// The id the next material created by the user takes.
    pub(crate) fn next_material_id(&self) -> MaterialId {
        MaterialId::new(self.next_material_id)
    }

    /// How many groups are made of material `id`.
    pub(crate) fn groups_using_material(&self, id: MaterialId) -> usize {
        self.groups
            .values()
            .filter(|group| group.material == Some(id))
            .count()
    }

    /// `wanted`, made unique among the materials of the model by appending a number.
    ///
    /// `S235` becomes `S235 2` while `S235` is taken, then `S235 3`, and so on; `except` is
    /// the material an update is about, which does not clash with its own name. The loop ends
    /// because a model holds a finite number of materials.
    pub(crate) fn unique_material_name(&self, wanted: &str, except: Option<MaterialId>) -> String {
        let taken = |name: &str| {
            self.materials()
                .any(|material| Some(material.id) != except && material.is_named(name))
        };
        if !taken(wanted) {
            return wanted.to_owned();
        }
        let mut suffix = 2;
        loop {
            let candidate = format!("{wanted} {suffix}");
            if !taken(&candidate) {
                return candidate;
            }
            suffix += 1;
        }
    }

    /// The id the next group created by the user takes.
    pub(crate) fn next_group_id(&self) -> GroupId {
        GroupId::new(self.next_group_id)
    }

    /// `wanted`, made unique among the groups of the model by appending a number.
    ///
    /// `Walls` becomes `Walls 2` while `Walls` is taken, then `Walls 3`, and so on;
    /// `except` is the group a rename is about, which does not clash with its own name.
    /// The loop ends because a model holds a finite number of groups.
    ///
    /// One implementation for both the `model group add|rename` commands and the
    /// drawing import, which names the group it creates after the layer it came from.
    pub(crate) fn unique_group_name(&self, wanted: &str, except: Option<GroupId>) -> String {
        let taken = |name: &str| {
            self.groups()
                .any(|group| Some(group.id) != except && group.is_named(name))
        };
        if !taken(wanted) {
            return wanted.to_owned();
        }
        let mut suffix = 2;
        loop {
            let candidate = format!("{wanted} {suffix}");
            if !taken(&candidate) {
                return candidate;
            }
            suffix += 1;
        }
    }

    /// Every node, in id order.
    pub(crate) fn nodes(&self) -> impl Iterator<Item = &Node> {
        self.nodes.values()
    }

    /// The node `id`, or `None` when the model has no such node.
    pub(crate) fn node(&self, id: NodeId) -> Option<&Node> {
        self.nodes.get(&id)
    }

    /// The node that sits exactly at `position`, if the model holds one.
    ///
    /// This is how an endpoint that is not yet a node is resolved: a beam created from
    /// two points reuses a node that is already there instead of stacking a second one
    /// on top of it, which is what keeps the ends truly connected.
    pub(crate) fn node_at(&self, position: DVec3) -> Option<&Node> {
        self.nodes.values().find(|node| node.position == position)
    }

    /// Every beam, in id order.
    pub(crate) fn beams(&self) -> impl Iterator<Item = &Beam> {
        self.beams.values()
    }

    /// The beam `id`, or `None` when the model has no such beam.
    pub(crate) fn beam(&self, id: BeamId) -> Option<&Beam> {
        self.beams.get(&id)
    }

    /// Every beam attached to node `node`, in id order.
    pub(crate) fn beams_of(&self, node: NodeId) -> impl Iterator<Item = &Beam> {
        self.beams
            .values()
            .filter(move |beam| beam.start == node || beam.end == node)
    }

    /// The positions of both ends of `beam`, in metres, or `None` while one is missing.
    ///
    /// The scene, the overlay and the picking all read a beam through this: a member
    /// carries ids, so its geometry is always where its nodes are.
    pub(crate) fn beam_ends(&self, beam: &Beam) -> Option<(DVec3, DVec3)> {
        let start = self.node(beam.start)?.position;
        let end = self.node(beam.end)?.position;
        Some((start, end))
    }

    /// Whether the model holds neither a node nor a beam.
    #[cfg(test)]
    pub(crate) fn is_empty(&self) -> bool {
        self.nodes.is_empty() && self.beams.is_empty()
    }

    /// The id the next node created by the user takes.
    pub(crate) fn next_id(&self) -> NodeId {
        NodeId::new(self.next_id)
    }

    /// The id the next beam created by the user takes.
    pub(crate) fn next_beam_id(&self) -> BeamId {
        BeamId::new(self.next_beam_id)
    }

    /// Builds a model from the records a project document holds.
    ///
    /// This is the one door a whole document comes in through, and it enforces the same rules
    /// [`Self::apply`] does: every id unique, every group name non-empty and unique, every beam
    /// ending on two nodes the document holds, in a group it holds and not on itself. The
    /// current group falls back to [`Self::default_group`] while the document names none the
    /// model holds, which is the same answer removing the current group gives.
    ///
    /// The next-id counters are derived from the records (`max + 1`). Reusing a number after
    /// opening a document that dropped its highest record is safe: opening replaces the model
    /// *and* clears the history and the selection, so no stale reference can alias it.
    ///
    /// # Errors
    ///
    /// [`ModelError`] when the records are inconsistent; the constructed model is dropped, so a
    /// refused document changes nothing.
    /// Builds a model from the records a project document holds, with no section.
    ///
    /// The shape the model tests use; a document that carries sections goes through
    /// [`Self::from_document`], which is the same door with the sections in place.
    ///
    /// # Errors
    ///
    /// [`ModelError`] when the records are inconsistent; the constructed model is dropped,
    /// so a refused document changes nothing.
    #[cfg(test)]
    pub(crate) fn from_parts(
        groups: Vec<Group>,
        nodes: Vec<Node>,
        beams: Vec<Beam>,
        current_group: Option<GroupId>,
    ) -> Result<Self, ModelError> {
        Self::from_document(Vec::new(), Vec::new(), groups, nodes, beams, current_group)
    }

    /// Builds a model from the records a project document holds.
    ///
    /// This is the one door a whole document comes in through, and it enforces the same rules
    /// [`Self::apply`] does: every id unique, every section and group name non-empty and
    /// unique, every group naming a section the document holds, every beam ending on two
    /// nodes the document holds, in a group it holds and not on itself. The current group
    /// falls back to [`Self::default_group`] while the document names none the model holds,
    /// which is the same answer removing the current group gives.
    ///
    /// The next-id counters are derived from the records (`max + 1`). Reusing a number after
    /// opening a document that dropped its highest record is safe: opening replaces the model
    /// *and* clears the history and the selection, so no stale reference can alias it.
    ///
    /// # Errors
    ///
    /// [`ModelError`] when the records are inconsistent; the constructed model is dropped, so a
    /// refused document changes nothing.
    pub(crate) fn from_document(
        sections: Vec<Section>,
        materials: Vec<Material>,
        groups: Vec<Group>,
        nodes: Vec<Node>,
        beams: Vec<Beam>,
        current_group: Option<GroupId>,
    ) -> Result<Self, ModelError> {
        if groups.is_empty() {
            return Err(ModelError::NoGroup);
        }
        let mut model = Self {
            sections: BTreeMap::new(),
            materials: BTreeMap::new(),
            groups: BTreeMap::new(),
            nodes: BTreeMap::new(),
            beams: BTreeMap::new(),
            current_group: GroupId::new(1),
            next_section_id: 1,
            next_material_id: 1,
            next_group_id: 1,
            next_id: 1,
            next_beam_id: 1,
        };
        for section in sections {
            if model.sections.contains_key(&section.id) {
                return Err(ModelError::SectionAlreadyExists(section.id));
            }
            model.check_section_name(&section.name)?;
            model.next_section_id = model.next_section_id.max(section.id.get() + 1);
            model.sections.insert(section.id, section);
        }
        for material in materials {
            if model.materials.contains_key(&material.id) {
                return Err(ModelError::MaterialAlreadyExists(material.id));
            }
            model.check_material_name(&material.name)?;
            material
                .validated()
                .map_err(|error| ModelError::InvalidMaterial(material.id, error))?;
            model.next_material_id = model.next_material_id.max(material.id.get() + 1);
            model.materials.insert(material.id, material);
        }
        for group in groups {
            if model.groups.contains_key(&group.id) {
                return Err(ModelError::GroupAlreadyExists(group.id));
            }
            model.check_group_name(&group.name)?;
            model.check_group_section(&group)?;
            model.check_group_material(&group)?;
            model.next_group_id = model.next_group_id.max(group.id.get() + 1);
            model.groups.insert(group.id, group);
        }
        for node in nodes {
            if model.nodes.contains_key(&node.id) {
                return Err(ModelError::AlreadyExists(node.id));
            }
            model.next_id = model.next_id.max(node.id.get() + 1);
            model.nodes.insert(node.id, node);
        }
        for beam in beams {
            if model.beams.contains_key(&beam.id) {
                return Err(ModelError::BeamAlreadyExists(beam.id));
            }
            // The nodes and the groups are in place, so this is the same check an addition
            // makes: loose ends, a missing group and a member on one node are refused.
            model.check_beam(&beam)?;
            model.next_beam_id = model.next_beam_id.max(beam.id.get() + 1);
            model.beams.insert(beam.id, beam);
        }
        model.current_group = current_group
            .filter(|id| model.groups.contains_key(id))
            .unwrap_or_else(|| model.default_group());
        Ok(model)
    }

    /// Applies `edit` to the model.
    ///
    /// This is the only way the model changes: the command handlers describe their
    /// change, the dispatcher applies it here and records the same edit on the undo
    /// history.
    ///
    /// # Errors
    ///
    /// [`ModelError`] when the edit names a record the model does not hold (or one it
    /// already holds, for an addition), when a node edit would rename it, or when a beam
    /// would end up with a missing or a duplicate end. A batch that fails part-way is
    /// rolled back before the error is returned, so the model never keeps half of it.
    /// A command validates against its own snapshot first, so an error reaching the user
    /// means the history and the model disagree; it is reported as a console line, never
    /// as a panic.
    pub(crate) fn apply(&mut self, edit: &ModelEdit) -> Result<(), ModelError> {
        match edit {
            ModelEdit::AddSection(section) => {
                if self.sections.contains_key(&section.id) {
                    return Err(ModelError::SectionAlreadyExists(section.id));
                }
                self.check_section_name(&section.name)?;
                // A replayed addition keeps the id it was created with, and the counter only
                // moves forward: an undone addition leaves its number unused for good.
                self.next_section_id = self.next_section_id.max(section.id.get() + 1);
                self.sections.insert(section.id, section.clone());
            }
            ModelEdit::RemoveSection(section) => {
                // A group is made of a section it names, so a section in use stays.
                if self.groups_using(section.id) > 0 {
                    return Err(ModelError::SectionInUse(section.id));
                }
                if self.sections.remove(&section.id).is_none() {
                    return Err(ModelError::SectionNotFound(section.id));
                }
            }
            ModelEdit::UpdateSection { before, after } => {
                if before.id != after.id {
                    return Err(ModelError::SectionRenamed(before.id));
                }
                if !self.sections.contains_key(&before.id) {
                    return Err(ModelError::SectionNotFound(before.id));
                }
                if !after.is_named(&before.name) {
                    self.check_section_name(&after.name)?;
                }
                self.sections.insert(after.id, after.clone());
            }
            ModelEdit::AddMaterial(material) => {
                if self.materials.contains_key(&material.id) {
                    return Err(ModelError::MaterialAlreadyExists(material.id));
                }
                self.check_material_name(&material.name)?;
                material
                    .validated()
                    .map_err(|error| ModelError::InvalidMaterial(material.id, error))?;
                // A replayed addition keeps the id it was created with, and the counter only
                // moves forward: an undone addition leaves its number unused for good.
                self.next_material_id = self.next_material_id.max(material.id.get() + 1);
                self.materials.insert(material.id, material.clone());
            }
            ModelEdit::RemoveMaterial(material) => {
                // A group is made of a material it names, so a material in use stays.
                if self.groups_using_material(material.id) > 0 {
                    return Err(ModelError::MaterialInUse(material.id));
                }
                if self.materials.remove(&material.id).is_none() {
                    return Err(ModelError::MaterialNotFound(material.id));
                }
            }
            ModelEdit::UpdateMaterial { before, after } => {
                if before.id != after.id {
                    return Err(ModelError::MaterialRenamed(before.id));
                }
                if !self.materials.contains_key(&before.id) {
                    return Err(ModelError::MaterialNotFound(before.id));
                }
                if !after.is_named(&before.name) {
                    self.check_material_name(&after.name)?;
                }
                after
                    .validated()
                    .map_err(|error| ModelError::InvalidMaterial(after.id, error))?;
                self.materials.insert(after.id, after.clone());
            }
            ModelEdit::AddGroup(group) => {
                if self.groups.contains_key(&group.id) {
                    return Err(ModelError::GroupAlreadyExists(group.id));
                }
                self.check_group_name(&group.name)?;
                self.check_group_section(group)?;
                self.check_group_material(group)?;
                // A replayed addition keeps the id it was created with, and the counter only
                // moves forward: an undone addition leaves its number unused for good.
                self.next_group_id = self.next_group_id.max(group.id.get() + 1);
                self.groups.insert(group.id, group.clone());
            }
            ModelEdit::RemoveGroup(group) => {
                if !self.groups.contains_key(&group.id) {
                    return Err(ModelError::GroupNotFound(group.id));
                }
                // A member always has a group to take its colour from, so the last one stays
                // and a group in use keeps its members where they are.
                if self.groups.len() <= 1 {
                    return Err(ModelError::LastGroup);
                }
                if self.beams_in(group.id) > 0 {
                    return Err(ModelError::GroupInUse(group.id));
                }
                self.groups.remove(&group.id);
                // The current group always names one the model holds: the group that just went
                // falls back to the default one.
                if self.current_group == group.id {
                    self.current_group = self.default_group();
                }
            }
            ModelEdit::UpdateGroup { before, after } => {
                if before.id != after.id {
                    return Err(ModelError::GroupRenamed(before.id));
                }
                if !self.groups.contains_key(&before.id) {
                    return Err(ModelError::GroupNotFound(before.id));
                }
                if !after.is_named(&before.name) {
                    self.check_group_name(&after.name)?;
                }
                self.check_group_section(after)?;
                self.check_group_material(after)?;
                self.groups.insert(after.id, after.clone());
            }
            ModelEdit::Add(node) => {
                if self.nodes.contains_key(&node.id) {
                    return Err(ModelError::AlreadyExists(node.id));
                }
                // A replayed addition keeps the id it was created with, and the
                // counter only moves forward: an undone addition leaves its number
                // unused for good.
                self.next_id = self.next_id.max(node.id.get() + 1);
                self.nodes.insert(node.id, node.clone());
            }
            ModelEdit::Remove(node) => {
                // A beam always keeps two ends: a node that is one of them may not go
                // without its beams, so the edit that removes it names them too (the
                // command bus sends one batch).
                if self.beams_of(node.id).next().is_some() {
                    return Err(ModelError::NodeInUse(node.id));
                }
                if self.nodes.remove(&node.id).is_none() {
                    return Err(ModelError::NotFound(node.id));
                }
            }
            ModelEdit::Update { before, after } => {
                if before.id != after.id {
                    return Err(ModelError::Renamed(before.id));
                }
                if !self.nodes.contains_key(&before.id) {
                    return Err(ModelError::NotFound(before.id));
                }
                self.nodes.insert(after.id, after.clone());
            }
            ModelEdit::AddBeam(beam) => {
                if self.beams.contains_key(&beam.id) {
                    return Err(ModelError::BeamAlreadyExists(beam.id));
                }
                self.check_beam(beam)?;
                self.next_beam_id = self.next_beam_id.max(beam.id.get() + 1);
                self.beams.insert(beam.id, beam.clone());
            }
            ModelEdit::RemoveBeam(beam) => {
                if self.beams.remove(&beam.id).is_none() {
                    return Err(ModelError::BeamNotFound(beam.id));
                }
            }
            ModelEdit::UpdateBeam { before, after } => {
                if before.id != after.id {
                    return Err(ModelError::BeamRenamed(before.id));
                }
                if !self.beams.contains_key(&before.id) {
                    return Err(ModelError::BeamNotFound(before.id));
                }
                self.check_beam(after)?;
                self.beams.insert(after.id, after.clone());
            }
            ModelEdit::Batch(edits) => {
                for (index, edit) in edits.iter().enumerate() {
                    if let Err(error) = self.apply(edit) {
                        // All or nothing: the changes already made are taken back, so a
                        // failed batch leaves the model exactly as it found it.
                        for applied in edits.iter().take(index).rev() {
                            // An inverse of an applied edit cannot fail; if it ever did,
                            // the error below is the one the user has to see.
                            let _ = self.apply(&applied.inverted());
                        }
                        return Err(error);
                    }
                }
            }
        }
        Ok(())
    }

    /// Refuses a beam that names a node or a group the model does not hold, or one that ends
    /// where it starts.
    fn check_beam(&self, beam: &Beam) -> Result<(), ModelError> {
        if beam.is_degenerate() {
            return Err(ModelError::DegenerateBeam(beam.id));
        }
        for end in [beam.start, beam.end] {
            if !self.nodes.contains_key(&end) {
                return Err(ModelError::NodeMissing(end));
            }
        }
        // A member takes its colour from its group, so it always names one the model holds.
        if !self.groups.contains_key(&beam.group) {
            return Err(ModelError::GroupMissing(beam.group));
        }
        Ok(())
    }

    /// Refuses a group name another group already holds, and an empty one.
    fn check_group_name(&self, name: &str) -> Result<(), ModelError> {
        if name.trim().is_empty() {
            return Err(ModelError::EmptyGroupName);
        }
        if self.groups.values().any(|other| other.is_named(name)) {
            return Err(ModelError::GroupNameTaken(name.to_owned()));
        }
        Ok(())
    }

    /// Refuses a group that names a section the model does not hold.
    fn check_group_section(&self, group: &Group) -> Result<(), ModelError> {
        match group.section {
            Some(section) if !self.sections.contains_key(&section) => {
                Err(ModelError::GroupSectionMissing(group.id, section))
            }
            Some(_) | None => Ok(()),
        }
    }

    /// Refuses a group that names a material the model does not hold.
    fn check_group_material(&self, group: &Group) -> Result<(), ModelError> {
        match group.material {
            Some(material) if !self.materials.contains_key(&material) => {
                Err(ModelError::GroupMaterialMissing(group.id, material))
            }
            Some(_) | None => Ok(()),
        }
    }

    /// Refuses a section name another section already holds, and an empty one.
    fn check_section_name(&self, name: &str) -> Result<(), ModelError> {
        if name.trim().is_empty() {
            return Err(ModelError::EmptySectionName);
        }
        if self.sections.values().any(|other| other.is_named(name)) {
            return Err(ModelError::SectionNameTaken(name.to_owned()));
        }
        Ok(())
    }

    /// Refuses a material name another material already holds, and an empty one.
    fn check_material_name(&self, name: &str) -> Result<(), ModelError> {
        if name.trim().is_empty() {
            return Err(ModelError::EmptyMaterialName);
        }
        if self.materials.values().any(|other| other.is_named(name)) {
            return Err(ModelError::MaterialNameTaken(name.to_owned()));
        }
        Ok(())
    }
}

/// Why a [`ModelEdit`] could not be applied.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub(crate) enum ModelError {
    /// The edit names a node the model does not hold.
    #[error("node {0} does not exist")]
    NotFound(NodeId),
    /// The edit adds a node under an id that is already taken.
    #[error("node {0} already exists")]
    AlreadyExists(NodeId),
    /// The edit would move a node to a different id.
    #[error("the edit renames node {0}")]
    Renamed(NodeId),
    /// A beam names a node the model does not hold.
    #[error("node {0} does not exist, so the beam would have a loose end")]
    NodeMissing(NodeId),
    /// The edit names a beam the model does not hold.
    #[error("beam {0} does not exist")]
    BeamNotFound(BeamId),
    /// The edit adds a beam under an id that is already taken.
    #[error("beam {0} already exists")]
    BeamAlreadyExists(BeamId),
    /// The edit would move a beam to a different id.
    #[error("the edit renames beam {0}")]
    BeamRenamed(BeamId),
    /// Both ends of a beam name the same node.
    #[error("beam {0} would start and end at the same node")]
    DegenerateBeam(BeamId),
    /// A node is still the end of a beam, so removing it would leave a loose end.
    #[error("node {0} is still the end of a beam - delete the beam with it")]
    NodeInUse(NodeId),
    /// The edit names a group the model does not hold.
    #[error("group {0} does not exist")]
    GroupNotFound(GroupId),
    /// The edit adds a group under an id that is already taken.
    #[error("group {0} already exists")]
    GroupAlreadyExists(GroupId),
    /// The edit would move a group to a different id.
    #[error("the edit renames group {0}")]
    GroupRenamed(GroupId),
    /// A beam names a group the model does not hold.
    #[error("group {0} does not exist, so the beam would have no group")]
    GroupMissing(GroupId),
    /// Another group already holds that name.
    #[error("\"{0}\" is already the name of a group")]
    GroupNameTaken(String),
    /// A group was given no name.
    #[error("a group needs a name")]
    EmptyGroupName,
    /// A group still holds beams, so removing it would leave them without a colour.
    #[error("group {0} still holds beams - move or delete them first")]
    GroupInUse(GroupId),
    /// The model always keeps one group for its members to join.
    #[error("the last group cannot be deleted - a beam needs a group")]
    LastGroup,
    /// The edit names a section the model does not hold.
    #[error("section {0} does not exist")]
    SectionNotFound(SectionId),
    /// The edit adds a section under an id that is already taken.
    #[error("section {0} already exists")]
    SectionAlreadyExists(SectionId),
    /// The edit would move a section to a different id.
    #[error("the edit renames section {0}")]
    SectionRenamed(SectionId),
    /// A group names a section the model does not hold.
    #[error("group {0} names section {1}, which does not exist")]
    GroupSectionMissing(GroupId, SectionId),
    /// Another section already holds that name.
    #[error("\"{0}\" is already the name of a section")]
    SectionNameTaken(String),
    /// A section was given no name.
    #[error("a section needs a name")]
    EmptySectionName,
    /// A group is still made of the section, so removing it would leave the group without one.
    #[error("section {0} is still used by a group - pick another section for that group first")]
    SectionInUse(SectionId),
    /// The edit names a material the model does not hold.
    #[error("material {0} does not exist")]
    MaterialNotFound(MaterialId),
    /// The edit adds a material under an id that is already taken.
    #[error("material {0} already exists")]
    MaterialAlreadyExists(MaterialId),
    /// The edit would move a material to a different id.
    #[error("the edit renames material {0}")]
    MaterialRenamed(MaterialId),
    /// A group names a material the model does not hold.
    #[error("group {0} names material {1}, which does not exist")]
    GroupMaterialMissing(GroupId, MaterialId),
    /// Another material already holds that name.
    #[error("\"{0}\" is already the name of a material")]
    MaterialNameTaken(String),
    /// A material was given no name.
    #[error("a material needs a name")]
    EmptyMaterialName,
    /// A group is still made of the material, so removing it would leave the group without one.
    #[error("material {0} is still used by a group - pick another material for that group first")]
    MaterialInUse(MaterialId),
    /// A material record does not describe a material a solver can use.
    #[error("material {0}: {1}")]
    InvalidMaterial(MaterialId, MaterialError),
    /// A document that holds no group cannot be a model.
    #[error("the model needs at least one group")]
    NoGroup,
}

/// Registers the domain model.
///
/// One resource and no systems: the scene derived from it belongs to the viewport,
/// and the changes belong to the command bus.
pub struct ModelPlugin;

impl Plugin for ModelPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Model>();
    }
}

#[cfg(test)]
mod tests {
    use bevy::math::DVec3;

    use super::*;

    fn position(x: f64) -> DVec3 {
        DVec3::new(x, 0.0, 0.0)
    }

    #[test]
    fn an_empty_model_hands_out_the_first_id_and_holds_nothing() {
        let model = Model::default();
        assert!(model.is_empty());
        assert_eq!(model.next_id(), NodeId::new(1));
        assert_eq!(model.nodes().count(), 0);
        assert_eq!(model.node(NodeId::new(1)), None);
    }

    #[test]
    fn adding_a_node_takes_the_next_id_and_moves_it_on() {
        let mut model = Model::default();
        let first = Node::at(model.next_id(), position(1.0));
        model.apply(&ModelEdit::Add(first.clone())).unwrap();
        assert_eq!(model.next_id(), NodeId::new(2));
        assert_eq!(model.node(NodeId::new(1)), Some(&first));

        let second = Node::at(model.next_id(), position(2.0));
        model.apply(&ModelEdit::Add(second.clone())).unwrap();
        assert_eq!(model.nodes().count(), 2);
        assert_eq!(model.next_id(), NodeId::new(3));
    }

    #[test]
    fn nodes_come_out_in_id_order() {
        let mut model = Model::default();
        for id in [3, 1, 2] {
            model
                .apply(&ModelEdit::Add(Node::at(
                    NodeId::new(id),
                    position(id as f64),
                )))
                .unwrap();
        }
        let ids: Vec<u64> = model.nodes().map(|node| node.id.get()).collect();
        assert_eq!(ids, [1, 2, 3]);
    }

    #[test]
    fn an_edit_and_its_inverse_restore_the_model_exactly() {
        let mut model = Model::default();
        let node = Node::at(NodeId::new(1), position(1.0));
        model.apply(&ModelEdit::Add(node.clone())).unwrap();
        let moved = node.moved(position(4.0));

        for edit in [
            ModelEdit::Update {
                before: node.clone(),
                after: moved.clone(),
            },
            ModelEdit::Add(Node::at(NodeId::new(2), position(2.0))),
            ModelEdit::Remove(node.clone()),
        ] {
            let before: Vec<Node> = model.nodes().cloned().collect();
            model.apply(&edit).unwrap();
            model.apply(&edit.inverted()).unwrap();
            let after: Vec<Node> = model.nodes().cloned().collect();
            assert_eq!(before, after, "{edit:?} was not undone exactly");
        }
    }

    #[test]
    fn a_replayed_addition_keeps_its_id_and_never_rewinds_the_counter() {
        let mut model = Model::default();
        let node = Node::at(NodeId::new(1), position(1.0));
        model.apply(&ModelEdit::Add(node.clone())).unwrap();
        // Undo the addition, then create a node: the id that was used is gone for
        // good, so a replayed addition keeps its own number instead of taking the
        // one the new node got.
        model.apply(&ModelEdit::Remove(node.clone())).unwrap();
        let fresh = Node::at(model.next_id(), position(2.0));
        model.apply(&ModelEdit::Add(fresh)).unwrap();
        assert_eq!(model.next_id(), NodeId::new(3));
        model.apply(&ModelEdit::Add(node.clone())).unwrap();
        assert_eq!(model.node(NodeId::new(1)), Some(&node));
        assert_eq!(model.next_id(), NodeId::new(3));
    }

    #[test]
    fn edits_that_do_not_match_the_model_are_refused() {
        let mut model = Model::default();
        let node = Node::at(NodeId::new(1), position(1.0));
        assert_eq!(
            model.apply(&ModelEdit::Remove(node.clone())),
            Err(ModelError::NotFound(NodeId::new(1)))
        );
        assert_eq!(
            model.apply(&ModelEdit::Update {
                before: node.clone(),
                after: node.moved(position(2.0)),
            }),
            Err(ModelError::NotFound(NodeId::new(1)))
        );
        model.apply(&ModelEdit::Add(node.clone())).unwrap();
        assert_eq!(
            model.apply(&ModelEdit::Add(node.clone())),
            Err(ModelError::AlreadyExists(NodeId::new(1)))
        );
        // An update cannot move a node to another id.
        assert_eq!(
            model.apply(&ModelEdit::Update {
                before: node.clone(),
                after: Node::at(NodeId::new(2), position(2.0)),
            }),
            Err(ModelError::Renamed(NodeId::new(1)))
        );
    }

    /// A model holding nodes 1 and 2, at `x = 1` and `x = 2`.
    fn model_with_two_nodes() -> Model {
        let mut model = Model::default();
        for id in [1, 2] {
            model
                .apply(&ModelEdit::Add(Node::at(
                    NodeId::new(id),
                    position(id as f64),
                )))
                .unwrap();
        }
        model
    }

    /// A beam between nodes `start` and `end`, with an orientation of zero.
    fn beam(id: u64, start: u64, end: u64) -> Beam {
        Beam::between(BeamId::new(id), NodeId::new(start), NodeId::new(end))
    }

    #[test]
    fn a_beam_takes_the_next_beam_id_and_keeps_its_ends() {
        let mut model = model_with_two_nodes();
        assert_eq!(model.next_beam_id(), BeamId::new(1));
        let first = beam(1, 1, 2);
        model.apply(&ModelEdit::AddBeam(first.clone())).unwrap();

        assert_eq!(model.beam(BeamId::new(1)), Some(&first));
        assert_eq!(model.next_beam_id(), BeamId::new(2));
        assert_eq!(model.beams().count(), 1);
        // A model with a beam in it is not empty, even before its first node.
        assert!(!model.is_empty());
        assert!(Model::default().is_empty());
    }

    #[test]
    fn a_beam_must_name_two_existing_distinct_nodes() {
        let mut model = model_with_two_nodes();
        assert_eq!(
            model.apply(&ModelEdit::AddBeam(beam(1, 1, 9))),
            Err(ModelError::NodeMissing(NodeId::new(9)))
        );
        // One node cannot be both ends of a member.
        assert_eq!(
            model.apply(&ModelEdit::AddBeam(beam(2, 2, 2))),
            Err(ModelError::DegenerateBeam(BeamId::new(2)))
        );
        // A refused beam leaves no id behind.
        assert_eq!(model.next_beam_id(), BeamId::new(1));

        // An edit may not move a beam to a missing node either.
        model.apply(&ModelEdit::AddBeam(beam(1, 1, 2))).unwrap();
        assert_eq!(
            model.apply(&ModelEdit::UpdateBeam {
                before: beam(1, 1, 2),
                after: beam(1, 1, 9),
            }),
            Err(ModelError::NodeMissing(NodeId::new(9)))
        );
        assert_eq!(
            model.apply(&ModelEdit::UpdateBeam {
                before: beam(1, 1, 2),
                after: beam(3, 1, 2),
            }),
            Err(ModelError::BeamRenamed(BeamId::new(1)))
        );
        assert_eq!(
            model.apply(&ModelEdit::RemoveBeam(beam(5, 1, 2))),
            Err(ModelError::BeamNotFound(BeamId::new(5)))
        );
    }

    #[test]
    fn a_node_that_is_the_end_of_a_beam_may_not_be_removed_alone() {
        let mut model = model_with_two_nodes();
        model.apply(&ModelEdit::AddBeam(beam(1, 1, 2))).unwrap();
        let node = model.node(NodeId::new(1)).unwrap().clone();

        // Removing the node on its own would leave the beam hanging.
        assert_eq!(
            model.apply(&ModelEdit::Remove(node.clone())),
            Err(ModelError::NodeInUse(NodeId::new(1)))
        );
        // With the beam, it goes - as one batch, and one inverse puts both back.
        let edit = ModelEdit::Batch(vec![
            ModelEdit::RemoveBeam(beam(1, 1, 2)),
            ModelEdit::Remove(node.clone()),
        ]);
        model.apply(&edit).unwrap();
        assert_eq!(model.node(NodeId::new(1)), None);
        assert_eq!(model.beams().count(), 0);

        model.apply(&edit.inverted()).unwrap();
        assert_eq!(model.node(NodeId::new(1)), Some(&node));
        assert_eq!(model.beam(BeamId::new(1)), Some(&beam(1, 1, 2)));
    }

    #[test]
    fn a_batch_applies_in_order_and_a_failure_rolls_it_back() {
        let mut model = model_with_two_nodes();
        // One action: a node and the beam that connects it to node 1.
        let edit = ModelEdit::Batch(vec![
            ModelEdit::Add(Node::at(NodeId::new(3), position(3.0))),
            ModelEdit::AddBeam(beam(1, 1, 3)),
        ]);
        model.apply(&edit).unwrap();
        assert_eq!(model.nodes().count(), 3);
        assert_eq!(model.beam(BeamId::new(1)), Some(&beam(1, 1, 3)));

        // A batch that fails part-way changes nothing at all.
        let before: Vec<Node> = model.nodes().cloned().collect();
        let failing = ModelEdit::Batch(vec![
            ModelEdit::Add(Node::at(NodeId::new(4), position(4.0))),
            ModelEdit::AddBeam(beam(2, 4, 9)),
        ]);
        assert_eq!(
            model.apply(&failing),
            Err(ModelError::NodeMissing(NodeId::new(9)))
        );
        let after: Vec<Node> = model.nodes().cloned().collect();
        assert_eq!(before, after, "the failed batch left a node behind");
        assert_eq!(model.beam(BeamId::new(2)), None);
    }

    #[test]
    fn node_at_finds_the_node_that_sits_exactly_there() {
        let model = model_with_two_nodes();
        assert_eq!(
            model.node_at(position(2.0)).map(|node| node.id),
            Some(NodeId::new(2))
        );
        assert_eq!(model.node_at(position(2.5)), None);
    }

    #[test]
    fn beams_of_lists_the_members_of_a_node() {
        let mut model = model_with_two_nodes();
        model.apply(&ModelEdit::AddBeam(beam(1, 1, 2))).unwrap();
        let ids = |node: u64| -> Vec<u64> {
            model
                .beams_of(NodeId::new(node))
                .map(|beam| beam.id.get())
                .collect()
        };
        assert_eq!(ids(1), [1]);
        assert_eq!(ids(2), [1]);
        assert!(ids(7).is_empty());
    }

    /// A group with id `id`, named `name`, painted `color`.
    fn group(id: u64, name: &str, color: [u8; 4]) -> Group {
        Group::new(GroupId::new(id), name.to_owned(), color)
    }

    #[test]
    fn a_fresh_model_holds_the_one_default_group_and_no_geometry() {
        let model = Model::default();
        assert!(model.is_empty(), "the default group is not geometry");
        assert_eq!(model.groups().count(), 1);
        let default = model.group(GroupId::new(1)).expect("the default group");
        assert_eq!(default.name, "Default");
        assert_eq!(default.color, [250, 250, 250, 255]);
        assert_eq!(model.default_group(), GroupId::new(1));
        assert_eq!(model.next_group_id(), GroupId::new(2));
        assert_eq!(model.beams_in(GroupId::new(1)), 0);
        assert_eq!(model.group_named("Default"), Some(default));
        assert_eq!(model.group_named("Walls"), None);
    }

    #[test]
    fn adding_a_group_keeps_its_name_and_moves_the_counter_on() {
        let mut model = Model::default();
        let walls = group(2, "Walls", [10, 20, 30, 255]);
        model
            .apply(&ModelEdit::AddGroup(walls.clone()))
            .expect("the id is free");
        assert_eq!(model.group(GroupId::new(2)), Some(&walls));
        assert_eq!(model.next_group_id(), GroupId::new(3));
        // Groups come out in id order.
        let ids: Vec<u64> = model.groups().map(|group| group.id.get()).collect();
        assert_eq!(ids, [1, 2]);
        // The same id again is refused, and so is the same name.
        assert_eq!(
            model.apply(&ModelEdit::AddGroup(walls.clone())),
            Err(ModelError::GroupAlreadyExists(GroupId::new(2)))
        );
        assert_eq!(
            model.apply(&ModelEdit::AddGroup(group(3, "Walls", [0, 0, 0, 255]))),
            Err(ModelError::GroupNameTaken("Walls".to_owned()))
        );
        assert_eq!(
            model.apply(&ModelEdit::AddGroup(group(3, "  ", [0, 0, 0, 255]))),
            Err(ModelError::EmptyGroupName)
        );
        // A refused addition leaves no id behind.
        assert_eq!(model.next_group_id(), GroupId::new(3));
        // A replayed addition keeps its number, like a node's.
        model.apply(&ModelEdit::RemoveGroup(walls.clone())).unwrap();
        model
            .apply(&ModelEdit::AddGroup(group(5, "Roof", [1, 1, 1, 255])))
            .unwrap();
        assert_eq!(model.next_group_id(), GroupId::new(6));
        model.apply(&ModelEdit::AddGroup(walls.clone())).unwrap();
        assert_eq!(model.group(GroupId::new(2)), Some(&walls));
        assert_eq!(model.next_group_id(), GroupId::new(6));
    }

    #[test]
    fn a_beam_always_names_a_group_the_model_holds() {
        let mut model = model_with_two_nodes();
        let orphan = beam(1, 1, 2).with_group(GroupId::new(9));
        assert_eq!(
            model.apply(&ModelEdit::AddBeam(orphan)),
            Err(ModelError::GroupMissing(GroupId::new(9)))
        );
        // ... and an update may not move a member to a group that is not there either.
        model.apply(&ModelEdit::AddBeam(beam(1, 1, 2))).unwrap();
        assert_eq!(
            model.apply(&ModelEdit::UpdateBeam {
                before: beam(1, 1, 2),
                after: beam(1, 1, 2).with_group(GroupId::new(9)),
            }),
            Err(ModelError::GroupMissing(GroupId::new(9)))
        );
    }

    #[test]
    fn a_group_in_use_or_the_last_one_is_not_removed() {
        let mut model = model_with_two_nodes();
        // The last group stays: a member needs one to take its colour from.
        assert_eq!(
            model.apply(&ModelEdit::RemoveGroup(group(1, "Default", [0, 0, 0, 255]))),
            Err(ModelError::LastGroup)
        );
        model
            .apply(&ModelEdit::AddGroup(group(2, "Walls", [10, 20, 30, 255])))
            .unwrap();
        model.apply(&ModelEdit::AddBeam(beam(1, 1, 2))).unwrap();

        // A group that holds a member keeps it: the member would have no colour.
        assert_eq!(
            model.apply(&ModelEdit::RemoveGroup(group(1, "Default", [0, 0, 0, 255]))),
            Err(ModelError::GroupInUse(GroupId::new(1)))
        );
        assert_eq!(model.groups().count(), 2);
        // An empty one goes.
        model
            .apply(&ModelEdit::RemoveGroup(group(
                2,
                "Walls",
                [10, 20, 30, 255],
            )))
            .unwrap();
        assert_eq!(model.group(GroupId::new(2)), None);
        assert_eq!(
            model.apply(&ModelEdit::RemoveGroup(group(
                2,
                "Walls",
                [10, 20, 30, 255]
            ))),
            Err(ModelError::GroupNotFound(GroupId::new(2)))
        );
    }

    #[test]
    fn a_recolour_and_a_rename_round_trip_and_leave_the_members_alone() {
        let mut model = model_with_two_nodes();
        model.apply(&ModelEdit::AddBeam(beam(1, 1, 2))).unwrap();
        let before = model.group(GroupId::new(1)).unwrap().clone();
        let after = before.with_color([0, 0, 255, 255]);
        let edit = ModelEdit::UpdateGroup {
            before: before.clone(),
            after: after.clone(),
        };
        model.apply(&edit).unwrap();
        assert_eq!(model.group(GroupId::new(1)), Some(&after));
        // The member is untouched: the colour lives on the group.
        assert_eq!(model.beam(BeamId::new(1)), Some(&beam(1, 1, 2)));
        model.apply(&edit.inverted()).unwrap();
        assert_eq!(model.group(GroupId::new(1)), Some(&before));

        // A rename cannot take a name another group holds, and cannot be empty.
        model
            .apply(&ModelEdit::AddGroup(group(2, "Walls", [10, 20, 30, 255])))
            .unwrap();
        assert_eq!(
            model.apply(&ModelEdit::UpdateGroup {
                before: before.clone(),
                after: before.with_name("Walls".to_owned()),
            }),
            Err(ModelError::GroupNameTaken("Walls".to_owned()))
        );
        assert_eq!(
            model.apply(&ModelEdit::UpdateGroup {
                before: before.clone(),
                after: before.with_name(String::new()),
            }),
            Err(ModelError::EmptyGroupName)
        );
        // Keeping its own name is not a duplicate of itself.
        model
            .apply(&ModelEdit::UpdateGroup {
                before: before.clone(),
                after: before.with_color([1, 2, 3, 255]),
            })
            .expect("a recolour that keeps its name is fine");
        // A group may not be renamed onto another id.
        assert_eq!(
            model.apply(&ModelEdit::UpdateGroup {
                before: before.clone(),
                after: group(9, "Elsewhere", [0, 0, 0, 255]),
            }),
            Err(ModelError::GroupRenamed(GroupId::new(1)))
        );
    }

    #[test]
    fn beams_in_counts_the_members_of_a_group() {
        let mut model = model_with_two_nodes();
        model
            .apply(&ModelEdit::AddGroup(group(2, "Walls", [10, 20, 30, 255])))
            .unwrap();
        model.apply(&ModelEdit::AddBeam(beam(1, 1, 2))).unwrap();
        model
            .apply(&ModelEdit::AddBeam(
                beam(2, 1, 2).with_group(GroupId::new(2)),
            ))
            .unwrap();
        assert_eq!(model.beams_in(GroupId::new(1)), 1);
        assert_eq!(model.beams_in(GroupId::new(2)), 1);
        assert_eq!(model.beams_in(GroupId::new(7)), 0);
        // Moving the member moves the count with it.
        model
            .apply(&ModelEdit::UpdateBeam {
                before: beam(2, 1, 2).with_group(GroupId::new(2)),
                after: beam(2, 1, 2),
            })
            .unwrap();
        assert_eq!(model.beams_in(GroupId::new(1)), 2);
        assert_eq!(model.beams_in(GroupId::new(2)), 0);
        // A group holding no member can go, and one that does may not.
        model
            .apply(&ModelEdit::RemoveGroup(group(
                2,
                "Walls",
                [10, 20, 30, 255],
            )))
            .unwrap();
        assert!(model.group(GroupId::new(2)).is_none());
    }

    #[test]
    fn the_default_group_is_the_lowest_id() {
        let mut model = Model::default();
        assert_eq!(model.default_group(), GroupId::new(1));
        model
            .apply(&ModelEdit::AddGroup(group(2, "Walls", [10, 20, 30, 255])))
            .unwrap();
        assert_eq!(model.default_group(), GroupId::new(1));
        // Deleting it would leave the new members joining the next one - but it is only
        // removable while it is empty, and nothing holds it yet.
        model
            .apply(&ModelEdit::RemoveGroup(group(
                1,
                "Default",
                [250, 250, 250, 255],
            )))
            .unwrap();
        assert_eq!(model.default_group(), GroupId::new(2));
    }

    #[test]
    fn the_current_group_is_the_one_a_new_member_joins() {
        let mut model = Model::default();
        // A fresh model creates into its default group, and a group it does not hold is refused.
        assert_eq!(model.current_group(), GroupId::new(1));
        assert!(!model.set_current_group(GroupId::new(9)), "no such group");

        model
            .apply(&ModelEdit::AddGroup(group(2, "Walls", [10, 20, 30, 255])))
            .unwrap();
        assert!(model.set_current_group(GroupId::new(2)));
        assert_eq!(model.current_group(), GroupId::new(2));

        // Adding another group never steals the pick: only `model group current` moves it.
        model
            .apply(&ModelEdit::AddGroup(group(3, "Roof", [1, 1, 1, 255])))
            .unwrap();
        assert_eq!(model.current_group(), GroupId::new(2));

        // Removing the group that is current falls back to the default one.
        let mut model = Model::default();
        model
            .apply(&ModelEdit::AddGroup(group(2, "Walls", [10, 20, 30, 255])))
            .unwrap();
        assert!(model.set_current_group(GroupId::new(2)));
        model
            .apply(&ModelEdit::RemoveGroup(group(
                2,
                "Walls",
                [10, 20, 30, 255],
            )))
            .unwrap();
        assert_eq!(model.current_group(), GroupId::new(1));
        assert!(
            model.group(model.current_group()).is_some(),
            "the current group always names one the model holds"
        );
    }

    #[test]
    fn a_document_rebuilds_the_model_from_its_records() {
        let groups = vec![
            group(1, "Default", [250, 250, 250, 255]),
            group(2, "Walls", [10, 20, 30, 255]),
        ];
        let nodes = vec![
            Node::at(NodeId::new(1), position(1.0)),
            Node::at(NodeId::new(2), position(2.0)),
            Node::at(NodeId::new(7), position(7.0)),
        ];
        let beams = vec![beam(1, 1, 2).with_group(GroupId::new(2)), beam(4, 2, 7)];
        let model = Model::from_parts(groups, nodes, beams, Some(GroupId::new(2)))
            .expect("the records are consistent");

        assert_eq!(model.groups().count(), 2);
        assert_eq!(model.nodes().count(), 3);
        assert_eq!(model.beams().count(), 2);
        assert_eq!(model.current_group(), GroupId::new(2));
        // The counters follow the highest record: a new node, beam and group get the next
        // numbers instead of colliding with an id the document holds.
        assert_eq!(model.next_id(), NodeId::new(8));
        assert_eq!(model.next_beam_id(), BeamId::new(5));
        assert_eq!(model.next_group_id(), GroupId::new(3));
    }

    #[test]
    fn a_document_names_a_current_group_the_model_holds_or_takes_the_default_one() {
        let groups = vec![
            group(1, "Default", [250, 250, 250, 255]),
            group(2, "Walls", [10, 20, 30, 255]),
        ];
        for wanted in [None, Some(GroupId::new(9))] {
            let model = Model::from_parts(groups.clone(), Vec::new(), Vec::new(), wanted)
                .expect("no geometry is consistent");
            assert_eq!(model.current_group(), GroupId::new(1), "{wanted:?}");
        }
    }

    #[test]
    fn inconsistent_documents_are_refused() {
        let groups = vec![group(1, "Default", [250, 250, 250, 255])];
        let nodes = vec![
            Node::at(NodeId::new(1), position(1.0)),
            Node::at(NodeId::new(2), position(2.0)),
        ];

        // A document needs at least one group ...
        assert_eq!(
            Model::from_parts(Vec::new(), nodes.clone(), Vec::new(), None),
            Err(ModelError::NoGroup)
        );
        // ... unique ids ...
        assert_eq!(
            Model::from_parts(
                groups.clone(),
                vec![nodes[0].clone(), nodes[0].clone()],
                Vec::new(),
                None
            ),
            Err(ModelError::AlreadyExists(NodeId::new(1)))
        );
        assert_eq!(
            Model::from_parts(
                vec![
                    group(1, "Default", [0, 0, 0, 255]),
                    group(1, "Other", [0, 0, 0, 255])
                ],
                Vec::new(),
                Vec::new(),
                None,
            ),
            Err(ModelError::GroupAlreadyExists(GroupId::new(1)))
        );
        // ... one name per group ...
        assert_eq!(
            Model::from_parts(
                vec![
                    group(1, "Default", [0, 0, 0, 255]),
                    group(2, "Default", [0, 0, 0, 255])
                ],
                Vec::new(),
                Vec::new(),
                None,
            ),
            Err(ModelError::GroupNameTaken("Default".to_owned()))
        );
        // ... and a beam whose ends and group are in the document, both distinct.
        assert_eq!(
            Model::from_parts(groups.clone(), nodes.clone(), vec![beam(1, 1, 9)], None),
            Err(ModelError::NodeMissing(NodeId::new(9)))
        );
        assert_eq!(
            Model::from_parts(
                groups.clone(),
                nodes.clone(),
                vec![beam(1, 1, 2).with_group(GroupId::new(9))],
                None
            ),
            Err(ModelError::GroupMissing(GroupId::new(9)))
        );
        assert_eq!(
            Model::from_parts(groups, nodes, vec![beam(1, 2, 2)], None),
            Err(ModelError::DegenerateBeam(BeamId::new(1)))
        );
    }

    /// A steel-like material for the tests.
    fn material(id: u64, name: &str) -> Material {
        Material::new(MaterialId::new(id), name.to_owned())
            .with_field(MaterialField::Young, 210e9)
            .with_field(MaterialField::Poisson, 0.3)
            .with_field(MaterialField::Shear, 81e9)
            .with_field(MaterialField::Density, 7850.0)
            .with_field(MaterialField::SpecificHeat, 450.0)
    }

    #[test]
    fn a_material_takes_the_next_id_and_is_unique_by_name() {
        let mut model = Model::default();
        assert_eq!(model.next_material_id(), MaterialId::new(1));
        model
            .apply(&ModelEdit::AddMaterial(material(1, "S235")))
            .unwrap();
        assert_eq!(model.next_material_id(), MaterialId::new(2));
        assert_eq!(
            model.material(MaterialId::new(1)).map(|m| m.name.as_str()),
            Some("S235")
        );
        // The second under the same name is refused; `unique_material_name` is the way round.
        assert_eq!(
            model.apply(&ModelEdit::AddMaterial(material(2, "S235"))),
            Err(ModelError::MaterialNameTaken("S235".to_owned()))
        );
        assert_eq!(model.unique_material_name("S235", None), "S235 2");
        assert_eq!(
            model.unique_material_name("S235", Some(MaterialId::new(1))),
            "S235"
        );
    }

    #[test]
    fn a_material_record_must_describe_a_usable_material() {
        let mut model = Model::default();
        let blank = Material::new(MaterialId::new(1), "Blank".to_owned());
        assert_eq!(
            model.apply(&ModelEdit::AddMaterial(blank)),
            Err(ModelError::InvalidMaterial(
                MaterialId::new(1),
                MaterialError::NotPositive(MaterialField::Young)
            ))
        );
    }

    #[test]
    fn a_group_names_a_material_the_model_holds_and_a_material_in_use_stays() {
        let mut model = Model::default();
        model
            .apply(&ModelEdit::AddMaterial(material(1, "S235")))
            .unwrap();
        let default_group = model.group(GroupId::new(1)).unwrap().clone();
        // A group cannot name a material the model does not hold.
        assert_eq!(
            model.apply(&ModelEdit::UpdateGroup {
                before: default_group.clone(),
                after: default_group.with_material(Some(MaterialId::new(3))),
            }),
            Err(ModelError::GroupMaterialMissing(
                GroupId::new(1),
                MaterialId::new(3)
            ))
        );
        // Bound, the group counts as a user of the material: it stays.
        model
            .apply(&ModelEdit::UpdateGroup {
                before: default_group.clone(),
                after: default_group.with_material(Some(MaterialId::new(1))),
            })
            .unwrap();
        assert_eq!(model.groups_using_material(MaterialId::new(1)), 1);
        assert_eq!(
            model.apply(&ModelEdit::RemoveMaterial(material(1, "S235"))),
            Err(ModelError::MaterialInUse(MaterialId::new(1)))
        );
        // Unbound, the material can go.
        model
            .apply(&ModelEdit::UpdateGroup {
                before: model.group(GroupId::new(1)).unwrap().clone(),
                after: default_group.clone(),
            })
            .unwrap();
        model
            .apply(&ModelEdit::RemoveMaterial(material(1, "S235")))
            .unwrap();
        assert!(model.material(MaterialId::new(1)).is_none());
    }

    #[test]
    fn a_document_that_names_a_missing_material_is_refused() {
        let group = Group::new(GroupId::new(1), "Default".to_owned(), DEFAULT_GROUP_COLOR)
            .with_material(Some(MaterialId::new(2)));
        assert_eq!(
            Model::from_document(
                Vec::new(),
                vec![material(1, "S235")],
                vec![group],
                Vec::new(),
                Vec::new(),
                None
            ),
            Err(ModelError::GroupMaterialMissing(
                GroupId::new(1),
                MaterialId::new(2)
            ))
        );
        // With the material in the document the group comes back naming it.
        let model = Model::from_document(
            Vec::new(),
            vec![material(1, "S235"), material(2, "S275")],
            vec![
                Group::new(GroupId::new(1), "Default".to_owned(), DEFAULT_GROUP_COLOR)
                    .with_material(Some(MaterialId::new(2))),
            ],
            Vec::new(),
            Vec::new(),
            None,
        )
        .expect("the document is consistent");
        assert_eq!(
            model
                .group(GroupId::new(1))
                .and_then(|group| group.material),
            Some(MaterialId::new(2))
        );
    }
}
