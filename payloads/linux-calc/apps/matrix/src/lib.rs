//! Matrices: the Matrix and List catalogs and editors, as on HP OS (Shift+4, Shift+7).
//!
//! **Catalogs.** M0..M9 or L0..L9, each with its size and its first values; the "lists" /
//! "matrices" soft key switches between them. ↑↓ choose, Enter (or a digit: `3` is M3) edits,
//! Del clears one, Shift+Esc clears them all. The chosen one is previewed below, in textbook
//! form.
//!
//! **Editor.** A grid of cells (a matrix) or a numbered column (a list). Type a value or an
//! expression (`2pi`, `A+1`, `sqrt(2)`, `L1(2)`): Enter stores it and moves on, right or down
//! (the "go →" soft key toggles), the matrix growing when you type past its edge, as on HP OS.
//! Arrows move, Enter on a cell edits what it holds, Del clears it (in a list: deletes the
//! item). Soft keys insert and delete rows and columns, and sort a list.
//!
//! The values live in [`System`] (`sys.matrices`, `sys.lists`), next to the Home variables, so
//! every app sees them: the CAS reads `M1` and `L2` as their values, Calc does `det(M1)`,
//! `sum(L2)` and the like, and exam mode hides them with the Home variables.

#![no_std]

extern crate alloc;

use prisme_sdk::prelude::*;
use prisme_sdk::ui::data::{self, list_size, Matrix};
use prisme_sdk::ui::input::{tap_line, Alpha, Input};
use prisme_sdk::ui::textbook;

/// Width of the row numbers on the left of the grid.
const GUTTER: i32 = 20;
/// Width of a matrix cell, and of a list's one column.
const CELL: i32 = 50;
const LIST_CELL: i32 = 120;
/// Columns of a matrix on screen.
const COLS_SHOWN: usize = ((prisme_sdk::ui::WIDTH_I - GUTTER) / CELL) as usize;
/// Top of the grid's first row (under the column numbers).
const GRID_TOP: i32 = TOP + LROW + 3;
/// The entry line under the grid.
const ENTRY_Y: i32 = BOTTOM - HELP_H - ROW - 1;
/// Rows of the grid on screen.
const ROWS_SHOWN: usize = ((ENTRY_Y - 3 - GRID_TOP) / ROW) as usize;

/// What a pop-up menu is choosing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Ask {
    Insert,
    Delete,
    Sort,
}

/// The editor of one matrix or list.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Editor {
    matrix: bool,
    index: usize,
    /// The cell chosen (row, column); may be just past the edge, where typing grows it.
    r: usize,
    c: usize,
    /// Enter moves down (true) or right.
    down: bool,
    /// Typing into the cell.
    editing: bool,
}

pub struct Matrices {
    /// Which catalog: lists (true) or matrices.
    lists: bool,
    /// The chosen line of each catalog: [matrices, lists].
    sel: [usize; 2],
    editor: Option<Editor>,
    input: TextInput,
    menu: Option<(Ask, Picker)>,
    /// The last error, shown on the help line until the next key.
    error: Option<String>,
}

impl Default for Matrices {
    fn default() -> Self {
        Self::new()
    }
}

/// The digit a key types.
fn digit(k: Key) -> Option<usize> {
    let keys = [Key::D0, Key::D1, Key::D2, Key::D3, Key::D4, Key::D5, Key::D6, Key::D7, Key::D8, Key::D9];
    keys.iter().position(|d| *d == k)
}

/// A number from what was typed: an expression as Calc works it out (angle mode, Home
/// variables, `L1(2)`, `det(M1)`).
pub fn number(sys: &System, src: &str) -> Result<f64, String> {
    let plain = |s: &str| eval(sys, s).map_err(|e| e.to_string());
    let expanded = data::numeric_text(src, sys, &plain)?;
    plain(&expanded)
}

/// `v` in at most `w` pixels: as the Number Format says, else shorter.
fn fit_number(sys: &System, v: f64, w: i32) -> String {
    let s = sys.number(v);
    if font::width(&s) <= w {
        return s;
    }
    use prisme_sdk::math::{format_as, NumFormat};
    // Fewer decimals for an ordinary size, else an exponent.
    let fixed = (1e-3..1e7).contains(&v.abs());
    let formats = (0..7).rev().filter(|_| fixed).map(NumFormat::Fixed).chain((0..5).rev().map(NumFormat::Sci));
    for f in formats {
        let s = format_as(v, f);
        if font::width(&s) <= w {
            return s;
        }
    }
    String::from("...")
}

impl Matrices {
    pub fn new() -> Self {
        Matrices { lists: false, sel: [0, 0], editor: None, input: TextInput::new(), menu: None, error: None }
    }

    /// The catalog's chosen line.
    fn chosen(&self) -> usize {
        self.sel[self.lists as usize]
    }

    /// Open the editor of M`i` (or L`i`).
    fn open(&mut self, i: usize) {
        self.sel[self.lists as usize] = i;
        self.editor = Some(Editor { matrix: !self.lists, index: i, r: 0, c: 0, down: false, editing: false });
        self.input.clear();
    }

    /// The name being edited, or chosen: "M1".
    fn name(&self) -> String {
        match &self.editor {
            Some(e) => format!("{}{}", if e.matrix { 'M' } else { 'L' }, e.index),
            None => format!("{}{}", if self.lists { 'L' } else { 'M' }, self.chosen()),
        }
    }

    /// Whether the editor is typing into a cell, for tests.
    pub fn editing(&self) -> bool {
        self.editor.as_ref().is_some_and(|e| e.editing)
    }

    /// The chosen cell (row, column) of the editor, from 0, for tests.
    pub fn cursor(&self) -> Option<(usize, usize)> {
        self.editor.as_ref().map(|e| (e.r, e.c))
    }

    /// The Lists catalog is shown (else the Matrices one), for tests.
    pub fn showing_lists(&self) -> bool {
        self.lists
    }

    // ---- the catalog ----

    fn catalog_key(&mut self, k: Key, sys: &mut System) -> AppAction {
        let i = self.chosen();
        let n = data::COUNT;
        match k {
            Key::Up => self.sel[self.lists as usize] = (i + n - 1) % n,
            Key::Down => self.sel[self.lists as usize] = (i + 1) % n,
            Key::Enter | Key::Right => self.open(i),
            Key::Backspace => self.clear_one(sys, i),
            Key::Esc => return AppAction::Exit,
            k => match digit(k) {
                Some(d) => self.open(d),
                None => return AppAction::None,
            },
        }
        AppAction::Redraw
    }

    fn clear_one(&mut self, sys: &mut System, i: usize) {
        if self.lists {
            sys.lists[i].clear();
        } else {
            sys.matrices[i] = Matrix::default();
        }
    }

    // ---- the editor ----

    /// Rows and columns of the variable edited (a list is one column).
    fn dims(e: &Editor, sys: &System) -> (usize, usize) {
        if e.matrix {
            let m = &sys.matrices[e.index];
            (m.rows, m.cols)
        } else {
            (sys.lists[e.index].len(), 1)
        }
    }

    fn value(e: &Editor, sys: &System, r: usize, c: usize) -> Option<f64> {
        if e.matrix {
            sys.matrices[e.index].get(r, c)
        } else {
            (c == 0).then(|| sys.lists[e.index].get(r).copied()).flatten()
        }
    }

    /// The cell's name: "M1(2,3)", "L2(4)".
    fn cell_name(&self, e: &Editor) -> String {
        if e.matrix {
            format!("{}({},{})", self.name(), e.r + 1, e.c + 1)
        } else {
            format!("{}({})", self.name(), e.r + 1)
        }
    }

    /// Store what was typed in the chosen cell. An error keeps the entry open with it.
    fn store(&mut self, line: &str, sys: &mut System) -> bool {
        let Some(e) = self.editor.clone() else { return false };
        if line.trim().is_empty() {
            return true;
        }
        match number(sys, line) {
            Ok(v) => {
                if e.matrix {
                    sys.matrices[e.index].set(e.r, e.c, v);
                } else {
                    let l = &mut sys.lists[e.index];
                    if e.r < l.len() {
                        l[e.r] = v;
                    } else {
                        l.push(v);
                    }
                }
                true
            }
            Err(msg) => {
                self.input.set(line);
                self.error = Some(msg);
                false
            }
        }
    }

    /// After a value is stored: the next cell, right or down. Along the first row (or down the
    /// first column) the matrix grows; elsewhere the cursor wraps to the next row (column).
    fn advance(&mut self, sys: &System) {
        let Some(e) = self.editor.as_mut() else { return };
        let (rows, cols) = Self::dims(e, sys);
        if !e.matrix {
            e.r = (e.r + 1).min(rows);
        } else if e.down {
            if e.c == 0 || e.r + 1 < rows {
                e.r += 1;
            } else {
                (e.r, e.c) = (0, e.c + 1);
            }
        } else if e.r == 0 || e.c + 1 < cols {
            e.c += 1;
        } else {
            (e.r, e.c) = (e.r + 1, 0);
        }
    }

    /// Keep the cursor on the grid, or just past its edge.
    fn clamp(&mut self, sys: &System) {
        if let Some(e) = self.editor.as_mut() {
            let (rows, cols) = Self::dims(e, sys);
            e.r = e.r.min(rows);
            e.c = if e.matrix { e.c.min(cols) } else { 0 };
        }
    }

    fn move_by(&mut self, dr: isize, dc: isize, sys: &System) {
        if let Some(e) = self.editor.as_mut() {
            e.r = e.r.saturating_add_signed(dr);
            e.c = e.c.saturating_add_signed(dc);
        }
        self.clamp(sys);
    }

    fn editor_key(&mut self, k: Key, sys: &mut System) -> AppAction {
        let Some(e) = self.editor.clone() else { return AppAction::None };
        if e.editing {
            return match self.input.key(k) {
                Input::Changed => AppAction::Redraw,
                Input::Submit(line) => {
                    if self.store(&line, sys) {
                        self.set_editing(false);
                        if !line.trim().is_empty() {
                            self.advance(sys);
                        }
                    }
                    AppAction::Redraw
                }
                Input::Unhandled(Key::Esc) => {
                    self.input.clear();
                    self.set_editing(false);
                    AppAction::Redraw
                }
                // ↑↓ store and move.
                Input::Unhandled(k @ (Key::Up | Key::Down)) => {
                    let line = String::from(self.input.text());
                    if self.store(&line, sys) {
                        self.input.clear();
                        self.set_editing(false);
                        self.move_by(if k == Key::Up { -1 } else { 1 }, 0, sys);
                    }
                    AppAction::Redraw
                }
                Input::Unhandled(_) => AppAction::None,
            };
        }
        // Moving and the cell keys, with no modifier pending.
        if self.input.plain() {
            match k {
                Key::Up => self.move_by(-1, 0, sys),
                Key::Down => self.move_by(1, 0, sys),
                Key::Left => self.move_by(0, -1, sys),
                Key::Right => self.move_by(0, 1, sys),
                Key::Enter => self.edit_cell(sys),
                Key::Backspace => self.clear_cell(sys),
                Key::Esc => self.editor = None,
                _ => return self.start_typing(k),
            }
            return AppAction::Redraw;
        }
        self.start_typing(k)
    }

    /// A key that types something starts a new value in the cell.
    fn start_typing(&mut self, k: Key) -> AppAction {
        match self.input.key(k) {
            Input::Changed => {
                if !self.input.text().is_empty() {
                    self.set_editing(true);
                }
                AppAction::Redraw
            }
            Input::Submit(_) => AppAction::Redraw,
            Input::Unhandled(_) => AppAction::None,
        }
    }

    fn set_editing(&mut self, on: bool) {
        if let Some(e) = self.editor.as_mut() {
            e.editing = on;
        }
    }

    /// Enter on a cell: edit what it holds.
    fn edit_cell(&mut self, sys: &System) {
        let Some(e) = self.editor.clone() else { return };
        let v = Self::value(&e, sys, e.r, e.c);
        self.input.set(&v.map(data::number_giac).unwrap_or_default());
        self.set_editing(true);
    }

    /// Del: a matrix cell back to 0; a list item deleted.
    fn clear_cell(&mut self, sys: &mut System) {
        let Some(e) = self.editor.clone() else { return };
        if e.matrix {
            if Self::value(&e, sys, e.r, e.c).is_some() {
                sys.matrices[e.index].set(e.r, e.c, 0.0);
            }
        } else if e.r < sys.lists[e.index].len() {
            sys.lists[e.index].remove(e.r);
        }
        self.clamp(sys);
    }

    fn ask(&mut self, ask: Ask) {
        let items: Vec<(String, String)> = match ask {
            Ask::Sort => vec![("Ascending".into(), "up".into()), ("Descending".into(), "down".into())],
            _ => vec![("Row".into(), "row".into()), ("Column".into(), "col".into())],
        };
        let title = match ask {
            Ask::Insert => "Insert",
            Ask::Delete => "Delete",
            Ask::Sort => "Sort",
        };
        self.menu = Some((ask, Picker::new(title, items, "")));
    }

    /// Carry out what the pop-up menu chose.
    fn answer(&mut self, ask: Ask, choice: &str, sys: &mut System) {
        let Some(e) = self.editor.clone() else { return };
        let m = &mut sys.matrices[e.index];
        match (ask, choice) {
            (Ask::Insert, "row") => m.insert_row(e.r),
            (Ask::Insert, _) => m.insert_col(e.c),
            (Ask::Delete, "row") => m.delete_row(e.r),
            (Ask::Delete, _) => m.delete_col(e.c),
            (Ask::Sort, way) => {
                let l = &mut sys.lists[e.index];
                l.sort_by(|a, b| a.total_cmp(b));
                if way == "down" {
                    l.reverse();
                }
            }
        }
        self.clamp(sys);
    }

    /// First row and column on screen, so the cursor stays in view.
    fn scroll(e: &Editor) -> (usize, usize) {
        let cols = if e.matrix { COLS_SHOWN } else { 1 };
        (e.r.saturating_sub(ROWS_SHOWN - 1), e.c.saturating_sub(cols - 1))
    }

    fn draw_catalog(&self, s: &mut Screen<'_>, sys: &System) {
        let mut y = TOP + 2;
        for i in 0..data::COUNT {
            let name = format!("{}{i}", if self.lists { 'L' } else { 'M' });
            let (size, preview) = match sys.data_literal(!self.lists, i) {
                None => (String::new(), String::new()),
                Some(lit) if self.lists => (list_size(sys.lists[i].len()), lit),
                Some(lit) => (sys.matrices[i].size(), lit),
            };
            let label = if preview.is_empty() { name } else { format!("{name}   {preview}") };
            s.row(y, &label, &size, i == self.chosen());
            y += ROW;
        }
        s.hline(y + 1);
        // The chosen one in textbook form, when it fits.
        let lit = sys.data_literal(!self.lists, self.chosen());
        let room = BOTTOM - HELP_H - y - 6;
        match lit.as_deref().and_then(textbook::display) {
            Some(lay) if lay.height() <= room && lay.w <= RIGHT - LEFT => {
                lay.draw(s.fb, LEFT, y + 4 + lay.up, s.t.ink);
            }
            Some(_) => {
                s.muted(LEFT, y + 4, "Too big to preview here: Enter shows it");
            }
            None if lit.is_some() => {}
            None => {
                s.muted(LEFT, y + 4, &format!("{} is empty: Enter fills it", self.name()));
            }
        }
    }

    fn draw_editor(&self, s: &mut Screen<'_>, sys: &System, e: &Editor) {
        let (rows, cols) = Self::dims(e, sys);
        let (top, left) = Self::scroll(e);
        let cw = if e.matrix { CELL } else { LIST_CELL };
        let shown_cols = if e.matrix { COLS_SHOWN } else { 1 };
        // Column numbers over the grid, row numbers beside it, hairlines between.
        for k in 0..shown_cols {
            let c = left + k;
            if !e.matrix || c <= cols {
                let x = GUTTER + k as i32 * cw;
                let t = if e.matrix { format!("{}", c + 1) } else { String::from("value") };
                s.muted(x + cw - 5 - font::width(&t), TOP + 1, &t);
            }
        }
        s.hline(GRID_TOP - 2);
        let hair = s.t.hair;
        s.fill(Rectangle::new(Point::new(GUTTER - 3, GRID_TOP - 2), Size::new(1, (ENTRY_Y - GRID_TOP) as u32)), hair);
        for k in 0..ROWS_SHOWN {
            let r = top + k;
            if r > rows {
                break;
            }
            let y = GRID_TOP + k as i32 * ROW;
            let t = format!("{}", r + 1);
            s.muted(GUTTER - 6 - font::width(&t), y + 1, &t);
            for j in 0..shown_cols {
                let c = left + j;
                if e.matrix && c > cols {
                    break;
                }
                let x = GUTTER + j as i32 * cw;
                // The chosen cell: inverted; while typing into it, outlined in the accent.
                let on = (r, c) == (e.r, e.c);
                let ink = if on && !e.editing { s.t.sel_ink } else { s.t.ink };
                if on {
                    let cell = Rectangle::new(Point::new(x, y), Size::new(cw as u32 - 2, ROW as u32));
                    if e.editing {
                        let _ = cell.into_styled(PrimitiveStyle::with_stroke(s.t.accent, 1)).draw(s.fb);
                    } else {
                        s.fill(cell, s.t.sel);
                    }
                }
                if let Some(v) = Self::value(e, sys, r, c) {
                    let t = fit_number(sys, v, cw - 10);
                    s.text_in(x + cw - 5 - font::width(&t), y + 1, &t, ink);
                }
            }
        }
        // The entry line: the cell's name and full value, or what is being typed.
        s.hline(ENTRY_Y - 2);
        let name = self.cell_name(e);
        if e.editing {
            draw_line(s.fb, &self.input, &format!("{name}="), ENTRY_Y + 1, sys);
        } else {
            let x = s.muted(LEFT, ENTRY_Y + 1, &name) + 6;
            match Self::value(e, sys, e.r, e.c) {
                Some(v) => {
                    s.text(x, ENTRY_Y + 1, &sys.number(v));
                }
                None => {
                    s.muted(x, ENTRY_Y + 1, "type a value to add it");
                }
            }
        }
    }

    /// A tap: on a catalog line or a cell chooses it; on the chosen one, edits it.
    fn tap(&mut self, p: Point, sys: &mut System) -> AppAction {
        match self.editor.clone() {
            None => {
                if p.y < TOP + 2 {
                    return AppAction::None;
                }
                let i = ((p.y - TOP - 2) / ROW) as usize;
                if i >= data::COUNT {
                    return AppAction::None;
                }
                if i == self.chosen() {
                    self.open(i);
                } else {
                    self.sel[self.lists as usize] = i;
                }
            }
            Some(e) if e.editing => {
                // On the line being typed: the cursor goes where the tap lands.
                if !(ENTRY_Y - 2..ENTRY_Y + ROW + 2).contains(&p.y) {
                    return AppAction::None;
                }
                let prefix = format!("{}=", self.cell_name(&e));
                tap_line(&mut self.input, &prefix, p.x);
            }
            Some(e) => {
                if p.y < GRID_TOP || p.y >= ENTRY_Y - 2 || p.x < GUTTER {
                    return AppAction::None;
                }
                let (top, left) = Self::scroll(&e);
                let cw = if e.matrix { CELL } else { LIST_CELL };
                let (r, c) = (top + ((p.y - GRID_TOP) / ROW) as usize, left + ((p.x - GUTTER) / cw) as usize);
                if !e.matrix && c > 0 {
                    return AppAction::None;
                }
                if (r, c) == (e.r, e.c) {
                    self.edit_cell(sys);
                } else if let Some(ed) = self.editor.as_mut() {
                    (ed.r, ed.c) = (r, c);
                    self.clamp(sys);
                }
            }
        }
        AppAction::Redraw
    }
}

impl App for Matrices {
    fn name(&self) -> &str {
        "Matrices"
    }

    fn title(&self, sys: &System) -> String {
        match &self.editor {
            Some(e) if e.matrix => format!("Matrix {}  {}", self.name(), sys.matrices[e.index].size()),
            Some(e) => format!("List {}  {}", self.name(), list_size(sys.lists[e.index].len())),
            None if self.lists => "List Catalog".into(),
            None => "Matrix Catalog".into(),
        }
    }

    fn help(&self, _: &System) -> Option<String> {
        if let Some(err) = &self.error {
            return Some(err.clone());
        }
        Some(match &self.editor {
            None => format!("Enter or 0-9 edits, Del clears {}", self.name()),
            Some(e) if e.editing => "Enter stores the value, Esc cancels".into(),
            Some(e) if !e.matrix => "Type a value; Enter stores it and goes down".into(),
            Some(e) => format!("Type a value; Enter stores it and goes {}", if e.down { "down" } else { "right" }),
        })
    }

    /// The clipboard on the cell being typed (prisme_ui::clipboard).
    fn clip(&mut self, op: prisme_sdk::ui::clipboard::Clip, sys: &mut System) -> bool {
        self.editor.as_ref().is_some_and(|e| e.editing) && self.input.clip(op, sys)
    }

    fn alpha(&self) -> Alpha {
        if self.editor.as_ref().is_some_and(|e| e.editing) {
            self.input.alpha
        } else {
            Alpha::Off
        }
    }

    fn shift(&self) -> Option<bool> {
        self.editor.as_ref().is_some_and(|e| e.editing).then_some(self.input.shift)
    }

    fn softkeys(&self, _: &System) -> [&str; 6] {
        match &self.editor {
            None => ["edit", "delete", if self.lists { "matrices" } else { "lists" }, "", "", "back"],
            Some(e) if e.matrix => ["edit", "ins", "del", if e.down { "go down" } else { "go →" }, "", "back"],
            Some(_) => ["edit", "ins", "del", "sort", "", "back"],
        }
    }

    fn handle(&mut self, ev: Event, sys: &mut System) -> AppAction {
        if let Some((ask, m)) = &mut self.menu {
            let ask = *ask;
            return match m.handle(ev) {
                Picked::None => AppAction::None,
                Picked::Redraw => AppAction::Redraw,
                Picked::Close => {
                    self.menu = None;
                    AppAction::Redraw
                }
                Picked::Insert(choice) => {
                    self.menu = None;
                    self.answer(ask, &choice, sys);
                    AppAction::Redraw
                }
            };
        }
        if let Some(p) = tapped(&ev) {
            return self.tap(p, sys);
        }
        let Some(k) = pressed(&ev) else { return AppAction::None };
        let had_error = self.error.take().is_some();
        let a = match self.editor {
            None => self.catalog_key(k, sys),
            Some(_) => self.editor_key(k, sys),
        };
        if had_error && a == AppAction::None {
            AppAction::Redraw
        } else {
            a
        }
    }

    fn softkey(&mut self, i: usize, sys: &mut System) -> AppAction {
        self.error = None;
        self.menu = None;
        let Some(e) = self.editor.clone() else {
            match i {
                0 => self.open(self.chosen()),
                1 => self.clear_one(sys, self.chosen()),
                2 => self.lists = !self.lists,
                5 => return AppAction::Exit,
                _ => return AppAction::None,
            }
            return AppAction::Redraw;
        };
        if e.editing && i != 0 && i != 5 {
            return AppAction::None;
        }
        match i {
            0 if !e.editing => self.edit_cell(sys),
            1 if e.matrix => self.ask(Ask::Insert),
            2 if e.matrix => self.ask(Ask::Delete),
            3 if e.matrix => {
                if let Some(ed) = self.editor.as_mut() {
                    ed.down = !ed.down;
                }
            }
            1 => {
                let l = &mut sys.lists[e.index];
                l.insert(e.r.min(l.len()), 0.0);
            }
            2 => self.clear_cell(sys),
            3 => self.ask(Ask::Sort),
            5 => self.editor = None,
            _ => return AppAction::None,
        }
        AppAction::Redraw
    }

    /// Shift+Esc: in a catalog, clear them all; in an editor, the one edited.
    fn clear(&mut self, sys: &mut System) -> bool {
        match self.editor.as_mut() {
            Some(e) => {
                if e.matrix {
                    sys.matrices[e.index] = Matrix::default();
                } else {
                    sys.lists[e.index].clear();
                }
                (e.r, e.c, e.editing) = (0, 0, false);
                self.input.clear();
            }
            None if self.lists => sys.lists = Default::default(),
            None => sys.matrices = Default::default(),
        }
        true
    }

    /// Toolbox text goes into the cell being typed (or starts it).
    fn insert(&mut self, text: &str) -> Option<AppAction> {
        let e = self.editor.as_mut()?;
        if !text.is_empty() {
            if !e.editing {
                self.input.clear();
                e.editing = true;
            }
            self.input.type_text(text);
        }
        Some(AppAction::Redraw)
    }

    fn draw(&self, fb: &mut Framebuffer, sys: &System) {
        let mut s = Screen::new(fb, sys);
        s.clear();
        match &self.editor {
            None => self.draw_catalog(&mut s, sys),
            Some(e) => self.draw_editor(&mut s, sys, e),
        }
        if let Some((_, m)) = &self.menu {
            m.draw(fb, sys);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_take_expressions() {
        let mut sys = System::default();
        sys.vars[0] = Some(2.0);
        sys.lists[1] = vec![5.0, 7.0];
        assert_eq!(number(&sys, "A+1"), Ok(3.0));
        assert_eq!(number(&sys, "L1(2)*2"), Ok(14.0));
        assert!(number(&sys, "1+").is_err());
    }
}
