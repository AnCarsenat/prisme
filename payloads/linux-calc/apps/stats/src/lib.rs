//! Stats: HP's Statistics 1Var and 2Var apps in one, on the Prime's three view keys.
//!
//! - **Num** (the data): a grid of ten columns, D1..D9, D0 in 1Var and C1..C9, C0 in 2Var, each
//!   mode with its own data. Type a value or an expression (`2*pi`, `A+1`, worked out with the
//!   angle mode and the Home variables) and Enter stores it and moves down; Enter on a cell edits
//!   it; arrows move; Backspace deletes the cell. Soft keys: **ins**/**del** a row (every column),
//!   **stats** (the results), **>Data** (sort, clear, save to or load from a CSV file in
//!   /home/user, load a shared list L0..L9 into the column), and the other mode.
//! - **Symb**: five analyses, H1..H5 (a data column, an optional frequency column, histogram or
//!   box plot) or S1..S5 (an x column, a y column and a fit: linear, logarithmic, exponential,
//!   power, exponent, inverse, quadratic, cubic), each with its fitted equation once there is
//!   data. Enter edits one in a form, on/off includes it in the results and the plot.
//! - **Plot** (full screen, Menu for the soft keys): histograms and box plots, or scatter plots
//!   with the fitted curves. Enter traces (←→ along, ↑↓ between analyses); arrows pan; + − zoom;
//!   a pinch zooms x when the fingers are side by side, y when one is above the other, else both.
//!   The plot fits itself to the data whenever the data changes; **Shift+Plot** sets the window
//!   and the histogram's bins by hand, **auto** fits again.
//!
//! **Shift+Symb** chooses the mode (1Var, 2Var). The statistics are in [`stats`], with the
//! methods used (quartiles as the HP Prime computes them) described there.

#![no_std]

extern crate alloc;

pub mod csv;
pub mod stats;

use prisme_sdk::embedded_graphics::primitives::{Circle, Line};
use prisme_sdk::math::format as fmt_num;
use prisme_sdk::prelude::*;
use prisme_sdk::ui::input::{draw_line_in, tap_line_in, Alpha};
use prisme_sdk::ui::{softkeys, zoom, SOFT_H, WIDTH_I};

use crate::stats::{Fit, Model, OneVar, TwoVar};

/// Data columns per mode.
pub const COLS: usize = 10;
/// Analyses per mode (H1..H5, S1..S5).
pub const ANALYSES: usize = 5;
const HOME: &str = "/home/user";

const W: i32 = WIDTH_I;
/// The plot uses the whole panel under the top bar; the soft keys come with Menu.
const PH: i32 = HEIGHT as i32 - TOP;

const D_NAMES: [&str; COLS] = ["D1", "D2", "D3", "D4", "D5", "D6", "D7", "D8", "D9", "D0"];
const C_NAMES: [&str; COLS] = ["C1", "C2", "C3", "C4", "C5", "C6", "C7", "C8", "C9", "C0"];
const FREQ_NAMES: [&str; COLS + 1] = ["1", "D1", "D2", "D3", "D4", "D5", "D6", "D7", "D8", "D9", "D0"];
const PLOTS: [&str; 2] = ["Histogram", "Box plot"];
const MODES: [&str; 2] = ["1Var", "2Var"];

/// One variable or two.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    One,
    Two,
}

impl Mode {
    fn i(self) -> usize {
        self as usize
    }

    fn letter(self) -> char {
        match self {
            Mode::One => 'D',
            Mode::Two => 'C',
        }
    }

    fn name(self) -> &'static str {
        MODES[self.i()]
    }

    fn other(self) -> Mode {
        match self {
            Mode::One => Mode::Two,
            Mode::Two => Mode::One,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
    Symb,
    Plot,
    Num,
}

/// A 1Var analysis (H1..H5).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OneVarSet {
    pub on: bool,
    pub data: usize,
    pub freq: Option<usize>,
    /// A box plot instead of a histogram.
    pub boxplot: bool,
}

/// A 2Var analysis (S1..S5).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TwoVarSet {
    pub on: bool,
    pub x: usize,
    pub y: usize,
    pub fit: Fit,
}

/// The visible part of the plane in Plot.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Window {
    pub xmin: f64,
    pub xmax: f64,
    pub ymin: f64,
    pub ymax: f64,
}

impl Default for Window {
    fn default() -> Self {
        Window { xmin: -10.0, xmax: 10.0, ymin: -2.0, ymax: 10.0 }
    }
}

impl Window {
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

    /// Scale the axes chosen (x, y) by `f` keeping (cx, cy) at the same place on screen;
    /// never flipped nor collapsed.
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

/// What a form opened over a view edits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FormFor {
    Analysis(usize),
    SymbSetup,
    PlotSetup,
}

/// A results row: its label and how to read its value from a summary.
type Row<S> = (&'static str, fn(&S) -> f64);

/// A line of the results: a label and one value per analysis, or a whole line (red if an error).
enum StatLine {
    Values(&'static str, Vec<String>),
    Text(String, bool),
}

pub struct Stats {
    fs: SharedFs,
    mode: Mode,
    /// The data of each mode: [mode][column].
    data: [Vec<Vec<f64>>; 2],
    one: [OneVarSet; ANALYSES],
    two: [TwoVarSet; ANALYSES],
    view: View,
    symb_sel: usize,
    /// The Num cursor (row, column) and the first row and column on screen.
    row: usize,
    col: usize,
    first_row: usize,
    first_col: usize,
    edit: Option<TextInput>,
    /// What went wrong (true) or what just happened, on the Num view's bottom line.
    note: Option<(String, bool)>,
    /// The results over Num, with their scroll.
    results: Option<usize>,
    data_menu: Option<Picker>,
    form: Option<(FormFor, Form)>,
    shift: bool,
    win: [Window; 2],
    /// Histogram bins: start and width.
    hist: (f64, f64),
    /// The data changed since the plot last fitted itself to it.
    stale: [bool; 2],
    plot_menu: bool,
    /// Trace: the analysis, and the bin / box part / point.
    trace: Option<(usize, usize)>,
    touch: Option<(u16, u16, bool)>,
}

impl Stats {
    pub fn new(fs: SharedFs) -> Self {
        let empty = || (0..COLS).map(|_| Vec::new()).collect::<Vec<Vec<f64>>>();
        Stats {
            fs,
            mode: Mode::One,
            data: [empty(), empty()],
            one: core::array::from_fn(|i| OneVarSet { on: i == 0, data: i, freq: None, boxplot: false }),
            two: core::array::from_fn(|i| TwoVarSet { on: i == 0, x: 2 * i, y: 2 * i + 1, fit: Fit::Linear }),
            view: View::Num,
            symb_sel: 0,
            row: 0,
            col: 0,
            first_row: 0,
            first_col: 0,
            edit: None,
            note: None,
            results: None,
            data_menu: None,
            form: None,
            shift: false,
            win: [Window::default(); 2],
            hist: (0.0, 1.0),
            stale: [true; 2],
            plot_menu: false,
            trace: None,
            touch: None,
        }
    }

    pub fn mode(&self) -> Mode {
        self.mode
    }

    pub fn view(&self) -> View {
        self.view
    }

    pub fn set_mode(&mut self, m: Mode) {
        if m != self.mode {
            self.mode = m;
            self.row = 0;
            self.col = 0;
            self.first_row = 0;
            self.first_col = 0;
            self.edit = None;
            self.trace = None;
            self.note = None;
        }
    }

    /// Column `c` (0..10) of the current mode.
    pub fn column(&self, c: usize) -> &[f64] {
        &self.data[self.mode.i()][c]
    }

    /// Replace column `c` of the current mode.
    pub fn set_column(&mut self, c: usize, v: &[f64]) {
        self.cols_mut()[c] = v.to_vec();
    }

    /// 1Var analysis `i` (H1 is 0), to change.
    pub fn one_var_set(&mut self, i: usize) -> &mut OneVarSet {
        self.stale[0] = true;
        &mut self.one[i]
    }

    /// 2Var analysis `i` (S1 is 0), to change.
    pub fn two_var_set(&mut self, i: usize) -> &mut TwoVarSet {
        self.stale[1] = true;
        &mut self.two[i]
    }

    /// The cursor in Num: (row, column).
    pub fn cursor(&self) -> (usize, usize) {
        (self.row, self.col)
    }

    pub fn showing_results(&self) -> bool {
        self.results.is_some()
    }

    /// The trace readout, if tracing.
    pub fn traced(&self) -> Option<String> {
        self.trace_point().map(|p| p.2)
    }

    pub fn window(&self) -> Window {
        self.win[self.mode.i()]
    }

    fn cols(&self) -> &Vec<Vec<f64>> {
        &self.data[self.mode.i()]
    }

    fn cols_mut(&mut self) -> &mut Vec<Vec<f64>> {
        let m = self.mode.i();
        self.stale[m] = true;
        self.trace = None;
        &mut self.data[m]
    }

    fn col_name(&self, c: usize) -> &'static str {
        match self.mode {
            Mode::One => D_NAMES[c],
            Mode::Two => C_NAMES[c],
        }
    }

    // ---- the statistics of the analyses ----

    /// The 1Var summary of analysis `i`.
    pub fn one_var(&self, i: usize) -> Result<OneVar, &'static str> {
        let a = self.one[i];
        let d = &self.data[0];
        stats::one_var(&d[a.data], a.freq.map(|f| d[f].as_slice()))
    }

    fn pairs(&self, i: usize) -> Vec<(f64, f64)> {
        let a = self.two[i];
        stats::pairs(&self.data[1][a.x], &self.data[1][a.y])
    }

    /// The 2Var summary of analysis `i`.
    pub fn two_var(&self, i: usize) -> Result<TwoVar, &'static str> {
        stats::two_var(&self.pairs(i))
    }

    /// The fitted model of 2Var analysis `i`.
    pub fn model(&self, i: usize) -> Result<Model, &'static str> {
        stats::fit(self.two[i].fit, &self.pairs(i))
    }

    /// The analyses that are on, in the current mode.
    fn on(&self) -> Vec<usize> {
        (0..ANALYSES)
            .filter(|&i| match self.mode {
                Mode::One => self.one[i].on,
                Mode::Two => self.two[i].on,
            })
            .collect()
    }

    // ---- Num: the data grid ----

    const HEAD: i32 = LROW + 3;
    const CELL_H: i32 = ROW + 1;
    const INDEX_W: i32 = 22;
    const SHOWN_COLS: usize = 4;
    const CELL_W: i32 = (W - Self::INDEX_W) / Self::SHOWN_COLS as i32;
    /// Rows on screen: under the column names, above the bottom line.
    const SHOWN_ROWS: usize = ((BOTTOM - TOP - Self::HEAD - HELP_H - 2) / Self::CELL_H) as usize;

    fn keep_visible(&mut self) {
        let len = self.cols()[self.col].len();
        self.row = self.row.min(len);
        if self.row < self.first_row {
            self.first_row = self.row;
        }
        if self.row >= self.first_row + Self::SHOWN_ROWS {
            self.first_row = self.row + 1 - Self::SHOWN_ROWS;
        }
        if self.col < self.first_col {
            self.first_col = self.col;
        }
        if self.col >= self.first_col + Self::SHOWN_COLS {
            self.first_col = self.col + 1 - Self::SHOWN_COLS;
        }
    }

    /// What the line being typed starts with: the cell's name, `C1(3)=`.
    fn edit_prefix(&self) -> String {
        format!("{}({})=", self.col_name(self.col), self.row + 1)
    }

    fn start_edit(&mut self) {
        let mut inp = TextInput::new();
        if let Some(v) = self.cols()[self.col].get(self.row) {
            inp.set(&format!("{v}"));
        }
        self.note = None;
        self.edit = Some(inp);
    }

    /// Work out what was typed and store it in the cell; the cursor moves down.
    fn store(&mut self, line: &str, sys: &System) {
        let line = line.trim();
        if line.is_empty() {
            self.edit = None;
            return;
        }
        match prisme_sdk::eval(sys, line) {
            Ok(v) if v.is_finite() => {
                let (r, c) = (self.row, self.col);
                let col = &mut self.cols_mut()[c];
                if r < col.len() {
                    col[r] = v;
                } else {
                    col.push(v);
                }
                self.row += 1;
                self.edit = None;
                self.note = None;
                self.keep_visible();
            }
            Ok(_) => self.keep_typing(line, "Not a finite number"),
            Err(e) => self.keep_typing(line, &format!("{e:?}")),
        }
    }

    fn keep_typing(&mut self, line: &str, why: &str) {
        let mut inp = TextInput::new();
        inp.set(line);
        self.edit = Some(inp);
        self.note = Some((why.into(), true));
    }

    fn delete_cell(&mut self) {
        let (r, c) = (self.row, self.col);
        if r < self.cols()[c].len() {
            self.cols_mut()[c].remove(r);
        }
        self.keep_visible();
    }

    /// Insert a row of zeros at the cursor, in every column that reaches it.
    fn insert_row(&mut self) {
        let (r, c) = (self.row, self.col);
        for (i, col) in self.cols_mut().iter_mut().enumerate() {
            if r < col.len() || (i == c && r == col.len()) {
                col.insert(r, 0.0);
            }
        }
    }

    /// Delete the cursor's row from every column.
    fn delete_row(&mut self) {
        let r = self.row;
        for col in self.cols_mut().iter_mut() {
            if r < col.len() {
                col.remove(r);
            }
        }
        self.keep_visible();
    }

    fn handle_num(&mut self, key: Key, shift: bool, sys: &System) -> AppAction {
        if self.results.is_some() {
            return self.handle_results(key);
        }
        if let Some(inp) = &mut self.edit {
            if key == Key::Esc && !inp.selecting() {
                self.edit = None;
                self.note = None;
                return AppAction::Redraw;
            }
            return match inp.key(key) {
                Input::Submit(line) => {
                    self.store(&line, sys);
                    AppAction::Redraw
                }
                Input::Changed => AppAction::Redraw,
                Input::Unhandled(_) => AppAction::None,
            };
        }
        let len = self.cols()[self.col].len();
        match key {
            Key::Up => self.row = self.row.saturating_sub(1),
            Key::Down => self.row = (self.row + 1).min(len),
            Key::Left => self.col = self.col.saturating_sub(1),
            Key::Right => self.col = (self.col + 1).min(COLS - 1),
            Key::Enter => self.start_edit(),
            Key::Backspace => self.delete_cell(),
            Key::Esc if self.note.is_some() => self.note = None,
            Key::Esc => return AppAction::Exit,
            k => {
                // Any key that types starts a new value, as on HP OS.
                let mut inp = TextInput::new();
                inp.shift = shift;
                if inp.key(k) != Input::Changed {
                    return AppAction::None;
                }
                self.note = None;
                self.edit = Some(inp);
                return AppAction::Redraw;
            }
        }
        self.note = None;
        self.keep_visible();
        AppAction::Redraw
    }

    fn touch_num(&mut self, x: u16, y: u16) -> AppAction {
        if self.edit.is_some() && self.results.is_none() {
            // On the line being typed: the cursor goes where the tap lands.
            let line = BOTTOM - HELP_H;
            if (line - 2..BOTTOM).contains(&(y as i32)) {
                let prefix = self.edit_prefix();
                if let Some(inp) = &mut self.edit {
                    tap_line_in(inp, &prefix, LEFT, RIGHT, x as i32);
                }
                return AppAction::Redraw;
            }
            return AppAction::None;
        }
        if self.edit.is_some() || self.results.is_some() {
            return AppAction::None;
        }
        let (x, y) = (x as i32, y as i32);
        if y < TOP + Self::HEAD || x < Self::INDEX_W {
            return AppAction::None;
        }
        let (r, c) = (((y - TOP - Self::HEAD) / Self::CELL_H) as usize, ((x - Self::INDEX_W) / Self::CELL_W) as usize);
        if r >= Self::SHOWN_ROWS || c >= Self::SHOWN_COLS {
            return AppAction::None;
        }
        let (r, c) = (self.first_row + r, (self.first_col + c).min(COLS - 1));
        if (r, c) == (self.row, self.col) {
            self.start_edit();
        } else {
            self.col = c;
            self.row = r.min(self.cols()[c].len());
        }
        AppAction::Redraw
    }

    // ---- the >Data menu ----

    fn csv_name(&self) -> String {
        format!("stats-{}.csv", self.mode.name().to_lowercase())
    }

    fn open_data_menu(&mut self, sys: &System) {
        let col = self.col_name(self.col);
        let mut items: Vec<(String, String)> = vec![
            (format!("Sort {col} ascending"), "sort+".into()),
            (format!("Sort {col} descending"), "sort-".into()),
            (format!("Clear {col}"), "clear".into()),
            ("Clear all columns".into(), "clear-all".into()),
            (format!("Save as {}", self.csv_name()), "save".into()),
        ];
        let files = self.fs.borrow().list(HOME).unwrap_or_default();
        for f in files.iter().filter(|f| !f.dir && f.name.ends_with(".csv")) {
            items.push((format!("Load {}", f.name), format!("load:{}", f.name)));
        }
        // The shared lists (the Matrices and Sheet apps fill them).
        for (i, l) in sys.lists.iter().enumerate().filter(|(_, l)| !l.is_empty()) {
            let size = prisme_sdk::ui::data::list_size(l.len());
            items.push((format!("Load L{i} into {col} ({size})"), format!("list:{i}")));
        }
        self.data_menu = Some(Picker::new("Data", items, ""));
    }

    /// Run a >Data menu command.
    pub fn data_command(&mut self, cmd: &str) {
        let c = self.col;
        let name = self.col_name(c);
        match cmd {
            "sort+" | "sort-" => {
                let col = &mut self.cols_mut()[c];
                col.sort_by(f64::total_cmp);
                if cmd == "sort-" {
                    col.reverse();
                }
            }
            "clear" => {
                self.cols_mut()[c].clear();
                self.note = Some((format!("{name} cleared"), false));
            }
            "clear-all" => {
                self.cols_mut().iter_mut().for_each(Vec::clear);
                self.note = Some(("Every column cleared".into(), false));
            }
            "save" => {
                let path = format!("{HOME}/{}", self.csv_name());
                let text = csv::write(self.cols(), self.mode.letter());
                let done = self.fs.borrow_mut().write(&path, &text, false);
                self.note = Some(match done {
                    Ok(()) => (format!("Saved {}", self.csv_name()), false),
                    Err(e) => (format!("Not saved: {e:?}"), true),
                });
            }
            _ => {
                let Some(file) = cmd.strip_prefix("load:") else { return };
                let read = self.fs.borrow().read(&format!("{HOME}/{file}"));
                let parsed = read.map_err(|e| format!("{e:?}")).and_then(|t| csv::read(&t));
                self.note = Some(match parsed {
                    Ok(cols) => {
                        *self.cols_mut() = cols;
                        (format!("Loaded {file}"), false)
                    }
                    Err(e) => (format!("Not loaded: {e}"), true),
                });
            }
        }
        self.keep_visible();
    }

    /// The chosen column becomes a copy of the shared list L`k` (`sys.lists`).
    pub fn load_list(&mut self, k: usize, sys: &System) {
        let Some(l) = sys.lists.get(k) else { return };
        let c = self.col;
        let name = self.col_name(c);
        self.cols_mut()[c] = l.clone();
        self.note = Some((format!("L{k} loaded into {name}"), false));
        self.keep_visible();
    }

    // ---- the results ----

    fn result_lines(&self) -> (Vec<String>, Vec<StatLine>) {
        let on = self.on();
        let v = |x: f64| if x.is_nan() { String::from("-") } else { short(x) };
        let mut lines: Vec<StatLine> = Vec::new();
        let heads: Vec<String>;
        match self.mode {
            Mode::One => {
                heads = on.iter().map(|&i| format!("H{}", i + 1)).collect();
                let res: Vec<Result<OneVar, &str>> = on.iter().map(|&i| self.one_var(i)).collect();
                let rows: [Row<OneVar>; 13] = [
                    ("n", |s| s.n),
                    ("Min", |s| s.min),
                    ("Q1", |s| s.q1),
                    ("Median", |s| s.median),
                    ("Q3", |s| s.q3),
                    ("Max", |s| s.max),
                    ("ΣX", |s| s.sum),
                    ("ΣX²", |s| s.sum2),
                    ("Mean", |s| s.mean),
                    ("sX", |s| s.s),
                    ("σX", |s| s.sigma),
                    ("s²X", |s| s.var_s),
                    ("σ²X", |s| s.var_p),
                ];
                for (label, f) in rows {
                    let vals = res.iter().map(|r| r.as_ref().map_or("-".into(), |s| v(f(s)))).collect();
                    lines.push(StatLine::Values(label, vals));
                }
                for (k, r) in res.iter().enumerate() {
                    if let Err(e) = r {
                        lines.push(StatLine::Text(format!("H{}: {e}", on[k] + 1), true));
                    }
                }
            }
            Mode::Two => {
                heads = on.iter().map(|&i| format!("S{}", i + 1)).collect();
                let res: Vec<Result<TwoVar, &str>> = on.iter().map(|&i| self.two_var(i)).collect();
                let models: Vec<Result<Model, &str>> = on.iter().map(|&i| self.model(i)).collect();
                let rows: [Row<TwoVar>; 13] = [
                    ("n", |s| s.n),
                    ("Mean X", |s| s.mean_x),
                    ("Mean Y", |s| s.mean_y),
                    ("ΣX", |s| s.sum_x),
                    ("ΣY", |s| s.sum_y),
                    ("ΣX²", |s| s.sum_x2),
                    ("ΣY²", |s| s.sum_y2),
                    ("ΣXY", |s| s.sum_xy),
                    ("sX", |s| s.sx),
                    ("sY", |s| s.sy),
                    ("sCOV", |s| s.cov_s),
                    ("σCOV", |s| s.cov_p),
                    ("r", |s| s.r),
                ];
                for (label, f) in rows {
                    let vals = res.iter().map(|r| r.as_ref().map_or("-".into(), |s| v(f(s)))).collect();
                    lines.push(StatLine::Values(label, vals));
                }
                let r2 = models.iter().map(|m| m.as_ref().map_or("-".into(), |m| v(m.r2))).collect();
                lines.push(StatLine::Values("R²", r2));
                for (k, m) in models.iter().enumerate() {
                    let i = on[k];
                    lines.push(match m {
                        Ok(m) => StatLine::Text(format!("S{}: {}", i + 1, m.equation(short)), false),
                        Err(e) => StatLine::Text(format!("S{} {}: {e}", i + 1, self.two[i].fit.name()), true),
                    });
                }
            }
        }
        if on.is_empty() {
            lines.clear();
            let which = if self.mode == Mode::One { "H1..H5" } else { "S1..S5" };
            lines.push(StatLine::Text(format!("No analysis is on: check one of {which} in Symb"), true));
        }
        (heads, lines)
    }

    const RESULT_ROWS: usize = ((BOTTOM - TOP - Self::HEAD - 2) / ROW) as usize;

    fn handle_results(&mut self, key: Key) -> AppAction {
        let Some(first) = self.results else { return AppAction::None };
        let max = self.result_lines().1.len().saturating_sub(Self::RESULT_ROWS);
        match key {
            Key::Up => self.results = Some(first.saturating_sub(1)),
            Key::Down => self.results = Some((first + 1).min(max)),
            Key::Esc | Key::Enter => self.results = None,
            _ => return AppAction::None,
        }
        AppAction::Redraw
    }

    // ---- Symb ----

    fn analysis_form(&self, i: usize) -> Form {
        match self.mode {
            Mode::One => {
                let a = self.one[i];
                Form::new(vec![
                    Field::choice("Data", "Column of the values", &D_NAMES, a.data),
                    Field::choice(
                        "Frequency",
                        "Column of how often each value occurs, or 1",
                        &FREQ_NAMES,
                        a.freq.map_or(0, |f| f + 1),
                    ),
                    Field::choice("Plot", "Plot as a histogram or a box plot", &PLOTS, a.boxplot as usize),
                ])
            }
            Mode::Two => {
                let a = self.two[i];
                Form::new(vec![
                    Field::choice("Independent", "Column of the x values", &C_NAMES, a.x),
                    Field::choice("Dependent", "Column of the y values", &C_NAMES, a.y),
                    Field::choice("Fit", "Choose the fit", &Fit::NAMES, a.fit.index()),
                ])
            }
        }
    }

    fn plot_form(&self) -> Form {
        let w = self.win[self.mode.i()];
        let mut fields = Vec::new();
        if self.mode == Mode::One {
            fields.push(Field::number("H Width", "Enter width of each bar", self.hist.1));
            fields.push(Field::number("H Start", "Enter where the first bar starts", self.hist.0));
        }
        fields.extend([
            Field::number("X min", "Enter minimum horizontal value", w.xmin),
            Field::number("X max", "Enter maximum horizontal value", w.xmax),
            Field::number("Y min", "Enter minimum vertical value", w.ymin),
            Field::number("Y max", "Enter maximum vertical value", w.ymax),
        ]);
        Form::new(fields)
    }

    fn apply_form(&mut self) {
        let Some((to, f)) = &self.form else { return };
        match *to {
            FormFor::Analysis(i) => match self.mode {
                Mode::One => {
                    let fr = f.choice("Frequency");
                    self.one[i].data = f.choice("Data").min(COLS - 1);
                    self.one[i].freq = (fr > 0).then(|| (fr - 1).min(COLS - 1));
                    self.one[i].boxplot = f.choice("Plot") == 1;
                    self.stale[0] = true;
                }
                Mode::Two => {
                    self.two[i].x = f.choice("Independent").min(COLS - 1);
                    self.two[i].y = f.choice("Dependent").min(COLS - 1);
                    self.two[i].fit = Fit::ALL[f.choice("Fit").min(Fit::ALL.len() - 1)];
                    self.stale[1] = true;
                }
            },
            FormFor::SymbSetup => {
                let m = if f.choice("Mode") == 1 { Mode::Two } else { Mode::One };
                self.set_mode(m);
            }
            FormFor::PlotSetup => {
                let (a, b, c, d) = (f.number("X min"), f.number("X max"), f.number("Y min"), f.number("Y max"));
                if a < b && c < d {
                    self.win[self.mode.i()] = Window { xmin: a, xmax: b, ymin: c, ymax: d };
                }
                if self.mode == Mode::One {
                    let (hw, hs) = (f.number("H Width"), f.number("H Start"));
                    if hw > 0.0 && hw.is_finite() && hs.is_finite() {
                        self.hist = (hs, hw);
                    }
                }
                // Set by hand: kept until the data changes again.
                self.stale[self.mode.i()] = false;
                self.trace = None;
            }
        }
    }

    fn form_action(&mut self, a: FormAction) -> AppAction {
        match a {
            FormAction::None => AppAction::None,
            FormAction::Redraw => AppAction::Redraw,
            FormAction::Changed => {
                self.apply_form();
                AppAction::Redraw
            }
            FormAction::Close => {
                self.apply_form();
                self.form = None;
                AppAction::Redraw
            }
        }
    }

    fn toggle_symb(&mut self, i: usize) {
        match self.mode {
            Mode::One => self.one[i].on = !self.one[i].on,
            Mode::Two => self.two[i].on = !self.two[i].on,
        }
        self.stale[self.mode.i()] = true;
        self.trace = None;
    }

    fn handle_symb(&mut self, key: Key) -> AppAction {
        match key {
            Key::Up => self.symb_sel = (self.symb_sel + ANALYSES - 1) % ANALYSES,
            Key::Down => self.symb_sel = (self.symb_sel + 1) % ANALYSES,
            Key::Enter => self.form = Some((FormFor::Analysis(self.symb_sel), self.analysis_form(self.symb_sel))),
            Key::Esc => return AppAction::Exit,
            _ => return AppAction::None,
        }
        AppAction::Redraw
    }

    const SYMB_ROW: i32 = ROW + 8;

    fn touch_symb(&mut self, x: u16, y: u16) -> AppAction {
        let row = (y as i32 - TOP) / Self::SYMB_ROW;
        if !(0..ANALYSES as i32).contains(&row) || (y as i32) < TOP {
            return AppAction::None;
        }
        let row = row as usize;
        if x < 24 {
            self.toggle_symb(row);
        } else if row == self.symb_sel {
            return self.handle_symb(Key::Enter);
        }
        self.symb_sel = row;
        AppAction::Redraw
    }

    // ---- Plot ----

    /// Fit the window (and the histogram's bins) to the data of the analyses that are on.
    pub fn autoscale(&mut self) {
        let m = self.mode.i();
        self.stale[m] = false;
        self.trace = None;
        let on = self.on();
        match self.mode {
            Mode::One => {
                let vals: Vec<f64> =
                    on.iter().filter_map(|&i| self.one_var(i).ok()).flat_map(|s| [s.min, s.max]).collect();
                let (Some(lo), Some(hi)) =
                    (vals.iter().copied().reduce(f64::min), vals.iter().copied().reduce(f64::max))
                else {
                    self.win[m] = Window::default();
                    return;
                };
                let width = nice_number(if hi > lo { (hi - lo) / 8.0 } else { 1.0 });
                let start = libm::floor(lo / width) * width;
                let end = start + (libm::floor((hi - start) / width) + 1.0) * width;
                self.hist = (start, width);
                let tallest =
                    on.iter().filter(|&&i| !self.one[i].boxplot).flat_map(|&i| self.bins(i)).fold(0.0, f64::max);
                let boxes = on.iter().filter(|&&i| self.one[i].boxplot).count() as f64;
                let top = if tallest > 0.0 { tallest * (1.15 + 0.3 * boxes) } else { 1.0 };
                self.win[m] = Window { xmin: start - width, xmax: end + width, ymin: -top * 0.08, ymax: top };
            }
            Mode::Two => {
                let pts: Vec<(f64, f64)> =
                    on.iter().flat_map(|&i| self.pairs(i)).filter(|p| p.0.is_finite() && p.1.is_finite()).collect();
                if pts.is_empty() {
                    self.win[m] = Window::default();
                    return;
                }
                let span = |v: &mut dyn Iterator<Item = f64>| {
                    let (lo, hi) = v.fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), x| (a.min(x), b.max(x)));
                    let pad = if hi > lo { (hi - lo) * 0.1 } else { 1.0 };
                    (lo - pad, hi + pad)
                };
                let (xmin, xmax) = span(&mut pts.iter().map(|p| p.0));
                let (ymin, ymax) = span(&mut pts.iter().map(|p| p.1));
                self.win[m] = Window { xmin, xmax, ymin, ymax };
            }
        }
    }

    fn bins(&self, i: usize) -> Vec<f64> {
        let a = self.one[i];
        let d = &self.data[0];
        stats::histogram(&d[a.data], a.freq.map(|f| d[f].as_slice()), self.hist.0, self.hist.1)
    }

    /// The 2Var points of analysis `i`, sorted by x (the trace order).
    fn sorted_pairs(&self, i: usize) -> Vec<(f64, f64)> {
        let mut p = self.pairs(i);
        p.sort_by(|a, b| a.0.total_cmp(&b.0));
        p
    }

    /// How many places the trace can stop at in analysis `i`.
    fn trace_len(&self, i: usize) -> usize {
        match self.mode {
            Mode::One if self.one[i].boxplot => 5 * self.one_var(i).is_ok() as usize,
            Mode::One => self.bins(i).len(),
            Mode::Two => self.pairs(i).len(),
        }
    }

    fn toggle_trace(&mut self) {
        if self.trace.take().is_some() {
            return;
        }
        self.trace = self.on().into_iter().find(|&i| self.trace_len(i) > 0).map(|i| (i, 0));
    }

    fn move_trace(&mut self, step: isize, between: bool) {
        let Some((a, pos)) = self.trace else { return };
        if between {
            let on: Vec<usize> = self.on().into_iter().filter(|&i| self.trace_len(i) > 0).collect();
            if let Some(k) = on.iter().position(|&i| i == a) {
                let b = on[(k as isize + step).rem_euclid(on.len() as isize) as usize];
                self.trace = Some((b, pos.min(self.trace_len(b) - 1)));
            }
        } else {
            let n = self.trace_len(a);
            if n > 0 {
                self.trace = Some((a, (pos as isize + step).clamp(0, n as isize - 1) as usize));
            }
        }
        // Keep the traced place in view.
        if let Some(x) = self.trace_point().map(|p| p.0) {
            let w = &mut self.win[self.mode.i()];
            if x < w.xmin || x > w.xmax {
                let mid = (w.xmin + w.xmax) / 2.0;
                w.shift(x - mid, 0.0);
            }
        }
    }

    /// The traced place in the plane (y is NaN on a box plot), and the readout.
    fn trace_point(&self) -> Option<(f64, f64, String)> {
        let (a, pos) = self.trace?;
        match self.mode {
            Mode::One if self.one[a].boxplot => {
                let s = self.one_var(a).ok()?;
                let parts = [("Min", s.min), ("Q1", s.q1), ("Med", s.median), ("Q3", s.q3), ("Max", s.max)];
                let (name, v) = parts[pos.min(4)];
                Some((v, f64::NAN, format!("H{}  {name} = {}", a + 1, short(v))))
            }
            Mode::One => {
                let n = *self.bins(a).get(pos)?;
                let (s, w) = self.hist;
                let lo = s + pos as f64 * w;
                Some((lo + w / 2.0, n, format!("H{}  [{}, {})  n = {}", a + 1, short(lo), short(lo + w), short(n))))
            }
            Mode::Two => {
                let (x, y) = *self.sorted_pairs(a).get(pos)?;
                let fit = self.model(a).ok().map_or(String::new(), |m| format!("  fit {}", short(m.eval(x))));
                Some((x, y, format!("S{}  ({}, {}){fit}", a + 1, short(x), short(y))))
            }
        }
    }

    fn handle_plot(&mut self, key: Key) -> AppAction {
        let m = self.mode.i();
        let w = self.win[m];
        match (key, self.trace.is_some()) {
            (Key::Left, true) => self.move_trace(-1, false),
            (Key::Right, true) => self.move_trace(1, false),
            (Key::Up, true) => self.move_trace(-1, true),
            (Key::Down, true) => self.move_trace(1, true),
            (Key::Left, false) => self.win[m].shift(-(w.xmax - w.xmin) / 10.0, 0.0),
            (Key::Right, false) => self.win[m].shift((w.xmax - w.xmin) / 10.0, 0.0),
            (Key::Up, false) => self.win[m].shift(0.0, (w.ymax - w.ymin) / 10.0),
            (Key::Down, false) => self.win[m].shift(0.0, -(w.ymax - w.ymin) / 10.0),
            (Key::Plus, _) => self.zoom(0.5),
            (Key::Minus, _) => self.zoom(2.0),
            (Key::Enter, _) => self.toggle_trace(),
            (Key::Menu, _) => self.plot_menu = !self.plot_menu,
            (Key::Esc, true) => self.trace = None,
            (Key::Esc, false) => return AppAction::Exit,
            _ => return AppAction::None,
        }
        AppAction::Redraw
    }

    fn zoom(&mut self, f: f64) {
        let tx = self.trace_point().map(|p| p.0);
        let w = &mut self.win[self.mode.i()];
        let cx = tx.unwrap_or((w.xmin + w.xmax) / 2.0);
        let cy = (w.ymin + w.ymax) / 2.0;
        w.zoom(f, cx, cy, (true, true));
    }

    fn touch_plot(&mut self, x: u16, y: u16, phase: TouchPhase) -> AppAction {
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
                let w = &mut self.win[self.mode.i()];
                let (ux, uy) = (w.dx(), w.dy());
                w.shift(-dx as f64 * ux, dy as f64 * uy);
                self.touch = Some((x, y, true));
                AppAction::Redraw
            }
            TouchPhase::Up => {
                self.touch = None;
                AppAction::None
            }
        }
    }

    // ---- keys ----

    fn picked(&mut self, p: Picked, sys: &System) -> AppAction {
        match p {
            Picked::None => AppAction::None,
            Picked::Redraw => AppAction::Redraw,
            Picked::Close => {
                self.data_menu = None;
                AppAction::Redraw
            }
            Picked::Insert(cmd) => {
                self.data_menu = None;
                match cmd.strip_prefix("list:").and_then(|k| k.parse::<usize>().ok()) {
                    Some(k) => self.load_list(k, sys),
                    None => self.data_command(&cmd),
                }
                AppAction::Redraw
            }
        }
    }

    fn key(&mut self, key: Key, sys: &System) -> AppAction {
        if let Some(p) = &mut self.data_menu {
            let p = p.handle(Event::Key { key, pressed: true });
            return self.picked(p, sys);
        }
        let typing = self.edit.is_some() || self.form.as_ref().is_some_and(|(_, f)| f.editing());
        if typing {
            if let Some((_, f)) = &mut self.form {
                let a = f.handle(Event::Key { key, pressed: true }, sys);
                return self.form_action(a);
            }
            return self.handle_num(key, false, sys);
        }
        // The view keys, from anywhere but a line being typed; with Shift, their setup.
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
            if self.form.is_some() {
                self.apply_form();
                self.form = None;
            }
            self.results = None;
            if shift && v == View::Symb {
                let f = Form::new(vec![Field::choice("Mode", "One variable or two", &MODES, self.mode.i())]);
                self.form = Some((FormFor::SymbSetup, f));
                return AppAction::Redraw;
            }
            if shift && v == View::Plot {
                if self.stale[self.mode.i()] {
                    self.autoscale();
                }
                self.form = Some((FormFor::PlotSetup, self.plot_form()));
                return AppAction::Redraw;
            }
            return self.go(v);
        }
        if let Some((_, f)) = &mut self.form {
            let a = f.handle(Event::Key { key, pressed: true }, sys);
            return self.form_action(a);
        }
        match self.view {
            View::Symb => self.handle_symb(key),
            View::Plot => self.handle_plot(key),
            View::Num => self.handle_num(key, shift, sys),
        }
    }

    fn go(&mut self, v: View) -> AppAction {
        self.view = v;
        self.edit = None;
        if v == View::Plot && self.stale[self.mode.i()] {
            self.autoscale();
        }
        AppAction::Redraw
    }

    // ---- drawing ----

    fn draw_num(&self, s: &mut Screen, sys: &System) {
        let t = s.t;
        let cols = self.cols();
        for k in 0..Self::SHOWN_COLS {
            let c = self.first_col + k;
            let x = Self::INDEX_W + k as i32 * Self::CELL_W;
            let name = self.col_name(c);
            let st = MonoTextStyle::new(LABEL, if c == self.col { t.ink } else { t.muted });
            text(s.fb, name, Point::new(x + Self::CELL_W - 6 - font::width(name), TOP + 2), st);
            s.fill(Rectangle::new(Point::new(x, TOP), Size::new(1, (BOTTOM - TOP - HELP_H - 2) as u32)), t.hair);
        }
        s.hline(TOP + Self::HEAD - 1);
        for r in 0..Self::SHOWN_ROWS {
            let row = self.first_row + r;
            let y = TOP + Self::HEAD + r as i32 * Self::CELL_H;
            let idx = format!("{}", row + 1);
            s.muted(Self::INDEX_W - 4 - font::width(&idx), y + 1, &idx);
            for k in 0..Self::SHOWN_COLS {
                let c = self.first_col + k;
                let x = Self::INDEX_W + k as i32 * Self::CELL_W;
                let on = (row, c) == (self.row, self.col);
                if on {
                    let cell =
                        Rectangle::new(Point::new(x + 1, y), Size::new(Self::CELL_W as u32 - 1, Self::CELL_H as u32));
                    s.fill(cell, t.sel);
                }
                if let Some(v) = cols[c].get(row) {
                    let txt = short(*v);
                    s.text_in(
                        x + Self::CELL_W - 6 - font::width(&txt),
                        y + 1,
                        &txt,
                        if on { t.sel_ink } else { t.ink },
                    );
                }
            }
        }
        s.hline(BOTTOM - HELP_H - 2);
        if let Some(inp) = &self.edit {
            draw_line_in(s.fb, inp, &self.edit_prefix(), LEFT, RIGHT, BOTTOM - HELP_H, sys);
            if let Some((n, _)) = &self.note {
                // The error over the grid's last row, right-aligned.
                let x = RIGHT - font::width(n);
                let y = BOTTOM - HELP_H - 2 - ROW;
                s.fill(Rectangle::new(Point::new(x - 4, y), Size::new((RIGHT - x + 4) as u32, ROW as u32)), t.paper);
                text(s.fb, n, Point::new(x, y + 1), MonoTextStyle::new(LABEL, t.accent));
            }
        } else if let Some((n, err)) = &self.note {
            if *err {
                s.error(n);
            } else {
                s.message(n);
            }
        }
    }

    fn draw_results(&self, s: &mut Screen, first: usize, sys: &System) {
        let t = s.t;
        let (heads, lines) = self.result_lines();
        let label_w = 50;
        let cw = (W - label_w - 2) / heads.len().max(1) as i32;
        let right = |k: usize, txt: &str| label_w + (k as i32 + 1) * cw - 4 - font::width(txt);
        for (k, h) in heads.iter().enumerate() {
            let c = color(h[1..].parse::<usize>().map_or(0, |n| n - 1), sys);
            text(s.fb, h, Point::new(right(k, h), TOP + 2), MonoTextStyle::new(LABEL, c));
        }
        s.hline(TOP + Self::HEAD - 1);
        let first = first.min(lines.len().saturating_sub(Self::RESULT_ROWS));
        for (r, line) in lines.iter().skip(first).take(Self::RESULT_ROWS).enumerate() {
            let y = TOP + Self::HEAD + r as i32 * ROW;
            if r % 2 == 1 {
                s.fill(Rectangle::new(Point::new(0, y), Size::new(W as u32, ROW as u32)), blend(t.hair, t.paper, 0.35));
            }
            match line {
                StatLine::Values(label, vals) => {
                    s.muted(LEFT, y + 1, label);
                    for (k, v) in vals.iter().enumerate() {
                        s.text(right(k, v), y + 1, v);
                    }
                }
                StatLine::Text(txt, err) => {
                    let shown: String = txt.chars().take(font::fit(txt, RIGHT - LEFT)).collect();
                    s.text_in(LEFT, y + 1, &shown, if *err { t.accent } else { t.ink });
                }
            }
        }
        if lines.len() > Self::RESULT_ROWS {
            let more = if first + Self::RESULT_ROWS < lines.len() { "more below" } else { "more above" };
            s.muted(RIGHT - font::width(more), BOTTOM - LROW, more);
        }
    }

    fn draw_symb(&self, s: &mut Screen, sys: &System) {
        let t = s.t;
        let rh = Self::SYMB_ROW;
        for i in 0..ANALYSES {
            let y = TOP + i as i32 * rh;
            let mid = y + rh / 2;
            let (on, name, body, kind) = match self.mode {
                Mode::One => {
                    let a = self.one[i];
                    let freq = a.freq.map_or(String::new(), |f| format!("   freq {}", D_NAMES[f]));
                    (a.on, format!("H{}:", i + 1), format!("{}{freq}", D_NAMES[a.data]), PLOTS[a.boxplot as usize])
                }
                Mode::Two => {
                    let a = self.two[i];
                    let eq = self.model(i).map_or_else(|_| String::from(a.fit.form()), |m| m.equation(short));
                    (a.on, format!("S{}:", i + 1), format!("{} {}   {eq}", C_NAMES[a.x], C_NAMES[a.y]), a.fit.name())
                }
            };
            if i == self.symb_sel {
                s.fill(Rectangle::new(Point::new(0, y), Size::new(4, rh as u32)), color(i, sys));
            }
            let boxr = Rectangle::new(Point::new(10, mid - 4), Size::new(8, 8));
            let style =
                if on { PrimitiveStyle::with_fill(color(i, sys)) } else { PrimitiveStyle::with_stroke(t.muted, 1) };
            let _ = boxr.into_styled(style).draw(s.fb);
            let ty = mid - font::CH / 2;
            let lx = s.muted(26, ty, &name) + 7;
            let kw = font::width(kind);
            let room = W - 10 - kw - 8 - lx;
            let shown: String = body.chars().take(font::fit(&body, room)).collect();
            s.text(lx, ty, &shown);
            s.muted(W - 8 - kw, ty, kind);
            let field =
                Rectangle::new(Point::new(lx - 3, y + 3), Size::new((W - 4 - (lx - 3)) as u32, (rh - 6) as u32));
            let edge = if i == self.symb_sel { t.ink } else { t.hair };
            let _ = field.into_styled(PrimitiveStyle::with_stroke(edge, 1)).draw(s.fb);
        }
        // What the selected analysis gives, under the list.
        let y = TOP + ANALYSES as i32 * rh + 6;
        let note = match self.mode {
            Mode::One => match self.one_var(self.symb_sel) {
                Ok(v) => format!("n = {}   mean = {}   median = {}", short(v.n), short(v.mean), short(v.median)),
                Err(e) => String::from(e),
            },
            Mode::Two => match (self.model(self.symb_sel), self.two_var(self.symb_sel)) {
                (Ok(m), Ok(v)) => format!("n = {}   r = {}   R² = {}", short(v.n), short(v.r), short(m.r2)),
                (Err(e), _) | (_, Err(e)) => String::from(e),
            },
        };
        s.muted(LEFT, y, &note);
    }

    fn draw_axes(&self, fb: &mut Framebuffer, sys: &System) {
        let t = sys.theme;
        let w = &self.win[self.mode.i()];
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
        text(fb, &label, Point::new(W - 4 - font::width(&label), TOP + 3), MonoTextStyle::new(LABEL, t.muted));
    }

    fn draw_plot(&self, fb: &mut Framebuffer, sys: &System) {
        let t = sys.theme;
        self.draw_axes(fb, sys);
        let w = self.win[self.mode.i()];
        let on = self.on();
        match self.mode {
            Mode::One => {
                let (start, width) = self.hist;
                for &i in on.iter().filter(|&&i| !self.one[i].boxplot) {
                    let c = color(i, sys);
                    let fill = PrimitiveStyle::with_fill(blend(c, t.paper, 0.3));
                    for (k, &n) in self.bins(i).iter().enumerate() {
                        if n <= 0.0 {
                            continue;
                        }
                        let lo = start + k as f64 * width;
                        let (x0, y0) = w.screen(lo, n);
                        let (x1, y1) = w.screen(lo + width, 0.0);
                        let r = rect(x0, y0, x1, y1);
                        let _ = r.into_styled(fill).draw(fb);
                        let edge = if self.trace == Some((i, k)) {
                            PrimitiveStyle::with_stroke(t.ink, 2)
                        } else {
                            PrimitiveStyle::with_stroke(c, 1)
                        };
                        let _ = r.into_styled(edge).draw(fb);
                    }
                }
                let boxes: Vec<usize> = on.iter().copied().filter(|&i| self.one[i].boxplot).collect();
                for (k, &i) in boxes.iter().enumerate() {
                    let Ok(s) = self.one_var(i) else { continue };
                    let c = color(i, sys);
                    let style = PrimitiveStyle::with_stroke(c, 1);
                    let (top, h) = (TOP as f64 + 22.0 + k as f64 * 30.0, 20.0);
                    let mid = top + h / 2.0;
                    let px = |v: f64| w.screen(v, 0.0).0;
                    line(fb, (px(s.min), mid), (px(s.q1), mid), style);
                    line(fb, (px(s.q3), mid), (px(s.max), mid), style);
                    line(fb, (px(s.min), top + 5.0), (px(s.min), top + h - 5.0), style);
                    line(fb, (px(s.max), top + 5.0), (px(s.max), top + h - 5.0), style);
                    let r = rect(px(s.q1), top, px(s.q3), top + h);
                    let _ = r.into_styled(PrimitiveStyle::with_fill(blend(c, t.paper, 0.3))).draw(fb);
                    let _ = r.into_styled(style).draw(fb);
                    line(fb, (px(s.median), top), (px(s.median), top + h), PrimitiveStyle::with_stroke(c, 2));
                    if let (Some((a, _)), Some((x, _, _))) = (self.trace, self.trace_point()) {
                        if a == i {
                            line(fb, (px(x), top - 3.0), (px(x), top + h + 3.0), PrimitiveStyle::with_stroke(t.ink, 1));
                        }
                    }
                    let lab = format!("H{}", i + 1);
                    text(fb, &lab, Point::new(3, mid as i32 - 5), MonoTextStyle::new(LABEL, c));
                }
            }
            Mode::Two => {
                for &i in &on {
                    let c = color(i, sys);
                    if let Ok(m) = self.model(i) {
                        let style = PrimitiveStyle::with_stroke(c, 1);
                        let mut prev: Option<(f64, f64)> = None;
                        for px in 0..W {
                            let x = w.xmin + (px as f64 + 0.5) * w.dx();
                            let y = m.eval(x);
                            let cur = y.is_finite().then(|| (px as f64, w.screen(x, y).1));
                            if let (Some(a), Some(b)) = (prev, cur) {
                                if libm::fabs(b.1 - a.1) < PH as f64 {
                                    line(fb, a, b, style);
                                }
                            }
                            prev = cur;
                        }
                    }
                    for (x, y) in self.pairs(i) {
                        let (px, py) = w.screen(x, y);
                        if (-3.0..W as f64 + 3.0).contains(&px)
                            && (TOP as f64 - 3.0..(TOP + PH) as f64 + 3.0).contains(&py)
                        {
                            fill_rect(fb, Rectangle::new(Point::new(px as i32 - 1, py as i32 - 1), Size::new(3, 3)), c);
                        }
                    }
                }
                if let Some((x, y, _)) = self.trace_point() {
                    let (px, py) = w.screen(x, y);
                    let _ = Circle::with_center(Point::new(px as i32, py as i32), 7)
                        .into_styled(PrimitiveStyle::with_stroke(t.ink, 1))
                        .draw(fb);
                }
            }
        }
        let bottom = if self.plot_menu { HEIGHT as i32 - SOFT_H } else { TOP + PH };
        if let Some((_, _, label)) = self.trace_point() {
            readout(fb, &label, sys, bottom);
        } else if on.is_empty() {
            readout(fb, "No analysis is on (Symb)", sys, bottom);
        }
        if !self.plot_menu {
            menu_tab(fb, sys);
        }
    }
}

/// One colour per analysis; the same in both themes.
fn color(i: usize, sys: &System) -> Rgb565 {
    const BLUE: Rgb565 = Rgb565::new(6, 28, 26);
    const GREEN: Rgb565 = Rgb565::new(5, 40, 11);
    const PURPLE: Rgb565 = Rgb565::new(18, 18, 26);
    const ORANGE: Rgb565 = Rgb565::new(29, 38, 4);
    [BLUE, sys.theme.accent, GREEN, PURPLE, ORANGE][i % 5]
}

/// `c` mixed with the paper colour, `a` = share of `c`.
fn blend(c: Rgb565, paper: Rgb565, a: f64) -> Rgb565 {
    let mix = |x: u8, y: u8| (x as f64 * a + y as f64 * (1.0 - a)) as u8;
    Rgb565::new(mix(c.r(), paper.r()), mix(c.g(), paper.g()), mix(c.b(), paper.b()))
}

/// 1, 2 or 5 × 10ⁿ: the smallest at least `raw`.
fn nice_number(raw: f64) -> f64 {
    let mag = libm::pow(10.0, libm::floor(libm::log10(raw)));
    [1.0, 2.0, 5.0, 10.0].into_iter().map(|m| m * mag).find(|s| *s >= raw * (1.0 - 1e-12)).unwrap_or(10.0 * mag)
}

/// A grid step that leaves at least `min_px` pixels between lines.
fn nice_step(units_per_px: f64, min_px: f64) -> f64 {
    nice_number(units_per_px * min_px)
}

/// A number short enough for a cell: up to 6 significant digits.
pub fn short(v: f64) -> String {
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

fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> Rectangle {
    let c = |v: f64| v.clamp(-4000.0, 4000.0) as i32;
    let (l, r) = (c(x0.min(x1)), c(x0.max(x1)));
    let (t, b) = (c(y0.min(y1)), c(y0.max(y1)));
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

impl App for Stats {
    fn name(&self) -> &str {
        "Stats"
    }

    /// `stats(...)` from Calc or the CAS: one list into D1 (1Var), two into C1 and C2 (2Var), the
    /// first analysis on them, then the Plot view fitted to the data.
    fn receive(&mut self, req: &prisme_sdk::ui::request::Request, _: &mut System) -> Result<String, String> {
        let prisme_sdk::ui::request::Request::Stats(cols) = req else {
            return Err(format!("Stats takes lists, not {}", req.app()));
        };
        let said = match cols.as_slice() {
            [d] if !d.is_empty() => {
                self.set_mode(Mode::One);
                self.set_column(0, d);
                let h = self.one_var_set(0);
                (h.on, h.data, h.freq) = (true, 0, None);
                format!("D1, {} values", d.len())
            }
            [x, y] if !x.is_empty() && x.len() == y.len() => {
                self.set_mode(Mode::Two);
                self.set_column(0, x);
                self.set_column(1, y);
                let s = self.two_var_set(0);
                (s.on, s.x, s.y) = (true, 0, 1);
                format!("C1, C2, {} points", x.len())
            }
            [x, y] if x.len() != y.len() => {
                return Err(format!("stats: the lists have different lengths ({} and {})", x.len(), y.len()))
            }
            [] | [_] | [_, _] => return Err("stats: the list is empty".into()),
            _ => return Err("stats: one list (1Var) or two (2Var)".into()),
        };
        (self.results, self.form, self.data_menu, self.plot_menu, self.note) = (None, None, None, false, None);
        self.go(View::Plot);
        Ok(said)
    }

    /// "2Var Numeric View": the mode names the app ("Stats" would not fit with the views' names).
    fn title(&self, _: &System) -> String {
        let m = self.mode.name();
        match (&self.form, self.view) {
            (Some((FormFor::Analysis(i), _)), _) => {
                format!("{m}: {}{}", if self.mode == Mode::One { 'H' } else { 'S' }, i + 1)
            }
            (Some((FormFor::SymbSetup, _)), _) => format!("{m} Symbolic Setup"),
            (Some((FormFor::PlotSetup, _)), _) => format!("{m} Plot Setup"),
            _ if self.results.is_some() => format!("{m} Results"),
            (None, View::Symb) => format!("{m} Symbolic View"),
            (None, View::Plot) => format!("{m} Plot"),
            (None, View::Num) => format!("{m} Numeric View"),
        }
    }

    fn help(&self, _: &System) -> Option<String> {
        if let Some((_, f)) = &self.form {
            return Some(f.help().into());
        }
        match self.view {
            View::Symb => Some("Enter: edit   on/off: use in stats and plot   Shift+Symb: mode".into()),
            View::Num if self.edit.is_none() && self.note.is_none() && self.results.is_none() => {
                Some("Type a value, Enter stores   Backspace: delete   Shift+Plot: bins".into())
            }
            _ => None,
        }
    }

    fn softkeys_shown(&self) -> bool {
        self.form.is_some() || self.view != View::Plot || self.plot_menu
    }

    fn clear(&mut self, _: &mut System) -> bool {
        if let Some((_, f)) = &mut self.form {
            f.reset();
            self.apply_form();
            return true;
        }
        if self.view == View::Num && self.results.is_none() && self.edit.is_none() {
            // Clear: the current column.
            self.data_command("clear");
            return true;
        }
        false
    }

    /// The clipboard on the cell being typed or the form's field (prisme_ui::clipboard).
    fn clip(&mut self, op: prisme_sdk::ui::clipboard::Clip, sys: &mut System) -> bool {
        match (&mut self.edit, &mut self.form) {
            (Some(e), _) => e.clip(op, sys),
            (None, Some((_, f))) => f.clip(op, sys),
            (None, None) => false,
        }
    }

    fn alpha(&self) -> Alpha {
        match (&self.edit, &self.form) {
            (Some(e), _) => e.alpha,
            (None, Some((_, f))) => f.alpha(),
            (None, None) => Alpha::Off,
        }
    }

    fn shift(&self) -> Option<bool> {
        match (&self.edit, &self.form) {
            (Some(e), _) => Some(e.shift),
            (None, Some((_, f))) => f.shift(),
            (None, None) => None,
        }
    }

    fn softkeys(&self, _: &System) -> [&str; 6] {
        if let Some((_, f)) = &self.form {
            let mut k = f.softkeys();
            if !f.editing() {
                k[5] = "OK";
            }
            return k;
        }
        let other = self.mode.other().name();
        match self.view {
            View::Num if self.results.is_some() => ["", "", "", "", "", "OK"],
            View::Num if self.edit.is_some() => ["", "", "", "", "cancel", "OK"],
            View::Num => ["edit", "ins", "del", "stats", ">Data", other],
            View::Symb => ["edit", "on/off", other, "", "plot", "num"],
            View::Plot => {
                ["zoom+", "zoom-", if self.trace.is_some() { "untrace" } else { "trace" }, "auto", "symb", "menu"]
            }
        }
    }

    fn handle(&mut self, ev: Event, sys: &mut System) -> AppAction {
        match ev {
            Event::Key { key, pressed: true } => self.key(key, sys),
            Event::Touch { .. } if self.data_menu.is_some() => {
                let Some(p) = &mut self.data_menu else { return AppAction::None };
                let p = p.handle(ev);
                self.picked(p, sys)
            }
            Event::Touch { .. } if self.form.is_some() => {
                let Some((_, f)) = &mut self.form else { return AppAction::None };
                let a = f.handle(ev, sys);
                self.form_action(a)
            }
            Event::Touch { x, y, phase } => match self.view {
                View::Plot => self.touch_plot(x, y, phase),
                _ if phase != TouchPhase::Up => AppAction::None,
                View::Symb => self.touch_symb(x, y),
                View::Num => self.touch_num(x, y),
            },
            Event::Pinch { x, y, scale_milli, spread, .. }
                if self.view == View::Plot && self.form.is_none() && scale_milli > 0 =>
            {
                // As in Graph's auto zoom: fingers side by side zoom x, one above the other y.
                let w = &mut self.win[self.mode.i()];
                let (cx, cy) = w.plane(x as f64, y as f64);
                w.zoom(1000.0 / scale_milli as f64, cx, cy, zoom::Axes::Auto.for_pinch(spread));
                AppAction::Redraw
            }
            _ => AppAction::None,
        }
    }

    fn softkey(&mut self, index: usize, sys: &mut System) -> AppAction {
        self.data_menu = None;
        if let Some((_, f)) = &mut self.form {
            if index == 5 && !f.editing() {
                return self.form_action(FormAction::Close);
            }
            let a = f.softkey(index);
            return self.form_action(a);
        }
        match (self.view, index) {
            (View::Num, 5) if self.results.is_some() => self.results = None,
            (View::Num, _) if self.results.is_some() => return AppAction::None,
            (View::Num, 4) if self.edit.is_some() => {
                self.edit = None;
                self.note = None;
            }
            (View::Num, 5) if self.edit.is_some() => return self.handle_num(Key::Enter, false, sys),
            (View::Num, _) if self.edit.is_some() => return AppAction::None,
            (View::Num, 0) => self.start_edit(),
            (View::Num, 1) => self.insert_row(),
            (View::Num, 2) => self.delete_row(),
            (View::Num, 3) => self.results = Some(0),
            (View::Num, 4) => self.open_data_menu(sys),
            (View::Num, 5) | (View::Symb, 2) => self.set_mode(self.mode.other()),
            (View::Symb, 0) => return self.handle_symb(Key::Enter),
            (View::Symb, 1) => self.toggle_symb(self.symb_sel),
            (View::Symb, 4) => return self.go(View::Plot),
            (View::Symb, 5) => return self.go(View::Num),
            (View::Plot, 0) => self.zoom(0.5),
            (View::Plot, 1) => self.zoom(2.0),
            (View::Plot, 2) => self.toggle_trace(),
            (View::Plot, 3) => self.autoscale(),
            (View::Plot, 4) => return self.go(View::Symb),
            (View::Plot, 5) => self.plot_menu = false,
            _ => return AppAction::None,
        }
        AppAction::Redraw
    }

    fn insert(&mut self, text: &str) -> Option<AppAction> {
        let inp = self.edit.as_mut()?;
        inp.type_text(text);
        Some(AppAction::Redraw)
    }

    fn draw(&self, fb: &mut Framebuffer, sys: &System) {
        let mut s = Screen::new(fb, sys);
        s.clear();
        if let Some((_, f)) = &self.form {
            return f.draw(s.fb, sys);
        }
        match self.view {
            View::Num => match self.results {
                Some(first) => self.draw_results(&mut s, first, sys),
                None => self.draw_num(&mut s, sys),
            },
            View::Symb => self.draw_symb(&mut s, sys),
            View::Plot => self.draw_plot(s.fb, sys),
        }
        if let Some(p) = &self.data_menu {
            p.draw(fb, sys);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nice_numbers() {
        assert_eq!(nice_number(0.7), 1.0);
        assert_eq!(nice_number(1.0), 1.0);
        assert_eq!(nice_number(1.2), 2.0);
        assert_eq!(nice_number(30.0), 50.0);
        assert_eq!(nice_number(0.03), 0.05);
    }

    #[test]
    fn short_numbers() {
        assert_eq!(short(2.0 / 3.0), "0.666667");
        assert_eq!(short(1234567.0), "1234570");
        assert_eq!(short(1.0e12), "1.000E12");
    }
}
