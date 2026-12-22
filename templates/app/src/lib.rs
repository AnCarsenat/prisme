//! Units: a template Pr1sme app, built with `prisme-sdk`. Copy this folder to start your own
//! (see docs/SDK.md).
//!
//! Type a value (`12`, `2*pi`, `A+1`); every conversion shows its result. ↑↓ choose a line,
//! Enter takes its result as the new value, "swap" turns the conversions around, Esc clears the
//! value and then leaves.

#![no_std]

extern crate alloc;

use prisme_sdk::prelude::*;

/// (from, to, factor, offset): to = from × factor + offset.
const UNITS: [(&str, &str, f64, f64); 6] = [
    ("km", "mi", 0.621_371_192_237, 0.0),
    ("m", "ft", 3.280_839_895_013, 0.0),
    ("cm", "in", 0.393_700_787_402, 0.0),
    ("kg", "lb", 2.204_622_621_849, 0.0),
    ("L", "gal", 0.264_172_052_358, 0.0),
    ("°C", "°F", 1.8, 32.0),
];

pub struct Units {
    input: TextInput,
    list: List,
    /// Each line's result, unrounded.
    results: [Option<f64>; UNITS.len()],
    swapped: bool,
    error: Option<String>,
}

impl Default for Units {
    fn default() -> Self {
        Self::new()
    }
}

impl Units {
    pub fn new() -> Self {
        let mut input = TextInput::new();
        input.set("1");
        let list = List::new(UNITS.iter().map(|_| "")).area(TOP + 36, BOTTOM - HELP_H);
        let mut u = Units { input, list, results: [None; UNITS.len()], swapped: false, error: None };
        u.refresh(&System::default());
        u
    }

    /// The result shown on line `i`, for tests.
    pub fn result(&self, i: usize) -> &str {
        self.list.value(i)
    }

    /// Work every line out again from the value typed.
    fn refresh(&mut self, sys: &System) {
        let x = match self.input.text() {
            "" => None,
            s => match eval(sys, s) {
                Ok(x) => Some(x),
                Err(e) => {
                    self.error = Some(e.to_string());
                    None
                }
            },
        };
        if x.is_some() || self.input.text().is_empty() {
            self.error = None;
        }
        for (i, &(from, to, f, o)) in UNITS.iter().enumerate() {
            let (a, b) = if self.swapped { (to, from) } else { (from, to) };
            self.list.set_label(i, format!("{a} → {b}"));
            let y = x.map(|x| if self.swapped { (x - o) / f } else { x * f + o });
            self.results[i] = y;
            self.list.set_value(i, y.map(|y| format!("{} {b}", sys.number(y))).unwrap_or_default());
        }
    }
}

impl App for Units {
    fn name(&self) -> &str {
        "Units"
    }

    fn softkeys(&self, _: &System) -> [&str; 6] {
        ["swap", "", "", "", "", "back"]
    }

    fn help(&self, _: &System) -> Option<String> {
        // The error line takes the help line's place.
        self.error.is_none().then(|| "Type a value; Enter takes a result".into())
    }

    fn handle(&mut self, ev: Event, sys: &mut System) -> AppAction {
        match pressed(&ev) {
            // Moving and picking belong to the list...
            Some(Key::Up | Key::Down | Key::Enter) | None => match self.list.handle(ev) {
                ListAction::Pick(i) => match self.results[i] {
                    Some(y) => self.input.set(&format!("{y}")),
                    None => return AppAction::None,
                },
                ListAction::Redraw => return AppAction::Redraw,
                _ => return AppAction::None,
            },
            Some(Key::Esc) if !self.input.text().is_empty() => self.input.clear(),
            Some(Key::Esc) => return AppAction::Exit,
            // ...every other key types the value.
            Some(k) => {
                if let Input::Unhandled(_) = self.input.key(k) {
                    return AppAction::None;
                }
            }
        }
        self.refresh(sys);
        AppAction::Redraw
    }

    fn softkey(&mut self, index: usize, sys: &mut System) -> AppAction {
        match index {
            0 => {
                self.swapped = !self.swapped;
                self.refresh(sys);
                AppAction::Redraw
            }
            5 => AppAction::Exit,
            _ => AppAction::None,
        }
    }

    fn clear(&mut self, sys: &mut System) -> bool {
        self.input.clear();
        self.refresh(sys);
        true
    }

    fn insert(&mut self, text: &str) -> Option<AppAction> {
        self.input.type_text(text);
        Some(AppAction::Redraw)
    }

    fn draw(&self, fb: &mut Framebuffer, sys: &System) {
        let mut s = Screen::new(fb, sys);
        s.clear();
        let y = s.title("Unit converter");
        draw_line(s.fb, &self.input, "Value", y + 2, sys);
        s.hline(y + 16);
        if let Some(e) = &self.error {
            s.error(e);
        }
        self.list.draw(s.fb, sys);
    }
}
