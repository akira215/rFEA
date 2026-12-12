//! Key chords: the key a shortcut listens to, the modifiers held with it, and
//! their one text spelling.
//!
//! A chord is the **only** thing a file may name: the user's `shortcuts.toml`
//! writes `toggle-ortho = "Ctrl+F8"`, and this module is what turns that text
//! into a [`KeyCode`]/modifier pair and back. Parsing happens when the file is
//! read and when `shortcut set` runs - never on the path a keystroke takes, which
//! only compares chords that are already typed.

use bevy::prelude::ButtonInput;
use bevy::prelude::KeyCode;

/// A key and the modifiers that have to be held with it.
///
/// `Copy` and `Ord` - `KeyCode` is both - so a binding table can hold one per
/// action and a key press is resolved by comparing plain values.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) struct ShortcutChord {
    /// The key itself.
    pub(crate) key: KeyCode,
    /// Whether `Ctrl` (either side) has to be held.
    pub(crate) ctrl: bool,
    /// Whether `Shift` (either side) has to be held.
    pub(crate) shift: bool,
    /// Whether `Alt` (either side) has to be held.
    pub(crate) alt: bool,
}

impl ShortcutChord {
    /// The bare key, with no modifier held.
    pub(crate) fn key(key: KeyCode) -> Self {
        Self {
            key,
            ctrl: false,
            shift: false,
            alt: false,
        }
    }

    /// The key with the three modifier flags.
    pub(crate) fn new(key: KeyCode, ctrl: bool, shift: bool, alt: bool) -> Self {
        Self {
            key,
            ctrl,
            shift,
            alt,
        }
    }

    /// The chord `text` names, e.g. `F8` or `Ctrl+Shift+P`, or `None`.
    ///
    /// Modifiers come first in any order and are matched case-insensitively; the
    /// last part is the key. A chord needs a named key: `Ctrl` alone names no key,
    /// and a modifier cannot be the key of a chord.
    pub(crate) fn parse(text: &str) -> Option<Self> {
        let mut parts = text.split('+').map(str::trim);
        let key = key_from_name(parts.next_back()?)?;
        let mut chord = Self::key(key);
        for modifier in parts {
            match modifier.to_ascii_lowercase().as_str() {
                "ctrl" | "control" => chord.ctrl = true,
                "shift" => chord.shift = true,
                "alt" => chord.alt = true,
                _ => return None,
            }
        }
        Some(chord)
    }

    /// The chord the keyboard is standing on this frame, if a key was just
    /// pressed.
    ///
    /// The first just-pressed key that is neither a modifier nor a key without a
    /// name is the key; the modifiers currently held are its flags. Every chord
    /// this reports can therefore be written to a file and read back.
    pub(crate) fn pressed(keys: &ButtonInput<KeyCode>) -> Option<Self> {
        let key = keys
            .get_just_pressed()
            .copied()
            .find(|key| !is_modifier(*key) && key_name(*key).is_some())?;
        Some(Self::new(
            key,
            keys.pressed(KeyCode::ControlLeft) || keys.pressed(KeyCode::ControlRight),
            keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight),
            keys.pressed(KeyCode::AltLeft) || keys.pressed(KeyCode::AltRight),
        ))
    }

    /// The chord as the files spell it, e.g. `Ctrl+Shift+P`.
    ///
    /// Modifiers come in one fixed order, so the same chord always produces the
    /// same line and the canonical commands are stable. Every chord a binding can
    /// hold was parsed or captured from a named key, so the key always has a name.
    pub(crate) fn to_text(self) -> String {
        let mut text = String::new();
        for (held, name) in [
            (self.ctrl, "Ctrl"),
            (self.shift, "Shift"),
            (self.alt, "Alt"),
        ] {
            if held {
                text.push_str(name);
                text.push('+');
            }
        }
        text.push_str(key_name(self.key).unwrap_or("?"));
        text
    }
}

/// The name of `key` in a shortcut file, or `None` when it has none.
///
/// Only the keys a user can sensibly bind are named: letters, digits, the
/// function keys, the navigation and editing keys and the printable punctuation.
/// A key outside this table cannot be written to a file, so it can never be
/// bound either.
pub(crate) fn key_name(key: KeyCode) -> Option<&'static str> {
    KEY_NAMES
        .iter()
        .find_map(|(named, name)| (*named == key).then_some(*name))
}

/// The key `name` names, ignoring case, or `None` when it names none.
fn key_from_name(name: &str) -> Option<KeyCode> {
    let name = name.trim();
    KEY_NAMES
        .iter()
        .find_map(|(key, named)| named.eq_ignore_ascii_case(name).then_some(*key))
}

/// Whether `key` is a modifier, which can be held but never be the key of a chord.
fn is_modifier(key: KeyCode) -> bool {
    matches!(
        key,
        KeyCode::ControlLeft
            | KeyCode::ControlRight
            | KeyCode::ShiftLeft
            | KeyCode::ShiftRight
            | KeyCode::AltLeft
            | KeyCode::AltRight
            | KeyCode::SuperLeft
            | KeyCode::SuperRight
    )
}

/// Every key a shortcut can be bound to, with the name a file writes for it.
///
/// One table read in both directions, so a name and a key cannot disagree and a
/// new key is one line here.
const KEY_NAMES: &[(KeyCode, &str)] = &[
    // Letters.
    (KeyCode::KeyA, "A"),
    (KeyCode::KeyB, "B"),
    (KeyCode::KeyC, "C"),
    (KeyCode::KeyD, "D"),
    (KeyCode::KeyE, "E"),
    (KeyCode::KeyF, "F"),
    (KeyCode::KeyG, "G"),
    (KeyCode::KeyH, "H"),
    (KeyCode::KeyI, "I"),
    (KeyCode::KeyJ, "J"),
    (KeyCode::KeyK, "K"),
    (KeyCode::KeyL, "L"),
    (KeyCode::KeyM, "M"),
    (KeyCode::KeyN, "N"),
    (KeyCode::KeyO, "O"),
    (KeyCode::KeyP, "P"),
    (KeyCode::KeyQ, "Q"),
    (KeyCode::KeyR, "R"),
    (KeyCode::KeyS, "S"),
    (KeyCode::KeyT, "T"),
    (KeyCode::KeyU, "U"),
    (KeyCode::KeyV, "V"),
    (KeyCode::KeyW, "W"),
    (KeyCode::KeyX, "X"),
    (KeyCode::KeyY, "Y"),
    (KeyCode::KeyZ, "Z"),
    // Digits of the top row.
    (KeyCode::Digit0, "0"),
    (KeyCode::Digit1, "1"),
    (KeyCode::Digit2, "2"),
    (KeyCode::Digit3, "3"),
    (KeyCode::Digit4, "4"),
    (KeyCode::Digit5, "5"),
    (KeyCode::Digit6, "6"),
    (KeyCode::Digit7, "7"),
    (KeyCode::Digit8, "8"),
    (KeyCode::Digit9, "9"),
    // Function keys.
    (KeyCode::F1, "F1"),
    (KeyCode::F2, "F2"),
    (KeyCode::F3, "F3"),
    (KeyCode::F4, "F4"),
    (KeyCode::F5, "F5"),
    (KeyCode::F6, "F6"),
    (KeyCode::F7, "F7"),
    (KeyCode::F8, "F8"),
    (KeyCode::F9, "F9"),
    (KeyCode::F10, "F10"),
    (KeyCode::F11, "F11"),
    (KeyCode::F12, "F12"),
    (KeyCode::F13, "F13"),
    (KeyCode::F14, "F14"),
    (KeyCode::F15, "F15"),
    (KeyCode::F16, "F16"),
    (KeyCode::F17, "F17"),
    (KeyCode::F18, "F18"),
    (KeyCode::F19, "F19"),
    (KeyCode::F20, "F20"),
    (KeyCode::F21, "F21"),
    (KeyCode::F22, "F22"),
    (KeyCode::F23, "F23"),
    (KeyCode::F24, "F24"),
    // Navigation and editing.
    (KeyCode::Escape, "Esc"),
    (KeyCode::Space, "Space"),
    (KeyCode::Enter, "Enter"),
    (KeyCode::Tab, "Tab"),
    (KeyCode::Backspace, "Backspace"),
    (KeyCode::Delete, "Delete"),
    (KeyCode::Insert, "Insert"),
    (KeyCode::Home, "Home"),
    (KeyCode::End, "End"),
    (KeyCode::PageUp, "PageUp"),
    (KeyCode::PageDown, "PageDown"),
    (KeyCode::ArrowLeft, "Left"),
    (KeyCode::ArrowRight, "Right"),
    (KeyCode::ArrowUp, "Up"),
    (KeyCode::ArrowDown, "Down"),
    // Printable punctuation.
    (KeyCode::Comma, "Comma"),
    (KeyCode::Period, "Period"),
    (KeyCode::Minus, "Minus"),
    (KeyCode::Equal, "Equal"),
    (KeyCode::Slash, "Slash"),
    (KeyCode::Backslash, "Backslash"),
    (KeyCode::Semicolon, "Semicolon"),
    (KeyCode::Quote, "Quote"),
    (KeyCode::Backquote, "Backquote"),
    (KeyCode::BracketLeft, "BracketLeft"),
    (KeyCode::BracketRight, "BracketRight"),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_named_key_round_trips_through_its_name() {
        for (key, name) in KEY_NAMES {
            assert_eq!(key_from_name(name), Some(*key), "reading {name}");
            assert_eq!(key_name(*key), Some(*name), "writing {key:?}");
            // And through a chord, which is how a file holds it.
            let chord = ShortcutChord::key(*key);
            assert_eq!(ShortcutChord::parse(name), Some(chord), "parsing {name}");
            assert_eq!(chord.to_text(), *name, "printing {name}");
        }
    }

    #[test]
    fn no_two_keys_share_a_name_and_no_two_names_share_a_key() {
        for (index, (key, name)) in KEY_NAMES.iter().enumerate() {
            for (other_key, other_name) in &KEY_NAMES[index + 1..] {
                assert_ne!(key, other_key, "{name} and {other_name} are one key");
                assert_ne!(name, other_name, "{key:?} has two names");
                // Names are also compared ignoring case, so they must differ there too.
                assert!(
                    !name.eq_ignore_ascii_case(other_name),
                    "{name} and {other_name} differ only by case"
                );
            }
        }
    }

    #[test]
    fn a_chord_reads_its_modifiers_in_any_order_and_any_case() {
        let chord = ShortcutChord::new(KeyCode::F8, true, true, false);
        for text in ["Ctrl+Shift+F8", "shift+ctrl+f8", "SHIFT + CTRL + f8"] {
            assert_eq!(ShortcutChord::parse(text), Some(chord), "{text}");
        }
        // The spelling a file is written with is one fixed order.
        assert_eq!(chord.to_text(), "Ctrl+Shift+F8");
        // ... and it survives the round trip.
        assert_eq!(ShortcutChord::parse(&chord.to_text()), Some(chord));
        // `control` is the long name of the same modifier.
        assert_eq!(
            ShortcutChord::parse("Control+P"),
            ShortcutChord::parse("Ctrl+P")
        );
    }

    #[test]
    fn modifiers_are_part_of_the_chord() {
        let plain = ShortcutChord::parse("S").unwrap();
        assert_ne!(plain, ShortcutChord::parse("Ctrl+S").unwrap());
        assert_ne!(plain, ShortcutChord::parse("Shift+S").unwrap());
        assert_ne!(plain, ShortcutChord::parse("Alt+S").unwrap());
    }

    #[test]
    fn a_chord_that_names_no_usable_key_is_rejected() {
        for text in [
            "",
            "Ctrl",
            "Ctrl+",
            "+",
            "Hyper+X",
            "Ctrl+X+Y",
            "Ctrl+Shift",
        ] {
            assert_eq!(ShortcutChord::parse(text), None, "accepted {text:?}");
        }
        // A modifier cannot be the key of a chord.
        assert_eq!(ShortcutChord::parse("Ctrl+Ctrl"), None);
    }

    #[test]
    fn the_pressed_chord_is_the_key_that_was_just_pressed_with_the_held_modifiers() {
        let mut keys = ButtonInput::<KeyCode>::default();
        assert_eq!(ShortcutChord::pressed(&keys), None);

        // A modifier on its own is never a chord.
        keys.press(KeyCode::ShiftLeft);
        assert_eq!(ShortcutChord::pressed(&keys), None);

        // The key that was just pressed is the chord's key, the modifier its flag.
        keys.press(KeyCode::F8);
        assert_eq!(
            ShortcutChord::pressed(&keys),
            Some(ShortcutChord::new(KeyCode::F8, false, true, false))
        );

        // A key with no name in a file cannot be bound, so it is not reported.
        let mut keys = ButtonInput::<KeyCode>::default();
        keys.press(KeyCode::CapsLock);
        assert_eq!(ShortcutChord::pressed(&keys), None);
    }
}
