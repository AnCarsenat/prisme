//! PC keyboard → G2 keys, shared by the desktop simulator (`keymap.rs`, from winit) and the
//! browser simulator (`tools/websim`, from the page's `KeyboardEvent.key`). No window-system
//! types here: a key is named by its W3C key value (`"ArrowUp"`, `"F1"`, `"Escape"`), which is
//! what browsers report and what winit's `NamedKey` variants are named after.
//!
//! By **character** (what your layout types), not physical position, so AZERTY, QWERTZ and
//! others work. Characters go to the host as [`Event::Char`], which types them the G2 way from
//! the text entry's Shift and Alpha (`prisme_ui::input::keys_for_char`): with nothing pending a
//! small letter is Alpha, key and a capital Shift, Alpha, key — what you practise here works on
//! the calculator — and an Alpha lock stays on.

use prisme_hal::{Event, Key};

/// One PC key press.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PcKey<'a> {
    /// A key without a character, by its W3C key value (`"ArrowLeft"`, `"F12"`, `"Tab"`).
    Named(&'a str),
    /// A key that types, with the character(s) it is labelled with.
    Character(&'a str),
}

/// Keys without a character.
fn named(name: &str) -> Option<Key> {
    Some(match name {
        "ArrowUp" => Key::Up,
        "ArrowDown" => Key::Down,
        "ArrowLeft" => Key::Left,
        "ArrowRight" => Key::Right,
        "Enter" => Key::Enter,
        "Escape" => Key::Esc,
        "Backspace" => Key::Backspace,
        "Home" => Key::Home,
        "Tab" => Key::Shift,
        "Alt" | "AltGraph" => Key::Alpha,
        "F1" => Key::Help,
        "F2" => Key::Apps,
        "F3" => Key::Symb,
        "F4" => Key::Plot,
        "F5" => Key::Num,
        "F6" => Key::View,
        "F7" => Key::Cas,
        "F8" => Key::Menu,
        "F9" => Key::Vars,
        "F10" => Key::Toolbox,
        "F11" => Key::Template,
        "F12" | "Pause" => Key::On,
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
pub fn taps(keys: impl IntoIterator<Item = Key>) -> Vec<Event> {
    keys.into_iter().flat_map(|key| [Event::Key { key, pressed: true }, Event::Key { key, pressed: false }]).collect()
}

/// The events for one PC key press: G2 key taps, or the characters typed. `text` is what the
/// layout produced, when the backend knows it (Shift, AltGr, dead keys); else the key's own
/// characters are used. Empty: the key means nothing to the G2.
pub fn translate(key: PcKey, text: Option<&str>, ctrl_held: bool, shift_held: bool) -> Vec<Event> {
    match key {
        PcKey::Named("Delete") => taps([Key::Shift, Key::Backspace]),
        PcKey::Named("Space") => vec![Event::Char(' ')],
        PcKey::Named(n) => match named(n) {
            // Shift+arrows: Shift, then the arrow (a selection, in a text entry).
            Some(k @ (Key::Left | Key::Right | Key::Up | Key::Down)) if shift_held => taps([Key::Shift, k]),
            k => taps(k),
        },
        PcKey::Character(s) => {
            if ctrl_held {
                let c = s.chars().next();
                // Ctrl+1..6: soft key 1..6 (the G2 way is Shift, Menu, then its number; but
                // Shift+Menu pastes when there is something to paste).
                if let Some(d @ '1'..='6') = c {
                    return vec![Event::Softkey(d as u8 - b'1')];
                }
                return taps(c.map(ctrl).unwrap_or_default());
            }
            // Characters no G2 key types are dropped.
            let t = text.unwrap_or(s);
            t.chars().filter(|&c| !Key::for_char(c).is_empty()).map(Event::Char).collect()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ch(s: &str) -> PcKey<'_> {
        PcKey::Character(s)
    }

    fn nk(s: &str) -> PcKey<'_> {
        PcKey::Named(s)
    }

    #[test]
    fn characters_not_positions() {
        // On AZERTY the key left of Z types "a": what matters is the character.
        for c in ["a", "A", "7", "(", "=", "<", " "] {
            assert_eq!(translate(ch(c), Some(c), false, false), [Event::Char(c.chars().next().unwrap())]);
        }
        assert_eq!(translate(ch("é"), Some("é"), false, false), [], "no G2 key: dropped");
        assert_eq!(translate(ch("q"), None, false, false), [Event::Char('q')], "no text: the key's own");
    }

    #[test]
    fn named_and_ctrl_keys() {
        assert_eq!(translate(nk("ArrowLeft"), None, false, false), taps([Key::Left]));
        assert_eq!(translate(nk("Tab"), None, false, false), taps([Key::Shift]));
        // PC modifiers are taps, down and up at once: a PC key never leaves Shift or Alpha held
        // down for the keys after it (prisme_ui::held); letters come as characters anyway.
        assert_eq!(
            translate(nk("Alt"), None, false, false),
            [Event::Key { key: Key::Alpha, pressed: true }, Event::Key { key: Key::Alpha, pressed: false }]
        );
        assert_eq!(translate(nk("F12"), None, false, false), taps([Key::On]));
        assert_eq!(translate(nk("Delete"), None, false, false), taps([Key::Shift, Key::Backspace]));
        assert_eq!(translate(nk("Space"), None, false, false), [Event::Char(' ')]);
        assert_eq!(translate(nk("Shift"), None, false, true), [], "a modifier alone: nothing");
        assert_eq!(translate(nk("Dead"), None, false, false), []);
        assert_eq!(translate(ch("s"), Some("\u{13}"), true, false), taps([Key::Sin]));
        assert_eq!(translate(ch("k"), None, true, false), taps([Key::Xttn]));
        assert_eq!(translate(ch("o"), None, true, false), taps([Key::Cos]));
        assert_eq!(translate(ch("1"), None, true, false), [Event::Softkey(0)]);
        assert_eq!(translate(ch("6"), Some("6"), true, false), [Event::Softkey(5)]);
        // The clipboard: Ctrl+X, C, V; Shift+arrows select.
        assert_eq!(translate(ch("x"), None, true, false), taps([Key::Shift, Key::Help]));
        assert_eq!(translate(ch("C"), None, true, false), taps([Key::Shift, Key::View]));
        assert_eq!(translate(ch("v"), None, true, false), taps([Key::Shift, Key::Menu]));
        assert_eq!(translate(nk("ArrowLeft"), None, false, true), taps([Key::Shift, Key::Left]));
        assert_eq!(translate(nk("ArrowUp"), None, false, true), taps([Key::Shift, Key::Up]));
        assert_eq!(translate(nk("Enter"), None, false, true), taps([Key::Enter]));
        assert_eq!(translate(ch("7"), None, true, false), [], "no seventh soft key");
    }

    #[test]
    fn every_function_key_is_a_g2_key() {
        let all: Vec<Key> = (1..=12).filter_map(|i| named(&format!("F{i}"))).collect();
        assert_eq!(all.len(), 12);
        let mut dedup = all.clone();
        dedup.sort();
        dedup.dedup();
        assert_eq!(dedup.len(), 12, "two F keys on one G2 key");
    }

    #[test]
    fn every_letter_and_digit_types_something() {
        for c in ('a'..='z').chain('A'..='Z').chain('0'..='9') {
            assert!(!Key::for_char(c).is_empty(), "{c}");
        }
        assert_eq!(Key::for_char('é'), [] as [Key; 0], "no G2 key: ignored, not mistyped");
    }
}
