//! Linux key codes → G2 keys. **The one place the device keymap lives.**
//!
//! Two kinds of keyboards reach Pr1sme on Linux:
//!
//! - **The G2 keypad.** The i.MX keypad controller (`imx-keypad`), whose device-tree
//!   `linux,keymap` sends the codes of [`G2_KEYPAD`], one per key; and On, not in the matrix:
//!   `KEY_POWER` from a separate device, the SNVS ON/OFF button (`snvs-pwrkey`). Presses and
//!   releases are passed through as they come, so held keys (Python's `iskeydown`) work.
//! - **A PC keyboard** (QEMU, USB): any device that has the letter keys. It is read like the
//!   simulator reads one (`tools/sim/src/keymap.rs`): what the key types — on a US layout,
//!   since evdev reports positions — becomes the G2 keys that type it ([`Key::for_char`]),
//!   Ctrl+letter is a function key, Ctrl+X, C, V cut, copy and paste (Shift and Help, View,
//!   Menu), Ctrl+1..6 a soft key ([`Event::Softkey`]), and the keys without a character
//!   (arrows, F1–F12, Esc…) map as in [`G2_KEYPAD`], Shift+arrows with Shift (they select).
//!   Each press becomes taps (press, release) of G2 keys.
//!
//! The G2 codes were chosen so that every one also means the same thing on a PC keyboard:
//! F1–F12 are the simulator's function keys, F13–F23 (absent from PC keyboards) the G2's
//! maths keys, the numeric keypad its digits and operators.

use alloc::vec;
use alloc::vec::Vec;

use prisme_hal::{Event, Key};

/// Linux input event codes used here (`include/uapi/linux/input-event-codes.h`).
#[allow(missing_docs)]
pub mod code {
    pub const KEY_ESC: u16 = 1;
    pub const KEY_1: u16 = 2;
    pub const KEY_2: u16 = 3;
    pub const KEY_3: u16 = 4;
    pub const KEY_4: u16 = 5;
    pub const KEY_5: u16 = 6;
    pub const KEY_6: u16 = 7;
    pub const KEY_7: u16 = 8;
    pub const KEY_8: u16 = 9;
    pub const KEY_9: u16 = 10;
    pub const KEY_0: u16 = 11;
    pub const KEY_MINUS: u16 = 12;
    pub const KEY_EQUAL: u16 = 13;
    pub const KEY_BACKSPACE: u16 = 14;
    pub const KEY_TAB: u16 = 15;
    pub const KEY_Q: u16 = 16;
    pub const KEY_W: u16 = 17;
    pub const KEY_E: u16 = 18;
    pub const KEY_R: u16 = 19;
    pub const KEY_T: u16 = 20;
    pub const KEY_Y: u16 = 21;
    pub const KEY_U: u16 = 22;
    pub const KEY_I: u16 = 23;
    pub const KEY_O: u16 = 24;
    pub const KEY_P: u16 = 25;
    pub const KEY_LEFTBRACE: u16 = 26;
    pub const KEY_RIGHTBRACE: u16 = 27;
    pub const KEY_ENTER: u16 = 28;
    pub const KEY_LEFTCTRL: u16 = 29;
    pub const KEY_A: u16 = 30;
    pub const KEY_S: u16 = 31;
    pub const KEY_D: u16 = 32;
    pub const KEY_F: u16 = 33;
    pub const KEY_G: u16 = 34;
    pub const KEY_H: u16 = 35;
    pub const KEY_J: u16 = 36;
    pub const KEY_K: u16 = 37;
    pub const KEY_L: u16 = 38;
    pub const KEY_SEMICOLON: u16 = 39;
    pub const KEY_APOSTROPHE: u16 = 40;
    pub const KEY_GRAVE: u16 = 41;
    pub const KEY_LEFTSHIFT: u16 = 42;
    pub const KEY_BACKSLASH: u16 = 43;
    pub const KEY_Z: u16 = 44;
    pub const KEY_X: u16 = 45;
    pub const KEY_C: u16 = 46;
    pub const KEY_V: u16 = 47;
    pub const KEY_B: u16 = 48;
    pub const KEY_N: u16 = 49;
    pub const KEY_M: u16 = 50;
    pub const KEY_COMMA: u16 = 51;
    pub const KEY_DOT: u16 = 52;
    pub const KEY_SLASH: u16 = 53;
    pub const KEY_RIGHTSHIFT: u16 = 54;
    pub const KEY_KPASTERISK: u16 = 55;
    pub const KEY_LEFTALT: u16 = 56;
    pub const KEY_SPACE: u16 = 57;
    pub const KEY_F1: u16 = 59;
    pub const KEY_F2: u16 = 60;
    pub const KEY_F3: u16 = 61;
    pub const KEY_F4: u16 = 62;
    pub const KEY_F5: u16 = 63;
    pub const KEY_F6: u16 = 64;
    pub const KEY_F7: u16 = 65;
    pub const KEY_F8: u16 = 66;
    pub const KEY_F9: u16 = 67;
    pub const KEY_F10: u16 = 68;
    pub const KEY_KP7: u16 = 71;
    pub const KEY_KP8: u16 = 72;
    pub const KEY_KP9: u16 = 73;
    pub const KEY_KPMINUS: u16 = 74;
    pub const KEY_KP4: u16 = 75;
    pub const KEY_KP5: u16 = 76;
    pub const KEY_KP6: u16 = 77;
    pub const KEY_KPPLUS: u16 = 78;
    pub const KEY_KP1: u16 = 79;
    pub const KEY_KP2: u16 = 80;
    pub const KEY_KP3: u16 = 81;
    pub const KEY_KP0: u16 = 82;
    pub const KEY_KPDOT: u16 = 83;
    pub const KEY_F11: u16 = 87;
    pub const KEY_F12: u16 = 88;
    pub const KEY_KPENTER: u16 = 96;
    pub const KEY_RIGHTCTRL: u16 = 97;
    pub const KEY_KPSLASH: u16 = 98;
    pub const KEY_RIGHTALT: u16 = 100;
    pub const KEY_HOME: u16 = 102;
    pub const KEY_UP: u16 = 103;
    pub const KEY_LEFT: u16 = 105;
    pub const KEY_RIGHT: u16 = 106;
    pub const KEY_DOWN: u16 = 108;
    pub const KEY_DELETE: u16 = 111;
    pub const KEY_POWER: u16 = 116;
    pub const KEY_PAUSE: u16 = 119;
    pub const KEY_KPCOMMA: u16 = 121;
    pub const KEY_HELP: u16 = 138;
    pub const KEY_MENU: u16 = 139;
    pub const KEY_KPLEFTPAREN: u16 = 179;
    pub const KEY_F13: u16 = 183;
    pub const KEY_F14: u16 = 184;
    pub const KEY_F15: u16 = 185;
    pub const KEY_F16: u16 = 186;
    pub const KEY_F17: u16 = 187;
    pub const KEY_F18: u16 = 188;
    pub const KEY_F19: u16 = 189;
    pub const KEY_F20: u16 = 190;
    pub const KEY_F21: u16 = 191;
    pub const KEY_F22: u16 = 192;
    pub const KEY_F23: u16 = 193;
    pub const BTN_LEFT: u16 = 0x110;
    pub const BTN_TOUCH: u16 = 0x14a;
    /// Highest key code (`KEY_MAX`).
    pub const KEY_MAX: u16 = 0x2ff;
}

use code::*;

/// The G2 keypad: the Linux code each G2 key must send, in HP key-code order. This is the
/// `linux,keymap` contract for the device tree (`MATRIX_KEY(row, col, code)` with these codes;
/// rows and columns come from the board, `platform/`).
pub const G2_KEYPAD: [(u16, Key); 51] = [
    (KEY_F2, Key::Apps),
    (KEY_F3, Key::Symb),
    (KEY_UP, Key::Up),
    (KEY_F1, Key::Help),
    (KEY_ESC, Key::Esc),
    (KEY_HOME, Key::Home),
    (KEY_F4, Key::Plot),
    (KEY_LEFT, Key::Left),
    (KEY_RIGHT, Key::Right),
    (KEY_F6, Key::View),
    (KEY_F7, Key::Cas),
    (KEY_F5, Key::Num),
    (KEY_DOWN, Key::Down),
    (KEY_F8, Key::Menu),
    (KEY_F9, Key::Vars),
    (KEY_F10, Key::Toolbox),
    (KEY_F11, Key::Template),
    (KEY_F13, Key::Xttn),
    (KEY_F14, Key::AbC),
    (KEY_BACKSPACE, Key::Backspace),
    (KEY_F15, Key::Pow),
    (KEY_F16, Key::Sin),
    (KEY_F17, Key::Cos),
    (KEY_F18, Key::Tan),
    (KEY_F19, Key::Ln),
    (KEY_F20, Key::Log),
    (KEY_F21, Key::Square),
    (KEY_F22, Key::Neg),
    (KEY_KPLEFTPAREN, Key::Paren),
    (KEY_KPCOMMA, Key::Comma),
    (KEY_ENTER, Key::Enter),
    (KEY_F23, Key::Eex),
    (KEY_KP7, Key::D7),
    (KEY_KP8, Key::D8),
    (KEY_KP9, Key::D9),
    (KEY_KPSLASH, Key::Divide),
    (KEY_LEFTALT, Key::Alpha),
    (KEY_KP4, Key::D4),
    (KEY_KP5, Key::D5),
    (KEY_KP6, Key::D6),
    (KEY_KPASTERISK, Key::Multiply),
    (KEY_LEFTSHIFT, Key::Shift),
    (KEY_KP1, Key::D1),
    (KEY_KP2, Key::D2),
    (KEY_KP3, Key::D3),
    (KEY_KPMINUS, Key::Minus),
    (KEY_POWER, Key::On),
    (KEY_KP0, Key::D0),
    (KEY_KPDOT, Key::Dot),
    (KEY_SPACE, Key::Space),
    (KEY_KPPLUS, Key::Plus),
];

/// Further codes accepted from any keyboard, with the same meaning everywhere.
const ALIASES: [(u16, Key); 5] = [
    (KEY_KPENTER, Key::Enter),
    (KEY_HELP, Key::Help),
    (KEY_MENU, Key::Menu),
    (KEY_F12, Key::On),
    (KEY_RIGHTALT, Key::Alpha),
];

/// The G2 key a code stands for, on any keyboard (the G2 table, then the aliases).
pub fn direct(code: u16) -> Option<Key> {
    G2_KEYPAD.iter().chain(ALIASES.iter()).find(|(c, _)| *c == code).map(|(_, k)| *k)
}

/// What a PC key types on a US layout: (plain, with Shift).
fn us_char(code: u16) -> Option<(char, char)> {
    const ROWS: [(u16, &str, &str); 4] = [
        (KEY_1, "1234567890-=", "!@#$%^&*()_+"),
        (KEY_Q, "qwertyuiop[]", "QWERTYUIOP{}"),
        (KEY_A, "asdfghjkl;'`", "ASDFGHJKL:\"~"),
        (KEY_BACKSLASH, "\\zxcvbnm,./", "|ZXCVBNM<>?"),
    ];
    if code == KEY_SPACE {
        return Some((' ', ' '));
    }
    ROWS.iter().find_map(|&(first, plain, shifted)| {
        let i = code.checked_sub(first)? as usize;
        Some((plain.chars().nth(i)?, shifted.chars().nth(i)?))
    })
}

/// Ctrl+letter on a PC keyboard: the G2's function keys, as in the simulator, and the
/// clipboard (x, c, v: Shift and Help, View, Menu: cut, copy, paste).
fn ctrl(c: char) -> Option<Vec<Key>> {
    if let Some(k) = match c {
        'x' => Some(Key::Help),
        'c' => Some(Key::View),
        'v' => Some(Key::Menu),
        _ => None,
    } {
        return Some(vec![Key::Shift, k]);
    }
    Some(vec![match c {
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
        _ => return None,
    }])
}

/// How a keyboard's codes are read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// The G2 keypad (or any keyboard without letter keys): [`G2_KEYPAD`], pass-through.
    Keypad,
    /// A PC keyboard: characters on a US layout, modifiers tracked.
    Pc,
}

impl Kind {
    /// A keyboard with the letter keys is a PC keyboard.
    pub fn detect(has_key: impl Fn(u16) -> bool) -> Kind {
        if has_key(KEY_A) && has_key(KEY_Z) && has_key(KEY_Q) {
            Kind::Pc
        } else {
            Kind::Keypad
        }
    }
}

/// One keyboard's state: turns its key events into G2 key events.
#[derive(Clone, Debug)]
pub struct Keymap {
    kind: Kind,
    shift: bool,
    ctrl: bool,
}

impl Keymap {
    pub fn new(kind: Kind) -> Self {
        Self { kind, shift: false, ctrl: false }
    }

    pub fn kind(&self) -> Kind {
        self.kind
    }

    /// The G2 key events for one evdev key event (`value`: 0 release, 1 press, 2 autorepeat).
    pub fn key(&mut self, code: u16, value: i32) -> Vec<Event> {
        let pressed = value != 0;
        match self.kind {
            Kind::Keypad => match direct(code) {
                // The keypad's autorepeat (imx-keypad sets EV_REP: 250 ms, then every 33 ms)
                // only for keys that mean "again"; a held Shift would toggle on and off, and
                // its next key would come out unshifted (or shifted) at random.
                Some(key) if value == 2 && !repeats(key) => Vec::new(),
                Some(key) => vec![Event::Key { key, pressed }],
                None => Vec::new(),
            },
            Kind::Pc => {
                match code {
                    KEY_LEFTSHIFT | KEY_RIGHTSHIFT => self.shift = pressed,
                    KEY_LEFTCTRL | KEY_RIGHTCTRL => self.ctrl = pressed,
                    _ if pressed => return self.pc_press(code),
                    _ => {}
                }
                Vec::new()
            }
        }
    }

    /// A PC key press: G2 key taps, or the character typed (the host picks the G2 keys for it
    /// from the text entry's Shift and Alpha, so an Alpha lock stays on).
    fn pc_press(&self, code: u16) -> Vec<Event> {
        let taps = |keys: Vec<Key>| keys.into_iter().flat_map(tap).collect();
        match code {
            KEY_TAB => return taps(vec![Key::Shift]),
            KEY_DELETE => return taps(vec![Key::Shift, Key::Backspace]),
            KEY_PAUSE => return taps(vec![Key::On]),
            _ => {}
        }
        if let Some((plain, shifted)) = us_char(code) {
            if self.ctrl {
                // Ctrl+1..6: soft key 1..6, as in the simulator.
                if let Some(d) = plain.to_digit(10).filter(|d| (1..=6).contains(d)) {
                    return vec![Event::Softkey(d as u8 - 1)];
                }
                return taps(ctrl(plain).unwrap_or_default());
            }
            let c = if self.shift { shifted } else { plain };
            return if Key::for_char(c).is_empty() { Vec::new() } else { vec![Event::Char(c)] };
        }
        match direct(code) {
            // Shift+arrows: Shift, then the arrow (a selection, in a text entry).
            Some(k @ (Key::Left | Key::Right | Key::Up | Key::Down)) if self.shift => taps(vec![Key::Shift, k]),
            k => taps(k.into_iter().collect()),
        }
    }
}

/// Whether holding `key` down repeats it (the kernel's autorepeat): the arrows, Backspace and
/// the keys that type something. Not the modifiers (Shift, Alpha: a repeat toggles them), On,
/// Enter (a held Enter would evaluate again and again), a/b c, nor the keys that open a view or
/// a menu (Apps, Home, Symb, Plot, Num, View, Cas, Menu, Vars, Toolbox, Template, Help, Esc).
pub fn repeats(key: Key) -> bool {
    !matches!(
        key,
        Key::Shift
            | Key::Alpha
            | Key::On
            | Key::Enter
            | Key::AbC
            | Key::Apps
            | Key::Home
            | Key::Symb
            | Key::Plot
            | Key::Num
            | Key::View
            | Key::Cas
            | Key::Menu
            | Key::Vars
            | Key::Toolbox
            | Key::Template
            | Key::Help
            | Key::Esc
    )
}

/// A press and a release of `key`.
fn tap(key: Key) -> [Event; 2] {
    [Event::Key { key, pressed: true }, Event::Key { key, pressed: false }]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn taps(keys: &[Key]) -> Vec<Event> {
        keys.iter().copied().flat_map(tap).collect()
    }

    #[test]
    fn g2_keypad_covers_every_key_once_with_distinct_codes() {
        for (i, (_, k)) in G2_KEYPAD.iter().enumerate() {
            assert_eq!(k.code() as usize, i, "{k:?} out of HP order");
        }
        let mut codes: Vec<u16> = G2_KEYPAD.iter().chain(ALIASES.iter()).map(|(c, _)| *c).collect();
        let n = codes.len();
        codes.sort_unstable();
        codes.dedup();
        assert_eq!(codes.len(), n, "a code maps to two keys");
        assert!(codes.iter().all(|&c| c <= KEY_MAX));
    }

    #[test]
    fn keypad_passes_presses_and_releases_through() {
        let mut m = Keymap::new(Kind::Keypad);
        assert_eq!(m.key(KEY_F16, 1), [Event::Key { key: Key::Sin, pressed: true }]);
        assert_eq!(m.key(KEY_F16, 2), [Event::Key { key: Key::Sin, pressed: true }], "autorepeat");
        assert_eq!(m.key(KEY_F16, 0), [Event::Key { key: Key::Sin, pressed: false }]);
        assert_eq!(m.key(KEY_BACKSPACE, 2), [Event::Key { key: Key::Backspace, pressed: true }]);
        assert_eq!(m.key(KEY_RIGHT, 2), [Event::Key { key: Key::Right, pressed: true }]);
        assert_eq!(m.key(KEY_LEFTSHIFT, 1), [Event::Key { key: Key::Shift, pressed: true }]);
        assert_eq!(m.key(KEY_POWER, 1), [Event::Key { key: Key::On, pressed: true }]);
        // The G2's On key is a device of its own (snvs-pwrkey) with KEY_POWER alone: a keypad.
        assert_eq!(Kind::detect(|c| c == KEY_POWER), Kind::Keypad);
        assert_eq!(m.key(KEY_KP0, 1), [Event::Key { key: Key::D0, pressed: true }]);
        assert!(m.key(BTN_TOUCH, 1).is_empty());
    }

    /// Swallowed input: Shift held a little long (past the kernel's 250 ms autorepeat delay)
    /// toggled itself off again, so the next key came out unshifted.
    #[test]
    fn a_held_modifier_does_not_repeat() {
        let mut m = Keymap::new(Kind::Keypad);
        let held: Vec<Event> = [1, 2, 2, 2, 0].iter().flat_map(|&v| m.key(KEY_LEFTSHIFT, v)).collect();
        assert_eq!(
            held,
            [Event::Key { key: Key::Shift, pressed: true }, Event::Key { key: Key::Shift, pressed: false }]
        );
        for code in [KEY_LEFTALT, KEY_POWER, KEY_ENTER, KEY_F2, KEY_HOME, KEY_ESC, KEY_F8, KEY_F14] {
            assert!(m.key(code, 2).is_empty(), "code {code} does not repeat");
        }
        // Typing keys still do, as on HP OS.
        assert_eq!(m.key(KEY_KP7, 2), [Event::Key { key: Key::D7, pressed: true }]);
        let repeating = G2_KEYPAD.iter().filter(|(_, k)| repeats(*k)).count();
        assert_eq!(repeating, 51 - 18);
    }

    /// Alpha held on the keypad while letters are typed (prisme_ui::held): one press, the
    /// letters (repeating), one release: the host needs the release to end the hold.
    #[test]
    fn alpha_held_down_reports_its_release() {
        let mut m = Keymap::new(Kind::Keypad);
        let ev: Vec<Event> =
            [(KEY_LEFTALT, 1), (KEY_LEFTALT, 2), (KEY_KP7, 1), (KEY_KP7, 2), (KEY_KP7, 0), (KEY_LEFTALT, 0)]
                .iter()
                .flat_map(|&(c, v)| m.key(c, v))
                .collect();
        assert_eq!(
            ev,
            [
                Event::Key { key: Key::Alpha, pressed: true },
                Event::Key { key: Key::D7, pressed: true },
                Event::Key { key: Key::D7, pressed: true },
                Event::Key { key: Key::D7, pressed: false },
                Event::Key { key: Key::Alpha, pressed: false },
            ]
        );
    }

    #[test]
    fn pc_keyboard_types_characters_like_the_simulator() {
        let mut m = Keymap::new(Kind::Pc);
        assert_eq!(m.key(KEY_A, 1), [Event::Char('a')], "the host types it from the entry's Alpha");
        assert!(m.key(KEY_A, 0).is_empty(), "a character has no release");
        assert!(m.key(KEY_LEFTSHIFT, 1).is_empty());
        assert_eq!(m.key(KEY_A, 1), [Event::Char('A')], "Shift+a is A");
        assert_eq!(m.key(KEY_9, 1), [Event::Char('(')], "Shift+9 is (");
        assert_eq!(m.key(KEY_EQUAL, 1), [Event::Char('+')], "Shift+= is +");
        assert!(m.key(KEY_LEFTSHIFT, 0).is_empty());
        assert_eq!(m.key(KEY_7, 1), [Event::Char('7')]);
        assert_eq!(m.key(KEY_7, 2), [Event::Char('7')], "held keys repeat");
        assert_eq!(m.key(KEY_EQUAL, 1), [Event::Char('=')]);
        assert_eq!(m.key(KEY_SLASH, 1), [Event::Char('/')]);
        assert_eq!(m.key(KEY_SPACE, 1), [Event::Char(' ')]);
        assert_eq!(m.key(KEY_GRAVE, 1), Vec::new(), "no G2 key types `");
    }

    #[test]
    fn pc_keyboard_named_and_ctrl_keys() {
        let mut m = Keymap::new(Kind::Pc);
        assert_eq!(m.key(KEY_LEFT, 1), taps(&[Key::Left]));
        assert_eq!(m.key(KEY_F12, 1), taps(&[Key::On]));
        assert_eq!(m.key(KEY_F2, 1), taps(&[Key::Apps]));
        assert_eq!(m.key(KEY_TAB, 1), taps(&[Key::Shift]));
        assert_eq!(m.key(KEY_LEFTALT, 1), taps(&[Key::Alpha]));
        assert_eq!(m.key(KEY_DELETE, 1), taps(&[Key::Shift, Key::Backspace]));
        assert_eq!(m.key(KEY_KPENTER, 1), taps(&[Key::Enter]));
        assert!(m.key(KEY_LEFTCTRL, 1).is_empty());
        assert_eq!(m.key(KEY_S, 1), taps(&[Key::Sin]));
        assert_eq!(m.key(KEY_O, 1), taps(&[Key::Cos]));
        assert_eq!(m.key(KEY_K, 1), taps(&[Key::Xttn]));
        assert!(m.key(KEY_Z, 1).is_empty(), "Ctrl+z means nothing");
        assert_eq!(m.key(KEY_1, 1), [Event::Softkey(0)], "soft key 1");
        assert_eq!(m.key(KEY_6, 1), [Event::Softkey(5)]);
        assert!(m.key(KEY_7, 1).is_empty(), "no seventh soft key");
        // The clipboard: cut, copy, paste.
        assert_eq!(m.key(KEY_X, 1), taps(&[Key::Shift, Key::Help]));
        assert_eq!(m.key(KEY_C, 1), taps(&[Key::Shift, Key::View]));
        assert_eq!(m.key(KEY_V, 1), taps(&[Key::Shift, Key::Menu]));
        m.key(KEY_LEFTCTRL, 0);
        // Shift+arrows select: Shift, then the arrow.
        m.key(KEY_LEFTSHIFT, 1);
        assert_eq!(m.key(KEY_LEFT, 1), taps(&[Key::Shift, Key::Left]));
        assert_eq!(m.key(KEY_DOWN, 1), taps(&[Key::Shift, Key::Down]));
        m.key(KEY_LEFTSHIFT, 0);
        assert_eq!(m.key(KEY_LEFT, 1), taps(&[Key::Left]));
        assert_eq!(m.key(KEY_G, 1), [Event::Char('g')], "g (the letter on Sin) without Ctrl");
    }

    #[test]
    fn every_us_letter_and_digit_types_something() {
        let mut m = Keymap::new(Kind::Pc);
        for code in (KEY_1..=KEY_0).chain(KEY_Q..=KEY_P).chain(KEY_A..=KEY_L).chain(KEY_Z..=KEY_M) {
            assert!(!m.key(code, 1).is_empty(), "code {code}");
        }
    }

    #[test]
    fn detecting_pc_keyboards() {
        assert_eq!(Kind::detect(|c| c < 100), Kind::Pc);
        assert_eq!(Kind::detect(|c| G2_KEYPAD.iter().any(|(k, _)| *k == c)), Kind::Keypad);
    }
}
