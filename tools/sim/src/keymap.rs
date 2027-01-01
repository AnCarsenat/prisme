//! PC keyboard → G2 keys, by **character** (what your layout types), not physical position, so
//! AZERTY, QWERTZ and others work. Characters go to the host as [`Event::Char`], which types
//! them the G2 way from the text entry's Shift and Alpha (`prisme_ui::input::keys_for_char`):
//! with nothing pending a small letter is Alpha, key and a capital Shift, Alpha, key — what you
//! practise here works on the calculator — and an Alpha lock stays on. The device backend (`crates/hal-linux`) maps a PC keyboard the same way.

use prisme_hal::{Event, Key};
use winit::keyboard::{Key as WKey, NamedKey};

/// Keys without a character.
fn named(k: NamedKey) -> Option<Key> {
    Some(match k {
        NamedKey::ArrowUp => Key::Up,
        NamedKey::ArrowDown => Key::Down,
        NamedKey::ArrowLeft => Key::Left,
        NamedKey::ArrowRight => Key::Right,
        NamedKey::Enter => Key::Enter,
        NamedKey::Escape => Key::Esc,
        NamedKey::Backspace => Key::Backspace,
        NamedKey::Home => Key::Home,
        NamedKey::Tab => Key::Shift,
        NamedKey::Alt | NamedKey::AltGraph => Key::Alpha,
        NamedKey::F1 => Key::Help,
        NamedKey::F2 => Key::Apps,
        NamedKey::F3 => Key::Symb,
        NamedKey::F4 => Key::Plot,
        NamedKey::F5 => Key::Num,
        NamedKey::F6 => Key::View,
        NamedKey::F7 => Key::Cas,
        NamedKey::F8 => Key::Menu,
        NamedKey::F9 => Key::Vars,
        NamedKey::F10 => Key::Toolbox,
        NamedKey::F11 => Key::Template,
        NamedKey::F12 | NamedKey::Pause => Key::On,
        _ => return None,
    })
}

/// Ctrl+letter: the G2's function keys, and the clipboard (Ctrl+X, C, V: Shift and Help,
/// View, Menu: cut, copy, paste).
fn ctrl(c: char) -> Vec<Key> {
    let c = c.to_ascii_lowercase();
    if let Some(k) = match c {
        'x' => Some(Key::Help),
        'c' => Some(Key::View),
        'v' => Some(Key::Menu),
        _ => None,
    } {
        return vec![Key::Shift, k];
    }
    let k = match c {
        's' => Key::Sin,
        'o' => Key::Cos,
        't' => Key::Tan,
        'l' => Key::Ln,
        'g' => Key::Log,
        'p' => Key::Pow,
        'q' => Key::Square,
        'n' => Key::Neg,
        'e' => Key::Eex,
        'k' => Key::Xttn,
        'a' => Key::AbC,
        _ => return vec![],
    };
    vec![k]
}

/// A press and a release of each key.
fn taps(keys: impl IntoIterator<Item = Key>) -> Vec<Event> {
    keys.into_iter().flat_map(|key| [Event::Key { key, pressed: true }, Event::Key { key, pressed: false }]).collect()
}

/// The events for one PC key press: G2 key taps, or the characters typed.
pub fn translate(key: &WKey, text: Option<&str>, ctrl_held: bool, shift_held: bool) -> Vec<Event> {
    match key {
        WKey::Named(NamedKey::Delete) => taps([Key::Shift, Key::Backspace]),
        WKey::Named(NamedKey::Space) => vec![Event::Char(' ')],
        WKey::Named(n) => match named(*n) {
            // Shift+arrows: Shift, then the arrow (a selection, in a text entry).
            Some(k @ (Key::Left | Key::Right | Key::Up | Key::Down)) if shift_held => taps([Key::Shift, k]),
            k => taps(k),
        },
        WKey::Character(s) => {
            if ctrl_held {
                let c = s.chars().next();
                // Ctrl+1..6: soft key 1..6 (the G2 way is Shift, Menu, then its number; but
                // Shift+Menu pastes when there is something to paste).
                if let Some(d @ '1'..='6') = c {
                    return vec![Event::Softkey(d as u8 - b'1')];
                }
                return taps(c.map(ctrl).unwrap_or_default());
            }
            // Prefer the text the layout produced (handles Shift, AltGr, dead keys). Characters
            // no G2 key types are dropped.
            let t = text.unwrap_or(s.as_str());
            t.chars().filter(|&c| !Key::for_char(c).is_empty()).map(Event::Char).collect()
        }
        _ => vec![],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ch(s: &str) -> WKey {
        WKey::Character(s.into())
    }

    #[test]
    fn characters_not_positions() {
        // On AZERTY the key left of Z types "a": what matters is the character.
        for c in ["a", "A", "7", "(", "=", "<"] {
            assert_eq!(translate(&ch(c), Some(c), false, false), [Event::Char(c.chars().next().unwrap())]);
        }
        assert_eq!(translate(&ch("é"), Some("é"), false, false), [], "no G2 key: dropped");
    }

    #[test]
    fn named_and_ctrl_keys() {
        assert_eq!(translate(&WKey::Named(NamedKey::ArrowLeft), None, false, false), taps([Key::Left]));
        assert_eq!(translate(&WKey::Named(NamedKey::Tab), None, false, false), taps([Key::Shift]));
        assert_eq!(translate(&WKey::Named(NamedKey::F12), None, false, false), taps([Key::On]));
        assert_eq!(translate(&WKey::Named(NamedKey::Delete), None, false, false), taps([Key::Shift, Key::Backspace]));
        assert_eq!(translate(&WKey::Named(NamedKey::Space), None, false, false), [Event::Char(' ')]);
        assert_eq!(translate(&ch("s"), Some("\u{13}"), true, false), taps([Key::Sin]));
        assert_eq!(translate(&ch("k"), None, true, false), taps([Key::Xttn]));
        assert_eq!(translate(&ch("o"), None, true, false), taps([Key::Cos]));
        assert_eq!(translate(&ch("1"), None, true, false), [Event::Softkey(0)]);
        assert_eq!(translate(&ch("6"), Some("6"), true, false), [Event::Softkey(5)]);
        // The clipboard: Ctrl+X, C, V; Shift+arrows select.
        assert_eq!(translate(&ch("x"), None, true, false), taps([Key::Shift, Key::Help]));
        assert_eq!(translate(&ch("C"), None, true, false), taps([Key::Shift, Key::View]));
        assert_eq!(translate(&ch("v"), None, true, false), taps([Key::Shift, Key::Menu]));
        assert_eq!(translate(&WKey::Named(NamedKey::ArrowLeft), None, false, true), taps([Key::Shift, Key::Left]));
        assert_eq!(translate(&WKey::Named(NamedKey::ArrowUp), None, false, true), taps([Key::Shift, Key::Up]));
        assert_eq!(translate(&WKey::Named(NamedKey::Enter), None, false, true), taps([Key::Enter]));
        assert_eq!(translate(&ch("7"), None, true, false), [], "no seventh soft key");
    }

    #[test]
    fn every_letter_and_digit_types_something() {
        for c in ('a'..='z').chain('A'..='Z').chain('0'..='9') {
            assert!(!Key::for_char(c).is_empty(), "{c}");
        }
        assert_eq!(Key::for_char('é'), [] as [Key; 0], "no G2 key: ignored, not mistyped");
    }
}
