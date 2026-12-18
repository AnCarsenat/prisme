//! Settings: every system setting with what it does, the same ones as the status panel, on a
//! full page. 1–4 or Enter change one (← goes back for multi-value settings), ↑↓ choose,
//! tap a row to change it.

use alloc::format;
use alloc::string::String;

use embedded_graphics::mono_font::ascii::{FONT_6X10, FONT_7X13};
use embedded_graphics::mono_font::MonoTextStyle;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::{Line, PrimitiveStyle, Rectangle};
use prisme_hal::{Event, Framebuffer, Key, TouchPhase};
use prisme_ui::system::{long_date, time};
use prisme_ui::{text, text_width, App, AppAction, Entry, System, CONTENT, WIDTH_I};

const ROWS: usize = 4;
const ROW_H: i32 = 30;
const TOP: i32 = CONTENT.top_left.y + 2;

#[derive(Default)]
pub struct Settings {
    sel: usize,
    /// The CAS engine's name, shown with the system information.
    cas_engine: String,
}

fn previous(e: Entry) -> Entry {
    // Entry cycles forward with toggled(); three steps forward is one back.
    e.toggled().toggled().toggled()
}

impl Settings {
    pub fn new(cas_engine: &str) -> Self {
        Self { sel: 0, cas_engine: cas_engine.into() }
    }

    fn change(&self, row: usize, back: bool, sys: &mut System) {
        match row {
            0 => sys.angle = sys.angle.toggled(),
            1 => sys.cas = sys.cas.toggled(),
            2 => sys.entry = if back { previous(sys.entry) } else { sys.entry.toggled() },
            _ => sys.toggle_theme(),
        }
    }
}

impl App for Settings {
    fn name(&self) -> &str {
        "Settings"
    }

    fn softkeys(&self, _: &System) -> [&str; 6] {
        ["", "", "", "", "", "back"]
    }

    fn handle(&mut self, ev: Event, sys: &mut System) -> AppAction {
        match ev {
            Event::Key { key, pressed: true } => match key {
                Key::Up => self.sel = (self.sel + ROWS - 1) % ROWS,
                Key::Down => self.sel = (self.sel + 1) % ROWS,
                Key::Enter | Key::Right => self.change(self.sel, false, sys),
                Key::Left => self.change(self.sel, true, sys),
                Key::Esc => return AppAction::Exit,
                k => match k.digit() {
                    Some(d @ 1..=4) => {
                        self.sel = d as usize - 1;
                        self.change(self.sel, false, sys);
                    }
                    _ => return AppAction::None,
                },
            },
            Event::Touch { y, phase: TouchPhase::Up, .. } => {
                let row = (y as i32 - TOP) / ROW_H;
                if !(0..ROWS as i32).contains(&row) {
                    return AppAction::None;
                }
                self.sel = row as usize;
                self.change(self.sel, false, sys);
            }
            _ => return AppAction::None,
        }
        AppAction::Redraw
    }

    fn softkey(&mut self, index: usize, _: &mut System) -> AppAction {
        if index == 5 {
            AppAction::Exit
        } else {
            AppAction::None
        }
    }

    fn draw(&self, fb: &mut Framebuffer, sys: &System) {
        let t = sys.theme;
        let _ = fb.clear(t.paper);
        let rows = [
            ("Angle measure", sys.angle.long(), "trigonometry in radians or degrees"),
            ("CAS results", sys.cas.long(), "exact (sqrt(2)) or decimal (1.41421)"),
            ("Entry", sys.entry.long(), "textbook 2D, one-line, RPN or RPN+"),
            ("Theme", if sys.is_dark() { "Dark" } else { "Light" }, "paper light, or dark"),
        ];
        for (i, (label, value, about)) in rows.iter().enumerate() {
            let y = TOP + i as i32 * ROW_H;
            let on = i == self.sel;
            if on {
                let _ = Rectangle::new(Point::new(0, y), Size::new(WIDTH_I as u32, ROW_H as u32))
                    .into_styled(PrimitiveStyle::with_fill(t.sel))
                    .draw(fb);
            }
            let (ink, muted) = if on { (t.sel_ink, t.sel_ink) } else { (t.ink, t.muted) };
            let st = MonoTextStyle::new(&FONT_7X13, ink);
            text(fb, &format!("{}", i + 1), Point::new(8, y + 3), MonoTextStyle::new(&FONT_7X13, muted));
            text(fb, label, Point::new(26, y + 3), st);
            text(fb, value, Point::new(WIDTH_I - 8 - text_width(value, st), y + 3), st);
            text(fb, about, Point::new(26, y + 17), MonoTextStyle::new(&FONT_6X10, muted));
        }
        let sep = TOP + ROWS as i32 * ROW_H + 4;
        let _ = Line::new(Point::new(8, sep), Point::new(WIDTH_I - 8, sep))
            .into_styled(PrimitiveStyle::with_stroke(t.hair, 1))
            .draw(fb);
        let info = [
            ("Date", sys.clock.map(|c| long_date(&c)).unwrap_or_else(|| "-".into())),
            ("Time", sys.clock.map(|c| time(&c)).unwrap_or_else(|| "-".into())),
            (
                "Battery",
                sys.battery
                    .map(|b| format!("{}%, {}", b.percent, if b.charging { "charging" } else { "on battery" }))
                    .unwrap_or_else(|| "-".into()),
            ),
            ("CAS engine", self.cas_engine.clone()),
        ];
        for (k, (label, value)) in info.iter().enumerate() {
            let y = sep + 5 + k as i32 * 14;
            let st = MonoTextStyle::new(&FONT_7X13, t.ink);
            text(fb, label, Point::new(26, y), MonoTextStyle::new(&FONT_7X13, t.muted));
            text(fb, value, Point::new(WIDTH_I - 8 - text_width(value, st), y), st);
        }
    }
}
