//! Settings, in four tabs: **Calc** (angle, CAS results, entry), **Display** (theme,
//! brightness), **System** (date, time, battery, engine, build; reset settings) and **Exam**
//! (exam mode and whether this build is an official release).
//!
//! Keys: ←→ or 1–4 change tab, ↑↓ choose a setting, Enter changes it, + and − set brightness,
//! Esc leaves. Touch: tap a tab, tap a setting (brightness: left half darker, right half
//! brighter). Reset and exam mode ask first.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use embedded_graphics::mono_font::MonoTextStyle;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::{Line, PrimitiveStyle, Rectangle};
use prisme_hal::{Event, Framebuffer, Key, TouchPhase};
use prisme_ui::build::Build;
use prisme_ui::font::LABEL;
use prisme_ui::system::{long_date, time};
use prisme_ui::{fill_rect, text, text_width, App, AppAction, System, CONTENT, WIDTH_I};

const TOP: i32 = CONTENT.top_left.y;
const TAB_H: i32 = prisme_ui::font::LROW + 6;
const ROW_H: i32 = prisme_ui::font::ROW + 3;
const ROWS_TOP: i32 = TOP + TAB_H + 4;
const TABS: [&str; 4] = ["Calc", "Display", "System", "Exam"];

/// Apps blocked in exam mode, by name (the launcher enforces it).
pub const EXAM_BLOCKED: [&str; 5] = ["CAS", "Python", "Shell", "Editor", "Files"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    Angle,
    Cas,
    Entry,
    Theme,
    Brightness,
    Reset,
    Exam,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Ask {
    Reset,
    EnterExam,
    LeaveExam,
}

pub struct Settings {
    tab: usize,
    sel: usize,
    ask: Option<Ask>,
    cas_engine: String,
    build: Build,
}

/// One line of a tab: a setting you can change, or information.
enum Row {
    Act(Action, &'static str, String),
    Info(&'static str, String),
    Note(String),
    /// A note that is a warning (accent colour, every wrapped line).
    Warn(String),
}

impl Settings {
    /// `build`: what this firmware is (pass `prisme_ui::build::this()`).
    pub fn new(cas_engine: &str, build: Build) -> Self {
        Self { tab: 0, sel: 0, ask: None, cas_engine: cas_engine.into(), build }
    }

    fn rows(&self, sys: &System) -> Vec<Row> {
        let on_off = |b: bool| String::from(if b { "On" } else { "Off" });
        match self.tab {
            0 => alloc::vec![
                Row::Act(Action::Angle, "Angle measure", sys.angle.long().into()),
                Row::Act(Action::Cas, "CAS results", sys.cas.long().into()),
                Row::Act(Action::Entry, "Entry", sys.entry.long().into()),
                Row::Note("Angle: trigonometry in radians or degrees.".into()),
                Row::Note("CAS: exact (sqrt(2)) or decimal (1.41421).".into()),
                Row::Note("Entry: textbook 2D, one line, RPN or RPN+.".into()),
            ],
            1 => alloc::vec![
                Row::Act(Action::Theme, "Theme", if sys.is_dark() { "Dark" } else { "Light" }.into()),
                Row::Act(Action::Brightness, "Brightness", format!("{}%", sys.brightness)),
                Row::Note("Brightness: + and -, or tap the left or right half.".into()),
            ],
            2 => alloc::vec![
                Row::Info("Date", sys.clock.map(|c| long_date(&c)).unwrap_or_else(|| "-".into())),
                Row::Info("Time", sys.clock.map(|c| time(&c)).unwrap_or_else(|| "-".into())),
                Row::Info(
                    "Battery",
                    sys.battery
                        .map(|b| format!("{}%, {}", b.percent, if b.charging { "charging" } else { "on battery" }))
                        .unwrap_or_else(|| "-".into()),
                ),
                Row::Info("CAS engine", self.cas_engine.clone()),
                Row::Info("Build", self.build.describe()),
                Row::Act(Action::Reset, "Reset settings", "Reset".into()),
                Row::Note("Reset: angle, CAS, entry, theme, brightness.".into()),
            ],
            _ => {
                let verdict = if self.build.is_official() {
                    Row::Note("This build is the latest official release.".into())
                } else {
                    Row::Warn("Not the latest official release: not valid for exams.".into())
                };
                alloc::vec![
                    Row::Act(Action::Exam, "Exam mode", on_off(sys.exam)),
                    Row::Info("Build", self.build.describe()),
                    verdict,
                    Row::Note(format!("Blocked in exam mode: {}.", EXAM_BLOCKED.join(", "))),
                    Row::Note("Check your exam's rules before using custom firmware.".into()),
                ]
            }
        }
    }

    /// Each row with its top y; notes wrap to the screen width (so they take more than one line).
    fn layout(&self, sys: &System) -> Vec<(i32, Row)> {
        const NOTE_LINE: i32 = prisme_ui::font::LROW;
        const COLS: usize = ((WIDTH_I - 20) / prisme_ui::font::LW) as usize;
        let mut y = ROWS_TOP;
        let mut out = Vec::new();
        for r in self.rows(sys) {
            match r {
                Row::Note(s) => {
                    for line in wrap(&s, COLS) {
                        out.push((y, Row::Note(line)));
                        y += NOTE_LINE;
                    }
                }
                Row::Warn(s) => {
                    for line in wrap(&s, COLS) {
                        out.push((y, Row::Warn(line)));
                        y += NOTE_LINE;
                    }
                }
                other => {
                    out.push((y, other));
                    y += ROW_H;
                }
            }
        }
        out
    }

    fn actions(&self, sys: &System) -> Vec<Action> {
        self.rows(sys).into_iter().filter_map(|r| if let Row::Act(a, ..) = r { Some(a) } else { None }).collect()
    }

    fn act(&mut self, a: Action, sys: &mut System, up: bool) {
        match a {
            Action::Angle => sys.angle = sys.angle.toggled(),
            Action::Cas => sys.cas = sys.cas.toggled(),
            Action::Entry => sys.entry = sys.entry.toggled(),
            Action::Theme => sys.toggle_theme(),
            Action::Brightness => {
                sys.brightness =
                    if up { (sys.brightness + 10).min(100) } else { sys.brightness.saturating_sub(10).max(10) };
            }
            Action::Reset => self.ask = Some(Ask::Reset),
            Action::Exam => self.ask = Some(if sys.exam { Ask::LeaveExam } else { Ask::EnterExam }),
        }
    }

    fn confirm(&mut self, sys: &mut System) {
        match self.ask.take() {
            Some(Ask::Reset) => sys.reset_settings(),
            Some(Ask::EnterExam) => sys.exam = true,
            Some(Ask::LeaveExam) => sys.exam = false,
            None => {}
        }
    }

    fn set_tab(&mut self, t: usize) {
        self.tab = t % TABS.len();
        self.sel = 0;
        self.ask = None;
    }
}

impl App for Settings {
    fn name(&self) -> &str {
        "Settings"
    }

    fn softkeys(&self, _: &System) -> [&str; 6] {
        if self.ask.is_some() {
            ["", "", "", "", "cancel", "ok"]
        } else {
            ["", "", "", "", "", "back"]
        }
    }

    fn handle(&mut self, ev: Event, sys: &mut System) -> AppAction {
        if self.ask.is_some() {
            match ev {
                Event::Key { key: Key::Enter, pressed: true } => self.confirm(sys),
                Event::Key { key: Key::Esc, pressed: true } => self.ask = None,
                _ => return AppAction::None,
            }
            return AppAction::Redraw;
        }
        let actions = self.actions(sys);
        let current = actions.get(self.sel).copied();
        match ev {
            Event::Key { key, pressed: true } => match key {
                Key::Left => self.set_tab(self.tab + TABS.len() - 1),
                Key::Right => self.set_tab(self.tab + 1),
                Key::Up if !actions.is_empty() => self.sel = (self.sel + actions.len() - 1) % actions.len(),
                Key::Down if !actions.is_empty() => self.sel = (self.sel + 1) % actions.len(),
                Key::Enter => {
                    if let Some(a) = current {
                        self.act(a, sys, true);
                    }
                }
                Key::Plus if current == Some(Action::Brightness) => self.act(Action::Brightness, sys, true),
                Key::Minus if current == Some(Action::Brightness) => self.act(Action::Brightness, sys, false),
                Key::Esc => return AppAction::Exit,
                k => match k.digit() {
                    Some(d @ 1..=4) => self.set_tab(d as usize - 1),
                    _ => return AppAction::None,
                },
            },
            Event::Touch { x, y, phase: TouchPhase::Up } => {
                if (y as i32) < TOP + TAB_H {
                    self.set_tab(x as usize * TABS.len() / WIDTH_I as usize);
                    return AppAction::Redraw;
                }
                let y = y as i32;
                let hit = self.layout(sys).into_iter().find_map(|(ry, r)| match r {
                    Row::Act(a, ..) if (ry - 2..ry - 2 + ROW_H).contains(&y) => Some(a),
                    _ => None,
                });
                let Some(a) = hit else { return AppAction::None };
                self.sel = actions.iter().position(|b| *b == a).unwrap_or(0);
                self.act(a, sys, x as i32 >= WIDTH_I / 2);
            }
            _ => return AppAction::None,
        }
        AppAction::Redraw
    }

    fn softkey(&mut self, index: usize, sys: &mut System) -> AppAction {
        match (self.ask.is_some(), index) {
            (true, 4) => self.ask = None,
            (true, 5) => self.confirm(sys),
            (false, 5) => return AppAction::Exit,
            _ => return AppAction::None,
        }
        AppAction::Redraw
    }

    fn draw(&self, fb: &mut Framebuffer, sys: &System) {
        let t = sys.theme;
        let _ = fb.clear(t.paper);
        let hair = PrimitiveStyle::with_stroke(t.hair, 1);
        // Tabs.
        let tw = WIDTH_I / TABS.len() as i32;
        for (i, name) in TABS.iter().enumerate() {
            let x = i as i32 * tw;
            let on = i == self.tab;
            let st = MonoTextStyle::new(LABEL, if on { t.ink } else { t.muted });
            text(fb, name, Point::new(x + (tw - text_width(name, st)) / 2, TOP + 3), st);
            if on {
                fill_rect(
                    fb,
                    Rectangle::new(Point::new(x + 8, TOP + TAB_H - 3), Size::new((tw - 16) as u32, 2)),
                    t.accent,
                );
            }
        }
        let _ = Line::new(Point::new(0, TOP + TAB_H - 1), Point::new(WIDTH_I - 1, TOP + TAB_H - 1))
            .into_styled(hair)
            .draw(fb);

        // Rows.
        let mut act_index = 0;
        for (y, r) in self.layout(sys).iter() {
            let y = *y;
            match r {
                Row::Act(a, label, value) => {
                    let on = act_index == self.sel;
                    act_index += 1;
                    if on {
                        fill_rect(
                            fb,
                            Rectangle::new(Point::new(0, y - 2), Size::new(WIDTH_I as u32, ROW_H as u32)),
                            t.sel,
                        );
                    }
                    let st = MonoTextStyle::new(LABEL, if on { t.sel_ink } else { t.ink });
                    text(fb, label, Point::new(10, y + 1), st);
                    if *a == Action::Brightness {
                        // A small bar, then the value.
                        let (bx, bw) = (WIDTH_I - 110, 60);
                        let _ = Rectangle::new(Point::new(bx, y + 2), Size::new(bw as u32, 7))
                            .into_styled(PrimitiveStyle::with_stroke(if on { t.sel_ink } else { t.muted }, 1))
                            .draw(fb);
                        let fillw = (bw - 4) * sys.brightness as i32 / 100;
                        fill_rect(
                            fb,
                            Rectangle::new(Point::new(bx + 2, y + 4), Size::new(fillw.max(1) as u32, 3)),
                            if on { t.sel_ink } else { t.ink },
                        );
                    }
                    text(fb, value, Point::new(WIDTH_I - 10 - text_width(value, st), y + 1), st);
                }
                Row::Info(label, value) => {
                    let st = MonoTextStyle::new(LABEL, t.ink);
                    text(fb, label, Point::new(10, y + 1), MonoTextStyle::new(LABEL, t.muted));
                    text(fb, value, Point::new(WIDTH_I - 10 - text_width(value, st), y + 1), st);
                }
                Row::Note(s) => {
                    text(fb, s, Point::new(10, y + 1), MonoTextStyle::new(LABEL, t.muted));
                }
                Row::Warn(s) => {
                    text(fb, s, Point::new(10, y + 1), MonoTextStyle::new(LABEL, t.accent));
                }
            }
        }

        // A question, at the bottom.
        if let Some(ask) = self.ask {
            let q = match ask {
                Ask::Reset => "Reset all settings to their defaults?",
                Ask::EnterExam => "Enter exam mode? Some apps will be blocked.",
                Ask::LeaveExam => "Leave exam mode?",
            };
            let y = TOP + CONTENT.size.height as i32 - 16;
            fill_rect(fb, Rectangle::new(Point::new(0, y - 3), Size::new(WIDTH_I as u32, ROW_H as u32)), t.paper);
            text(fb, q, Point::new(10, y), MonoTextStyle::new(LABEL, t.accent));
        }
    }
}

/// Split `s` into lines of at most `cols` characters, at spaces.
fn wrap(s: &str, cols: usize) -> Vec<String> {
    let mut lines = Vec::new();
    let mut cur = String::new();
    for word in s.split(' ') {
        if !cur.is_empty() && cur.chars().count() + 1 + word.chars().count() > cols {
            lines.push(core::mem::take(&mut cur));
        }
        if !cur.is_empty() {
            cur.push(' ');
        }
        cur.push_str(word);
    }
    if !cur.is_empty() {
        lines.push(cur);
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wrapping() {
        assert_eq!(wrap("aa bb cc", 5), ["aa bb", "cc"]);
        assert_eq!(wrap("short", 50), ["short"]);
    }
}
