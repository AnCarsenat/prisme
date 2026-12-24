//! Timers on the steady clock ([`System::millis`]).
//!
//! ```ignore
//! struct Blink { every: Every, on: bool }
//!
//! impl App for Blink {
//!     fn tick(&mut self, sys: &mut System) -> AppAction {
//!         if self.every.fired(sys) {
//!             self.on = !self.on;
//!             return AppAction::Redraw;
//!         }
//!         AppAction::None
//!     }
//!     fn next_tick(&self, sys: &System) -> Option<u32> {
//!         self.every.left(sys)
//!     }
//!     // ...
//! }
//! ```

use prisme_ui::System;

/// Something that comes back every `period` milliseconds: an animation frame, a blinking
/// cursor. [`Every::fired`] says whether a period has ended since it last said so; ticks that
/// come late do not make it fire twice. Without a steady clock (`sys.millis` is `None`) it
/// never fires.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Every {
    period: u32,
    /// When it fires next; `None` until the first [`Every::fired`] (or after [`Every::reset`]).
    next: Option<u64>,
}

impl Every {
    /// Every `period` milliseconds (at least 1).
    pub const fn new(period: u32) -> Self {
        Every { period: if period == 0 { 1 } else { period }, next: None }
    }

    /// The period, in milliseconds.
    pub fn period(&self) -> u32 {
        self.period
    }

    /// Whether a period has ended since the last time this returned true. The first call
    /// starts it and returns false.
    pub fn fired(&mut self, sys: &System) -> bool {
        let Some(now) = sys.millis else { return false };
        let period = self.period as u64;
        match self.next {
            None => {
                self.next = Some(now + period);
                false
            }
            Some(next) if now >= next => {
                // Skip the periods missed: the next one is after `now`.
                self.next = Some(next + period * ((now - next) / period + 1));
                true
            }
            Some(_) => false,
        }
    }

    /// Milliseconds until it fires, for [`App::next_tick`](prisme_ui::App::next_tick): the whole
    /// period before it starts, 0 when it is due, `None` without a steady clock.
    pub fn left(&self, sys: &System) -> Option<u32> {
        let now = sys.millis?;
        Some(match self.next {
            None => self.period,
            Some(next) => next.saturating_sub(now).min(self.period as u64) as u32,
        })
    }

    /// Start again: the next [`Every::fired`] starts a new period.
    pub fn reset(&mut self) {
        self.next = None;
    }
}

/// Milliseconds from `since` to now on the steady clock (`None` without one). Keep
/// `sys.millis` when something starts, read `elapsed` later.
pub fn elapsed(sys: &System, since: u64) -> Option<u64> {
    sys.millis.map(|now| now.saturating_sub(since))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(ms: u64) -> System {
        System { millis: Some(ms), ..System::default() }
    }

    #[test]
    fn fires_once_per_period() {
        let mut e = Every::new(100);
        assert!(!e.fired(&at(1000)), "the first call starts it");
        assert_eq!(e.left(&at(1000)), Some(100));
        assert!(!e.fired(&at(1099)));
        assert_eq!(e.left(&at(1099)), Some(1));
        assert!(e.fired(&at(1100)));
        assert!(!e.fired(&at(1100)), "once");
        assert!(e.fired(&at(1205)));
        assert_eq!(e.left(&at(1205)), Some(95), "the grid stays at multiples of the period");
    }

    #[test]
    fn late_ticks_do_not_fire_twice() {
        let mut e = Every::new(100);
        e.fired(&at(0));
        assert!(e.fired(&at(450)));
        assert!(!e.fired(&at(460)));
        assert_eq!(e.left(&at(460)), Some(40));
        assert!(e.fired(&at(500)));
    }

    #[test]
    fn without_a_steady_clock_nothing_fires() {
        let mut e = Every::new(10);
        let sys = System::default();
        assert!(!e.fired(&sys));
        assert!(!e.fired(&sys));
        assert_eq!(e.left(&sys), None);
        assert_eq!(elapsed(&sys, 0), None);
    }

    #[test]
    fn reset_starts_again_and_zero_is_one() {
        let mut e = Every::new(0);
        assert_eq!(e.period(), 1);
        e.fired(&at(5));
        e.reset();
        assert_eq!(e.left(&at(50)), Some(1));
        assert!(!e.fired(&at(50)));
        assert!(e.fired(&at(51)));
        assert_eq!(elapsed(&at(51), 1), Some(50));
    }
}
