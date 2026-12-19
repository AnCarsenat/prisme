//! CAS: symbolic algebra, the HP Prime's CAS view on Pr1sme.
//!
//! Type a command and Enter: `factor(x^2-1)`, `expand((x+1)^3)`, `solve(x^2=2)`,
//! `diff(sin(x)^2)`, `int(1/x)`, `simplify(...)`. The soft keys type those commands with the
//! cursor inside the brackets. Entries and answers are drawn in textbook notation when they can
//! be, as text otherwise (lists, several arguments). Enter on an empty line repeats the last
//! entry; ↑↓ recall; Esc clears, then leaves.
//!
//! The angle mode and the Exact/Approx setting (top bar, status panel) go to the engine.

#![no_std]

extern crate alloc;

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;

use embedded_graphics::mono_font::ascii::{FONT_6X10, FONT_6X13};
use embedded_graphics::mono_font::MonoTextStyle;
use embedded_graphics::pixelcolor::Rgb565;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::{Line, PrimitiveStyle};
use prisme_cas::{Cas, Settings};
use prisme_hal::{Event, Framebuffer, Key};
use prisme_math::parse_display;
use prisme_ui::input::{draw_line, Input, TextInput};
use prisme_ui::textbook::{layout, Lay};
use prisme_ui::{text, text_width, Angle, App, AppAction, CasMode, System, CONTENT, WIDTH_I};

/// The commands on the soft keys, typed as `name()`, and their labels (fit a 53 px key).
const COMMANDS: [&str; 6] = ["simplify", "factor", "expand", "solve", "diff", "int"];
const LABELS: [&str; 6] = ["simpl", "factor", "expand", "solve", "diff", "int"];

const LINE: i32 = 14;
const INPUT_Y: i32 = CONTENT.top_left.y + CONTENT.size.height as i32 - 17;

struct Record {
    input: String,
    result: Result<String, String>,
}

pub struct CasApp {
    engine: Box<dyn Cas>,
    input: TextInput,
    history: Vec<Record>,
    recall: Option<usize>,
}

impl CasApp {
    pub fn new(engine: Box<dyn Cas>) -> Self {
        Self { engine, input: TextInput::new(), history: Vec::new(), recall: None }
    }

    /// The last answer (or error).
    pub fn last(&self) -> Option<&Result<String, String>> {
        self.history.last().map(|r| &r.result)
    }

    fn evaluate(&mut self, input: String, sys: &System) {
        let settings = Settings { degrees: sys.angle == Angle::Deg, approx: sys.cas == CasMode::Approx };
        let result = self.engine.eval(&input, settings);
        self.history.push(Record { input, result });
        if self.history.len() > 100 {
            self.history.remove(0);
        }
    }

    fn recall(&mut self, key: Key) -> AppAction {
        if self.history.is_empty() {
            return AppAction::None;
        }
        let last = self.history.len() - 1;
        let i = match (self.recall, key) {
            (None, Key::Up) => last,
            (Some(i), Key::Up) => i.saturating_sub(1),
            (Some(i), _) if i < last => i + 1,
            _ => {
                self.recall = None;
                self.input.clear();
                return AppAction::Redraw;
            }
        };
        self.recall = Some(i);
        let s = self.history[i].input.clone();
        self.input.set(&s);
        AppAction::Redraw
    }
}

/// Textbook layout when the text reads as one expression, `None` otherwise.
fn pretty(s: &str) -> Option<Lay> {
    parse_display(s).ok().map(|n| layout(&n))
}

/// Draw `s` right-aligned at `right` with its baseline at `base`: textbook if possible.
fn draw_answer(fb: &mut Framebuffer, s: &str, right: i32, top: i32, ink: Rgb565) -> i32 {
    match pretty(s) {
        Some(l) => {
            l.draw(fb, right - l.w, top + l.up, ink);
            l.height()
        }
        None => {
            let st = MonoTextStyle::new(&FONT_6X13, ink);
            text(fb, s, Point::new(right - text_width(s, st), top), st);
            LINE
        }
    }
}

impl App for CasApp {
    fn name(&self) -> &str {
        "CAS"
    }

    fn softkeys(&self, _: &System) -> [&str; 6] {
        LABELS
    }

    fn handle(&mut self, ev: Event, sys: &mut System) -> AppAction {
        let Event::Key { key, pressed: true } = ev else { return AppAction::None };
        match key {
            Key::Up | Key::Down => return self.recall(key),
            Key::Esc if self.input.text().is_empty() => return AppAction::Exit,
            Key::Esc => {
                self.input.clear();
                return AppAction::Redraw;
            }
            _ => {}
        }
        match self.input.key(key) {
            Input::Submit(line) => {
                self.recall = None;
                let entry = if line.trim().is_empty() {
                    match self.history.last() {
                        Some(r) => r.input.clone(),
                        None => return AppAction::None,
                    }
                } else {
                    line
                };
                self.evaluate(entry, sys);
                AppAction::Redraw
            }
            Input::Changed => AppAction::Redraw,
            Input::Unhandled(_) => AppAction::None,
        }
    }

    fn softkey(&mut self, index: usize, _: &mut System) -> AppAction {
        self.input.type_text(&alloc::format!("{}()", COMMANDS[index.min(5)]));
        AppAction::Redraw
    }

    fn insert(&mut self, text: &str) -> Option<AppAction> {
        self.input.type_text(text);
        Some(AppAction::Redraw)
    }

    fn draw(&self, fb: &mut Framebuffer, sys: &System) {
        let t = sys.theme;
        let _ = fb.clear(t.paper);
        let hair = PrimitiveStyle::with_stroke(t.hair, 1);
        let mut y = INPUT_Y - 4;
        for r in self.history.iter().rev() {
            let entry = pretty(&r.input);
            let entry_h = entry.as_ref().map_or(LINE, |l| l.height() + 2);
            let answer_h = match &r.result {
                Ok(s) => pretty(s).map_or(LINE, |l| l.height() + 2),
                Err(_) => LINE,
            };
            y -= entry_h + answer_h + 3;
            if y < CONTENT.top_left.y {
                break;
            }
            match &entry {
                Some(l) => l.draw(fb, 6, y + 1 + l.up, t.ink),
                None => {
                    text(fb, &r.input, Point::new(6, y + 1), MonoTextStyle::new(&FONT_6X13, t.ink));
                }
            }
            let ay = y + entry_h;
            match &r.result {
                Ok(s) => {
                    draw_answer(fb, s, WIDTH_I - 6, ay + 1, t.ink);
                }
                Err(e) => {
                    let st = MonoTextStyle::new(&FONT_6X10, t.accent);
                    text(fb, e, Point::new((WIDTH_I - 6 - text_width(e, st)).max(6), ay + 3), st);
                }
            }
            let sep = ay + answer_h + 1;
            let _ = Line::new(Point::new(6, sep), Point::new(WIDTH_I - 6, sep)).into_styled(hair).draw(fb);
        }
        draw_line(fb, &self.input, "", INPUT_Y, sys);
    }
}
