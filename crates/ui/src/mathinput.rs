//! Textbook entry: type maths in 2D, as on the HP Prime in Textbook mode.
//!
//! - `/` makes a fraction: what is just before the cursor (`12`, `x`, `(a+b)`, `sin(x)`) becomes
//!   the numerator and the cursor goes to the denominator; with nothing before, the cursor goes
//!   to an empty numerator.
//! - x^y opens a raised exponent; x² adds `²`; Shift+x² is a square root; ( ) and functions
//!   (`sin(`) are bracket templates. Empty places show as small boxes.
//! - ← → move through the structure (into and out of fractions, exponents, roots, brackets);
//!   ↑ ↓ move between numerator and denominator.
//! - **Selection** ([`crate::clipboard`]): Shift+← → select in the line the cursor is in (the
//!   top line, a numerator, an exponent...), a fraction or a root counting as one; Shift+↑ ↓
//!   to its start or end. Then the arrows alone go on until the selection is used (typing,
//!   Backspace, cut, copy) or Esc ends it. What is copied is the one-line form of the
//!   selection (`(1)/(3)`), and a paste builds it again in 2D.
//! - Backspace deletes; at the start of a template it removes the template and keeps what was
//!   inside.
//! - Enter gives the expression as one line (`(1)/(3)+2^(10)`), ready for the parser.
//!
//! Typing rules (Alpha, Shift, what each key types) are the same as the one-line input's.

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use embedded_graphics::pixelcolor::Rgb565;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::{Line, PrimitiveStyle, Rectangle};
use prisme_hal::{Framebuffer, Key};

use crate::input::{modifier_key, typed_text, Alpha, Input};
use crate::{fill, System};

/// One element of a line being typed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Item {
    Ch(char),
    Frac(Vec<Item>, Vec<Item>),
    Sup(Vec<Item>),
    Sqrt(Vec<Item>),
    Paren(Vec<Item>),
}

type Row = Vec<Item>;

impl Item {
    fn slots(&self) -> u8 {
        match self {
            Item::Ch(_) => 0,
            Item::Frac(..) => 2,
            _ => 1,
        }
    }

    fn slot(&self, s: u8) -> &Row {
        match (self, s) {
            (Item::Frac(n, _), 0) => n,
            (Item::Frac(_, d), _) => d,
            (Item::Sup(r) | Item::Sqrt(r) | Item::Paren(r), _) => r,
            (Item::Ch(_), _) => unreachable!("characters have no slots"),
        }
    }

    fn slot_mut(&mut self, s: u8) -> &mut Row {
        match (self, s) {
            (Item::Frac(n, _), 0) => n,
            (Item::Frac(_, d), _) => d,
            (Item::Sup(r) | Item::Sqrt(r) | Item::Paren(r), _) => r,
            (Item::Ch(_), _) => unreachable!("characters have no slots"),
        }
    }

    fn is_empty_template(&self) -> bool {
        (0..self.slots()).all(|s| self.slot(s).is_empty())
    }

    /// Part of an operand for `/` (digits, letters, groups), not an operator.
    fn is_operand(&self) -> bool {
        match self {
            Item::Ch(c) => c.is_ascii_alphanumeric() || *c == '.' || *c == '_',
            _ => true,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MathInput {
    root: Row,
    /// From the root to the row holding the cursor: (item index, slot).
    path: Vec<(usize, u8)>,
    /// Cursor position in that row.
    pos: usize,
    pub alpha: Alpha,
    pub shift: bool,
    /// Where the selection started in the cursor's row, while selecting; it runs to the cursor.
    anchor: Option<usize>,
}

/// A row that reads the same with or without brackets around it: one number (`64`, `2.5`)
/// or one name (`x`, `pi`). `2x` is not: `1/2x` would mean (1/2)x.
fn plain(row: &[Item]) -> bool {
    let chars: Option<Vec<char>> = row.iter().map(|it| if let Item::Ch(c) = it { Some(*c) } else { None }).collect();
    let Some(cs) = chars.filter(|c| !c.is_empty()) else { return false };
    cs.iter().all(|c| c.is_ascii_digit() || *c == '.') || cs.iter().all(|c| c.is_ascii_alphabetic())
}

/// `row` into `out`, bracketed unless it is [`plain`].
fn operand(row: &[Item], out: &mut String) {
    if plain(row) {
        linear(row, out);
    } else {
        out.push('(');
        linear(row, out);
        out.push(')');
    }
}

fn linear(row: &[Item], out: &mut String) {
    for it in row {
        match it {
            Item::Ch(c) => out.push(*c),
            Item::Frac(n, d) => {
                operand(n, out);
                out.push('/');
                operand(d, out);
            }
            Item::Sup(r) => {
                out.push('^');
                operand(r, out);
            }
            Item::Sqrt(r) => {
                out.push_str("sqrt(");
                linear(r, out);
                out.push(')');
            }
            Item::Paren(r) => {
                out.push('(');
                linear(r, out);
                out.push(')');
            }
        }
    }
}

/// A one-line expression as 2D items: `a/b` a fraction, `x^2` or `x^(n+1)` an exponent,
/// `sqrt(…)` a root, brackets a group. What it cannot place (`x^-1`, `/` with nothing before)
/// stays as characters, and an operand is only taken whole: a number, letters, a bracket, a
/// call. So the line it gives back ([`MathInput::to_linear`]) means the same as `s`.
pub fn structure(s: &str) -> Vec<Item> {
    let cs: Vec<char> = s.chars().collect();
    parse_row(&cs)
}

/// The index of the `)` closing the `(` at `open`.
fn closing(cs: &[char], open: usize) -> Option<usize> {
    let mut depth = 0;
    for (i, &c) in cs.iter().enumerate().skip(open) {
        match c {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
            }
            _ => {}
        }
    }
    None
}

/// `row` ends with the name `name` (not the end of a longer one: `isqrt`).
fn ends_with_name(row: &[Item], name: &str) -> bool {
    let n = name.chars().count();
    if row.len() < n {
        return false;
    }
    let tail = &row[row.len() - n..];
    let same = tail.iter().zip(name.chars()).all(|(it, c)| *it == Item::Ch(c));
    let joined = row.len() > n && matches!(row[row.len() - n - 1], Item::Ch(c) if c.is_alphanumeric() || c == '_');
    same && !joined
}

/// The operand starting at `j` (after `^`, or after `/` when `denominator`): a bracket (its
/// inside), a number, letters; for a denominator also a call (`sin(x)`) and its own exponent
/// (`1/x^2`). With where the rest starts.
fn operand_at(cs: &[char], j: usize, denominator: bool) -> Option<(Row, usize)> {
    let c = *cs.get(j)?;
    let (mut row, mut next) = if c == '(' {
        let end = closing(cs, j)?;
        (parse_row(&cs[j + 1..end]), end + 1)
    } else if c.is_ascii_digit() || c == '.' {
        let end = (j..cs.len()).find(|&k| !(cs[k].is_ascii_digit() || cs[k] == '.')).unwrap_or(cs.len());
        (cs[j..end].iter().map(|&c| Item::Ch(c)).collect(), end)
    } else if c.is_alphabetic() {
        let end = (j..cs.len()).find(|&k| !cs[k].is_alphabetic()).unwrap_or(cs.len());
        let mut row: Row = cs[j..end].iter().map(|&c| Item::Ch(c)).collect();
        let mut next = end;
        if denominator && cs.get(end) == Some(&'(') {
            let close = closing(cs, end)?;
            let inside = parse_row(&cs[end + 1..close]);
            if ends_with_name(&row, "sqrt") && row.len() == 4 {
                row = vec![Item::Sqrt(inside)];
            } else {
                row.push(Item::Paren(inside));
            }
            next = close + 1;
        }
        (row, next)
    } else {
        return None;
    };
    if denominator && cs.get(next) == Some(&'^') {
        if let Some((sup, after)) = operand_at(cs, next + 1, false) {
            row.push(Item::Sup(sup));
            next = after;
        }
    }
    Some((row, next))
}

fn parse_row(cs: &[char]) -> Row {
    let mut out = Row::new();
    let mut i = 0;
    while i < cs.len() {
        let c = cs[i];
        match c {
            '(' => {
                if let Some(end) = closing(cs, i) {
                    let inside = parse_row(&cs[i + 1..end]);
                    if ends_with_name(&out, "sqrt") {
                        out.truncate(out.len() - 4);
                        out.push(Item::Sqrt(inside));
                    } else {
                        out.push(Item::Paren(inside));
                    }
                    i = end + 1;
                    continue;
                }
            }
            '^' => {
                if let Some((sup, next)) = operand_at(cs, i + 1, false) {
                    out.push(Item::Sup(sup));
                    i = next;
                    continue;
                }
            }
            '/' => {
                // The numerator: the operand just before, as the fraction key takes it.
                let mut start = out.len();
                while start > 0 && out[start - 1].is_operand() {
                    start -= 1;
                }
                if start < out.len() {
                    if let Some((den, next)) = operand_at(cs, i + 1, true) {
                        let mut num: Row = out.drain(start..).collect();
                        if let [Item::Paren(inside)] = num.as_mut_slice() {
                            num = core::mem::take(inside);
                        }
                        out.push(Item::Frac(num, den));
                        i = next;
                        continue;
                    }
                }
            }
            _ => {}
        }
        out.push(Item::Ch(c));
        i += 1;
    }
    out
}

impl MathInput {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_empty(&self) -> bool {
        self.root.is_empty()
    }

    pub fn clear(&mut self) {
        self.anchor = None;
        self.root.clear();
        self.path.clear();
        self.pos = 0;
    }

    /// Replace the content with a one-line expression (history recall), cursor at the end.
    pub fn set_linear(&mut self, s: &str) {
        self.clear();
        self.root = s.chars().map(Item::Ch).collect();
        self.pos = self.root.len();
    }

    /// The expression as one line, for the parser.
    pub fn to_linear(&self) -> String {
        let mut s = String::new();
        linear(&self.root, &mut s);
        s
    }

    /// The structure, for tests.
    pub fn items(&self) -> &[Item] {
        &self.root
    }

    /// The function whose bracket the cursor is in, and the argument (commas before the cursor
    /// in that bracket), for the argument hint: `limit(` then typing gives ("limit", 0).
    pub fn call_context(&self) -> Option<(alloc::string::String, usize)> {
        // The nearest enclosing bracket, from the cursor outwards.
        for level in (0..self.path.len()).rev() {
            let (idx, _) = self.path[level];
            let parent = self.row_at(level);
            if !matches!(parent[idx], Item::Paren(_)) {
                continue;
            }
            // Commas before the cursor inside that bracket's own row.
            let inner = parent[idx].slot(0);
            let upto = if level + 1 < self.path.len() { self.path[level + 1].0 } else { self.pos };
            let commas = inner[..upto.min(inner.len())].iter().filter(|it| matches!(it, Item::Ch(','))).count();
            let mut name: alloc::vec::Vec<char> = parent[..idx]
                .iter()
                .rev()
                .map_while(|it| match it {
                    Item::Ch(c) if c.is_ascii_alphanumeric() || *c == '_' => Some(*c),
                    _ => None,
                })
                .collect();
            name.reverse();
            let name: alloc::string::String = name.into_iter().collect();
            return name.starts_with(|c: char| c.is_ascii_alphabetic()).then_some((name, commas));
        }
        None
    }

    /// The row holding path level `level` (0: the top row).
    fn row_at(&self, level: usize) -> &Row {
        let mut r = &self.root;
        for &(i, s) in &self.path[..level] {
            r = r[i].slot(s);
        }
        r
    }

    /// The name being typed just before the cursor (for autocompletion).
    pub fn word(&self) -> alloc::string::String {
        let row = self.row();
        if matches!(row.get(self.pos), Some(Item::Ch(c)) if c.is_ascii_alphanumeric() || *c == '_') {
            return alloc::string::String::new(); // inside a word
        }
        let mut w: alloc::vec::Vec<char> = row[..self.pos]
            .iter()
            .rev()
            .map_while(|it| match it {
                Item::Ch(c) if c.is_ascii_alphanumeric() || *c == '_' => Some(*c),
                _ => None,
            })
            .collect();
        w.reverse();
        let w: alloc::string::String = w.into_iter().collect();
        if w.starts_with(|c: char| c.is_ascii_alphabetic()) {
            w
        } else {
            alloc::string::String::new()
        }
    }

    /// Depth of the cursor (0 = top line) and its position, for tests.
    pub fn cursor(&self) -> (usize, usize) {
        (self.path.len(), self.pos)
    }

    /// Same labels as the one-line input: "", "S", "A", "A*", "a", "a*".
    pub fn mode(&self) -> &'static str {
        match (self.alpha, self.shift) {
            (Alpha::Off, false) => "",
            (Alpha::Off, true) => "S",
            (Alpha::Upper, _) => "A",
            (Alpha::UpperLock, _) => "A*",
            (Alpha::Lower, _) => "a",
            (Alpha::LowerLock, _) => "a*",
        }
    }

    fn row(&self) -> &Row {
        let mut r = &self.root;
        for &(i, s) in &self.path {
            r = r[i].slot(s);
        }
        r
    }

    fn row_mut(&mut self) -> &mut Row {
        let mut r = &mut self.root;
        for &(i, s) in &self.path {
            r = r[i].slot_mut(s);
        }
        r
    }

    /// The item that contains the cursor's row, and the slot.
    fn parent(&self) -> Option<(&Item, u8)> {
        let (&(i, s), up) = self.path.split_last()?;
        let mut r = &self.root;
        for &(j, t) in up {
            r = r[j].slot(t);
        }
        Some((&r[i], s))
    }

    fn insert_item(&mut self, it: Item) {
        let pos = self.pos;
        self.row_mut().insert(pos, it);
        self.pos += 1;
    }

    /// Selecting (Shift and an arrow started it; it may still be empty).
    pub fn selecting(&self) -> bool {
        self.anchor.is_some()
    }

    /// The selection: a range of the cursor's row (empty while it is just started).
    fn selection(&self) -> Option<core::ops::Range<usize>> {
        let a = self.anchor?;
        Some(a.min(self.pos)..a.max(self.pos))
    }

    /// What is selected, as one line ("" without a selection).
    pub fn selected(&self) -> String {
        let mut s = String::new();
        if let Some(r) = self.selection() {
            linear(&self.row()[r], &mut s);
        }
        s
    }

    /// Delete what is selected. False: nothing was selected.
    pub fn delete_selection(&mut self) -> bool {
        let Some(r) = self.selection() else { return false };
        self.anchor = None;
        if r.is_empty() {
            return false;
        }
        self.row_mut().drain(r.clone());
        self.pos = r.start;
        true
    }

    /// Copy: the selection (or the whole expression when nothing is selected) as one line;
    /// `None` when that is empty.
    pub fn copy(&mut self) -> Option<String> {
        let s = match self.selected() {
            s if s.is_empty() => self.to_linear(),
            s => s,
        };
        self.anchor = None;
        (!s.is_empty()).then_some(s)
    }

    /// Cut: [`MathInput::copy`], and what it took is deleted.
    pub fn cut(&mut self) -> Option<String> {
        let s = self.copy_and_mark()?;
        if !self.delete_selection() {
            self.clear();
        }
        Some(s)
    }

    /// [`MathInput::copy`], keeping the selection (for [`MathInput::cut`] to delete it).
    fn copy_and_mark(&mut self) -> Option<String> {
        let anchor = self.anchor;
        let s = self.copy();
        self.anchor = anchor;
        s
    }

    /// Paste the one-line `s` at the cursor in 2D ([`MathInput::insert_linear`]), in place of
    /// the selection. Shift and Alpha stay as they are.
    pub fn paste(&mut self, s: &str) {
        self.delete_selection();
        self.insert_linear(&crate::clipboard::one_line(s));
    }

    /// A clipboard command on this entry ([`crate::App::clip`]): cut or copy into
    /// `sys.clipboard`, or paste from it. False when there was nothing to do.
    pub fn clip(&mut self, op: crate::clipboard::Clip, sys: &mut System) -> bool {
        use crate::clipboard::Clip;
        match op {
            Clip::Copy | Clip::Cut => {
                let got = if op == Clip::Cut { self.cut() } else { self.copy() };
                match got {
                    Some(s) => {
                        sys.clipboard = s;
                        true
                    }
                    None => false,
                }
            }
            Clip::Paste if sys.clipboard.is_empty() => false,
            Clip::Paste => {
                let s = sys.clipboard.clone();
                self.paste(&s);
                true
            }
        }
    }

    /// Insert a one-line expression at the cursor in 2D ([`structure`]): `1/3` becomes a
    /// fraction, `2^10` an exponent, `sqrt(2)` a root. The cursor goes after it. When it would
    /// run into what is beside it (a fraction after `2` would read as `21/3`), it goes in
    /// brackets, so the line still means what it shows. It takes the place of the selection.
    pub fn insert_linear(&mut self, s: &str) {
        self.delete_selection();
        let mut items = structure(s);
        if items.is_empty() {
            return;
        }
        let pos = self.pos;
        let row = self.row();
        let before = pos.checked_sub(1).is_some_and(|p| row[p].is_operand());
        let after = row.get(pos).is_some_and(Item::is_operand);
        let glued = (before && matches!(items.first(), Some(Item::Frac(..))))
            || (after && matches!(items.last(), Some(Item::Frac(..) | Item::Sup(_))));
        if glued {
            items = vec![Item::Paren(items)];
        }
        let n = items.len();
        self.row_mut().splice(pos..pos, items);
        self.pos += n;
    }

    /// Put an item at the cursor and move into its slot `s`.
    fn insert_and_enter(&mut self, it: Item, s: u8) {
        let pos = self.pos;
        self.row_mut().insert(pos, it);
        self.path.push((pos, s));
        self.pos = 0;
    }

    /// Type what a key produced (`7`, `sin()`, `^2`, `/`...), in place of the selection.
    pub fn type_text(&mut self, t: &str) {
        self.delete_selection();
        match t {
            "/" => self.fraction(),
            "^" => self.insert_and_enter(Item::Sup(Vec::new()), 0),
            "^2" => self.insert_item(Item::Sup(vec![Item::Ch('2')])),
            "sqrt()" => self.insert_and_enter(Item::Sqrt(Vec::new()), 0),
            _ => {
                let (chars, tail) = if let Some(name) = t.strip_suffix("()") {
                    (name, Some(Item::Paren(Vec::new())))
                } else if let Some(name) = t.strip_suffix('^') {
                    (name, Some(Item::Sup(Vec::new())))
                } else {
                    (t, None)
                };
                for c in chars.chars() {
                    self.insert_item(Item::Ch(c));
                }
                if let Some(it) = tail {
                    self.insert_and_enter(it, 0);
                }
                // "[]": the cursor goes between the brackets.
                if t.ends_with("[]") {
                    self.pos -= 1;
                }
            }
        }
    }

    /// `/`: the operand just before the cursor becomes the numerator.
    fn fraction(&mut self) {
        let pos = self.pos;
        let row = self.row_mut();
        let mut start = pos;
        while start > 0 && row[start - 1].is_operand() {
            start -= 1;
        }
        let num: Row = row.drain(start..pos).collect();
        let had_num = !num.is_empty();
        row.insert(start, Item::Frac(num, Vec::new()));
        self.path.push((start, if had_num { 1 } else { 0 }));
        self.pos = 0;
    }

    fn right(&mut self) {
        let pos = self.pos;
        let len = self.row().len();
        if pos < len {
            if self.row()[pos].slots() == 0 {
                self.pos += 1;
            } else {
                self.path.push((pos, 0));
                self.pos = 0;
            }
            return;
        }
        let Some((parent, s)) = self.parent() else { return };
        let next = matches!(parent, Item::Frac(..)) && s == 0;
        let (i, _) = self.path.pop().unwrap_or((0, 0));
        if next {
            // From the end of a numerator to the start of the denominator.
            self.path.push((i, 1));
            self.pos = 0;
        } else {
            self.pos = i + 1;
        }
    }

    fn left(&mut self) {
        if self.pos > 0 {
            let k = self.pos - 1;
            let n = self.row()[k].slots();
            if n == 0 {
                self.pos = k;
            } else {
                self.path.push((k, n - 1));
                self.pos = self.row().len();
            }
            return;
        }
        let Some((parent, s)) = self.parent() else { return };
        let prev = matches!(parent, Item::Frac(..)) && s == 1;
        let (i, _) = self.path.pop().unwrap_or((0, 0));
        if prev {
            self.path.push((i, 0));
            self.pos = self.row().len();
        } else {
            self.pos = i;
        }
    }

    /// ↑/↓ between numerator and denominator of the innermost fraction around the cursor.
    fn vertical(&mut self, down: bool) -> bool {
        let Some(depth) = (0..self.path.len()).rev().find(|&d| {
            let mut r = &self.root;
            for &(j, t) in &self.path[..d] {
                r = r[j].slot(t);
            }
            matches!(r[self.path[d].0], Item::Frac(..)) && (self.path[d].1 == 1) != down
        }) else {
            return false;
        };
        let (i, s) = self.path[depth];
        self.path.truncate(depth);
        self.path.push((i, 1 - s));
        self.pos = self.pos.min(self.row().len());
        true
    }

    fn backspace(&mut self) {
        if self.pos > 0 {
            let k = self.pos - 1;
            let it = &self.row()[k];
            if it.slots() == 0 || it.is_empty_template() {
                self.row_mut().remove(k);
                self.pos = k;
            } else {
                // Step into the template rather than destroying its contents.
                self.left();
            }
            return;
        }
        // At the start of a template: remove it, keep what was inside.
        let Some((i, s)) = self.path.pop() else { return };
        let row = self.row_mut();
        let item = row.remove(i);
        let mut before = 0;
        let mut contents: Row = Vec::new();
        for t in 0..item.slots() {
            if t < s {
                before += item.slot(t).len();
            }
            contents.extend(item.slot(t).iter().cloned());
        }
        for (k, it) in contents.into_iter().enumerate() {
            row.insert(i + k, it);
        }
        self.pos = i + before;
    }

    pub fn key(&mut self, key: Key) -> Input {
        if modifier_key(key, &mut self.alpha, &mut self.shift) {
            return Input::Changed;
        }
        let shift = core::mem::replace(&mut self.shift, false);
        match key {
            Key::Enter => {
                let line = self.to_linear();
                self.clear();
                return Input::Submit(line);
            }
            // Selecting, in the cursor's row: Shift and an arrow start it, the arrows go on.
            Key::Left | Key::Right | Key::Up | Key::Down if shift || self.anchor.is_some() => {
                self.anchor.get_or_insert(self.pos);
                let len = self.row().len();
                self.pos = match key {
                    Key::Left => self.pos.saturating_sub(1),
                    Key::Right => (self.pos + 1).min(len),
                    Key::Up => 0,
                    _ => len,
                };
            }
            Key::Esc if self.anchor.is_some() => self.anchor = None,
            Key::Backspace if self.delete_selection() => {}
            Key::Left => self.left(),
            Key::Right => self.right(),
            Key::Up | Key::Down => {
                if !self.vertical(key == Key::Down) {
                    self.shift = shift;
                    return Input::Unhandled(key);
                }
            }
            Key::Backspace => self.backspace(),
            // At the end of a non-empty bracket, the bracket key closes it (leaves it).
            Key::Paren
                if !shift
                    && self.anchor.is_none()
                    && self.alpha == Alpha::Off
                    && self.pos == self.row().len()
                    && matches!(self.parent(), Some((Item::Paren(_), _)))
                    && crate::input::ends_with_value(self.row()[..self.pos].iter().rev().map(|it| match it {
                        Item::Ch(c) => *c,
                        _ => ')',
                    })) =>
            {
                self.right()
            }
            _ => {
                self.shift = shift;
                match typed_text(key, &mut self.alpha, &mut self.shift) {
                    Some(t) => self.type_text(&t),
                    None => return Input::Unhandled(key),
                }
            }
        }
        Input::Changed
    }

    // ---- drawing ----

    /// Width, height above and below the baseline.
    pub fn metrics(&self) -> (i32, i32, i32) {
        row_metrics(&self.root, false, true)
    }

    /// Draw with the left edge at `x` and the baseline at `base`, with the cursor.
    pub fn draw(&self, fb: &mut Framebuffer, x: i32, base: i32, sys: &System) {
        let t = sys.theme;
        let sel = self.selection().filter(|r| !r.is_empty()).map(|r| (r.start, r.end, t.sel, t.sel_ink));
        let c = Colors { ink: t.ink, muted: t.muted, caret: t.accent, sel };
        draw_row(fb, &self.root, x, base, false, &c, Some((&self.path, self.pos)), true);
    }

    /// A tap at (`px`, `py`) on the expression drawn by [`MathInput::draw`] at `x`, `base`:
    /// the cursor goes to the nearest place in the 2D layout (inside a numerator, a
    /// denominator, an exponent, a root or a bracket when the tap is over it).
    pub fn tap(&mut self, x: i32, base: i32, px: i32, py: i32) {
        self.anchor = None;
        let (path, pos) = hit_row(&self.root, x, base, false, px, py);
        self.path = path;
        self.pos = pos;
    }
}

struct Colors {
    ink: Rgb565,
    muted: Rgb565,
    caret: Rgb565,
    /// The selection in the cursor's row: items `start..end` on `bg`, drawn in `ink`.
    sel: Option<(usize, usize, Rgb565, Rgb565)>,
}

/// (width, up, down) of one character: Prisme Sans for normal text, the small face raised.
fn glyph_metrics(c: char, small: bool) -> (i32, i32, i32) {
    if small {
        let mut b = [0u8; 4];
        let w = crate::font::small_advance(c.encode_utf8(&mut b));
        (w, crate::font::SMALL_BASELINE, crate::font::SMALL_CH - crate::font::SMALL_BASELINE)
    } else {
        (crate::font::char_width(c) + 1, crate::font::BASELINE, crate::font::CH - crate::font::BASELINE)
    }
}

/// Height of normal or small text.
fn line_height(small: bool) -> i32 {
    if small {
        crate::font::SMALL_CH
    } else {
        crate::font::CH
    }
}

fn axis(small: bool) -> i32 {
    line_height(small) / 3
}

fn raise(small: bool) -> i32 {
    (line_height(small) - 1) / 2
}

/// Metrics of an empty slot's box (an average character).
fn char_metrics(small: bool) -> (i32, i32, i32) {
    let (_, up, down) = glyph_metrics('n', small);
    (if small { 4 } else { 6 }, up, down)
}

/// An empty slot is shown as a small box, except the whole line when it is empty.
fn row_metrics(row: &[Item], small: bool, top: bool) -> (i32, i32, i32) {
    if row.is_empty() {
        let (w, up, down) = char_metrics(small);
        return (if top { 2 } else { w }, up, down);
    }
    let (mut w, mut up, mut down) = (0, 0, 0);
    for it in row {
        let (iw, iu, id) = item_metrics(it, small);
        w += iw;
        up = up.max(iu);
        down = down.max(id);
    }
    (w, up, down)
}

fn item_metrics(it: &Item, small: bool) -> (i32, i32, i32) {
    match it {
        Item::Ch(c) => glyph_metrics(*c, small),
        Item::Frac(n, d) => {
            let (nw, nu, nd) = row_metrics(n, small, false);
            let (dw, du, dd) = row_metrics(d, small, false);
            let a = axis(small);
            (nw.max(dw) + 6, a + 2 + nu + nd, du + dd + 2 - a)
        }
        Item::Sup(r) => {
            let (w, u, d) = row_metrics(r, true, false);
            let k = raise(small);
            (w + 1, k + u, (d - k).max(0))
        }
        Item::Sqrt(r) => {
            let (w, u, d) = row_metrics(r, small, false);
            (w + 10, u + 3, d + 1)
        }
        Item::Paren(r) => {
            let (w, u, d) = row_metrics(r, small, false);
            (w + 8, u + 1, d + 1)
        }
    }
}

type Cursor<'a> = Option<(&'a [(usize, u8)], usize)>;

/// Where slot `s` of `it` (drawn with its left edge at `x`, baseline `base`) goes: the row's
/// left edge, its baseline, and whether it is in the small face. One place for drawing and
/// tapping, so a tap finds the row where it is drawn.
fn slot_origin(it: &Item, s: u8, x: i32, base: i32, small: bool) -> (i32, i32, bool) {
    match it {
        Item::Frac(n, d) => {
            let (w, _, _) = item_metrics(it, small);
            let bar = base - axis(small);
            if s == 0 {
                let (nw, _, nd) = row_metrics(n, small, false);
                (x + (w - nw) / 2, bar - 2 - nd, small)
            } else {
                let (dw, du, _) = row_metrics(d, small, false);
                (x + (w - dw) / 2, bar + 2 + du, small)
            }
        }
        Item::Sup(_) => (x + 1, base - raise(small), true),
        Item::Sqrt(_) => (x + 9, base, small),
        Item::Paren(_) => (x + 4, base, small),
        Item::Ch(_) => (x, base, small),
    }
}

/// The cursor position in `row` (drawn at `x`, `base`) nearest to the point (`px`, `py`):
/// the path into the row that holds it, and the position there. Walks the same layout as
/// [`draw_row`]: over a template, the point goes into the slot drawn there (a fraction's
/// numerator above the bar, its denominator below), unless it is nearer the template's own
/// edge than the slot's, which puts the cursor just before or after the template; below a
/// raised exponent (on the line) counts as beside it.
fn hit_row(row: &[Item], x: i32, base: i32, small: bool, px: i32, py: i32) -> (Vec<(usize, u8)>, usize) {
    let mut cx = x;
    for (k, it) in row.iter().enumerate() {
        let (w, _, _) = item_metrics(it, small);
        if px < cx + w {
            if it.slots() == 0 {
                // A character: the nearer of its two sides.
                return (Vec::new(), if px - cx < cx + w - px { k } else { k + 1 });
            }
            let s = match it {
                Item::Frac(..) if py > base - axis(small) => 1,
                _ => 0,
            };
            let (sx, sb, sm) = slot_origin(it, s, cx, base, small);
            let (rw, _, rd) = row_metrics(it.slot(s), sm, false);
            if matches!(it, Item::Sup(_)) && py > sb + rd {
                // Below a raised exponent, on the line: beside it, not in it.
                return (Vec::new(), if px - cx < cx + w - px { k } else { k + 1 });
            }
            if px < sx && px - cx < sx - px {
                return (Vec::new(), k);
            }
            // The carets at the end of a row are drawn one pixel in: measure from those.
            let end = sx + rw - 1;
            if px > end && cx + w - 1 - px <= px - end {
                return (Vec::new(), k + 1);
            }
            let (mut path, pos) = hit_row(it.slot(s), sx, sb, sm, px, py);
            path.insert(0, (k, s));
            return (path, pos);
        }
        cx += w;
    }
    // Past the end of the row (or before its start: the first item takes it).
    (Vec::new(), row.len())
}

#[allow(clippy::too_many_arguments)]
fn draw_row(fb: &mut Framebuffer, row: &[Item], x: i32, base: i32, small: bool, c: &Colors, cur: Cursor, top: bool) {
    let (_, up, down) = row_metrics(row, small, top);
    let caret_at = match cur {
        Some((&[], pos)) => Some(pos),
        _ => None,
    };
    let caret = |fb: &mut Framebuffer, cx: i32| {
        fill(fb, Rectangle::new(Point::new(cx, base - up), Size::new(1, (up + down) as u32)), c.caret);
    };
    if row.is_empty() {
        if !top {
            let (w, u, _) = char_metrics(small);
            let _ = Rectangle::new(Point::new(x + 1, base - u + 2), Size::new((w - 2) as u32, (u - 1) as u32))
                .into_styled(PrimitiveStyle::with_stroke(c.muted, 1))
                .draw(fb);
        }
        if caret_at.is_some() {
            caret(fb, x);
        }
        return;
    }
    let mut cx = x;
    for (k, it) in row.iter().enumerate() {
        if caret_at == Some(k) {
            caret(fb, cx);
        }
        let child = |s: u8| match cur {
            Some((p, pos)) if p.first() == Some(&(k, s)) => Some((&p[1..], pos)),
            _ => None,
        };
        let (w, _, _) = item_metrics(it, small);
        match c.sel {
            Some((a, b, bg, ink)) if caret_at.is_some() && (a..b).contains(&k) => {
                fill(fb, Rectangle::new(Point::new(cx, base - up), Size::new(w as u32, (up + down) as u32)), bg);
                let hc = Colors { ink, muted: ink, caret: c.caret, sel: None };
                draw_item(fb, it, cx, base, small, &hc, &child);
            }
            _ => draw_item(fb, it, cx, base, small, c, &child),
        }
        if caret_at == Some(k) && c.sel.is_some() {
            caret(fb, cx); // over the highlight
        }
        cx += w;
    }
    if caret_at == Some(row.len()) {
        caret(fb, cx - 1);
    }
}

fn draw_item<'a>(
    fb: &mut Framebuffer,
    it: &Item,
    x: i32,
    base: i32,
    small: bool,
    c: &Colors,
    child: &dyn Fn(u8) -> Cursor<'a>,
) {
    let stroke = PrimitiveStyle::with_stroke(c.ink, 1);
    let line = |fb: &mut Framebuffer, a: (i32, i32), b: (i32, i32)| {
        let _ = Line::new(Point::new(a.0, a.1), Point::new(b.0, b.1)).into_styled(stroke).draw(fb);
    };
    match it {
        Item::Ch('*') => {
            let (w, _, _) = glyph_metrics('*', small);
            let s = if small { 1 } else { 2 };
            fill(fb, Rectangle::new(Point::new(x + w / 2 - 1, base - axis(small) - 1), Size::new(s, s)), c.ink);
        }
        Item::Ch(ch) => {
            let mut b = [0u8; 4];
            if small {
                crate::font::draw_small(fb, ch.encode_utf8(&mut b), x, base - crate::font::SMALL_BASELINE, c.ink);
            } else {
                crate::font::draw(fb, ch.encode_utf8(&mut b), x, base - crate::font::BASELINE, c.ink);
            }
        }
        Item::Frac(n, d) => {
            let (w, _, _) = item_metrics(it, small);
            let bar = base - axis(small);
            line(fb, (x + 1, bar), (x + w - 2, bar));
            for (s, row) in [(0, n), (1, d)] {
                let (sx, sb, sm) = slot_origin(it, s, x, base, small);
                draw_row(fb, row, sx, sb, sm, c, child(s), false);
            }
        }
        Item::Sup(r) => {
            let (sx, sb, sm) = slot_origin(it, 0, x, base, small);
            draw_row(fb, r, sx, sb, sm, c, child(0), false);
        }
        Item::Sqrt(r) => {
            let (w, u, d) = item_metrics(it, small);
            let (top, bottom) = (base - u, base + d - 1);
            line(fb, (x, base - 3), (x + 2, base - 4));
            line(fb, (x + 2, base - 4), (x + 4, bottom));
            line(fb, (x + 4, bottom), (x + 7, top));
            line(fb, (x + 7, top), (x + w - 1, top));
            let (sx, sb, sm) = slot_origin(it, 0, x, base, small);
            draw_row(fb, r, sx, sb, sm, c, child(0), false);
        }
        Item::Paren(r) => {
            let (w, u, d) = item_metrics(it, small);
            let (top, bottom) = (base - u, base + d - 1);
            let rx = x + w - 1;
            line(fb, (x + 3, top), (x + 1, top + 2));
            line(fb, (x + 1, top + 2), (x + 1, bottom - 2));
            line(fb, (x + 1, bottom - 2), (x + 3, bottom));
            line(fb, (rx - 3, top), (rx - 1, top + 2));
            line(fb, (rx - 1, top + 2), (rx - 1, bottom - 2));
            line(fb, (rx - 1, bottom - 2), (rx - 3, bottom));
            let (sx, sb, sm) = slot_origin(it, 0, x, base, small);
            draw_row(fb, r, sx, sb, sm, c, child(0), false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    fn typed(keys: &[Key]) -> MathInput {
        let mut m = MathInput::new();
        for &k in keys {
            m.key(k);
        }
        m
    }

    #[test]
    fn slash_takes_the_operand_before_it() {
        let m = typed(&[Key::D1, Key::D2, Key::Divide, Key::D3]);
        assert_eq!(m.to_linear(), "12/3");
        assert_eq!(m.cursor(), (1, 1), "in the denominator");
        let m = typed(&[Key::D1, Key::Plus, Key::D2, Key::Divide, Key::D3]);
        assert_eq!(m.to_linear(), "1+2/3", "only the operand next to the slash");
        let m = typed(&[Key::Divide, Key::D1, Key::Down, Key::D2]);
        assert_eq!(m.to_linear(), "1/2", "nothing before: start in the numerator, down to the denominator");
    }

    #[test]
    fn exponents_and_roots() {
        let m = typed(&[Key::D2, Key::Pow, Key::D1, Key::D0, Key::Right, Key::Minus, Key::D1]);
        assert_eq!(m.to_linear(), "2^10-1", "right leaves the exponent");
        assert_eq!(typed(&[Key::Xttn, Key::Square, Key::Plus, Key::D1]).to_linear(), "x^2+1");
        assert_eq!(typed(&[Key::Shift, Key::Square, Key::D8]).to_linear(), "sqrt(8)");
        assert_eq!(typed(&[Key::Sin, Key::D3, Key::D0]).to_linear(), "sin(30)");
        // Shift + bracket key: square brackets, cursor inside.
        assert_eq!(typed(&[Key::Shift, Key::Paren, Key::D1, Key::Comma, Key::D2]).to_linear(), "[1,2]");
        // Brackets stay where they change the meaning: 1/(2x), 2^(x+1).
        assert_eq!(typed(&[Key::D1, Key::Divide, Key::D2, Key::Xttn]).to_linear(), "1/(2x)");
        assert_eq!(typed(&[Key::D2, Key::Pow, Key::Xttn, Key::Plus, Key::D1]).to_linear(), "2^(x+1)");
    }

    #[test]
    fn a_whole_expression_evaluates() {
        // (1+2)/3^2 typed the textbook way: ( 1 + 2 → / 3 x^y 2
        let m = typed(&[Key::Paren, Key::D1, Key::Plus, Key::D2, Key::Right, Key::Divide, Key::D3, Key::Pow, Key::D2]);
        let v = prisme_math::eval(&m.to_linear(), &prisme_math::Ctx::default()).unwrap();
        assert!((v - 1.0 / 3.0).abs() < 1e-12, "{}", m.to_linear());
    }

    #[test]
    fn moving_through_a_fraction() {
        let mut m = typed(&[Key::D1, Key::Divide, Key::D2]);
        m.key(Key::Up);
        assert_eq!(m.cursor(), (1, 1), "up: numerator, at most its length");
        m.key(Key::Right);
        assert_eq!(m.cursor().0, 1, "end of numerator, right goes to the denominator");
        m.key(Key::Right);
        m.key(Key::Right);
        assert_eq!(m.cursor(), (0, 1), "out of the fraction, after it");
        m.key(Key::Left);
        assert_eq!(m.cursor(), (1, 1), "left enters the denominator at its end");
    }

    #[test]
    fn backspace_unwraps_templates() {
        let mut m = typed(&[Key::D1, Key::D2, Key::Divide, Key::D3]);
        m.key(Key::Left); // start of the denominator
        m.key(Key::Backspace);
        assert_eq!(m.to_linear(), "123", "the fraction is removed, its contents kept");
        assert_eq!(m.cursor(), (0, 2), "cursor where the bar was");
        let mut m = typed(&[Key::Paren]);
        m.key(Key::Right);
        m.key(Key::Backspace);
        assert!(m.is_empty(), "an empty template is deleted whole");
    }

    #[test]
    fn empty_slots_make_the_line_invalid() {
        let m = typed(&[Key::D1, Key::Divide]);
        assert!(prisme_math::parse(&m.to_linear()).is_err(), "1/□ is incomplete");
    }

    #[test]
    fn fractions_are_taller() {
        let (_, u1, d1) = typed(&[Key::D1]).metrics();
        let (_, u2, d2) = typed(&[Key::D1, Key::Divide, Key::D2]).metrics();
        assert!(u2 + d2 > u1 + d1 + 8);
    }

    #[test]
    fn shift_and_the_arrows_select_in_the_cursor_row() {
        use crate::clipboard::Clip;
        // 1+2/3: the fraction counts as one.
        let mut m = typed(&[Key::D1, Key::Plus, Key::D2, Key::Divide, Key::D3, Key::Right]);
        assert_eq!(m.cursor(), (0, 3));
        m.key(Key::Shift);
        m.key(Key::Left);
        assert_eq!(m.selected(), "2/3");
        m.key(Key::Left);
        assert_eq!(m.selected(), "+2/3", "the arrows alone go on");
        let mut sys = System::default();
        assert!(m.clip(Clip::Cut, &mut sys));
        assert_eq!((sys.clipboard.as_str(), m.to_linear().as_str()), ("+2/3", "1"));
        // Pasted back: a fraction again, in 2D.
        assert!(m.clip(Clip::Paste, &mut sys));
        assert_eq!(m.to_linear(), "1+2/3");
        assert!(matches!(m.items().last(), Some(Item::Frac(..))));
        // Inside a numerator: only that row; Shift+Up selects to its start.
        let mut m = typed(&[Key::D1, Key::D2, Key::Divide, Key::D3]);
        m.key(Key::Up); // the numerator
        m.key(Key::Right); // at its end
        m.key(Key::Shift);
        m.key(Key::Up);
        assert_eq!(m.selected(), "12");
        assert!(m.clip(Clip::Copy, &mut sys));
        assert_eq!(sys.clipboard, "12");
        assert!(!m.selecting(), "copy ends the selection");
        // Esc ends a selection; then it is the app's.
        let mut m = typed(&[Key::D1, Key::D2]);
        m.key(Key::Shift);
        m.key(Key::Left);
        assert_eq!(m.key(Key::Esc), Input::Changed);
        assert_eq!(m.key(Key::Esc), Input::Unhandled(Key::Esc));
        // Typing replaces; Backspace deletes.
        let mut m = typed(&[Key::D1, Key::D2, Key::D3]);
        for k in [Key::Shift, Key::Left, Key::Left, Key::D9] {
            m.key(k);
        }
        assert_eq!(m.to_linear(), "19");
        for k in [Key::Shift, Key::Up, Key::Backspace] {
            m.key(k);
        }
        assert!(m.is_empty());
        // Nothing selected: copy takes the whole expression, cut empties it.
        let mut m = typed(&[Key::D1, Key::Divide, Key::D2]);
        assert!(m.clip(Clip::Copy, &mut sys));
        assert_eq!(sys.clipboard, "1/2");
        assert!(m.clip(Clip::Cut, &mut sys) && m.is_empty());
        assert!(!m.clip(Clip::Copy, &mut sys), "nothing to copy");
        // A paste next to a number keeps its meaning (brackets): 2 then 1/3.
        let mut m = typed(&[Key::D2]);
        m.paste("1/3");
        assert_eq!(m.to_linear(), "2(1/3)");
    }

    #[test]
    fn the_selection_is_drawn_highlighted() {
        let sys = System::default();
        let lit = |m: &MathInput| {
            let mut fb = Framebuffer::new();
            m.draw(&mut fb, 10, 50, &sys);
            (0..120u32)
                .flat_map(|x| (30..70u32).map(move |y| (x, y)))
                .filter(|&(x, y)| fb.pixel(x, y) == Some(sys.theme.sel))
                .count()
        };
        let mut m = typed(&[Key::D1, Key::D2, Key::Divide, Key::D3, Key::Right]);
        let none = lit(&m); // the light theme's selection colour is its ink
        m.key(Key::Shift);
        m.key(Key::Left);
        assert!(lit(&m) > none + 20, "a highlight behind the fraction");
    }

    #[test]
    fn the_bracket_key_closes_a_bracket_at_its_end() {
        let m = typed(&[Key::Paren, Key::D1, Key::Plus, Key::D2, Key::Paren, Key::Multiply, Key::D3]);
        assert_eq!(m.to_linear(), "(1+2)*3");
        let m = typed(&[Key::Paren, Key::Paren, Key::D1]);
        assert_eq!(m.to_linear(), "((1))", "an empty bracket opens another");
        let m = typed(&[Key::Paren, Key::D2, Key::Plus, Key::Paren, Key::D1]);
        assert_eq!(m.to_linear(), "(2+(1))", "after an operator: a group");
    }

    /// Every place the cursor can be, in order (from the start, Right until the end).
    fn places(m: &mut MathInput) -> Vec<(Vec<(usize, u8)>, usize)> {
        m.path.clear();
        m.pos = 0;
        let mut out = vec![(m.path.clone(), m.pos)];
        loop {
            m.key(Key::Right);
            let p = (m.path.clone(), m.pos);
            if out.last() == Some(&p) {
                return out;
            }
            out.push(p);
        }
    }

    /// Where the caret is drawn: its column and its lowest pixel (the end of a row and the end
    /// of an exponent at its end share a column; the row's caret reaches lower, to the line).
    fn caret_point(m: &MathInput, x: i32, base: i32) -> (i32, i32) {
        let sys = System::default();
        let mut fb = Framebuffer::new();
        m.draw(&mut fb, x, base, &sys);
        let (mut cx, mut ys) = (None, Vec::new());
        for y in 0..prisme_hal::HEIGHT {
            for xx in 0..crate::WIDTH_I as u32 {
                if fb.pixel(xx, y) == Some(sys.theme.accent) {
                    cx = Some(xx as i32);
                    ys.push(y as i32);
                }
            }
        }
        (cx.expect("a caret"), ys[ys.len() - 1])
    }

    #[test]
    fn tapping_the_caret_finds_its_place() {
        // Each place the keys can reach, tapped where its caret is drawn, is found again:
        // fractions, exponents, roots, nested brackets, empty slots.
        let exprs: &[&[Key]] = &[
            &[Key::D1, Key::D2, Key::Plus, Key::D3, Key::D4],
            &[Key::D1, Key::D2, Key::Divide, Key::D3, Key::Right, Key::Plus, Key::D4],
            &[Key::D2, Key::Pow, Key::D1, Key::D0, Key::Right, Key::Minus, Key::D1],
            &[Key::Shift, Key::Square, Key::D8, Key::Plus, Key::D1],
            &[Key::Paren, Key::D1, Key::Plus, Key::Paren, Key::D2, Key::Multiply, Key::D3],
            &[Key::Divide, Key::Divide, Key::D1],
            &[Key::D1, Key::Divide, Key::Paren, Key::D2, Key::Plus, Key::Xttn, Key::Pow, Key::D2],
        ];
        for keys in exprs {
            let mut m = typed(keys);
            for (path, pos) in places(&mut m) {
                m.path = path.clone();
                m.pos = pos;
                let (px, py) = caret_point(&m, 6, 120);
                m.key(Key::Shift);
                m.key(Key::Left); // somewhere else
                m.tap(6, 120, px, py);
                assert_eq!((&m.path, m.pos), (&path, pos), "{} at ({px},{py})", m.to_linear());
            }
        }
    }

    /// The left edge and width of item `k` of the top row drawn at x = 6.
    fn span(m: &MathInput, k: usize) -> (i32, i32) {
        let x = 6 + m.root[..k].iter().map(|it| item_metrics(it, false).0).sum::<i32>();
        (x, item_metrics(&m.root[k], false).0)
    }

    #[test]
    fn taps_on_a_line() {
        let mut m = typed(&[Key::D1, Key::D2, Key::Plus, Key::D3]);
        let base = 120;
        m.tap(6, base, 0, base);
        assert_eq!(m.cursor(), (0, 0), "before the start: the start");
        m.tap(6, base, 300, base);
        assert_eq!(m.cursor(), (0, 4), "past the end: the end");
        let (x, w) = span(&m, 1);
        m.tap(6, base, x + 1, base - 3);
        assert_eq!(m.cursor(), (0, 1), "left half of the 2: before it");
        m.tap(6, base, x + w - 1, base - 3);
        assert_eq!(m.cursor(), (0, 2), "right half: after it");
        m.key(Key::D9);
        assert_eq!(m.to_linear(), "129+3", "typing goes where the tap put the cursor");
    }

    #[test]
    fn taps_in_a_fraction_and_an_exponent() {
        // 12/34 + 2^10
        let mut m = typed(&[
            Key::D1,
            Key::D2,
            Key::Divide,
            Key::D3,
            Key::D4,
            Key::Right,
            Key::Plus,
            Key::D2,
            Key::Pow,
            Key::D1,
        ]);
        let base = 120;
        let (fx, fw) = span(&m, 0);
        let bar = base - axis(false);
        m.tap(6, base, fx + fw / 2, bar - 4);
        assert_eq!(m.path, vec![(0, 0)], "above the bar: the numerator");
        m.tap(6, base, fx + fw / 2, bar + 4);
        assert_eq!(m.path, vec![(0, 1)], "below the bar: the denominator");
        m.key(Key::D7);
        assert_eq!(m.to_linear(), "12/374+2^1");
        let (sx, sw) = span(&m, 3);
        m.tap(6, base, sx + sw - 1, base - raise(false) - 2);
        assert_eq!((m.path.clone(), m.pos), (vec![(3, 0)], 1), "on the exponent: in it");
        m.tap(6, base, sx + sw - 1, base + 1);
        assert_eq!((m.path.clone(), m.pos), (vec![], 4), "on the line beside it: after it");
    }

    #[test]
    fn taps_in_nested_brackets() {
        // (1+(2·3))
        let mut m = typed(&[Key::Paren, Key::D1, Key::Plus, Key::Paren, Key::D2, Key::Multiply, Key::D3]);
        let base = 120;
        let (x, w) = span(&m, 0);
        m.tap(6, base, x, base - 3);
        assert_eq!(m.cursor(), (0, 0), "on the opening bracket's edge: before the group");
        m.tap(6, base, x + w - 1, base - 3);
        assert_eq!(m.cursor(), (0, 1), "on the closing bracket's edge: after it");
        // Just inside the inner bracket, right of its opening.
        let Item::Paren(inner) = &m.root[0] else { panic!() };
        let ix = x + 4 + inner[..2].iter().map(|it| item_metrics(it, false).0).sum::<i32>();
        m.tap(6, base, ix + 4, base - 3);
        assert_eq!((m.path.clone(), m.pos), (vec![(0, 0), (2, 0)], 0), "start of the inner group");
    }

    fn ch(s: &str) -> Vec<Item> {
        s.chars().map(Item::Ch).collect()
    }

    #[test]
    fn one_line_expressions_become_2d() {
        use Item::*;
        assert_eq!(structure("1/3"), vec![Frac(ch("1"), ch("3"))]);
        assert_eq!(structure("(1+2)/3^2"), vec![Frac(ch("1+2"), vec![Ch('3'), Sup(ch("2"))])]);
        assert_eq!(structure("2^(n+1)-1"), [vec![Ch('2'), Sup(ch("n+1"))], ch("-1")].concat());
        assert_eq!(structure("sqrt(2)/2"), vec![Frac(vec![Sqrt(ch("2"))], ch("2"))]);
        assert_eq!(
            structure("sin(x)/cos(x)"),
            vec![Frac([ch("sin"), vec![Paren(ch("x"))]].concat(), [ch("cos"), vec![Paren(ch("x"))]].concat())]
        );
        assert_eq!(structure("isqrt(4)"), [ch("isqrt"), vec![Paren(ch("4"))]].concat(), "not a root");
        // Left as typed: nothing before /, a signed exponent, an open bracket.
        assert_eq!(structure("/2"), ch("/2"));
        assert_eq!(structure("x^-1"), ch("x^-1"));
        assert_eq!(structure("(1/2"), [ch("("), vec![Frac(ch("1"), ch("2"))]].concat());
        assert_eq!(structure("[x=1,x=-1]"), ch("[x=1,x=-1]"));
    }

    #[test]
    fn structured_lines_mean_what_they_did() {
        // Same text back where nothing needed brackets; the same meaning otherwise.
        for (s, back) in [
            ("1/3+2", "1/3+2"),
            ("a/b/c", "(a/b)/c"),
            ("2x/3", "(2x)/3"),
            ("1/x^2", "1/(x^2)"),
            ("a-b/c*d", "a-b/c*d"),
            ("1E-3/2", "1E-3/2"),
            ("2^10-1/4", "2^10-1/4"),
            ("sqrt(8)/2", "(sqrt(8))/2"),
            ("x/2y", "x/2y"),
        ] {
            let mut m = MathInput::new();
            m.insert_linear(s);
            assert_eq!(m.to_linear(), back, "{s}");
        }
    }

    #[test]
    fn inserting_goes_at_the_cursor_and_keeps_the_meaning() {
        // "2+|*5": 1/3 goes in between, the cursor after it.
        let mut m = typed(&[Key::D2, Key::Plus, Key::Multiply, Key::D5, Key::Left, Key::Left]);
        m.insert_linear("1/3");
        assert_eq!(m.to_linear(), "2+1/3*5");
        m.key(Key::Minus);
        assert_eq!(m.to_linear(), "2+1/3-*5", "the cursor is after the fraction");
        // Before a number, the fraction is bracketed: 1/35 would be another number.
        let mut m = typed(&[Key::D2, Key::Plus, Key::D5, Key::Left]);
        m.insert_linear("1/3");
        assert_eq!(m.to_linear(), "2+(1/3)5");
        // A fraction after a number would read as one number: it goes in brackets.
        let mut m = typed(&[Key::D2]);
        m.insert_linear("1/3");
        assert_eq!(m.to_linear(), "2(1/3)");
        m.key(Key::D7);
        assert_eq!(m.to_linear(), "2(1/3)7", "typing goes on after it");
        let mut m = typed(&[Key::D5, Key::Left]);
        m.insert_linear("2^3");
        assert_eq!(m.to_linear(), "(2^3)5");
    }
}
