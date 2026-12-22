//! The reversible change vocabulary of the model.
//!
//! Every change a command makes is described as a [`ModelEdit`] instead of being
//! written into the model directly: [`super::Model::apply`] applies it, and
//! [`ModelEdit::inverted`] produces the edit that undoes it. That is what makes the
//! undo history exact - one model change is one entry carrying the change itself, so
//! `undo` and `redo` replay edits instead of trying to reconstruct state.

use super::{Beam, Group, Material, Node, Section};

/// One reversible change to the model.
///
/// The variants carry the whole record they touch rather than just its id, so an
/// edit can be replayed from any state: undoing an addition removes the record it
/// added, undoing a deletion puts it back exactly as it was, and undoing an update
/// swaps its two ends.
///
/// [`Self::Batch`] is how one user action that touches several records stays **one**
/// entry on the undo history - creating a beam together with the nodes its free ends
/// need, or deleting a node together with the beams attached to it.
// One edit lives for one user action (an undo entry or a command's effect), never in a
// collection of thousands, so the bigger `Section` records are carried inline rather than behind
// a box that would ripple through the whole edit and history API.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum ModelEdit {
    /// A node was created.
    Add(Node),
    /// A node was deleted.
    Remove(Node),
    /// A node was moved.
    Update {
        /// The node as it was before the change.
        before: Node,
        /// The node as it is after the change.
        after: Node,
    },
    /// A beam was created.
    AddBeam(Beam),
    /// A beam was deleted.
    RemoveBeam(Beam),
    /// A beam was edited - its ends, its orientation or its group.
    UpdateBeam {
        /// The beam as it was before the change.
        before: Beam,
        /// The beam as it is after the change.
        after: Beam,
    },
    /// A group was created.
    AddGroup(Group),
    /// A group was deleted.
    RemoveGroup(Group),
    /// A group was edited - its name, its colour or its section.
    UpdateGroup {
        /// The group as it was before the change.
        before: Group,
        /// The group as it is after the change.
        after: Group,
    },
    /// A section was created.
    AddSection(Section),
    /// A section was deleted.
    RemoveSection(Section),
    /// A section was edited - its name or its profile.
    UpdateSection {
        /// The section as it was before the change.
        before: Section,
        /// The section as it is after the change.
        after: Section,
    },
    /// A material was created.
    AddMaterial(Material),
    /// A material was deleted.
    RemoveMaterial(Material),
    /// A material was edited - its name, its standard or one of its characteristics.
    UpdateMaterial {
        /// The material as it was before the change.
        before: Material,
        /// The material as it is after the change.
        after: Material,
    },
    /// Several changes that belong to one action.
    ///
    /// Applied in order and taken back as a whole: an edit that fails is reported
    /// after the ones before it have been reverted, so the model never keeps half of
    /// a batch. Its inverse is the reversed list of the inverse of each edit.
    Batch(Vec<ModelEdit>),
}

impl ModelEdit {
    /// The change that takes this edit back.
    ///
    /// Inverting twice returns an edit equal to the original one, which is what
    /// keeps `undo` and `redo` stepping through the same history.
    pub(crate) fn inverted(&self) -> Self {
        match self {
            Self::Add(node) => Self::Remove(node.clone()),
            Self::Remove(node) => Self::Add(node.clone()),
            Self::Update { before, after } => Self::Update {
                before: after.clone(),
                after: before.clone(),
            },
            Self::AddBeam(beam) => Self::RemoveBeam(beam.clone()),
            Self::RemoveBeam(beam) => Self::AddBeam(beam.clone()),
            Self::UpdateBeam { before, after } => Self::UpdateBeam {
                before: after.clone(),
                after: before.clone(),
            },
            Self::AddGroup(group) => Self::RemoveGroup(group.clone()),
            Self::RemoveGroup(group) => Self::AddGroup(group.clone()),
            Self::UpdateGroup { before, after } => Self::UpdateGroup {
                before: after.clone(),
                after: before.clone(),
            },
            Self::AddSection(section) => Self::RemoveSection(section.clone()),
            Self::RemoveSection(section) => Self::AddSection(section.clone()),
            Self::UpdateSection { before, after } => Self::UpdateSection {
                before: after.clone(),
                after: before.clone(),
            },
            Self::AddMaterial(material) => Self::RemoveMaterial(material.clone()),
            Self::RemoveMaterial(material) => Self::AddMaterial(material.clone()),
            Self::UpdateMaterial { before, after } => Self::UpdateMaterial {
                before: after.clone(),
                after: before.clone(),
            },
            Self::Batch(edits) => {
                Self::Batch(edits.iter().rev().map(ModelEdit::inverted).collect())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use bevy::math::DVec3;

    use super::super::{
        Beam, BeamId, Dimensions, Group, GroupId, Material, MaterialField, MaterialId, NodeId,
        Section, SectionId, Shape,
    };
    use super::*;

    fn node(id: u64) -> Node {
        Node::at(NodeId::new(id), DVec3::new(1.0, 2.0, 0.0))
    }

    fn beam(id: u64) -> Beam {
        Beam::between(BeamId::new(id), NodeId::new(1), NodeId::new(2))
    }

    fn group(id: u64) -> Group {
        Group::new(GroupId::new(id), format!("Group {id}"), [10, 20, 30, 255])
    }

    fn section(id: u64) -> Section {
        Section::new(
            SectionId::new(id),
            format!("Section {id}"),
            Shape::Round,
            Dimensions::of(Shape::Round, [("d", 0.02)]).expect("a round bar"),
        )
        .expect("the profile is a section")
    }

    fn material(id: u64) -> Material {
        Material::new(MaterialId::new(id), format!("Material {id}"))
            .with_field(MaterialField::Young, 210e9)
            .with_field(MaterialField::Poisson, 0.3)
            .with_field(MaterialField::Shear, 81e9)
            .with_field(MaterialField::Density, 7850.0)
            .with_field(MaterialField::SpecificHeat, 450.0)
    }

    #[test]
    fn inverting_twice_returns_the_original_edit() {
        let before = node(1);
        let after = before.moved(DVec3::new(3.0, 3.0, 0.0));
        let turn = beam(4);
        let edits = [
            ModelEdit::Add(node(1)),
            ModelEdit::Remove(node(2)),
            ModelEdit::Update { before, after },
            ModelEdit::AddBeam(turn.clone()),
            ModelEdit::RemoveBeam(turn.clone()),
            ModelEdit::UpdateBeam {
                before: turn.clone(),
                after: turn.with_orientation(0.75),
            },
            ModelEdit::UpdateBeam {
                before: turn.clone(),
                after: turn.with_group(GroupId::new(2)),
            },
            ModelEdit::AddGroup(group(2)),
            ModelEdit::RemoveGroup(group(3)),
            ModelEdit::UpdateGroup {
                before: group(1),
                after: group(1).with_color([0, 255, 0, 255]),
            },
            ModelEdit::AddSection(section(2)),
            ModelEdit::RemoveSection(section(3)),
            ModelEdit::UpdateSection {
                before: section(1),
                after: section(1).with_name("Renamed".to_owned()),
            },
            ModelEdit::AddMaterial(material(2)),
            ModelEdit::RemoveMaterial(material(3)),
            ModelEdit::UpdateMaterial {
                before: material(1),
                after: material(1).with_name("Renamed".to_owned()),
            },
            ModelEdit::Batch(vec![ModelEdit::Add(node(7)), ModelEdit::AddBeam(turn)]),
        ];
        for edit in edits {
            let twice = edit.inverted().inverted();
            // For the update variant the two ends are swapped, so the round trip is
            // name-for-name equal - `PartialEq` compares the contents.
            assert_eq!(twice, edit);
        }
        // ... and one inversion swaps the two ends of an update.
        let before = node(4);
        let after = before.moved(DVec3::new(4.0, 5.0, 0.0));
        match (ModelEdit::Update {
            before: before.clone(),
            after: after.clone(),
        })
        .inverted()
        {
            ModelEdit::Update {
                before: first,
                after: second,
            } => {
                assert_eq!(first, after);
                assert_eq!(second, before);
            }
            other => panic!("unexpected inverse {other:?}"),
        }
    }

    #[test]
    fn an_addition_inverts_to_a_deletion_of_the_same_record() {
        let node = node(5);
        assert_eq!(
            ModelEdit::Add(node.clone()).inverted(),
            ModelEdit::Remove(node.clone())
        );
        assert_eq!(
            ModelEdit::Remove(node.clone()).inverted(),
            ModelEdit::Add(node)
        );

        let beam = beam(2);
        assert_eq!(
            ModelEdit::AddBeam(beam.clone()).inverted(),
            ModelEdit::RemoveBeam(beam.clone())
        );
        assert_eq!(
            ModelEdit::RemoveBeam(beam.clone()).inverted(),
            ModelEdit::AddBeam(beam)
        );

        let group = group(3);
        assert_eq!(
            ModelEdit::AddGroup(group.clone()).inverted(),
            ModelEdit::RemoveGroup(group.clone())
        );
        assert_eq!(
            ModelEdit::RemoveGroup(group.clone()).inverted(),
            ModelEdit::AddGroup(group)
        );

        let section = section(4);
        assert_eq!(
            ModelEdit::AddSection(section.clone()).inverted(),
            ModelEdit::RemoveSection(section.clone())
        );
        assert_eq!(
            ModelEdit::RemoveSection(section.clone()).inverted(),
            ModelEdit::AddSection(section)
        );

        let material = material(4);
        assert_eq!(
            ModelEdit::AddMaterial(material.clone()).inverted(),
            ModelEdit::RemoveMaterial(material.clone())
        );
        assert_eq!(
            ModelEdit::RemoveMaterial(material.clone()).inverted(),
            ModelEdit::AddMaterial(material)
        );
    }

    #[test]
    fn a_batch_inverts_in_reverse_order() {
        // The last change of the action is the first one taken back: the beam that was
        // added after its nodes is removed before them.
        let batch = ModelEdit::Batch(vec![
            ModelEdit::Add(node(1)),
            ModelEdit::Add(node(2)),
            ModelEdit::AddBeam(beam(3)),
        ]);
        assert_eq!(
            batch.inverted(),
            ModelEdit::Batch(vec![
                ModelEdit::RemoveBeam(beam(3)),
                ModelEdit::Remove(node(2)),
                ModelEdit::Remove(node(1)),
            ])
        );
        // An empty batch is a no-op that still round-trips.
        assert_eq!(
            ModelEdit::Batch(Vec::new()).inverted(),
            ModelEdit::Batch(Vec::new())
        );
    }
}
