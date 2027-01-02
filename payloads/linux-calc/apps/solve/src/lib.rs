//! Solve: HP's Solve and Linear Solver apps in one, on two pages.
//!
//! **Equations** (HP Solve)
//! - **Symb**: equations E1 to E9, each with a check box. `X^2+Y^2=25`, or an expression that
//!   equals 0. ↑↓ choose, Enter (or typing) edits, "check" (or a tap on the box) chooses the
//!   equations to solve, Backspace empties a line, Shift+Esc clears them all.
//! - **Num**: every variable of the checked equations with its value: the Home variables (A, B..,
//!   shared with Calc) and X, Y, T and small letters, kept by the app. Enter or typing sets a
//!   value (an expression is worked out). **Solve** solves for the selected variable, starting
//!   from its value; the answer is stored back, so Calc sees it, and the help line says what it
//!   is: Zero, Sign reversal (a discontinuity), Extremum (|left − right| is smallest there but
//!   not 0), or No solution found. With several checked equations, mark as many unknowns as
//!   equations ("unknown", or tap the box) and Solve solves the system.
//!
//! **Linear system** (HP Linear Solver): the coefficients and constants of 2 to 6 equations
//! (2×2 and 3×3 soft keys, "size" up to 6×6), expressions allowed; the solution shows as you
//! type, or that there is none or infinitely many.
//!
//! Symb and Num switch views; "linear" and "eqns" switch pages. Esc cancels an edit, then leaves.

#![no_std]

extern crate alloc;

pub mod equation;
pub mod linear;
pub mod solver;

use alloc::collections::BTreeSet;

use prisme_sdk::prelude::*;
use prisme_sdk::ui::font::CH;
use prisme_sdk::ui::input::{draw_line_in, tap_line_in, Alpha};

use crate::equation::{shown, Equation};
use crate::linear::Solution;
use crate::solver::Root;

/// Equation slots, E1 to E9, as on HP OS.
pub const SLOTS: usize = 9;
/// The largest linear system.
pub const MAX_N: usize = 6;

const W: i32 = prisme_sdk::ui::WIDTH_I;
/// Line pitch of the Symbolic view.
const SYMB_ROW: i32 = ROW + 6;
/// Line pitch of the Numeric view and the grid.
const NUM_ROW: i32 = ROW + 4;
const NUM_ROWS: usize = ((BOTTOM - HELP_H - TOP - 2 - LROW) / NUM_ROW) as usize;
/// Left edge of the values in the Num view.
const NUM_X: i32 = 48;

/// Left edge of the equation in Symb row `i` (after its "E1:" label), drawn or typed.
fn symb_x(i: usize) -> i32 {
    22 + font::width(&format!("E{}:", i + 1)) + 5
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    /// HP Solve: Symb and Num views.
    Equations,
    /// HP Linear Solver.
    Linear,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
    Symb,
    Num,
}

#[derive(Clone, Debug, Default)]
struct Slot {
    src: String,
    eq: Option<Equation>,
    on: bool,
    error: Option<String>,
}

impl Slot {
    fn set(&mut self, src: &str) {
        self.src = src.trim().into();
        self.eq = None;
        self.error = None;
        self.on = false;
        if self.src.is_empty() {
            return;
        }
        match equation::read(&self.src) {
            Ok(e) => {
                self.eq = Some(e);
                self.on = true;
            }
            Err(e) => self.error = Some(e),
        }
    }
}

pub struct Solve {
    page: Page,
    view: View,
    slots: Vec<Slot>,
    symb_sel: usize,
    num_sel: usize,
    num_first: usize,
    /// The line being typed (an equation, a value or a coefficient).
    edit: Option<TextInput>,
    /// Shift pressed while not typing: the next key types its shifted text.
    shift: bool,
    /// Values of the variables that are not Home variables (X, Y, T, small letters).
    own: Vec<(String, f64)>,
    /// The unknowns marked for a system.
    marked: BTreeSet<String>,
    /// What the last Solve found, for the help line.
    result: Option<String>,
    n: usize,
    /// Augmented rows, as typed: n coefficients then the constant.
    cells: Vec<Vec<String>>,
    cell: (usize, usize),
    size_menu: Option<Picker>,
}

impl Default for Solve {
    fn default() -> Self {
        Self::new()
    }
}

/// A number short enough for `room` pixels: fewer digits until it fits.
pub fn fit_number(x: f64, room: i32, sys: &System) -> String {
    let s = sys.number(x);
    if font::width(&s) <= room {
        return s;
    }
    let mag = if x == 0.0 { 0 } else { libm::floor(libm::log10(libm::fabs(x))) as i32 };
    for digits in (1..12).rev() {
        let s = if (-3..digits).contains(&mag) {
            let p = libm::pow(10.0, (digits - 1 - mag) as f64);
            prisme_sdk::math::format(libm::round(x * p) / p)
        } else {
            // 1.5E3, 1.5E-3, as the Prime writes them; no ".0".
            format!("{:.*E}", (digits - 1) as usize, x).replace(".0E", "E")
        };
        if font::width(&s) <= room {
            return s;
        }
    }
    "…".into()
}

impl Solve {
    pub fn new() -> Self {
        Solve {
            page: Page::Equations,
            view: View::Symb,
            slots: (0..SLOTS).map(|_| Slot::default()).collect(),
            symb_sel: 0,
            num_sel: 0,
            num_first: 0,
            edit: None,
            shift: false,
            own: Vec::new(),
            marked: BTreeSet::new(),
            result: None,
            n: 3,
            cells: (0..MAX_N).map(|_| (0..=MAX_N).map(|_| String::new()).collect()).collect(),
            cell: (0, 0),
            size_menu: None,
        }
    }

    pub fn page(&self) -> Page {
        self.page
    }

    pub fn view(&self) -> View {
        self.view
    }

    /// Set equation `i` (0-based) as if typed; it is checked when it reads.
    pub fn set_equation(&mut self, i: usize, src: &str) {
        self.slots[i].set(src);
    }

    pub fn equation(&self, i: usize) -> &str {
        &self.slots[i].src
    }

    pub fn checked(&self, i: usize) -> bool {
        self.slots[i].on
    }

    /// The last Solve's message.
    pub fn result(&self) -> Option<&str> {
        self.result.as_deref()
    }

    /// The linear system's size.
    pub fn size(&self) -> usize {
        self.n
    }

    /// Set a cell of the linear system (row, column; column n is the constant).
    pub fn set_cell(&mut self, r: usize, c: usize, src: &str) {
        self.cells[r][c] = src.into();
    }

    // ---- variables ----

    /// The variables of the checked equations, in alphabetical order of their names on screen
    /// (as the parser keeps them: `x` for X).
    pub fn variables(&self) -> Vec<String> {
        let mut set = BTreeSet::new();
        for e in self.slots.iter().filter(|s| s.on).filter_map(|s| s.eq.as_ref()) {
            e.variables(&mut set);
        }
        let mut v: Vec<String> = set.into_iter().collect();
        v.sort_by_key(|a| shown(a));
        v
    }

    /// The variable selected in the Num view.
    pub fn selected_variable(&self) -> Option<String> {
        self.variables().get(self.num_sel).cloned()
    }

    /// A variable's value: Home variables from the system (0 when not set, as on HP OS).
    pub fn value(&self, name: &str, sys: &System) -> f64 {
        match prisme_sdk::math::var_index(name) {
            Some(i) => sys.vars[i].unwrap_or(0.0),
            None => self.own.iter().find(|(n, _)| n == name).map_or(0.0, |(_, v)| *v),
        }
    }

    fn store(&mut self, name: &str, v: f64, sys: &mut System) {
        match prisme_sdk::math::var_index(name) {
            Some(i) => sys.vars[i] = Some(v),
            None => match self.own.iter_mut().find(|(n, _)| n == name) {
                Some(e) => e.1 = v,
                None => self.own.push((name.into(), v)),
            },
        }
    }

    fn degrees(sys: &System) -> bool {
        sys.angle == Angle::Deg
    }

    /// Work out what is typed for a value, with the variables' values.
    fn evaluate(&self, src: &str, sys: &System) -> Result<f64, String> {
        let node = prisme_sdk::math::parse_letters(src).map_err(|e| e.to_string())?;
        let ctx = prisme_sdk::math::Ctx { degrees: Self::degrees(sys), ..Default::default() };
        let look = |n: &str| equation::is_variable(n).then(|| self.value(n, sys));
        node.eval_with(&ctx, &look).map_err(|e| e.to_string())
    }

    // ---- solving ----

    fn checked_count(&self) -> usize {
        self.slots.iter().filter(|s| s.on && s.eq.is_some()).count()
    }

    /// The unknowns Solve would solve for, or why it cannot.
    fn unknowns(&self) -> Result<Vec<String>, String> {
        let eqs = self.checked_count();
        let vars = self.variables();
        if eqs == 0 {
            return Err("No equation checked".into());
        }
        if vars.is_empty() {
            return Err("No variable to solve for".into());
        }
        let marked: Vec<String> = vars.iter().filter(|v| self.marked.contains(*v)).cloned().collect();
        if eqs == 1 {
            return Ok(match marked.as_slice() {
                [one] => vec![one.clone()],
                _ => vec![vars[self.num_sel.min(vars.len() - 1)].clone()],
            });
        }
        if marked.len() == eqs {
            return Ok(marked);
        }
        if marked.is_empty() && vars.len() == eqs {
            return Ok(vars);
        }
        Err(format!("Mark {eqs} unknowns for {eqs} equations"))
    }

    /// Solve the checked equations; the answers go to the variables.
    pub fn solve(&mut self, sys: &mut System) {
        self.result = Some(match self.unknowns() {
            Err(e) => e,
            Ok(unknowns) => self.solve_for(&unknowns, sys),
        });
    }

    fn solve_for(&mut self, unknowns: &[String], sys: &mut System) -> String {
        let eqs: Vec<Equation> = self.slots.iter().filter(|s| s.on).filter_map(|s| s.eq.clone()).collect();
        let deg = Self::degrees(sys);
        let guess: Vec<f64> = unknowns.iter().map(|u| self.value(u, sys)).collect();
        let found = {
            let fixed = |n: &str| equation::is_variable(n).then(|| self.value(n, sys));
            if let ([eq], [u]) = (eqs.as_slice(), unknowns) {
                let f = |x: f64| eq.residual(deg, &|n: &str| if n == u { Some(x) } else { fixed(n) });
                solver::solve(&f, guess[0]).map(|Root { x, kind }| (vec![x], kind.message()))
            } else {
                let f = |x: &[f64]| -> Option<Vec<f64>> {
                    let look = |n: &str| match unknowns.iter().position(|u| u == n) {
                        Some(i) => Some(x[i]),
                        None => fixed(n),
                    };
                    eqs.iter().map(|e| e.residual(deg, &look)).collect()
                };
                solver::solve_system(&f, &guess).map(|x| (x, "Zero"))
            }
        };
        match found {
            Some((x, message)) => {
                for (u, v) in unknowns.iter().zip(x) {
                    self.store(u, v, sys);
                }
                message.into()
            }
            None => "No solution found".into(),
        }
    }

    /// The linear system's solution, or the first cell that does not read.
    pub fn linear_solution(&self, sys: &System) -> Result<Solution, String> {
        let n = self.n;
        let mut rows = Vec::new();
        for (r, cells) in self.cells.iter().take(n).enumerate() {
            let mut row = Vec::new();
            for (c, s) in cells.iter().take(n + 1).enumerate() {
                let s = s.trim();
                let v = if s.is_empty() {
                    0.0
                } else {
                    eval(sys, s).map_err(|e| format!("{}: {e}", cell_name(r, c, n)))?
                };
                row.push(v);
            }
            rows.push(row);
        }
        Ok(linear::solve(rows))
    }

    // ---- keys ----

    fn go(&mut self, page: Page, view: View) -> AppAction {
        self.page = page;
        self.view = view;
        self.edit = None;
        self.size_menu = None;
        if page == Page::Equations && view == View::Num {
            let n = self.variables().len();
            self.num_sel = self.num_sel.min(n.saturating_sub(1));
            self.keep_num_visible();
        }
        AppAction::Redraw
    }

    fn keep_num_visible(&mut self) {
        if self.num_sel < self.num_first {
            self.num_first = self.num_sel;
        } else if self.num_sel >= self.num_first + NUM_ROWS {
            self.num_first = self.num_sel + 1 - NUM_ROWS;
        }
    }

    fn start_edit(&mut self, start: &str) {
        let mut inp = TextInput::new();
        inp.set(start);
        self.edit = Some(inp);
    }

    /// The text an edit of the selected field starts with.
    fn current_text(&self, sys: &System) -> Option<String> {
        match (self.page, self.view) {
            (Page::Linear, _) => Some(self.cells[self.cell.0][self.cell.1].clone()),
            (_, View::Symb) => Some(self.slots[self.symb_sel].src.clone()),
            (_, View::Num) => self.variables().get(self.num_sel).map(|v| format!("{}", self.value(v, sys))),
        }
    }

    fn can_edit(&self) -> bool {
        !(self.page == Page::Equations && self.view == View::Num && self.variables().is_empty())
    }

    /// Typing over a field, as on HP OS: a key that types something starts a new entry with it.
    fn type_over(&mut self, key: Key) -> AppAction {
        if !self.can_edit() {
            return AppAction::None;
        }
        let mut inp = TextInput::new();
        if core::mem::take(&mut self.shift) {
            inp.key(Key::Shift);
        }
        match inp.key(key) {
            Input::Changed if !inp.text().is_empty() || key == Key::Alpha => {
                self.edit = Some(inp);
                AppAction::Redraw
            }
            _ => AppAction::None,
        }
    }

    /// Enter in an edit: keep what was typed.
    fn commit(&mut self, line: &str, sys: &mut System) {
        self.edit = None;
        match (self.page, self.view) {
            (Page::Equations, View::Symb) => {
                self.slots[self.symb_sel].set(line);
                if self.slots[self.symb_sel].eq.is_some() && self.symb_sel + 1 < SLOTS {
                    self.symb_sel += 1;
                }
            }
            (Page::Equations, View::Num) => {
                let vars = self.variables();
                let Some(v) = vars.get(self.num_sel) else { return };
                match self.evaluate(line, sys) {
                    Ok(x) => {
                        self.store(v, x, sys);
                        self.result = None;
                    }
                    Err(e) => self.result = Some(e),
                }
            }
            (Page::Linear, _) => {
                let (r, c) = self.cell;
                self.cells[r][c] = line.trim().into();
                // On to the next cell, row by row, as HP's grid does.
                self.cell = if c < self.n {
                    (r, c + 1)
                } else if r + 1 < self.n {
                    (r + 1, 0)
                } else {
                    (r, c)
                };
            }
        }
    }

    fn key_edit(&mut self, key: Key, sys: &mut System) -> AppAction {
        let Some(inp) = &mut self.edit else { return AppAction::None };
        if key == Key::Esc && !inp.selecting() {
            self.edit = None;
            return AppAction::Redraw;
        }
        match inp.key(key) {
            Input::Submit(line) => {
                self.commit(&line, sys);
                AppAction::Redraw
            }
            Input::Changed => AppAction::Redraw,
            Input::Unhandled(_) => AppAction::None,
        }
    }

    fn picked(&mut self, p: Picked) -> AppAction {
        match p {
            Picked::Insert(n) => {
                self.size_menu = None;
                self.resize(n.parse().unwrap_or(3));
                AppAction::Redraw
            }
            Picked::Close => {
                self.size_menu = None;
                AppAction::Redraw
            }
            Picked::Redraw => AppAction::Redraw,
            Picked::None => AppAction::None,
        }
    }

    fn key(&mut self, key: Key, sys: &mut System) -> AppAction {
        if let Some(m) = &mut self.size_menu {
            let p = m.handle(Event::Key { key, pressed: true });
            return self.picked(p);
        }
        if self.edit.is_some() {
            return self.key_edit(key, sys);
        }
        match key {
            Key::Symb => return self.go(Page::Equations, View::Symb),
            Key::Num if self.page == Page::Equations => return self.go(Page::Equations, View::Num),
            Key::Shift => {
                self.shift = !self.shift;
                return AppAction::None;
            }
            Key::Esc => return AppAction::Exit,
            _ => {}
        }
        let a = match (self.page, self.view) {
            (Page::Linear, _) => self.key_linear(key),
            (_, View::Symb) => self.key_symb(key),
            (_, View::Num) => self.key_num(key, sys),
        };
        if a != AppAction::None {
            self.shift = false;
            return a;
        }
        self.type_over(key)
    }

    fn key_symb(&mut self, key: Key) -> AppAction {
        match key {
            Key::Up => self.symb_sel = (self.symb_sel + SLOTS - 1) % SLOTS,
            Key::Down => self.symb_sel = (self.symb_sel + 1) % SLOTS,
            Key::Enter => self.start_edit(&self.slots[self.symb_sel].src.clone()),
            Key::Backspace if !self.shift => self.slots[self.symb_sel].set(""),
            _ => return AppAction::None,
        }
        AppAction::Redraw
    }

    fn key_num(&mut self, key: Key, sys: &mut System) -> AppAction {
        let n = self.variables().len();
        match key {
            Key::Up if n > 0 => self.num_sel = (self.num_sel + n - 1) % n,
            Key::Down if n > 0 => self.num_sel = (self.num_sel + 1) % n,
            Key::Enter if n > 0 => {
                let t = self.current_text(sys).unwrap_or_default();
                self.start_edit(&t);
            }
            _ => return AppAction::None,
        }
        self.keep_num_visible();
        AppAction::Redraw
    }

    fn key_linear(&mut self, key: Key) -> AppAction {
        let (r, c) = self.cell;
        let n = self.n;
        self.cell = match key {
            Key::Up => ((r + n - 1) % n, c),
            Key::Down => ((r + 1) % n, c),
            Key::Left => (r, (c + n) % (n + 1)),
            Key::Right => (r, (c + 1) % (n + 1)),
            Key::Enter => {
                self.start_edit(&self.cells[r][c].clone());
                (r, c)
            }
            Key::Backspace if !self.shift => {
                self.cells[r][c].clear();
                (r, c)
            }
            _ => return AppAction::None,
        };
        AppAction::Redraw
    }

    fn resize(&mut self, n: usize) {
        self.n = n.clamp(2, MAX_N);
        self.cell = (self.cell.0.min(self.n - 1), self.cell.1.min(self.n));
    }

    fn toggle_unknown(&mut self) {
        let vars = self.variables();
        if let Some(v) = vars.get(self.num_sel) {
            if !self.marked.remove(v) {
                self.marked.insert(v.clone());
            }
        }
        self.result = None;
    }

    // ---- touch ----

    /// Where the line being typed is drawn: its prefix, its left and right edges (as given to
    /// `draw_line_in`), and the rows it covers. `None` when nothing is typed or it is off screen.
    fn edit_line(&self) -> Option<(String, i32, i32, core::ops::Range<i32>)> {
        self.edit.as_ref()?;
        match (self.page, self.view) {
            (Page::Linear, _) => {
                let y = Grid::new(self.n).y(self.n) + 4;
                let (r, c) = self.cell;
                Some((format!("{}:", cell_name(r, c, self.n)), LEFT, W - 4, y - 2..y + ROW))
            }
            (_, View::Symb) => {
                let y = TOP + self.symb_sel as i32 * SYMB_ROW;
                Some((String::new(), symb_x(self.symb_sel), W - 7, y..y + SYMB_ROW))
            }
            (_, View::Num) => {
                let k = self.num_sel.checked_sub(self.num_first).filter(|&k| k < NUM_ROWS)?;
                let y = TOP + 2 + k as i32 * NUM_ROW;
                Some((String::new(), NUM_X, W - 7, y..y + NUM_ROW))
            }
        }
    }

    fn touch(&mut self, x: i32, y: i32, sys: &System) -> AppAction {
        if let Some(m) = &mut self.size_menu {
            let p = m.handle(Event::Touch { x: x as u16, y: y as u16, phase: TouchPhase::Up });
            return self.picked(p);
        }
        if self.edit.is_some() {
            // On the line being typed: the cursor goes where the tap lands.
            if let Some((prefix, left, right, rows)) = self.edit_line() {
                if rows.contains(&y) && x >= left - 3 {
                    if let Some(inp) = &mut self.edit {
                        tap_line_in(inp, &prefix, left, right, x);
                    }
                    return AppAction::Redraw;
                }
            }
            return AppAction::None;
        }
        if y < TOP {
            return AppAction::None;
        }
        match (self.page, self.view) {
            (Page::Linear, _) => {
                let g = Grid::new(self.n);
                let Some((r, c)) = g.hit(x, y).filter(|&(r, c)| r < self.n && c <= self.n) else {
                    return AppAction::None;
                };
                if (r, c) == self.cell {
                    self.start_edit(&self.cells[r][c].clone());
                }
                self.cell = (r, c);
            }
            (_, View::Symb) => {
                let row = ((y - TOP) / SYMB_ROW) as usize;
                if row >= SLOTS {
                    return AppAction::None;
                }
                if x < 22 {
                    let s = &mut self.slots[row];
                    s.on = !s.on && s.eq.is_some();
                } else if row == self.symb_sel {
                    // Edit it, the cursor where the tap landed on the text as it was shown.
                    self.start_edit(&self.slots[row].src.clone());
                    if let Some(inp) = &mut self.edit {
                        inp.set_cursor(0);
                        tap_line_in(inp, "", symb_x(row), W - 7, x);
                    }
                }
                self.symb_sel = row;
            }
            (_, View::Num) => {
                let row = self.num_first + ((y - TOP - 2).max(0) / NUM_ROW) as usize;
                if row >= self.variables().len() {
                    return AppAction::None;
                }
                let again = row == self.num_sel;
                self.num_sel = row;
                if x < 18 {
                    self.toggle_unknown();
                } else if again {
                    let t = self.current_text(sys).unwrap_or_default();
                    self.start_edit(&t);
                }
            }
        }
        AppAction::Redraw
    }

    // ---- drawing ----

    fn draw_symb(&self, s: &mut Screen, sys: &System) {
        let t = s.t;
        for (i, slot) in self.slots.iter().enumerate() {
            let y = TOP + i as i32 * SYMB_ROW;
            let mid = y + SYMB_ROW / 2;
            let sel = i == self.symb_sel;
            if sel {
                s.fill(Rectangle::new(Point::new(0, y), Size::new(3, SYMB_ROW as u32)), t.ink);
            }
            let boxr = Rectangle::new(Point::new(9, mid - 4), Size::new(8, 8));
            if slot.on {
                s.fill(boxr, t.ink);
            } else {
                let edge = if slot.eq.is_some() { t.muted } else { t.hair };
                let _ = boxr.into_styled(PrimitiveStyle::with_stroke(edge, 1)).draw(s.fb);
            }
            let name = format!("E{}:", i + 1);
            let ty = mid - CH / 2;
            s.muted(22, ty, &name);
            let lx = symb_x(i);
            match (&self.edit, &slot.error) {
                (Some(inp), _) if sel => draw_line_in(s.fb, inp, "", lx, W - 7, ty, sys),
                (_, Some(e)) => {
                    let ew = font::width(e);
                    let room = W - 10 - lx - ew - 6;
                    let cut: String = slot.src.chars().take(font::fit(&slot.src, room)).collect();
                    s.text(lx, ty, &cut);
                    s.text_in(W - 8 - ew, ty, e, t.accent);
                }
                _ if slot.src.is_empty() => {}
                _ => {
                    let n = font::fit(&slot.src, W - 10 - lx);
                    let cut: String = if n < slot.src.chars().count() {
                        slot.src.chars().take(n.saturating_sub(1)).chain(core::iter::once('…')).collect()
                    } else {
                        slot.src.clone()
                    };
                    s.text_in(lx, ty, &cut, if slot.on { t.ink } else { t.muted });
                }
            }
            let field =
                Rectangle::new(Point::new(lx - 3, y + 2), Size::new((W - 4 - (lx - 3)) as u32, (SYMB_ROW - 4) as u32));
            let edge = if sel { t.ink } else { t.hair };
            let _ = field.into_styled(PrimitiveStyle::with_stroke(edge, 1)).draw(s.fb);
        }
    }

    fn draw_num(&self, s: &mut Screen, sys: &System) {
        let t = s.t;
        let vars = self.variables();
        if vars.is_empty() {
            let y = s.title("No variables");
            s.paragraph(LEFT, y, RIGHT - LEFT, "Check an equation in the Symbolic view (Symb) to solve it here.");
            return;
        }
        for (k, v) in vars.iter().enumerate().skip(self.num_first).take(NUM_ROWS) {
            let y = TOP + 2 + (k - self.num_first) as i32 * NUM_ROW;
            let mid = y + NUM_ROW / 2;
            let sel = k == self.num_sel;
            if sel {
                s.fill(Rectangle::new(Point::new(0, y), Size::new(3, NUM_ROW as u32)), t.ink);
            }
            let boxr = Rectangle::new(Point::new(7, mid - 4), Size::new(8, 8));
            if self.marked.contains(v) {
                s.fill(boxr, t.ink);
            } else {
                let _ = boxr.into_styled(PrimitiveStyle::with_stroke(t.hair, 1)).draw(s.fb);
            }
            let ty = mid - CH / 2;
            s.text(21, ty, &shown(v));
            let lx = NUM_X;
            match &self.edit {
                Some(inp) if sel => draw_line_in(s.fb, inp, "", lx, W - 7, ty, sys),
                _ => {
                    let val = fit_number(self.value(v, sys), W - 10 - lx, sys);
                    s.text(lx, ty, &val);
                }
            }
            let field =
                Rectangle::new(Point::new(lx - 3, y + 1), Size::new((W - 4 - (lx - 3)) as u32, (NUM_ROW - 2) as u32));
            let edge = if sel { t.ink } else { t.hair };
            let _ = field.into_styled(PrimitiveStyle::with_stroke(edge, 1)).draw(s.fb);
        }
        // Which equations are solved, under the list.
        let rows = vars.len().saturating_sub(self.num_first).min(NUM_ROWS) as i32;
        let y = TOP + 2 + rows * NUM_ROW + 3;
        let eqs: Vec<String> = self
            .slots
            .iter()
            .enumerate()
            .filter(|(_, s)| s.on && s.eq.is_some())
            .map(|(i, _)| format!("E{}", i + 1))
            .collect();
        let what = if eqs.len() > 1 { "the system" } else { "the equation" };
        s.muted(LEFT, y, &format!("Solving {what} {}", eqs.join(", ")));
    }

    fn draw_linear(&self, s: &mut Screen, sys: &System) {
        let t = s.t;
        let n = self.n;
        let g = Grid::new(n);
        for c in 0..=n {
            let label = if c == n { String::from("=") } else { unknown_name(c, n) };
            s.muted(g.x(c) + g.cw - 4 - font::width(&label), TOP + 2, &label);
        }
        for r in 0..n {
            let y = g.y(r);
            s.muted(LEFT, y + 3, &format!("{}", r + 1));
            for c in 0..=n {
                let x = g.x(c);
                let sel = (r, c) == self.cell;
                let src = self.cells[r][c].trim();
                let (txt, ink) = if src.is_empty() {
                    ("0".into(), t.muted)
                } else {
                    match eval(sys, src) {
                        Ok(v) => (fit_number(v, g.cw - 6, sys), t.ink),
                        Err(_) => (src.into(), t.accent),
                    }
                };
                if sel {
                    let rect = Rectangle::new(Point::new(x + 1, y), Size::new((g.cw - 2) as u32, (NUM_ROW - 1) as u32));
                    s.fill(rect, if self.edit.is_some() { t.hair } else { t.sel });
                }
                let ink = if sel && self.edit.is_none() { t.sel_ink } else { ink };
                let cut: String = txt.chars().take(font::fit(&txt, g.cw - 6)).collect();
                s.text_in(x + g.cw - 4 - font::width(&cut), y + 3, &cut, ink);
            }
            s.hline(y + NUM_ROW - 1);
        }
        // The constants apart, as on paper.
        s.fill(Rectangle::new(Point::new(g.x(n), g.y(0)), Size::new(1, (n as i32 * NUM_ROW) as u32)), t.hair);
        let mut y = g.y(n) + 4;
        if let Some(inp) = &self.edit {
            let (r, c) = self.cell;
            draw_line_in(s.fb, inp, &format!("{}:", cell_name(r, c, n)), LEFT, W - 4, y, sys);
            s.hline(y + ROW);
            y += ROW + 4;
        }
        match self.linear_solution(sys) {
            Err(e) => {
                s.text_in(LEFT, y, &e, t.accent);
            }
            Ok(Solution::None) => {
                s.text_in(LEFT, y, "No solution", t.accent);
                s.muted(LEFT, y + ROW, "The equations contradict each other.");
            }
            Ok(Solution::Infinite) => {
                s.text_in(LEFT, y, "Infinitely many solutions", t.accent);
                s.muted(LEFT, y + ROW, "Some equations follow from the others.");
            }
            Ok(Solution::One(x)) => {
                // One per line up to 3×3, then two columns.
                let cols = if n <= 3 { 1 } else { 2 };
                let cw = if n <= 3 { 160 } else { (RIGHT - LEFT) / cols };
                for (i, v) in x.iter().enumerate() {
                    let cx = LEFT + (i as i32 % cols) * cw;
                    let cy = y + (i as i32 / cols) * ROW;
                    let nx = s.muted(cx, cy, &format!("{} = ", unknown_name(i, n)));
                    s.text(nx, cy, &fit_number(*v, cw - (nx - cx) - 4, sys));
                }
            }
        }
    }
}

/// The unknowns' names: X, Y, Z as on HP's Linear Solver; x1 to x6 beyond three.
fn unknown_name(i: usize, n: usize) -> String {
    if n <= 3 {
        String::from(["X", "Y", "Z"][i])
    } else {
        format!("x{}", i + 1)
    }
}

fn cell_name(r: usize, c: usize, n: usize) -> String {
    if c == n {
        format!("Row {} constant", r + 1)
    } else {
        format!("Row {} {}", r + 1, unknown_name(c, n))
    }
}

/// Where the linear system's cells are.
struct Grid {
    x0: i32,
    cw: i32,
}

impl Grid {
    fn new(n: usize) -> Self {
        let x0 = 14;
        Grid { x0, cw: ((W - 4 - x0) / (n as i32 + 1)).min(72) }
    }

    fn x(&self, c: usize) -> i32 {
        self.x0 + c as i32 * self.cw
    }

    fn y(&self, r: usize) -> i32 {
        TOP + LROW + 4 + r as i32 * NUM_ROW
    }

    fn hit(&self, x: i32, y: i32) -> Option<(usize, usize)> {
        if x < self.x0 || y < self.y(0) {
            return None;
        }
        Some((((y - self.y(0)) / NUM_ROW) as usize, ((x - self.x0) / self.cw) as usize))
    }
}

impl App for Solve {
    fn name(&self) -> &str {
        "Solve"
    }

    fn title(&self, _: &System) -> String {
        match (self.page, self.view) {
            (Page::Linear, _) => "Linear Solver",
            (_, View::Symb) => "Solve Symbolic View",
            (_, View::Num) => "Solve Numeric View",
        }
        .into()
    }

    fn help(&self, _: &System) -> Option<String> {
        let editing = self.edit.is_some();
        Some(match (self.page, self.view) {
            (Page::Linear, _) if editing => "Enter a number or an expression".into(),
            (Page::Linear, _) => "Enter: edit   2×2, 3×3, size: up to 6 equations".into(),
            (_, View::Symb) if editing => "Enter an equation: X^2+Y^2=25, or an expression = 0".into(),
            (_, View::Symb) => "Enter: edit   check: use in Solve   Num: values".into(),
            (_, View::Num) if editing => "Enter a value or an expression".into(),
            (_, View::Num) => match &self.result {
                Some(r) => r.clone(),
                None => match self.checked_count() {
                    0 => return None,
                    1 => "Select the unknown, enter a guess, press Solve".into(),
                    n => format!("Mark {n} unknowns, then Solve"),
                },
            },
        })
    }

    fn alpha(&self) -> Alpha {
        self.edit.as_ref().map(|e| e.alpha).unwrap_or_default()
    }

    fn shift(&self) -> Option<bool> {
        self.edit.as_ref().map(|e| e.shift)
    }

    /// The clipboard on the line being typed (prisme_ui::clipboard).
    fn clip(&mut self, op: prisme_sdk::ui::clipboard::Clip, sys: &mut System) -> bool {
        self.edit.as_mut().is_some_and(|e| e.clip(op, sys))
    }

    fn softkeys(&self, _: &System) -> [&str; 6] {
        if self.edit.is_some() {
            return ["", "", "", "", "cancel", "ok"];
        }
        match (self.page, self.view) {
            (Page::Linear, _) => ["edit", "2×2", "3×3", ">size", "eqns", ""],
            (_, View::Symb) => ["edit", "check", "delete", "", "linear", "num"],
            (_, View::Num) => ["edit", "unknown", "Solve", "", "linear", "symb"],
        }
    }

    fn handle(&mut self, ev: Event, sys: &mut System) -> AppAction {
        if let Some(k) = pressed(&ev) {
            return self.key(k, sys);
        }
        match tapped(&ev) {
            Some(p) => self.touch(p.x, p.y, sys),
            None => AppAction::None,
        }
    }

    fn softkey(&mut self, i: usize, sys: &mut System) -> AppAction {
        self.shift = false;
        self.size_menu = None;
        if self.edit.is_some() {
            return match i {
                4 => {
                    self.edit = None;
                    AppAction::Redraw
                }
                5 => self.key_edit(Key::Enter, sys),
                _ => AppAction::None,
            };
        }
        match (self.page, self.view, i) {
            (_, _, 0) => {
                if let Some(t) = self.current_text(sys).filter(|_| self.can_edit()) {
                    self.start_edit(&t);
                }
            }
            (Page::Linear, _, 1) => self.resize(2),
            (Page::Linear, _, 2) => self.resize(3),
            (Page::Linear, _, 3) => {
                let items = (2..=MAX_N).map(|n| (format!("{n}×{n}: {n} equations"), format!("{n}"))).collect();
                self.size_menu = Some(Picker::new("Size", items, ""));
            }
            (Page::Linear, _, 4) => return self.go(Page::Equations, View::Symb),
            (_, View::Symb, 1) => {
                let s = &mut self.slots[self.symb_sel];
                s.on = !s.on && s.eq.is_some();
            }
            (_, View::Symb, 2) => self.slots[self.symb_sel].set(""),
            (_, View::Num, 1) => self.toggle_unknown(),
            (_, View::Num, 2) => self.solve(sys),
            (Page::Equations, _, 4) => return self.go(Page::Linear, View::Num),
            (_, View::Symb, 5) => return self.go(Page::Equations, View::Num),
            (_, View::Num, 5) => return self.go(Page::Equations, View::Symb),
            _ => return AppAction::None,
        }
        AppAction::Redraw
    }

    fn clear(&mut self, _: &mut System) -> bool {
        match (self.page, self.view) {
            (Page::Linear, _) => self.cells.iter_mut().flatten().for_each(String::clear),
            (_, View::Symb) => self.slots.iter_mut().for_each(|s| s.set("")),
            (_, View::Num) => {
                self.marked.clear();
                self.result = None;
            }
        }
        self.edit = None;
        true
    }

    fn insert(&mut self, text: &str) -> Option<AppAction> {
        if self.edit.is_none() {
            if !self.can_edit() {
                return None;
            }
            self.start_edit("");
        }
        self.edit.as_mut()?.type_text(text);
        Some(AppAction::Redraw)
    }

    fn draw(&self, fb: &mut Framebuffer, sys: &System) {
        let mut s = Screen::new(fb, sys);
        s.clear();
        match (self.page, self.view) {
            (Page::Linear, _) => self.draw_linear(&mut s, sys),
            (_, View::Symb) => self.draw_symb(&mut s, sys),
            (_, View::Num) => self.draw_num(&mut s, sys),
        }
        if let Some(m) = &self.size_menu {
            m.draw(s.fb, sys);
        }
    }
}
