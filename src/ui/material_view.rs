//! The material the `Materials` tab is editing: its draft and the state it was taken from.
//!
//! The `Materials` tab of the tool sidedock edits one material at a time - the **draft**
//! ([`MaterialDraft`]). It is created by a command (`material custom`, `material load`,
//! `material edit`) and changed only by the commands of the tab (`material set|name|standard`),
//! like the custom-section draft of the editor: a field of the pane queues the line the user
//! could have typed, and the dispatcher writes the draft here.
//!
//! The draft remembers the record it was taken from (`saved`): a library entry it was loaded
//! from, the blank a custom material started as, or the project material `material edit`
//! opened. While the two differ the material is **unsaved**, and the commands that would leave
//! it - another tab of the bar, another material, a load, a custom material - are held back by
//! the dispatcher ([`MaterialView::hold`]) until `material unsaved save|discard|cancel` answers
//! the "Unsaved material" prompt. `material save` makes the draft a project record
//! ([`MaterialView::mark_saved`]); `material user save` writes it into the user library and
//! leaves the draft as it was.

use bevy::prelude::Resource;

use crate::command::Effect;
use crate::model::{Material, MaterialField, MaterialId};

/// Name a freshly created custom material starts with.
pub(crate) const NEW_MATERIAL_NAME: &str = "New Material";

/// The material of the `Materials` tab: its draft, the record it was taken from, the action a
/// dirty draft holds back and a count of the materials it has been given.
#[derive(Resource, Debug, Default)]
pub(crate) struct MaterialView {
    /// The material the tab shows, `None` while no material is being edited.
    draft: Option<MaterialDraft>,
    /// What a dirty draft holds back until the user answers the unsaved-material prompt.
    pending: Option<Effect>,
    /// How many materials the tab has been given so far: every [`Self::open_new`],
    /// [`Self::open_existing`] and [`Self::load`] bumps it, so the pane can tell a material
    /// just loaded from the one it was already showing and open the
    /// `Material Characteristics` frame for it.
    opened: u64,
}

/// One material being edited and the record it was taken from.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct MaterialDraft {
    /// The material as the tab shows it. The id is a placeholder (`0`) until `material save`
    /// attributes the id the model gives the record.
    pub(crate) material: Material,
    /// The project material the draft was opened from (`material edit`), `None` for a material
    /// loaded from a library or started from scratch.
    pub(crate) source: Option<MaterialId>,
    /// The record the draft was taken from: the baseline `unsaved` compares against.
    pub(crate) saved: Material,
}

impl MaterialView {
    /// The draft material, `None` while the tab edits nothing.
    pub(crate) fn draft(&self) -> Option<&Material> {
        self.draft.as_ref().map(|draft| &draft.material)
    }

    /// Whether the tab is editing a material.
    pub(crate) fn has_draft(&self) -> bool {
        self.draft.is_some()
    }

    /// The project material the draft was opened from, if any.
    pub(crate) fn source(&self) -> Option<MaterialId> {
        self.draft.as_ref().and_then(|draft| draft.source)
    }

    /// Whether the draft holds an edit the record it was taken from does not.
    pub(crate) fn unsaved(&self) -> bool {
        self.draft
            .as_ref()
            .is_some_and(|draft| draft.material != draft.saved)
    }

    /// Opens a blank custom material: a draft named [`NEW_MATERIAL_NAME`], its characteristics
    /// at zero. A draft that is not edited yet is not unsaved - it has no work to lose.
    pub(crate) fn open_new(&mut self) {
        let material = Material::new(MaterialId::new(0), NEW_MATERIAL_NAME.to_owned());
        self.draft = Some(MaterialDraft {
            saved: material.clone(),
            material,
            source: None,
        });
        self.opened += 1;
    }

    /// Opens a material of the project (`material edit`): its record becomes the draft and the
    /// baseline it is compared against.
    pub(crate) fn open_existing(&mut self, material: &Material) {
        self.draft = Some(MaterialDraft {
            material: material.clone(),
            source: Some(material.id),
            saved: material.clone(),
        });
        self.opened += 1;
    }

    /// Loads a library entry into the draft: its values become the draft, and the entry is the
    /// baseline - leaving it untouched is no unsaved work, editing it is.
    pub(crate) fn load(&mut self, material: &Material) {
        let mut draft = material.clone();
        draft.id = MaterialId::new(0);
        self.draft = Some(MaterialDraft {
            saved: draft.clone(),
            material: draft,
            source: None,
        });
        self.opened += 1;
    }

    /// How many materials the tab has been given so far, counted up to the last `material
    /// custom`, `material load`, `material edit` or `material add`.
    ///
    /// The pane compares it with the value it last saw: a difference means a material was just
    /// loaded into the tab, and the `Material Characteristics` frame opens for it.
    pub(crate) fn opened(&self) -> u64 {
        self.opened
    }

    /// Sets the characteristic `field` of the draft to `value` (in SI); answers `false` while
    /// no draft is open.
    pub(crate) fn set_field(&mut self, field: MaterialField, value: f64) -> bool {
        let Some(draft) = self.draft.as_mut() else {
            return false;
        };
        draft.material = draft.material.with_field(field, value);
        true
    }

    /// Renames the draft; answers `false` while no draft is open.
    pub(crate) fn set_name(&mut self, name: String) -> bool {
        let Some(draft) = self.draft.as_mut() else {
            return false;
        };
        draft.material = draft.material.with_name(name);
        true
    }

    /// Gives the draft another standard (or none); answers `false` while no draft is open.
    pub(crate) fn set_standard(&mut self, standard: Option<String>) -> bool {
        let Some(draft) = self.draft.as_mut() else {
            return false;
        };
        draft.material = draft.material.with_standard(standard);
        true
    }

    /// Records that the draft was saved as `material` - the record the model now holds: the
    /// draft takes its id and its unique name, and it is the baseline from here on.
    pub(crate) fn mark_saved(&mut self, material: &Material) {
        if let Some(draft) = self.draft.as_mut() {
            draft.material = material.clone();
            draft.source = Some(material.id);
            draft.saved = material.clone();
        }
    }

    /// Drops the draft, keeping any held-back action.
    pub(crate) fn drop_draft(&mut self) {
        self.draft = None;
    }

    /// Drops the draft and any held-back action: a project that is replaced takes the material
    /// with it (`file new`, `file open`).
    pub(crate) fn close(&mut self) {
        self.draft = None;
        self.pending = None;
    }

    /// Holds `effect` back until the unsaved-material prompt is answered.
    pub(crate) fn hold(&mut self, effect: Effect) {
        self.pending = Some(effect);
    }

    /// Takes the held-back action: `material unsaved save|discard` applies it once the draft
    /// is saved or dropped.
    pub(crate) fn take_pending(&mut self) -> Option<Effect> {
        self.pending.take()
    }

    /// Drops the held-back action: `material unsaved cancel` leaves everything as it was.
    pub(crate) fn drop_pending(&mut self) {
        self.pending = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A steel-like material for the tests.
    fn steel(id: u64) -> Material {
        Material::new(MaterialId::new(id), "S235".to_owned())
            .with_standard(Some("EN 10025-2".to_owned()))
            .with_field(MaterialField::Young, 210e9)
            .with_field(MaterialField::Poisson, 0.3)
            .with_field(MaterialField::Shear, 81e9)
            .with_field(MaterialField::Density, 7850.0)
            .with_field(MaterialField::SpecificHeat, 450.0)
    }

    #[test]
    fn a_fresh_draft_is_clean_until_a_field_is_edited() {
        let mut view = MaterialView::default();
        assert!(!view.has_draft());
        assert!(!view.unsaved());
        view.open_new();
        assert!(view.has_draft());
        assert_eq!(
            view.draft().map(|material| material.name.as_str()),
            Some(NEW_MATERIAL_NAME)
        );
        assert_eq!(view.source(), None);
        assert!(!view.unsaved(), "a blank draft has no work to lose");
        // A field edit is what makes the draft unsaved.
        assert!(view.set_field(MaterialField::Young, 210e9));
        assert!(view.unsaved());
        assert!(view.set_name("MySteel".to_owned()));
        assert_eq!(
            view.draft().map(|material| material.name.as_str()),
            Some("MySteel")
        );
        assert!(view.set_standard(Some("EN 10025-2".to_owned())));
        assert_eq!(
            view.draft().and_then(|material| material.standard.clone()),
            Some("EN 10025-2".to_owned())
        );
    }

    #[test]
    fn loading_a_library_entry_starts_a_clean_draft_under_its_own_values() {
        let mut view = MaterialView::default();
        view.load(&steel(9));
        assert_eq!(
            view.draft().map(|material| material.id),
            Some(MaterialId::new(0))
        );
        assert_eq!(
            view.draft().map(|material| material.name.as_str()),
            Some("S235")
        );
        assert_eq!(view.source(), None);
        assert!(
            !view.unsaved(),
            "a freshly loaded entry is not unsaved work"
        );
        view.set_field(MaterialField::Yield, 300e6);
        assert!(view.unsaved());
    }

    #[test]
    fn opening_a_project_material_binds_the_draft_and_marking_it_saved_cleans_it() {
        let mut view = MaterialView::default();
        view.open_existing(&steel(4));
        assert_eq!(view.source(), Some(MaterialId::new(4)));
        assert!(!view.unsaved());
        view.set_field(MaterialField::Density, 8000.0);
        assert!(view.unsaved());

        // `material save` hands the record the model now holds back to the view.
        let saved = view
            .draft()
            .expect("the draft is open")
            .with_name("S235 2".to_owned());
        view.mark_saved(&saved);
        assert!(!view.unsaved());
        assert_eq!(view.source(), Some(MaterialId::new(4)));
        assert_eq!(
            view.draft().map(|material| material.name.as_str()),
            Some("S235 2")
        );
    }

    #[test]
    fn a_pending_action_survives_dropping_the_draft_and_goes_with_a_closed_project() {
        let mut view = MaterialView::default();
        view.open_new();
        view.set_field(MaterialField::Young, 210e9);
        view.hold(Effect::MaterialCustom);
        assert_eq!(view.pending, Some(Effect::MaterialCustom));
        view.drop_draft();
        assert!(!view.has_draft());
        assert_eq!(view.take_pending(), Some(Effect::MaterialCustom));
        assert_eq!(view.pending, None);

        view.open_new();
        view.hold(Effect::MaterialCustom);
        view.close();
        assert!(!view.has_draft());
        assert_eq!(view.pending, None);
    }

    #[test]
    fn the_field_editors_answer_false_while_no_draft_is_open() {
        let mut view = MaterialView::default();
        assert!(!view.set_field(MaterialField::Young, 1.0));
        assert!(!view.set_name("X".to_owned()));
        assert!(!view.set_standard(None));
    }

    #[test]
    fn every_material_given_to_the_tab_bumps_the_opened_count() {
        let mut view = MaterialView::default();
        assert_eq!(view.opened(), 0, "a tab that was never given a material");
        view.open_new();
        assert_eq!(view.opened(), 1);
        view.load(&steel(9));
        assert_eq!(view.opened(), 2);
        view.open_existing(&steel(4));
        assert_eq!(view.opened(), 3);
        // Editing the draft, saving it or dropping it is not a new material.
        view.set_field(MaterialField::Density, 8000.0);
        let saved = view.draft().expect("the draft is open").clone();
        view.mark_saved(&saved);
        view.drop_draft();
        view.close();
        assert_eq!(view.opened(), 3);
    }
}
