//! Graph: plot any kind of equation, with the HP Prime's three views on its own keys.
//!
//! - **Symb** — up to four lines, each shown in textbook notation. The kind comes from how a line
//!   is written ([`equation`]): `sin(x)`, `r=2cos(3t)`, `(cos(t),sin(t))`, `x^2+y^2=16`,
//!   `y<sin(x)`. ↑↓ choose, Enter edits (x t θ n types `x`, or `t` in polar and parametric lines),
//!   the on/off soft key hides a line. Touch: tap a line to select it, tap again to edit, tap the
//!   box to hide or show it.
//! - **Plot** — the curves; inequalities shaded. Arrows pan, + and − zoom, Enter traces y = f(x)
//!   curves (←→ along, ↑↓ between). **Fcn** (soft key or Menu, digits 1–7): root, intersection,
//!   extremum, slope, y-intercept, signed area, reset view. **Zoom** (soft key, digits 1–8): in,
//!   out, x in/out, y in/out, square, and the zoom axes ([`Axes`]: auto, x&y, x, y; also the soft
//!   key next to it), which + and − and the pinch follow. Touch: drag to pan, pinch (mouse wheel
//!   in the simulator) to zoom — in auto, fingers side by side zoom x, one above the other y —,
//!   tap a curve to trace it there.
//! - **Num** — a table of the y = f(x) lines. ↑↓ or drag scroll, step+/step− change the step.
//!
//! The angle mode applies everywhere. Esc closes a menu, leaves trace or editing, then the app.
//!
//! **Clipboard** ([`prisme_ui::clipboard`]): in a Symb line being edited, Shift+arrows select,
//! Shift+Help cuts, Shift+View copies, Shift+Menu pastes; on a Symb line chosen (not edited),
//! Shift+View copies it and Shift+Menu edits it with the clipboard in its place. The setup
//! form's fields too.

#![no_std]

extern crate alloc;

pub mod analysis;
pub mod equation;

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use embedded_graphics::mono_font::MonoTextStyle;
use embedded_graphics::pixelcolor::Rgb565;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::{Circle, Line, PrimitiveStyle, Rectangle};
use prisme_hal::{Event, Framebuffer, Key, TouchPhase};
use prisme_math::format as fmt_num;
use prisme_ui::form::{Field, Form, FormAction, Value};
use prisme_ui::input::{draw_line_in, tap_line_in, Alpha, Input, TextInput};
use prisme_ui::softkeys;
pub use prisme_ui::zoom::Axes;
use prisme_ui::{text, text_width, Angle, App, AppAction, System, CONTENT, WIDTH_I};

use crate::equation::{difference, full_turn, radians, Equation};
use prisme_ui::font::{BODY, LABEL};

/// Height of one Symb line; the list scrolls past what fits.
/// Tall enough for a fraction in an equation.
/// One line per equation: shown as typed (linear), as HP OS lists them.
pub const SYMB_ROW: i32 = prisme_ui::font::ROW + 8;
const SYMB_ROWS: usize = ((H - prisme_ui::HELP_H) / SYMB_ROW) as usize;
/// Function columns shown at once in Num; ←→ scroll the rest.
const NUM_COLS: usize = 4;
const TOP: i32 = CONTENT.top_left.y;
const H: i32 = CONTENT.size.height as i32;
/// The plot uses the whole screen under the top bar (HP OS); the soft keys come with Menu.
const PH: i32 = prisme_hal::HEIGHT as i32 - TOP;
const W: i32 = WIDTH_I;

/// Left edge of the equation in Symb row `i` (after its "F1:" label), drawn or typed.
fn symb_text_x(i: usize) -> i32 {
    26 + prisme_ui::font::width(&format!("F{}:", i + 1)) + 4
}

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
        let half_y = 10.0 * PH as f64 / W as f64;
        Window { xmin: -10.0, xmax: 10.0, ymin: -half_y, ymax: half_y }
    }
}

impl Window {
    fn dx(&self) -> f64 {
        (self.xmax - self.xmin) / W as f64
    }

    fn dy(&self) -> f64 {
        (self.ymax - self.ymin) / PH as f64
    }

    /// Screen position of a point (may be far outside the panel).
    fn screen(&self, x: f64, y: f64) -> (f64, f64) {
        ((x - self.xmin) / self.dx(), TOP as f64 + (self.ymax - y) / self.dy())
    }

    /// Plane position of a screen point.
    fn plane(&self, px: f64, py: f64) -> (f64, f64) {
        (self.xmin + px * self.dx(), self.ymax - (py - TOP as f64) * self.dy())
    }

    /// Scale both axes by `factor` keeping (cx, cy) at the same place on screen.
    #[cfg(test)]
    fn zoom(&mut self, factor: f64, cx: f64, cy: f64) {
        self.zoom_axes(factor, cx, cy, (true, true));
    }

    /// Scale the axes chosen (x, y) by `factor` keeping (cx, cy) at the same place on screen;
    /// never flipped nor collapsed ([`prisme_ui::zoom::range`]).
    fn zoom_axes(&mut self, factor: f64, cx: f64, cy: f64, (x, y): (bool, bool)) {
        if x {
            (self.xmin, self.xmax) = prisme_ui::zoom::range(self.xmin, self.xmax, factor, cx);
        }
        if y {
            (self.ymin, self.ymax) = prisme_ui::zoom::range(self.ymin, self.ymax, factor, cy);
        }
    }

    /// Square pixels again (a unit as tall as it is wide), keeping x and the middle of y.
    fn square(&mut self) {
        let mid = (self.ymin + self.ymax) / 2.0;
        let half = self.dx() * PH as f64 / 2.0;
        (self.ymin, self.ymax) = (mid - half, mid + half);
    }

    fn shift(&mut self, ux: f64, uy: f64) {
        self.xmin += ux;
        self.xmax += ux;
        self.ymin += uy;
        self.ymax += uy;
    }
}

#[derive(Clone, Debug, Default)]
struct Func {
    src: String,
    eq: Option<Equation>,
    on: bool,
    error: Option<String>,
}

impl Func {
    fn set(&mut self, src: &str) {
        self.src = src.trim().into();
        self.error = None;
        self.eq = None;
        self.on = false;
        if self.src.is_empty() {
            return;
        }
        match equation::read(&self.src) {
            Ok(eq) => {
                self.eq = Some(eq);
                self.on = true;
            }
            Err(e) => self.error = Some(e),
        }
    }

    /// y = f(x) for function lines; `None` for other kinds or where undefined.
    fn at(&self, x: f64, degrees: bool) -> Option<f64> {
        match &self.eq {
            Some(Equation::Function(f)) => f.eval(&equation::ctx(degrees, Some(x), None, None)).ok(),
            _ => None,
        }
    }

    fn is_function(&self) -> bool {
        matches!(self.eq, Some(Equation::Function(_)))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
    Symb,
    Plot,
    Num,
}

/// The Fcn menu, like the Prime's.
const FCN: [&str; 7] = ["Root", "Intersection", "Extremum", "Slope", "y-intercept", "Signed area", "Reset view"];

/// The Zoom menu, like the Prime's: the last line shows and cycles the zoom axes.
const ZOOM: [&str; 7] = ["In", "Out", "X in", "X out", "Y in", "Y out", "Square"];
/// The Zoom menu's last line, per mode.
fn zoom_line(a: Axes) -> &'static str {
    match a {
        Axes::Auto => "Axes: auto (pinch)",
        Axes::Both => "Axes: x & y",
        Axes::X => "Axes: x only",
        Axes::Y => "Axes: y only",
    }
}

/// A menu over the plot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PlotMenu {
    Fcn,
    Zoom,
}

pub struct Graph {
    /// Any number of lines; the last one is always empty, ready for a new equation.
    funcs: Vec<Func>,
    symb_first: usize,
    num_first: usize,
    view: View,
    sel: usize,
    edit: Option<TextInput>,
    pub win: Window,
    trace: Option<f64>,
    table_x0: f64,
    table_step: f64,
    table_row: usize,
    /// Fcn or Zoom menu open, with its selected item.
    menu: Option<(PlotMenu, usize)>,
    /// What + and −, the Zoom menu and the pinch zoom (not persisted).
    zoom: Axes,
    /// Fcn item chosen, run once the angle mode is known (after the event).
    pending: Option<usize>,
    /// Result of the last analysis, shown in the readout.
    info: Option<String>,
    /// Signed area: the first x, and once done the shaded interval.
    area_mark: Option<f64>,
    area: Option<(f64, f64)>,
    /// Touch: last position and whether the finger has moved (a drag, not a tap).
    touch: Option<(u16, u16, bool)>,
    /// Plot view: soft keys shown (Menu); hidden by default, the plot is full screen.
    plot_menu: bool,
    /// Shift was pressed: Symb/Plot/Num open their setup forms.
    shift: bool,
    /// A setup form open over a view (Shift+Symb / Plot / Num).
    setup: Option<(View, Form)>,
    /// Angle measure for this app (Symbolic Setup); `None`: the system's.
    angle: Option<Angle>,
    grid: bool,
    axes: bool,
}

impl Default for Graph {
    fn default() -> Self {
        let mut g = Graph {
            funcs: Vec::new(),
            symb_first: 0,
            num_first: 0,
            view: View::Plot,
            sel: 0,
            edit: None,
            win: Window::default(),
            trace: None,
            table_x0: 0.0,
            table_step: 1.0,
            table_row: 0,
            menu: None,
            zoom: Axes::default(),
            pending: None,
            info: None,
            area_mark: None,
            area: None,
            touch: None,
            plot_menu: false,
            shift: false,
            setup: None,
            angle: None,
            grid: true,
            axes: true,
        };
        g.set_function(0, "sin(x)");
        g.set_function(1, "x^2/5-1");
        g
    }
}

/// One colour per line; the same in both themes.
fn color(i: usize, sys: &System) -> Rgb565 {
    const BLUE: Rgb565 = Rgb565::new(6, 28, 26);
    const GREEN: Rgb565 = Rgb565::new(5, 40, 11);
    const PURPLE: Rgb565 = Rgb565::new(18, 18, 26);
    const ORANGE: Rgb565 = Rgb565::new(29, 38, 4);
    const TEAL: Rgb565 = Rgb565::new(2, 38, 20);
    [sys.theme.ink, sys.theme.accent, BLUE, GREEN, PURPLE, ORANGE, TEAL][i % 7]
}

/// `c` mixed with the paper colour, `a` = share of `c` (for shading).
fn blend(c: Rgb565, paper: Rgb565, a: f64) -> Rgb565 {
    let mix = |x: u8, y: u8| (x as f64 * a + y as f64 * (1.0 - a)) as u8;
    Rgb565::new(mix(c.r(), paper.r()), mix(c.g(), paper.g()), mix(c.b(), paper.b()))
}

/// A grid step of 1, 2 or 5 × 10ⁿ units that leaves at least `min_px` pixels between lines.
fn nice_step(units_per_px: f64, min_px: f64) -> f64 {
    let raw = units_per_px * min_px;
    let mag = libm::pow(10.0, libm::floor(libm::log10(raw)));
    [1.0, 2.0, 5.0, 10.0].into_iter().map(|m| m * mag).find(|s| *s >= raw).unwrap_or(10.0 * mag)
}

/// A number short enough for a table cell or the readout: up to 6 significant digits, so a value
/// like 0.99996 is never shown as a misleading "1".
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

fn line(fb: &mut Framebuffer, a: (f64, f64), b: (f64, f64), style: PrimitiveStyle<Rgb565>) {
    let c = |v: f64| v.clamp(-4000.0, 4000.0) as i32;
    let _ = Line::new(Point::new(c(a.0), c(a.1)), Point::new(c(b.0), c(b.1))).into_styled(style).draw(fb);
}

impl Graph {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn view(&self) -> View {
        self.view
    }

    /// Source of line `i` (0-based).
    pub fn function(&self, i: usize) -> &str {
        &self.funcs[i].src
    }

    /// The kind of line `i`, if it parsed.
    pub fn kind(&self, i: usize) -> Option<&'static str> {
        self.funcs[i].eq.as_ref().map(Equation::kind)
    }

    /// Replace line `i`, as if typed in Symb (the list grows as needed).
    pub fn set_function(&mut self, i: usize, src: &str) {
        while self.funcs.len() <= i {
            self.funcs.push(Func::default());
        }
        self.funcs[i].set(src);
        self.ensure_blank();
    }

    /// Add equations as Calc's and the CAS's `graph(...)` asks ([`prisme_ui::request`]): each in
    /// the first empty line (the one at the end, if no other), switched on; one already there
    /// (spaces and a leading `y=` aside) is switched on rather than added twice. All or nothing:
    /// an equation that does not read adds none. Says what was done, "x^2 added (F3)".
    pub fn add_equations(&mut self, exprs: &[String]) -> Result<String, String> {
        if exprs.is_empty() {
            return Err("graph: give an equation, graph(x^2)".into());
        }
        for e in exprs {
            equation::read(e).map_err(|why| format!("graph: {e}: {why}"))?;
        }
        let key = |s: &str| {
            let s: String = s.chars().filter(|c| !c.is_whitespace()).collect();
            s.strip_prefix("y=").map(String::from).unwrap_or(s)
        };
        let mut said = Vec::new();
        for e in exprs {
            let e = e.trim();
            if let Some(i) = self.funcs.iter().position(|f| !f.src.is_empty() && key(&f.src) == key(e)) {
                self.funcs[i].on = self.funcs[i].eq.is_some();
                said.push(format!("{e} is F{} already", i + 1));
                continue;
            }
            let i = self.funcs.iter().position(|f| f.src.is_empty()).unwrap_or(self.funcs.len());
            self.set_function(i, e);
            said.push(format!("{e} added (F{})", i + 1));
        }
        Ok(said.join(", "))
    }

    /// Number of lines, including the empty one at the end.
    pub fn lines(&self) -> usize {
        self.funcs.len()
    }

    /// Keep exactly one empty line at the end, for the next equation.
    fn ensure_blank(&mut self) {
        while self.funcs.len() > 1
            && self.funcs.last().is_some_and(|f| f.src.is_empty())
            && self.funcs[self.funcs.len() - 2].src.is_empty()
        {
            self.funcs.pop();
        }
        if !self.funcs.last().is_some_and(|f| f.src.is_empty()) {
            self.funcs.push(Func::default());
        }
        self.sel = self.sel.min(self.funcs.len() - 1);
    }

    fn delete_line(&mut self) {
        if self.sel + 1 < self.funcs.len() {
            self.funcs.remove(self.sel);
            self.ensure_blank();
            self.keep_symb_visible();
        }
    }

    fn keep_symb_visible(&mut self) {
        if self.sel < self.symb_first {
            self.symb_first = self.sel;
        }
        if self.sel >= self.symb_first + SYMB_ROWS {
            self.symb_first = self.sel + 1 - SYMB_ROWS;
        }
    }

    pub fn traced(&self) -> Option<(usize, f64)> {
        self.trace.map(|x| (self.sel, x))
    }

    /// The last analysis result, as shown on screen.
    pub fn info(&self) -> Option<&str> {
        self.info.as_deref()
    }

    /// Value of line `i` at `x` (y = f(x) lines only), with the angle mode.
    pub fn value(&self, i: usize, x: f64, sys: &System) -> Option<f64> {
        self.funcs[i].at(x, self.degrees(sys))
    }

    /// Rows of the Num view: x, then the value of each y = f(x) line that is on.
    pub fn table(&self, rows: usize, sys: &System) -> Vec<(f64, Vec<Option<f64>>)> {
        (0..rows)
            .map(|k| {
                let x = self.table_x0 + k as f64 * self.table_step;
                let ys = self.table_columns().into_iter().map(|i| self.value(i, x, sys)).collect();
                (x, ys)
            })
            .collect()
    }

    fn table_columns(&self) -> Vec<usize> {
        (0..self.funcs.len()).filter(|&i| self.funcs[i].on && self.funcs[i].is_function()).collect()
    }

    fn next_function(&self, from: usize, step: isize) -> usize {
        let n = self.funcs.len();
        (1..=n)
            .map(|k| (from as isize + step * k as isize).rem_euclid(n as isize) as usize)
            .find(|&i| self.funcs[i].on && self.funcs[i].is_function())
            .unwrap_or(from)
    }

    fn go(&mut self, v: View) -> AppAction {
        self.view = v;
        self.menu = None;
        AppAction::Redraw
    }

    /// Degrees, from this app's Symbolic Setup or the system.
    fn degrees(&self, sys: &System) -> bool {
        self.angle.unwrap_or(sys.angle) == Angle::Deg
    }

    /// The setup form of a view, on the current values.
    fn setup_form(&self, v: View) -> Form {
        let d = Window::default();
        match v {
            View::Symb => {
                let i = match self.angle {
                    None => 0,
                    Some(Angle::Rad) => 1,
                    Some(Angle::Deg) => 2,
                };
                Form::new(alloc::vec![Field::choice(
                    "Angle Measure",
                    "Choose angle measure",
                    &["System", "Radians", "Degrees"],
                    i
                )
                .with_default(Value::Choice(0))])
            }
            View::Plot => Form::new(alloc::vec![
                Field::number("X min", "Enter minimum horizontal value", self.win.xmin)
                    .with_default(Value::Number(d.xmin)),
                Field::number("X max", "Enter maximum horizontal value", self.win.xmax)
                    .with_default(Value::Number(d.xmax)),
                Field::number("Y min", "Enter minimum vertical value", self.win.ymin)
                    .with_default(Value::Number(d.ymin)),
                Field::number("Y max", "Enter maximum vertical value", self.win.ymax)
                    .with_default(Value::Number(d.ymax)),
                Field::toggle("Grid", "Show the grid", self.grid).with_default(Value::Toggle(true)),
                Field::toggle("Axes", "Show the axes", self.axes).with_default(Value::Toggle(true)),
            ]),
            View::Num => Form::new(alloc::vec![
                Field::number("Num Start", "Enter starting value for table", self.table_x0)
                    .with_default(Value::Number(0.0)),
                Field::number("Num Step", "Enter increment between rows", self.table_step)
                    .with_default(Value::Number(1.0)),
            ]),
        }
    }

    /// Take the setup form's values (ignoring ranges that make no sense).
    fn apply_setup(&mut self) {
        let Some((v, f)) = &self.setup else { return };
        match v {
            View::Symb => self.angle = [None, Some(Angle::Rad), Some(Angle::Deg)][f.choice("Angle Measure").min(2)],
            View::Plot => {
                let (a, b, c, d) = (f.number("X min"), f.number("X max"), f.number("Y min"), f.number("Y max"));
                if a < b && c < d {
                    self.win = Window { xmin: a, xmax: b, ymin: c, ymax: d };
                }
                self.grid = f.toggle("Grid");
                self.axes = f.toggle("Axes");
            }
            View::Num => {
                self.table_x0 = f.number("Num Start");
                let step = f.number("Num Step");
                if step.is_finite() && step != 0.0 {
                    self.table_step = step;
                }
            }
        }
    }

    fn key(&mut self, key: Key) -> AppAction {
        if self.setup.is_some() {
            return self.key_setup(key);
        }
        // The Prime's view keys, from any view (not while typing a line); with Shift, their setup.
        if self.edit.is_none() {
            if key == Key::Shift {
                self.shift = !self.shift;
                return AppAction::None;
            }
            let shift = core::mem::take(&mut self.shift);
            let v = match key {
                Key::Symb => Some(View::Symb),
                Key::Plot => Some(View::Plot),
                Key::Num => Some(View::Num),
                _ => None,
            };
            if let Some(v) = v {
                if shift {
                    self.setup = Some((v, self.setup_form(v)));
                    return AppAction::Redraw;
                }
                return self.go(v);
            }
        }
        match self.view {
            View::Symb => self.handle_symb(key),
            View::Plot => self.handle_plot(key),
            View::Num => self.handle_num(key),
        }
    }

    // ---- Symb ----

    fn start_edit(&mut self) {
        let mut inp = TextInput::new();
        inp.set(&self.funcs[self.sel].src);
        self.edit = Some(inp);
    }

    fn handle_symb(&mut self, key: Key) -> AppAction {
        if let Some(inp) = &mut self.edit {
            if key == Key::Xttn && inp.alpha == Alpha::Off && !inp.shift {
                // The variable of this kind of line, as on the Prime.
                let t = inp.text().trim_start();
                let var = if t.starts_with("r=") || t.starts_with('(') { "t" } else { "x" };
                inp.type_text(var);
                return AppAction::Redraw;
            }
            if key == Key::Esc && !inp.selecting() {
                self.edit = None;
                return AppAction::Redraw;
            }
            return match inp.key(key) {
                Input::Submit(line) => {
                    self.funcs[self.sel].set(&line);
                    self.ensure_blank();
                    self.edit = None;
                    AppAction::Redraw
                }
                Input::Changed => AppAction::Redraw,
                Input::Unhandled(_) => AppAction::None,
            };
        }
        match key {
            Key::Up => {
                let n = self.funcs.len();
                self.sel = (self.sel + n - 1) % n;
                self.keep_symb_visible();
            }
            Key::Down => {
                self.sel = (self.sel + 1) % self.funcs.len();
                self.keep_symb_visible();
            }
            Key::Enter => self.start_edit(),
            Key::Esc => return AppAction::Exit,
            _ => return AppAction::None,
        }
        AppAction::Redraw
    }

    fn touch_symb(&mut self, x: u16, y: u16, phase: TouchPhase) -> AppAction {
        if phase != TouchPhase::Up {
            return AppAction::None;
        }
        let row = self.symb_first + ((y as i32 - TOP).max(0) / SYMB_ROW) as usize;
        if let Some(inp) = &mut self.edit {
            // On the line being typed: the cursor goes where the tap lands.
            if row == self.sel && x >= 24 {
                tap_line_in(inp, "", symb_text_x(row), W - 7, x as i32);
                return AppAction::Redraw;
            }
            return AppAction::None;
        }
        if row >= self.funcs.len() {
            return AppAction::None;
        }
        if x < 24 {
            let f = &mut self.funcs[row];
            f.on = !f.on && f.eq.is_some();
        } else if row == self.sel {
            // Edit it, the cursor where the tap landed on the text as it was shown (from its
            // start, not scrolled to the end).
            self.start_edit();
            if let Some(inp) = &mut self.edit {
                inp.set_cursor(0);
                tap_line_in(inp, "", symb_text_x(row), W - 7, x as i32);
            }
        }
        self.sel = row;
        AppAction::Redraw
    }

    // ---- Setup forms ----

    fn key_setup(&mut self, key: Key) -> AppAction {
        // The view keys leave the setup for their view, as on HP OS.
        let go = match key {
            Key::Symb => Some(View::Symb),
            Key::Plot => Some(View::Plot),
            Key::Num => Some(View::Num),
            _ => None,
        };
        if key == Key::Shift {
            self.shift = !self.shift;
            return AppAction::None;
        }
        let shift = core::mem::take(&mut self.shift);
        if let Some(v) = go {
            self.apply_setup();
            if shift {
                self.setup = Some((v, self.setup_form(v)));
                return AppAction::Redraw;
            }
            self.setup = None;
            return self.go(v);
        }
        let Some((_, form)) = &mut self.setup else { return AppAction::None };
        let a = form.handle(Event::Key { key, pressed: true }, &System::default());
        self.form_action(a)
    }

    fn form_action(&mut self, a: FormAction) -> AppAction {
        match a {
            FormAction::None => AppAction::None,
            FormAction::Redraw => AppAction::Redraw,
            FormAction::Changed => {
                self.apply_setup();
                AppAction::Redraw
            }
            FormAction::Close => {
                self.apply_setup();
                self.setup = None;
                AppAction::Redraw
            }
        }
    }

    // ---- Plot ----

    fn handle_plot(&mut self, key: Key) -> AppAction {
        if let Some((m, i)) = self.menu {
            return self.handle_menu(key, m, i);
        }
        let w = self.win;
        match (key, self.trace) {
            (Key::Left, Some(x)) => self.trace = Some(x - w.dx()),
            (Key::Right, Some(x)) => self.trace = Some(x + w.dx()),
            (Key::Up, Some(_)) => self.sel = self.next_function(self.sel, -1),
            (Key::Down, Some(_)) => self.sel = self.next_function(self.sel, 1),
            (Key::Left, None) => self.win.shift(-(w.xmax - w.xmin) / 10.0, 0.0),
            (Key::Right, None) => self.win.shift((w.xmax - w.xmin) / 10.0, 0.0),
            (Key::Up, None) => self.win.shift(0.0, (w.ymax - w.ymin) / 10.0),
            (Key::Down, None) => self.win.shift(0.0, -(w.ymax - w.ymin) / 10.0),
            (Key::Plus, _) => self.zoom_center(0.5, self.zoom.for_key()),
            (Key::Minus, _) => self.zoom_center(2.0, self.zoom.for_key()),
            (Key::Enter, _) => self.toggle_trace(),
            (Key::Menu, _) => {
                self.plot_menu = !self.plot_menu;
                return AppAction::Redraw;
            }
            (Key::Esc, Some(_)) => self.trace = None,
            (Key::Esc, None) => return AppAction::Exit,
            _ => return AppAction::None,
        }
        // Moving on clears a result, except while choosing the end of an area.
        if self.area_mark.is_none() {
            self.info = None;
        }
        self.keep_trace_visible();
        AppAction::Redraw
    }

    fn keep_trace_visible(&mut self) {
        if let Some(x) = self.trace {
            if x < self.win.xmin || x > self.win.xmax {
                let mid = (self.win.xmin + self.win.xmax) / 2.0;
                self.win.shift(x - mid, 0.0);
            }
        }
    }

    /// Zoom the axes chosen around the middle of the view, or the traced x.
    fn zoom_center(&mut self, factor: f64, axes: (bool, bool)) {
        let cy = (self.win.ymin + self.win.ymax) / 2.0;
        let cx = self.trace.unwrap_or((self.win.xmin + self.win.xmax) / 2.0);
        self.win.zoom_axes(factor, cx, cy, axes);
    }

    /// The axes + and −, the pinch and the zoom-axes soft key use.
    pub fn zoom_axes(&self) -> Axes {
        self.zoom
    }

    fn toggle_trace(&mut self) {
        if self.trace.take().is_some() {
            self.info = None;
            return;
        }
        if !(self.funcs[self.sel].on && self.funcs[self.sel].is_function()) {
            self.sel = self.next_function(self.sel, 1);
        }
        if self.funcs[self.sel].on && self.funcs[self.sel].is_function() {
            let mid = (self.win.xmin + self.win.xmax) / 2.0;
            self.trace = Some(if self.win.xmin < 0.0 && self.win.xmax > 0.0 { 0.0 } else { mid });
        }
    }

    /// The lines of a menu over the plot.
    fn menu_items(&self, m: PlotMenu) -> Vec<&'static str> {
        match m {
            PlotMenu::Fcn => FCN.to_vec(),
            PlotMenu::Zoom => ZOOM.iter().copied().chain([zoom_line(self.zoom)]).collect(),
        }
    }

    fn handle_menu(&mut self, key: Key, m: PlotMenu, i: usize) -> AppAction {
        let n = self.menu_items(m).len();
        match key {
            Key::Up => self.menu = Some((m, (i + n - 1) % n)),
            Key::Down => self.menu = Some((m, (i + 1) % n)),
            Key::Enter => self.choose(m, i),
            Key::Esc | Key::Menu => self.menu = None,
            k => match prisme_ui::menu::pick(k) {
                Some(i) if i < n => self.choose(m, i),
                _ => return AppAction::None,
            },
        }
        AppAction::Redraw
    }

    /// Open the menu `m`, or close it if it is the one open.
    fn toggle_menu(&mut self, m: PlotMenu) {
        self.menu = match self.menu {
            Some((open, _)) if open == m => None,
            _ => Some((m, 0)),
        };
    }

    fn choose(&mut self, m: PlotMenu, item: usize) {
        self.menu = None;
        match m {
            PlotMenu::Fcn => self.pending = Some(item),
            PlotMenu::Zoom => self.zoom_item(item),
        }
    }

    /// Zoom menu line `item`. The axes line cycles the mode and leaves the menu open on it.
    fn zoom_item(&mut self, item: usize) {
        let (both, x, y) = ((true, true), (true, false), (false, true));
        match item {
            0 => self.zoom_center(0.5, both),
            1 => self.zoom_center(2.0, both),
            2 => self.zoom_center(0.5, x),
            3 => self.zoom_center(2.0, x),
            4 => self.zoom_center(0.5, y),
            5 => self.zoom_center(2.0, y),
            6 => self.win.square(),
            _ => {
                self.zoom = self.zoom.next();
                self.menu = Some((PlotMenu::Zoom, ZOOM.len()));
                return;
            }
        }
        if self.area_mark.is_none() {
            self.info = None;
        }
        self.keep_trace_visible();
    }

    /// Run Fcn item `item` on the selected y = f(x) line, near the traced x.
    fn analyse(&mut self, item: usize, sys: &System) {
        let deg = self.degrees(sys);
        if item == 6 {
            self.win = Window::default();
            self.info = None;
            self.area = None;
            self.area_mark = None;
            return;
        }
        if !(self.funcs[self.sel].on && self.funcs[self.sel].is_function()) {
            self.sel = self.next_function(self.sel, 1);
        }
        let f = &self.funcs[self.sel];
        if !(f.on && f.is_function()) {
            self.info = Some("Fcn needs a y = f(x) line".into());
            return;
        }
        let x0 = self.trace.unwrap_or((self.win.xmin + self.win.xmax) / 2.0);
        let (lo, hi) = (self.win.xmin, self.win.xmax);
        let fx = |x: f64| f.at(x, deg);
        let name = format!("F{}", self.sel + 1);
        let at = |label: &str, x: f64| format!("{label}  x={}  y={}", short(x), fx(x).map_or("undef".into(), short));
        let (to, msg): (Option<f64>, String) = match item {
            0 => match analysis::root_near(&fx, x0, lo, hi, W as usize) {
                Some(x) => (Some(x), at("Root", x)),
                None => (None, format!("{name}: no root in view")),
            },
            1 => {
                let best = (0..self.funcs.len())
                    .filter(|&j| j != self.sel && self.funcs[j].on && self.funcs[j].is_function())
                    .filter_map(|j| {
                        let g = &self.funcs[j];
                        let h = |x: f64| Some(fx(x)? - g.at(x, deg)?);
                        analysis::root_near(&h, x0, lo, hi, W as usize).map(|x| (j, x))
                    })
                    .min_by(|a, b| libm::fabs(a.1 - x0).total_cmp(&libm::fabs(b.1 - x0)));
                match best {
                    Some((j, x)) => (Some(x), at(&format!("{name}=F{}", j + 1), x)),
                    None => (None, format!("{name}: no intersection in view")),
                }
            }
            2 => match analysis::extremum_near(&fx, x0, lo, hi, W as usize) {
                Some((x, max)) => (Some(x), at(if max { "Maximum" } else { "Minimum" }, x)),
                None => (None, format!("{name}: no extremum in view")),
            },
            3 => (
                Some(x0),
                analysis::slope(&fx, x0)
                    .map_or("Slope: undefined".into(), |m| format!("Slope at x={}: {}", short(x0), short(m))),
            ),
            4 => match fx(0.0) {
                Some(y) => (Some(0.0), format!("y-intercept  y={}", short(y))),
                None => (None, format!("{name}: undefined at x=0")),
            },
            _ => match self.area_mark.take() {
                None => {
                    self.area_mark = Some(x0);
                    self.area = None;
                    (Some(x0), "Area from here: move, then Fcn 6 again".into())
                }
                Some(a) => {
                    self.area = Some((a.min(x0), a.max(x0)));
                    let v = analysis::area(&fx, a, x0);
                    (
                        Some(x0),
                        v.map_or("Area: undefined in the interval".into(), |v| {
                            format!("Area {}..{} = {}", short(a), short(x0), short(v))
                        }),
                    )
                }
            },
        };
        if let Some(x) = to {
            self.trace = Some(x);
            self.keep_trace_visible();
        }
        self.info = Some(msg);
    }

    fn touch_plot(&mut self, x: u16, y: u16, phase: TouchPhase, sys: &System) -> AppAction {
        if let Some((m, _)) = self.menu {
            if phase == TouchPhase::Up {
                let items = self.menu_items(m);
                let (mx, my, mw, mrow) = menu_geom(m, &items);
                let row = (y as i32 - (my + 3)) / mrow;
                let inside = (mx..mx + mw).contains(&(x as i32)) && y as i32 >= my + 3;
                if inside && (0..items.len() as i32).contains(&row) {
                    self.choose(m, row as usize);
                } else {
                    self.menu = None;
                }
                return AppAction::Redraw;
            }
            return AppAction::None;
        }
        // The Menu tab, bottom right, while the soft keys are hidden.
        if !self.plot_menu
            && phase == TouchPhase::Up
            && softkeys::hit(x, y) == Some(5)
            && !matches!(self.touch, Some((_, _, true)))
        {
            self.touch = None;
            self.plot_menu = true;
            return AppAction::Redraw;
        }
        match phase {
            TouchPhase::Down => {
                self.touch = Some((x, y, false));
                AppAction::None
            }
            TouchPhase::Move => {
                let Some((lx, ly, moved)) = self.touch else { return AppAction::None };
                let (dx, dy) = (x as i32 - lx as i32, y as i32 - ly as i32);
                if !moved && dx.abs() + dy.abs() < 4 {
                    return AppAction::None;
                }
                // The plane follows the finger.
                self.win.shift(-dx as f64 * self.win.dx(), dy as f64 * self.win.dy());
                self.touch = Some((x, y, true));
                AppAction::Redraw
            }
            TouchPhase::Up => {
                if !matches!(self.touch.take(), Some((_, _, true))) {
                    self.tap_curve(x, y, sys);
                }
                AppAction::Redraw
            }
        }
    }

    /// Tap: trace the y = f(x) curve under the finger, or leave trace when tapping empty space.
    fn tap_curve(&mut self, x: u16, y: u16, sys: &System) {
        let (wx, _) = self.win.plane(x as f64, y as f64);
        let deg = self.degrees(sys);
        let hit = (0..self.funcs.len())
            .filter(|&i| self.funcs[i].on && self.funcs[i].is_function())
            .filter_map(|i| {
                let py = self.win.screen(wx, self.funcs[i].at(wx, deg)?).1;
                let d = libm::fabs(py - y as f64);
                (d < 14.0).then_some((i, d))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1));
        match hit {
            Some((i, _)) => {
                self.sel = i;
                self.trace = Some(wx);
            }
            None => self.trace = None,
        }
        self.info = None;
    }

    // ---- Num ----

    const TABLE_ROW: i32 = prisme_ui::font::ROW + 3;
    /// Below the column titles.
    const TABLE_TOP: i32 = prisme_ui::font::LROW + 6;
    const TABLE_ROWS: usize = ((H - Self::TABLE_TOP) / Self::TABLE_ROW) as usize;

    fn scroll_table(&mut self, rows: i32) {
        for _ in 0..rows.abs() {
            if rows < 0 {
                if self.table_row == 0 {
                    self.table_x0 -= self.table_step;
                } else {
                    self.table_row -= 1;
                }
            } else if self.table_row + 1 >= Self::TABLE_ROWS {
                self.table_x0 += self.table_step;
            } else {
                self.table_row += 1;
            }
        }
    }

    fn handle_num(&mut self, key: Key) -> AppAction {
        match key {
            Key::Up => self.scroll_table(-1),
            Key::Down => self.scroll_table(1),
            Key::Left => self.num_first = self.num_first.saturating_sub(1),
            Key::Right => {
                let max = self.table_columns().len().saturating_sub(NUM_COLS);
                self.num_first = (self.num_first + 1).min(max);
            }
            Key::Plus => self.table_step *= 2.0,
            Key::Minus => self.table_step /= 2.0,
            Key::Esc => return AppAction::Exit,
            _ => return AppAction::None,
        }
        AppAction::Redraw
    }

    fn touch_num(&mut self, y: u16, phase: TouchPhase) -> AppAction {
        match phase {
            TouchPhase::Down => {
                self.touch = Some((0, y, false));
                AppAction::None
            }
            TouchPhase::Move => {
                let Some((_, ly, _)) = self.touch else { return AppAction::None };
                let rows = (ly as i32 - y as i32) / Self::TABLE_ROW;
                if rows == 0 {
                    return AppAction::None;
                }
                // Dragging up brings later rows, like scrolling a list.
                self.table_x0 += rows as f64 * self.table_step;
                self.touch = Some((0, (ly as i32 - rows * Self::TABLE_ROW) as u16, true));
                AppAction::Redraw
            }
            TouchPhase::Up => {
                if !matches!(self.touch.take(), Some((_, _, true))) {
                    let row = (y as i32 - TOP - Self::TABLE_TOP) / Self::TABLE_ROW;
                    if (0..Self::TABLE_ROWS as i32).contains(&row) {
                        self.table_row = row as usize;
                    }
                }
                AppAction::Redraw
            }
        }
    }

    // ---- drawing ----

    fn draw_symb(&self, fb: &mut Framebuffer, sys: &System) {
        let t = sys.theme;
        let row_h = SYMB_ROW;
        let muted = MonoTextStyle::new(BODY, t.muted);
        for (i, f) in self.funcs.iter().enumerate().skip(self.symb_first).take(SYMB_ROWS) {
            let y = TOP + (i - self.symb_first) as i32 * row_h;
            let mid = y + row_h / 2;
            if i == self.sel {
                let _ = Rectangle::new(Point::new(0, y), Size::new(4, row_h as u32))
                    .into_styled(PrimitiveStyle::with_fill(color(i, sys)))
                    .draw(fb);
            }
            let boxr = Rectangle::new(Point::new(10, mid - 4), Size::new(8, 8));
            let style =
                if f.on { PrimitiveStyle::with_fill(color(i, sys)) } else { PrimitiveStyle::with_stroke(t.muted, 1) };
            let _ = boxr.into_styled(style).draw(fb);
            // Label, equation and kind share one baseline: the equation's.
            let name = format!("F{}:", i + 1);
            let lx = symb_text_x(i);
            let body_up = BODY.baseline as i32;
            let label_up = LABEL.baseline as i32;
            let text_base = mid - prisme_ui::font::CH / 2 + body_up;
            let base = match (&self.edit, &f.eq, &f.error) {
                (Some(inp), _, _) if i == self.sel => {
                    draw_line_in(fb, inp, "", lx, W - 7, text_base - body_up, sys);
                    text_base
                }
                (_, Some(eq), _) => {
                    // As typed, on one line; cut with an ellipsis if longer than the field.
                    let base = text_base;
                    let room = W - 8 - lx - text_width(eq.kind(), MonoTextStyle::new(LABEL, t.muted)) - 8;
                    let n = prisme_ui::font::fit(&f.src, room);
                    let shown: String = if n < f.src.chars().count() {
                        f.src.chars().take(n.saturating_sub(1)).chain(core::iter::once('.')).collect()
                    } else {
                        f.src.clone()
                    };
                    text(fb, &shown, Point::new(lx, base - body_up), MonoTextStyle::new(BODY, t.ink));
                    let kind = MonoTextStyle::new(LABEL, t.muted);
                    let k = eq.kind();
                    text(fb, k, Point::new(W - 6 - text_width(k, kind), base - label_up), kind);
                    base
                }
                (_, None, Some(e)) => {
                    // The line as typed, the error on the right in the accent colour.
                    let base = text_base;
                    text(fb, &f.src, Point::new(lx, base - body_up), MonoTextStyle::new(BODY, t.ink));
                    let st = MonoTextStyle::new(LABEL, t.accent);
                    text(fb, e, Point::new(W - 8 - text_width(e, st), base - label_up), st);
                    base
                }
                _ if f.src.is_empty() => {
                    let hint = MonoTextStyle::new(LABEL, t.muted);
                    text(fb, "new equation: Enter", Point::new(lx, text_base - label_up), hint);
                    text_base
                }
                _ => text_base,
            };
            text(fb, &name, Point::new(26, base - body_up), muted);
            // The field, as on HP OS: outlined, darker on the selected line.
            let field =
                Rectangle::new(Point::new(lx - 3, y + 3), Size::new((W - 4 - (lx - 3)) as u32, (row_h - 6) as u32));
            let edge = if i == self.sel { t.ink } else { t.hair };
            let _ = field.into_styled(PrimitiveStyle::with_stroke(edge, 1)).draw(fb);
            let _ = Line::new(Point::new(0, y + row_h - 1), Point::new(W - 1, y + row_h - 1))
                .into_styled(PrimitiveStyle::with_stroke(t.hair, 1))
                .draw(fb);
        }
        // Empty slots below, to the bottom of the list, like F1..F9 on HP OS.
        let shown = self.funcs.len().saturating_sub(self.symb_first).min(SYMB_ROWS);
        for r in shown..SYMB_ROWS {
            let y = TOP + r as i32 * row_h;
            let mid = y + row_h / 2;
            let name = format!("F{}:", self.symb_first + r + 1);
            let lx = 26 + text_width(&name, muted) + 4;
            let _ = Rectangle::new(Point::new(10, mid - 4), Size::new(8, 8))
                .into_styled(PrimitiveStyle::with_stroke(t.hair, 1))
                .draw(fb);
            text(fb, &name, Point::new(26, mid - prisme_ui::font::CH / 2), MonoTextStyle::new(BODY, t.hair));
            let field =
                Rectangle::new(Point::new(lx - 3, y + 3), Size::new((W - 4 - (lx - 3)) as u32, (row_h - 6) as u32));
            let _ = field.into_styled(PrimitiveStyle::with_stroke(t.hair, 1)).draw(fb);
        }
    }

    fn draw_grid(&self, fb: &mut Framebuffer, sys: &System) {
        let t = sys.theme;
        let w = &self.win;
        let hair = PrimitiveStyle::with_stroke(t.hair, 1);
        let step = nice_step(w.dx(), 18.0);
        let mut gx = if self.grid { libm::ceil(w.xmin / step) * step } else { f64::INFINITY };
        while gx <= w.xmax {
            let px = w.screen(gx, 0.0).0;
            line(fb, (px, TOP as f64), (px, (TOP + PH - 1) as f64), hair);
            gx += step;
        }
        let mut gy = if self.grid { libm::ceil(w.ymin / step) * step } else { f64::INFINITY };
        while gy <= w.ymax {
            let py = w.screen(0.0, gy).1;
            line(fb, (0.0, py), ((W - 1) as f64, py), hair);
            gy += step;
        }
        let axis = PrimitiveStyle::with_stroke(t.muted, 1);
        let (ox, oy) = w.screen(0.0, 0.0);
        if self.axes && (0.0..W as f64).contains(&ox) {
            line(fb, (ox, TOP as f64), (ox, (TOP + PH - 1) as f64), axis);
        }
        if self.axes && (TOP as f64..(TOP + PH) as f64).contains(&oy) {
            line(fb, (0.0, oy), ((W - 1) as f64, oy), axis);
        }
        let label = format!("grid {}", fmt_num(step));
        let st = MonoTextStyle::new(LABEL, t.muted);
        text(fb, &label, Point::new(W - 4 - text_width(&label, st), TOP + 3), st);
    }

    fn draw_plot(&self, fb: &mut Framebuffer, sys: &System) {
        let deg = self.degrees(sys);
        let w = self.win;
        // Shaded areas go under everything else: inequalities, then the signed area.
        for (i, f) in self.funcs.iter().enumerate().filter(|(_, f)| f.on) {
            if let Some(Equation::Inequality(l, rel, r)) = &f.eq {
                let shade = blend(color(i, sys), sys.theme.paper, 0.35);
                for py in (TOP..TOP + PH).step_by(2) {
                    for px in ((py / 2) % 2..W).step_by(2) {
                        let (x, y) = w.plane(px as f64, py as f64);
                        if difference(l, r, x, y, deg).is_some_and(|d| rel.holds(d)) {
                            let _ = Pixel(Point::new(px, py), shade).draw(fb);
                        }
                    }
                }
            }
        }
        if let Some((a, b)) = self.area {
            let f = &self.funcs[self.sel];
            let shade = PrimitiveStyle::with_stroke(blend(color(self.sel, sys), sys.theme.paper, 0.3), 1);
            let zero = w.screen(0.0, 0.0).1;
            let (pa, pb) = (w.screen(a, 0.0).0.max(0.0) as i32, w.screen(b, 0.0).0.min(W as f64) as i32);
            for px in pa..pb {
                let x = w.plane(px as f64, 0.0).0;
                if let Some(y) = f.at(x, deg) {
                    line(fb, (px as f64, zero), (px as f64, w.screen(x, y).1), shade);
                }
            }
        }
        self.draw_grid(fb, sys);

        for (i, f) in self.funcs.iter().enumerate().filter(|(_, f)| f.on) {
            let width = if i == self.sel && self.trace.is_some() { 2 } else { 1 };
            let style = PrimitiveStyle::with_stroke(color(i, sys), width);
            match &f.eq {
                Some(Equation::Function(_)) => {
                    let mut prev: Option<(f64, f64)> = None;
                    for px in 0..W {
                        let x = w.xmin + (px as f64 + 0.5) * w.dx();
                        let cur = f.at(x, deg).map(|y| (px as f64, w.screen(x, y).1));
                        if let (Some(a), Some(b)) = (prev, cur) {
                            if libm::fabs(b.1 - a.1) < PH as f64 {
                                line(fb, a, b, style);
                            }
                        }
                        prev = cur;
                    }
                }
                Some(Equation::Polar(r)) => self.draw_path(fb, style, deg, |t| {
                    let rr = r.eval(&equation::ctx(deg, None, None, Some(t))).ok()?;
                    let a = radians(t, deg);
                    Some((rr * libm::cos(a), rr * libm::sin(a)))
                }),
                Some(Equation::Parametric(xe, ye)) => self.draw_path(fb, style, deg, |t| {
                    let c = equation::ctx(deg, None, None, Some(t));
                    Some((xe.eval(&c).ok()?, ye.eval(&c).ok()?))
                }),
                Some(Equation::Implicit(l, r)) | Some(Equation::Inequality(l, _, r)) => {
                    contour(fb, &w, style, |x, y| difference(l, r, x, y, deg));
                }
                None => {}
            }
        }

        // Above the soft keys when they are shown, else at the very bottom.
        let bottom = if self.plot_menu { prisme_hal::HEIGHT as i32 - prisme_ui::SOFT_H } else { TOP + PH };
        if let Some(x) = self.trace {
            let f = &self.funcs[self.sel];
            if let Some(y) = f.at(x, deg) {
                let (px, py) = w.screen(x, y);
                let _ = Circle::with_center(Point::new(px as i32, py as i32), 7)
                    .into_styled(PrimitiveStyle::with_stroke(color(self.sel, sys), 2))
                    .draw(fb);
            }
            let label = self.info.clone().unwrap_or_else(|| match f.at(x, deg) {
                Some(y) => format!("F{}  x={}  y={}", self.sel + 1, short(x), short(y)),
                None => format!("F{}  x={}  undefined", self.sel + 1, short(x)),
            });
            readout(fb, &label, sys, bottom);
        } else if let Some(info) = &self.info {
            readout(fb, info, sys, bottom);
        }
        if let Some((m, i)) = self.menu {
            draw_menu(fb, m, &self.menu_items(m), i, sys);
        }
        if !self.plot_menu {
            menu_tab(fb, sys);
        }
    }

    /// A curve given by t ↦ (x, y) over one full turn.
    fn draw_path(
        &self,
        fb: &mut Framebuffer,
        style: PrimitiveStyle<Rgb565>,
        deg: bool,
        p: impl Fn(f64) -> Option<(f64, f64)>,
    ) {
        const N: usize = 720;
        let turn = full_turn(deg);
        let mut prev: Option<(f64, f64)> = None;
        for k in 0..=N {
            let cur = p(turn * k as f64 / N as f64).map(|(x, y)| self.win.screen(x, y));
            if let (Some(a), Some(b)) = (prev, cur) {
                if libm::fabs(b.0 - a.0) + libm::fabs(b.1 - a.1) < PH as f64 {
                    line(fb, a, b, style);
                }
            }
            prev = cur;
        }
    }

    fn draw_num(&self, fb: &mut Framebuffer, sys: &System) {
        let t = sys.theme;
        let all = self.table_columns();
        let first = self.num_first.min(all.len().saturating_sub(NUM_COLS));
        let on: Vec<usize> = all.iter().copied().skip(first).take(NUM_COLS).collect();
        let cols = 1 + on.len();
        let cw = W / cols as i32;
        let head = MonoTextStyle::new(LABEL, t.muted);
        let y0 = TOP + 3;
        text(fb, "x", Point::new(cw - 6 - text_width("x", head), y0), head);
        for (c, &i) in on.iter().enumerate() {
            let h = format!("F{}", i + 1);
            let st = MonoTextStyle::new(LABEL, color(i, sys));
            text(fb, &h, Point::new((c as i32 + 2) * cw - 6 - text_width(&h, st), y0), st);
        }
        let hair = PrimitiveStyle::with_stroke(t.hair, 1);
        let _ = Line::new(Point::new(0, TOP + Self::TABLE_TOP - 3), Point::new(W - 1, TOP + Self::TABLE_TOP - 3))
            .into_styled(hair)
            .draw(fb);
        for (r, (x, ys)) in self.table(Self::TABLE_ROWS, sys).iter().enumerate() {
            let y = TOP + Self::TABLE_TOP + r as i32 * Self::TABLE_ROW;
            let on_row = r == self.table_row;
            if on_row {
                let _ = Rectangle::new(Point::new(0, y - 1), Size::new(W as u32, Self::TABLE_ROW as u32))
                    .into_styled(PrimitiveStyle::with_fill(t.sel))
                    .draw(fb);
            }
            let ink = MonoTextStyle::new(BODY, if on_row { t.sel_ink } else { t.ink });
            let xs = short(*x);
            text(fb, &xs, Point::new(cw - 6 - text_width(&xs, ink), y), ink);
            for (c, v) in ys.iter().skip(first).take(NUM_COLS).enumerate() {
                let s = v.map_or("undef".to_string(), short);
                text(fb, &s, Point::new((c as i32 + 2) * cw - 6 - text_width(&s, ink), y), ink);
            }
        }
        for c in 1..cols as i32 {
            let _ = Line::new(Point::new(c * cw, TOP), Point::new(c * cw, TOP + H - 1)).into_styled(hair).draw(fb);
        }
        // More columns than fit: say how many are hidden on each side (← → scroll).
        let hidden = (first, all.len().saturating_sub(first + on.len()));
        if hidden != (0, 0) {
            let note = format!(
                "{}{}",
                if hidden.0 > 0 { "< " } else { "" },
                if hidden.1 > 0 { format!("{} more >", hidden.1) } else { String::new() }
            );
            let st = MonoTextStyle::new(LABEL, t.accent);
            text(fb, &note, Point::new(W - 4 - text_width(&note, st), TOP + H - prisme_ui::font::LROW - 2), st);
        }
    }
}

/// Marching squares on a 3-pixel grid: draws where `g` changes sign. Sign changes across a pole
/// (values huge on one side) are skipped.
fn contour(fb: &mut Framebuffer, w: &Window, style: PrimitiveStyle<Rgb565>, g: impl Fn(f64, f64) -> Option<f64>) {
    const CELL: i32 = 3;
    let (nx, ny) = ((W / CELL + 1) as usize, (PH / CELL + 1) as usize);
    let mut v: Vec<Option<f64>> = Vec::with_capacity(nx * ny);
    for j in 0..ny {
        for i in 0..nx {
            let (x, y) = w.plane((i as i32 * CELL) as f64, (TOP + j as i32 * CELL) as f64);
            v.push(g(x, y));
        }
    }
    let at = |i: usize, j: usize| v[j * nx + i];
    let cs = CELL as f64;
    for j in 0..ny - 1 {
        for i in 0..nx - 1 {
            let (Some(a), Some(b), Some(c), Some(d)) = (at(i, j), at(i + 1, j), at(i + 1, j + 1), at(i, j + 1)) else {
                continue;
            };
            let big = libm::fabs(a).max(libm::fabs(b)).max(libm::fabs(c)).max(libm::fabs(d));
            let small = libm::fabs(a).min(libm::fabs(b)).min(libm::fabs(c)).min(libm::fabs(d));
            if big > 1e6 * (1.0 + small) {
                continue;
            }
            let (x0, y0) = ((i as i32 * CELL) as f64, (TOP + j as i32 * CELL) as f64);
            let mut pts: Vec<(f64, f64)> = Vec::new();
            let mut edge = |p: f64, q: f64, from: (f64, f64), to: (f64, f64)| {
                if (p < 0.0) != (q < 0.0) {
                    let k = p / (p - q);
                    pts.push((from.0 + (to.0 - from.0) * k, from.1 + (to.1 - from.1) * k));
                }
            };
            edge(a, b, (x0, y0), (x0 + cs, y0));
            edge(b, c, (x0 + cs, y0), (x0 + cs, y0 + cs));
            edge(c, d, (x0 + cs, y0 + cs), (x0, y0 + cs));
            edge(d, a, (x0, y0 + cs), (x0, y0));
            for pair in pts.chunks(2) {
                if let [p, q] = pair {
                    line(fb, *p, *q, style);
                }
            }
        }
    }
}

/// The result / trace line at the bottom of the plot.
/// The result / trace line at the bottom of the plot, above the soft keys if they are shown.
fn readout(fb: &mut Framebuffer, s: &str, sys: &System, bottom: i32) {
    let t = sys.theme;
    let st = MonoTextStyle::new(BODY, t.ink);
    let bw = (text_width(s, st) + 8).min(W - 60);
    let h = prisme_ui::font::ROW + 4;
    let _ = Rectangle::new(Point::new(2, bottom - h - 1), Size::new(bw as u32, h as u32))
        .into_styled(PrimitiveStyle::with_fill(t.paper))
        .draw(fb);
    text(fb, s, Point::new(6, bottom - h + 2), st);
}

/// The Menu tab at the bottom right of a full-screen plot (HP OS).
fn menu_tab(fb: &mut Framebuffer, sys: &System) {
    let t = sys.theme;
    let st = MonoTextStyle::new(LABEL, t.ink);
    let w = softkeys::KEY_W;
    let r = Rectangle::new(
        Point::new(W - w, prisme_hal::HEIGHT as i32 - prisme_ui::SOFT_H),
        Size::new(w as u32, prisme_ui::SOFT_H as u32),
    );
    let _ = r.into_styled(PrimitiveStyle::with_fill(t.paper)).draw(fb);
    let _ = r.into_styled(PrimitiveStyle::with_stroke(t.hair, 1)).draw(fb);
    text(
        fb,
        "Menu",
        Point::new(
            W - w + (w - text_width("Menu", st)) / 2,
            r.top_left.y + (prisme_ui::SOFT_H - prisme_ui::font::LH) / 2 + 1,
        ),
        st,
    );
}

/// Where a menu is: x, y, width, row height. Fcn on the right, Zoom on the left (above their
/// soft keys).
fn menu_geom(m: PlotMenu, items: &[&str]) -> (i32, i32, i32, i32) {
    let row = prisme_ui::font::ROW + 3;
    let w = items.iter().map(|s| prisme_ui::font::width(s)).max().unwrap_or(50) + 30;
    let x = match m {
        PlotMenu::Fcn => W - w - 6,
        PlotMenu::Zoom => 6,
    };
    (x, TOP + 16, w, row)
}

/// A menu box over the plot.
fn draw_menu(fb: &mut Framebuffer, m: PlotMenu, items: &[&str], sel: usize, sys: &System) {
    let t = sys.theme;
    let (x, y, w, row) = menu_geom(m, items);
    let h = items.len() as i32 * row + 6;
    let r = Rectangle::new(Point::new(x, y), Size::new(w as u32, h as u32));
    let _ = r.into_styled(PrimitiveStyle::with_fill(t.paper)).draw(fb);
    let _ = r.into_styled(PrimitiveStyle::with_stroke(t.hair, 1)).draw(fb);
    for (i, item) in items.iter().enumerate() {
        let ry = y + 3 + i as i32 * row;
        let on = i == sel;
        if on {
            let _ = Rectangle::new(Point::new(x + 1, ry - 1), Size::new(w as u32 - 2, row as u32))
                .into_styled(PrimitiveStyle::with_fill(t.sel))
                .draw(fb);
        }
        let ink = if on { t.sel_ink } else { t.ink };
        let digit = MonoTextStyle::new(LABEL, if on { ink } else { t.muted });
        let c = prisme_ui::menu::label(i).unwrap_or(' ');
        text(fb, &format!("{c}"), Point::new(x + 6, ry + 1), digit);
        text(fb, item, Point::new(x + 20, ry + 1), MonoTextStyle::new(BODY, ink));
    }
}

impl App for Graph {
    fn name(&self) -> &str {
        "Graph"
    }

    /// `graph(...)` from Calc or the CAS: the equations added, then the Plot view, full screen.
    fn receive(&mut self, req: &prisme_ui::request::Request, _: &mut System) -> Result<String, String> {
        let prisme_ui::request::Request::Graph(exprs) = req else {
            return Err(format!("Graph takes equations, not {}", req.app()));
        };
        let said = self.add_equations(exprs)?;
        (self.edit, self.setup, self.trace, self.menu, self.info) = (None, None, None, None, None);
        (self.area_mark, self.area, self.plot_menu, self.shift) = (None, None, false, false);
        self.view = View::Plot;
        Ok(said)
    }

    fn title(&self, _: &System) -> String {
        match (&self.setup, self.view) {
            (Some((View::Symb, _)), _) => "Graph Symbolic Setup",
            (Some((View::Plot, _)), _) => "Graph Plot Setup",
            (Some((View::Num, _)), _) => "Graph Numeric Setup",
            (None, View::Symb) => "Graph Symbolic View",
            (None, View::Plot) => "Graph Plot",
            (None, View::Num) => "Graph Numeric View",
        }
        .into()
    }

    fn help(&self, _: &System) -> Option<String> {
        if let Some((_, f)) = &self.setup {
            return Some(f.help().into());
        }
        match self.view {
            View::Symb if self.edit.is_some() => Some("Enter equation: y=..., r=..., (x(t),y(t)), x^2+y^2=r^2".into()),
            View::Symb if self.funcs.get(self.sel).is_some_and(|f| f.src.is_empty()) => {
                Some("Enter: new equation".into())
            }
            View::Symb => Some("Enter: edit   on/off: show in Plot   Shift+Symb: setup".into()),
            _ => None,
        }
    }

    fn softkeys_shown(&self) -> bool {
        self.setup.is_some() || self.view != View::Plot || self.plot_menu
    }

    fn clear(&mut self, _: &mut System) -> bool {
        // Clear in a setup form: every field back to its default.
        let Some((_, f)) = &mut self.setup else { return false };
        f.reset();
        self.apply_setup();
        true
    }

    fn clip(&mut self, op: prisme_ui::clipboard::Clip, sys: &mut System) -> bool {
        use prisme_ui::clipboard::Clip;
        if let Some((_, f)) = &mut self.setup {
            return f.clip(op, sys);
        }
        if self.view != View::Symb {
            return false;
        }
        if let Some(inp) = &mut self.edit {
            return inp.clip(op, sys);
        }
        // A line chosen: copy it, or edit it with the clipboard in its place.
        match op {
            Clip::Paste if sys.clipboard.is_empty() => false,
            Clip::Paste => {
                let mut inp = TextInput::new();
                inp.paste(&sys.clipboard);
                self.edit = Some(inp);
                true
            }
            Clip::Copy | Clip::Cut => {
                let src = &self.funcs[self.sel].src;
                if src.trim().is_empty() {
                    return false;
                }
                sys.clipboard = src.clone();
                true
            }
        }
    }

    fn alpha(&self) -> Alpha {
        match (&self.edit, &self.setup) {
            (Some(e), _) => e.alpha,
            (None, Some((_, f))) => f.alpha(),
            (None, None) => Alpha::Off,
        }
    }

    fn shift(&self) -> Option<bool> {
        match (&self.edit, &self.setup) {
            (Some(e), _) => Some(e.shift),
            (None, Some((_, f))) => f.shift(),
            (None, None) => None,
        }
    }

    fn softkeys(&self, _: &System) -> [&str; 6] {
        if let Some((_, f)) = &self.setup {
            return f.softkeys();
        }
        match self.view {
            View::Symb if self.edit.is_some() => ["", "", "", "", "cancel", "ok"],
            View::Symb => ["edit", "on/off", "delete", "", "plot", "num"],
            View::Plot => {
                let axes = match self.zoom {
                    Axes::Auto => "zoom auto",
                    Axes::Both => "zoom x&y",
                    Axes::X => "zoom x",
                    Axes::Y => "zoom y",
                };
                [">Zoom", axes, if self.trace.is_some() { "untrace" } else { "trace" }, ">Fcn", "symb", "menu"]
            }
            View::Num => ["step+", "step-", "", "", "symb", "plot"],
        }
    }

    fn handle(&mut self, ev: Event, sys: &mut System) -> AppAction {
        let action = match ev {
            Event::Key { key, pressed: true } => self.key(key),
            Event::Touch { .. } if self.setup.is_some() => {
                let Some((_, f)) = &mut self.setup else { unreachable!() };
                let a = f.handle(ev, sys);
                self.form_action(a)
            }
            Event::Touch { x, y, phase } => match self.view {
                View::Symb => self.touch_symb(x, y, phase),
                View::Plot => self.touch_plot(x, y, phase, sys),
                View::Num => self.touch_num(y, phase),
            },
            Event::Pinch { x, y, scale_milli, spread, .. } if self.view == View::Plot && scale_milli > 0 => {
                let (cx, cy) = self.win.plane(x as f64, y as f64);
                self.win.zoom_axes(1000.0 / scale_milli as f64, cx, cy, self.zoom.for_pinch(spread));
                AppAction::Redraw
            }
            _ => AppAction::None,
        };
        if let Some(item) = self.pending.take() {
            self.analyse(item, sys);
        }
        action
    }

    fn softkey(&mut self, index: usize, sys: &mut System) -> AppAction {
        if let Some((_, f)) = &mut self.setup {
            let a = f.softkey(index);
            return self.form_action(a);
        }
        let action = match (self.view, index) {
            (View::Symb, 4) if self.edit.is_some() => {
                self.edit = None;
                AppAction::Redraw
            }
            (View::Symb, 5) if self.edit.is_some() => self.handle_symb(Key::Enter),
            (View::Symb, 0) => {
                self.start_edit();
                AppAction::Redraw
            }
            (View::Symb, 2) => {
                self.delete_line();
                AppAction::Redraw
            }
            (View::Symb, 1) => {
                let f = &mut self.funcs[self.sel];
                f.on = !f.on && f.eq.is_some();
                AppAction::Redraw
            }
            (View::Plot, 0) => {
                self.toggle_menu(PlotMenu::Zoom);
                AppAction::Redraw
            }
            (View::Plot, 1) => {
                self.zoom = self.zoom.next();
                AppAction::Redraw
            }
            (View::Plot, 2) => {
                self.toggle_trace();
                AppAction::Redraw
            }
            (View::Plot, 3) => {
                self.toggle_menu(PlotMenu::Fcn);
                AppAction::Redraw
            }
            (View::Num, 0) => {
                self.table_step *= 2.0;
                AppAction::Redraw
            }
            (View::Num, 1) => {
                self.table_step /= 2.0;
                AppAction::Redraw
            }
            (View::Plot | View::Num, 4) => self.go(View::Symb),
            (View::Symb, 4) | (View::Num, 5) => self.go(View::Plot),
            (View::Plot, 5) => {
                self.plot_menu = false;
                AppAction::Redraw
            }
            (View::Symb, 5) => self.go(View::Num),
            _ => AppAction::None,
        };
        if let Some(item) = self.pending.take() {
            self.analyse(item, sys);
        }
        action
    }

    fn insert(&mut self, text: &str) -> Option<AppAction> {
        // Only while a line is being edited in Symb.
        let inp = self.edit.as_mut()?;
        inp.type_text(text);
        Some(AppAction::Redraw)
    }

    fn draw(&self, fb: &mut Framebuffer, sys: &System) {
        let _ = fb.clear(sys.theme.paper);
        if let Some((_, f)) = &self.setup {
            return f.draw(fb, sys);
        }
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
        assert!((w.dx() - w.dy()).abs() < 1e-12);
        let (px, py) = w.screen(0.0, 0.0);
        assert_eq!((px as i32, py as i32), (W / 2, TOP + PH / 2));
        let (x, y) = w.plane(px, py);
        assert!(x.abs() < 1e-12 && y.abs() < 1e-12);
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
    fn zoom_keeps_the_point_under_the_fingers() {
        let mut w = Window::default();
        w.zoom(0.5, 2.0, 1.0);
        let (px, py) = w.screen(2.0, 1.0);
        let (px0, py0) = Window::default().screen(2.0, 1.0);
        assert!((px - px0).abs() < 1e-9 && (py - py0).abs() < 1e-9);
        assert!((w.xmax - w.xmin - 10.0).abs() < 1e-12);
    }
}
