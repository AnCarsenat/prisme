//! Cells, ranges and the selection: `B3`, `A1:C5`, column letters.

use prisme_sdk::prelude::*;

/// Columns of a sheet: A to Z.
pub const MAX_COLS: usize = 26;
/// Rows of a sheet: 1 to 999.
pub const MAX_ROWS: usize = 999;

/// A cell's place, from 0: row 0 column 0 is `A1`. Ordered row by row.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Pos {
    pub row: usize,
    pub col: usize,
}

impl Pos {
    pub const fn new(row: usize, col: usize) -> Self {
        Pos { row, col }
    }

    /// `B3`.
    pub fn name(self) -> String {
        format!("{}{}", col_name(self.col), self.row + 1)
    }

    /// `b3`, `B3`, `AA10` (case does not matter). `None` past the sheet's edges.
    pub fn parse(s: &str) -> Option<Pos> {
        let s = s.trim();
        let split = s.find(|c: char| c.is_ascii_digit())?;
        let col = parse_col(&s[..split])?;
        let digits = &s[split..];
        if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) || digits.starts_with('0') {
            return None;
        }
        let row: usize = digits.parse().ok()?;
        ((1..=MAX_ROWS).contains(&row) && col < MAX_COLS).then(|| Pos::new(row - 1, col))
    }

    /// Moved by (dr, dc), kept on the sheet.
    pub fn moved(self, dr: isize, dc: isize) -> Pos {
        let r = (self.row as isize + dr).clamp(0, MAX_ROWS as isize - 1);
        let c = (self.col as isize + dc).clamp(0, MAX_COLS as isize - 1);
        Pos::new(r as usize, c as usize)
    }
}

/// `A`, `B`... `Z`, `AA`.
pub fn col_name(c: usize) -> String {
    let mut out = Vec::new();
    let mut n = c + 1;
    while n > 0 {
        let d = (n - 1) % 26;
        out.push(b'A' + d as u8);
        n = (n - 1) / 26;
    }
    out.reverse();
    String::from_utf8(out).unwrap_or_default()
}

/// The column of `A`, `b`, `AA`; `None` for anything else.
pub fn parse_col(s: &str) -> Option<usize> {
    if s.is_empty() || s.len() > 2 || !s.bytes().all(|b| b.is_ascii_alphabetic()) {
        return None;
    }
    let mut n = 0usize;
    for b in s.bytes() {
        n = n * 26 + (b.to_ascii_uppercase() - b'A') as usize + 1;
    }
    Some(n - 1)
}

/// A rectangle of cells, corners included; `start` is the top-left one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Range {
    pub start: Pos,
    pub end: Pos,
}

impl Range {
    /// The rectangle with corners `a` and `b`, in any order.
    pub fn new(a: Pos, b: Pos) -> Self {
        Range { start: Pos::new(a.row.min(b.row), a.col.min(b.col)), end: Pos::new(a.row.max(b.row), a.col.max(b.col)) }
    }

    pub fn cell(p: Pos) -> Self {
        Range { start: p, end: p }
    }

    pub fn rows(&self) -> usize {
        self.end.row - self.start.row + 1
    }

    pub fn cols(&self) -> usize {
        self.end.col - self.start.col + 1
    }

    /// How many cells (never 0).
    pub fn count(&self) -> usize {
        self.rows() * self.cols()
    }

    pub fn is_cell(&self) -> bool {
        self.start == self.end
    }

    pub fn contains(&self, p: Pos) -> bool {
        (self.start.row..=self.end.row).contains(&p.row) && (self.start.col..=self.end.col).contains(&p.col)
    }

    /// The cells, row by row.
    pub fn cells(&self) -> impl Iterator<Item = Pos> {
        let (s, e) = (self.start, self.end);
        (s.row..=e.row).flat_map(move |r| (s.col..=e.col).map(move |c| Pos::new(r, c)))
    }

    /// `A1:C5`, or `B2` for one cell.
    pub fn name(&self) -> String {
        if self.is_cell() {
            self.start.name()
        } else {
            format!("{}:{}", self.start.name(), self.end.name())
        }
    }

    /// `A1:C5` or `B2`.
    pub fn parse(s: &str) -> Option<Range> {
        match s.split_once(':') {
            Some((a, b)) => Some(Range::new(Pos::parse(a)?, Pos::parse(b)?)),
            None => Pos::parse(s).map(Range::cell),
        }
    }
}

/// What is selected: the cells between where Shift+arrows started (`anchor`) and the cursor.
/// One cell when they are the same. Cut, copy and paste work on [`Selection::range`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Selection {
    pub anchor: Pos,
    pub cursor: Pos,
}

impl Selection {
    pub fn at(p: Pos) -> Self {
        Selection { anchor: p, cursor: p }
    }

    pub fn range(&self) -> Range {
        Range::new(self.anchor, self.cursor)
    }

    /// More than one cell selected.
    pub fn is_range(&self) -> bool {
        self.anchor != self.cursor
    }

    /// Move the cursor; the selection shrinks back to it.
    pub fn go(&mut self, p: Pos) {
        *self = Selection::at(p);
    }

    /// Move the cursor, keeping the anchor: the selection grows or shrinks (Shift+arrows).
    pub fn extend(&mut self, p: Pos) {
        self.cursor = p;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_parsing() {
        assert_eq!(col_name(0), "A");
        assert_eq!(col_name(25), "Z");
        assert_eq!(col_name(26), "AA");
        assert_eq!(parse_col("aa"), Some(26));
        assert_eq!(Pos::parse("b3"), Some(Pos::new(2, 1)));
        assert_eq!(Pos::new(9, 25).name(), "Z10");
        assert_eq!(Pos::parse("A0"), None);
        assert_eq!(Pos::parse("A01"), None);
        assert_eq!(Pos::parse("A1000"), None, "past the last row");
        assert_eq!(Pos::parse("AA1"), None, "past the last column");
        assert_eq!(Pos::parse("1A"), None);
        let r = Range::parse("C5:A1").unwrap();
        assert_eq!(r.name(), "A1:C5");
        assert_eq!((r.rows(), r.cols(), r.count()), (5, 3, 15));
        assert!(r.contains(Pos::new(4, 2)) && !r.contains(Pos::new(5, 0)));
        assert_eq!(r.cells().nth(3), Some(Pos::new(1, 0)), "row by row");
    }

    #[test]
    fn a_selection_grows_from_its_anchor() {
        let mut s = Selection::at(Pos::new(1, 1));
        s.extend(Pos::new(0, 3));
        assert!(s.is_range());
        assert_eq!(s.range().name(), "B1:D2");
        s.go(Pos::new(5, 5));
        assert_eq!(s.range().name(), "F6");
        assert_eq!(Pos::new(0, 0).moved(-1, 30), Pos::new(0, 25));
    }
}
