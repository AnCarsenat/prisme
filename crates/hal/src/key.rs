use alloc::vec;
use alloc::vec::Vec;

/// A physical key of the HP Prime G2 keyboard.
///
/// The discriminant is the key's code in HP's own numbering (what PPL's `GETKEY`/`WAIT(-1)`
/// return), row by row from the top-left. It is a stable, documented numbering the community
/// already uses. How it maps to the keyboard matrix lines is a platform detail (`platform/`),
/// to confirm on hardware.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[repr(u8)]
pub enum Key {
    Apps = 0,
    Symb = 1,
    Up = 2,
    Help = 3,
    Esc = 4,
    Home = 5,
    Plot = 6,
    Left = 7,
    Right = 8,
    View = 9,
    Cas = 10,
    Num = 11,
    Down = 12,
    Menu = 13,
    Vars = 14,
    Toolbox = 15,
    Template = 16,
    Xttn = 17,
    AbC = 18,
    Backspace = 19,
    Pow = 20,
    Sin = 21,
    Cos = 22,
    Tan = 23,
    Ln = 24,
    Log = 25,
    Square = 26,
    Neg = 27,
    Paren = 28,
    Comma = 29,
    Enter = 30,
    Eex = 31,
    D7 = 32,
    D8 = 33,
    D9 = 34,
    Divide = 35,
    Alpha = 36,
    D4 = 37,
    D5 = 38,
    D6 = 39,
    Multiply = 40,
    Shift = 41,
    D1 = 42,
    D2 = 43,
    D3 = 44,
    Minus = 45,
    On = 46,
    D0 = 47,
    Dot = 48,
    Space = 49,
    Plus = 50,
}

impl Key {
    /// Every key, in code order.
    pub const ALL: [Key; 51] = [
        Key::Apps,
        Key::Symb,
        Key::Up,
        Key::Help,
        Key::Esc,
        Key::Home,
        Key::Plot,
        Key::Left,
        Key::Right,
        Key::View,
        Key::Cas,
        Key::Num,
        Key::Down,
        Key::Menu,
        Key::Vars,
        Key::Toolbox,
        Key::Template,
        Key::Xttn,
        Key::AbC,
        Key::Backspace,
        Key::Pow,
        Key::Sin,
        Key::Cos,
        Key::Tan,
        Key::Ln,
        Key::Log,
        Key::Square,
        Key::Neg,
        Key::Paren,
        Key::Comma,
        Key::Enter,
        Key::Eex,
        Key::D7,
        Key::D8,
        Key::D9,
        Key::Divide,
        Key::Alpha,
        Key::D4,
        Key::D5,
        Key::D6,
        Key::Multiply,
        Key::Shift,
        Key::D1,
        Key::D2,
        Key::D3,
        Key::Minus,
        Key::On,
        Key::D0,
        Key::Dot,
        Key::Space,
        Key::Plus,
    ];

    /// HP's key code (0..=50).
    pub const fn code(self) -> u8 {
        self as u8
    }

    /// Key for an HP key code.
    pub fn from_code(code: u8) -> Option<Key> {
        Key::ALL.get(code as usize).copied()
    }

    /// The capital letter (or symbol) printed for Alpha on this key, as on the G2 keyboard.
    pub const fn alpha(self) -> Option<char> {
        Some(match self {
            Key::Vars => 'A',
            Key::Toolbox => 'B',
            Key::Template => 'C',
            Key::Xttn => 'D',
            Key::AbC => 'E',
            Key::Pow => 'F',
            Key::Sin => 'G',
            Key::Cos => 'H',
            Key::Tan => 'I',
            Key::Ln => 'J',
            Key::Log => 'K',
            Key::Square => 'L',
            Key::Neg => 'M',
            Key::Paren => 'N',
            Key::Comma => 'O',
            Key::Eex => 'P',
            Key::D7 => 'Q',
            Key::D8 => 'R',
            Key::D9 => 'S',
            Key::Divide => 'T',
            Key::D4 => 'U',
            Key::D5 => 'V',
            Key::D6 => 'W',
            Key::Multiply => 'X',
            Key::D1 => 'Y',
            Key::D2 => 'Z',
            Key::D3 => '#',
            Key::Minus => ':',
            Key::D0 => '"',
            Key::Dot => '_',
            Key::Space => ' ',
            Key::Plus => ';',
            _ => return None,
        })
    }

    /// The key whose Alpha legend is `c` (case-insensitive). Inverse of [`Key::alpha`].
    pub fn for_alpha(c: char) -> Option<Key> {
        let up = c.to_ascii_uppercase();
        Key::ALL.iter().copied().find(|k| k.alpha() == Some(up))
    }

    /// The digit this key types, for number entry.
    pub const fn digit(self) -> Option<u8> {
        Some(match self {
            Key::D0 => 0,
            Key::D1 => 1,
            Key::D2 => 2,
            Key::D3 => 3,
            Key::D4 => 4,
            Key::D5 => 5,
            Key::D6 => 6,
            Key::D7 => 7,
            Key::D8 => 8,
            Key::D9 => 9,
            _ => return None,
        })
    }

    /// The G2 keys to tap to type `c`, the way a user would on the calculator: a small letter
    /// is Alpha, key; a capital is Shift, Alpha, key (NumWorks' order). Empty when no G2 key types it. Used by
    /// backends whose keyboard produces characters (the simulator, a PC keyboard on the device).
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
            c if c.is_ascii_lowercase() => vec![Key::Alpha, Key::for_alpha(c).expect("letter")],
            c if c.is_ascii_uppercase() => vec![Key::Shift, Key::Alpha, Key::for_alpha(c).expect("letter")],
            // Other Alpha legends: # : " _ ;
            c => match Key::for_alpha(c) {
                Some(k) => vec![Key::Alpha, k],
                None => vec![],
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_round_trip_and_match_position() {
        for (i, k) in Key::ALL.iter().enumerate() {
            assert_eq!(k.code() as usize, i, "{k:?} out of order");
            assert_eq!(Key::from_code(k.code()), Some(*k));
        }
        assert_eq!(Key::from_code(51), None);
    }

    #[test]
    fn alpha_legends_cover_the_alphabet_once() {
        for c in 'A'..='Z' {
            let k = Key::for_alpha(c).unwrap_or_else(|| panic!("no key for {c}"));
            assert_eq!(k.alpha(), Some(c));
            assert_eq!(Key::for_alpha(c.to_ascii_lowercase()), Some(k));
        }
        assert_eq!(Key::Sin.alpha(), Some('G'));
        assert_eq!(Key::Enter.alpha(), None);
    }

    #[test]
    fn typing_characters() {
        for c in '0'..='9' {
            assert_eq!(Key::for_char(c)[0].digit(), c.to_digit(10).map(|d| d as u8));
        }
        assert_eq!(Key::for_char('a'), [Key::Alpha, Key::Vars]);
        assert_eq!(Key::for_char('A'), [Key::Shift, Key::Alpha, Key::Vars]);
        assert_eq!(Key::for_char('='), [Key::Shift, Key::Dot]);
        assert_eq!(Key::for_char(';'), [Key::Alpha, Key::Plus]);
        assert!(Key::for_char('é').is_empty());
    }

    #[test]
    fn digits() {
        assert_eq!(Key::D7.digit(), Some(7));
        assert_eq!(Key::D0.digit(), Some(0));
        assert_eq!(Key::Plus.digit(), None);
    }
}
