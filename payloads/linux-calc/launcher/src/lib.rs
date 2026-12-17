//! Pr1sme home screen — "paper" design.
//!
//! Thin top bar (logo, time, date, angle and CAS modes, battery), a hairline grid of square app
//! cells (5 × 3, 64 px), and a bottom line describing the selection. Light theme by default,
//! dark available.
//!
//! Keyboard-first: arrows move, **digits 1–8 open an app directly**, Enter opens the selected one,
//! On suspends (the calculator's "off", ADR-0003). Touch: tap a cell. Runs unchanged on the
//! simulator, the headless test backend and the device, through `prisme-hal` (ADR-0010).

#![no_std]

pub mod icons;
pub mod theme;

use core::fmt::Write as _;

use embedded_graphics::mono_font::ascii::{FONT_6X10, FONT_6X13, FONT_7X13_BOLD};
use embedded_graphics::mono_font::MonoTextStyle;
use embedded_graphics::pixelcolor::Rgb565;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::{Line, PrimitiveStyle, Rectangle};
use embedded_graphics::text::{Alignment, Baseline, Text, TextStyleBuilder};
use prisme_hal::{Battery, Clock, Event, Framebuffer, Key, Platform, TouchPhase, WIDTH};

pub use theme::{Theme, DARK, LIGHT};

/// The apps on the home screen, in grid order. Digit `n` opens the `n`-th.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AppId {
    Cas,
    Calc,
    Graph,
    Python,
    Editor,
    Files,
    Settings,
    About,
}

struct AppInfo {
    id: AppId,
    name: &'static str,
    about: &'static str,
    icon: icons::Bitmap,
}

const APPS: [AppInfo; 8] = [
    AppInfo { id: AppId::Cas, name: "CAS", about: "symbolic algebra", icon: icons::CAS },
    AppInfo { id: AppId::Calc, name: "Calc", about: "numeric, RPN or algebraic", icon: icons::CALC },
    AppInfo { id: AppId::Graph, name: "Graph", about: "functions and plots", icon: icons::GRAPH },
    AppInfo { id: AppId::Python, name: "Python", about: "scripts and REPL", icon: icons::PYTHON },
    AppInfo { id: AppId::Editor, name: "Editor", about: "code and notes", icon: icons::EDITOR },
    AppInfo { id: AppId::Files, name: "Files", about: "programs and data", icon: icons::FILES },
    AppInfo { id: AppId::Settings, name: "Settings", about: "modes, theme, power", icon: icons::SETTINGS },
    AppInfo { id: AppId::About, name: "About", about: "Pr1sme, versions", icon: icons::ABOUT },
];

// Layout. The grid fills the width exactly: 5 × 64 = 320.
const BAR_H: i32 = 14;
const CELL: i32 = 64;
const COLS: usize = 5;
const GRID_ROWS: i32 = 3;
const GRID_TOP: i32 = BAR_H;
const GRID_BOTTOM: i32 = GRID_TOP + GRID_ROWS * CELL;

/// What the caller should do after an event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    None,
    Redraw,
    Launch(AppId),
    Suspend,
}

/// Calculation modes shown in the top bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Modes {
    pub angle: &'static str,
    pub cas: &'static str,
}

impl Default for Modes {
    fn default() -> Self {
        Self { angle: "RAD", cas: "EXACT" }
    }
}

/// Home screen state.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Launcher {
    selected: usize,
    pub theme: Theme,
    pub modes: Modes,
}

impl Launcher {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_theme(theme: Theme) -> Self {
        Self { theme, ..Self::default() }
    }

    pub fn selected(&self) -> AppId {
        APPS[self.selected].id
    }

    /// Top-left corner of cell `i`.
    fn cell(i: usize) -> Point {
        Point::new((i % COLS) as i32 * CELL, GRID_TOP + (i / COLS) as i32 * CELL)
    }

    /// Which app cell is at (x, y), if any.
    pub fn hit(x: u16, y: u16) -> Option<usize> {
        let (x, y) = (x as i32, y as i32);
        if !(GRID_TOP..GRID_BOTTOM).contains(&y) || x >= WIDTH as i32 {
            return None;
        }
        let i = ((y - GRID_TOP) / CELL) as usize * COLS + (x / CELL) as usize;
        (i < APPS.len()).then_some(i)
    }

    pub fn handle(&mut self, ev: Event) -> Action {
        match ev {
            Event::Key { key, pressed: true } => self.key(key),
            Event::Touch { x, y, phase: TouchPhase::Up } => match Self::hit(x, y) {
                Some(i) => {
                    self.selected = i;
                    Action::Launch(APPS[i].id)
                }
                None => Action::None,
            },
            _ => Action::None,
        }
    }

    fn key(&mut self, key: Key) -> Action {
        let n = APPS.len();
        let i = self.selected;
        let target = match key {
            Key::Left => (i + n - 1) % n,
            Key::Right => (i + 1) % n,
            // Up/down stay in the column; rows without an app there are skipped.
            Key::Down => (1..=GRID_ROWS as usize)
                .map(|k| (i + k * COLS) % (COLS * GRID_ROWS as usize))
                .find(|&j| j < n)
                .unwrap_or(i),
            Key::Up => (1..=GRID_ROWS as usize)
                .map(|k| (i + (GRID_ROWS as usize - k) * COLS) % (COLS * GRID_ROWS as usize))
                .find(|&j| j < n)
                .unwrap_or(i),
            Key::Enter => return Action::Launch(APPS[i].id),
            Key::On => return Action::Suspend,
            k => {
                return match k.digit() {
                    Some(d) if (1..=n as u8).contains(&d) => {
                        self.selected = d as usize - 1;
                        Action::Launch(APPS[self.selected].id)
                    }
                    _ => Action::None,
                }
            }
        };
        if target == i {
            Action::None
        } else {
            self.selected = target;
            Action::Redraw
        }
    }

    pub fn draw(&self, fb: &mut Framebuffer, battery: Option<Battery>, clock: Option<Clock>) {
        let t = self.theme;
        let _ = fb.clear(t.paper);
        top_bar(fb, &t, self.modes, battery, clock);

        // Cells.
        let center = TextStyleBuilder::new().alignment(Alignment::Center).baseline(Baseline::Top).build();
        for (i, app) in APPS.iter().enumerate() {
            let at = Self::cell(i);
            let on = i == self.selected;
            let (ink, muted) = if on { (t.sel_ink, t.sel_ink) } else { (t.ink, t.muted) };
            if on {
                fill(fb, Rectangle::new(at, Size::new(CELL as u32, CELL as u32)), t.sel);
            }
            let mut digit = FixedStr::<2>::new();
            let _ = write!(digit, "{}", i + 1);
            let _ = Text::with_baseline(
                digit.as_str(),
                at + Point::new(5, 4),
                MonoTextStyle::new(&FONT_6X10, muted),
                Baseline::Top,
            )
            .draw(fb);
            icons::draw(fb, app.icon, at + Point::new((CELL - 12) / 2, 19), ink, t.accent);
            let _ = Text::with_text_style(
                app.name,
                at + Point::new(CELL / 2, 40),
                MonoTextStyle::new(&FONT_6X13, ink),
                center,
            )
            .draw(fb);
        }

        // Hairline grid.
        let hair = PrimitiveStyle::with_stroke(t.hair, 1);
        for c in 1..COLS as i32 {
            let _ = Line::new(Point::new(c * CELL, GRID_TOP), Point::new(c * CELL, GRID_BOTTOM - 1))
                .into_styled(hair)
                .draw(fb);
        }
        for r in 1..=GRID_ROWS {
            let y = GRID_TOP + r * CELL;
            let _ = Line::new(Point::new(0, y), Point::new(WIDTH as i32 - 1, y)).into_styled(hair).draw(fb);
        }

        // Bottom line: what the selection is, and how to open things.
        let app = &APPS[self.selected];
        let y = GRID_BOTTOM + 10;
        let x =
            Text::with_baseline(app.name, Point::new(6, y), MonoTextStyle::new(&FONT_7X13_BOLD, t.ink), Baseline::Top)
                .draw(fb)
                .map_or(6, |p| p.x);
        let _ = Text::with_baseline(
            app.about,
            Point::new(x + 8, y + 2),
            MonoTextStyle::new(&FONT_6X10, t.muted),
            Baseline::Top,
        )
        .draw(fb);
        let right = TextStyleBuilder::new().alignment(Alignment::Right).baseline(Baseline::Top).build();
        let _ = Text::with_text_style(
            "1-8 open",
            Point::new(WIDTH as i32 - 6, y + 2),
            MonoTextStyle::new(&FONT_6X10, t.muted),
            right,
        )
        .draw(fb);
    }
}

fn fill(fb: &mut Framebuffer, r: Rectangle, c: Rgb565) {
    let _ = r.into_styled(PrimitiveStyle::with_fill(c)).draw(fb);
}

const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

/// Top bar shared by every screen: logo, time and date left; modes and battery right.
pub fn top_bar(fb: &mut Framebuffer, t: &Theme, modes: Modes, battery: Option<Battery>, clock: Option<Clock>) {
    let small = MonoTextStyle::new(&FONT_6X10, t.ink);
    let muted = MonoTextStyle::new(&FONT_6X10, t.muted);
    let ty = 2;
    icons::draw(fb, icons::LOGO, Point::new(5, 3), t.ink, t.accent);
    if let Some(c) = clock {
        let mut s = FixedStr::<8>::new();
        let _ = write!(s, "{:02}:{:02}", c.hour, c.minute);
        let x = Text::with_baseline(s.as_str(), Point::new(24, ty), small, Baseline::Top).draw(fb).map_or(24, |p| p.x);
        let mut d = FixedStr::<8>::new();
        let month = MONTHS.get(c.month.saturating_sub(1) as usize).unwrap_or(&"");
        let _ = write!(d, "{} {}", c.day, month);
        let _ = Text::with_baseline(d.as_str(), Point::new(x + 6, ty), muted, Baseline::Top).draw(fb);
    }

    // Right side, laid out right to left: battery glyph, percent, CAS mode, angle mode.
    let mut x = WIDTH as i32 - 5;
    if let Some(b) = battery {
        // 14×7 battery outline with a fill proportional to charge.
        let body = Rectangle::new(Point::new(x - 13, 4), Size::new(12, 7));
        let _ = body.into_styled(PrimitiveStyle::with_stroke(t.ink, 1)).draw(fb);
        fill(fb, Rectangle::new(Point::new(x - 1, 6), Size::new(1, 3)), t.ink);
        let w = (b.percent.min(100) as u32 * 8).div_ceil(100);
        let level = if b.percent <= 15 && !b.charging { t.accent } else { t.ink };
        fill(fb, Rectangle::new(Point::new(x - 11, 6), Size::new(w, 3)), level);
        x -= 17;
        let mut s = FixedStr::<6>::new();
        let _ = write!(s, "{}%{}", b.percent, if b.charging { "+" } else { "" });
        x = draw_right(fb, s.as_str(), x, ty, small) - 10;
    }
    x = draw_right(fb, modes.cas, x, ty, muted) - 8;
    draw_right(fb, modes.angle, x, ty, muted);

    let _ = Line::new(Point::new(0, BAR_H - 1), Point::new(WIDTH as i32 - 1, BAR_H - 1))
        .into_styled(PrimitiveStyle::with_stroke(t.hair, 1))
        .draw(fb);
}

/// Draw right-aligned at `right`; returns the left edge of the text.
fn draw_right(fb: &mut Framebuffer, s: &str, right: i32, y: i32, st: MonoTextStyle<'_, Rgb565>) -> i32 {
    let width = s.len() as i32 * st.font.character_size.width as i32;
    let _ = Text::with_baseline(s, Point::new(right - width, y), st, Baseline::Top).draw(fb);
    right - width
}

/// Placeholder for apps that don't exist yet.
fn draw_placeholder(fb: &mut Framebuffer, l: &Launcher, app: AppId, battery: Option<Battery>, clock: Option<Clock>) {
    let t = l.theme;
    let info = APPS.iter().find(|a| a.id == app).expect("every AppId is in APPS");
    let _ = fb.clear(t.paper);
    top_bar(fb, &t, l.modes, battery, clock);
    let center = TextStyleBuilder::new().alignment(Alignment::Center).baseline(Baseline::Top).build();
    icons::draw(fb, info.icon, Point::new(154, 92), t.ink, t.accent);
    let _ = Text::with_text_style(info.name, Point::new(160, 112), MonoTextStyle::new(&FONT_7X13_BOLD, t.ink), center)
        .draw(fb);
    let _ = Text::with_text_style(
        "not built yet  -  Esc: back",
        Point::new(160, 132),
        MonoTextStyle::new(&FONT_6X10, t.muted),
        center,
    )
    .draw(fb);
}

/// The launcher's main loop. Returns when the platform closes.
pub fn run<P: Platform>(p: &mut P, theme: Theme) {
    let mut home = Launcher::with_theme(theme);
    let mut open: Option<AppId> = None;
    let mut dirty = true;
    let mut shown_minute = None;
    while p.is_open() {
        let clock = p.clock();
        // Redraw when the minute changes so the clock stays right.
        if clock.map(|c| (c.hour, c.minute)) != shown_minute {
            dirty = true;
        }
        if dirty {
            let battery = p.battery();
            match open {
                None => home.draw(p.framebuffer(), battery, clock),
                Some(app) => draw_placeholder(p.framebuffer(), &home, app, battery, clock),
            }
            p.present();
            shown_minute = clock.map(|c| (c.hour, c.minute));
            dirty = false;
        }
        // Wake up at least every second to keep the clock current.
        let Some(ev) = p.next_event(Some(1000)) else { continue };
        if let Event::Key { key: Key::On, pressed: true } = ev {
            suspend(p);
            dirty = true;
            continue;
        }
        match open {
            Some(_) => {
                if let Event::Key { key: Key::Esc | Key::Apps, pressed: true } = ev {
                    open = None;
                    dirty = true;
                }
            }
            None => match home.handle(ev) {
                Action::None | Action::Suspend => {}
                Action::Redraw => dirty = true,
                Action::Launch(app) => {
                    open = Some(app);
                    dirty = true;
                }
            },
        }
    }
}

/// "Off": backlight down, suspend to RAM, backlight up on resume.
fn suspend<P: Platform>(p: &mut P) {
    p.set_backlight(0);
    p.suspend();
    p.set_backlight(255);
}

/// Tiny fixed-capacity string for formatting without an allocator.
struct FixedStr<const N: usize> {
    buf: [u8; N],
    len: usize,
}

impl<const N: usize> FixedStr<N> {
    const fn new() -> Self {
        Self { buf: [0; N], len: 0 }
    }

    fn as_str(&self) -> &str {
        core::str::from_utf8(&self.buf[..self.len]).unwrap_or("")
    }
}

impl<const N: usize> core::fmt::Write for FixedStr<N> {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        let b = s.as_bytes();
        if self.len + b.len() > N {
            return Err(core::fmt::Error);
        }
        self.buf[self.len..self.len + b.len()].copy_from_slice(b);
        self.len += b.len();
        Ok(())
    }
}
