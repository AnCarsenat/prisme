//! Scrolling back through what went off the screen, the same way in both shells.
//!
//! [`Scrollback`] keeps the last lines (a fixed number: memory stays bounded). [`View`] says how
//! far back the screen looks, and moves with the keys and the finger:
//!
//! - **Shift+↑ / Shift+↓**: one line back / forward. While scrolled back, **↑ ↓** alone go on a
//!   line at a time (Shift lasts one key on the Prime), and **← →** (with or without Shift) go a
//!   page. **Esc** goes back to the bottom.
//! - **A drag** on the screen scrolls (down: older lines), from 6 px on ([`prisme_ui::drag`]); a
//!   finger that does not move still taps.
//! - Any other key, and new output, go back to the bottom (the live view), as terminals do.
//!
//! The top bar says how far back the view is ([`title`]).

use alloc::collections::VecDeque;
use alloc::string::String;

use prisme_hal::{Key, TouchPhase};
use prisme_ui::drag::{Drag, Gesture};

/// The last lines that went off the screen, oldest first; past `capacity`, the oldest goes.
#[derive(Clone, Debug)]
pub struct Scrollback<T> {
    lines: VecDeque<T>,
    cap: usize,
}

impl<T> Scrollback<T> {
    /// Keeps at most `cap` lines (0: none).
    pub fn new(cap: usize) -> Self {
        Scrollback { lines: VecDeque::new(), cap }
    }

    /// Add a line at the end, dropping the oldest when full.
    pub fn push(&mut self, line: T) {
        if self.cap == 0 {
            return;
        }
        if self.lines.len() >= self.cap {
            self.lines.pop_front();
        }
        self.lines.push_back(line);
    }

    pub fn len(&self) -> usize {
        self.lines.len()
    }

    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }

    pub fn capacity(&self) -> usize {
        self.cap
    }

    /// Keep at most `cap` lines from now on; the oldest go if there are more.
    pub fn set_capacity(&mut self, cap: usize) {
        self.cap = cap;
        while self.lines.len() > cap {
            self.lines.pop_front();
        }
    }

    /// Line `i`, 0 the oldest.
    pub fn get(&self, i: usize) -> Option<&T> {
        self.lines.get(i)
    }

    pub fn last(&self) -> Option<&T> {
        self.lines.back()
    }

    pub fn iter(&self) -> alloc::collections::vec_deque::Iter<'_, T> {
        self.lines.iter()
    }

    pub fn clear(&mut self) {
        self.lines.clear();
    }
}

impl<T> core::ops::Index<usize> for Scrollback<T> {
    type Output = T;

    fn index(&self, i: usize) -> &T {
        &self.lines[i]
    }
}

/// What a touch did to the view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Touch {
    /// Nothing to redraw (a finger down, a move within the slop, the end of a drag).
    None,
    /// The view moved.
    Moved,
    /// A tap at (x, y): the finger did not drag.
    Tap(i32, i32),
}

/// How far back the screen looks: 0 is the live view (the bottom).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct View {
    back: usize,
    drag: Drag,
    /// Pixels dragged that do not make a whole line yet.
    rest: i32,
}

impl View {
    pub fn new() -> Self {
        Self::default()
    }

    /// Lines scrolled back (0: at the bottom).
    pub fn back(&self) -> usize {
        self.back
    }

    pub fn scrolled(&self) -> bool {
        self.back > 0
    }

    /// Move `n` lines (positive: back, to older lines), between the bottom and `max` lines back.
    /// True if the view moved.
    pub fn by(&mut self, n: isize, max: usize) -> bool {
        let was = self.back;
        self.back =
            if n >= 0 { self.back.saturating_add(n as usize) } else { self.back.saturating_sub(n.unsigned_abs()) };
        self.back = self.back.min(max);
        self.back != was
    }

    /// Back to the live view. True if it was scrolled.
    pub fn bottom(&mut self) -> bool {
        self.rest = 0;
        core::mem::take(&mut self.back) > 0
    }

    /// No further back than `max` (the scrollback shrank).
    pub fn clamp(&mut self, max: usize) {
        self.back = self.back.min(max);
    }

    /// A touch: a drag scrolls by whole lines of `pitch` pixels (finger down: older lines), up to
    /// `max` lines back; a finger that stays put taps.
    pub fn touch(&mut self, x: u16, y: u16, phase: TouchPhase, pitch: i32, max: usize) -> Touch {
        match self.drag.touch(x, y, phase) {
            Gesture::None => Touch::None,
            Gesture::End => {
                self.rest = 0;
                Touch::None
            }
            Gesture::Tap(x, y) => Touch::Tap(x, y),
            Gesture::Scroll(dy) => {
                self.rest += dy;
                let lines = self.rest / pitch.max(1);
                self.rest -= lines * pitch.max(1);
                if self.by(lines as isize, max) {
                    Touch::Moved
                } else {
                    Touch::None
                }
            }
        }
    }
}

/// The lines a key scrolls (positive: back), or None when the key does something else:
/// Shift+↑↓ a line; while scrolled back ↑↓ a line and ←→ a `page`.
pub fn key_step(key: Key, shift: bool, scrolled: bool, page: usize) -> Option<isize> {
    let page = page.max(1) as isize;
    match key {
        Key::Up if shift || scrolled => Some(1),
        Key::Down if shift || scrolled => Some(-1),
        Key::Left if scrolled => Some(page),
        Key::Right if scrolled => Some(-page),
        _ => None,
    }
}

/// The top bar's title: the app's name, and how far back the view is when it is.
pub fn title(name: &str, back: usize) -> String {
    match back {
        0 => name.into(),
        1 => alloc::format!("{name}  \u{2191} 1 line"),
        n => alloc::format!("{name}  \u{2191} {n} lines"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec::Vec;

    #[test]
    fn the_scrollback_is_bounded() {
        let mut s = Scrollback::new(3);
        for i in 0..5 {
            s.push(i);
        }
        assert_eq!(s.iter().copied().collect::<Vec<_>>(), [2, 3, 4], "the oldest went");
        assert_eq!((s.len(), s[0], s.last()), (3, 2, Some(&4)));
        let mut none = Scrollback::new(0);
        none.push(1);
        assert!(none.is_empty(), "a capacity of 0 keeps nothing");
    }

    #[test]
    fn the_scrollback_resizes() {
        let mut s = Scrollback::new(10);
        for i in 0..10 {
            s.push(i);
        }
        s.set_capacity(4);
        assert_eq!(s.iter().copied().collect::<Vec<_>>(), [6, 7, 8, 9], "smaller: the newest stay");
        s.set_capacity(6);
        s.push(10);
        s.push(11);
        s.push(12);
        assert_eq!((s.len(), s.capacity(), s[0]), (6, 6, 7), "bigger: more are kept");
        s.clear();
        assert!(s.is_empty());
    }

    #[test]
    fn keys_and_bounds() {
        let mut v = View::new();
        assert!(!v.by(-1, 10), "already at the bottom");
        assert!(v.by(1, 10));
        assert!(v.by(20, 10) && v.back() == 10, "no further than the oldest line");
        v.clamp(4);
        assert_eq!(v.back(), 4);
        assert!(v.bottom() && !v.scrolled());
        assert!(!v.bottom());
        // Shift+↑↓ a line; plain ↑↓ only while scrolled back (history otherwise); ←→ a page.
        assert_eq!(key_step(Key::Up, true, false, 18), Some(1));
        assert_eq!(key_step(Key::Up, false, false, 18), None);
        assert_eq!(key_step(Key::Down, false, true, 18), Some(-1));
        assert_eq!(key_step(Key::Left, false, true, 18), Some(18));
        assert_eq!(key_step(Key::Right, true, true, 18), Some(-18));
        assert_eq!(key_step(Key::Left, true, false, 18), None, "line start at the bottom");
        assert_eq!(key_step(Key::D1, false, true, 18), None);
    }

    #[test]
    fn a_drag_scrolls_by_whole_lines_and_a_tap_still_taps() {
        let mut v = View::new();
        assert_eq!(v.touch(50, 50, TouchPhase::Down, 11, 100), Touch::None);
        assert_eq!(v.touch(50, 54, TouchPhase::Move, 11, 100), Touch::None, "inside the slop");
        // Past the slop: the 18 px from where it went down make a line, with 7 px over.
        assert_eq!(v.touch(50, 68, TouchPhase::Move, 11, 100), Touch::Moved);
        assert_eq!(v.back(), 1);
        assert_eq!(v.touch(50, 72, TouchPhase::Move, 11, 100), Touch::Moved, "the 7 px left over count");
        assert_eq!(v.back(), 2);
        assert_eq!(v.touch(50, 72 + 33, TouchPhase::Move, 11, 100), Touch::Moved);
        assert_eq!(v.back(), 5);
        assert_eq!(v.touch(50, 72 + 11, TouchPhase::Move, 11, 100), Touch::Moved, "up: newer lines");
        assert_eq!(v.back(), 3);
        assert_eq!(v.touch(50, 83, TouchPhase::Up, 11, 100), Touch::None, "the end of a drag is no tap");
        assert_eq!(v.touch(50, 300, TouchPhase::Down, 11, 4), Touch::None);
        v.touch(50, 300 + 200, TouchPhase::Move, 11, 4);
        assert_eq!(v.back(), 4, "no further than the oldest line");
        v.touch(50, 500, TouchPhase::Up, 11, 4);
        v.touch(20, 30, TouchPhase::Down, 11, 4);
        assert_eq!(v.touch(22, 31, TouchPhase::Up, 11, 4), Touch::Tap(22, 31));
    }

    #[test]
    fn the_title_says_how_far_back() {
        assert_eq!(title("Shell", 0), "Shell");
        assert_eq!(title("Shell", 1), "Shell  \u{2191} 1 line");
        assert_eq!(title("Shell", 120), "Shell  \u{2191} 120 lines");
    }
}
