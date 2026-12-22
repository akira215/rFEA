//! Which parts of a beam the 3D view draws.
//!
//! A beam is drawn in two parts, and the `Beams` sheet has one eye per part: its **line** - the
//! thin cylinder standing for the member - and its **profile** - the section of its group,
//! extruded along it. Both are drawn until the user hides them.
//!
//! The choice is **view** state, like the selection: only the command bus writes it (through
//! `model beam line|profile` and `Effect::BeamShown`), it is never a model change, so `undo`
//! cannot touch it and the project document never carries it. It is pruned when the model loses
//! a beam, so a member created again under a fresh id comes back drawn.

use std::collections::BTreeSet;

use bevy::prelude::*;

use crate::model::{BeamId, Model};

/// Which of the two drawings of a beam an eye names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BeamPart {
    /// The thin cylinder standing for the member itself (`model beam line`).
    Line,
    /// The section of the member's group, extruded along it (`model beam profile`).
    Profile,
}

/// The beams whose line or profile the user hid, one set per part.
#[derive(Resource, Debug, Default, Clone, PartialEq, Eq)]
pub(crate) struct BeamVisibility {
    /// The beams whose line is hidden.
    hidden_lines: BTreeSet<BeamId>,
    /// The beams whose profile is hidden.
    hidden_profiles: BTreeSet<BeamId>,
}

impl BeamVisibility {
    /// Whether the line of `beam` is drawn.
    pub(crate) fn line_shown(&self, beam: BeamId) -> bool {
        !self.hidden_lines.contains(&beam)
    }

    /// Whether the profile of `beam` is drawn.
    pub(crate) fn profile_shown(&self, beam: BeamId) -> bool {
        !self.hidden_profiles.contains(&beam)
    }

    /// Whether `part` of `beam` is drawn.
    pub(crate) fn shown(&self, part: BeamPart, beam: BeamId) -> bool {
        match part {
            BeamPart::Line => self.line_shown(beam),
            BeamPart::Profile => self.profile_shown(beam),
        }
    }

    /// Shows or hides `part` of `beam`.
    pub(crate) fn set(&mut self, part: BeamPart, beam: BeamId, shown: bool) {
        let hidden = match part {
            BeamPart::Line => &mut self.hidden_lines,
            BeamPart::Profile => &mut self.hidden_profiles,
        };
        if shown {
            hidden.remove(&beam);
        } else {
            hidden.insert(beam);
        }
    }

    /// Drops the beams the model no longer holds, the way the selection is pruned: a member
    /// created again carries a fresh id, so it is drawn.
    pub(crate) fn retain_existing(&mut self, model: &Model) {
        self.hidden_lines.retain(|id| model.beam(*id).is_some());
        self.hidden_profiles.retain(|id| model.beam(*id).is_some());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Node, NodeId};
    use bevy::math::DVec3;

    /// A model of one beam, id `1`.
    fn model_with_a_beam() -> Model {
        let mut model = Model::default();
        for (id, position) in [
            (1, DVec3::new(0.0, 0.0, 0.0)),
            (2, DVec3::new(4.0, 0.0, 0.0)),
        ] {
            model
                .apply(&crate::model::ModelEdit::Add(Node::new(
                    NodeId::new(id),
                    position,
                )))
                .expect("the id is free");
        }
        model
            .apply(&crate::model::ModelEdit::AddBeam(
                crate::model::Beam::between(BeamId::new(1), NodeId::new(1), NodeId::new(2)),
            ))
            .expect("both ends exist");
        model
    }

    #[test]
    fn every_beam_is_drawn_until_the_user_hides_it() {
        let mut visibility = BeamVisibility::default();
        let beam = BeamId::new(1);
        assert!(visibility.line_shown(beam));
        assert!(visibility.profile_shown(beam));

        // Hiding one part leaves the other one drawn: the two eyes are independent.
        visibility.set(BeamPart::Line, beam, false);
        assert!(!visibility.line_shown(beam));
        assert!(visibility.profile_shown(beam));
        assert!(!visibility.shown(BeamPart::Line, beam));
        assert!(visibility.shown(BeamPart::Profile, beam));

        visibility.set(BeamPart::Profile, beam, false);
        visibility.set(BeamPart::Line, beam, true);
        assert!(visibility.line_shown(beam));
        assert!(!visibility.profile_shown(beam));
    }

    #[test]
    fn a_deleted_beam_is_forgotten_so_a_new_one_is_drawn() {
        let mut model = model_with_a_beam();
        let mut visibility = BeamVisibility::default();
        visibility.set(BeamPart::Line, BeamId::new(1), false);
        visibility.set(BeamPart::Profile, BeamId::new(1), false);
        // While the beam stands, the prune keeps the choice.
        visibility.retain_existing(&model);
        assert!(!visibility.line_shown(BeamId::new(1)));
        assert!(!visibility.profile_shown(BeamId::new(1)));

        let beam = model.beam(BeamId::new(1)).expect("the beam exists").clone();
        model
            .apply(&crate::model::ModelEdit::RemoveBeam(beam))
            .expect("the beam exists");
        visibility.retain_existing(&model);
        assert_eq!(visibility, BeamVisibility::default());
    }
}
