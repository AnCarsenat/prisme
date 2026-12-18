//! What a Symb line means, from how it is written — no mode to pick:
//!
//! | Written as | Kind | Variable |
//! |---|---|---|
//! | `sin(x)` or `y=sin(x)` | function | x |
//! | `r=2cos(3t)` | polar (t is θ) | t |
//! | `(cos(t), sin(t))` | parametric | t |
//! | `x^2+y^2=16` | implicit equation | x, y |
//! | `y<sin(x)`, `x^2+y^2>=4` | inequality (shaded) | x, y |

use alloc::string::{String, ToString};

use prisme_math::{parse, Ctx, Node};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rel {
    Lt,
    Le,
    Gt,
    Ge,
}

impl Rel {
    pub fn symbol(self) -> &'static str {
        match self {
            Rel::Lt => "<",
            Rel::Le => "<=",
            Rel::Gt => ">",
            Rel::Ge => ">=",
        }
    }

    /// Does `lhs - rhs` = `d` satisfy the relation?
    pub fn holds(self, d: f64) -> bool {
        match self {
            Rel::Lt => d < 0.0,
            Rel::Le => d <= 0.0,
            Rel::Gt => d > 0.0,
            Rel::Ge => d >= 0.0,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Equation {
    /// y = f(x)
    Function(Node),
    /// r = f(t), t the angle θ
    Polar(Node),
    /// (x(t), y(t))
    Parametric(Node, Node),
    /// lhs = rhs in x and y
    Implicit(Node, Node),
    /// lhs REL rhs in x and y, shaded where it holds
    Inequality(Node, Rel, Node),
}

impl Equation {
    pub fn kind(&self) -> &'static str {
        match self {
            Equation::Function(_) => "function",
            Equation::Polar(_) => "polar",
            Equation::Parametric(..) => "parametric",
            Equation::Implicit(..) => "implicit",
            Equation::Inequality(..) => "inequality",
        }
    }

    /// The variable the x t θ n key should type in this line.
    pub fn variable(&self) -> &'static str {
        match self {
            Equation::Polar(_) | Equation::Parametric(..) => "t",
            _ => "x",
        }
    }
}

/// Index of the first `needle` character at bracket depth 0.
fn top_level(s: &str, needles: &[char]) -> Option<usize> {
    let mut depth = 0i32;
    for (i, c) in s.char_indices() {
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            c if depth == 0 && needles.contains(&c) => return Some(i),
            _ => {}
        }
    }
    None
}

fn node(s: &str) -> Result<Node, String> {
    parse(s.trim()).map_err(|e| e.to_string())
}

/// Read a Symb line.
pub fn read(src: &str) -> Result<Equation, String> {
    let s: String = src.chars().filter(|c| !c.is_whitespace()).collect();
    if s.is_empty() {
        return Err("empty".into());
    }
    // Inequalities first: `<=` contains `=`.
    if let Some(i) = top_level(&s, &['<', '>']) {
        let (lhs, rest) = s.split_at(i);
        let (rel, rhs) = match (rest.as_bytes()[0], rest.as_bytes().get(1)) {
            (b'<', Some(b'=')) => (Rel::Le, &rest[2..]),
            (b'>', Some(b'=')) => (Rel::Ge, &rest[2..]),
            (b'<', _) => (Rel::Lt, &rest[1..]),
            _ => (Rel::Gt, &rest[1..]),
        };
        return Ok(Equation::Inequality(node(lhs)?, rel, node(rhs)?));
    }
    if let Some(i) = top_level(&s, &['=']) {
        let (lhs, rhs) = (&s[..i], &s[i + 1..]);
        return match lhs {
            "y" => Ok(Equation::Function(node(rhs)?)),
            "r" => Ok(Equation::Polar(node(rhs)?)),
            _ => Ok(Equation::Implicit(node(lhs)?, node(rhs)?)),
        };
    }
    // (x(t), y(t))
    if let Some(inner) = s.strip_prefix('(').and_then(|r| r.strip_suffix(')')) {
        if let Some(i) = top_level(inner, &[',']) {
            return Ok(Equation::Parametric(node(&inner[..i])?, node(&inner[i + 1..])?));
        }
    }
    Ok(Equation::Function(node(&s)?))
}

/// Evaluation context with the angle mode and the given variables.
pub fn ctx(degrees: bool, x: Option<f64>, y: Option<f64>, t: Option<f64>) -> Ctx {
    Ctx { degrees, x, y, t, ..Ctx::default() }
}

/// lhs − rhs at (x, y): zero on an implicit curve, signed for an inequality.
pub fn difference(lhs: &Node, rhs: &Node, x: f64, y: f64, degrees: bool) -> Option<f64> {
    let c = ctx(degrees, Some(x), Some(y), None);
    Some(lhs.eval(&c).ok()? - rhs.eval(&c).ok()?)
}

/// The angle t, in the unit the angle mode uses, as radians for cos/sin of polar curves.
pub fn radians(t: f64, degrees: bool) -> f64 {
    if degrees {
        t * core::f64::consts::PI / 180.0
    } else {
        t
    }
}

/// A full turn in the current angle unit: the default t range of polar and parametric curves.
pub fn full_turn(degrees: bool) -> f64 {
    if degrees {
        360.0
    } else {
        2.0 * core::f64::consts::PI
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kind(s: &str) -> &'static str {
        read(s).unwrap().kind()
    }

    #[test]
    fn kinds_from_how_lines_are_written() {
        assert_eq!(kind("sin(x)"), "function");
        assert_eq!(kind("y = x^2"), "function");
        assert_eq!(kind("r=2cos(3t)"), "polar");
        assert_eq!(kind("(cos(t), sin(t))"), "parametric");
        assert_eq!(kind("x^2+y^2=16"), "implicit");
        assert_eq!(kind("y<sin(x)"), "inequality");
        assert_eq!(kind("x^2+y^2>=4"), "inequality");
        assert_eq!(kind("(x+1)*2"), "function", "brackets alone are not parametric");
    }

    #[test]
    fn relations() {
        let Equation::Inequality(_, rel, _) = read("x<=y").unwrap() else { panic!() };
        assert_eq!(rel, Rel::Le);
        assert!(Rel::Le.holds(0.0) && !Rel::Lt.holds(0.0));
        assert!(read("").is_err());
        assert!(read("y=").is_err());
    }

    #[test]
    fn implicit_difference() {
        let Equation::Implicit(l, r) = read("x^2+y^2=25").unwrap() else { panic!() };
        assert_eq!(difference(&l, &r, 3.0, 4.0, false), Some(0.0));
        assert!(difference(&l, &r, 0.0, 0.0, false).unwrap() < 0.0);
    }
}
