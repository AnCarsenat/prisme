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
    fn digits() {
        assert_eq!(Key::D7.digit(), Some(7));
        assert_eq!(Key::D0.digit(), Some(0));
        assert_eq!(Key::Plus.digit(), None);
    }
}
