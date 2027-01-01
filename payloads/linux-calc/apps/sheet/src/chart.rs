//! Charts of a range: points (scatter), lines or bars, full screen under the top bar, with
//! the Graph and Stats apps' plot keys: Enter traces (← → along a series, ↑ ↓ between
//! series), arrows pan, + and − zoom, a finger drags, a pinch zooms (by the direction of the
//! fingers, [`prisme_sdk::ui::zoom::Axes`]), Menu shows the soft keys.
//!
//! What is plotted from the range: one column is y against 1, 2, 3...; with more, the first
//! column is x and each other one a series (up to six). A first row of texts names the
//! series. Rows without a number are left out.

use prisme_sdk::embedded_graphics::primitives::{Circle, Line};
use prisme_sdk::math::format as fmt_num;
use prisme_sdk::prelude::*;
use prisme_sdk::ui::zoom::{self, Axes};
use prisme_sdk::ui::{softkeys, SOFT_H, WIDTH_I};

use crate::cell::{col_name, Pos, Range};
use crate::formula::Value;
use crate::sheet::Sheet;

const W: i32 = WIDTH_I;
/// The plot takes the panel under the top bar; the soft keys come with Menu.
const PH: i32 = HEIGHT as i32 - TOP;
/// Series at most.
pub const MAX_SERIES: usize = 6;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Kind {
    #[default]
    Scatter,
    Line,
    Bar,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Kind::Scatter => "points",
            Kind::Line => "lines",
            Kind::Bar => "bars",
        }
    }

    fn next(self) -> Kind {
        match self {
            Kind::Scatter => Kind::Line,
            Kind::Line => Kind::Bar,
            Kind::Bar => Kind::Scatter,
        }
    }
}

/// The visible part of the plane.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Win {
    pub xmin: f64,
    pub xmax: f64,
    pub ymin: f64,
    pub ymax: f64,
}

impl Win {
    fn dx(&self) -> f64 {
        (self.xmax - self.xmin) / W as f64
    }

    fn dy(&self) -> f64 {
        (self.ymax - self.ymin) / PH as f64
    }

    fn screen(&self, x: f64, y: f64) -> (f64, f64) {
        ((x - self.xmin) / self.dx(), TOP as f64 + (self.ymax - y) / self.dy())
    }

    fn plane(&self, px: f64, py: f64) -> (f64, f64) {
        (self.xmin + px * self.dx(), self.ymax - (py - TOP as f64) * self.dy())
    }

    fn zoom(&mut self, f: f64, cx: f64, cy: f64, (x, y): (bool, bool)) {
        if x {
            (self.xmin, self.xmax) = zoom::range(self.xmin, self.xmax, f, cx);
        }
        if y {
            (self.ymin, self.ymax) = zoom::range(self.ymin, self.ymax, f, cy);
        }
    }

    fn shift(&mut self, ux: f64, uy: f64) {
        self.xmin += ux;
        self.xmax += ux;
        self.ymin += uy;
        self.ymax += uy;
    }
}

/// One series: its name and its points, in the sheet's order.
#[derive(Clone, Debug, PartialEq)]
pub struct Series {
    pub name: String,
    pub pts: Vec<(f64, f64)>,
}

/// What a key did in the chart.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChartAction {
    None,
    Redraw,
    /// Back to the cells.
    Close,
}

/// A chart of a range of the sheet.
#[derive(Clone, Debug, PartialEq)]
pub struct Chart {
    pub kind: Kind,
    pub source: Range,
    /// What x is: "row" (one column) or the first column's name.
    pub x_name: String,
    pub series: Vec<Series>,
    pub win: Win,
    /// (series, point) traced.
    pub trace: Option<(usize, usize)>,
    /// The soft keys are shown.
    pub menu: bool,
    pub axes: Axes,
    /// A finger down: where it was, and whether it has dragged.
    touch: Option<(u16, u16, bool)>,
}

/// A cell's name or its heading text: what names a series.
fn heading(sheet: &Sheet, p: Pos) -> Option<String> {
    match sheet.value(p) {
        Value::Text(s) if !s.is_empty() => Some(s),
        _ => None,
    }
}

impl Chart {
    /// The chart of `r`; an error when it holds nothing to plot.
    pub fn of(sheet: &Sheet, r: Range, kind: Kind) -> Result<Chart, String> {
        let first = r.start.row;
        // A first row of texts with numbers under it names the series.
        let headed = r.rows() > 1 && (r.start.col..=r.end.col).any(|c| heading(sheet, Pos::new(first, c)).is_some());
        let rows = if headed { first + 1..=r.end.row } else { first..=r.end.row };
        let name = |c: usize| heading(sheet, Pos::new(first, c)).filter(|_| headed).unwrap_or_else(|| col_name(c));
        let num = |row: usize, c: usize| sheet.value(Pos::new(row, c)).number();
        let mut series = Vec::new();
        let x_name = if r.cols() == 1 {
            let c = r.start.col;
            let pts: Vec<(f64, f64)> =
                rows.clone().enumerate().filter_map(|(i, row)| Some(((i + 1) as f64, num(row, c)?))).collect();
            series.push(Series { name: name(c), pts });
            String::from("n")
        } else {
            let xc = r.start.col;
            for c in (xc + 1..=r.end.col).take(MAX_SERIES) {
                let pts: Vec<(f64, f64)> = rows.clone().filter_map(|row| Some((num(row, xc)?, num(row, c)?))).collect();
                series.push(Series { name: name(c), pts });
            }
            name(xc)
        };
        if series.iter().all(|s| s.pts.is_empty()) {
            return Err(format!("No numbers to plot in {}", r.name()));
        }
        let mut c = Chart {
            kind,
            source: r,
            x_name,
            series,
            win: Win { xmin: -1.0, xmax: 1.0, ymin: -1.0, ymax: 1.0 },
            trace: None,
            menu: false,
            axes: Axes::Auto,
            touch: None,
        };
        c.autoscale();
        Ok(c)
    }

    /// Fit the window to the data, with a margin; bars always show 0.
    pub fn autoscale(&mut self) {
        let pts = || self.series.iter().flat_map(|s| s.pts.iter());
        let (mut x0, mut x1) = (f64::INFINITY, f64::NEG_INFINITY);
        let (mut y0, mut y1) = (f64::INFINITY, f64::NEG_INFINITY);
        for &(x, y) in pts() {
            (x0, x1, y0, y1) = (x0.min(x), x1.max(x), y0.min(y), y1.max(y));
        }
        if !x0.is_finite() {
            return;
        }
        if self.kind == Kind::Bar {
            let half = self.slot() / 2.0;
            (x0, x1) = (x0 - half, x1 + half);
            (y0, y1) = (y0.min(0.0), y1.max(0.0));
        }
        let pad = |lo: f64, hi: f64, f: f64| {
            let span = hi - lo;
            if span <= 0.0 {
                let d = if lo == 0.0 { 1.0 } else { libm::fabs(lo) / 2.0 };
                (lo - d, hi + d)
            } else {
                (lo - span * f, hi + span * f)
            }
        };
        let (xmin, xmax) = pad(x0, x1, 0.06);
        let (ymin, ymax) = pad(y0, y1, 0.1);
        self.win = Win { xmin, xmax, ymin, ymax };
    }

    /// A bar's slot: the narrowest gap between two x values (1 when there is only one).
    fn slot(&self) -> f64 {
        let mut xs: Vec<f64> = self.series.iter().flat_map(|s| s.pts.iter().map(|p| p.0)).collect();
        xs.sort_by(f64::total_cmp);
        xs.dedup();
        let gap = xs.windows(2).map(|w| w[1] - w[0]).fold(f64::INFINITY, f64::min);
        if gap.is_finite() && gap > 0.0 {
            gap
        } else {
            1.0
        }
    }

    /// The traced point: (series, x, y).
    pub fn traced(&self) -> Option<(usize, f64, f64)> {
        let (s, i) = self.trace?;
        let &(x, y) = self.series.get(s)?.pts.get(i)?;
        Some((s, x, y))
    }

    fn readout(&self) -> Option<String> {
        let (s, x, y) = self.traced()?;
        let name = &self.series[s].name;
        Some(format!("{name}:  {} = {}   y = {}", self.x_name, short(x), short(y)))
    }

    fn first_traceable(&self) -> Option<(usize, usize)> {
        self.series.iter().position(|s| !s.pts.is_empty()).map(|s| (s, 0))
    }

    /// Keep the traced point on screen.
    fn follow(&mut self) {
        let Some((_, x, y)) = self.traced() else { return };
        let w = &mut self.win;
        let (mx, my) = ((w.xmax - w.xmin) / 2.0, (w.ymax - w.ymin) / 2.0);
        if !(w.xmin..=w.xmax).contains(&x) {
            w.shift(x - (w.xmin + mx), 0.0);
        }
        if !(w.ymin..=w.ymax).contains(&y) {
            w.shift(0.0, y - (w.ymin + my));
        }
    }

    fn zoom_by(&mut self, f: f64) {
        let w = self.win;
        let (cx, cy) = match self.traced() {
            Some((_, x, y)) => (x, y),
            None => ((w.xmin + w.xmax) / 2.0, (w.ymin + w.ymax) / 2.0),
        };
        let axes = self.axes.for_key();
        self.win.zoom(f, cx, cy, axes);
    }

    pub fn key(&mut self, k: Key) -> ChartAction {
        let w = self.win;
        let (px, py) = (w.xmax - w.xmin, w.ymax - w.ymin);
        match (k, self.trace) {
            (Key::Num, _) | (Key::Esc, None) => return ChartAction::Close,
            (Key::Esc, Some(_)) => self.trace = None,
            (Key::Menu, _) => self.menu = !self.menu,
            (Key::Enter, None) => self.trace = self.first_traceable(),
            (Key::Enter, Some(_)) => self.trace = None,
            (Key::Plus, _) => self.zoom_by(0.5),
            (Key::Minus, _) => self.zoom_by(2.0),
            (Key::Left | Key::Right, Some((s, i))) => {
                let n = self.series[s].pts.len();
                let i = if k == Key::Left { (i + n - 1) % n } else { (i + 1) % n };
                self.trace = Some((s, i));
                self.follow();
            }
            (Key::Up | Key::Down, Some((s, i))) => {
                let n = self.series.len();
                let mut t = s;
                for _ in 0..n {
                    t = if k == Key::Up { (t + n - 1) % n } else { (t + 1) % n };
                    if !self.series[t].pts.is_empty() {
                        break;
                    }
                }
                let x = self.series[s].pts.get(i).map_or(0.0, |p| p.0);
                // The point of the other series nearest in x.
                let j = self.series[t]
                    .pts
                    .iter()
                    .enumerate()
                    .min_by(|a, b| libm::fabs(a.1 .0 - x).total_cmp(&libm::fabs(b.1 .0 - x)))
                    .map_or(0, |(j, _)| j);
                self.trace = Some((t, j));
                self.follow();
            }
            (Key::Left, None) => self.win.shift(-px / 10.0, 0.0),
            (Key::Right, None) => self.win.shift(px / 10.0, 0.0),
            (Key::Up, None) => self.win.shift(0.0, py / 10.0),
            (Key::Down, None) => self.win.shift(0.0, -py / 10.0),
            _ => return ChartAction::None,
        }
        ChartAction::Redraw
    }

    /// Soft key `i` while the menu shows.
    pub fn softkey(&mut self, i: usize) -> ChartAction {
        match i {
            0 => {
                self.kind = self.kind.next();
                self.autoscale();
            }
            1 => self.autoscale(),
            2 => self.trace = if self.trace.is_some() { None } else { self.first_traceable() },
            3 => self.axes = self.axes.next(),
            4 => self.menu = false,
            5 => return ChartAction::Close,
            _ => return ChartAction::None,
        }
        ChartAction::Redraw
    }

    pub fn softkeys(&self) -> [&'static str; 6] {
        let axes = match self.axes {
            Axes::Auto => "zoom auto",
            Axes::Both => "zoom x&y",
            Axes::X => "zoom x",
            Axes::Y => "zoom y",
        };
        [self.kind.name(), "auto", "trace", axes, "hide", "cells"]
    }

    pub fn touch(&mut self, x: u16, y: u16, phase: TouchPhase) -> ChartAction {
        if !self.menu
            && phase == TouchPhase::Up
            && softkeys::hit(x, y) == Some(5)
            && !matches!(self.touch, Some((_, _, true)))
        {
            self.touch = None;
            self.menu = true;
            return ChartAction::Redraw;
        }
        match phase {
            TouchPhase::Down => {
                self.touch = Some((x, y, false));
                ChartAction::None
            }
            TouchPhase::Move => {
                let Some((lx, ly, moved)) = self.touch else { return ChartAction::None };
                let (dx, dy) = (x as i32 - lx as i32, y as i32 - ly as i32);
                if !moved && dx.abs() + dy.abs() < 4 {
                    return ChartAction::None;
                }
                let (ux, uy) = (self.win.dx(), self.win.dy());
                self.win.shift(-dx as f64 * ux, dy as f64 * uy);
                self.touch = Some((x, y, true));
                ChartAction::Redraw
            }
            TouchPhase::Up => {
                self.touch = None;
                ChartAction::None
            }
        }
    }

    pub fn pinch(&mut self, x: u16, y: u16, scale_milli: u16, spread: (u16, u16)) -> ChartAction {
        if scale_milli == 0 {
            return ChartAction::None;
        }
        let (cx, cy) = self.win.plane(x as f64, y as f64);
        self.win.zoom(1000.0 / scale_milli as f64, cx, cy, self.axes.for_pinch(spread));
        ChartAction::Redraw
    }

    fn draw_axes(&self, fb: &mut Framebuffer, sys: &System) {
        let t = sys.theme;
        let w = &self.win;
        let hair = PrimitiveStyle::with_stroke(t.hair, 1);
        let (sx, sy) = (nice_step(w.dx(), 30.0), nice_step(w.dy(), 24.0));
        let mut gx = libm::ceil(w.xmin / sx) * sx;
        while gx <= w.xmax {
            let px = w.screen(gx, 0.0).0;
            line(fb, (px, TOP as f64), (px, (TOP + PH - 1) as f64), hair);
            gx += sx;
        }
        let mut gy = libm::ceil(w.ymin / sy) * sy;
        while gy <= w.ymax {
            let py = w.screen(0.0, gy).1;
            line(fb, (0.0, py), ((W - 1) as f64, py), hair);
            gy += sy;
        }
        let axis = PrimitiveStyle::with_stroke(t.muted, 1);
        let (ox, oy) = w.screen(0.0, 0.0);
        if (0.0..W as f64).contains(&ox) {
            line(fb, (ox, TOP as f64), (ox, (TOP + PH - 1) as f64), axis);
        }
        if (TOP as f64..(TOP + PH) as f64).contains(&oy) {
            line(fb, (0.0, oy), ((W - 1) as f64, oy), axis);
        }
        let label = format!("grid x {}  y {}", fmt_num(sx), fmt_num(sy));
        let x = W - 4 - font::small_advance(&label);
        font::draw_small(fb, &label, x, TOP + 3, t.muted);
    }

    pub fn draw(&self, fb: &mut Framebuffer, sys: &System) {
        let t = sys.theme;
        fill_rect(fb, Rectangle::new(Point::new(0, TOP), Size::new(W as u32, PH as u32)), t.paper);
        self.draw_axes(fb, sys);
        let w = self.win;
        let n = self.series.len().max(1) as f64;
        let slot = self.slot();
        for (k, s) in self.series.iter().enumerate() {
            let c = color(k, sys);
            match self.kind {
                Kind::Bar => {
                    // Side by side in each slot, 80 % of it for all the series.
                    let bw = slot * 0.8 / n;
                    for &(x, y) in &s.pts {
                        let left = x - slot * 0.4 + k as f64 * bw;
                        let (x0, y0) = w.screen(left, y);
                        let (x1, y1) = w.screen(left + bw, 0.0);
                        let r = rect(x0, y0, x1, y1);
                        let _ = r.into_styled(PrimitiveStyle::with_fill(blend(c, t.paper, 0.35))).draw(fb);
                        let _ = r.into_styled(PrimitiveStyle::with_stroke(c, 1)).draw(fb);
                    }
                }
                Kind::Line => {
                    let style = PrimitiveStyle::with_stroke(c, 1);
                    for pair in s.pts.windows(2) {
                        line(fb, w.screen(pair[0].0, pair[0].1), w.screen(pair[1].0, pair[1].1), style);
                    }
                    for &(x, y) in &s.pts {
                        dot(fb, w.screen(x, y), 2, c);
                    }
                }
                Kind::Scatter => {
                    for &(x, y) in &s.pts {
                        dot(fb, w.screen(x, y), 3, c);
                    }
                }
            }
        }
        // The legend, top left: a swatch and the name of each series.
        let mut lx = 4;
        for (k, s) in self.series.iter().enumerate() {
            let c = color(k, sys);
            fill_rect(fb, Rectangle::new(Point::new(lx, TOP + 4), Size::new(5, 5)), c);
            lx = font::draw_small(fb, &s.name, lx + 7, TOP + 3, t.ink) + 8;
        }
        if let Some((_, x, y)) = self.traced() {
            let (px, py) = w.screen(x, y);
            let _ = Circle::with_center(Point::new(px as i32, py as i32), 7)
                .into_styled(PrimitiveStyle::with_stroke(t.ink, 1))
                .draw(fb);
        }
        let bottom = if self.menu { HEIGHT as i32 - SOFT_H } else { TOP + PH };
        if let Some(s) = self.readout() {
            readout(fb, &s, sys, bottom);
        }
        if !self.menu {
            menu_tab(fb, sys);
        }
    }
}

/// One colour per series; the same in both themes.
fn color(i: usize, sys: &System) -> Rgb565 {
    const BLUE: Rgb565 = Rgb565::new(6, 28, 26);
    const GREEN: Rgb565 = Rgb565::new(5, 40, 11);
    const PURPLE: Rgb565 = Rgb565::new(18, 18, 26);
    const ORANGE: Rgb565 = Rgb565::new(29, 38, 4);
    const TEAL: Rgb565 = Rgb565::new(2, 38, 20);
    [BLUE, sys.theme.accent, GREEN, PURPLE, ORANGE, TEAL][i % MAX_SERIES]
}

/// `c` mixed with the paper colour, `a` = share of `c`.
fn blend(c: Rgb565, paper: Rgb565, a: f64) -> Rgb565 {
    let mix = |x: u8, y: u8| (x as f64 * a + y as f64 * (1.0 - a)) as u8;
    Rgb565::new(mix(c.r(), paper.r()), mix(c.g(), paper.g()), mix(c.b(), paper.b()))
}

/// A grid step of 1, 2 or 5 × 10ⁿ units leaving at least `min_px` pixels between lines.
fn nice_step(units_per_px: f64, min_px: f64) -> f64 {
    let raw = units_per_px * min_px;
    let mag = libm::pow(10.0, libm::floor(libm::log10(raw)));
    [1.0, 2.0, 5.0, 10.0].into_iter().map(|m| m * mag).find(|s| *s >= raw * (1.0 - 1e-12)).unwrap_or(10.0 * mag)
}

/// Up to 6 significant digits, for the readout.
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

fn clampi(v: f64) -> i32 {
    v.clamp(-4000.0, 4000.0) as i32
}

fn line(fb: &mut Framebuffer, a: (f64, f64), b: (f64, f64), style: PrimitiveStyle<Rgb565>) {
    let _ = Line::new(Point::new(clampi(a.0), clampi(a.1)), Point::new(clampi(b.0), clampi(b.1)))
        .into_styled(style)
        .draw(fb);
}

fn dot(fb: &mut Framebuffer, (x, y): (f64, f64), size: u32, c: Rgb565) {
    if !(-4.0..W as f64 + 4.0).contains(&x) || !(TOP as f64 - 4.0..(TOP + PH) as f64 + 4.0).contains(&y) {
        return;
    }
    let h = size as i32 / 2;
    fill_rect(fb, Rectangle::new(Point::new(x as i32 - h, y as i32 - h), Size::new(size, size)), c);
}

fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> Rectangle {
    let (l, r) = (clampi(x0.min(x1)), clampi(x0.max(x1)));
    let (t, b) = (clampi(y0.min(y1)), clampi(y0.max(y1)));
    Rectangle::new(Point::new(l, t), Size::new((r - l).max(1) as u32, (b - t).max(1) as u32))
}

/// The trace line at the bottom of the plot, above the soft keys if they are shown.
fn readout(fb: &mut Framebuffer, s: &str, sys: &System, bottom: i32) {
    let t = sys.theme;
    let bw = (font::width(s) + 8).min(W - 60);
    let h = ROW + 4;
    fill_rect(fb, Rectangle::new(Point::new(2, bottom - h - 1), Size::new(bw as u32, h as u32)), t.paper);
    text(fb, s, Point::new(6, bottom - h + 2), MonoTextStyle::new(BODY, t.ink));
}

/// The Menu tab at the bottom right of a full-screen plot (HP OS).
fn menu_tab(fb: &mut Framebuffer, sys: &System) {
    let t = sys.theme;
    let w = softkeys::KEY_W;
    let r = Rectangle::new(Point::new(W - w, HEIGHT as i32 - SOFT_H), Size::new(w as u32, SOFT_H as u32));
    let _ = r.into_styled(PrimitiveStyle::with_fill(t.paper)).draw(fb);
    let _ = r.into_styled(PrimitiveStyle::with_stroke(t.hair, 1)).draw(fb);
    let x = W - w + (w - font::width("Menu")) / 2;
    text(fb, "Menu", Point::new(x, r.top_left.y + (SOFT_H - font::LH) / 2 + 1), MonoTextStyle::new(LABEL, t.ink));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sheet(rows: &[&[&str]]) -> Sheet {
        let sys = System::default();
        let mut s = Sheet::new();
        for (i, row) in rows.iter().enumerate() {
            for (j, v) in row.iter().enumerate() {
                s.set(Pos::new(i, j), v, &sys);
            }
        }
        s
    }

    #[test]
    fn one_column_is_y_against_the_row() {
        let s = sheet(&[&["Score"], &["3"], &["x"], &["5"]]);
        let c = Chart::of(&s, Range::parse("A1:A4").unwrap(), Kind::Line).unwrap();
        assert_eq!(c.series.len(), 1);
        assert_eq!(c.series[0].name, "Score", "the heading names it");
        assert_eq!(c.series[0].pts, vec![(1.0, 3.0), (3.0, 5.0)], "the text row is left out");
        assert!(c.win.ymin < 3.0 && c.win.ymax > 5.0);
    }

    #[test]
    fn the_first_column_is_x() {
        let s = sheet(&[&["1", "2", "10"], &["2", "4", "20"], &["3", "6", ""]]);
        let mut c = Chart::of(&s, Range::parse("A1:C3").unwrap(), Kind::Scatter).unwrap();
        assert_eq!(c.series.len(), 2);
        assert_eq!(c.series[0].name, "B");
        assert_eq!(c.series[1].pts, vec![(1.0, 10.0), (2.0, 20.0)]);
        assert_eq!(c.x_name, "A");
        // Trace: along, then to the other series at the nearest x.
        assert_eq!(c.key(Key::Enter), ChartAction::Redraw);
        c.key(Key::Right);
        c.key(Key::Right);
        assert_eq!(c.traced(), Some((0, 3.0, 6.0)));
        c.key(Key::Down);
        assert_eq!(c.traced(), Some((1, 2.0, 20.0)));
        assert!(c.readout().unwrap().contains("y = 20"));
        c.key(Key::Esc);
        assert_eq!(c.trace, None);
        assert_eq!(c.key(Key::Esc), ChartAction::Close);
    }

    #[test]
    fn bars_show_zero_and_zoom_keeps_its_centre() {
        let s = sheet(&[&["1", "5"], &["2", "7"]]);
        let mut c = Chart::of(&s, Range::parse("A1:B2").unwrap(), Kind::Bar).unwrap();
        assert!(c.win.ymin <= 0.0);
        assert!(c.win.xmin < 0.5 && c.win.xmax > 2.5, "room for the bars: {:?}", c.win);
        let mid = (c.win.xmin + c.win.xmax) / 2.0;
        c.key(Key::Plus);
        assert!(((c.win.xmin + c.win.xmax) / 2.0 - mid).abs() < 1e-9);
        assert!(Chart::of(&sheet(&[&["a"]]), Range::parse("A1:A3").unwrap(), Kind::Bar).is_err());
        c.softkey(0);
        assert_eq!(c.kind, Kind::Scatter);
    }
}
