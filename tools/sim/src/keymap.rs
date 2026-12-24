//! PC keyboard → G2 keys, by **character** (what your layout types), not physical position, so
//! AZERTY, QWERTZ and others work. Letters are typed the G2 way: a small letter is Shift, Alpha,
//! key; a capital is Alpha, key — what you practise here works on the calculator.

use prisme_hal::Key;
use winit::keyboard::{Key as WKey, NamedKey};

/// The G2 keys to tap for a typed character.
pub fn for_char(c: char) -> Vec<Key> {
    let one = |k| vec![k];
    match c {
        '0' => one(Key::D0),
        '1' => one(Key::D1),
        '2' => one(Key::D2),
        '3' => one(Key::D3),
        '4' => one(Key::D4),
        '5' => one(Key::D5),
        '6' => one(Key::D6),
        '7' => one(Key::D7),
        '8' => one(Key::D8),
        '9' => one(Key::D9),
        '.' => one(Key::Dot),
        ',' => one(Key::Comma),
        ' ' => one(Key::Space),
        '+' => one(Key::Plus),
        '-' => one(Key::Minus),
        '*' => one(Key::Multiply),
        '/' => one(Key::Divide),
        '^' => one(Key::Pow),
        '(' => one(Key::Paren),
        '[' => vec![Key::Shift, Key::Paren],
        // The bracket key types "()": ")" steps over the closing bracket.
        ')' | ']' => one(Key::Right),
        '=' => vec![Key::Shift, Key::Dot],
        '<' => vec![Key::Shift, Key::D4],
        '>' => vec![Key::Shift, Key::D5],
        c if c.is_ascii_lowercase() => vec![Key::Shift, Key::Alpha, Key::for_alpha(c).expect("letter")],
        c if c.is_ascii_uppercase() => vec![Key::Alpha, Key::for_alpha(c).expect("letter")],
        // Other Alpha legends: # : " _ ;
        c => match Key::for_alpha(c) {
            Some(k) => vec![Key::Alpha, k],
            None => vec![],
        },
    }
}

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

/// Ctrl+letter: the G2's function keys.
fn ctrl(c: char) -> Option<Key> {
    Some(match c.to_ascii_lowercase() {
        's' => Key::Sin,
        'c' => Key::Cos,
        't' => Key::Tan,
        'l' => Key::Ln,
        'g' => Key::Log,
        'p' => Key::Pow,
        'q' => Key::Square,
        'n' => Key::Neg,
        'e' => Key::Eex,
        'x' => Key::Xttn,
        'a' => Key::AbC,
        _ => return None,
    })
}

/// G2 keys for one PC key press.
pub fn translate(key: &WKey, text: Option<&str>, ctrl_held: bool) -> Vec<Key> {
    match key {
        WKey::Named(NamedKey::Delete) => vec![Key::Shift, Key::Backspace],
        WKey::Named(NamedKey::Space) => vec![Key::Space],
        WKey::Named(n) => named(*n).into_iter().collect(),
        WKey::Character(s) => {
            if ctrl_held {
                let c = s.chars().next();
                // Ctrl+1..6: soft key 1..6, the G2 way (Shift, Menu, then its number).
                if let Some(d @ '1'..='6') = c {
                    return vec![Key::Shift, Key::Menu, for_char(d)[0]];
                }
                return c.and_then(ctrl).into_iter().collect();
            }
            // Prefer the text the layout produced (handles Shift, AltGr, dead keys).
            let t = text.unwrap_or(s.as_str());
            t.chars().flat_map(for_char).collect()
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
        assert_eq!(translate(&ch("a"), Some("a"), false), [Key::Shift, Key::Alpha, Key::Vars]);
        assert_eq!(translate(&ch("A"), Some("A"), false), [Key::Alpha, Key::Vars]);
        assert_eq!(translate(&ch("7"), Some("7"), false), [Key::D7]);
        assert_eq!(translate(&ch("("), Some("("), false), [Key::Paren]);
        assert_eq!(translate(&ch("="), Some("="), false), [Key::Shift, Key::Dot]);
        assert_eq!(translate(&ch("<"), Some("<"), false), [Key::Shift, Key::D4]);
    }

    #[test]
    fn named_and_ctrl_keys() {
        assert_eq!(translate(&WKey::Named(NamedKey::ArrowLeft), None, false), [Key::Left]);
        assert_eq!(translate(&WKey::Named(NamedKey::Tab), None, false), [Key::Shift]);
        assert_eq!(translate(&WKey::Named(NamedKey::F12), None, false), [Key::On]);
        assert_eq!(translate(&WKey::Named(NamedKey::Delete), None, false), [Key::Shift, Key::Backspace]);
        assert_eq!(translate(&ch("s"), Some("\u{13}"), true), [Key::Sin]);
        assert_eq!(translate(&ch("x"), None, true), [Key::Xttn]);
        assert_eq!(translate(&ch("1"), None, true), [Key::Shift, Key::Menu, Key::D1]);
        assert_eq!(translate(&ch("6"), Some("6"), true), [Key::Shift, Key::Menu, Key::D6]);
        assert_eq!(translate(&ch("7"), None, true), [] as [Key; 0], "no seventh soft key");
    }

    #[test]
    fn every_letter_and_digit_types_something() {
        for c in ('a'..='z').chain('A'..='Z').chain('0'..='9') {
            assert!(!for_char(c).is_empty(), "{c}");
        }
        assert_eq!(for_char('é'), [] as [Key; 0], "no G2 key: ignored, not mistyped");
    }
}
