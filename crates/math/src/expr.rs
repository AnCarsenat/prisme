//! Algebraic expressions: `+ - * / ^`, brackets, unary minus, `E` exponents, functions,
//! constants `pi`, `e`, `ans`, and implicit multiplication (`2pi`, `3(4+1)`, `2sin(30)`).
//!
//! Precedence, loosest first: `+ -`, `* /` and implicit multiplication, unary minus, `^`
//! (right-associative). So `-2^2 = -4` and `2^3^2 = 512`, as on the HP Prime.

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;

use crate::{apply, checked, Error, FUNCTIONS};

/// What an expression may depend on.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Ctx {
    /// Trigonometry in degrees (true) or radians (false).
    pub degrees: bool,
    /// Value of `ans`: the last result.
    pub ans: f64,
    /// Value of the variable `x`, when the expression is a function (Graph). `None`: `x` is an
    /// unknown name.
    pub x: Option<f64>,
    /// Value of `y` (implicit equations and inequalities in Graph).
    pub y: Option<f64>,
    /// Value of `t` (parametric curves; the angle θ of polar curves).
    pub t: Option<f64>,
    /// The Home variables A to Z (as on HP OS), set with `A:=5` or `5=>A`; `None`: not set.
    /// E, T, X and Y keep their meanings (e, and the graphing variables).
    pub vars: [Option<f64>; 26],
}

/// The index of Home variable `name` (A..Z except E, T, X, Y), if it is one.
pub fn var_index(name: &str) -> Option<usize> {
    let b = name.as_bytes();
    (b.len() == 1 && b[0].is_ascii_uppercase() && !b"ETXY".contains(&b[0])).then(|| (b[0] - b'A') as usize)
}

#[derive(Clone, Debug, PartialEq)]
enum Tok {
    Num(f64, String),
    Name(String),
    Op(char),
    Open,
    Close,
    Comma,
}

fn lex(src: &str) -> Result<Vec<(Tok, usize)>, Error> {
    let b = src.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let c = b[i] as char;
        let start = i;
        match c {
            ' ' => {
                i += 1;
                continue;
            }
            '0'..='9' | '.' => {
                while i < b.len() && (b[i].is_ascii_digit() || b[i] == b'.') {
                    i += 1;
                }
                // Exponent: capital E (the EEX key), optional sign, digits.
                if i < b.len() && b[i] == b'E' {
                    let mut j = i + 1;
                    if j < b.len() && (b[j] == b'-' || b[j] == b'+') {
                        j += 1;
                    }
                    if j < b.len() && b[j].is_ascii_digit() {
                        while j < b.len() && b[j].is_ascii_digit() {
                            j += 1;
                        }
                        i = j;
                    }
                }
                let text = &src[start..i];
                let v: f64 = text.parse().map_err(|_| Error::Syntax(start))?;
                out.push((Tok::Num(v, text.into()), start));
                continue;
            }
            'a'..='z' | 'A'..='Z' | '_' => {
                while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_') {
                    i += 1;
                }
                out.push((Tok::Name(src[start..i].into()), start));
                continue;
            }
            '+' | '-' | '*' | '/' | '^' => out.push((Tok::Op(c), start)),
            '(' => out.push((Tok::Open, start)),
            ')' => out.push((Tok::Close, start)),
            ',' => out.push((Tok::Comma, start)),
            _ => return Err(Error::Syntax(start)),
        }
        i += 1;
    }
    Ok(out)
}

/// A parsed expression. Kept as a tree so it can be both evaluated and drawn in textbook
/// notation (fractions, exponents, radicals).
#[derive(Clone, Debug, PartialEq)]
pub enum Node {
    /// A number as typed (the text is kept for display: `1.50` stays `1.50`).
    Num(f64, String),
    /// A constant or variable: `pi`, `e`, `ans`.
    Name(String),
    Neg(Box<Node>),
    Add(Box<Node>, Box<Node>),
    Sub(Box<Node>, Box<Node>),
    Mul(Box<Node>, Box<Node>),
    /// Multiplication written without a sign: `2pi`, `3(x+1)`.
    Implicit(Box<Node>, Box<Node>),
    Div(Box<Node>, Box<Node>),
    Pow(Box<Node>, Box<Node>),
    /// A one-argument function: `sin(x)`, `sqrt(x)`.
    Call(String, Box<Node>),
}

struct Parser {
    toks: Vec<(Tok, usize)>,
    pos: usize,
    end: usize,
    /// Display mode ([`parse_display`]): any name, any one-argument function, and `2*x` shown
    /// as `2x`. The tree is for drawing, not evaluating.
    display: bool,
    /// Letters mode ([`parse_letters`]): any single letter is a variable.
    letters: bool,
}

fn bx(n: Node) -> Box<Node> {
    Box::new(n)
}

impl Parser {
    fn peek(&self) -> Option<&Tok> {
        self.toks.get(self.pos).map(|(t, _)| t)
    }

    fn at(&self) -> usize {
        self.toks.get(self.pos).map_or(self.end, |&(_, p)| p)
    }

    fn expr(&mut self) -> Result<Node, Error> {
        let mut v = self.term()?;
        while let Some(Tok::Op(op @ ('+' | '-'))) = self.peek() {
            let op = *op;
            self.pos += 1;
            let r = self.term()?;
            v = if op == '+' { Node::Add(bx(v), bx(r)) } else { Node::Sub(bx(v), bx(r)) };
        }
        Ok(v)
    }

    fn term(&mut self) -> Result<Node, Error> {
        let mut v = self.unary()?;
        loop {
            match self.peek() {
                Some(Tok::Op('*')) => {
                    self.pos += 1;
                    let r = self.unary()?;
                    // In display mode a number times a name reads as juxtaposition: 2x, 3π.
                    let juxtapose = self.display
                        && matches!(v, Node::Num(..))
                        && matches!(r, Node::Name(_) | Node::Call(..) | Node::Pow(..));
                    v = if juxtapose { Node::Implicit(bx(v), bx(r)) } else { Node::Mul(bx(v), bx(r)) };
                }
                Some(Tok::Op('/')) => {
                    self.pos += 1;
                    v = Node::Div(bx(v), bx(self.unary()?));
                }
                // Implicit multiplication: a value followed by a number, a name or "(".
                Some(Tok::Num(..) | Tok::Name(_) | Tok::Open) => v = Node::Implicit(bx(v), bx(self.power()?)),
                _ => return Ok(v),
            }
        }
    }

    fn unary(&mut self) -> Result<Node, Error> {
        match self.peek() {
            Some(Tok::Op('-')) => {
                self.pos += 1;
                Ok(Node::Neg(bx(self.unary()?)))
            }
            Some(Tok::Op('+')) => {
                self.pos += 1;
                self.unary()
            }
            _ => self.power(),
        }
    }

    fn power(&mut self) -> Result<Node, Error> {
        let base = self.primary()?;
        if let Some(Tok::Op('^')) = self.peek() {
            self.pos += 1;
            let exp = self.unary()?; // right-associative, allows 2^-1
            return Ok(Node::Pow(bx(base), bx(exp)));
        }
        Ok(base)
    }

    fn primary(&mut self) -> Result<Node, Error> {
        let at = self.at();
        match self.toks.get(self.pos).map(|(t, _)| t.clone()) {
            Some(Tok::Num(v, text)) => {
                self.pos += 1;
                Ok(Node::Num(v, text))
            }
            Some(Tok::Open) => {
                self.pos += 1;
                let v = self.expr()?;
                self.close()?;
                Ok(v)
            }
            Some(Tok::Name(name)) => {
                self.pos += 1;
                let lower = name.to_ascii_lowercase();
                if FUNCTIONS.contains(&lower.as_str()) || lower == "round" {
                    if self.peek() != Some(&Tok::Open) {
                        return Err(Error::Syntax(self.at()));
                    }
                    self.pos += 1;
                    let x = self.expr()?;
                    if self.peek() == Some(&Tok::Comma) {
                        return Err(Error::Arity(lower));
                    }
                    self.close()?;
                    return Ok(Node::Call(lower, bx(x)));
                }
                if self.display && self.peek() == Some(&Tok::Open) {
                    self.pos += 1;
                    let x = self.expr()?;
                    if self.peek() == Some(&Tok::Comma) {
                        return Err(Error::Arity(name));
                    }
                    self.close()?;
                    return Ok(Node::Call(name, bx(x)));
                }
                if var_index(&name).is_some() {
                    return Ok(Node::Name(name));
                }
                match lower.as_str() {
                    "pi" | "e" | "ans" | "x" | "y" | "t" => Ok(Node::Name(lower)),
                    _ if self.display => Ok(Node::Name(name)),
                    _ if self.letters && name.len() == 1 => Ok(Node::Name(name)),
                    _ => Err(Error::UnknownName(name)),
                }
            }
            _ => Err(Error::Syntax(at)),
        }
    }

    fn close(&mut self) -> Result<(), Error> {
        if self.peek() == Some(&Tok::Close) {
            self.pos += 1;
            Ok(())
        } else {
            Err(Error::Syntax(self.at()))
        }
    }
}

/// Parse an algebraic expression into a tree.
pub fn parse(src: &str) -> Result<Node, Error> {
    parse_mode(src, false, false)
}

/// Parse an equation side for a solver: like [`parse`], and any other single letter (`a`, `k`)
/// is a variable too. Evaluate it with [`Node::eval_with`], which gives the letters values.
pub fn parse_letters(src: &str) -> Result<Node, Error> {
    parse_mode(src, false, true)
}

/// Parse for display only, e.g. a CAS answer: any name (`a`, `C_0`) and any one-argument
/// function are accepted, and `2*x` becomes `2x`. Fails on what textbook notation cannot show
/// (lists, several arguments); callers then show the text as is.
pub fn parse_display(src: &str) -> Result<Node, Error> {
    parse_mode(src, true, false)
}

fn parse_mode(src: &str, display: bool, letters: bool) -> Result<Node, Error> {
    let toks = lex(src)?;
    if toks.is_empty() {
        return Err(Error::Syntax(0));
    }
    let mut p = Parser { toks, pos: 0, end: src.len(), display, letters };
    let v = p.expr()?;
    if p.pos != p.toks.len() {
        return Err(Error::Syntax(p.at()));
    }
    Ok(v)
}

impl Node {
    /// Evaluate the tree.
    pub fn eval(&self, ctx: &Ctx) -> Result<f64, Error> {
        self.eval_with(ctx, &|_| None)
    }

    /// Evaluate the tree, asking `var` first for the value of every name (`Some`: its value;
    /// `None`: the usual meaning, from `ctx`).
    pub fn eval_with(&self, ctx: &Ctx, var: &dyn Fn(&str) -> Option<f64>) -> Result<f64, Error> {
        let v = match self {
            Node::Num(v, _) => *v,
            Node::Name(n) => match (var(n), n.as_str()) {
                (Some(v), _) => v,
                (_, "ans") => ctx.ans,
                (_, n) => match n {
                    "pi" => core::f64::consts::PI,
                    "e" => core::f64::consts::E,
                    "x" => ctx.x.ok_or_else(|| Error::UnknownName("x".into()))?,
                    "y" => ctx.y.ok_or_else(|| Error::UnknownName("y".into()))?,
                    "t" => ctx.t.ok_or_else(|| Error::UnknownName("t".into()))?,
                    v if var_index(v).is_some() => {
                        ctx.vars[var_index(v).unwrap_or(0)].ok_or_else(|| Error::UnknownName(v.into()))?
                    }
                    other => return Err(Error::UnknownName(other.into())),
                },
            },
            Node::Neg(a) => -a.eval_with(ctx, var)?,
            Node::Add(a, b) => a.eval_with(ctx, var)? + b.eval_with(ctx, var)?,
            Node::Sub(a, b) => a.eval_with(ctx, var)? - b.eval_with(ctx, var)?,
            Node::Mul(a, b) | Node::Implicit(a, b) => a.eval_with(ctx, var)? * b.eval_with(ctx, var)?,
            Node::Div(a, b) => {
                let (n, d) = (a.eval_with(ctx, var)?, b.eval_with(ctx, var)?);
                if d == 0.0 {
                    return Err(if n == 0.0 { Error::Domain } else { Error::Infinite });
                }
                n / d
            }
            Node::Pow(a, b) => libm::pow(a.eval_with(ctx, var)?, b.eval_with(ctx, var)?),
            Node::Call(f, a) => return apply(f, a.eval_with(ctx, var)?, ctx),
        };
        checked(v)
    }
}

/// Evaluate an algebraic expression.
pub fn eval(src: &str, ctx: &Ctx) -> Result<f64, Error> {
    parse(src)?.eval(ctx)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rad(s: &str) -> Result<f64, Error> {
        eval(s, &Ctx::default())
    }

    fn deg(s: &str) -> Result<f64, Error> {
        eval(s, &Ctx { degrees: true, ..Ctx::default() })
    }

    fn close(a: f64, b: f64) -> bool {
        libm::fabs(a - b) < 1e-12
    }

    #[test]
    fn arithmetic_and_precedence() {
        assert_eq!(rad("2+3*4"), Ok(14.0));
        assert_eq!(rad("(2+3)*4"), Ok(20.0));
        assert_eq!(rad("-2^2"), Ok(-4.0));
        assert_eq!(rad("2^3^2"), Ok(512.0));
        assert_eq!(rad("2^-1"), Ok(0.5));
        assert_eq!(rad("10/4"), Ok(2.5));
        assert_eq!(rad("1.5E3"), Ok(1500.0));
        assert_eq!(rad("5E-3"), Ok(0.005));
    }

    #[test]
    fn implicit_multiplication() {
        assert!(close(rad("2pi").unwrap(), 2.0 * core::f64::consts::PI));
        assert_eq!(rad("3(4+1)"), Ok(15.0));
        assert_eq!(rad("(1+1)(2+2)"), Ok(8.0));
    }

    #[test]
    fn angle_mode_matters() {
        assert!(close(deg("sin(30)").unwrap(), 0.5));
        assert_eq!(deg("sin(180)"), Ok(0.0), "exact multiples snap to zero");
        assert_eq!(deg("cos(90)"), Ok(0.0));
        assert!(close(rad("sin(pi/6)").unwrap(), 0.5));
        assert!(close(deg("asin(0.5)").unwrap(), 30.0));
        assert!(close(deg("atan(1)").unwrap(), 45.0));
        assert_eq!(deg("tan(90)"), Err(Error::Infinite));
    }

    #[test]
    fn functions_constants_ans() {
        assert_eq!(rad("sqrt(16)+abs(-2)"), Ok(6.0));
        assert!(close(rad("ln(e)").unwrap(), 1.0));
        assert_eq!(rad("log(1000)"), Ok(3.0));
        assert_eq!(eval("ans*2", &Ctx { ans: 21.0, ..Ctx::default() }), Ok(42.0));
        assert_eq!(rad("PI"), Ok(core::f64::consts::PI), "names are case-insensitive");
    }

    #[test]
    fn tree_shape() {
        let n = parse("(1+2)/3^2").unwrap();
        let Node::Div(num, den) = n else { panic!("expected a division: {n:?}") };
        assert!(matches!(*num, Node::Add(..)));
        assert!(matches!(*den, Node::Pow(..)));
        assert!(matches!(parse("2pi").unwrap(), Node::Implicit(..)));
        assert!(matches!(parse("-z").unwrap_err(), Error::UnknownName(_)));
    }

    #[test]
    fn display_mode_reads_cas_answers() {
        assert!(matches!(parse_display("2*a+b").unwrap(), Node::Add(..)));
        let Node::Add(l, _) = parse_display("2*a+b").unwrap() else { panic!() };
        assert!(matches!(*l, Node::Implicit(..)), "2*a shows as 2a");
        assert!(matches!(parse_display("sqrt(2)/2").unwrap(), Node::Div(..)));
        assert!(matches!(parse_display("erf(x)").unwrap(), Node::Call(..)));
        assert!(parse_display("[1,2]").is_err(), "lists fall back to text");
        assert!(parse("a+1").is_err(), "normal parsing still rejects unknown names");
    }

    #[test]
    fn variable_x() {
        let at = |x: f64| Ctx { x: Some(x), ..Ctx::default() };
        assert_eq!(eval("x^2+1", &at(3.0)), Ok(10.0));
        assert_eq!(eval("2x", &at(4.0)), Ok(8.0), "implicit multiplication");
        assert_eq!(eval("x", &Ctx::default()), Err(Error::UnknownName("x".into())), "no x outside functions");
    }

    #[test]
    fn errors() {
        assert_eq!(rad("1/0"), Err(Error::Infinite));
        assert_eq!(rad("0/0"), Err(Error::Domain));
        assert_eq!(rad("ln(-1)"), Err(Error::Domain));
        assert_eq!(rad("sqrt(-1)"), Err(Error::Domain));
        assert_eq!(rad("2+"), Err(Error::Syntax(2)));
        assert_eq!(rad("(2+3"), Err(Error::Syntax(4)));
        assert_eq!(rad("foo(2)"), Err(Error::UnknownName("foo".into())));
        assert_eq!(rad("sin(1,2)"), Err(Error::Arity("sin".into())));
        assert_eq!(rad("2$3"), Err(Error::Syntax(1)));
        assert_eq!(rad(""), Err(Error::Syntax(0)));
    }

    #[test]
    fn letters_are_variables_for_the_solver() {
        let n = parse_letters("k*a+X").unwrap();
        let v = |name: &str| match name {
            "k" => Some(2.0),
            "a" => Some(3.0),
            "x" => Some(1.0),
            _ => None,
        };
        assert_eq!(n.eval_with(&Ctx::default(), &v), Ok(7.0));
        assert_eq!(parse_letters("2e").unwrap().eval_with(&Ctx::default(), &v), Ok(2.0 * core::f64::consts::E));
        assert!(parse("k+1").is_err(), "plain parsing still rejects them");
        assert!(parse_letters("ab+1").is_err(), "only single letters");
    }

    #[test]
    fn home_variables() {
        let mut ctx = Ctx::default();
        assert_eq!(eval("A+1", &ctx), Err(Error::UnknownName("A".into())), "not set yet");
        ctx.vars[0] = Some(5.0);
        assert_eq!(eval("2A+1", &ctx), Ok(11.0));
        assert_eq!(var_index("E"), None, "E stays e");
        assert_eq!(var_index("Z"), Some(25));
        assert_eq!(var_index("AB"), None);
    }
}
