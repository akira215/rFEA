//! Undo/redo history: the changes a user can take back.
//!
//! Two kinds of change are recorded: a **model** change (`ModelEdit` - a node, a member, a
//! group, a section ...) and a **section draft** change - a step of the transient custom-section
//! draft the editor works on, kept as the draft state before and after the edit. View state (the
//! camera, the projection, the grid display, the chrome, the panels, the dialogs, the draft's
//! selection and tools) is **never** recorded (`memory-bank/projectbrief.md`), because reverting
//! it would fight the user's own hands. One change is one entry, and the entry carries what
//! produced it, so `undo` applies its exact inverse and `redo` replays it - no state is
//! reconstructed by hand.
//!
//! The stacks belong to the command bus: `dispatch_commands` is the only writer, so a change can
//! never reach the model or the draft without being recorded.

use bevy::prelude::*;

use crate::model::ModelEdit;
use crate::ui::section_view::DraftState;

/// How many changes the history keeps.
///
/// The oldest entry is dropped once the cap is reached, so a long editing session
/// cannot grow the stacks without bound.
const HISTORY_CAPACITY: usize = 200;

/// What `undo` prints while nothing has been recorded yet.
pub(crate) const NOTHING_TO_UNDO: &str =
    "nothing to undo - no action has changed the model or the section draft yet";

/// What `redo` prints while nothing has been undone.
pub(crate) const NOTHING_TO_REDO: &str = "nothing to redo - no action has been undone yet";

/// What one history entry records.
// One change lives for one user action on the stacks, never in a collection of thousands, so the
// draft snapshots travel inline rather than behind a box that would ripple through the history
// API - the same rule `Effect` and `ModelEdit` follow.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum RecordedChange {
    /// A model change; applying [`ModelEdit::inverted`] takes it back.
    Model(ModelEdit),
    /// A step of the custom-section draft: the draft as it was before the edit and as it stands
    /// after it. `undo` restores `before`, `redo` restores `after`.
    Draft {
        /// The draft before the edit.
        before: DraftState,
        /// The draft after the edit.
        after: DraftState,
    },
}

/// One recorded change.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct HistoryEntry {
    /// The line the command printed, which `undo` / `redo` echo as `undid …` /
    /// `redid …`. Keeping the text makes the log read as a mirror of the action.
    pub(crate) label: String,
    /// What changed.
    pub(crate) change: RecordedChange,
}

impl HistoryEntry {
    /// A model change named by the line it printed.
    pub(crate) fn new(label: impl Into<String>, edit: ModelEdit) -> Self {
        Self {
            label: label.into(),
            change: RecordedChange::Model(edit),
        }
    }

    /// A section-draft change named by the line it printed: the draft before and after the edit.
    pub(crate) fn draft(label: impl Into<String>, before: DraftState, after: DraftState) -> Self {
        Self {
            label: label.into(),
            change: RecordedChange::Draft { before, after },
        }
    }
}

/// The two stacks of the undo history.
#[derive(Resource, Debug, Default)]
pub(crate) struct History {
    /// Changes that produced the current model, newest last.
    undo: Vec<HistoryEntry>,
    /// Changes that were undone and can be re-applied, newest last.
    redo: Vec<HistoryEntry>,
}

impl History {
    /// Records a change a command just applied.
    ///
    /// A new change is a new branch of the history, so the redo side is dropped: the
    /// user moves forward from here.
    pub(crate) fn record(&mut self, entry: HistoryEntry) {
        self.redo.clear();
        push(&mut self.undo, entry);
    }

    /// Drops both stacks.
    ///
    /// Opening a project replaces the model as a whole, so no recorded change could be
    /// undone against the new document: the history starts empty there, and `undo` answers
    /// `nothing to undo` instead of reverting a change of the model the user left.
    pub(crate) fn clear(&mut self) {
        self.undo.clear();
        self.redo.clear();
    }

    /// Drops every **draft** entry from both stacks, keeping the model changes as they were.
    ///
    /// A custom-section draft is replaced as a whole when another one opens (`section custom`,
    /// `section edit`): the edits of the draft it discarded describe geometry the editor no
    /// longer holds, so they leave the history with it. The model changes around them stay
    /// undoable, in their order.
    pub(crate) fn forget_draft(&mut self) {
        self.undo
            .retain(|entry| matches!(entry.change, RecordedChange::Model(_)));
        self.redo
            .retain(|entry| matches!(entry.change, RecordedChange::Model(_)));
    }

    /// Takes the newest change to revert.
    ///
    /// The caller applies its inverse and hands the entry back through
    /// [`Self::undone`], so a change is only filed for redo once it really was taken
    /// back.
    pub(crate) fn take_undo(&mut self) -> Option<HistoryEntry> {
        self.undo.pop()
    }

    /// Takes the newest change to re-apply.
    pub(crate) fn take_redo(&mut self) -> Option<HistoryEntry> {
        self.redo.pop()
    }

    /// Files a change that was undone, so `redo` can re-apply it.
    pub(crate) fn undone(&mut self, entry: HistoryEntry) {
        push(&mut self.redo, entry);
    }

    /// Files a change that was redone, so `undo` can revert it again.
    pub(crate) fn redone(&mut self, entry: HistoryEntry) {
        push(&mut self.undo, entry);
    }
}

/// Pushes `entry`, dropping the oldest one once the cap is reached.
fn push(stack: &mut Vec<HistoryEntry>, entry: HistoryEntry) {
    stack.push(entry);
    if stack.len() > HISTORY_CAPACITY {
        stack.remove(0);
    }
}

#[cfg(test)]
mod tests {
    use bevy::math::{DVec2, DVec3};

    use super::*;
    use crate::model::{Model, Node, NodeId};
    use crate::ui::section_view::SectionView;

    fn entry(id: u64) -> HistoryEntry {
        let node = Node::at(NodeId::new(id), DVec3::new(id as f64, 0.0, 0.0));
        HistoryEntry::new(format!("node {id} added"), ModelEdit::Add(node))
    }

    #[test]
    fn nothing_to_undo_and_nothing_to_redo_read_as_documented() {
        let mut history = History::default();
        assert_eq!(history.take_undo(), None);
        assert_eq!(history.take_redo(), None);
        assert!(NOTHING_TO_UNDO.starts_with("nothing to undo"));
        assert!(NOTHING_TO_REDO.starts_with("nothing to redo"));
    }

    #[test]
    fn a_recorded_change_is_taken_back_once_and_then_filed_for_redo() {
        let mut history = History::default();
        history.record(entry(1));

        let taken = history.take_undo().expect("the change was not recorded");
        assert_eq!(taken.label, "node 1 added");
        history.undone(taken);
        // The undo side is empty, the redo side holds the change.
        assert_eq!(history.take_undo(), None);

        let taken = history
            .take_redo()
            .expect("the change was not filed for redo");
        assert_eq!(taken.label, "node 1 added");
        history.redone(taken);
        assert_eq!(
            history.take_undo().map(|entry| entry.label),
            Some("node 1 added".to_owned())
        );
    }

    #[test]
    fn a_new_change_drops_the_redo_side() {
        let mut history = History::default();
        history.record(entry(1));
        let taken = history.take_undo().expect("recorded");
        history.undone(taken);
        // Branching: the next new change makes the undone one unreachable.
        history.record(entry(2));
        assert_eq!(history.take_redo(), None);
        assert_eq!(
            history.take_undo().map(|entry| entry.label),
            Some("node 2 added".to_owned())
        );
    }

    #[test]
    fn the_history_keeps_the_newest_changes_only() {
        let mut history = History::default();
        for id in 1..=(HISTORY_CAPACITY as u64 + 5) {
            history.record(entry(id));
        }
        // The oldest entries fell off the bottom, the newest one is on top.
        assert_eq!(
            history.take_undo().map(|entry| entry.label),
            Some(format!("node {} added", HISTORY_CAPACITY + 5))
        );
        for _ in 0..HISTORY_CAPACITY - 1 {
            assert!(history.take_undo().is_some());
        }
        assert_eq!(history.take_undo(), None);
    }

    #[test]
    fn an_undone_change_restores_the_model_because_the_edit_inverts() {
        let mut model = Model::default();
        let mut history = History::default();
        let node = Node::at(NodeId::new(1), DVec3::new(1.0, 2.0, 0.0));
        let edit = ModelEdit::Add(node.clone());
        model.apply(&edit).unwrap();
        history.record(HistoryEntry::new("node 1 added at (1, 2, 0)", edit));
        assert!(!model.is_empty());

        let taken = history.take_undo().expect("recorded");
        let RecordedChange::Model(model_edit) = taken.change else {
            panic!("a model change was recorded");
        };
        model.apply(&model_edit.inverted()).unwrap();
        history.undone(HistoryEntry {
            label: taken.label,
            change: RecordedChange::Model(model_edit),
        });
        assert!(model.is_empty());

        let taken = history.take_redo().expect("filed for redo");
        let RecordedChange::Model(model_edit) = taken.change else {
            panic!("a model change was filed for redo");
        };
        model.apply(&model_edit).unwrap();
        history.redone(HistoryEntry {
            label: taken.label,
            change: RecordedChange::Model(model_edit),
        });
        assert_eq!(model.node(NodeId::new(1)), Some(&node));
    }

    #[test]
    fn forgetting_the_draft_drops_only_its_entries_and_keeps_the_model_changes() {
        let mut history = History::default();
        let mut view = SectionView::default();
        view.open("Bar".to_owned());
        let before = view.draft_state().expect("a draft is open");
        view.push_line(DVec2::ZERO, DVec2::new(0.1, 0.0));
        let after = view.draft_state().expect("a draft is open");

        history.record(entry(1));
        history.record(HistoryEntry::draft("section line added", before, after));
        history.record(entry(2));
        history.forget_draft();

        // The model changes survive, in their order; the draft step is gone.
        assert_eq!(
            history.take_undo().map(|entry| entry.label),
            Some("node 2 added".to_owned())
        );
        assert_eq!(
            history.take_undo().map(|entry| entry.label),
            Some("node 1 added".to_owned())
        );
        assert_eq!(history.take_undo(), None);
    }

    #[test]
    fn opening_a_document_starts_a_fresh_history() {
        let mut history = History::default();
        history.record(entry(1));
        let taken = history.take_undo().expect("recorded");
        history.undone(taken);

        // Both sides belong to the model the session left, so both go.
        history.clear();
        assert_eq!(history.take_undo(), None);
        assert_eq!(history.take_redo(), None);
    }
}
