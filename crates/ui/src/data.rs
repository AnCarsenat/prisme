//! Matrices M0..M9 and lists L0..L9, as on HP OS: data every app shares, kept in [`System`]
//! next to the Home variables. The Matrices app edits them; the CAS reads `M1` and `L2` as their
//! values ([`cas_text`]); Calc works out a few numbers from them ([`numeric_text`]).
//!
//! [`System`]: crate::System

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

/// How many of each: M0..M9, L0..L9.
pub const COUNT: usize = 10;

/// A matrix of real numbers, row by row. 0×0 is empty.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Matrix {
    pub rows: usize,
    pub cols: usize,
    /// `rows * cols` values, row by row.
    pub cells: Vec<f64>,
}

impl Matrix {
    pub fn new(rows: usize, cols: usize) -> Self {
        Matrix { rows, cols, cells: alloc::vec![0.0; rows * cols] }
    }

    /// From rows of equal length (tests, presets).
    pub fn from_rows(rows: &[&[f64]]) -> Self {
        let cols = rows.first().map_or(0, |r| r.len());
        Matrix { rows: rows.len(), cols, cells: rows.iter().flat_map(|r| r.iter().copied()).collect() }
    }

    pub fn is_empty(&self) -> bool {
        self.rows == 0 || self.cols == 0
    }

    pub fn get(&self, r: usize, c: usize) -> Option<f64> {
        (r < self.rows && c < self.cols).then(|| self.cells[r * self.cols + c])
    }

    /// Set a cell; the matrix grows to hold it (new cells are 0), as on HP OS.
    pub fn set(&mut self, r: usize, c: usize, v: f64) {
        self.resize((r + 1).max(self.rows), (c + 1).max(self.cols));
        self.cells[r * self.cols + c] = v;
    }

    /// Change the size, keeping what fits; new cells are 0.
    pub fn resize(&mut self, rows: usize, cols: usize) {
        if (rows, cols) == (self.rows, self.cols) {
            return;
        }
        let mut cells = alloc::vec![0.0; rows * cols];
        for r in 0..rows.min(self.rows) {
            for c in 0..cols.min(self.cols) {
                cells[r * cols + c] = self.cells[r * self.cols + c];
            }
        }
        *self = Matrix { rows, cols, cells };
        if self.is_empty() {
            *self = Matrix::default();
        }
    }

    /// A row of zeros before row `r`.
    pub fn insert_row(&mut self, r: usize) {
        if self.is_empty() {
            *self = Matrix::new(1, 1);
            return;
        }
        let (r, cols) = (r.min(self.rows), self.cols);
        self.cells.splice(r * cols..r * cols, alloc::vec![0.0; cols]);
        self.rows += 1;
    }

    pub fn delete_row(&mut self, r: usize) {
        if r < self.rows {
            self.cells.drain(r * self.cols..(r + 1) * self.cols);
            self.rows -= 1;
            if self.rows == 0 {
                *self = Matrix::default();
            }
        }
    }

    /// A column of zeros before column `c`.
    pub fn insert_col(&mut self, c: usize) {
        if self.is_empty() {
            *self = Matrix::new(1, 1);
            return;
        }
        let (c, rows) = (c.min(self.cols), self.rows);
        for r in (0..rows).rev() {
            self.cells.insert(r * self.cols + c, 0.0);
        }
        self.cols += 1;
    }

    pub fn delete_col(&mut self, c: usize) {
        if c < self.cols {
            for r in (0..self.rows).rev() {
                self.cells.remove(r * self.cols + c);
            }
            self.cols -= 1;
            if self.cols == 0 {
                *self = Matrix::default();
            }
        }
    }

    /// "3×3"
    pub fn size(&self) -> String {
        format!("{}×{}", self.rows, self.cols)
    }

    /// The CAS literal: `[[1,2],[3,4]]`.
    pub fn giac(&self) -> String {
        let rows: Vec<String> =
            (0..self.rows).map(|r| list_giac(&self.cells[r * self.cols..(r + 1) * self.cols])).collect();
        format!("[{}]", rows.join(","))
    }

    /// The determinant (square matrices), by Gaussian elimination with partial pivoting.
    pub fn det(&self) -> Option<f64> {
        if self.rows != self.cols || self.is_empty() {
            return None;
        }
        let n = self.rows;
        let mut a = self.cells.clone();
        let mut det = 1.0;
        for k in 0..n {
            let p = (k..n).max_by(|&i, &j| libm::fabs(a[i * n + k]).total_cmp(&libm::fabs(a[j * n + k])))?;
            if a[p * n + k] == 0.0 {
                return Some(0.0);
            }
            if p != k {
                for c in 0..n {
                    a.swap(k * n + c, p * n + c);
                }
                det = -det;
            }
            det *= a[k * n + k];
            for i in k + 1..n {
                let f = a[i * n + k] / a[k * n + k];
                for c in k..n {
                    a[i * n + c] -= f * a[k * n + c];
                }
            }
        }
        Some(det)
    }
}

/// A number as the CAS reads it: `3`, `-0.25`, `1.5e-7`.
pub fn number_giac(v: f64) -> String {
    if v == libm::trunc(v) && libm::fabs(v) < 1e15 {
        format!("{}", v as i64)
    } else if libm::fabs(v) < 1e-4 || libm::fabs(v) >= 1e15 {
        format!("{v:e}")
    } else {
        format!("{v}")
    }
}

/// The CAS literal of a list: `[1,2,3]`.
pub fn list_giac(items: &[f64]) -> String {
    let items: Vec<String> = items.iter().map(|v| number_giac(*v)).collect();
    format!("[{}]", items.join(","))
}

/// "12 items", "1 item"
pub fn list_size(n: usize) -> String {
    if n == 1 {
        "1 item".into()
    } else {
        format!("{n} items")
    }
}

/// Which variable a name is: `M3` → (true, 3), `L0` → (false, 0). Capitals only: `m1` is not.
pub fn parse_name(name: &str) -> Option<(bool, usize)> {
    match name.as_bytes() {
        [k @ (b'M' | b'L'), d @ b'0'..=b'9'] => Some((*k == b'M', (d - b'0') as usize)),
        _ => None,
    }
}

fn is_word(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

/// The whole words of `src` (outside "strings") that are matrix or list names, as
/// (start, end, matrix?, index).
fn names(src: &str) -> Vec<(usize, usize, bool, usize)> {
    let b = src.as_bytes();
    let (mut out, mut i, mut quoted) = (Vec::new(), 0, false);
    while i < b.len() {
        if b[i] == b'"' {
            quoted = !quoted;
            i += 1;
        } else if !quoted && is_word(b[i]) {
            let start = i;
            while i < b.len() && is_word(b[i]) {
                i += 1;
            }
            if let Some((m, k)) = parse_name(&src[start..i]) {
                out.push((start, i, m, k));
            }
        } else {
            i += 1;
        }
    }
    out
}

/// What follows `at`, spaces skipped.
fn after(src: &str, at: usize) -> &str {
    src[at..].trim_start()
}

impl crate::System {
    /// `M3` or `L0`, when it holds something.
    pub fn data_literal(&self, matrix: bool, i: usize) -> Option<String> {
        if matrix {
            let m = self.matrices.get(i)?;
            (!m.is_empty()).then(|| m.giac())
        } else {
            let l = self.lists.get(i)?;
            (!l.is_empty()).then(|| list_giac(l))
        }
    }

    /// The matrices and lists that hold something, for the Vars menus: ("M1  3×3", "M1").
    pub fn data_set(&self) -> Vec<(String, String)> {
        let m = self
            .matrices
            .iter()
            .enumerate()
            .filter(|(_, m)| !m.is_empty())
            .map(|(i, m)| (format!("M{i}  {}", m.size()), format!("M{i}")));
        let l = self
            .lists
            .iter()
            .enumerate()
            .filter(|(_, l)| !l.is_empty())
            .map(|(i, l)| (format!("L{i}  {}", list_size(l.len())), format!("L{i}")));
        m.chain(l).collect()
    }

    /// Clear every matrix and list.
    pub fn clear_data(&mut self) {
        self.matrices = Default::default();
        self.lists = Default::default();
    }
}

/// The CAS input with `M1`, `L2`... replaced by their values (`[[1,2],[3,4]]`, `[1,2,3]`), so
/// the CAS works with them. Only whole capitalised names that hold something are replaced, not
/// inside strings nor before `:=` (an assignment makes a CAS variable of that name): `m1` and
/// `M10` stay CAS names.
pub fn cas_text(src: &str, sys: &crate::System) -> String {
    let mut out = String::with_capacity(src.len());
    let mut last = 0;
    for (start, end, m, k) in names(src) {
        if after(src, end).starts_with(":=") {
            continue;
        }
        if start < last {
            continue; // inside an index already replaced
        }
        if let Some(lit) = sys.data_literal(m, k) {
            out.push_str(&src[last..start]);
            // An item or a cell with whole-number indices, `L2(3)` `M1(1,2)`: its value, as on
            // HP's CAS (Giac's own indexing starts at 0).
            if let Some((v, close)) = item(src, end, m, k, sys) {
                let n = number_giac(v);
                out.push_str(&if v < 0.0 { format!("({n})") } else { n });
                last = close;
                continue;
            }
            out.push_str(&lit);
            last = end;
        }
    }
    out.push_str(&src[last..]);
    out
}

/// `L2(3)` or `M1(1,2)` after `end`, with whole numbers from 1: the value and where the call
/// ends.
fn item(src: &str, end: usize, matrix: bool, k: usize, sys: &crate::System) -> Option<(f64, usize)> {
    if !after(src, end).starts_with('(') {
        return None;
    }
    let open = end + src[end..].find('(')?;
    let close = matching(src, open)?;
    let ix: Vec<usize> = split_args(&src[open + 1..close])
        .iter()
        .map(|a| a.trim().parse::<usize>().ok().filter(|i| *i >= 1).map(|i| i - 1))
        .collect::<Option<_>>()?;
    let v = match (matrix, ix.as_slice()) {
        (true, [r, c]) => sys.matrices[k].get(*r, *c)?,
        (false, [i]) => *sys.lists[k].get(*i)?,
        _ => return None,
    };
    Some((v, close + 1))
}

/// Functions Calc works out on a list (`sum(L1)`) or a matrix (`det(M1)`).
pub const LIST_FUNCTIONS: [&str; 6] = ["size", "sum", "prod", "mean", "max", "min"];
pub const MATRIX_FUNCTIONS: [&str; 4] = ["det", "trace", "rowDim", "colDim"];

/// Calc's input with list and matrix uses replaced by the numbers they give: `sum(L1)`,
/// `size(L1)`, `mean(L1)`, `max(L1)`, `min(L1)`, `prod(L1)`, `L1(2)` (an item, from 1);
/// `det(M1)`, `trace(M1)`, `rowDim(M1)`, `colDim(M1)`, `M1(1,2)` (a cell). `index` works out
/// the numbers inside `L1(…)` and `M1(…)`. Anything else that names a list or a matrix is an
/// error that says what works, since Calc's answers are numbers.
pub fn numeric_text(
    src: &str,
    sys: &crate::System,
    index: &dyn Fn(&str) -> Result<f64, String>,
) -> Result<String, String> {
    let found = names(src);
    if found.is_empty() {
        return Ok(src.into());
    }
    let mut out = String::with_capacity(src.len());
    let mut last = 0;
    for (start, end, m, k) in found {
        if start < last {
            continue; // inside an index already replaced
        }
        let name = format!("{}{k}", if m { 'M' } else { 'L' });
        let what = if m { "matrix" } else { "list" };
        // The function the name is the argument of: `sum(` `L1` `)`.
        let before = src[last..start].trim_end();
        let func = before.strip_suffix('(').map(|b| {
            let b = b.trim_end();
            let from = b.bytes().rposition(|c| !is_word(c)).map_or(0, |p| p + 1);
            (last + from, &b[from..])
        });
        let close = after(src, end).starts_with(')').then(|| src[end..].find(')').map(|p| end + p + 1)).flatten();
        let empty = || format!("{name} is empty: fill it in the Matrices app");
        let value = match (func, close) {
            (Some((fstart, f)), Some(close)) if !f.is_empty() => {
                let f_low = f.to_ascii_lowercase();
                let v = if m {
                    let a = &sys.matrices[k];
                    if a.is_empty() {
                        return Err(empty());
                    }
                    match f_low.as_str() {
                        "det" => a.det().ok_or_else(|| format!("det: {name} is not square ({})", a.size()))?,
                        "trace" if a.rows == a.cols => (0..a.rows).map(|i| a.cells[i * a.cols + i]).sum(),
                        "trace" => return Err(format!("trace: {name} is not square ({})", a.size())),
                        "rowdim" => a.rows as f64,
                        "coldim" => a.cols as f64,
                        _ => return Err(unsupported(&name, what)),
                    }
                } else {
                    let l = &sys.lists[k];
                    if l.is_empty() && f_low != "size" {
                        return Err(empty());
                    }
                    match f_low.as_str() {
                        "size" => l.len() as f64,
                        "sum" => l.iter().sum(),
                        "prod" => l.iter().product(),
                        "mean" => l.iter().sum::<f64>() / l.len() as f64,
                        "max" => l.iter().copied().fold(f64::NEG_INFINITY, f64::max),
                        "min" => l.iter().copied().fold(f64::INFINITY, f64::min),
                        _ => return Err(unsupported(&name, what)),
                    }
                };
                out.push_str(&src[last..fstart]);
                out.push_str(&paren(v));
                last = close;
                continue;
            }
            _ if after(src, end).starts_with('(') => {
                // An item or a cell: L1(2), M1(1,2).
                let open = end + src[end..].find('(').unwrap_or(0);
                let close = matching(src, open).ok_or_else(|| format!("{name}(: missing )"))?;
                let args: Vec<usize> = split_args(&src[open + 1..close])
                    .iter()
                    .map(|a| {
                        let v = index(a)?;
                        (v >= 1.0 && v == libm::trunc(v) && v < 1e9)
                            .then(|| v as usize - 1)
                            .ok_or_else(|| format!("{name}: {} is not an index (1, 2, ...)", a.trim()))
                    })
                    .collect::<Result<_, _>>()?;
                let v = match (m, args.as_slice()) {
                    (true, [r, c]) => sys.matrices[k]
                        .get(*r, *c)
                        .ok_or_else(|| format!("{name}({},{}): {name} is {}", r + 1, c + 1, sys.matrices[k].size()))?,
                    (false, [i]) => *sys.lists[k]
                        .get(*i)
                        .ok_or_else(|| format!("{name}({}): {name} has {}", i + 1, list_size(sys.lists[k].len())))?,
                    (true, _) => return Err(format!("{name}(row, column): two indices")),
                    (false, _) => return Err(format!("{name}(i): one index")),
                };
                out.push_str(&src[last..start]);
                last = close + 1;
                paren(v)
            }
            _ => return Err(unsupported(&name, what)),
        };
        out.push_str(&value);
    }
    out.push_str(&src[last..]);
    Ok(out)
}

fn unsupported(name: &str, what: &str) -> String {
    if what == "matrix" {
        format!("{name} is a matrix: Calc does det, trace, rowDim, colDim, {name}(i,j); the CAS does the rest")
    } else {
        format!("{name} is a list: Calc does size, sum, prod, mean, max, min, {name}(i); the CAS does the rest")
    }
}

/// A number Calc's parser reads back exactly, in brackets: `(-0.5)`.
fn paren(v: f64) -> String {
    format!("({})", v)
}

/// The `)` that closes the `(` at `open`.
fn matching(src: &str, open: usize) -> Option<usize> {
    let mut depth = 0;
    for (i, c) in src[open..].char_indices() {
        match c {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    return Some(open + i);
                }
            }
            _ => {}
        }
    }
    None
}

/// Arguments split on top-level commas.
fn split_args(s: &str) -> Vec<String> {
    let (mut out, mut depth, mut cur) = (Vec::new(), 0, String::new());
    for c in s.chars() {
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            ',' if depth == 0 => {
                out.push(core::mem::take(&mut cur));
                continue;
            }
            _ => {}
        }
        cur.push(c);
    }
    out.push(cur);
    out.iter().map(|a| a.to_string()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::System;

    fn sys() -> System {
        let mut s = System::default();
        s.matrices[1] = Matrix::from_rows(&[&[1.0, 2.0], &[3.0, 4.0]]);
        s.lists[2] = alloc::vec![1.0, 2.5, -3.0];
        s
    }

    #[test]
    fn grows_and_shrinks() {
        let mut m = Matrix::default();
        assert!(m.is_empty());
        m.set(1, 2, 5.0);
        assert_eq!((m.rows, m.cols), (2, 3));
        assert_eq!(m.get(1, 2), Some(5.0));
        assert_eq!(m.get(0, 0), Some(0.0));
        m.insert_row(0);
        assert_eq!((m.rows, m.get(2, 2)), (3, Some(5.0)));
        m.insert_col(1);
        assert_eq!((m.cols, m.get(2, 3)), (4, Some(5.0)));
        m.delete_col(1);
        m.delete_row(0);
        assert_eq!(m.get(1, 2), Some(5.0));
        m.resize(0, 0);
        assert!(m.is_empty());
        let mut e = Matrix::default();
        e.insert_col(0);
        assert_eq!((e.rows, e.cols), (1, 1));
        e.delete_row(0);
        assert!(e.is_empty());
    }

    #[test]
    fn determinants() {
        assert_eq!(sys().matrices[1].det(), Some(-2.0));
        let m = Matrix::from_rows(&[&[2.0, 0.0, 1.0], &[1.0, 3.0, 2.0], &[1.0, 1.0, 2.0]]);
        assert!((m.det().unwrap() - 6.0).abs() < 1e-12);
        assert_eq!(Matrix::new(2, 3).det(), None);
    }

    #[test]
    fn literals() {
        let s = sys();
        assert_eq!(s.matrices[1].giac(), "[[1,2],[3,4]]");
        assert_eq!(list_giac(&s.lists[2]), "[1,2.5,-3]");
        assert_eq!(number_giac(1.5e-7), "1.5e-7");
        assert_eq!(parse_name("M3"), Some((true, 3)));
        assert_eq!(parse_name("m3"), None);
        assert_eq!(parse_name("L10"), None);
    }

    #[test]
    fn the_cas_reads_the_values() {
        let s = sys();
        assert_eq!(cas_text("det(M1)+size(L2)", &s), "det([[1,2],[3,4]])+size([1,2.5,-3])");
        // Lowercase, longer names, empty variables, strings and assignments stay as they are.
        assert_eq!(cas_text("m1+M10+M1x+L3+M2", &s), "m1+M10+M1x+L3+M2");
        assert_eq!(cas_text("\"M1\"", &s), "\"M1\"");
        assert_eq!(cas_text("M1 := 5", &s), "M1 := 5");
        assert_eq!(cas_text("M1*L2", &s), "[[1,2],[3,4]]*[1,2.5,-3]");
        assert_eq!(cas_text("L2(2)+M1(2, 1)", &s), "2.5+3");
        // Indices that are not whole numbers are the CAS's business.
        assert_eq!(cas_text("L2(n)", &s), "[1,2.5,-3](n)");
    }

    #[test]
    fn calc_works_out_numbers() {
        let s = sys();
        let ix = |a: &str| a.trim().parse::<f64>().map_err(|_| String::from("bad"));
        assert_eq!(numeric_text("det(M1)*2", &s, &ix).unwrap(), "(-2)*2");
        assert_eq!(numeric_text("sum(L2)+SIZE( L2 )", &s, &ix).unwrap(), "(0.5)+(3)");
        assert_eq!(numeric_text("L2(2)+M1(2,1)", &s, &ix).unwrap(), "(2.5)+(3)");
        assert_eq!(numeric_text("rowDim(M1)", &s, &ix).unwrap(), "(2)");
        assert_eq!(numeric_text("2+3", &s, &ix).unwrap(), "2+3");
        assert!(numeric_text("M1", &s, &ix).unwrap_err().contains("is a matrix"));
        assert!(numeric_text("sin(L2)", &s, &ix).unwrap_err().contains("is a list"));
        assert!(numeric_text("sum(L3)", &s, &ix).unwrap_err().contains("empty"));
        assert_eq!(numeric_text("size(L3)", &s, &ix).unwrap(), "(0)");
        assert!(numeric_text("L2(4)", &s, &ix).unwrap_err().contains("3 items"));
        assert!(numeric_text("L2(0)", &s, &ix).unwrap_err().contains("not an index"));
        assert!(numeric_text("M1(1)", &s, &ix).is_err());
    }

    #[test]
    fn vars_menu_lists_what_is_set() {
        let s = sys();
        let items = s.data_set();
        assert_eq!(items, alloc::vec![("M1  2×2".into(), "M1".into()), ("L2  3 items".into(), "L2".into())]);
    }
}
