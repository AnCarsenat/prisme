//! Graph: functions of `x`, with the HP Prime's three views on its own keys.
//!
//! - **Symb** — up to four functions F1–F4, each shown in textbook notation. ↑↓ choose, Enter
//!   edits (x t θ n types `x`), the "on/off" soft key hides or shows a function.
//! - **Plot** — the curves. Arrows pan, + and − zoom, **trace** follows the selected curve with
//!   ←→ and switches curve with ↑↓, showing x and y.
//! - **Num** — a table of values. ↑↓ scroll, "step+"/"step−" change the step.
//!
//! The angle mode applies (sin(x) in degrees is a long, slow wave). Esc leaves trace or editing
//! first, then the app.

#![no_std]

extern crate alloc;

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use embedded_graphics::mono_font::ascii::{FONT_6X10, FONT_7X13};
use embedded_graphics::mono_font::MonoTextStyle;
use embedded_graphics::pixelcolor::Rgb565;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::{Circle, Line, PrimitiveStyle, Rectangle};
use prisme_hal::{Event, Framebuffer, Key};
use prisme_math::{format as fmt_num, parse, Ctx, Node};
use prisme_ui::input::{draw_line, Input, TextInput};
use prisme_ui::textbook::layout;
use prisme_ui::{text, text_width, Angle, App, AppAction, System, CONTENT, WIDTH_I};

const FUNCS: usize = 4;
const TOP: i32 = CONTENT.top_left.y;
const H: i32 = CONTENT.size.height as i32;
const W: i32 = WIDTH_I;

/// The visible part of the plane.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Window {
    pub xmin: f64,
    pub xmax: f64,
    pub ymin: f64,
    pub ymax: f64,
}

impl Default for Window {
    /// x from −10 to 10, y chosen so a unit is as tall as it is wide.
    fn default() -> Self {
        let half_y = 10.0 * H as f64 / W as f64;
        Window { xmin: -10.0, xmax: 10.0, ymin: -half_y, ymax: half_y }
    }
}

impl Window {
    fn dx(&self) -> f64 {
        (self.xmax - self.xmin) / W as f64
    }

    /// Screen position of a point (may be far outside the panel).
    fn screen(&self, x: f64, y: f64) -> (f64, f64) {
        let px = (x - self.xmin) / (self.xmax - self.xmin) * W as f64;
        let py = TOP as f64 + (self.ymax - y) / (self.ymax - self.ymin) * H as f64;
        (px, py)
    }

    fn zoom(&mut self, factor: f64, cx: f64, cy: f64) {
        let (hx, hy) = ((self.xmax - self.xmin) * factor / 2.0, (self.ymax - self.ymin) * factor / 2.0);
        *self = Window { xmin: cx - hx, xmax: cx + hx, ymin: cy - hy, ymax: cy + hy };
    }

    fn pan(&mut self, fx: f64, fy: f64) {
        let (sx, sy) = ((self.xmax - self.xmin) * fx, (self.ymax - self.ymin) * fy);
        self.xmin += sx;
        self.xmax += sx;
        self.ymin += sy;
        self.ymax += sy;
    }
}

#[derive(Clone, Debug, Default)]
struct Func {
    src: String,
    tree: Option<Node>,
    on: bool,
    error: Option<String>,
}

impl Func {
    fn set(&mut self, src: &str) {
        self.src = src.trim().into();
        self.error = None;
        self.tree = None;
        if self.src.is_empty() {
            self.on = false;
            return;
        }
        match parse(&self.src) {
            Ok(t) => {
                self.tree = Some(t);
                self.on = true;
            }
            Err(e) => self.error = Some(e.to_string()),
        }
    }

    fn at(&self, x: f64, degrees: bool) -> Option<f64> {
        let ctx = Ctx { degrees, ans: 0.0, x: Some(x) };
        self.tree.as_ref()?.eval(&ctx).ok()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
    Symb,
    Plot,
    Num,
}

pub struct Graph {
    funcs: [Func; FUNCS],
    view: View,
    sel: usize,
    edit: Option<TextInput>,
    pub win: Window,
    trace: Option<f64>,
    table_x0: f64,
    table_step: f64,
    table_row: usize,
}

impl Default for Graph {
    fn default() -> Self {
        let mut g = Graph {
            funcs: Default::default(),
            view: View::Plot,
            sel: 0,
            edit: None,
            win: Window::default(),
            trace: None,
            table_x0: 0.0,
            table_step: 1.0,
            table_row: 0,
        };
        g.funcs[0].set("sin(x)");
        g.funcs[1].set("x^2/5-1");
        g
    }
}

/// One colour per function; the same in both themes.
fn color(i: usize, sys: &System) -> Rgb565 {
    const BLUE: Rgb565 = Rgb565::new(6, 28, 26);
    const GREEN: Rgb565 = Rgb565::new(5, 40, 11);
    [sys.theme.ink, sys.theme.accent, BLUE, GREEN][i % FUNCS]
}

/// A grid step of 1, 2 or 5 × 10ⁿ units that leaves at least `min_px` pixels between lines.
fn nice_step(units_per_px: f64, min_px: f64) -> f64 {
    let raw = units_per_px * min_px;
    let mag = libm::pow(10.0, libm::floor(libm::log10(raw)));
    [1.0, 2.0, 5.0, 10.0].into_iter().map(|m| m * mag).find(|s| *s >= raw).unwrap_or(10.0 * mag)
}

/// A number short enough for a table cell or the trace readout: up to 6 significant digits, so
/// a value like 0.99996 is never shown as a misleading "1".
fn short(v: f64) -> String {
    if v == 0.0 || !v.is_finite() {
        return fmt_num(v);
    }
    let mag = libm::floor(libm::log10(libm::fabs(v))) as i32;
    if !(-4..9).contains(&mag) {
        return format!("{v:.3e}").replace('e', "E");
    }
    let scale = libm::pow(10.0, (5 - mag) as f64);
    fmt_num(libm::round(v * scale) / scale)
}

impl Graph {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn view(&self) -> View {
        self.view
    }

    /// Source of function `i` (0-based).
    pub fn function(&self, i: usize) -> &str {
        &self.funcs[i].src
    }

    pub fn traced(&self) -> Option<(usize, f64)> {
        self.trace.map(|x| (self.sel, x))
    }

    /// Value of function `i` at `x`, with the angle mode.
    pub fn value(&self, i: usize, x: f64, sys: &System) -> Option<f64> {
        self.funcs[i].at(x, sys.angle == Angle::Deg)
    }

    /// Rows of the Num view: x, then the value of each function that is on.
    pub fn table(&self, rows: usize, sys: &System) -> Vec<(f64, Vec<Option<f64>>)> {
        (0..rows)
            .map(|k| {
                let x = self.table_x0 + k as f64 * self.table_step;
                let ys = (0..FUNCS).filter(|&i| self.funcs[i].on).map(|i| self.value(i, x, sys)).collect();
                (x, ys)
            })
            .collect()
    }

    fn next_on(&self, from: usize, step: isize) -> usize {
        (1..=FUNCS)
            .map(|k| (from as isize + step * k as isize).rem_euclid(FUNCS as isize) as usize)
            .find(|&i| self.funcs[i].on)
            .unwrap_or(from)
    }

    fn handle_symb(&mut self, key: Key) -> AppAction {
        if let Some(inp) = &mut self.edit {
            return match key {
                Key::Esc => {
                    self.edit = None;
                    AppAction::Redraw
                }
                _ => match inp.key(key) {
                    Input::Submit(line) => {
                        self.funcs[self.sel].set(&line);
                        self.edit = None;
                        AppAction::Redraw
                    }
                    Input::Changed => AppAction::Redraw,
                    Input::Unhandled(_) => AppAction::None,
                },
            };
        }
        match key {
            Key::Up => self.sel = (self.sel + FUNCS - 1) % FUNCS,
            Key::Down => self.sel = (self.sel + 1) % FUNCS,
            Key::Enter => self.start_edit(),
            Key::Esc => return AppAction::Exit,
            _ => return AppAction::None,
        }
        AppAction::Redraw
    }

    fn start_edit(&mut self) {
        let mut inp = TextInput::new();
        inp.set(&self.funcs[self.sel].src);
        self.edit = Some(inp);
    }

    fn handle_plot(&mut self, key: Key) -> AppAction {
        let w = self.win;
        match (key, self.trace) {
            (Key::Left, Some(x)) => self.trace = Some(x - w.dx()),
            (Key::Right, Some(x)) => self.trace = Some(x + w.dx()),
            (Key::Up, Some(_)) => self.sel = self.next_on(self.sel, -1),
            (Key::Down, Some(_)) => self.sel = self.next_on(self.sel, 1),
            (Key::Left, None) => self.win.pan(-0.1, 0.0),
            (Key::Right, None) => self.win.pan(0.1, 0.0),
            (Key::Up, None) => self.win.pan(0.0, 0.1),
            (Key::Down, None) => self.win.pan(0.0, -0.1),
            (Key::Plus, _) => self.zoom(0.5),
            (Key::Minus, _) => self.zoom(2.0),
            (Key::Enter, _) => self.toggle_trace(),
            (Key::Esc, Some(_)) => self.trace = None,
            (Key::Esc, None) => return AppAction::Exit,
            _ => return AppAction::None,
        }
        // Keep the traced point on screen.
        if let Some(x) = self.trace {
            if x < self.win.xmin || x > self.win.xmax {
                let c = (self.win.xmax - self.win.xmin) / 2.0;
                self.win.pan((x - (self.win.xmin + c)) / (2.0 * c), 0.0);
            }
        }
        AppAction::Redraw
    }

    fn zoom(&mut self, factor: f64) {
        let (cx, cy) = match self.trace {
            Some(x) => (x, (self.win.ymin + self.win.ymax) / 2.0),
            None => ((self.win.xmin + self.win.xmax) / 2.0, (self.win.ymin + self.win.ymax) / 2.0),
        };
        self.win.zoom(factor, cx, cy);
    }

    fn toggle_trace(&mut self) {
        if self.trace.take().is_none() {
            if !self.funcs[self.sel].on {
                self.sel = self.next_on(self.sel, 1);
            }
            if self.funcs[self.sel].on {
                // Start at the pixel column nearest x = 0 if visible, else the centre.
                let mid = (self.win.xmin + self.win.xmax) / 2.0;
                let x0 = if self.win.xmin < 0.0 && self.win.xmax > 0.0 { 0.0 } else { mid };
                self.trace = Some(x0);
            }
        }
    }

    const TABLE_ROW: i32 = 14;
    const TABLE_ROWS: usize = ((H - 18) / Self::TABLE_ROW) as usize;

    fn handle_num(&mut self, key: Key) -> AppAction {
        match key {
            Key::Up => {
                if self.table_row == 0 {
                    self.table_x0 -= self.table_step;
                } else {
                    self.table_row -= 1;
                }
            }
            Key::Down => {
                if self.table_row + 1 >= Self::TABLE_ROWS {
                    self.table_x0 += self.table_step;
                } else {
                    self.table_row += 1;
                }
            }
            Key::Plus => self.table_step *= 2.0,
            Key::Minus => self.table_step /= 2.0,
            Key::Esc => return AppAction::Exit,
            _ => return AppAction::None,
        }
        AppAction::Redraw
    }

    fn draw_symb(&self, fb: &mut Framebuffer, sys: &System) {
        let t = sys.theme;
        let row_h = H / FUNCS as i32;
        for (i, f) in self.funcs.iter().enumerate() {
            let y = TOP + i as i32 * row_h;
            let on_row = i == self.sel;
            if on_row {
                let _ = Rectangle::new(Point::new(0, y), Size::new(4, row_h as u32))
                    .into_styled(PrimitiveStyle::with_fill(color(i, sys)))
                    .draw(fb);
            }
            // On/off box in the function's colour.
            let boxr = Rectangle::new(Point::new(10, y + row_h / 2 - 5), Size::new(10, 10));
            let style =
                if f.on { PrimitiveStyle::with_fill(color(i, sys)) } else { PrimitiveStyle::with_stroke(t.muted, 1) };
            let _ = boxr.into_styled(style).draw(fb);
            let label = format!("F{}(x)=", i + 1);
            let lx = text(fb, &label, Point::new(28, y + row_h / 2 - 6), MonoTextStyle::new(&FONT_7X13, t.muted));
            match (&self.edit, &f.tree, &f.error) {
                (Some(inp), _, _) if on_row => draw_line(fb, inp, "", y + row_h / 2 - 6, sys),
                (_, Some(tree), _) => {
                    let l = layout(tree);
                    l.draw(fb, lx + 4, y + row_h / 2 + (l.up - l.down) / 2, t.ink);
                }
                (_, None, Some(e)) => {
                    text(fb, &f.src, Point::new(lx + 4, y + row_h / 2 - 12), MonoTextStyle::new(&FONT_7X13, t.ink));
                    text(fb, e, Point::new(lx + 4, y + row_h / 2 + 3), MonoTextStyle::new(&FONT_6X10, t.accent));
                }
                _ => {}
            }
            let _ = Line::new(Point::new(0, y + row_h - 1), Point::new(W - 1, y + row_h - 1))
                .into_styled(PrimitiveStyle::with_stroke(t.hair, 1))
                .draw(fb);
        }
    }

    fn draw_plot(&self, fb: &mut Framebuffer, sys: &System) {
        let t = sys.theme;
        let w = &self.win;
        let hair = PrimitiveStyle::with_stroke(t.hair, 1);
        // Grid.
        let step = nice_step(w.dx(), 18.0);
        let mut gx = libm::ceil(w.xmin / step) * step;
        while gx <= w.xmax {
            let px = w.screen(gx, 0.0).0 as i32;
            let _ = Line::new(Point::new(px, TOP), Point::new(px, TOP + H - 1)).into_styled(hair).draw(fb);
            gx += step;
        }
        let mut gy = libm::ceil(w.ymin / step) * step;
        while gy <= w.ymax {
            let py = w.screen(0.0, gy).1 as i32;
            let _ = Line::new(Point::new(0, py), Point::new(W - 1, py)).into_styled(hair).draw(fb);
            gy += step;
        }
        // Axes, with the grid step written at the end of the x axis.
        let axis = PrimitiveStyle::with_stroke(t.muted, 1);
        let (ox, oy) = w.screen(0.0, 0.0);
        if (0.0..W as f64).contains(&ox) {
            let _ =
                Line::new(Point::new(ox as i32, TOP), Point::new(ox as i32, TOP + H - 1)).into_styled(axis).draw(fb);
        }
        if (TOP as f64..(TOP + H) as f64).contains(&oy) {
            let _ = Line::new(Point::new(0, oy as i32), Point::new(W - 1, oy as i32)).into_styled(axis).draw(fb);
        }
        let grid_label = format!("grid {}", fmt_num(step));
        let st = MonoTextStyle::new(&FONT_6X10, t.muted);
        text(fb, &grid_label, Point::new(W - 4 - text_width(&grid_label, st), TOP + 3), st);

        // Curves, one sample per pixel column; no line across jumps (asymptotes).
        let degrees = sys.angle == Angle::Deg;
        for (i, f) in self.funcs.iter().enumerate().filter(|(_, f)| f.on) {
            let style =
                PrimitiveStyle::with_stroke(color(i, sys), if i == self.sel && self.trace.is_some() { 2 } else { 1 });
            let mut prev: Option<(i32, f64)> = None;
            for px in 0..W {
                let x = w.xmin + (px as f64 + 0.5) * w.dx();
                let cur = f.at(x, degrees).map(|y| (px, w.screen(x, y).1));
                if let (Some((x0, y0)), Some((x1, y1))) = (prev, cur) {
                    if libm::fabs(y1 - y0) < H as f64 {
                        let clamp = |v: f64| v.clamp(-4000.0, 4000.0) as i32;
                        let _ =
                            Line::new(Point::new(x0, clamp(y0)), Point::new(x1, clamp(y1))).into_styled(style).draw(fb);
                    }
                }
                prev = cur;
            }
        }

        // Trace: a ring on the curve and the coordinates.
        if let Some(x) = self.trace {
            let label = match self.value(self.sel, x, sys) {
                Some(y) => {
                    let (px, py) = w.screen(x, y);
                    let _ = Circle::with_center(Point::new(px as i32, py as i32), 7)
                        .into_styled(PrimitiveStyle::with_stroke(color(self.sel, sys), 2))
                        .draw(fb);
                    format!("F{}  x={}  y={}", self.sel + 1, short(x), short(y))
                }
                None => format!("F{}  x={}  undefined", self.sel + 1, short(x)),
            };
            let st = MonoTextStyle::new(&FONT_7X13, t.ink);
            let bw = text_width(&label, st) + 8;
            let _ = Rectangle::new(Point::new(2, TOP + H - 19), Size::new(bw as u32, 17))
                .into_styled(PrimitiveStyle::with_fill(t.paper))
                .draw(fb);
            text(fb, &label, Point::new(6, TOP + H - 17), st);
        }
    }

    fn draw_num(&self, fb: &mut Framebuffer, sys: &System) {
        let t = sys.theme;
        let on: Vec<usize> = (0..FUNCS).filter(|&i| self.funcs[i].on).collect();
        let cols = 1 + on.len();
        let cw = W / cols as i32;
        let head = MonoTextStyle::new(&FONT_6X10, t.muted);
        let y0 = TOP + 3;
        text(fb, "x", Point::new(cw - 6 - text_width("x", head), y0), head);
        for (c, &i) in on.iter().enumerate() {
            let h = format!("F{}", i + 1);
            let st = MonoTextStyle::new(&FONT_6X10, color(i, sys));
            text(fb, &h, Point::new((c as i32 + 2) * cw - 6 - text_width(&h, st), y0), st);
        }
        let hair = PrimitiveStyle::with_stroke(t.hair, 1);
        let _ = Line::new(Point::new(0, TOP + 15), Point::new(W - 1, TOP + 15)).into_styled(hair).draw(fb);
        for (r, (x, ys)) in self.table(Self::TABLE_ROWS, sys).iter().enumerate() {
            let y = TOP + 18 + r as i32 * Self::TABLE_ROW;
            let on_row = r == self.table_row;
            if on_row {
                let _ = Rectangle::new(Point::new(0, y - 1), Size::new(W as u32, Self::TABLE_ROW as u32))
                    .into_styled(PrimitiveStyle::with_fill(t.sel))
                    .draw(fb);
            }
            let ink = MonoTextStyle::new(&FONT_7X13, if on_row { t.sel_ink } else { t.ink });
            let xs = short(*x);
            text(fb, &xs, Point::new(cw - 6 - text_width(&xs, ink), y), ink);
            for (c, v) in ys.iter().enumerate() {
                let s = v.map_or("undef".to_string(), short);
                text(fb, &s, Point::new((c as i32 + 2) * cw - 6 - text_width(&s, ink), y), ink);
            }
        }
        for c in 1..cols as i32 {
            let _ = Line::new(Point::new(c * cw, TOP), Point::new(c * cw, TOP + H - 1)).into_styled(hair).draw(fb);
        }
    }
}

impl App for Graph {
    fn name(&self) -> &str {
        "Graph"
    }

    fn softkeys(&self, _: &System) -> [&str; 6] {
        match self.view {
            View::Symb if self.edit.is_some() => ["", "", "", "", "cancel", "ok"],
            View::Symb => ["edit", "on/off", "", "", "plot", "num"],
            View::Plot => {
                ["zoom+", "zoom-", if self.trace.is_some() { "untrace" } else { "trace" }, "reset", "symb", "num"]
            }
            View::Num => ["step+", "step-", "", "", "symb", "plot"],
        }
    }

    fn handle(&mut self, ev: Event, _sys: &mut System) -> AppAction {
        let Event::Key { key, pressed: true } = ev else { return AppAction::None };
        // The Prime's view keys, from any view (not while typing a function).
        if self.edit.is_none() {
            let to = match key {
                Key::Symb => Some(View::Symb),
                Key::Plot => Some(View::Plot),
                Key::Num => Some(View::Num),
                _ => None,
            };
            if let Some(v) = to {
                self.view = v;
                return AppAction::Redraw;
            }
        }
        match self.view {
            View::Symb => self.handle_symb(key),
            View::Plot => self.handle_plot(key),
            View::Num => self.handle_num(key),
        }
    }

    fn softkey(&mut self, index: usize, _sys: &mut System) -> AppAction {
        match (self.view, index) {
            (View::Symb, 4) if self.edit.is_some() => self.edit = None,
            (View::Symb, 5) if self.edit.is_some() => return self.handle_symb(Key::Enter),
            (View::Symb, 0) => self.start_edit(),
            (View::Symb, 1) => {
                let f = &mut self.funcs[self.sel];
                f.on = !f.on && f.tree.is_some();
            }
            (View::Plot, 0) => self.zoom(0.5),
            (View::Plot, 1) => self.zoom(2.0),
            (View::Plot, 2) => self.toggle_trace(),
            (View::Plot, 3) => self.win = Window::default(),
            (View::Num, 0) => self.table_step *= 2.0,
            (View::Num, 1) => self.table_step /= 2.0,
            (View::Plot | View::Num, 4) => self.view = View::Symb,
            (View::Symb, 4) | (View::Num, 5) => self.view = View::Plot,
            (View::Symb | View::Plot, 5) => self.view = View::Num,
            _ => return AppAction::None,
        }
        AppAction::Redraw
    }

    fn draw(&self, fb: &mut Framebuffer, sys: &System) {
        let _ = fb.clear(sys.theme.paper);
        match self.view {
            View::Symb => self.draw_symb(fb, sys),
            View::Plot => self.draw_plot(fb, sys),
            View::Num => self.draw_num(fb, sys),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_window_has_square_pixels() {
        let w = Window::default();
        let ux = (w.xmax - w.xmin) / W as f64;
        let uy = (w.ymax - w.ymin) / H as f64;
        assert!((ux - uy).abs() < 1e-12);
        let (px, py) = w.screen(0.0, 0.0);
        assert_eq!((px as i32, py as i32), (W / 2, TOP + H / 2));
    }

    #[test]
    fn grid_steps_are_round_numbers() {
        assert_eq!(nice_step(0.0625, 18.0), 2.0);
        assert_eq!(nice_step(0.01, 18.0), 0.2);
        assert_eq!(nice_step(1.0, 18.0), 20.0);
    }

    #[test]
    fn short_numbers_keep_six_significant_digits() {
        assert_eq!(short(libm::sin(1.5625)), "0.999966");
        assert_eq!(short(1.5625), "1.5625");
        assert_eq!(short(-0.544021110889), "-0.544021");
        assert_eq!(short(123456.789), "123457");
        assert_eq!(short(0.0), "0");
        assert_eq!(short(6.02e23), "6.020E23");
    }

    #[test]
    fn zoom_and_pan() {
        let mut w = Window::default();
        w.zoom(0.5, 0.0, 0.0);
        assert_eq!((w.xmin, w.xmax), (-5.0, 5.0));
        w.pan(0.1, 0.0);
        assert!((w.xmin - -4.0).abs() < 1e-12);
    }
}
