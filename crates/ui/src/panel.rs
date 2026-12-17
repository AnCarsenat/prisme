//! Status panel: drops down from the top bar (tap the time or battery, or Shift+Home — the
//! Prime's settings key). Shows date, time and battery; toggles angle, CAS mode and theme.
//!
//! Keys: 1–4 toggle a setting directly, ↑↓ select, Enter/←→ toggle, Esc closes.
//! Touch: tap a setting to toggle it, tap outside the panel to close.

use embedded_graphics::mono_font::ascii::{FONT_6X10, FONT_6X13};
use embedded_graphics::mono_font::MonoTextStyle;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::{Line, PrimitiveStyle, Rectangle};
use prisme_hal::{Event, Framebuffer, Key, TouchPhase, WIDTH};

use crate::system::{long_date, time, System};
use crate::{fill, text, text_width, BAR_H};

const ROW_H: i32 = 18;
const SETTINGS: usize = 4;
const INFO: usize = 3;
const TOP: i32 = BAR_H;
const LABEL_X: i32 = 26;
const VALUE_RIGHT: i32 = WIDTH as i32 - 10;
/// Panel bottom edge (exclusive).
pub const BOTTOM: i32 = TOP + 4 + (SETTINGS + INFO) as i32 * ROW_H + 6 + 16;

/// What the panel did with an event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PanelAction {
    None,
    Redraw,
    Close,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Panel {
    sel: usize,
}

fn row_top(i: usize) -> i32 {
    // Info rows sit below a 6 px gap after the settings.
    TOP + 4 + i as i32 * ROW_H + if i >= SETTINGS { 6 } else { 0 }
}

impl Panel {
    pub fn new() -> Self {
        Self::default()
    }

    fn toggle(i: usize, sys: &mut System) {
        match i {
            0 => sys.angle = sys.angle.toggled(),
            1 => sys.cas = sys.cas.toggled(),
            2 => sys.entry = sys.entry.toggled(),
            _ => sys.toggle_theme(),
        }
    }

    pub fn handle(&mut self, ev: Event, sys: &mut System) -> PanelAction {
        match ev {
            Event::Key { key, pressed: true } => match key {
                Key::Esc | Key::Home => PanelAction::Close,
                Key::Up => {
                    self.sel = (self.sel + SETTINGS - 1) % SETTINGS;
                    PanelAction::Redraw
                }
                Key::Down => {
                    self.sel = (self.sel + 1) % SETTINGS;
                    PanelAction::Redraw
                }
                Key::Enter | Key::Left | Key::Right => {
                    Self::toggle(self.sel, sys);
                    PanelAction::Redraw
                }
                k => match k.digit() {
                    Some(d @ 1..=4) => {
                        self.sel = d as usize - 1;
                        Self::toggle(self.sel, sys);
                        PanelAction::Redraw
                    }
                    _ => PanelAction::None,
                },
            },
            Event::Touch { y, phase: TouchPhase::Up, .. } => {
                let y = y as i32;
                if y >= BOTTOM {
                    return PanelAction::Close;
                }
                match (0..SETTINGS).find(|&i| (row_top(i)..row_top(i) + ROW_H).contains(&y)) {
                    Some(i) => {
                        self.sel = i;
                        Self::toggle(i, sys);
                        PanelAction::Redraw
                    }
                    None => PanelAction::None,
                }
            }
            _ => PanelAction::None,
        }
    }

    /// Draw the panel over whatever is on screen.
    pub fn draw(&self, fb: &mut Framebuffer, sys: &System) {
        let t = sys.theme;
        fill(fb, Rectangle::new(Point::new(0, TOP), Size::new(WIDTH, (BOTTOM - TOP) as u32)), t.paper);
        let hair = PrimitiveStyle::with_stroke(t.hair, 1);
        let ink = MonoTextStyle::new(&FONT_6X13, t.ink);
        let muted = MonoTextStyle::new(&FONT_6X13, t.muted);
        let small = MonoTextStyle::new(&FONT_6X10, t.muted);

        let settings = [
            ("Angle measure", sys.angle.long()),
            ("CAS results", sys.cas.long()),
            ("Entry", sys.entry.long()),
            ("Theme", if sys.is_dark() { "Dark" } else { "Light" }),
        ];
        for (i, (label, value)) in settings.iter().enumerate() {
            let y = row_top(i);
            let on = i == self.sel;
            if on {
                fill(fb, Rectangle::new(Point::new(0, y), Size::new(WIDTH, ROW_H as u32)), t.sel);
            }
            let (ink, muted) = if on {
                (MonoTextStyle::new(&FONT_6X13, t.sel_ink), MonoTextStyle::new(&FONT_6X13, t.sel_ink))
            } else {
                (ink, muted)
            };
            text(fb, &alloc::format!("{}", i + 1), Point::new(10, y + 3), muted);
            text(fb, label, Point::new(LABEL_X, y + 3), ink);
            text(fb, value, Point::new(VALUE_RIGHT - text_width(value, ink), y + 3), ink);
        }

        let gap = row_top(SETTINGS) - 3;
        let _ = Line::new(Point::new(10, gap), Point::new(WIDTH as i32 - 10, gap)).into_styled(hair).draw(fb);
        let (date, clock) = match sys.clock {
            Some(c) => (long_date(&c), time(&c)),
            None => ("-".into(), "-".into()),
        };
        let battery = match sys.battery {
            Some(b) => alloc::format!("{}%, {}", b.percent, if b.charging { "charging" } else { "on battery" }),
            None => "-".into(),
        };
        for (k, (label, value)) in [("Date", date), ("Time", clock), ("Battery", battery)].iter().enumerate() {
            let y = row_top(SETTINGS + k);
            text(fb, label, Point::new(LABEL_X, y + 3), muted);
            text(fb, value, Point::new(VALUE_RIGHT - text_width(value, ink), y + 3), ink);
        }

        let hint = "1-4 or tap: change   Esc: close";
        text(fb, hint, Point::new(LABEL_X, BOTTOM - 14), small);
        let _ =
            Line::new(Point::new(0, BOTTOM - 1), Point::new(WIDTH as i32 - 1, BOTTOM - 1)).into_styled(hair).draw(fb);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Angle, CasMode};

    fn key(k: Key) -> Event {
        Event::Key { key: k, pressed: true }
    }

    #[test]
    fn digits_toggle_settings() {
        let (mut p, mut s) = (Panel::new(), System::default());
        p.handle(key(Key::D1), &mut s);
        assert_eq!(s.angle, Angle::Deg);
        p.handle(key(Key::D2), &mut s);
        assert_eq!(s.cas, CasMode::Approx);
        p.handle(key(Key::D3), &mut s);
        assert_eq!(s.entry, crate::Entry::Algebraic, "entry cycles textbook -> algebraic -> rpn");
        p.handle(key(Key::D4), &mut s);
        assert!(s.is_dark());
        p.handle(key(Key::D1), &mut s);
        assert_eq!(s.angle, Angle::Rad);
        assert_eq!(p.handle(key(Key::D5), &mut s), PanelAction::None);
    }

    #[test]
    fn arrows_select_and_enter_toggles() {
        let (mut p, mut s) = (Panel::new(), System::default());
        p.handle(key(Key::Down), &mut s);
        p.handle(key(Key::Enter), &mut s);
        assert_eq!(s.cas, CasMode::Approx);
        assert_eq!(s.angle, Angle::Rad);
        assert_eq!(p.handle(key(Key::Esc), &mut s), PanelAction::Close);
    }

    #[test]
    fn tap_toggles_a_row_and_tapping_outside_closes() {
        let (mut p, mut s) = (Panel::new(), System::default());
        let tap = |y: i32| Event::Touch { x: 100, y: y as u16, phase: TouchPhase::Up };
        p.handle(tap(row_top(0) + 5), &mut s);
        assert_eq!(s.angle, Angle::Deg);
        assert_eq!(p.handle(tap(row_top(4) + 5), &mut s), PanelAction::None, "info rows are read-only");
        assert_eq!(p.handle(tap(BOTTOM + 10), &mut s), PanelAction::Close);
    }
}
