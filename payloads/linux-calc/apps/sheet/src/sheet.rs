//! The sheet: cells, what each formula reads, recalculation in dependency order, and the
//! edits that move cells (insert and delete rows and columns, fill, copy and paste).
//!
//! **Recalculation.** Each formula cell knows the cells it reads (`uses`, ranges spread out)
//! and each cell the formulas that read it (`used_by`). A change works out again only the
//! cells that depend on it, directly or not, in an order where every cell comes after what
//! it reads (Kahn's algorithm over that part of the graph). Cells left over once nothing more
//! can be worked out are on a cycle, or read one: they show `#CYCLE!`. No recursion, so a
//! long chain (`A2=A1+1`, `A3=A2+1`... down to A999) is fine.

use alloc::collections::{BTreeMap, BTreeSet};

use prisme_sdk::math::{format_as, Ctx, NumFormat};
use prisme_sdk::prelude::*;
use prisme_sdk::ui::data::Matrix;

use crate::cell::{col_name, parse_col, Pos, Range, MAX_COLS, MAX_ROWS};
use crate::formula::{self, CellErr, Env, Expr, Shift, Value};

/// How a cell shows its number.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Format {
    /// As the Number Format setting says (Calc's way).
    #[default]
    Auto,
    /// That many decimals.
    Fixed(u8),
    /// Scientific, that many decimals.
    Sci(u8),
    /// × 100 with a `%`, that many decimals.
    Percent(u8),
}

impl Format {
    /// Short code for the file and the menu: `auto`, `fix2`, `sci3`, `pct0`.
    pub fn code(self) -> String {
        match self {
            Format::Auto => "auto".into(),
            Format::Fixed(n) => format!("fix{n}"),
            Format::Sci(n) => format!("sci{n}"),
            Format::Percent(n) => format!("pct{n}"),
        }
    }

    pub fn parse(s: &str) -> Option<Format> {
        if s == "auto" {
            return Some(Format::Auto);
        }
        let (kind, n) = s.split_at(s.len().min(3));
        let n: u8 = n.parse().ok().filter(|n| *n <= 9)?;
        match kind {
            "fix" => Some(Format::Fixed(n)),
            "sci" => Some(Format::Sci(n)),
            "pct" => Some(Format::Percent(n)),
            _ => None,
        }
    }

    /// For the menu: "Fixed 2", "Percent 0".
    pub fn label(self) -> String {
        match self {
            Format::Auto => "Auto (Number Format)".into(),
            Format::Fixed(n) => format!("Fixed {n}"),
            Format::Sci(n) => format!("Scientific {n}"),
            Format::Percent(n) => format!("Percent {n}"),
        }
    }
}

/// A value as a cell shows it.
pub fn show(v: &Value, f: Format, sys: &System) -> String {
    match v {
        Value::Empty => String::new(),
        Value::Text(s) => s.clone(),
        Value::Err(e) => e.text().into(),
        Value::Num(x) => match f {
            Format::Auto => sys.number(*x),
            Format::Fixed(n) => format_as(*x, NumFormat::Fixed(n)),
            Format::Sci(n) => format_as(*x, NumFormat::Sci(n)),
            Format::Percent(n) => format!("{}%", format_as(*x * 100.0, NumFormat::Fixed(n))),
        },
    }
}

#[derive(Clone, Debug, PartialEq)]
enum Content {
    Num(f64),
    Text(String),
    /// The parsed formula, or where it cannot be read.
    Formula(Result<Expr, usize>),
}

/// One filled cell: what was typed and what it is worth.
#[derive(Clone, Debug, PartialEq)]
pub struct Cell {
    /// As typed (`=SUM(A1:A3)`, `12.5`, `Mass`); a formula always starts with `=`.
    pub src: String,
    content: Content,
    pub value: Value,
}

impl Cell {
    pub fn is_formula(&self) -> bool {
        matches!(self.content, Content::Formula(_))
    }

    /// Where the formula cannot be read (bytes into `src`), if it cannot.
    pub fn syntax_error(&self) -> Option<usize> {
        match &self.content {
            Content::Formula(Err(at)) => Some(at + 1),
            _ => None,
        }
    }
}

/// Names a formula typed without `=` may use and still be one (else it is a text).
fn known_words(e: &Expr) -> bool {
    match e {
        Expr::Name(n) => {
            prisme_sdk::math::var_index(n).is_some()
                || matches!(n.to_ascii_lowercase().as_str(), "pi" | "e" | "true" | "false")
        }
        Expr::Call(f, args) => {
            let lower = f.to_ascii_lowercase();
            let known = formula::FUNCTIONS.iter().any(|(n, _)| n.trim_end_matches(['(', ')']).eq_ignore_ascii_case(f))
                || ["MEAN", "PI"].contains(&f.as_str())
                || prisme_sdk::math::FUNCTIONS.contains(&lower.as_str());
            known && args.iter().all(known_words)
        }
        Expr::Data(_, _, args) => args.iter().all(known_words),
        Expr::Neg(a) => known_words(a),
        Expr::Bin(_, a, b) | Expr::Cmp(_, a, b) => known_words(a) && known_words(b),
        _ => true,
    }
}

/// What typed text means: `None` empties the cell. `=...` is a formula; a number is a number;
/// `"...` a text; anything else that reads as a calculation (`2pi`, `A1*2`, `sqrt(2)`) is a
/// formula, stored with its `=`; the rest is a text (`Mass`, `Total:`).
fn content_of(src: &str) -> Option<(String, Content)> {
    let t = src.trim();
    if t.is_empty() {
        return None;
    }
    if let Some(body) = t.strip_prefix('=') {
        return Some((t.into(), Content::Formula(formula::parse(body))));
    }
    if let Some(text) = t.strip_prefix('"') {
        let text = text.strip_suffix('"').unwrap_or(text);
        return Some((t.into(), Content::Text(text.into())));
    }
    let numeric = t.bytes().next().is_some_and(|b| b.is_ascii_digit() || b == b'.' || b == b'-' || b == b'+');
    if let (true, Ok(v)) = (numeric, t.parse::<f64>()) {
        if v.is_finite() {
            return Some((t.into(), Content::Num(v)));
        }
    }
    match formula::parse(t) {
        Ok(e) if known_words(&e) => Some((format!("={t}"), Content::Formula(Ok(e)))),
        _ => Some((t.into(), Content::Text(t.into()))),
    }
}

/// Default column width, pixels.
pub const DEFAULT_WIDTH: u8 = 46;
/// The widths a column steps through.
pub const WIDTHS: [u8; 8] = [22, 30, 38, 46, 58, 72, 96, 140];

/// Cells copied (or cut), to paste elsewhere.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Clip {
    /// The top-left cell they came from.
    pub origin: Pos,
    pub rows: usize,
    pub cols: usize,
    /// (row, column) inside the clip, what was typed, its format. Empty cells are not listed:
    /// they empty the cells pasted over.
    pub items: Vec<(usize, usize, String, Format)>,
    /// Cut: pasting moves the formulas as they are, without moving their references.
    pub cut: bool,
}

/// The cells of a sheet, their values and formats, and the column widths.
#[derive(Clone, Debug)]
pub struct Sheet {
    cells: BTreeMap<Pos, Cell>,
    formats: BTreeMap<Pos, Format>,
    widths: [u8; MAX_COLS],
    /// For each formula cell, the cells it reads.
    uses: BTreeMap<Pos, Vec<Pos>>,
    /// For each cell, the formula cells that read it.
    used_by: BTreeMap<Pos, BTreeSet<Pos>>,
    /// Formula cells that read Home variables, lists or matrices.
    external: BTreeSet<Pos>,
}

impl Default for Sheet {
    fn default() -> Self {
        Self::new()
    }
}

/// What formulas read, from a sheet and the shared state.
struct SheetEnv<'a> {
    sheet: &'a Sheet,
    sys: &'a System,
}

impl Env for SheetEnv<'_> {
    fn value(&self, p: Pos) -> Value {
        self.sheet.cells.get(&p).map(|c| c.value.clone()).unwrap_or_default()
    }

    fn ctx(&self) -> Ctx {
        Ctx { degrees: self.sys.angle == Angle::Deg, vars: self.sys.vars, ..Default::default() }
    }

    fn data(&self, matrix: bool, k: usize, ix: &[usize]) -> Result<f64, CellErr> {
        if matrix {
            self.sys.matrices.get(k).and_then(|m| m.get(ix[0], ix[1])).ok_or(CellErr::NA)
        } else {
            self.sys.lists.get(k).and_then(|l| l.get(ix[0]).copied()).ok_or(CellErr::NA)
        }
    }
}

impl Sheet {
    pub fn new() -> Self {
        Sheet {
            cells: BTreeMap::new(),
            formats: BTreeMap::new(),
            widths: [DEFAULT_WIDTH; MAX_COLS],
            uses: BTreeMap::new(),
            used_by: BTreeMap::new(),
            external: BTreeSet::new(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.cells.is_empty() && self.formats.is_empty() && self.widths.iter().all(|w| *w == DEFAULT_WIDTH)
    }

    pub fn cell(&self, p: Pos) -> Option<&Cell> {
        self.cells.get(&p)
    }

    pub fn value(&self, p: Pos) -> Value {
        self.cells.get(&p).map(|c| c.value.clone()).unwrap_or_default()
    }

    /// What was typed in `p` ("" when empty).
    pub fn src(&self, p: Pos) -> &str {
        self.cells.get(&p).map_or("", |c| c.src.as_str())
    }

    pub fn format(&self, p: Pos) -> Format {
        self.formats.get(&p).copied().unwrap_or_default()
    }

    /// The cell's value as it shows.
    pub fn shown(&self, p: Pos, sys: &System) -> String {
        self.cells.get(&p).map_or_else(String::new, |c| show(&c.value, self.format(p), sys))
    }

    pub fn width(&self, col: usize) -> i32 {
        self.widths.get(col).copied().unwrap_or(DEFAULT_WIDTH) as i32
    }

    /// One step wider (`wider`) or narrower.
    pub fn step_width(&mut self, col: usize, wider: bool) {
        let w = self.widths[col];
        let i = WIDTHS.iter().position(|x| *x >= w).unwrap_or(WIDTHS.len() - 1);
        let j = if wider { (i + 1).min(WIDTHS.len() - 1) } else { i.saturating_sub(1) };
        self.widths[col] = WIDTHS[j];
    }

    /// The last row and column holding something (for the CSV and the chart's "whole column").
    pub fn extent(&self) -> Option<Pos> {
        let rows = self.cells.keys().map(|p| p.row).max()?;
        let cols = self.cells.keys().map(|p| p.col).max()?;
        Some(Pos::new(rows, cols))
    }

    // ---- links between cells ----

    fn unlink(&mut self, p: Pos) {
        if let Some(old) = self.uses.remove(&p) {
            for q in old {
                if let Some(set) = self.used_by.get_mut(&q) {
                    set.remove(&p);
                    if set.is_empty() {
                        self.used_by.remove(&q);
                    }
                }
            }
        }
        self.external.remove(&p);
    }

    fn link(&mut self, p: Pos) {
        let Some(Cell { content: Content::Formula(Ok(e)), .. }) = self.cells.get(&p) else { return };
        let mut ranges = Vec::new();
        e.refs(&mut ranges);
        let external = e.external();
        let reads: BTreeSet<Pos> = ranges.iter().flat_map(|r| r.cells()).collect();
        for q in &reads {
            self.used_by.entry(*q).or_default().insert(p);
        }
        self.uses.insert(p, reads.into_iter().collect());
        if external {
            self.external.insert(p);
        }
    }

    /// Put typed text in a cell, without recalculating (see [`Sheet::recalc_from`]).
    fn put(&mut self, p: Pos, src: &str) {
        self.unlink(p);
        match content_of(src) {
            None => {
                self.cells.remove(&p);
            }
            Some((src, content)) => {
                let value = match &content {
                    Content::Num(x) => Value::Num(*x),
                    Content::Text(s) => Value::Text(s.clone()),
                    Content::Formula(Ok(_)) => Value::Empty,
                    Content::Formula(Err(_)) => Value::Err(CellErr::Syntax),
                };
                self.cells.insert(p, Cell { src, content, value });
                self.link(p);
            }
        }
    }

    /// Type `src` into `p` (empty: clear it) and work out what depends on it.
    pub fn set(&mut self, p: Pos, src: &str, sys: &System) {
        self.put(p, src);
        self.recalc_from([p], sys);
    }

    /// Several cells at once, worked out once.
    pub fn set_many(&mut self, items: &[(Pos, String)], sys: &System) {
        for (p, src) in items {
            self.put(*p, src);
        }
        self.recalc_from(items.iter().map(|(p, _)| *p), sys);
    }

    pub fn clear(&mut self, r: Range, sys: &System) {
        let items: Vec<(Pos, String)> =
            self.cells.keys().filter(|p| r.contains(**p)).map(|p| (*p, String::new())).collect();
        self.set_many(&items, sys);
    }

    /// Work out `roots` and everything that depends on them, in order; what is left on (or
    /// after) a cycle is #CYCLE!.
    pub fn recalc_from(&mut self, roots: impl IntoIterator<Item = Pos>, sys: &System) {
        let mut dirty = BTreeSet::new();
        let mut stack: Vec<Pos> = roots.into_iter().collect();
        while let Some(p) = stack.pop() {
            if dirty.insert(p) {
                if let Some(next) = self.used_by.get(&p) {
                    stack.extend(next.iter().copied());
                }
            }
        }
        let mut waiting: BTreeMap<Pos, usize> = BTreeMap::new();
        let mut ready = Vec::new();
        for &p in &dirty {
            let n = self.uses.get(&p).map_or(0, |u| u.iter().filter(|q| dirty.contains(q)).count());
            if n == 0 {
                ready.push(p);
            } else {
                waiting.insert(p, n);
            }
        }
        while let Some(p) = ready.pop() {
            self.evaluate(p, sys);
            let Some(next) = self.used_by.get(&p) else { continue };
            for d in next {
                if let Some(n) = waiting.get_mut(d) {
                    *n -= 1;
                    if *n == 0 {
                        waiting.remove(d);
                        ready.push(*d);
                    }
                }
            }
        }
        for p in waiting.keys() {
            if let Some(c) = self.cells.get_mut(p) {
                c.value = Value::Err(CellErr::Cycle);
            }
        }
    }

    fn evaluate(&mut self, p: Pos, sys: &System) {
        let v = match self.cells.get(&p) {
            Some(Cell { content: Content::Formula(Ok(e)), .. }) => formula::eval(e, &SheetEnv { sheet: self, sys }),
            _ => return,
        };
        if let Some(c) = self.cells.get_mut(&p) {
            c.value = v;
        }
    }

    /// Work everything out again (after loading, a change of angle mode...).
    pub fn recalc_all(&mut self, sys: &System) {
        let all: Vec<Pos> = self.cells.keys().copied().collect();
        self.recalc_from(all, sys);
    }

    /// The formulas that read Home variables, lists or matrices, worked out again.
    pub fn recalc_external(&mut self, sys: &System) {
        if self.external.is_empty() {
            return;
        }
        let ext: Vec<Pos> = self.external.iter().copied().collect();
        self.recalc_from(ext, sys);
    }

    /// Cells read by the formula in `p` (for the help line).
    pub fn reads(&self, p: Pos) -> usize {
        self.uses.get(&p).map_or(0, Vec::len)
    }

    // ---- moving cells ----

    /// Every cell moved as `shift` says (rows or columns inserted or deleted), formulas
    /// rewritten to follow.
    fn restructure(&mut self, shift: Shift, sys: &System) {
        let map = |p: Pos| -> Option<Pos> {
            let r = formula::Ref { pos: p, abs_row: true, abs_col: true };
            shift.apply(r).map(|r| r.pos)
        };
        let old = core::mem::take(&mut self.cells);
        self.uses.clear();
        self.used_by.clear();
        self.external.clear();
        let mut moved = Vec::new();
        for (p, c) in old {
            let Some(q) = map(p) else { continue };
            let src = match c.src.strip_prefix('=') {
                Some(body) => format!("={}", formula::rewrite(body, shift)),
                None => c.src,
            };
            moved.push((q, src));
        }
        let formats = core::mem::take(&mut self.formats);
        self.formats = formats.into_iter().filter_map(|(p, f)| Some((map(p)?, f))).collect();
        for (q, src) in &moved {
            self.put(*q, src);
        }
        self.recalc_all(sys);
    }

    pub fn insert_rows(&mut self, at: usize, n: usize, sys: &System) {
        self.restructure(Shift::InsertRows(at, n), sys);
    }

    pub fn delete_rows(&mut self, at: usize, n: usize, sys: &System) {
        self.restructure(Shift::DeleteRows(at, n), sys);
    }

    pub fn insert_cols(&mut self, at: usize, n: usize, sys: &System) {
        self.restructure(Shift::InsertCols(at, n), sys);
        let n = n.min(MAX_COLS - at);
        self.widths[at..].rotate_right(n);
        self.widths[at..at + n].fill(DEFAULT_WIDTH);
    }

    pub fn delete_cols(&mut self, at: usize, n: usize, sys: &System) {
        self.restructure(Shift::DeleteCols(at, n), sys);
        let n = n.min(MAX_COLS - at);
        self.widths[at..].rotate_left(n);
        self.widths[MAX_COLS - n..].fill(DEFAULT_WIDTH);
    }

    /// What `p` holds, as it would be typed at `to` (a formula's references moved along).
    fn src_at(&self, src: &str, from: Pos, to: Pos) -> String {
        match src.strip_prefix('=') {
            Some(body) => {
                let shift = Shift::Offset(to.row as isize - from.row as isize, to.col as isize - from.col as isize);
                format!("={}", formula::rewrite(body, shift))
            }
            None => src.into(),
        }
    }

    pub fn copy(&self, r: Range, cut: bool) -> Clip {
        let mut items = Vec::new();
        for p in r.cells() {
            let f = self.format(p);
            if let Some(c) = self.cells.get(&p) {
                items.push((p.row - r.start.row, p.col - r.start.col, c.src.clone(), f));
            } else if f != Format::Auto {
                items.push((p.row - r.start.row, p.col - r.start.col, String::new(), f));
            }
        }
        Clip { origin: r.start, rows: r.rows(), cols: r.cols(), items, cut }
    }

    /// Paste `clip` with its top-left cell at `at`; what falls off the sheet is left out.
    /// Returns the cells pasted over.
    pub fn paste(&mut self, clip: &Clip, at: Pos, sys: &System) -> Range {
        let end = Pos::new((at.row + clip.rows - 1).min(MAX_ROWS - 1), (at.col + clip.cols - 1).min(MAX_COLS - 1));
        let target = Range::new(at, end);
        let mut items: Vec<(Pos, String)> = target.cells().map(|p| (p, String::new())).collect();
        for p in target.cells() {
            self.formats.remove(&p);
        }
        for (dr, dc, src, f) in &clip.items {
            let to = Pos::new(at.row + dr, at.col + dc);
            if !target.contains(to) {
                continue;
            }
            let from = Pos::new(clip.origin.row + dr, clip.origin.col + dc);
            let src = if clip.cut { src.clone() } else { self.src_at(src, from, to) };
            if let Some(slot) = items.iter_mut().find(|(p, _)| *p == to) {
                slot.1 = src;
            }
            if *f != Format::Auto {
                self.formats.insert(to, *f);
            }
        }
        self.set_many(&items, sys);
        target
    }

    /// Paste `clip` over the selection `sel`: tiled over it when its size is a multiple of the
    /// clip's (one cell copied fills every cell; formulas move their references for each cell,
    /// `$` parts stay), else once at its top-left cell as [`Sheet::paste`]. A cut is always
    /// pasted once (it moves). Worked out once. Returns the cells pasted over.
    pub fn paste_over(&mut self, clip: &Clip, sel: Range, sys: &System) -> Range {
        if clip.cut || !tiles(sel, clip.rows, clip.cols) {
            return self.paste(clip, sel.start, sys);
        }
        let mut items = Vec::new();
        for to in sel.cells() {
            let (dr, dc) = ((to.row - sel.start.row) % clip.rows, (to.col - sel.start.col) % clip.cols);
            let from = Pos::new(clip.origin.row + dr, clip.origin.col + dc);
            let item = clip.items.iter().find(|(r, c, _, _)| (*r, *c) == (dr, dc));
            let src = item.map_or(String::new(), |(_, _, src, _)| self.src_at(src, from, to));
            match item.map(|i| i.3).filter(|f| *f != Format::Auto) {
                Some(f) => self.formats.insert(to, f),
                None => self.formats.remove(&to),
            };
            items.push((to, src));
        }
        self.set_many(&items, sys);
        sel
    }

    /// Fill down: the first row of `r` copied into the rows under it (one row selected: the
    /// row above it copied into it).
    pub fn fill_down(&mut self, r: Range, sys: &System) {
        let (src_row, rows) = match (r.rows(), r.start.row) {
            (1, 0) => return,
            (1, top) => (top - 1, r.start.row..=r.end.row),
            _ => (r.start.row, r.start.row + 1..=r.end.row),
        };
        let mut items = Vec::new();
        for c in r.start.col..=r.end.col {
            let from = Pos::new(src_row, c);
            let src = String::from(self.src(from));
            for row in rows.clone() {
                let to = Pos::new(row, c);
                items.push((to, self.src_at(&src, from, to)));
                self.copy_format(from, to);
            }
        }
        self.set_many(&items, sys);
    }

    /// Fill right: the first column of `r` copied into the columns right of it.
    pub fn fill_right(&mut self, r: Range, sys: &System) {
        let (src_col, cols) = match (r.cols(), r.start.col) {
            (1, 0) => return,
            (1, left) => (left - 1, r.start.col..=r.end.col),
            _ => (r.start.col, r.start.col + 1..=r.end.col),
        };
        let mut items = Vec::new();
        for row in r.start.row..=r.end.row {
            let from = Pos::new(row, src_col);
            let src = String::from(self.src(from));
            for c in cols.clone() {
                let to = Pos::new(row, c);
                items.push((to, self.src_at(&src, from, to)));
                self.copy_format(from, to);
            }
        }
        self.set_many(&items, sys);
    }

    fn copy_format(&mut self, from: Pos, to: Pos) {
        match self.formats.get(&from).copied() {
            Some(f) => self.formats.insert(to, f),
            None => self.formats.remove(&to),
        };
    }

    pub fn set_format(&mut self, r: Range, f: Format) {
        for p in r.cells() {
            if f == Format::Auto {
                self.formats.remove(&p);
            } else {
                self.formats.insert(p, f);
            }
        }
    }

    // ---- text in and out (the clipboard, CSV) ----

    /// The values of `r` as text: tab between cells, a line per row (what a clipboard holds).
    pub fn tsv(&self, r: Range, sys: &System) -> String {
        self.table(r, sys, '\t')
    }

    fn table(&self, r: Range, sys: &System, sep: char) -> String {
        let mut out = String::new();
        for row in r.start.row..=r.end.row {
            for c in r.start.col..=r.end.col {
                if c > r.start.col {
                    out.push(sep);
                }
                let p = Pos::new(row, c);
                let v = match self.value(p) {
                    // Full precision, so the numbers read back the same.
                    Value::Num(x) => prisme_sdk::ui::data::number_giac(x),
                    _ => self.shown(p, sys),
                };
                if sep == ',' && (v.contains(',') || v.contains('"')) {
                    out.push('"');
                    out.push_str(&v.replace('"', "\"\""));
                    out.push('"');
                } else {
                    out.push_str(&v);
                }
            }
            out.push('\n');
        }
        out
    }

    /// Text typed in from `at`: a cell per tab (or comma when there is no tab), a row per
    /// line, each worked out as if typed. Returns the cells filled.
    pub fn paste_text(&mut self, text: &str, at: Pos, sys: &System) -> Range {
        let grid = text_grid(text);
        let mut items = Vec::new();
        let (rows, mut cols) = (grid.len(), 0);
        for (i, line) in grid.iter().enumerate() {
            for (j, field) in line.iter().enumerate() {
                let p = Pos::new(at.row + i, at.col + j);
                if p.row < MAX_ROWS && p.col < MAX_COLS {
                    items.push((p, field.clone()));
                    cols = cols.max(j + 1);
                }
            }
        }
        self.set_many(&items, sys);
        let end = Pos::new((at.row + rows.max(1) - 1).min(MAX_ROWS - 1), (at.col + cols.max(1) - 1).min(MAX_COLS - 1));
        Range::new(at, end)
    }

    /// Text typed over the selection `sel`: tiled over it when it is a multiple of the text's
    /// rows and cells (one value fills every cell, the same in each), else typed in once from
    /// its top-left cell as [`Sheet::paste_text`]. Worked out once. Returns the cells filled.
    pub fn paste_text_over(&mut self, text: &str, sel: Range, sys: &System) -> Range {
        let grid = text_grid(text);
        let rows = grid.len();
        let cols = grid.iter().map(Vec::len).max().unwrap_or(0);
        if rows == 0 || cols == 0 || !tiles(sel, rows, cols) {
            return self.paste_text(text, sel.start, sys);
        }
        let items: Vec<(Pos, String)> = sel
            .cells()
            .map(|p| {
                let (i, j) = ((p.row - sel.start.row) % rows, (p.col - sel.start.col) % cols);
                (p, grid[i].get(j).cloned().unwrap_or_default())
            })
            .collect();
        self.set_many(&items, sys);
        sel
    }

    /// The sheet's values as CSV, from A1 to its last filled cell.
    pub fn csv(&self, sys: &System) -> String {
        match self.extent() {
            Some(end) => self.table(Range::new(Pos::new(0, 0), end), sys, ','),
            None => String::new(),
        }
    }

    // ---- lists and matrices ----

    /// The numbers of `r`, row by row; the first cell that is not a number is an error.
    pub fn numbers(&self, r: Range) -> Result<Vec<f64>, String> {
        r.cells()
            .map(|p| match self.value(p) {
                Value::Num(x) => Ok(x),
                Value::Empty => Err(format!("{} is empty", p.name())),
                _ => Err(format!("{} is not a number", p.name())),
            })
            .collect()
    }

    /// The numbers of `r`, row by row, leaving out what is not a number (texts, headings).
    pub fn numbers_lenient(&self, r: Range) -> Vec<f64> {
        r.cells().filter_map(|p| self.value(p).number()).collect()
    }

    pub fn matrix(&self, r: Range) -> Result<Matrix, String> {
        let cells = self.numbers(r)?;
        Ok(Matrix { rows: r.rows(), cols: r.cols(), cells })
    }

    /// Write `values` down from `at` (a list), or a matrix's rows from `at`.
    pub fn put_numbers(&mut self, at: Pos, rows: usize, cols: usize, values: &[f64], sys: &System) -> Range {
        let mut items = Vec::new();
        for (i, v) in values.iter().enumerate() {
            let p = Pos::new(at.row + i / cols.max(1), at.col + i % cols.max(1));
            if p.row < MAX_ROWS && p.col < MAX_COLS {
                items.push((p, prisme_sdk::ui::data::number_giac(*v)));
            }
        }
        self.set_many(&items, sys);
        let end = Pos::new((at.row + rows.max(1) - 1).min(MAX_ROWS - 1), (at.col + cols.max(1) - 1).min(MAX_COLS - 1));
        Range::new(at, end)
    }

    // ---- the file ----

    /// The sheet as text: what each cell holds as typed, the formats and the widths.
    pub fn to_text(&self) -> String {
        let mut out = String::from("pr1sme-sheet 1\n");
        for (c, w) in self.widths.iter().enumerate() {
            if *w != DEFAULT_WIDTH {
                out.push_str(&format!("w {} {w}\n", col_name(c)));
            }
        }
        for (p, f) in &self.formats {
            out.push_str(&format!("f {} {}\n", p.name(), f.code()));
        }
        for (p, c) in &self.cells {
            out.push_str(&format!("c {} {}\n", p.name(), c.src));
        }
        out
    }

    /// A sheet read back from [`Sheet::to_text`]; lines it does not understand are skipped.
    pub fn from_text(text: &str, sys: &System) -> Sheet {
        let mut s = Sheet::new();
        for line in text.lines() {
            let mut parts = line.splitn(3, ' ');
            let (kind, at, rest) = (parts.next(), parts.next(), parts.next().unwrap_or(""));
            match (kind, at) {
                (Some("w"), Some(col)) => {
                    if let (Some(c), Ok(w)) = (parse_col(col), rest.trim().parse::<u8>()) {
                        if c < MAX_COLS {
                            s.widths[c] = w.clamp(WIDTHS[0], WIDTHS[WIDTHS.len() - 1]);
                        }
                    }
                }
                (Some("f"), Some(cell)) => {
                    if let (Some(p), Some(f)) = (Pos::parse(cell), Format::parse(rest.trim())) {
                        s.formats.insert(p, f);
                    }
                }
                (Some("c"), Some(cell)) => {
                    if let Some(p) = Pos::parse(cell) {
                        s.put(p, rest);
                    }
                }
                _ => {}
            }
        }
        s.recalc_all(sys);
        s
    }
}

/// `sel` is a whole number of `rows` x `cols` blocks, more than one cell (pasting over it
/// tiles the block).
fn tiles(sel: Range, rows: usize, cols: usize) -> bool {
    rows > 0 && cols > 0 && !sel.is_cell() && sel.rows() % rows == 0 && sel.cols() % cols == 0
}

/// Clipboard text as rows of fields: a field per tab (or comma when there is no tab), a row
/// per line.
fn text_grid(text: &str) -> Vec<Vec<String>> {
    let sep = if text.contains('\t') { '\t' } else { ',' };
    text.lines().map(|line| split_fields(line.trim_end_matches('\r'), sep)).collect()
}

/// Fields of a CSV or TSV line; `"a,b"` keeps its comma, `""` is a quote.
fn split_fields(line: &str, sep: char) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quoted = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                cur.push('"');
                chars.next();
            }
            '"' if sep == ',' && (quoted || cur.is_empty()) => quoted = !quoted,
            c if c == sep && !quoted => out.push(core::mem::take(&mut cur)),
            c => cur.push(c),
        }
    }
    out.push(cur);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(s: &str) -> Pos {
        Pos::parse(s).unwrap()
    }

    fn r(s: &str) -> Range {
        Range::parse(s).unwrap()
    }

    fn num(s: &Sheet, at: &str) -> f64 {
        match s.value(p(at)) {
            Value::Num(x) => x,
            v => panic!("{at}: {v:?}"),
        }
    }

    #[test]
    fn values_formulas_and_texts() {
        let sys = System::default();
        let mut s = Sheet::new();
        s.set(p("A1"), "12.5", &sys);
        s.set(p("A2"), "Mass", &sys);
        s.set(p("A3"), "2pi", &sys);
        s.set(p("A4"), "=A1*2", &sys);
        s.set(p("A5"), "\"42", &sys);
        assert_eq!(s.value(p("A2")), Value::Text("Mass".into()));
        assert_eq!(s.src(p("A3")), "=2pi", "a calculation becomes a formula");
        assert_eq!(num(&s, "A4"), 25.0);
        assert_eq!(s.value(p("A5")), Value::Text("42".into()), "a quote makes a text");
        s.set(p("A6"), "=1+", &sys);
        assert_eq!(s.value(p("A6")), Value::Err(CellErr::Syntax));
        assert_eq!(s.cell(p("A6")).unwrap().syntax_error(), Some(3));
        s.set(p("A1"), "", &sys);
        assert!(s.cell(p("A1")).is_none());
        assert_eq!(num(&s, "A4"), 0.0, "an empty cell is 0");
    }

    #[test]
    fn changes_flow_to_what_depends_on_them() {
        let sys = System::default();
        let mut s = Sheet::new();
        s.set(p("A1"), "1", &sys);
        s.set(p("B1"), "=A1+1", &sys);
        s.set(p("C1"), "=B1*10", &sys);
        s.set(p("D1"), "=SUM(A1:C1)", &sys);
        assert_eq!(num(&s, "D1"), 1.0 + 2.0 + 20.0);
        s.set(p("A1"), "5", &sys);
        assert_eq!((num(&s, "B1"), num(&s, "C1"), num(&s, "D1")), (6.0, 60.0, 71.0));
        // A cell filled later inside a range is read too.
        s.set(p("E1"), "=SUM(F1:F5)", &sys);
        s.set(p("F3"), "7", &sys);
        assert_eq!(num(&s, "E1"), 7.0);
        assert_eq!(s.reads(p("E1")), 5);
    }

    #[test]
    fn cycles_show_and_go_away() {
        let sys = System::default();
        let mut s = Sheet::new();
        s.set(p("A1"), "=A1+1", &sys);
        assert_eq!(s.value(p("A1")), Value::Err(CellErr::Cycle));
        s.set(p("B1"), "=C1", &sys);
        s.set(p("C1"), "=B1", &sys);
        s.set(p("D1"), "=C1*2", &sys);
        assert_eq!(s.value(p("B1")), Value::Err(CellErr::Cycle));
        assert_eq!(s.value(p("C1")), Value::Err(CellErr::Cycle));
        assert_eq!(s.value(p("D1")), Value::Err(CellErr::Cycle), "it reads a cycle");
        s.set(p("C1"), "4", &sys);
        assert_eq!((num(&s, "B1"), num(&s, "D1")), (4.0, 8.0), "broken: worked out again");
        s.set(p("A1"), "=SUM(A1:A3)", &sys);
        assert_eq!(s.value(p("A1")), Value::Err(CellErr::Cycle), "a range holding itself");
    }

    #[test]
    fn a_long_chain_has_no_recursion() {
        let sys = System::default();
        let mut s = Sheet::new();
        s.set(p("A1"), "1", &sys);
        let items: Vec<(Pos, String)> = (1..MAX_ROWS).map(|i| (Pos::new(i, 0), format!("=A{i}+1"))).collect();
        s.set_many(&items, &sys);
        assert_eq!(num(&s, "A999"), 999.0);
        s.set(p("A1"), "2", &sys);
        assert_eq!(num(&s, "A999"), 1000.0);
    }

    #[test]
    fn rows_and_columns_move_with_their_references() {
        let sys = System::default();
        let mut s = Sheet::new();
        for (i, v) in ["1", "2", "3"].iter().enumerate() {
            s.set(Pos::new(i, 0), v, &sys);
        }
        s.set(p("B1"), "=SUM(A1:A3)", &sys);
        s.set(p("B2"), "=A3*2", &sys);
        s.set_format(r("A3"), Format::Fixed(2));
        s.insert_rows(1, 1, &sys);
        assert_eq!(s.src(p("B1")), "=SUM(A1:A4)");
        assert_eq!(s.src(p("B3")), "=A4*2");
        assert_eq!(s.format(p("A4")), Format::Fixed(2), "formats move too");
        assert_eq!(num(&s, "B1"), 6.0);
        s.delete_rows(3, 1, &sys);
        assert_eq!(s.src(p("B1")), "=SUM(A1:A3)");
        assert_eq!(s.src(p("B3")), "=#REF!*2");
        assert_eq!(s.value(p("B3")), Value::Err(CellErr::Ref));
        s.insert_cols(0, 1, &sys);
        assert_eq!(s.src(p("C1")), "=SUM(B1:B3)");
        s.step_width(2, true);
        s.delete_cols(0, 1, &sys);
        assert_eq!(s.src(p("B1")), "=SUM(A1:A3)");
        assert_eq!(s.width(1), WIDTHS[4] as i32, "widths move with their column");
        assert_eq!(num(&s, "B1"), 3.0);
    }

    #[test]
    fn fill_copy_and_paste() {
        let sys = System::default();
        let mut s = Sheet::new();
        s.set(p("A1"), "1", &sys);
        s.set(p("A2"), "=A1+1", &sys);
        s.fill_down(r("A2:A5"), &sys);
        assert_eq!(s.src(p("A5")), "=A4+1");
        assert_eq!(num(&s, "A5"), 5.0);
        s.set(p("B1"), "=$A$1*A1", &sys);
        s.fill_down(r("B1:B3"), &sys);
        assert_eq!(s.src(p("B3")), "=$A$1*A3");
        s.fill_right(r("B3:C3"), &sys);
        assert_eq!(s.src(p("C3")), "=$A$1*B3");
        // One cell: from the one above.
        s.fill_down(r("B4"), &sys);
        assert_eq!(s.src(p("B4")), "=$A$1*A4");
        let clip = s.copy(r("A1:B2"), false);
        s.paste(&clip, p("D5"), &sys);
        assert_eq!(s.src(p("D6")), "=D5+1");
        assert_eq!(s.src(p("E5")), "=$A$1*D5");
        let cut = s.copy(r("A2"), true);
        s.clear(r("A2"), &sys);
        s.paste(&cut, p("F1"), &sys);
        assert_eq!(s.src(p("F1")), "=A1+1", "a cut formula keeps its references");
        assert_eq!(s.value(p("A3")), Value::Num(1.0), "A3 reads the empty A2");
    }

    #[test]
    fn pasting_over_a_selection_fills_or_tiles_it() {
        let sys = System::default();
        let mut s = Sheet::new();
        for (i, v) in ["1", "2", "3", "4"].iter().enumerate() {
            s.set(Pos::new(i, 0), v, &sys);
        }
        // One value into every cell.
        s.set(p("C1"), "7", &sys);
        s.set_format(r("C1"), Format::Fixed(1));
        let one = s.copy(r("C1"), false);
        assert_eq!(s.paste_over(&one, r("D1:E2"), &sys), r("D1:E2"));
        assert!(r("D1:E2").cells().all(|q| num(&s, &q.name()) == 7.0));
        assert_eq!(s.format(p("E2")), Format::Fixed(1), "the format too");
        // A relative formula moves its references for each cell; `$` parts stay.
        s.set(p("B1"), "=A1*$A$4", &sys);
        let f = s.copy(r("B1"), false);
        s.paste_over(&f, r("B2:B4"), &sys);
        assert_eq!(s.src(p("B3")), "=A3*$A$4");
        assert_eq!(num(&s, "B4"), 16.0);
        // A block tiles a selection that is a multiple of it...
        let block = s.copy(r("A1:A2"), false);
        s.paste_over(&block, r("F1:G4"), &sys);
        let col: Vec<f64> = ["F1", "F2", "F3", "F4", "G3"].iter().map(|c| num(&s, c)).collect();
        assert_eq!(col, [1.0, 2.0, 1.0, 2.0, 1.0]);
        // ...else it goes once at the top-left.
        assert_eq!(s.paste_over(&block, r("H1:H3"), &sys), r("H1:H2"));
        assert_eq!(s.src(p("H3")), "");
        // A cut moves, once.
        let cut = s.copy(r("C1"), true);
        s.clear(r("C1"), &sys);
        assert_eq!(s.paste_over(&cut, r("I1:I3"), &sys), r("I1"));
        assert_eq!(s.src(p("I2")), "");
        // Text: the same in every cell (no references moved), or tiled.
        s.paste_text_over("=A1+1", r("J1:J3"), &sys);
        assert_eq!(s.src(p("J3")), "=A1+1");
        s.paste_text_over("6*7\n", r("K1:K2"), &sys);
        assert_eq!(num(&s, "K2"), 42.0);
        s.paste_text_over("1\t2\n", r("L1:O1"), &sys);
        assert_eq!((num(&s, "N1"), num(&s, "O1")), (1.0, 2.0));
        assert_eq!(s.paste_text_over("1\t2\t3", r("L2:M2"), &sys), r("L2:N2"), "not a multiple");
    }

    #[test]
    fn text_csv_and_numbers() {
        let mut sys = System::default();
        let mut s = Sheet::new();
        let got = s.paste_text("x\ty\n1\t2\n3\t=A3*2\n", p("A1"), &sys);
        assert_eq!(got, r("A1:B3"));
        assert_eq!(s.value(p("B3")), Value::Num(6.0));
        assert_eq!(s.tsv(r("A2:B3"), &sys), "1\t2\n3\t6\n");
        s.set(p("C1"), "a,b", &sys);
        assert_eq!(s.csv(&sys), "x,y,\"a,b\"\n1,2,\n3,6,\n");
        s.paste_text("\"1,5\",2\n", p("A5"), &sys);
        assert_eq!(s.value(p("A5")), Value::Text("1,5".into()));
        assert_eq!(s.numbers(r("A2:A3")), Ok(vec![1.0, 3.0]));
        assert!(s.numbers(r("A1:A2")).unwrap_err().contains("A1"));
        assert_eq!(s.numbers_lenient(r("B1:B3")), vec![2.0, 6.0]);
        let m = s.matrix(r("A2:B3")).unwrap();
        assert_eq!(m, Matrix::from_rows(&[&[1.0, 2.0], &[3.0, 6.0]]));
        s.put_numbers(p("D1"), 2, 2, &m.cells, &sys);
        assert_eq!(s.value(p("E2")), Value::Num(6.0));
        // Formulas read the shared lists, matrices and Home variables.
        s.set(p("F1"), "=L1(2)+M1(1,2)+B", &sys);
        assert_eq!(s.value(p("F1")), Value::Err(CellErr::NA));
        sys.lists[1] = vec![1.0, 10.0];
        sys.matrices[1] = m;
        sys.vars[1] = Some(100.0);
        s.recalc_external(&sys);
        assert_eq!(s.value(p("F1")), Value::Num(112.0));
    }

    #[test]
    fn the_file_keeps_everything() {
        let sys = System::default();
        let mut s = Sheet::new();
        s.set(p("A1"), "3", &sys);
        s.set(p("B2"), "=A1^2", &sys);
        s.set(p("C3"), "Total: x y", &sys);
        s.set_format(r("B2"), Format::Percent(1));
        s.step_width(2, false);
        let text = s.to_text();
        let back = Sheet::from_text(&text, &sys);
        assert_eq!(back.to_text(), text);
        assert_eq!(back.value(p("B2")), Value::Num(9.0));
        assert_eq!(back.shown(p("B2"), &sys), "900.0%");
        assert_eq!(back.src(p("C3")), "Total: x y");
        assert_eq!(back.width(2), WIDTHS[2] as i32);
        assert!(Sheet::from_text("junk\nc ZZ9 1\n", &sys).is_empty());
    }

    #[test]
    fn formats_show_numbers() {
        let sys = System::default();
        let v = Value::Num(0.125);
        assert_eq!(show(&Value::Num(0.126), Format::Fixed(2), &sys), "0.13");
        assert_eq!(show(&v, Format::Percent(1), &sys), "12.5%");
        assert!(show(&v, Format::Sci(2), &sys).starts_with("1.25"));
        assert_eq!(show(&Value::Err(CellErr::Div0), Format::Auto, &sys), "#DIV/0!");
        for f in [Format::Auto, Format::Fixed(3), Format::Sci(1), Format::Percent(0)] {
            assert_eq!(Format::parse(&f.code()), Some(f));
        }
    }
}
