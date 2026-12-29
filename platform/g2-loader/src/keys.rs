//! The key held at power-on or RESET, and what it chooses (install-design §8.2, phase 4a).
//!
//! The keypad is an 8×8 matrix on the i.MX KPP (rows 1..7, columns 0..7 on the G2). A scan
//! gives, per column, the bit mask of the rows whose key is down (Linux `imx_keypad`'s
//! `matrix_volatile_state`). Positions of the digit keys, from the Pr1sme device tree's keymap
//! (zephray's positions; five other keys of that map confirmed with `evtest` on the owner's
//! unit, HARDWARE.md §0; these three to be confirmed by `tools/g2/facts`):
//!
//! | Key | Row | Column |
//! |---|---|---|
//! | 1 | 5 | 5 |
//! | 2 | 6 | 7 |
//! | 3 | 6 | 6 |
//! | 4 | 6 | 5 |
//! | 5 | 6 | 4 |
//!
//! The decision ([`decide`]), conservative: **HP unless exactly one of the digit keys 1..5 is
//! down alone**.
//!
//! | Held | Choice |
//! |---|---|
//! | nothing | [`Choice::Hp`] at once |
//! | `1` alone | [`Choice::HpAfterRelease`]: HP once the key is up (HP's bootloader never sees it) |
//! | `2` alone | [`Choice::Usb`]: the ROM's USB loading mode (Pr1sme from the computer) |
//! | `3` alone | [`Choice::Menu`]: the boot menu (phase 4b, [`crate::menu`]) |
//! | `4` alone | [`Choice::Facts`]: the ROM's GPMI set-up recorded in the breadcrumb's registers, then the USB loading mode (install-design §9.5) |
//! | `5` alone | [`Choice::DryRun`]: HP's start up to the jump (configuration, self-test, DBBT, HP's image loaded), then the USB loading mode instead of the jump (install-design §9.6) |
//! | any other key or keys (HP's own power-on combinations: Symb, C+F+O...) | [`Choice::Hp`] at once, the keys still down for HP |
//! | more than one key | [`Choice::Hp`] at once (a misread matrix never leaves HP) |

/// A matrix position.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Key {
    pub row: u8,
    pub col: u8,
}

/// The digit 1.
pub const KEY_1: Key = Key { row: 5, col: 5 };
/// The digit 2.
pub const KEY_2: Key = Key { row: 6, col: 7 };
/// The digit 3.
pub const KEY_3: Key = Key { row: 6, col: 6 };

/// The digit 4 (the menu's fourth entry; at RESET: the GPMI facts).
pub const KEY_4: Key = Key { row: 6, col: 5 };
/// The digit 5 (at RESET: the dry run of HP's start). `MATRIX_KEY(6, 4, KEY_KP5)` in the G2's
/// device tree (`tools/image/external/board/g2/linux/imx6ull-hp-prime-g2.dts`), as 2..4 (row 6,
/// columns 7..5) are there.
pub const KEY_5: Key = Key { row: 6, col: 4 };
/// Up, Down, Enter (the menu; positions from the same keymap: `MATRIX_KEY(5, 4, KEY_UP)`,
/// `MATRIX_KEY(4, 5, KEY_DOWN)`, `MATRIX_KEY(7, 0, KEY_ENTER)`).
pub const KEY_UP: Key = Key { row: 5, col: 4 };
pub const KEY_DOWN: Key = Key { row: 4, col: 5 };
pub const KEY_ENTER: Key = Key { row: 7, col: 0 };

/// Rows the G2 uses (ROW1..ROW7): the mask of a column's state.
pub const ROWS: u8 = 0xfe;
/// Columns the G2 uses (COL0..COL7).
pub const COLS: u8 = 0xff;

/// What the loader does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
/// The values are the breadcrumb's choice codes (word 1 bits 7..0; 6 is the menu by the
/// `--menu-on-reset` rule, which [`decide`] does not make).
#[repr(u32)]
pub enum Choice {
    Hp = 1,
    HpAfterRelease = 2,
    Usb = 3,
    Menu = 4,
    /// 4 alone: record the ROM's GPMI set-up, then the USB loading mode.
    Facts = 7,
    /// 5 alone: HP's start without the jump, then the USB loading mode (the breadcrumb says how
    /// far it got).
    DryRun = 8,
}

/// One scan: per column, the rows down.
pub type Matrix = [u8; 8];

/// `key` is down in `m`.
pub fn down(m: &Matrix, key: Key) -> bool {
    m[key.col as usize] & (1 << key.row) != 0
}

/// Keys down in `m` (rows the G2 uses only).
pub fn count(m: &Matrix) -> u32 {
    m.iter().map(|c| (c & ROWS).count_ones()).sum()
}

/// The decision (module docs).
pub fn decide(m: &Matrix) -> Choice {
    if count(m) != 1 {
        return Choice::Hp;
    }
    if down(m, KEY_2) {
        Choice::Usb
    } else if down(m, KEY_3) {
        Choice::Menu
    } else if down(m, KEY_1) {
        Choice::HpAfterRelease
    } else if down(m, KEY_4) {
        Choice::Facts
    } else if down(m, KEY_5) {
        Choice::DryRun
    } else {
        Choice::Hp
    }
}

/// Scans needed in a row, identical, before a scan is believed.
pub const STABLE_SCANS: u32 = 3;

/// Debounce: feed scans; [`Debounce::push`] returns the matrix once [`STABLE_SCANS`] identical
/// scans came in a row.
#[derive(Debug, Default, Clone, Copy)]
pub struct Debounce {
    last: Matrix,
    same: u32,
}

impl Debounce {
    pub fn push(&mut self, m: Matrix) -> Option<Matrix> {
        if m == self.last {
            self.same += 1;
        } else {
            self.last = m;
            self.same = 1;
        }
        (self.same >= STABLE_SCANS).then_some(m)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with(keys: &[Key]) -> Matrix {
        let mut m = [0u8; 8];
        for k in keys {
            m[k.col as usize] |= 1 << k.row;
        }
        m
    }

    #[test]
    fn the_mapping() {
        assert_eq!(decide(&with(&[])), Choice::Hp);
        assert_eq!(decide(&with(&[KEY_1])), Choice::HpAfterRelease);
        assert_eq!(decide(&with(&[KEY_2])), Choice::Usb);
        assert_eq!(decide(&with(&[KEY_3])), Choice::Menu);
        assert_eq!(decide(&with(&[KEY_4])), Choice::Facts);
        assert_eq!(decide(&with(&[KEY_5])), Choice::DryRun);
        assert_eq!(decide(&with(&[KEY_4, KEY_5])), Choice::Hp);
        // 4 and 5 are row 6 as 2 and 3 are, columns 5 and 4.
        assert_eq!((KEY_4.row, KEY_4.col, KEY_5.row, KEY_5.col), (6, 5, 6, 4));
        // The breadcrumb's choice codes (crumbs.py's CHOICES).
        let codes = [Choice::Hp, Choice::HpAfterRelease, Choice::Usb, Choice::Menu, Choice::Facts, Choice::DryRun];
        assert_eq!(codes.map(|c| c as u32), [1, 2, 3, 4, 7, 8]);
        // Symb (row 4, column 2) alone: HP at once, the key still down for HP's recovery.
        assert_eq!(decide(&with(&[Key { row: 4, col: 2 }])), Choice::Hp);
        // Two keys, even 2 among them: HP.
        assert_eq!(decide(&with(&[KEY_2, KEY_3])), Choice::Hp);
        assert_eq!(decide(&with(&[KEY_2, Key { row: 1, col: 1 }])), Choice::Hp);
        // A matrix read as all down (a controller not answering): HP.
        assert_eq!(decide(&[0xff; 8]), Choice::Hp);
        // Row 0 is not wired on the G2: ignored.
        assert_eq!(decide(&[0x01; 8]), Choice::Hp);
        let mut m = with(&[KEY_2]);
        m[0] |= 1;
        assert_eq!(decide(&m), Choice::Usb);
    }

    #[test]
    fn debounce_needs_three_identical_scans() {
        let mut d = Debounce::default();
        let a = with(&[KEY_2]);
        assert_eq!(d.push(a), None);
        assert_eq!(d.push(a), None);
        assert_eq!(d.push([0; 8]), None);
        assert_eq!(d.push(a), None);
        assert_eq!(d.push(a), None);
        assert_eq!(d.push(a), Some(a));
    }
}
