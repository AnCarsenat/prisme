//! A drag told apart from a tap, for content that scrolls under the finger (Calc and CAS
//! history).
//!
//! The launcher coalesces finger moves (only the newest waiting one is handed on), so a drag is
//! measured from the last position seen, never from a count of moves. A finger that moves less
//! than [`SLOP`] from where it went down still taps when it lifts.

use prisme_hal::TouchPhase;

/// How far (panel pixels) a finger may wander and still tap.
pub const SLOP: i32 = 6;

/// What a touch event means for scrolling content.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gesture {
    /// Nothing yet: the finger went down, or moves within the slop.
    None,
    /// The finger dragged by this many pixels vertically since the last event (down positive).
    Scroll(i32),
    /// The finger lifted without dragging: a tap at (x, y).
    Tap(i32, i32),
    /// The finger lifted at the end of a drag: not a tap.
    End,
}

/// Follows one finger from down to up.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Drag {
    /// Where the finger went down, while it is on the glass.
    down: Option<(i32, i32)>,
    /// Its height at the last event.
    last_y: i32,
    /// It left the slop: this touch is a drag.
    moved: bool,
}

impl Drag {
    pub const fn new() -> Self {
        Drag { down: None, last_y: 0, moved: false }
    }

    /// A finger is down and has dragged (moved past the slop).
    pub fn dragging(&self) -> bool {
        self.down.is_some() && self.moved
    }

    /// The meaning of one touch event. A lift with no finger-down before it (a backend that
    /// only reports taps) is a tap.
    pub fn touch(&mut self, x: u16, y: u16, phase: TouchPhase) -> Gesture {
        let (x, y) = (x as i32, y as i32);
        match phase {
            TouchPhase::Down => {
                *self = Drag { down: Some((x, y)), last_y: y, moved: false };
                Gesture::None
            }
            TouchPhase::Move => {
                let Some((dx, dy)) = self.down else { return Gesture::None };
                if !self.moved && ((x - dx).abs() > SLOP || (y - dy).abs() > SLOP) {
                    self.moved = true;
                }
                if !self.moved {
                    return Gesture::None;
                }
                let step = y - self.last_y;
                self.last_y = y;
                if step == 0 {
                    Gesture::None
                } else {
                    Gesture::Scroll(step)
                }
            }
            TouchPhase::Up => {
                let dragged = self.down.take().is_some() && self.moved;
                self.moved = false;
                if dragged {
                    Gesture::End
                } else {
                    Gesture::Tap(x, y)
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_still_finger_taps() {
        let mut d = Drag::new();
        assert_eq!(d.touch(10, 50, TouchPhase::Down), Gesture::None);
        assert_eq!(d.touch(12, 53, TouchPhase::Move), Gesture::None, "inside the slop");
        assert_eq!(d.touch(12, 53, TouchPhase::Up), Gesture::Tap(12, 53));
        assert_eq!(d.touch(40, 60, TouchPhase::Up), Gesture::Tap(40, 60), "a lift alone is a tap");
    }

    #[test]
    fn a_moving_finger_scrolls_and_does_not_tap() {
        let mut d = Drag::new();
        d.touch(10, 50, TouchPhase::Down);
        // Past the slop: the whole way from the last position seen.
        assert_eq!(d.touch(10, 60, TouchPhase::Move), Gesture::Scroll(10));
        assert!(d.dragging());
        assert_eq!(d.touch(10, 75, TouchPhase::Move), Gesture::Scroll(15), "coalesced moves add up");
        assert_eq!(d.touch(10, 70, TouchPhase::Move), Gesture::Scroll(-5));
        assert_eq!(d.touch(10, 70, TouchPhase::Move), Gesture::None);
        assert_eq!(d.touch(10, 70, TouchPhase::Up), Gesture::End);
        assert!(!d.dragging());
        // Back near the start still counts as a drag once it left the slop.
        d.touch(10, 50, TouchPhase::Down);
        d.touch(30, 50, TouchPhase::Move);
        d.touch(10, 50, TouchPhase::Move);
        assert_eq!(d.touch(10, 50, TouchPhase::Up), Gesture::End);
        assert_eq!(d.touch(10, 50, TouchPhase::Move), Gesture::None, "no finger down");
    }
}
