//! The actions a key can be bound to, and the table of which key runs which.
//!
//! An action is **code**, not text: each variant owns its stable file id, the
//! command line(s) it queues and the chord it starts on. A file can therefore only
//! say *which action* a key belongs to - it can never carry a command of its own -
//! and a keystroke resolves to a typed variant whose commands are `&'static str`
//! constants. Nothing is parsed or looked up in a text map on that path.

use bevy::prelude::KeyCode;
use bevy::prelude::Resource;

use super::chord::ShortcutChord;

/// One thing a keyboard shortcut can do.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum ShortcutAction {
    /// Undo the last change made to the model (`undo`).
    Undo,
    /// Re-do the change the last `undo` reverted (`redo`).
    Redo,
    /// Flip the ortho lock of the beam tool (`snap ortho toggle`).
    ToggleOrtho,
    /// Flip grid snapping (`snap grid toggle`).
    ToggleGridSnap,
    /// Flip node snapping - the beam tool's capture of the node under the pointer
    /// (`snap node toggle`).
    ToggleNodeSnap,
    /// Flip middle snapping - the creation tools' capture of a member's middle
    /// (`snap middle toggle`).
    ToggleMiddleSnap,
    /// Flip beam snapping - the creation tools' capture of a point along a member
    /// (`snap beam toggle`).
    ToggleBeamSnap,
    /// Flip tangent snapping - the section line tool's capture of the tangent point on a
    /// circle or an arc (`snap tangent toggle`).
    ToggleTangentSnap,
    /// Arm or put down the node creation tool (`model node tool toggle`).
    NodeTool,
    /// Arm or put down the beam creation tool (`model beam tool toggle`).
    BeamTool,
    /// Delete every object selected in the 3D view (`delete`).
    DeleteSelection,
}

impl ShortcutAction {
    /// Every action, in the order the files and the dialog list them.
    pub(crate) const ALL: [Self; 11] = [
        Self::Undo,
        Self::Redo,
        Self::ToggleOrtho,
        Self::ToggleGridSnap,
        Self::ToggleNodeSnap,
        Self::ToggleMiddleSnap,
        Self::ToggleBeamSnap,
        Self::ToggleTangentSnap,
        Self::NodeTool,
        Self::BeamTool,
        Self::DeleteSelection,
    ];

    /// How many actions there are: the length of a [`ShortcutBindings`] table.
    pub(crate) const COUNT: usize = Self::ALL.len();

    /// Position of the action in the binding table.
    pub(crate) fn index(self) -> usize {
        match self {
            Self::Undo => 0,
            Self::Redo => 1,
            Self::ToggleOrtho => 2,
            Self::ToggleGridSnap => 3,
            Self::ToggleNodeSnap => 4,
            Self::ToggleMiddleSnap => 5,
            Self::ToggleBeamSnap => 6,
            Self::ToggleTangentSnap => 7,
            Self::NodeTool => 8,
            Self::BeamTool => 9,
            Self::DeleteSelection => 10,
        }
    }

    /// Stable English id a file names the action with, e.g. `toggle-ortho`.
    ///
    /// Like every command token it is never translated: a `shortcuts.toml` written
    /// in one interface language has to keep working in another.
    pub(crate) fn id(self) -> &'static str {
        match self {
            Self::Undo => "undo",
            Self::Redo => "redo",
            Self::ToggleOrtho => "toggle-ortho",
            Self::ToggleGridSnap => "toggle-grid-snap",
            Self::ToggleNodeSnap => "toggle-node-snap",
            Self::ToggleMiddleSnap => "toggle-middle-snap",
            Self::ToggleBeamSnap => "toggle-beam-snap",
            Self::ToggleTangentSnap => "toggle-tangent-snap",
            Self::NodeTool => "node-tool",
            Self::BeamTool => "beam-tool",
            Self::DeleteSelection => "delete-selection",
        }
    }

    /// The action `id` names, ignoring case, or `None` for anything else.
    pub(crate) fn from_id(id: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|action| action.id().eq_ignore_ascii_case(id.trim()))
    }

    /// The command lines the action queues, in order.
    ///
    /// A shortcut is a command like any other - one that needs several actions is a
    /// series of lines, queued one after the other through the same bus. Every line
    /// here is the one the matching GUI control queues, so the two are one action.
    pub(crate) fn commands(self) -> &'static [&'static str] {
        match self {
            Self::Undo => &["undo"],
            Self::Redo => &["redo"],
            Self::ToggleOrtho => &["snap ortho toggle"],
            Self::ToggleGridSnap => &["snap grid toggle"],
            Self::ToggleNodeSnap => &["snap node toggle"],
            Self::ToggleMiddleSnap => &["snap middle toggle"],
            Self::ToggleBeamSnap => &["snap beam toggle"],
            Self::ToggleTangentSnap => &["snap tangent toggle"],
            Self::NodeTool => &["model node tool toggle"],
            Self::BeamTool => &["model beam tool toggle"],
            Self::DeleteSelection => &["delete"],
        }
    }

    /// The chord the action is bound to when the user has not changed it.
    pub(crate) fn default_chord(self) -> ShortcutChord {
        match self {
            Self::Undo => ShortcutChord::new(KeyCode::KeyZ, true, false, false),
            Self::Redo => ShortcutChord::new(KeyCode::KeyY, true, false, false),
            Self::ToggleOrtho => ShortcutChord::key(KeyCode::F8),
            Self::ToggleGridSnap => ShortcutChord::key(KeyCode::F9),
            Self::ToggleNodeSnap => ShortcutChord::key(KeyCode::F3),
            Self::ToggleMiddleSnap => ShortcutChord::key(KeyCode::F4),
            Self::ToggleBeamSnap => ShortcutChord::key(KeyCode::F5),
            Self::ToggleTangentSnap => ShortcutChord::key(KeyCode::F6),
            Self::NodeTool => ShortcutChord::key(KeyCode::KeyN),
            Self::BeamTool => ShortcutChord::key(KeyCode::KeyB),
            Self::DeleteSelection => ShortcutChord::key(KeyCode::Delete),
        }
    }
}

/// The chord every action is bound to, one slot per action.
///
/// A fixed array rather than a map: the action picks its own slot, so reading the
/// chord of an action is an index and resolving a key press compares typed chords -
/// no string comparison, no parsing and no allocation on the key path.
#[derive(Resource, Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ShortcutBindings {
    /// One chord per action, in [`ShortcutAction::ALL`] order.
    chords: [ShortcutChord; ShortcutAction::COUNT],
}

impl Default for ShortcutBindings {
    /// The bindings of a first start: every action on its default chord.
    fn default() -> Self {
        Self::defaults()
    }
}

impl ShortcutBindings {
    /// Every action on its default chord.
    pub(crate) fn defaults() -> Self {
        let mut chords = [ShortcutChord::key(KeyCode::F8); ShortcutAction::COUNT];
        for action in ShortcutAction::ALL {
            chords[action.index()] = action.default_chord();
        }
        Self { chords }
    }

    /// The chord `action` is bound to.
    pub(crate) fn chord(self, action: ShortcutAction) -> ShortcutChord {
        self.chords[action.index()]
    }

    /// The action `chord` is bound to, or `None` when it is bound to none.
    ///
    /// This is the whole per-keystroke lookup: one `Copy` comparison per action,
    /// over the typed table. The commands come with the action, so no command text
    /// is read or parsed here.
    pub(crate) fn action_for(self, chord: ShortcutChord) -> Option<ShortcutAction> {
        ShortcutAction::ALL
            .into_iter()
            .find(|action| self.chords[action.index()] == chord)
    }

    /// Binds `chord` to `action`.
    ///
    /// # Errors
    ///
    /// Returns the action that already holds `chord`, so a shortcut never runs two
    /// things at once and the line that tried to steal it can say who owns it.
    pub(crate) fn with(
        self,
        action: ShortcutAction,
        chord: ShortcutChord,
    ) -> Result<Self, ShortcutAction> {
        if let Some(owner) = self.action_for(chord)
            && owner != action
        {
            return Err(owner);
        }
        let mut next = self;
        next.chords[action.index()] = chord;
        Ok(next)
    }

    /// Puts one action back on its default chord.
    pub(crate) fn reset(self, action: ShortcutAction) -> Self {
        // The defaults are distinct (`every_action_has_a_distinct_default_chord`), so
        // this cannot collide; keeping the old chord if it ever did is safer than
        // holding two actions on one key.
        self.with(action, action.default_chord()).unwrap_or(self)
    }

    /// Every action with the chord it is bound to, in [`ShortcutAction::ALL`] order.
    pub(crate) fn entries(self) -> impl Iterator<Item = (ShortcutAction, ShortcutChord)> {
        ShortcutAction::ALL
            .into_iter()
            .map(move |action| (action, self.chord(action)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_action_has_a_distinct_default_chord() {
        let bindings = ShortcutBindings::defaults();
        for (index, action) in ShortcutAction::ALL.iter().enumerate() {
            for other in &ShortcutAction::ALL[index + 1..] {
                assert_ne!(
                    action.default_chord(),
                    other.default_chord(),
                    "{} and {} start on one key",
                    action.id(),
                    other.id()
                );
            }
            // ... and the table really holds each of them.
            assert_eq!(bindings.chord(*action), action.default_chord());
            assert_eq!(bindings.action_for(action.default_chord()), Some(*action));
            assert_eq!(bindings.entries().count(), ShortcutAction::COUNT);
        }
    }

    #[test]
    fn every_shipped_shortcut_is_the_one_that_was_asked_for() {
        // The table the application ships: action id -> its default key -> the command
        // the action queues (the same line the matching GUI control sends).
        let shipped = [
            ("undo", "Ctrl+Z", "undo"),
            ("redo", "Ctrl+Y", "redo"),
            ("toggle-ortho", "F8", "snap ortho toggle"),
            ("toggle-grid-snap", "F9", "snap grid toggle"),
            ("toggle-node-snap", "F3", "snap node toggle"),
            ("toggle-middle-snap", "F4", "snap middle toggle"),
            ("toggle-beam-snap", "F5", "snap beam toggle"),
            ("toggle-tangent-snap", "F6", "snap tangent toggle"),
            ("node-tool", "N", "model node tool toggle"),
            ("beam-tool", "B", "model beam tool toggle"),
            ("delete-selection", "Delete", "delete"),
        ];
        assert_eq!(
            shipped.len(),
            ShortcutAction::COUNT,
            "a new action needs a row here"
        );
        for (id, chord, command) in shipped {
            let action = ShortcutAction::from_id(id).expect("the action exists");
            assert_eq!(action.id(), id);
            assert_eq!(action.default_chord().to_text(), chord, "{id}");
            assert_eq!(action.commands(), [command], "{id}");
        }

        // The id is matched ignoring case and padding, and nothing else matches.
        assert_eq!(
            ShortcutAction::from_id(" TOGGLE-ORTHO "),
            Some(ShortcutAction::ToggleOrtho)
        );
        assert_eq!(ShortcutAction::from_id("toggle-ortho!"), None);
    }

    #[test]
    fn binding_a_key_changes_only_that_action_and_reset_puts_it_back() {
        let chord = ShortcutChord::parse("Ctrl+F9").expect("a named chord");
        let rebound = ShortcutBindings::defaults()
            .with(ShortcutAction::ToggleOrtho, chord)
            .expect("the chord is free");

        assert_eq!(rebound.chord(ShortcutAction::ToggleOrtho), chord);
        assert_eq!(rebound.action_for(chord), Some(ShortcutAction::ToggleOrtho));
        // The default chord is free again ...
        assert_eq!(
            rebound.action_for(ShortcutAction::ToggleOrtho.default_chord()),
            None
        );
        // ... and resetting gives it back.
        assert_eq!(
            rebound.reset(ShortcutAction::ToggleOrtho),
            ShortcutBindings::defaults()
        );
    }

    #[test]
    fn a_chord_has_at_most_one_owner_and_rebinding_it_to_its_owner_is_a_no_op() {
        let bindings = ShortcutBindings::defaults();
        let chord = ShortcutAction::ToggleOrtho.default_chord();

        // Binding a taken chord to the action that already holds it changes nothing.
        assert_eq!(
            bindings.with(ShortcutAction::ToggleOrtho, chord),
            Ok(bindings)
        );
        // The table answers with the owner, which is what `with` refuses.
        assert_eq!(
            bindings.action_for(chord),
            Some(ShortcutAction::ToggleOrtho)
        );
    }

    #[test]
    fn an_unbound_key_maps_to_no_action() {
        let bindings = ShortcutBindings::defaults();
        assert_eq!(
            bindings.action_for(ShortcutChord::parse("Ctrl+Alt+K").expect("a named chord")),
            None
        );
    }
}
