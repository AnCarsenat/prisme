//! How menu lines are numbered and picked, the same in every menu: 1 to 9, then 0, then A to
//! Z (36 lines). A digit picks its line; a letter key picks its line directly when it is not a
//! digit key (A to P, T, X), and Alpha then any key reaches every letter (Q to Z sit on digit
//! keys on the G2).

use prisme_hal::Key;

/// The key shown in front of line `i` (0-based): '1'..'9', '0', 'A'..'Z'.
pub fn label(i: usize) -> Option<char> {
    match i {
        0..=8 => Some((b'1' + i as u8) as char),
        9 => Some('0'),
        10..=35 => Some((b'A' + (i - 10) as u8) as char),
        _ => None,
    }
}

/// The line a label picks.
fn line_of(c: char) -> Option<usize> {
    match c {
        '1'..='9' => Some(c as usize - '1' as usize),
        '0' => Some(9),
        'A'..='Z' => Some(10 + (c as usize - 'A' as usize)),
        _ => None,
    }
}

/// The line a key picks in a short menu without Alpha (a digit, or a letter key that is not a
/// digit key).
pub fn pick(key: Key) -> Option<usize> {
    match MenuKeys::default().key(key) {
        MenuKey::Pick(i) => Some(i),
        _ => None,
    }
}

/// What a key means in a menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuKey {
    /// Not a picking key: the menu handles it (arrows, Enter, Esc...).
    NotMine,
    /// Alpha pressed: the next key is a letter.
    Alpha,
    /// The line with this label was picked (the caller checks it exists).
    Pick(usize),
}

/// Alpha pending, per menu.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MenuKeys {
    alpha: bool,
}

impl MenuKeys {
    pub fn key(&mut self, key: Key) -> MenuKey {
        if key == Key::Alpha {
            self.alpha = !self.alpha;
            return MenuKey::Alpha;
        }
        if core::mem::take(&mut self.alpha) {
            return match key.alpha().filter(char::is_ascii_uppercase).and_then(line_of) {
                Some(i) => MenuKey::Pick(i),
                None => MenuKey::NotMine,
            };
        }
        if let Some(d) = key.digit() {
            return MenuKey::Pick(line_of((b'0' + d) as char).unwrap_or(0));
        }
        match key.alpha().filter(char::is_ascii_uppercase).and_then(line_of) {
            Some(i) => MenuKey::Pick(i),
            None => MenuKey::NotMine,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_and_picks() {
        assert_eq!(
            (label(0), label(8), label(9), label(10), label(35), label(36)),
            (Some('1'), Some('9'), Some('0'), Some('A'), Some('Z'), None)
        );
        let mut m = MenuKeys::default();
        assert_eq!(m.key(Key::D1), MenuKey::Pick(0));
        assert_eq!(m.key(Key::D0), MenuKey::Pick(9), "0 is the 10th line");
        assert_eq!(m.key(Key::Vars), MenuKey::Pick(10), "A, directly");
        assert_eq!(m.key(Key::Divide), MenuKey::Pick(10 + 19), "T, directly");
        assert_eq!(m.key(Key::Alpha), MenuKey::Alpha);
        assert_eq!(m.key(Key::D7), MenuKey::Pick(10 + 16), "Alpha 7 is Q");
        assert_eq!(m.key(Key::Up), MenuKey::NotMine);
        assert_eq!(m.key(Key::Enter), MenuKey::NotMine);
    }
}
