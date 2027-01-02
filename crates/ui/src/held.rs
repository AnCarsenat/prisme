//! Shift and Alpha **held down**: every key pressed while one is held gets it, not only the
//! first.
//!
//! The text entries only know taps ([`crate::input::modifier_key`]: Alpha is one small letter,
//! Alpha twice a lock...). The host watches the modifier keys go down and up and, while one is
//! held, taps Shift and Alpha for the entry between the other keys so that each gets the same
//! modifiers as the first key did. The rules:
//!
//! - A **hold** starts when Shift or Alpha goes down with no modifier down, and ends when the
//!   last one comes up. Its presses reach the entry as they always did, so the first key is
//!   typed exactly as today (and quick, overlapping typing is unchanged).
//! - Every later key pressed during the hold gets the same modifiers: holding Alpha types small
//!   letters (`abc`), Shift and Alpha capitals, Shift alone each key's Shift function. Held keys
//!   that autorepeat repeat their letter.
//! - A hold **used** (another key pressed while a modifier was down) leaves nothing behind when
//!   it ends: no pending one-shot letter or Shift, and a lock on before it is on again after it
//!   (so releasing Alpha after typing `abc` leaves the state as before the hold).
//! - A hold **not used** (a press and a release with no other key between: a tap) is exactly a
//!   tap, as before: Alpha once is one letter, twice a lock.
//! - In a lock, a modifier held does what its tap does, for as long as it is held: Shift held in
//!   a small-letters lock types capitals; Alpha held (a tap would end the lock) types what the
//!   keys print (digits...). On release the lock is back.
//! - A modifier pressed and released during a used hold (Alpha tapped while Shift is held)
//!   counts for the keys after it, until the hold ends.
//!
//! [`Held`] is the rule itself, with no host: it is given the entry's Shift and Alpha and says
//! which modifier keys to tap.

use alloc::vec::Vec;

use prisme_hal::Key;

use crate::input::{modifier_key, Alpha};

/// The modifiers of a text entry: its Alpha and its Shift.
pub type Mods = (Alpha, bool);

/// One modifier press of a hold.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Press {
    key: Key,
    /// Still down.
    down: bool,
    /// Another key was pressed while it was down.
    used: bool,
}

/// The hold in progress ([module docs](self)).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Held {
    /// The entry's modifiers before the hold's first press; `None` with no hold, or when no text
    /// entry took the keys then (the modifiers are then only tracked, never tapped).
    base: Option<Mods>,
    /// The hold's modifier presses, in order: those held down, and those tapped during it.
    presses: Vec<Press>,
    /// A key other than Shift and Alpha was pressed during the hold.
    used: bool,
}

/// Is `key` Shift or Alpha?
pub fn is_modifier(key: Key) -> bool {
    matches!(key, Key::Shift | Key::Alpha)
}

/// The modifiers after tapping `keys` from `from`.
fn fold(from: Mods, keys: impl IntoIterator<Item = Key>) -> Mods {
    let (mut alpha, mut shift) = from;
    for k in keys {
        modifier_key(k, &mut alpha, &mut shift);
    }
    (alpha, shift)
}

/// The fewest Shift and Alpha taps that take an entry from `from` to `to` (none when it is
/// there already, or cannot get there).
pub fn taps_between(from: Mods, to: Mods) -> Vec<Key> {
    // Breadth first over the ten states; three taps reach any of them.
    let mut paths: Vec<(Mods, Vec<Key>)> = alloc::vec![(from, Vec::new())];
    let mut i = 0;
    while i < paths.len() {
        let (at, path) = paths[i].clone();
        if at == to {
            return path;
        }
        for k in [Key::Alpha, Key::Shift] {
            let next = fold(at, [k]);
            if !paths.iter().any(|(s, _)| *s == next) {
                let mut p = path.clone();
                p.push(k);
                paths.push((next, p));
            }
        }
        i += 1;
    }
    Vec::new()
}

impl Held {
    pub fn new() -> Self {
        Self::default()
    }

    /// A hold is in progress (a modifier is down).
    pub fn active(&self) -> bool {
        self.presses.iter().any(|p| p.down)
    }

    /// Whether `key` (Shift or Alpha) is down.
    pub fn is_down(&self, key: Key) -> bool {
        self.presses.iter().any(|p| p.down && p.key == key)
    }

    /// The text entry the hold was for is gone (another app, the Toolbox...): the modifiers
    /// down are still tracked, but nothing more is tapped for this hold.
    pub fn detach(&mut self) {
        self.base = None;
    }

    /// What every key of the hold gets: the base, then its presses.
    fn armed(&self) -> Option<Mods> {
        Some(fold(self.base?, self.presses.iter().map(|p| p.key)))
    }

    /// Where a used hold leaves the entry: the lock it had before, nothing pending.
    fn after(&self) -> Option<Mods> {
        let (alpha, _) = self.base?;
        Some((if matches!(alpha, Alpha::LowerLock | Alpha::UpperLock) { alpha } else { Alpha::Off }, false))
    }

    /// `key` (Shift or Alpha) went down; `now` is the entry's modifiers (`None`: no text entry
    /// takes the keys). Returns the taps to send **before** the press, which the host then
    /// sends on as usual.
    pub fn press(&mut self, key: Key, now: Option<Mods>) -> Vec<Key> {
        if self.is_down(key) {
            return Vec::new(); // a press again without a release: nothing new
        }
        let mut fix = Vec::new();
        if !self.active() {
            *self = Self { base: now, ..Self::default() };
        } else if self.used {
            // The last key may have used a one-shot: back to what the keys get, so that this
            // press adds to it.
            if let (Some(now), Some(armed)) = (now, self.armed()) {
                fix = taps_between(now, armed);
            }
        }
        self.presses.push(Press { key, down: true, used: false });
        fix
    }

    /// `key` (Shift or Alpha) came up (the host has sent the release on). Returns the taps that
    /// put the entry right: undo a used hold, or nothing after a tap.
    pub fn release(&mut self, key: Key, now: Option<Mods>) -> Vec<Key> {
        let Some(i) = self.presses.iter().position(|p| p.down && p.key == key) else {
            return Vec::new();
        };
        if self.presses[i].used {
            self.presses.remove(i); // a hold undone
        } else {
            self.presses[i].down = false; // a tap: it stays
        }
        let target = if self.active() {
            if !self.used {
                return Vec::new();
            }
            self.armed()
        } else {
            let done = core::mem::take(self);
            if !done.used {
                return Vec::new();
            }
            done.after()
        };
        match (now, target) {
            (Some(now), Some(t)) => taps_between(now, t),
            _ => Vec::new(),
        }
    }

    /// A key other than Shift and Alpha goes down. Returns the taps to send before it so that it
    /// gets the held modifiers.
    pub fn key(&mut self, now: Option<Mods>) -> Vec<Key> {
        if !self.active() {
            return Vec::new();
        }
        let fix = match (now, self.armed()) {
            (Some(now), Some(armed)) => taps_between(now, armed),
            _ => Vec::new(),
        };
        self.used = true;
        for p in self.presses.iter_mut().filter(|p| p.down) {
            p.used = true;
        }
        fix
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::TextInput;

    /// A text entry with the hold rules, as the host runs them: `true` a key down, `false` up.
    struct Keyboard {
        t: TextInput,
        held: Held,
    }

    impl Keyboard {
        fn new() -> Self {
            Self { t: TextInput::new(), held: Held::new() }
        }

        fn mods(&self) -> Option<Mods> {
            Some((self.t.alpha, self.t.shift))
        }

        fn taps(&mut self, keys: Vec<Key>) {
            for k in keys {
                self.t.key(k);
            }
        }

        fn down(&mut self, key: Key) -> &mut Self {
            let fix = if is_modifier(key) { self.held.press(key, self.mods()) } else { self.held.key(self.mods()) };
            self.taps(fix);
            self.t.key(key);
            self
        }

        fn up(&mut self, key: Key) -> &mut Self {
            if is_modifier(key) {
                let fix = self.held.release(key, self.mods());
                self.taps(fix);
            }
            self
        }

        fn tap(&mut self, key: Key) -> &mut Self {
            self.down(key).up(key)
        }

        fn text(&self) -> &str {
            self.t.text()
        }

        fn state(&self) -> Mods {
            (self.t.alpha, self.t.shift)
        }
    }

    use Key::{Alpha as A, Shift as S};
    // Alpha legends Q, R, S; plain 7, 8, 9. Shift: 3 is pi, 4 <, . =.
    const KQ: Key = Key::D7;
    const KR: Key = Key::D8;
    const KS: Key = Key::D9;

    #[test]
    fn holding_alpha_types_a_letter_for_every_key() {
        let mut k = Keyboard::new();
        k.down(A).tap(KQ).tap(KR).tap(KS);
        assert_eq!(k.text(), "qrs");
        k.up(A);
        assert_eq!(k.state(), (Alpha::Off, false), "released: as before the hold");
        k.tap(KQ);
        assert_eq!(k.text(), "qrs7");
    }

    #[test]
    fn a_tap_is_still_a_one_shot_and_two_a_lock() {
        let mut k = Keyboard::new();
        k.tap(A);
        assert_eq!(k.state(), (Alpha::Lower, false));
        k.tap(KQ).tap(KR);
        assert_eq!(k.text(), "q8", "one letter");
        let mut k = Keyboard::new();
        k.tap(A).tap(A);
        assert_eq!(k.state(), (Alpha::LowerLock, false));
        k.tap(KQ).tap(KR);
        assert_eq!(k.text(), "qr");
        // A hold with no other key is a tap.
        let mut k = Keyboard::new();
        k.down(A).up(A);
        assert_eq!(k.state(), (Alpha::Lower, false));
        k.down(S).up(S);
        assert_eq!(k.state(), (Alpha::Upper, false), "Alpha, Shift: a capital");
    }

    #[test]
    fn holding_shift_and_alpha_types_capitals() {
        let mut k = Keyboard::new();
        k.down(S).down(A).tap(KQ).tap(KR).up(A).up(S);
        assert_eq!(k.text(), "QR");
        assert_eq!(k.state(), (Alpha::Off, false));
        let mut k = Keyboard::new();
        k.down(A).down(S).tap(KQ).tap(KR).up(S).up(A);
        assert_eq!(k.text(), "QR");
        assert_eq!(k.state(), (Alpha::Off, false));
    }

    #[test]
    fn changing_what_is_held_changes_the_next_keys() {
        let mut k = Keyboard::new();
        k.down(A).tap(KQ).down(S).tap(KR).up(S).tap(KS).up(A);
        assert_eq!(k.text(), "qRs");
        assert_eq!(k.state(), (Alpha::Off, false));
        // Shift held, Alpha tapped: capitals until Shift comes up.
        let mut k = Keyboard::new();
        k.down(S).tap(Key::D3).tap(A).tap(KQ).tap(KR).up(S).tap(KS);
        assert_eq!(k.text(), "piQR9");
        assert_eq!(k.state(), (Alpha::Off, false));
    }

    #[test]
    fn holding_shift_gives_every_key_its_shift_function() {
        let mut k = Keyboard::new();
        k.down(S).tap(Key::D3).tap(Key::D4).tap(Key::Dot).up(S);
        assert_eq!(k.text(), "pi<=");
        assert_eq!(k.state(), (Alpha::Off, false), "no Shift left pending");
        // A tap: one key.
        k.tap(S).tap(Key::D3).tap(Key::D3);
        assert_eq!(k.text(), "pi<=pi3");
    }

    #[test]
    fn held_keys_repeat_their_letter() {
        let mut k = Keyboard::new();
        k.down(A).down(KQ).down(KQ).down(KQ).up(KQ).up(A);
        assert_eq!(k.text(), "qqq", "an autorepeat is the key down again");
    }

    #[test]
    fn holding_in_a_lock() {
        // Small letters lock: Shift held types capitals, the lock stays.
        let mut k = Keyboard::new();
        k.tap(A).tap(A).down(S).tap(KQ).tap(KR).up(S).tap(KS);
        assert_eq!(k.text(), "QRs");
        assert_eq!(k.state(), (Alpha::LowerLock, false));
        // Alpha held: the keys type what they print, then the lock is back.
        let mut k = Keyboard::new();
        k.tap(A).tap(A).tap(KQ).down(A).tap(Key::D4).tap(Key::D5).up(A).tap(KR);
        assert_eq!(k.text(), "q45r");
        assert_eq!(k.state(), (Alpha::LowerLock, false));
        // Capitals lock: Shift held, small letters.
        let mut k = Keyboard::new();
        k.tap(S).tap(A).tap(A).down(S).tap(KQ).tap(KR).up(S).tap(KS);
        assert_eq!(k.text(), "qrS");
        assert_eq!(k.state(), (Alpha::UpperLock, false));
    }

    #[test]
    fn a_used_hold_leaves_no_one_shot_and_no_lock() {
        // Alpha tapped then held with keys: no lock after.
        let mut k = Keyboard::new();
        k.tap(A).down(A).tap(KQ).tap(KR).up(A).tap(KQ);
        assert_eq!(k.text(), "qr7");
        assert_eq!(k.state(), (Alpha::Off, false));
        // A key that types nothing under Alpha used the hold: no letter pending after.
        let mut k = Keyboard::new();
        k.down(A).tap(Key::Left).up(A).tap(KQ);
        assert_eq!(k.text(), "7");
        // A Shift tapped before the hold is what the first key got, so every key gets it.
        let mut k = Keyboard::new();
        k.tap(S).down(A).tap(KQ).tap(KR).up(A).tap(KS);
        assert_eq!(k.text(), "QR9");
    }

    #[test]
    fn overlapping_quick_typing_is_unchanged() {
        // Alpha down, Q down, Alpha up, Q up: as a tap then Q.
        let mut k = Keyboard::new();
        k.down(A).down(KQ).up(A).up(KQ).tap(KR);
        assert_eq!(k.text(), "q8");
        // Shift, Alpha, Q with Shift still down at Q.
        let mut k = Keyboard::new();
        k.down(S).tap(A).down(KQ).up(S).up(KQ).tap(KR);
        assert_eq!(k.text(), "Q8");
    }

    #[test]
    fn without_a_text_entry_nothing_is_tapped() {
        let mut h = Held::new();
        assert!(h.press(A, None).is_empty());
        assert!(h.key(None).is_empty());
        assert!(h.key(None).is_empty());
        assert!(h.release(A, None).is_empty());
        assert!(!h.active());
        // Detached: the entry left during the hold.
        assert!(h.press(A, Some((Alpha::Off, false))).is_empty());
        h.detach();
        assert!(h.key(Some((Alpha::Off, false))).is_empty());
        assert!(h.release(A, Some((Alpha::Lower, false))).is_empty());
        // A release with no press (the press went elsewhere).
        assert!(h.release(S, Some((Alpha::Off, true))).is_empty());
    }

    #[test]
    fn every_state_is_reachable_in_three_taps() {
        let all = [
            (Alpha::Off, false),
            (Alpha::Off, true),
            (Alpha::Lower, false),
            (Alpha::Upper, false),
            (Alpha::LowerLock, false),
            (Alpha::UpperLock, false),
        ];
        for from in all {
            for to in all {
                let p = taps_between(from, to);
                assert!(p.len() <= 3, "{from:?} → {to:?}: {p:?}");
                assert_eq!(fold(from, p), to);
            }
        }
    }
}
