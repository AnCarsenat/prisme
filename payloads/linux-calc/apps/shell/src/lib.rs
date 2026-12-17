//! Shell: a command line for the calculator.
//!
//! Built-in commands read and change the system (date, battery, angle, CAS mode, entry, theme).
//! Anything that isn't a command is evaluated as an expression with the current angle mode, so
//! the shell doubles as a quick calculator. ↑↓ recall earlier commands; Esc clears the line, or
//! leaves the shell when it is empty.
//!
//! On the device, commands will also reach the Linux system (later). Today they are built in, so
//! the shell works the same in the simulator.

#![no_std]

extern crate alloc;

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use embedded_graphics::mono_font::ascii::FONT_6X10;
use embedded_graphics::mono_font::MonoTextStyle;
use embedded_graphics::prelude::*;
use prisme_hal::{Event, Framebuffer, Key};
use prisme_math::{eval, format as fmt_num, Ctx};
use prisme_ui::input::{draw_line, Input, TextInput};
use prisme_ui::system::{long_date, time};
use prisme_ui::{text, Angle, App, AppAction, CasMode, Entry, System, CONTENT};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Command,
    Output,
    Error,
}

pub struct Shell {
    input: TextInput,
    lines: Vec<(Kind, String)>,
    history: Vec<String>,
    recall: Option<usize>,
    ans: f64,
}

/// Characters per screen line in the 6×10 font, minus margins.
const COLS: usize = 51;
const LINE: i32 = 11;
const INPUT_Y: i32 = CONTENT.top_left.y + CONTENT.size.height as i32 - 16;
const MAX_LINES: usize = 300;

const HELP: &[&str] = &[
    "commands:",
    "  date, time, battery   show the date, time, battery",
    "  angle [rad|deg]       angle measure",
    "  cas [exact|approx]    CAS results",
    "  entry [text|alg|rpn]  calculator entry mode",
    "  theme [light|dark]    colours",
    "  clear                 clear the screen",
    "  echo TEXT             print TEXT",
    "  about                 version",
    "anything else is calculated: 2+3*4, sin(30), ans/2",
];

impl Default for Shell {
    fn default() -> Self {
        let mut s = Self { input: TextInput::new(), lines: Vec::new(), history: Vec::new(), recall: None, ans: 0.0 };
        s.print(Kind::Output, "Pr1sme shell. Type help, or a calculation.");
        s
    }
}

impl Shell {
    pub fn new() -> Self {
        Self::default()
    }

    /// Everything on screen, oldest first.
    pub fn lines(&self) -> &[(Kind, String)] {
        &self.lines
    }

    fn print(&mut self, kind: Kind, s: &str) {
        // Wrap long lines at the screen width.
        let chars: Vec<char> = s.chars().collect();
        if chars.is_empty() {
            self.lines.push((kind, String::new()));
        }
        for chunk in chars.chunks(COLS) {
            self.lines.push((kind, chunk.iter().collect()));
        }
        if self.lines.len() > MAX_LINES {
            self.lines.drain(..self.lines.len() - MAX_LINES);
        }
    }

    /// Run one command line, as if typed and submitted.
    pub fn run(&mut self, line: &str, sys: &mut System) {
        let line = line.trim();
        if line.is_empty() {
            return;
        }
        self.print(Kind::Command, &format!("> {line}"));
        if self.history.last().map(String::as_str) != Some(line) {
            self.history.push(line.into());
        }
        let mut words = line.split_whitespace();
        let cmd = words.next().unwrap_or("").to_ascii_lowercase();
        let arg = words.next().map(str::to_ascii_lowercase);
        let rest = line.split_once(char::is_whitespace).map_or("", |(_, r)| r.trim());
        let bad = |what: &str| format!("usage: {cmd} [{what}]");
        let out: Result<String, String> = match cmd.as_str() {
            "help" | "?" => {
                for h in HELP {
                    self.print(Kind::Output, h);
                }
                return;
            }
            "clear" | "cls" => {
                self.lines.clear();
                return;
            }
            "echo" => Ok(rest.into()),
            "about" | "version" => Ok(format!("Pr1sme {} (prisme)", env!("CARGO_PKG_VERSION"))),
            "date" => sys.clock.map(|c| long_date(&c)).ok_or_else(|| "no clock".into()),
            "time" => sys.clock.map(|c| time(&c)).ok_or_else(|| "no clock".into()),
            "battery" | "batt" => sys
                .battery
                .map(|b| format!("{}%, {}", b.percent, if b.charging { "charging" } else { "on battery" }))
                .ok_or_else(|| "battery unknown".into()),
            "angle" => match arg.as_deref() {
                None => Ok(sys.angle.long().into()),
                Some("rad" | "radians") => {
                    sys.angle = Angle::Rad;
                    Ok("Radians".into())
                }
                Some("deg" | "degrees") => {
                    sys.angle = Angle::Deg;
                    Ok("Degrees".into())
                }
                _ => Err(bad("rad|deg")),
            },
            "cas" => match arg.as_deref() {
                None => Ok(sys.cas.long().into()),
                Some("exact") => {
                    sys.cas = CasMode::Exact;
                    Ok("Exact".into())
                }
                Some("approx" | "approximate") => {
                    sys.cas = CasMode::Approx;
                    Ok("Approximate".into())
                }
                _ => Err(bad("exact|approx")),
            },
            "entry" => match arg.as_deref() {
                None => Ok(sys.entry.long().into()),
                Some("text" | "textbook") => {
                    sys.entry = Entry::Textbook;
                    Ok("Textbook".into())
                }
                Some("alg" | "algebraic") => {
                    sys.entry = Entry::Algebraic;
                    Ok("Algebraic".into())
                }
                Some("rpn") => {
                    sys.entry = Entry::Rpn;
                    Ok("RPN".into())
                }
                _ => Err(bad("text|alg|rpn")),
            },
            "theme" => match arg.as_deref() {
                None => Ok(if sys.is_dark() { "Dark" } else { "Light" }.into()),
                Some("light") => {
                    sys.theme = prisme_ui::LIGHT;
                    Ok("Light".into())
                }
                Some("dark") => {
                    sys.theme = prisme_ui::DARK;
                    Ok("Dark".into())
                }
                _ => Err(bad("light|dark")),
            },
            _ => {
                let ctx = Ctx { degrees: sys.angle == Angle::Deg, ans: self.ans };
                eval(line, &ctx)
                    .map(|v| {
                        self.ans = v;
                        fmt_num(v)
                    })
                    .map_err(|e| e.to_string())
            }
        };
        match out {
            Ok(s) => self.print(Kind::Output, &s),
            Err(e) => self.print(Kind::Error, &e),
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
        let line = self.history[i].clone();
        self.input.set(&line);
        AppAction::Redraw
    }
}

impl App for Shell {
    fn name(&self) -> &str {
        "Shell"
    }

    fn softkeys(&self, sys: &System) -> [&str; 6] {
        ["help", "date", "batt", sys.angle.short(), "clear", "exit"]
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
                self.run(&line, sys);
                AppAction::Redraw
            }
            Input::Changed => AppAction::Redraw,
            Input::Unhandled(_) => AppAction::None,
        }
    }

    fn softkey(&mut self, index: usize, sys: &mut System) -> AppAction {
        match index {
            0 => self.run("help", sys),
            1 => self.run("date", sys),
            2 => self.run("battery", sys),
            3 => {
                let next = if sys.angle == Angle::Rad { "angle deg" } else { "angle rad" };
                self.run(next, sys);
            }
            4 => self.run("clear", sys),
            _ => return AppAction::Exit,
        }
        AppAction::Redraw
    }

    fn draw(&self, fb: &mut Framebuffer, sys: &System) {
        let t = sys.theme;
        let _ = fb.clear(t.paper);
        let rows = ((INPUT_Y - 4 - CONTENT.top_left.y) / LINE) as usize;
        let start = self.lines.len().saturating_sub(rows);
        for (k, (kind, line)) in self.lines[start..].iter().enumerate() {
            let color = match kind {
                Kind::Command => t.muted,
                Kind::Output => t.ink,
                Kind::Error => t.accent,
            };
            let y = CONTENT.top_left.y + 3 + k as i32 * LINE;
            text(fb, line, Point::new(6, y), MonoTextStyle::new(&FONT_6X10, color));
        }
        draw_line(fb, &self.input, ">", INPUT_Y, sys);
    }
}
