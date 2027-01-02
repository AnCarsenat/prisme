//! Sheet: a spreadsheet, with charts, sharing its numbers with the other apps.
//!
//! **Cells.** A grid of 26 columns (A..Z) and 999 rows. Arrows move; typing starts a new
//! value in the cell; Enter edits what it holds (Enter again stores it and goes down, ↑↓ store
//! and move). A number is a number, `=...` a formula, a calculation (`2pi`, `A1*2`) becomes a
//! formula, anything else is a text ([`sheet`]). Backspace empties the selection.
//!
//! **Formulas** ([`formula`]) use Calc's spelling and functions, cell references (`B3`,
//! `$B$3`), ranges (`A1:B5`), `SUM`, `AVERAGE`, `MIN`, `MAX`, `COUNT`, `IF`..., the Home
//! variables, and the shared lists and matrices (`L1(2)`, `M1(1,2)`). While typing one, an
//! arrow after an operator or a bracket points at a cell and writes its name; Shift+arrow
//! makes it a range, which the arrows alone then grow (Esc stops). Changes flow to what depends on them; a cell that depends on itself shows
//! `#CYCLE!`.
//!
//! **Selection.** Shift+arrow starts it from the cursor ([`cell::Selection`]) and, Shift
//! lasting one key, the arrows alone then grow it (`sel` on the line under the grid) until Esc
//! (back to one cell), Enter (the range stays), an edit or a command on it. A tap on a column
//! letter or a row number takes the whole column or row. The help line sums up a selection
//! (count, sum, mean).
//!
//! **Clipboard** (the system one, [`prisme_sdk::ui::clipboard`]): Shift+Help cuts the
//! selection, Shift+View copies it, Shift+Menu pastes from the cursor cell (the **cells** menu
//! does the same). Over a range, one cell or one value copied fills every cell of it, and a
//! block tiles it when the range is a multiple of it ([`Sheet::paste_over`]). What is copied goes to the other apps as its values, a tab between cells
//! and a line per row; pasted back here it is the cells themselves (formulas copied move their
//! references, as in other spreadsheets; a cut keeps them). Text copied elsewhere is typed in
//! from the cursor, a cell per tab (or comma) and a row per line: Calc's `1+2` becomes a
//! formula. While a cell is typed, the clipboard works on its line as in every text entry.
//! Exam mode empties it, and the cells copied before.
//!
//! **Soft keys.** **cells** (fill down and right, copy, cut, paste, clear, insert and delete
//! rows and columns), **format** (decimals, scientific, percent, column width), **data**
//! (copy the selection to a list L0..L9 or a matrix M0..M9, put one into the cells, save as
//! CSV) and **chart** (or the Plot key): points, lines or bars of the selection ([`chart`]).
//!
//! The sheet is kept in `/home/user/sheets/main.sheet` after every change, and read back
//! when the app starts.

#![no_std]

extern crate alloc;

pub mod cell;
pub mod chart;
pub mod formula;
pub mod sheet;

use prisme_sdk::prelude::*;
use prisme_sdk::ui::data::{list_size, Matrix, COUNT};
use prisme_sdk::ui::input::{tap_line, Alpha};

use crate::cell::{col_name, Pos, Range, Selection, MAX_COLS, MAX_ROWS};
use crate::chart::{Chart, ChartAction, Kind};
use crate::formula::Value;
use crate::sheet::{Clip, Format, Sheet};

/// Where the sheet is kept.
pub const DIR: &str = "/home/user/sheets";
pub const FILE: &str = "/home/user/sheets/main.sheet";
/// Where **data** > Save as CSV writes.
pub const CSV: &str = "/home/user/sheet.csv";

/// Width of the row numbers left of the grid.
const GUTTER: i32 = 18;
/// Height of the column letters over the grid.
const HEAD_H: i32 = 9;
/// A row of cells.
const RH: i32 = 11;
const GRID_TOP: i32 = TOP + HEAD_H;
/// The line under the grid: the cell's name and what it holds, or what is being typed.
const ENTRY_Y: i32 = BOTTOM - HELP_H - ROW - 1;
/// Rows of cells on screen.
const ROWS_SHOWN: usize = ((ENTRY_Y - 2 - GRID_TOP) / RH) as usize;

/// What a pop-up menu is choosing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Menu {
    Cells,
    Format,
    Data,
    ToList,
    ToMatrix,
    FromList,
    FromMatrix,
    Functions,
}

/// Pointing at cells while typing a formula: the cells pointed at, and where their name is in
/// the line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Pointing {
    anchor: Pos,
    cur: Pos,
    start: usize,
    len: usize,
    /// Shift+arrow made it a range: plain arrows go on growing it (Esc stops).
    grow: bool,
}

/// The Home variables, lists, matrices and angle mode the formulas last read.
#[derive(Clone, Debug, PartialEq)]
struct Seen {
    degrees: bool,
    vars: [Option<f64>; 26],
    lists: [Vec<f64>; COUNT],
    matrices: [Matrix; COUNT],
}

impl Seen {
    fn of(sys: &System) -> Self {
        Seen {
            degrees: sys.angle == Angle::Deg,
            vars: sys.vars,
            lists: sys.lists.clone(),
            matrices: sys.matrices.clone(),
        }
    }
}

pub struct SheetApp {
    fs: SharedFs,
    sheet: Sheet,
    sel: Selection,
    /// Shift+arrow started a range: plain arrows go on growing it until Esc, Enter, an edit or
    /// a command on it (Shift lasts one key).
    selecting: bool,
    /// First row and column on screen.
    top: usize,
    left: usize,
    input: TextInput,
    editing: bool,
    point: Option<Pointing>,
    menu: Option<(Menu, Picker)>,
    chart: Option<Chart>,
    kind: Kind,
    clip: Option<Clip>,
    /// The text the last copy or cut put in the shared clipboard: while it is still there, a
    /// paste pastes [`SheetApp::clip`] (the cells), else the clipboard's text.
    shared: Option<String>,
    /// Exam mode as last seen: the cells copied go when it starts or ends.
    exam: bool,
    /// A message for the help line until the next key; true for an error.
    note: Option<(String, bool)>,
    /// What the formulas last read; `None` before the first event (the file is read with
    /// default settings and worked out again then).
    seen: Option<Seen>,
}

fn arrow(k: Key) -> Option<(isize, isize)> {
    match k {
        Key::Up => Some((-1, 0)),
        Key::Down => Some((1, 0)),
        Key::Left => Some((0, -1)),
        Key::Right => Some((0, 1)),
        _ => None,
    }
}

/// `v` in at most `w` pixels: as shown, else with fewer decimals, else `#`s.
fn fit_number(shown: String, v: f64, auto: bool, w: i32) -> String {
    if font::width(&shown) <= w {
        return shown;
    }
    if auto {
        use prisme_sdk::math::{format_as, NumFormat};
        let fixed = (1e-3..1e7).contains(&libm::fabs(v));
        let formats = (0..7).rev().filter(|_| fixed).map(NumFormat::Fixed).chain((0..5).rev().map(NumFormat::Sci));
        for f in formats {
            let s = format_as(v, f);
            if font::width(&s) <= w {
                return s;
            }
        }
    }
    let n = (w / font::char_width('#').max(1)).max(1) as usize;
    "#".repeat(n)
}

/// `s` cut to `w` pixels.
fn clip_text(s: &str, w: i32) -> String {
    s.chars().take(font::fit(s, w)).collect()
}

impl SheetApp {
    /// The app on `fs`, with the sheet kept there.
    pub fn new(fs: SharedFs) -> Self {
        let text = fs.borrow().read(FILE).ok();
        let sheet = text.map(|t| Sheet::from_text(&t, &System::default())).unwrap_or_default();
        SheetApp {
            fs,
            sheet,
            sel: Selection::default(),
            selecting: false,
            top: 0,
            left: 0,
            input: TextInput::new(),
            editing: false,
            point: None,
            menu: None,
            chart: None,
            kind: Kind::Scatter,
            clip: None,
            shared: None,
            exam: false,
            note: None,
            seen: None,
        }
    }

    pub fn sheet(&self) -> &Sheet {
        &self.sheet
    }

    pub fn selection(&self) -> Selection {
        self.sel
    }

    /// Plain arrows grow the selection (Shift+arrow started it).
    pub fn selecting(&self) -> bool {
        self.selecting
    }

    pub fn editing(&self) -> bool {
        self.editing
    }

    /// The text being typed, for tests.
    pub fn entry(&self) -> &str {
        self.input.text()
    }

    pub fn chart(&self) -> Option<&Chart> {
        self.chart.as_ref()
    }

    pub fn note(&self) -> Option<&str> {
        self.note.as_ref().map(|n| n.0.as_str())
    }

    fn cursor(&self) -> Pos {
        self.sel.cursor
    }

    fn say(&mut self, s: impl Into<String>, error: bool) {
        self.note = Some((s.into(), error));
    }

    /// Write the sheet to its file.
    fn save(&mut self) {
        let text = self.sheet.to_text();
        let mut fs = self.fs.borrow_mut();
        if !fs.is_dir(DIR) {
            let _ = fs.mkdir(DIR);
        }
        if let Err(e) = fs.write(FILE, &text, false) {
            drop(fs);
            self.say(format!("Not saved: {e}"), true);
        }
    }

    /// Work out again what reads the Home variables, lists, matrices or the angle mode when
    /// they changed (in another app, or before the first event).
    fn sync(&mut self, sys: &System) {
        if sys.exam != self.exam {
            // As the shared clipboard: nothing copied comes into an exam or out of it.
            self.exam = sys.exam;
            self.clip = None;
            self.shared = None;
        }
        let now = Seen::of(sys);
        match &self.seen {
            Some(s) if *s == now => return,
            Some(s) if s.degrees == now.degrees => self.sheet.recalc_external(sys),
            _ => self.sheet.recalc_all(sys),
        }
        self.seen = Some(now);
    }

    // ---- moving ----

    /// x of column `c` on screen, if it is shown.
    fn col_x(&self, c: usize) -> Option<i32> {
        if c < self.left {
            return None;
        }
        let x = GUTTER + (self.left..c).map(|k| self.sheet.width(k)).sum::<i32>();
        (x < WIDTH as i32).then_some(x)
    }

    /// Columns on screen, with their x and width.
    fn shown_cols(&self) -> Vec<(usize, i32, i32)> {
        let mut out = Vec::new();
        let mut x = GUTTER;
        for c in self.left..MAX_COLS {
            if x >= WIDTH as i32 {
                break;
            }
            let w = self.sheet.width(c);
            out.push((c, x, w));
            x += w;
        }
        out
    }

    fn scroll_to(&mut self, p: Pos) {
        if p.row < self.top {
            self.top = p.row;
        } else if p.row >= self.top + ROWS_SHOWN {
            self.top = p.row + 1 - ROWS_SHOWN;
        }
        if p.col < self.left {
            self.left = p.col;
        }
        while self.left < p.col {
            let right = self.col_x(p.col).map(|x| x + self.sheet.width(p.col));
            if right.is_some_and(|r| r <= WIDTH as i32) {
                break;
            }
            self.left += 1;
        }
    }

    fn go(&mut self, p: Pos) {
        self.select(Selection::at(p));
        self.scroll_to(p);
    }

    /// A new selection, not grown by the arrows.
    fn select(&mut self, s: Selection) {
        self.sel = s;
        self.selecting = false;
    }

    fn extend(&mut self, p: Pos) {
        self.sel.extend(p);
        self.scroll_to(p);
    }

    // ---- typing ----

    fn start_edit(&mut self, text: &str) {
        self.input.set(text);
        self.editing = true;
        self.point = None;
        self.select(Selection::at(self.cursor()));
    }

    fn cancel_edit(&mut self) {
        self.input.clear();
        self.editing = false;
        self.point = None;
    }

    /// Store what was typed in the cursor's cell. A formula that cannot be read stays open,
    /// the cursor where it went wrong.
    fn commit(&mut self, line: &str, sys: &System) -> bool {
        let p = self.cursor();
        self.sheet.set(p, line, sys);
        if let Some(at) = self.sheet.cell(p).and_then(|c| c.syntax_error()) {
            let src = String::from(self.sheet.src(p));
            self.input.set(&src);
            self.input.set_cursor(at);
            self.editing = true;
            self.say("Syntax error: the cursor is where it goes wrong", true);
            return false;
        }
        self.editing = false;
        self.point = None;
        self.input.clear();
        self.save();
        true
    }

    /// An arrow while typing points at a cell when the line is a formula and the cursor is
    /// after an operator, a bracket or a comma (or already pointing).
    fn can_point(&self) -> bool {
        if self.point.is_some() {
            return true;
        }
        let t = self.input.text();
        let before = self.input.before_cursor();
        t.starts_with('=') && before.chars().last().is_some_and(|c| "=(+-*/^,:;<>&".contains(c))
    }

    fn pointing(&mut self, (dr, dc): (isize, isize)) {
        // Shift+arrow makes it a range; then plain arrows go on growing it (Shift lasts one key).
        let shift = core::mem::take(&mut self.input.shift);
        let pt = match self.point {
            Some(mut pt) => {
                pt.grow |= shift;
                pt.cur = pt.cur.moved(dr, dc);
                if !pt.grow {
                    pt.anchor = pt.cur;
                }
                pt
            }
            None => {
                let at = self.cursor().moved(dr, dc);
                Pointing { anchor: at, cur: at, start: self.input.cursor(), len: 0, grow: shift }
            }
        };
        let name = Range::new(pt.anchor, pt.cur).name();
        let t = self.input.text();
        let line = format!("{}{}{}", &t[..pt.start], name, &t[(pt.start + pt.len).min(t.len())..]);
        self.input.set(&line);
        self.input.set_cursor(pt.start + name.len());
        self.point = Some(Pointing { len: name.len(), ..pt });
        self.scroll_to(pt.cur);
    }

    fn edit_key(&mut self, k: Key, sys: &System) -> AppAction {
        if let Some(d) = arrow(k).filter(|_| self.can_point()) {
            self.pointing(d);
            return AppAction::Redraw;
        }
        // Esc while a pointed range grows: it stops growing (a second Esc cancels the typing).
        if let Some(pt) = self.point.as_mut().filter(|pt| pt.grow && k == Key::Esc) {
            pt.grow = false;
            return AppAction::Redraw;
        }
        // While pointing, the bracket key steps over the ")" typed with "(" (the arrows point).
        if self.point.is_some() && k == Key::Paren && self.input.plain() {
            let at = self.input.cursor();
            if self.input.text()[at..].starts_with(')') {
                self.input.set_cursor(at + 1);
                self.point = None;
                return AppAction::Redraw;
            }
        }
        match self.input.key(k) {
            Input::Changed => {
                if k != Key::Shift && k != Key::Alpha {
                    self.point = None;
                }
                AppAction::Redraw
            }
            Input::Submit(line) => {
                if self.commit(&line, sys) {
                    self.go(self.cursor().moved(1, 0));
                }
                AppAction::Redraw
            }
            Input::Unhandled(Key::Esc) => {
                self.cancel_edit();
                AppAction::Redraw
            }
            Input::Unhandled(k @ (Key::Up | Key::Down)) => {
                let line = String::from(self.input.text());
                if self.commit(&line, sys) {
                    self.go(self.cursor().moved(if k == Key::Up { -1 } else { 1 }, 0));
                }
                AppAction::Redraw
            }
            Input::Unhandled(_) => AppAction::None,
        }
    }

    // ---- the grid ----

    fn grid_key(&mut self, k: Key, sys: &mut System) -> AppAction {
        if let Some((dr, dc)) = arrow(k) {
            // Shift+arrow starts (or grows) a range; then plain arrows go on growing it, as in
            // every text entry (Shift lasts one key).
            if core::mem::take(&mut self.input.shift) {
                self.selecting = true;
            }
            let p = self.cursor().moved(dr, dc);
            if self.selecting {
                self.extend(p);
            } else {
                self.go(p);
            }
            return AppAction::Redraw;
        }
        match k {
            // Enter ends growing the range and keeps it.
            Key::Enter if self.selecting && self.input.plain() => self.selecting = false,
            Key::Enter if self.input.plain() => {
                let src = String::from(self.sheet.src(self.cursor()));
                self.start_edit(&src);
            }
            Key::Backspace if self.input.plain() => {
                self.selecting = false;
                self.sheet.clear(self.sel.range(), sys);
                self.save();
            }
            Key::Esc if self.selecting || self.sel.is_range() => self.go(self.cursor()),
            Key::Esc => return AppAction::Exit,
            Key::Plot => self.open_chart(),
            _ => {
                return match self.input.key(k) {
                    Input::Changed => {
                        if !self.input.text().is_empty() {
                            self.select(Selection::at(self.cursor()));
                            self.editing = true;
                            self.point = None;
                        }
                        AppAction::Redraw
                    }
                    _ => AppAction::None,
                }
            }
        }
        AppAction::Redraw
    }

    /// The cells a chart, a copy to a list... works on: the selection, or for one cell the
    /// filled part of its column.
    fn working_range(&self) -> Range {
        if self.sel.is_range() {
            return self.sel.range();
        }
        let c = self.cursor().col;
        let last = (0..MAX_ROWS).rev().find(|&r| self.sheet.cell(Pos::new(r, c)).is_some()).unwrap_or(0);
        Range::new(Pos::new(0, c), Pos::new(last, c))
    }

    fn open_chart(&mut self) {
        self.selecting = false;
        let r = self.working_range();
        match Chart::of(&self.sheet, r, self.kind) {
            Ok(c) => self.chart = Some(c),
            Err(e) => self.say(e, true),
        }
    }

    /// Copy the selection (Shift+View): kept for **paste**, and its values as text for other
    /// apps ([`SheetApp::selection_text`]).
    pub fn copy(&mut self) {
        let r = self.sel.range();
        self.clip = Some(self.sheet.copy(r, false));
        self.say(format!("Copied {}", r.name()), false);
    }

    /// Cut the selection (Shift+Help): copied, then emptied; pasting puts it back as it was
    /// (formulas keep their references).
    pub fn cut(&mut self, sys: &System) {
        let r = self.sel.range();
        self.clip = Some(self.sheet.copy(r, true));
        self.sheet.clear(r, sys);
        self.save();
        self.say(format!("Cut {}", r.name()), false);
    }

    /// Copy or cut the selection, and its values into the shared clipboard (Shift+View,
    /// Shift+Help, the cells menu).
    fn copy_shared(&mut self, cut: bool, sys: &mut System) {
        let text = self.selection_text(sys);
        if cut {
            self.cut(sys);
        } else {
            self.copy();
        }
        sys.clipboard = text.clone();
        self.shared = Some(text);
    }

    /// The selected values as text, a tab between cells and a line per row: what a shared
    /// clipboard takes from the sheet.
    pub fn selection_text(&self, sys: &System) -> String {
        self.sheet.tsv(self.sel.range(), sys)
    }

    /// Text from a shared clipboard typed in from the cursor (a cell per tab or comma, a row
    /// per line); the cells filled become the selection, the cursor on the first one.
    pub fn paste_text(&mut self, text: &str, sys: &System) {
        let r = self.sheet.paste_text(text, self.cursor(), sys);
        self.select(Selection { anchor: r.end, cursor: r.start });
        self.save();
    }

    /// After a paste over `r`: the selection, unless it was not all of it.
    fn pasted(&mut self, r: Range) {
        let keep = if r == self.sel.range() { self.sel } else { Selection { anchor: r.end, cursor: r.start } };
        self.select(keep);
        self.save();
    }

    /// Shift+Menu (or the cells menu's paste): the cells this sheet copied while their text is
    /// still in the clipboard, else the clipboard's text, from the cursor. A range selected and
    /// one cell (or one value) in the clipboard: every cell of it gets it; a block tiles the
    /// range when it is a multiple of it ([`Sheet::paste_over`]). False: nothing.
    fn paste(&mut self, sys: &System) -> bool {
        let sel = self.sel.range();
        let ours = sys.clipboard.is_empty() || self.shared.as_deref() == Some(sys.clipboard.as_str());
        let clip = match self.clip.clone() {
            Some(c) if ours => c,
            _ if !sys.clipboard.is_empty() => {
                let text = sys.clipboard.clone();
                let r = self.sheet.paste_text_over(&text, sel, sys);
                self.pasted(r);
                return true;
            }
            _ => {
                self.say("Nothing to paste: Shift+View copies, Shift+Help cuts", true);
                return false;
            }
        };
        let r = self.sheet.paste_over(&clip, sel, sys);
        if clip.cut {
            // Pasted once, then it is an ordinary copy of the new place.
            self.clip = Some(self.sheet.copy(r, false));
        }
        self.pasted(r);
        true
    }

    // ---- menus ----

    fn open_menu(&mut self, m: Menu, sys: &System) {
        let r = self.sel.range();
        let rows = if r.rows() == 1 { "row".into() } else { format!("{} rows", r.rows()) };
        let cols = if r.cols() == 1 { "column".into() } else { format!("{} columns", r.cols()) };
        let it = |a: &str, b: &str| (String::from(a), String::from(b));
        let (title, items): (&str, Vec<(String, String)>) = match m {
            Menu::Cells => (
                "Cells",
                vec![
                    it("Fill down", "fill-down"),
                    it("Fill right", "fill-right"),
                    it("Copy (Shift+View)", "copy"),
                    it("Cut (Shift+Help)", "cut"),
                    it("Paste", "paste"),
                    it("Clear", "clear"),
                    (format!("Insert {rows} above"), "ins-row".into()),
                    (format!("Insert {cols} left"), "ins-col".into()),
                    (format!("Delete {rows}"), "del-row".into()),
                    (format!("Delete {cols}"), "del-col".into()),
                    (format!("Select column {}", col_name(r.start.col)), "sel-col".into()),
                    (format!("Select row {}", r.start.row + 1), "sel-row".into()),
                ],
            ),
            Menu::Format => {
                let mut items: Vec<(String, String)> = [
                    Format::Auto,
                    Format::Fixed(0),
                    Format::Fixed(1),
                    Format::Fixed(2),
                    Format::Fixed(3),
                    Format::Sci(2),
                    Format::Sci(4),
                    Format::Percent(0),
                    Format::Percent(1),
                ]
                .iter()
                .map(|f| (f.label(), f.code()))
                .collect();
                items.push((format!("Wider column {}", col_name(self.cursor().col)), "wider".into()));
                items.push((format!("Narrower column {}", col_name(self.cursor().col)), "narrower".into()));
                ("Format", items)
            }
            Menu::Data => (
                "Data",
                vec![
                    (format!("{} to a list (L0-L9)", self.working_range().name()), "to-list".into()),
                    (format!("{} to a matrix (M0-M9)", r.name()), "to-matrix".into()),
                    (format!("A list into {}...", self.cursor().name()), "from-list".into()),
                    (format!("A matrix into {}...", self.cursor().name()), "from-matrix".into()),
                    it("Save as sheet.csv", "csv"),
                    it("Clear the whole sheet", "clear-all"),
                ],
            ),
            Menu::ToList | Menu::FromList => {
                let items = (0..COUNT)
                    .map(|i| {
                        let l = &sys.lists[i];
                        let size = if l.is_empty() { "empty".into() } else { list_size(l.len()) };
                        (format!("L{i}  {size}"), format!("{i}"))
                    })
                    .collect();
                (if m == Menu::ToList { "To list" } else { "From list" }, items)
            }
            Menu::ToMatrix | Menu::FromMatrix => {
                let items = (0..COUNT)
                    .map(|i| {
                        let a = &sys.matrices[i];
                        let size = if a.is_empty() { "empty".into() } else { a.size() };
                        (format!("M{i}  {size}"), format!("{i}"))
                    })
                    .collect();
                (if m == Menu::ToMatrix { "To matrix" } else { "From matrix" }, items)
            }
            Menu::Functions => {
                let mut items: Vec<(String, String)> = formula::FUNCTIONS
                    .iter()
                    .map(|(name, about)| (String::from(*about), String::from(*name)))
                    .collect();
                items.push(("$ (absolute reference)".into(), "$".into()));
                items.push(("\" (text)".into(), "\"".into()));
                ("Functions", items)
            }
        };
        self.menu = Some((m, Picker::new(title, items, "")));
    }

    fn answer(&mut self, m: Menu, choice: &str, sys: &mut System) {
        // A command on the range: the arrows move again (the range stays selected).
        self.selecting = false;
        let r = self.sel.range();
        let index = choice.parse::<usize>().ok().filter(|i| *i < COUNT);
        match (m, choice) {
            (Menu::Functions, text) => {
                self.input.type_text(text);
                self.point = None;
                return;
            }
            (Menu::Cells, "fill-down") => self.sheet.fill_down(r, sys),
            (Menu::Cells, "fill-right") => self.sheet.fill_right(r, sys),
            (Menu::Cells, "copy") => return self.copy_shared(false, sys),
            (Menu::Cells, "cut") => return self.copy_shared(true, sys),
            (Menu::Cells, "paste") => {
                self.paste(sys);
                return;
            }
            (Menu::Cells, "clear") => self.sheet.clear(r, sys),
            (Menu::Cells, "ins-row") => self.sheet.insert_rows(r.start.row, r.rows(), sys),
            (Menu::Cells, "ins-col") => self.sheet.insert_cols(r.start.col, r.cols(), sys),
            (Menu::Cells, "del-row") => {
                self.sheet.delete_rows(r.start.row, r.rows(), sys);
                self.go(r.start);
            }
            (Menu::Cells, "del-col") => {
                self.sheet.delete_cols(r.start.col, r.cols(), sys);
                self.go(r.start);
            }
            (Menu::Cells, "sel-col") => return self.select_col(r.start.col),
            (Menu::Cells, "sel-row") => return self.select_row(r.start.row),
            (Menu::Format, "wider") => self.sheet.step_width(self.cursor().col, true),
            (Menu::Format, "narrower") => self.sheet.step_width(self.cursor().col, false),
            (Menu::Format, code) => {
                if let Some(f) = Format::parse(code) {
                    self.sheet.set_format(r, f);
                }
            }
            (Menu::Data, "to-list") => return self.open_menu(Menu::ToList, sys),
            (Menu::Data, "to-matrix") => return self.open_menu(Menu::ToMatrix, sys),
            (Menu::Data, "from-list") => return self.open_menu(Menu::FromList, sys),
            (Menu::Data, "from-matrix") => return self.open_menu(Menu::FromMatrix, sys),
            (Menu::Data, "csv") => {
                let text = self.sheet.csv(sys);
                let done = self.fs.borrow_mut().write(CSV, &text, false);
                match done {
                    Ok(()) => self.say("Saved /home/user/sheet.csv", false),
                    Err(e) => self.say(format!("Not saved: {e}"), true),
                }
                return;
            }
            (Menu::Data, "clear-all") => {
                self.sheet = Sheet::new();
                self.go(Pos::default());
            }
            (Menu::ToList, _) => {
                let Some(k) = index else { return };
                let wr = self.working_range();
                let v = self.sheet.numbers_lenient(wr);
                if v.is_empty() {
                    return self.say(format!("No numbers in {}", wr.name()), true);
                }
                self.say(format!("L{k} = {} ({}): Calc, CAS, Stats read it", wr.name(), list_size(v.len())), false);
                sys.lists[k] = v;
                return;
            }
            (Menu::ToMatrix, _) => {
                let Some(k) = index else { return };
                match self.sheet.matrix(r) {
                    Ok(a) => {
                        self.say(format!("M{k} = {} ({})", r.name(), a.size()), false);
                        sys.matrices[k] = a;
                    }
                    Err(e) => self.say(format!("Not copied: {e}"), true),
                }
                return;
            }
            (Menu::FromList, _) => {
                let Some(k) = index else { return };
                let v = sys.lists[k].clone();
                if v.is_empty() {
                    return self.say(format!("L{k} is empty"), true);
                }
                let got = self.sheet.put_numbers(self.cursor(), v.len(), 1, &v, sys);
                self.select(Selection { anchor: got.end, cursor: got.start });
            }
            (Menu::FromMatrix, _) => {
                let Some(k) = index else { return };
                let a = sys.matrices[k].clone();
                if a.is_empty() {
                    return self.say(format!("M{k} is empty"), true);
                }
                let got = self.sheet.put_numbers(self.cursor(), a.rows, a.cols, &a.cells, sys);
                self.select(Selection { anchor: got.end, cursor: got.start });
            }
            _ => return,
        }
        self.save();
    }

    fn select_col(&mut self, c: usize) {
        let last = self.sheet.extent().map_or(0, |e| e.row);
        self.select(Selection { anchor: Pos::new(0, c), cursor: Pos::new(last, c) });
        self.scroll_to(Pos::new(0, c));
    }

    fn select_row(&mut self, r: usize) {
        let last = self.sheet.extent().map_or(0, |e| e.col);
        self.select(Selection { anchor: Pos::new(r, 0), cursor: Pos::new(r, last) });
        self.scroll_to(Pos::new(r, 0));
    }

    // ---- touch ----

    fn tap(&mut self, p: Point) -> AppAction {
        if self.editing {
            if (ENTRY_Y - 2..ENTRY_Y + ROW + 2).contains(&p.y) {
                let prefix = self.entry_prefix();
                tap_line(&mut self.input, &prefix, p.x);
                self.point = None;
                return AppAction::Redraw;
            }
            return AppAction::None;
        }
        let col = self.shown_cols().into_iter().find(|(_, x, w)| (*x..x + w).contains(&p.x)).map(|c| c.0);
        let row = (p.y >= GRID_TOP).then(|| self.top + ((p.y - GRID_TOP) / RH) as usize);
        match (row, col) {
            _ if p.y >= ENTRY_Y - 2 => return AppAction::None,
            (None, Some(c)) => self.select_col(c),
            (Some(r), None) if p.x < GUTTER && r < MAX_ROWS => self.select_row(r),
            (Some(r), Some(c)) if r < MAX_ROWS => {
                let at = Pos::new(r, c);
                if at == self.cursor() && !self.sel.is_range() {
                    let src = String::from(self.sheet.src(at));
                    self.start_edit(&src);
                } else {
                    self.go(at);
                }
            }
            _ => return AppAction::None,
        }
        AppAction::Redraw
    }

    fn entry_prefix(&self) -> String {
        format!("{} ", self.cursor().name())
    }

    // ---- drawing ----

    fn draw_grid(&self, s: &mut Screen<'_>, sys: &System) {
        let t = s.t;
        let sel = self.sel.range();
        let cols = self.shown_cols();
        let pointed = self.point.map(|pt| Range::new(pt.anchor, pt.cur));
        let light = blend(t.sel, t.paper, 0.22);
        // Column letters, row numbers.
        for &(c, x, w) in &cols {
            let name = col_name(c);
            let ink = if (sel.start.col..=sel.end.col).contains(&c) { t.ink } else { t.muted };
            let lx = x + (w - font::small_advance(&name)) / 2;
            font::draw_small(s.fb, &name, lx, TOP + 1, ink);
        }
        s.fill(Rectangle::new(Point::new(0, GRID_TOP - 1), Size::new(WIDTH, 1)), t.hair);
        for k in 0..ROWS_SHOWN {
            let r = self.top + k;
            if r >= MAX_ROWS {
                break;
            }
            let y = GRID_TOP + k as i32 * RH;
            let num = format!("{}", r + 1);
            let ink = if (sel.start.row..=sel.end.row).contains(&r) { t.ink } else { t.muted };
            font::draw_small(s.fb, &num, GUTTER - 3 - font::small_advance(&num), y + 2, ink);
            for &(c, x, w) in &cols {
                let p = Pos::new(r, c);
                let cellr = Rectangle::new(Point::new(x, y), Size::new(w as u32, RH as u32));
                let cursor = p == self.cursor();
                let inv = cursor && !self.editing;
                if inv {
                    s.fill(cellr, t.sel);
                } else if sel.contains(p) && self.sel.is_range() {
                    s.fill(cellr, light);
                }
                let ink = if inv { t.sel_ink } else { t.ink };
                if let Some(cell) = self.sheet.cell(p) {
                    let room = w - 4;
                    let f = self.sheet.format(p);
                    match &cell.value {
                        Value::Num(v) => {
                            let shown = fit_number(self.sheet.shown(p, sys), *v, f == Format::Auto, room);
                            s.text_in(x + w - 2 - font::width(&shown), y + 1, &shown, ink);
                        }
                        Value::Err(e) => {
                            let shown = clip_text(e.text(), room);
                            let ink = if inv { t.sel_ink } else { t.accent };
                            s.text_in(x + w - 2 - font::width(&shown), y + 1, &shown, ink);
                        }
                        v => {
                            let shown = clip_text(&sheet::show(v, f, sys), room);
                            s.text_in(x + 2, y + 1, &shown, ink);
                        }
                    }
                }
                if cursor && self.editing {
                    let _ = cellr.into_styled(PrimitiveStyle::with_stroke(t.accent, 1)).draw(s.fb);
                }
            }
            s.fill(Rectangle::new(Point::new(GUTTER, y + RH - 1), Size::new(WIDTH - GUTTER as u32, 1)), t.hair);
        }
        let bottom = GRID_TOP + ROWS_SHOWN as i32 * RH;
        for &(_, x, _) in &cols {
            s.fill(
                Rectangle::new(Point::new(x - 1, GRID_TOP - 1), Size::new(1, (bottom - GRID_TOP + 1) as u32)),
                t.hair,
            );
        }
        // The cells pointed at while typing a formula.
        if let Some(pr) = pointed {
            if let (Some(x0), Some(x1)) = (self.col_x(pr.start.col), self.col_x(pr.end.col)) {
                let rows = (pr.start.row.max(self.top), pr.end.row.min(self.top + ROWS_SHOWN - 1));
                if rows.0 <= rows.1 {
                    let y0 = GRID_TOP + (rows.0 - self.top) as i32 * RH;
                    let y1 = GRID_TOP + (rows.1 - self.top + 1) as i32 * RH;
                    let x1 = x1 + self.sheet.width(pr.end.col);
                    let r = Rectangle::new(Point::new(x0, y0), Size::new((x1 - x0) as u32, (y1 - y0) as u32));
                    let _ = r.into_styled(PrimitiveStyle::with_stroke(t.accent, 1)).draw(s.fb);
                }
            }
        }
        // The line under the grid.
        s.fill(Rectangle::new(Point::new(0, ENTRY_Y - 2), Size::new(WIDTH, 1)), t.hair);
        if self.editing {
            draw_line(s.fb, &self.input, &self.entry_prefix(), ENTRY_Y + 1, sys);
            return;
        }
        let name = sel.name();
        let x = s.muted(LEFT, ENTRY_Y + 1, &name) + 6;
        let p = self.cursor();
        // Pending Shift or Alpha, else "sel" while the arrows grow the range.
        let mode = match self.input.mode() {
            "" if self.selecting => "sel",
            m => m,
        };
        let right = RIGHT - if mode.is_empty() { 0 } else { font::width(mode) + 8 };
        match self.sheet.cell(p) {
            Some(cell) if cell.is_formula() => {
                let val = self.sheet.shown(p, sys);
                let vw = font::width(&val);
                s.text_right(right, ENTRY_Y + 1, &val);
                let src = clip_text(&cell.src, right - vw - 8 - x);
                s.text(x, ENTRY_Y + 1, &src);
            }
            Some(cell) => {
                let src = clip_text(&cell.src, right - x);
                s.text(x, ENTRY_Y + 1, &src);
            }
            None if !self.sel.is_range() => {
                s.muted(x, ENTRY_Y + 1, "empty");
            }
            None => {}
        }
        if !mode.is_empty() {
            s.text_in(RIGHT - font::width(mode), ENTRY_Y + 1, mode, t.accent);
        }
    }

    /// The help line for the cells: a summary of a selection, an error's meaning, or what to
    /// type.
    fn grid_help(&self, sys: &System) -> String {
        if self.editing {
            return if self.point.is_some_and(|pt| pt.grow) {
                "Arrows grow the range, Esc stops; type on".into()
            } else if self.point.is_some() {
                "Arrows point at a cell, Shift+arrows a range; type on".into()
            } else if self.input.text().starts_with('=') {
                "Enter stores; after an operator an arrow points at a cell".into()
            } else {
                "Enter stores; = starts a formula; fn lists functions".into()
            };
        }
        let r = self.sel.range();
        if self.sel.is_range() {
            let v = self.sheet.numbers_lenient(r);
            if v.is_empty() {
                return format!("{} cells selected", r.count());
            }
            let sum: f64 = v.iter().sum();
            return format!("n {}   sum {}   mean {}", v.len(), sys.number(sum), sys.number(sum / v.len() as f64));
        }
        match self.sheet.value(self.cursor()) {
            Value::Err(e) => format!("{}: {}", e.text(), e.why()),
            _ => "Type a value or =formula; Shift+arrows select".into(),
        }
    }
}

/// `c` mixed with the paper colour, `a` = share of `c`.
fn blend(c: Rgb565, paper: Rgb565, a: f64) -> Rgb565 {
    let mix = |x: u8, y: u8| (x as f64 * a + y as f64 * (1.0 - a)) as u8;
    Rgb565::new(mix(c.r(), paper.r()), mix(c.g(), paper.g()), mix(c.b(), paper.b()))
}

impl App for SheetApp {
    fn name(&self) -> &str {
        "Sheet"
    }

    /// `sheet(...)` from Calc or the CAS: the numbers in the first empty columns (from row 1,
    /// a list as one column), selected, nothing overwritten; then the grid.
    fn receive(&mut self, req: &prisme_sdk::ui::request::Request, sys: &mut System) -> Result<String, String> {
        let prisme_sdk::ui::request::Request::Sheet(rows) = req else {
            return Err(format!("Sheet takes numbers, not {}", req.app()));
        };
        // A list comes as one row: it goes down a column.
        let (n_rows, n_cols, values): (usize, usize, Vec<f64>) = match rows.as_slice() {
            [list] => (list.len(), 1, list.clone()),
            _ => (rows.len(), rows.first().map_or(0, Vec::len), rows.concat()),
        };
        if values.is_empty() {
            return Err("sheet: nothing to put, the list is empty".into());
        }
        if n_rows > MAX_ROWS {
            return Err(format!("sheet: {n_rows} rows, the sheet has {MAX_ROWS}"));
        }
        let col = self.sheet.extent().map_or(0, |e| e.col + 1);
        if col + n_cols > MAX_COLS {
            return Err("sheet: no empty columns left for it".into());
        }
        (self.editing, self.menu, self.chart, self.point) = (false, None, None, None);
        let got = self.sheet.put_numbers(Pos::new(0, col), n_rows, n_cols, &values, sys);
        self.select(Selection { anchor: got.end, cursor: got.start });
        self.scroll_to(got.start);
        self.save();
        Ok(got.name())
    }

    fn title(&self, _: &System) -> String {
        match &self.chart {
            Some(c) => format!("Sheet Chart  {}", c.source.name()),
            None => "Sheet".into(),
        }
    }

    fn help(&self, sys: &System) -> Option<String> {
        if let Some((n, _)) = &self.note {
            return Some(n.clone());
        }
        if self.chart.is_some() {
            return None;
        }
        Some(self.grid_help(sys))
    }

    fn softkeys_shown(&self) -> bool {
        self.chart.as_ref().map_or(true, |c| c.menu)
    }

    fn alpha(&self) -> Alpha {
        self.input.alpha
    }

    fn shift(&self) -> Option<bool> {
        Some(self.input.shift)
    }

    fn clip(&mut self, op: prisme_sdk::ui::clipboard::Clip, sys: &mut System) -> bool {
        use prisme_sdk::ui::clipboard::Clip as Op;
        self.sync(sys);
        if self.menu.is_some() || self.chart.is_some() {
            return false;
        }
        if self.editing {
            self.point = None;
            return self.input.clip(op, sys);
        }
        self.selecting = false;
        match op {
            Op::Copy => self.copy_shared(false, sys),
            Op::Cut => self.copy_shared(true, sys),
            Op::Paste => return self.paste(sys),
        }
        true
    }

    fn softkeys(&self, _: &System) -> [&str; 6] {
        if let Some(c) = &self.chart {
            return c.softkeys();
        }
        if self.editing {
            return ["fn", ":", "$", "", "cancel", "ok"];
        }
        ["edit", "cells", "format", "data", "chart", "back"]
    }

    fn handle(&mut self, ev: Event, sys: &mut System) -> AppAction {
        self.sync(sys);
        if let Some((m, p)) = &mut self.menu {
            let m = *m;
            return match p.handle(ev) {
                Picked::None => AppAction::None,
                Picked::Redraw => AppAction::Redraw,
                Picked::Close => {
                    self.menu = None;
                    AppAction::Redraw
                }
                Picked::Insert(choice) => {
                    self.menu = None;
                    self.answer(m, &choice, sys);
                    self.sync(sys);
                    AppAction::Redraw
                }
            };
        }
        if let Some(c) = &mut self.chart {
            let a = match ev {
                Event::Key { key, pressed: true } => c.key(key),
                Event::Touch { x, y, phase } => c.touch(x, y, phase),
                Event::Pinch { x, y, scale_milli, spread, .. } => c.pinch(x, y, scale_milli, spread),
                _ => ChartAction::None,
            };
            return match a {
                ChartAction::None => AppAction::None,
                ChartAction::Redraw => AppAction::Redraw,
                ChartAction::Close => {
                    self.kind = c.kind;
                    self.chart = None;
                    AppAction::Redraw
                }
            };
        }
        if let Some(p) = tapped(&ev) {
            self.note = None;
            return self.tap(p);
        }
        let Some(k) = pressed(&ev) else { return AppAction::None };
        let had_note = self.note.take().is_some();
        let a = if self.editing { self.edit_key(k, sys) } else { self.grid_key(k, sys) };
        if had_note && a == AppAction::None {
            AppAction::Redraw
        } else {
            a
        }
    }

    fn tick(&mut self, sys: &mut System) -> AppAction {
        let before = self.seen.clone();
        self.sync(sys);
        if before.as_ref() != self.seen.as_ref() {
            AppAction::Redraw
        } else {
            AppAction::None
        }
    }

    fn softkey(&mut self, i: usize, sys: &mut System) -> AppAction {
        self.sync(sys);
        self.note = None;
        self.menu = None;
        if let Some(c) = &mut self.chart {
            if c.softkey(i) == ChartAction::Close {
                self.kind = c.kind;
                self.chart = None;
            }
            return AppAction::Redraw;
        }
        if self.editing {
            match i {
                0 => self.open_menu(Menu::Functions, sys),
                1 => {
                    self.input.type_text(":");
                    self.point = None;
                }
                2 => {
                    self.input.type_text("$");
                    self.point = None;
                }
                4 => self.cancel_edit(),
                5 => {
                    let line = String::from(self.input.text());
                    if self.commit(&line, sys) {
                        self.go(self.cursor().moved(1, 0));
                    }
                }
                _ => return AppAction::None,
            }
            return AppAction::Redraw;
        }
        match i {
            0 => {
                let src = String::from(self.sheet.src(self.cursor()));
                self.start_edit(&src);
            }
            1 => self.open_menu(Menu::Cells, sys),
            2 => self.open_menu(Menu::Format, sys),
            3 => self.open_menu(Menu::Data, sys),
            4 => self.open_chart(),
            5 => return AppAction::Exit,
            _ => return AppAction::None,
        }
        AppAction::Redraw
    }

    /// Shift+Esc: empty the sheet.
    fn clear(&mut self, _: &mut System) -> bool {
        self.sheet = Sheet::new();
        self.cancel_edit();
        self.chart = None;
        self.go(Pos::default());
        self.save();
        true
    }

    /// Toolbox text goes into the cell being typed (or starts it).
    fn insert(&mut self, text: &str) -> Option<AppAction> {
        if self.chart.is_some() {
            return None;
        }
        if !self.editing {
            self.start_edit("");
        }
        self.input.type_text(text);
        self.point = None;
        Some(AppAction::Redraw)
    }

    fn draw(&self, fb: &mut Framebuffer, sys: &System) {
        if let Some(c) = &self.chart {
            c.draw(fb, sys);
            return;
        }
        let mut s = Screen::new(fb, sys);
        s.clear();
        self.draw_grid(&mut s, sys);
        if let Some((_, m)) = &self.menu {
            m.draw(fb, sys);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_that_do_not_fit_get_shorter() {
        assert_eq!(fit_number("1.5".into(), 1.5, true, 100), "1.5");
        let s = fit_number("0.333333333333".into(), 1.0 / 3.0, true, 30);
        assert!(font::width(&s) <= 30 && s.starts_with("0.3"), "{s}");
        assert!(fit_number("12.00".into(), 12.0, false, 8).starts_with('#'));
    }
}
