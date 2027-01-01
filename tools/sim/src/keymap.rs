//! winit keys → G2 keys, through the table shared with the browser simulator ([`pckeys`]).
//! The device backend (`crates/hal-linux`) maps a PC keyboard the same way.

use prisme_hal::Event;
use winit::keyboard::{Key as WKey, NamedKey};

use crate::pckeys::{self, PcKey};

/// The W3C key value of a winit key without a character: winit's `NamedKey` variants are named
/// after them (`ArrowUp`, `F1`, `Escape`, `AltGraph`).
fn w3c_name(k: NamedKey) -> String {
    format!("{k:?}")
}

/// The events for one PC key press: G2 key taps, or the characters typed.
pub fn translate(key: &WKey, text: Option<&str>, ctrl_held: bool, shift_held: bool) -> Vec<Event> {
    match key {
        WKey::Named(n) => pckeys::translate(PcKey::Named(&w3c_name(*n)), text, ctrl_held, shift_held),
        WKey::Character(s) => pckeys::translate(PcKey::Character(s), text, ctrl_held, shift_held),
        _ => vec![],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pckeys::taps;
    use prisme_hal::Key;

    #[test]
    fn winit_names_are_the_w3c_names() {
        for (k, name) in [
            (NamedKey::ArrowUp, "ArrowUp"),
            (NamedKey::ArrowLeft, "ArrowLeft"),
            (NamedKey::Escape, "Escape"),
            (NamedKey::Backspace, "Backspace"),
            (NamedKey::Delete, "Delete"),
            (NamedKey::AltGraph, "AltGraph"),
            (NamedKey::Space, "Space"),
            (NamedKey::F12, "F12"),
            (NamedKey::Pause, "Pause"),
        ] {
            assert_eq!(w3c_name(k), name);
        }
    }

    #[test]
    fn winit_keys() {
        assert_eq!(translate(&WKey::Named(NamedKey::ArrowLeft), None, false, false), taps([Key::Left]));
        assert_eq!(translate(&WKey::Named(NamedKey::Tab), None, false, false), taps([Key::Shift]));
        assert_eq!(translate(&WKey::Named(NamedKey::F12), None, false, false), taps([Key::On]));
        assert_eq!(translate(&WKey::Named(NamedKey::Delete), None, false, false), taps([Key::Shift, Key::Backspace]));
        assert_eq!(translate(&WKey::Named(NamedKey::Space), None, false, false), [Event::Char(' ')]);
        assert_eq!(translate(&WKey::Named(NamedKey::ArrowUp), None, false, true), taps([Key::Shift, Key::Up]));
        assert_eq!(translate(&WKey::Character("s".into()), Some("\u{13}"), true, false), taps([Key::Sin]));
        assert_eq!(translate(&WKey::Character("v".into()), None, true, false), taps([Key::Shift, Key::Menu]));
        assert_eq!(translate(&WKey::Character("a".into()), Some("a"), false, false), [Event::Char('a')]);
    }
}
