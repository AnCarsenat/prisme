//! Textbook notation: an expression drawn in 2D, as on the HP Prime's textbook entry mode —
//! stacked fractions, raised exponents, radicals, parentheses that grow with their content,
//! a centred dot for multiplication, π.
//!
//! [`layout`] turns a parsed expression into a box tree with metrics (width, height above and
//! below the baseline); [`Lay::draw`] paints it. Parentheses are added only where precedence
//! needs them: `(1+2)/3` is a plain fraction, `(1+2)·3` keeps its brackets.

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;

use embedded_graphics::pixelcolor::Rgb565;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::{Line, PrimitiveStyle, Rectangle};
use prisme_hal::Framebuffer;
use prisme_math::Node;

use crate::{fill, icons};

/// A laid-out box. `up` and `down` are pixels above and below the baseline.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lay {
    kind: Kind,
    pub w: i32,
    pub up: i32,
    pub down: i32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Kind {
    Text(String, bool),
    Pi(bool),
    Gap,
    Dot(bool),
    Row(Vec<Lay>),
    Frac(Box<Lay>, Box<Lay>, bool),
    Sup(Box<Lay>, Box<Lay>),
    Sqrt(Box<Lay>),
    Paren(Box<Lay>),
    Abs(Box<Lay>),
    /// Square brackets: a list or vector, or around a matrix.
    Bracket(Box<Lay>),
    /// Rows of cells; column widths and row (up, down) computed at layout.
    Matrix(Vec<Vec<Lay>>, Vec<i32>, Vec<(i32, i32)>),
}

/// Space between matrix columns and rows.
const COL_GAP: i32 = 8;
const ROW_GAP: i32 = 2;

const PI_BIG: icons::Bitmap = &["#######", ".#...#.", ".#...#.", ".#...#.", ".#...#.", "#....##"];
const PI_SMALL: icons::Bitmap = &["#####", ".#.#.", ".#.#.", ".#.#.", "#..##"];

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

/// Height of the fraction bar and multiplication dot above the baseline (the maths axis).
fn axis(small: bool) -> i32 {
    line_height(small) / 3
}

impl Lay {
    fn text(s: impl Into<String>, small: bool) -> Lay {
        let s: String = s.into();
        let (w, up, down) = if small {
            (
                crate::font::small_advance(&s),
                crate::font::SMALL_BASELINE,
                crate::font::SMALL_CH - crate::font::SMALL_BASELINE,
            )
        } else {
            (crate::font::advance(&s), crate::font::BASELINE, crate::font::CH - crate::font::BASELINE)
        };
        Lay { kind: Kind::Text(s, small), w, up, down }
    }

    fn pi(small: bool) -> Lay {
        let bm = if small { PI_SMALL } else { PI_BIG };
        let (_, up, down) = glyph_metrics('p', small);
        Lay { kind: Kind::Pi(small), w: bm[0].len() as i32 + 2, up, down }
    }

    fn gap() -> Lay {
        Lay { kind: Kind::Gap, w: 2, up: 0, down: 0 }
    }

    fn dot(small: bool) -> Lay {
        Lay { kind: Kind::Dot(small), w: if small { 4 } else { 6 }, up: 0, down: 0 }
    }

    fn row(items: Vec<Lay>) -> Lay {
        let w = items.iter().map(|l| l.w).sum();
        let up = items.iter().map(|l| l.up).max().unwrap_or(0);
        let down = items.iter().map(|l| l.down).max().unwrap_or(0);
        Lay { kind: Kind::Row(items), w, up, down }
    }

    fn frac(num: Lay, den: Lay, small: bool) -> Lay {
        let a = axis(small);
        Lay {
            w: num.w.max(den.w) + 6,
            up: a + 2 + num.up + num.down,
            down: den.up + den.down + 2 - a,
            kind: Kind::Frac(Box::new(num), Box::new(den), small),
        }
    }

    fn sup(base: Lay, exp: Lay) -> Lay {
        let shift = base.up - 3;
        Lay {
            w: base.w + exp.w + 1,
            up: base.up.max(shift + exp.up),
            down: base.down.max(exp.down - shift),
            kind: Kind::Sup(Box::new(base), Box::new(exp)),
        }
    }

    fn sqrt(inner: Lay) -> Lay {
        Lay { w: inner.w + 10, up: inner.up + 3, down: inner.down + 1, kind: Kind::Sqrt(Box::new(inner)) }
    }

    fn paren(inner: Lay) -> Lay {
        Lay { w: inner.w + 8, up: inner.up + 1, down: inner.down + 1, kind: Kind::Paren(Box::new(inner)) }
    }

    fn abs(inner: Lay) -> Lay {
        Lay { w: inner.w + 6, up: inner.up + 1, down: inner.down + 1, kind: Kind::Abs(Box::new(inner)) }
    }

    fn bracket(inner: Lay) -> Lay {
        Lay { w: inner.w + 8, up: inner.up + 1, down: inner.down + 1, kind: Kind::Bracket(Box::new(inner)) }
    }

    fn matrix(rows: Vec<Vec<Lay>>) -> Lay {
        let cols = rows.iter().map(|r| r.len()).max().unwrap_or(0);
        let widths: Vec<i32> =
            (0..cols).map(|c| rows.iter().filter_map(|r| r.get(c)).map(|l| l.w).max().unwrap_or(0)).collect();
        let heights: Vec<(i32, i32)> = rows
            .iter()
            .map(|r| (r.iter().map(|l| l.up).max().unwrap_or(0), r.iter().map(|l| l.down).max().unwrap_or(0)))
            .collect();
        let w = widths.iter().sum::<i32>() + COL_GAP * (cols as i32 - 1).max(0);
        let h = heights.iter().map(|(u, d)| u + d).sum::<i32>() + ROW_GAP * (rows.len() as i32 - 1).max(0);
        // Centred on the maths axis, like a fraction.
        let up = h / 2 + axis(false);
        Lay { w, up, down: h - up, kind: Kind::Matrix(rows, widths, heights) }
    }

    /// Height of the whole box.
    pub fn height(&self) -> i32 {
        self.up + self.down
    }

    /// Paint with the left edge at `x` and the baseline at `base`.
    pub fn draw(&self, fb: &mut Framebuffer, x: i32, base: i32, color: Rgb565) {
        let stroke = PrimitiveStyle::with_stroke(color, 1);
        let line = |fb: &mut Framebuffer, a: (i32, i32), b: (i32, i32)| {
            let _ = Line::new(Point::new(a.0, a.1), Point::new(b.0, b.1)).into_styled(stroke).draw(fb);
        };
        match &self.kind {
            Kind::Text(s, small) => {
                if *small {
                    crate::font::draw_small(fb, s, x, base - crate::font::SMALL_BASELINE, color);
                } else {
                    crate::font::draw(fb, s, x, base - crate::font::BASELINE, color);
                }
            }
            Kind::Pi(small) => {
                let bm = if *small { PI_SMALL } else { PI_BIG };
                icons::draw(fb, bm, Point::new(x + 1, base - bm.len() as i32), color, color);
            }
            Kind::Gap => {}
            Kind::Dot(small) => {
                let s = if *small { 1 } else { 2 };
                fill(
                    fb,
                    Rectangle::new(Point::new(x + self.w / 2 - 1, base - axis(*small) - 1), Size::new(s, s)),
                    color,
                );
            }
            Kind::Row(items) => {
                let mut cx = x;
                for it in items {
                    it.draw(fb, cx, base, color);
                    cx += it.w;
                }
            }
            Kind::Frac(num, den, small) => {
                let bar = base - axis(*small);
                line(fb, (x + 1, bar), (x + self.w - 2, bar));
                num.draw(fb, x + (self.w - num.w) / 2, bar - 2 - num.down, color);
                den.draw(fb, x + (self.w - den.w) / 2, bar + 2 + den.up, color);
            }
            Kind::Sup(b, e) => {
                b.draw(fb, x, base, color);
                e.draw(fb, x + b.w + 1, base - (b.up - 3), color);
            }
            Kind::Sqrt(inner) => {
                let (top, bottom) = (base - self.up, base + inner.down);
                line(fb, (x, base - 3), (x + 2, base - 4));
                line(fb, (x + 2, base - 4), (x + 4, bottom));
                line(fb, (x + 4, bottom), (x + 7, top));
                line(fb, (x + 7, top), (x + self.w - 1, top));
                inner.draw(fb, x + 9, base, color);
            }
            // One line tall: the font's own curved brackets read better than drawn ones.
            Kind::Paren(inner)
                if inner.up <= crate::font::BASELINE && inner.down <= crate::font::CH - crate::font::BASELINE =>
            {
                let y = base - crate::font::BASELINE;
                crate::font::draw(fb, "(", x + 1, y, color);
                inner.draw(fb, x + 4, base, color);
                crate::font::draw(fb, ")", x + self.w - 4, y, color);
            }
            Kind::Paren(inner) => {
                let (top, bottom) = (base - self.up, base + self.down - 1);
                let r = x + self.w - 1;
                line(fb, (x + 3, top), (x + 1, top + 2));
                line(fb, (x + 1, top + 2), (x + 1, bottom - 2));
                line(fb, (x + 1, bottom - 2), (x + 3, bottom));
                line(fb, (r - 3, top), (r - 1, top + 2));
                line(fb, (r - 1, top + 2), (r - 1, bottom - 2));
                line(fb, (r - 1, bottom - 2), (r - 3, bottom));
                inner.draw(fb, x + 4, base, color);
            }
            Kind::Bracket(inner) => {
                let (top, bottom) = (base - self.up, base + self.down - 1);
                let r = x + self.w - 1;
                line(fb, (x + 1, top), (x + 1, bottom));
                line(fb, (x + 1, top), (x + 3, top));
                line(fb, (x + 1, bottom), (x + 3, bottom));
                line(fb, (r - 1, top), (r - 1, bottom));
                line(fb, (r - 3, top), (r - 1, top));
                line(fb, (r - 3, bottom), (r - 1, bottom));
                inner.draw(fb, x + 4, base, color);
            }
            Kind::Matrix(rows, widths, heights) => {
                let mut y = base - self.up;
                for (r, (up, down)) in rows.iter().zip(heights) {
                    let mut cx = x;
                    for (c, cell) in r.iter().enumerate() {
                        // Cells centred in their column.
                        cell.draw(fb, cx + (widths[c] - cell.w) / 2, y + up, color);
                        cx += widths[c] + COL_GAP;
                    }
                    y += up + down + ROW_GAP;
                }
            }
            Kind::Abs(inner) => {
                let (top, bottom) = (base - self.up, base + self.down - 1);
                line(fb, (x + 1, top), (x + 1, bottom));
                line(fb, (x + self.w - 2, top), (x + self.w - 2, bottom));
                inner.draw(fb, x + 3, base, color);
            }
        }
    }
}

/// Split `s` at its top-level commas (outside any brackets).
fn split_top(s: &str) -> Vec<&str> {
    let mut depth = 0i32;
    let mut parts = Vec::new();
    let mut start = 0;
    for (i, c) in s.char_indices() {
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            ',' if depth == 0 => {
                parts.push(&s[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    parts.push(&s[start..]);
    parts
}

/// `s` without one pair of outer square brackets, if they enclose all of it.
fn unbracket(s: &str) -> Option<&str> {
    let inner = s.strip_prefix('[')?.strip_suffix(']')?;
    let mut depth = 0i32;
    for c in inner.chars() {
        match c {
            '[' => depth += 1,
            ']' => {
                depth -= 1;
                if depth < 0 {
                    return None; // "[a],[b]": the outer brackets are not one pair
                }
            }
            _ => {}
        }
    }
    (depth == 0).then_some(inner)
}

/// A result as the CAS gives it, in textbook form: expressions as [`layout`], and also lists
/// and vectors in square brackets, matrices as a grid, equations `lhs = rhs`. `None` when
/// a part does not read as maths (it is then shown as text).
pub fn display(s: &str) -> Option<Lay> {
    let s = s.trim();
    if let Some(inner) = unbracket(s) {
        if inner.trim().is_empty() {
            return Some(Lay::bracket(Lay::text(" ", false)));
        }
        let items = split_top(inner);
        // A matrix: every item a list, all the same length (2 or more rows).
        let rows: Option<Vec<Vec<&str>>> = items.iter().map(|it| unbracket(it.trim()).map(split_top)).collect();
        if let Some(rows) = rows.filter(|r| r.len() >= 2 && r.iter().all(|x| x.len() == r[0].len())) {
            let cells: Option<Vec<Vec<Lay>>> = rows.iter().map(|r| r.iter().map(|c| display(c)).collect()).collect();
            return Some(Lay::bracket(Lay::matrix(cells?)));
        }
        let mut parts = Vec::new();
        for (k, it) in items.iter().enumerate() {
            if k > 0 {
                parts.push(Lay::text(",", false));
                parts.push(Lay::gap());
            }
            parts.push(display(it)?);
        }
        return Some(Lay::bracket(Lay::row(parts)));
    }
    // One equation: both sides.
    let parts: Vec<&str> = s.splitn(2, '=').collect();
    if parts.len() == 2 && !s.contains("==") && !s.contains(":=") && !parts[0].ends_with(['<', '>', '!']) {
        let (l, r) = (display(parts[0])?, display(parts[1])?);
        return Some(Lay::row(alloc::vec![l, Lay::gap(), Lay::text("=", false), Lay::gap(), r]));
    }
    prisme_math::parse_display(s).ok().map(|n| layout(&n))
}

/// Binding strength, loosest first. Decides where parentheses are needed.
fn prec(n: &Node) -> u8 {
    match n {
        Node::Add(..) | Node::Sub(..) => 1,
        Node::Mul(..) | Node::Implicit(..) => 2,
        Node::Neg(..) => 3,
        Node::Pow(..) => 4,
        _ => 5,
    }
}

fn wrap(n: &Node, small: bool, needs: bool) -> Lay {
    let l = build(n, small);
    if needs {
        Lay::paren(l)
    } else {
        l
    }
}

fn op(a: Lay, sym: &str, b: Lay, small: bool) -> Lay {
    Lay::row(alloc::vec![a, Lay::gap(), Lay::text(sym, small), Lay::gap(), b])
}

fn build(n: &Node, small: bool) -> Lay {
    match n {
        Node::Num(_, text) => Lay::text(text.as_str(), small),
        Node::Name(name) if name == "pi" => Lay::pi(small),
        Node::Name(name) => Lay::text(name.as_str(), small),
        Node::Neg(a) => Lay::row(alloc::vec![Lay::text("-", small), wrap(a, small, prec(a) <= 2)]),
        Node::Add(a, b) => op(build(a, small), "+", wrap(b, small, matches!(**b, Node::Neg(_))), small),
        Node::Sub(a, b) => op(build(a, small), "-", wrap(b, small, prec(b) <= 1 || matches!(**b, Node::Neg(_))), small),
        Node::Mul(a, b) => Lay::row(alloc::vec![
            wrap(a, small, prec(a) < 2),
            Lay::dot(small),
            wrap(b, small, prec(b) <= 2 && !matches!(**b, Node::Pow(..))),
        ]),
        Node::Implicit(a, b) => {
            // Juxtaposition (2π, 3(x+1)); a dot only where digits would run together.
            let numeric =
                matches!(**b, Node::Num(..)) || matches!(&**b, Node::Pow(base, _) if matches!(**base, Node::Num(..)));
            let left = wrap(a, small, prec(a) < 2);
            let right = wrap(b, small, prec(b) < 2);
            if numeric {
                Lay::row(alloc::vec![left, Lay::dot(small), right])
            } else {
                Lay::row(alloc::vec![left, Lay::gap(), right])
            }
        }
        Node::Div(a, b) => Lay::frac(build(a, small), build(b, small), small),
        Node::Pow(a, b) => {
            let base = wrap(a, small, prec(a) < 5 || matches!(**a, Node::Div(..)));
            Lay::sup(base, build(b, true))
        }
        Node::Call(f, a) if f == "sqrt" => Lay::sqrt(build(a, small)),
        Node::Call(f, a) if f == "abs" => Lay::abs(build(a, small)),
        Node::Call(f, a) => Lay::row(alloc::vec![Lay::text(f.as_str(), small), Lay::paren(build(a, small))]),
    }
}

/// Lay out an expression in textbook notation at normal size.
pub fn layout(n: &Node) -> Lay {
    build(n, false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use prisme_math::parse;

    fn lay(s: &str) -> Lay {
        layout(&parse(s).unwrap())
    }

    #[test]
    fn fractions_are_taller_than_a_line_and_stack() {
        let line = lay("12");
        let f = lay("1/2");
        assert!(f.height() > 2 * line.height() - 6, "numerator and denominator stacked");
        assert!(f.w < lay("1+2").w, "a fraction is narrower than writing it inline");
    }

    #[test]
    fn brackets_only_where_needed() {
        assert!(!matches!(lay("(1+2)/3").kind, Kind::Paren(_)), "a fraction bar groups by itself");
        let Kind::Row(items) = lay("(1+2)*3").kind else { panic!() };
        assert!(matches!(items[0].kind, Kind::Paren(_)), "(1+2)·3 keeps its brackets");
        let Kind::Row(items) = lay("2*3^2").kind else { panic!() };
        assert!(matches!(items[2].kind, Kind::Sup(..)), "2·3² needs none");
    }

    #[test]
    fn exponents_are_raised_and_small() {
        let p = lay("2^10");
        assert!(p.up > lay("2").up, "the exponent rises above the line");
        let Kind::Sup(_, e) = &p.kind else { panic!() };
        assert!(matches!(e.kind, Kind::Text(_, true)), "exponents use the small font");
    }

    #[test]
    fn radicals_and_parens_grow_with_content() {
        assert!(lay("sqrt(1/2)").height() > lay("sqrt(2)").height());
        assert!(lay("sin(1/2)").height() > lay("sin(2)").height());
    }

    #[test]
    fn lists_matrices_and_equations() {
        let m = display("[[1,2],[3,4]]").expect("a matrix");
        assert!(matches!(&m.kind, Kind::Bracket(inner) if matches!(inner.kind, Kind::Matrix(..))));
        assert!(m.height() > display("[1,2]").unwrap().height(), "two rows are taller than a list");
        let l = display("[-sqrt(2),sqrt(2)]").expect("a list of roots");
        assert!(matches!(l.kind, Kind::Bracket(_)));
        let e = display("x=1/2").expect("an equation");
        assert!(matches!(e.kind, Kind::Row(_)));
        assert!(display("[x=1,x=2]").is_some());
        assert!(display("[[1,2],[3]]").is_some(), "ragged: a list of lists, not a matrix");
        assert!(display("[]").is_some());
        assert!(display("[a],[b]").is_none() || display("[a],[b]").is_some(), "never panics");
    }
}
