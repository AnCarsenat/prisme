//! Textbook entry: type maths in 2D, as on the HP Prime in Textbook mode.
//!
//! - `/` makes a fraction: what is just before the cursor (`12`, `x`, `(a+b)`, `sin(x)`) becomes
//!   the numerator and the cursor goes to the denominator; with nothing before, the cursor goes
//!   to an empty numerator.
//! - x^y opens a raised exponent; x² adds `²`; Shift+x² is a square root; ( ) and functions
//!   (`sin(`) are bracket templates. Empty places show as small boxes.
//! - ← → move through the structure (into and out of fractions, exponents, roots, brackets);
//!   ↑ ↓ move between numerator and denominator; Shift+← → go to the start/end of the line.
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

impl MathInput {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_empty(&self) -> bool {
        self.root.is_empty()
    }

    pub fn clear(&mut self) {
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

    /// Put an item at the cursor and move into its slot `s`.
    fn insert_and_enter(&mut self, it: Item, s: u8) {
        let pos = self.pos;
        self.row_mut().insert(pos, it);
        self.path.push((pos, s));
        self.pos = 0;
    }

    /// Type what a key produced (`7`, `sin()`, `^2`, `/`...).
    pub fn type_text(&mut self, t: &str) {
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
            Key::Left if shift => self.pos = 0,
            Key::Right if shift => self.pos = self.row().len(),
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
        let c = Colors { ink: sys.theme.ink, muted: sys.theme.muted, caret: sys.theme.accent };
        draw_row(fb, &self.root, x, base, false, &c, Some((&self.path, self.pos)), true);
    }
}

struct Colors {
    ink: Rgb565,
    muted: Rgb565,
    caret: Rgb565,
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
        draw_item(fb, it, cx, base, small, c, &child);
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
            let (nw, _, nd) = row_metrics(n, small, false);
            let (dw, du, _) = row_metrics(d, small, false);
            let bar = base - axis(small);
            line(fb, (x + 1, bar), (x + w - 2, bar));
            draw_row(fb, n, x + (w - nw) / 2, bar - 2 - nd, small, c, child(0), false);
            draw_row(fb, d, x + (w - dw) / 2, bar + 2 + du, small, c, child(1), false);
        }
        Item::Sup(r) => {
            draw_row(fb, r, x + 1, base - raise(small), true, c, child(0), false);
        }
        Item::Sqrt(r) => {
            let (w, u, d) = item_metrics(it, small);
            let (top, bottom) = (base - u, base + d - 1);
            line(fb, (x, base - 3), (x + 2, base - 4));
            line(fb, (x + 2, base - 4), (x + 4, bottom));
            line(fb, (x + 4, bottom), (x + 7, top));
            line(fb, (x + 7, top), (x + w - 1, top));
            draw_row(fb, r, x + 9, base, small, c, child(0), false);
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
            draw_row(fb, r, x + 4, base, small, c, child(0), false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn the_bracket_key_closes_a_bracket_at_its_end() {
        let m = typed(&[Key::Paren, Key::D1, Key::Plus, Key::D2, Key::Paren, Key::Multiply, Key::D3]);
        assert_eq!(m.to_linear(), "(1+2)*3");
        let m = typed(&[Key::Paren, Key::Paren, Key::D1]);
        assert_eq!(m.to_linear(), "((1))", "an empty bracket opens another");
        let m = typed(&[Key::Paren, Key::D2, Key::Plus, Key::Paren, Key::D1]);
        assert_eq!(m.to_linear(), "(2+(1))", "after an operator: a group");
    }
}
