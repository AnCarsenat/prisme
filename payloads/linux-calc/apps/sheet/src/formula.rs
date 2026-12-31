//! Formulas: `=A1*2`, `=SUM(B1:B10)/COUNT(B1:B10)`, `=IF(A1>0, "pos", "neg")`.
//!
//! The spelling is Calc's (`2pi`, `sin(30)` in the angle mode, `5E-3`, implicit
//! multiplication, the Home variables `A`..`Z`), with what a sheet adds:
//!
//! - cell references `B3`, absolute `$B$3`, `$B3`, `B$3`, and ranges `A1:C5`;
//! - functions of several arguments: `SUM`, `AVERAGE` (`MEAN`), `MIN`, `MAX`, `COUNT`,
//!   `COUNTA`, `PRODUCT`, `MEDIAN`, `STDEV`, `VAR`, `IF`, `AND`, `OR`, `NOT`, `ROUND`, `MOD`,
//!   `POWER`, `PI`; every one-argument function of Calc (`sqrt`, `ln`, `sin`...) through
//!   [`prisme_sdk::math::apply`];
//! - comparisons `= <> < > <= >=` (1 for true, 0 for false), `&` joining texts, `"text"`;
//! - items of the shared lists and matrices: `L1(3)`, `M2(1,2)` (from 1, as in Calc). A bare
//!   `L1` or `M2` is the cell of that name.
//!
//! Errors are values ([`CellErr`]) that flow through what uses them, as in other spreadsheets.

use prisme_sdk::math::{self, Ctx};
use prisme_sdk::prelude::*;

use crate::cell::{col_name, parse_col, Pos, Range, MAX_COLS, MAX_ROWS};

/// What went wrong in a cell; shown in the cell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CellErr {
    /// Division by zero (and overflow: Calc's "Division by 0 or overflow").
    Div0,
    /// A reference to a cell that is not there (deleted, or off the sheet).
    Ref,
    /// An unknown name, or a Home variable that is not set.
    Name,
    /// The wrong kind of value: text in arithmetic, a range where one number goes.
    Value,
    /// No real result: `sqrt(-1)`, `ln(0)`.
    Num,
    /// The cell depends on itself.
    Cycle,
    /// The formula cannot be read.
    Syntax,
    /// Not available: a list item or a matrix cell that is not there.
    NA,
}

impl CellErr {
    pub fn text(self) -> &'static str {
        match self {
            CellErr::Div0 => "#DIV/0!",
            CellErr::Ref => "#REF!",
            CellErr::Name => "#NAME?",
            CellErr::Value => "#VALUE!",
            CellErr::Num => "#NUM!",
            CellErr::Cycle => "#CYCLE!",
            CellErr::Syntax => "#SYNTAX!",
            CellErr::NA => "#N/A",
        }
    }

    /// One line for the help line: what the error means.
    pub fn why(self) -> &'static str {
        match self {
            CellErr::Div0 => "division by 0 or overflow",
            CellErr::Ref => "a cell it refers to was deleted or is off the sheet",
            CellErr::Name => "unknown name, or a Home variable not set",
            CellErr::Value => "wrong kind of value (text, or a range for one number)",
            CellErr::Num => "no real result",
            CellErr::Cycle => "it depends on itself",
            CellErr::Syntax => "the formula cannot be read",
            CellErr::NA => "no such list item or matrix cell",
        }
    }

    fn of_math(e: &math::Error) -> CellErr {
        match e {
            math::Error::Infinite => CellErr::Div0,
            math::Error::Domain => CellErr::Num,
            math::Error::UnknownName(_) => CellErr::Name,
            math::Error::Syntax(_) => CellErr::Syntax,
            math::Error::Arity(_) | math::Error::TooFewArguments => CellErr::Value,
        }
    }
}

/// What a cell holds once worked out.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Value {
    #[default]
    Empty,
    Num(f64),
    Text(String),
    Err(CellErr),
}

impl Value {
    /// The number, if it is one.
    pub fn number(&self) -> Option<f64> {
        match self {
            Value::Num(x) => Some(*x),
            _ => None,
        }
    }

    /// A number for arithmetic: empty is 0, text is #VALUE!.
    fn arith(&self) -> Result<f64, CellErr> {
        match self {
            Value::Num(x) => Ok(*x),
            Value::Empty => Ok(0.0),
            Value::Text(_) => Err(CellErr::Value),
            Value::Err(e) => Err(*e),
        }
    }
}

/// A reference to a cell; `$` parts do not move when the formula is copied.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ref {
    pub pos: Pos,
    pub abs_row: bool,
    pub abs_col: bool,
}

impl Ref {
    pub fn rel(pos: Pos) -> Self {
        Ref { pos, abs_row: false, abs_col: false }
    }

    /// `B3`, `$B$3`.
    pub fn text(&self) -> String {
        let d = |abs: bool| if abs { "$" } else { "" };
        format!("{}{}{}{}", d(self.abs_col), col_name(self.pos.col), d(self.abs_row), self.pos.row + 1)
    }
}

#[derive(Clone, Debug, PartialEq)]
enum Tok {
    Num(f64),
    Str(String),
    Ref(Ref),
    /// A word that looks like a reference past the sheet's edges (`AB1`, `A1000`).
    BadRef,
    Name(String),
    /// `L1(` or `M2(`: an item of a shared list or matrix (the bracket follows).
    Data(bool, usize),
    Op(char),
    Cmp(&'static str),
    Colon,
    Open,
    Close,
    Comma,
    Err(CellErr),
}

/// A token and where it is in the text (bytes).
struct Lexed {
    tok: Tok,
    start: usize,
    end: usize,
}

/// `$A$1`, `b3`: a reference (or a bad one), else `None` for a plain word.
fn read_ref(word: &str) -> Option<Tok> {
    let b = word.as_bytes();
    let mut i = 0;
    let abs_col = b.first() == Some(&b'$');
    i += abs_col as usize;
    let letters = i;
    while i < b.len() && b[i].is_ascii_alphabetic() {
        i += 1;
    }
    let col_text = &word[letters..i];
    if col_text.is_empty() || col_text.len() > 3 {
        return None;
    }
    let abs_row = b.get(i) == Some(&b'$');
    i += abs_row as usize;
    let digits = &word[i..];
    if digits.is_empty() || !digits.bytes().all(|d| d.is_ascii_digit()) {
        return None;
    }
    let row: usize = digits.parse().unwrap_or(0);
    let col = parse_col(col_text);
    match col {
        Some(c) if c < MAX_COLS && (1..=MAX_ROWS).contains(&row) && !digits.starts_with('0') => {
            Some(Tok::Ref(Ref { pos: Pos::new(row - 1, c), abs_row, abs_col }))
        }
        _ => Some(Tok::BadRef),
    }
}

const ERRORS: [CellErr; 8] = [
    CellErr::Div0,
    CellErr::Ref,
    CellErr::Name,
    CellErr::Value,
    CellErr::Num,
    CellErr::Cycle,
    CellErr::Syntax,
    CellErr::NA,
];

fn lex(src: &str) -> Result<Vec<Lexed>, usize> {
    let b = src.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let c = b[i] as char;
        let start = i;
        let tok = match c {
            ' ' => {
                i += 1;
                continue;
            }
            '0'..='9' | '.' => {
                while i < b.len() && (b[i].is_ascii_digit() || b[i] == b'.') {
                    i += 1;
                }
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
                let v: f64 = src[start..i].parse().map_err(|_| start)?;
                out.push(Lexed { tok: Tok::Num(v), start, end: i });
                continue;
            }
            'a'..='z' | 'A'..='Z' | '_' | '$' => {
                while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_' || b[i] == b'$') {
                    i += 1;
                }
                let word = &src[start..i];
                let next_open = src[i..].trim_start().starts_with('(');
                let tok = match word.as_bytes() {
                    [k @ (b'L' | b'M'), d @ b'0'..=b'9'] if next_open => Tok::Data(*k == b'M', (d - b'0') as usize),
                    _ => match read_ref(word) {
                        Some(t) => t,
                        None if word.contains('$') => return Err(start),
                        None => Tok::Name(word.into()),
                    },
                };
                out.push(Lexed { tok, start, end: i });
                continue;
            }
            '#' => {
                let rest = &src[i..];
                let e = ERRORS.iter().find(|e| rest.to_ascii_uppercase().starts_with(e.text())).ok_or(start)?;
                i += e.text().len();
                out.push(Lexed { tok: Tok::Err(*e), start, end: i });
                continue;
            }
            '"' => {
                let close = src[i + 1..].find('"').ok_or(start)?;
                let s = &src[i + 1..i + 1 + close];
                i += close + 2;
                out.push(Lexed { tok: Tok::Str(s.into()), start, end: i });
                continue;
            }
            '+' | '-' | '*' | '/' | '^' | '&' => Tok::Op(c),
            '=' => Tok::Cmp("="),
            '<' | '>' => {
                let two = match (c, b.get(i + 1)) {
                    ('<', Some(b'=')) => Some("<="),
                    ('<', Some(b'>')) => Some("<>"),
                    ('>', Some(b'=')) => Some(">="),
                    _ => None,
                };
                match two {
                    Some(op) => {
                        i += 1;
                        Tok::Cmp(op)
                    }
                    None if c == '<' => Tok::Cmp("<"),
                    None => Tok::Cmp(">"),
                }
            }
            ':' => Tok::Colon,
            '(' => Tok::Open,
            ')' => Tok::Close,
            ',' | ';' => Tok::Comma,
            _ => return Err(start),
        };
        i += 1;
        out.push(Lexed { tok, start, end: i });
    }
    Ok(out)
}

/// A parsed formula.
#[derive(Clone, Debug, PartialEq)]
pub enum Expr {
    Num(f64),
    Str(String),
    Err(CellErr),
    Ref(Ref),
    Range(Ref, Ref),
    /// `pi`, `e`, a Home variable, `TRUE`...
    Name(String),
    Neg(Box<Expr>),
    /// `+ - * / ^ &`.
    Bin(char, Box<Expr>, Box<Expr>),
    Cmp(&'static str, Box<Expr>, Box<Expr>),
    /// A function, its name in capitals.
    Call(String, Vec<Expr>),
    /// `L1(3)`, `M2(1,2)`: matrix?, which one, the indices.
    Data(bool, usize, Vec<Expr>),
}

struct Parser {
    toks: Vec<Lexed>,
    pos: usize,
    end: usize,
}

impl Parser {
    fn peek(&self) -> Option<&Tok> {
        self.toks.get(self.pos).map(|l| &l.tok)
    }

    fn at(&self) -> usize {
        self.toks.get(self.pos).map_or(self.end, |l| l.start)
    }

    fn eat(&mut self, t: &Tok) -> bool {
        if self.peek() == Some(t) {
            self.pos += 1;
            true
        } else {
            false
        }
    }

    fn compare(&mut self) -> Result<Expr, usize> {
        let mut v = self.concat()?;
        while let Some(Tok::Cmp(op)) = self.peek() {
            let op = *op;
            self.pos += 1;
            let r = self.concat()?;
            v = Expr::Cmp(op, Box::new(v), Box::new(r));
        }
        Ok(v)
    }

    fn concat(&mut self) -> Result<Expr, usize> {
        let mut v = self.additive()?;
        while self.eat(&Tok::Op('&')) {
            let r = self.additive()?;
            v = Expr::Bin('&', Box::new(v), Box::new(r));
        }
        Ok(v)
    }

    fn additive(&mut self) -> Result<Expr, usize> {
        let mut v = self.term()?;
        while let Some(Tok::Op(op @ ('+' | '-'))) = self.peek() {
            let op = *op;
            self.pos += 1;
            let r = self.term()?;
            v = Expr::Bin(op, Box::new(v), Box::new(r));
        }
        Ok(v)
    }

    fn term(&mut self) -> Result<Expr, usize> {
        let mut v = self.unary()?;
        loop {
            match self.peek() {
                Some(Tok::Op(op @ ('*' | '/'))) => {
                    let op = *op;
                    self.pos += 1;
                    let r = self.unary()?;
                    v = Expr::Bin(op, Box::new(v), Box::new(r));
                }
                // Implicit multiplication: 2pi, 3A1, 2(1+1).
                Some(Tok::Num(_) | Tok::Name(_) | Tok::Ref(_) | Tok::Open | Tok::Data(..)) => {
                    let r = self.power()?;
                    v = Expr::Bin('*', Box::new(v), Box::new(r));
                }
                _ => return Ok(v),
            }
        }
    }

    fn unary(&mut self) -> Result<Expr, usize> {
        match self.peek() {
            Some(Tok::Op('-')) => {
                self.pos += 1;
                Ok(Expr::Neg(Box::new(self.unary()?)))
            }
            Some(Tok::Op('+')) => {
                self.pos += 1;
                self.unary()
            }
            _ => self.power(),
        }
    }

    fn power(&mut self) -> Result<Expr, usize> {
        let base = self.primary()?;
        if self.eat(&Tok::Op('^')) {
            let exp = self.unary()?;
            return Ok(Expr::Bin('^', Box::new(base), Box::new(exp)));
        }
        Ok(base)
    }

    fn args(&mut self) -> Result<Vec<Expr>, usize> {
        // After "(".
        let mut args = Vec::new();
        if self.eat(&Tok::Close) {
            return Ok(args);
        }
        loop {
            args.push(self.compare()?);
            if self.eat(&Tok::Comma) {
                continue;
            }
            if self.eat(&Tok::Close) {
                return Ok(args);
            }
            return Err(self.at());
        }
    }

    fn primary(&mut self) -> Result<Expr, usize> {
        let at = self.at();
        let Some(tok) = self.peek().cloned() else { return Err(at) };
        self.pos += 1;
        match tok {
            Tok::Num(v) => Ok(Expr::Num(v)),
            Tok::Str(s) => Ok(Expr::Str(s)),
            Tok::Err(e) => Ok(Expr::Err(e)),
            Tok::BadRef => Ok(Expr::Err(CellErr::Ref)),
            Tok::Ref(a) => {
                if self.eat(&Tok::Colon) {
                    return match self.peek().cloned() {
                        Some(Tok::Ref(b)) => {
                            self.pos += 1;
                            Ok(Expr::Range(a, b))
                        }
                        Some(Tok::BadRef | Tok::Err(CellErr::Ref)) => {
                            self.pos += 1;
                            Ok(Expr::Err(CellErr::Ref))
                        }
                        _ => Err(self.at()),
                    };
                }
                Ok(Expr::Ref(a))
            }
            Tok::Data(m, k) => {
                if !self.eat(&Tok::Open) {
                    return Err(self.at());
                }
                Ok(Expr::Data(m, k, self.args()?))
            }
            Tok::Name(n) => {
                if self.eat(&Tok::Open) {
                    return Ok(Expr::Call(n.to_ascii_uppercase(), self.args()?));
                }
                Ok(Expr::Name(n))
            }
            Tok::Open => {
                let v = self.compare()?;
                if !self.eat(&Tok::Close) {
                    return Err(self.at());
                }
                Ok(v)
            }
            _ => Err(at),
        }
    }
}

/// Parse a formula's text (after its `=`). `Err` gives where it went wrong (bytes).
pub fn parse(src: &str) -> Result<Expr, usize> {
    let toks = lex(src)?;
    if toks.is_empty() {
        return Err(0);
    }
    let mut p = Parser { toks, pos: 0, end: src.len() };
    let v = p.compare()?;
    if p.pos != p.toks.len() {
        return Err(p.at());
    }
    Ok(v)
}

impl Expr {
    /// The cells and ranges it reads.
    pub fn refs(&self, out: &mut Vec<Range>) {
        match self {
            Expr::Ref(r) => out.push(Range::cell(r.pos)),
            Expr::Range(a, b) => out.push(Range::new(a.pos, b.pos)),
            Expr::Neg(a) => a.refs(out),
            Expr::Bin(_, a, b) | Expr::Cmp(_, a, b) => {
                a.refs(out);
                b.refs(out);
            }
            Expr::Call(_, args) | Expr::Data(_, _, args) => args.iter().for_each(|a| a.refs(out)),
            Expr::Num(_) | Expr::Str(_) | Expr::Err(_) | Expr::Name(_) => {}
        }
    }

    /// It reads something outside the sheet (a Home variable, a list, a matrix): worked out
    /// again whenever those may have changed.
    pub fn external(&self) -> bool {
        match self {
            Expr::Name(n) => math::var_index(n).is_some(),
            Expr::Data(..) => true,
            Expr::Neg(a) => a.external(),
            Expr::Bin(_, a, b) | Expr::Cmp(_, a, b) => a.external() || b.external(),
            Expr::Call(_, args) => args.iter().any(Expr::external),
            _ => false,
        }
    }
}

/// What a formula reads: the cells' values, the angle mode and Home variables, the shared
/// lists and matrices.
pub trait Env {
    fn value(&self, p: Pos) -> Value;
    fn ctx(&self) -> Ctx;
    /// Item `ix` (from 0) of list `k`, or cell (`ix[0]`, `ix[1]`) of matrix `k`.
    fn data(&self, matrix: bool, k: usize, ix: &[usize]) -> Result<f64, CellErr>;
}

/// A finite result, else the error.
fn fin(x: f64) -> Value {
    if x.is_finite() {
        Value::Num(x)
    } else {
        Value::Err(CellErr::Num)
    }
}

fn num(e: &Expr, env: &dyn Env) -> Result<f64, CellErr> {
    eval_scalar(e, env).arith()
}

/// Work a formula out. An empty cell referred to alone gives 0.
pub fn eval(e: &Expr, env: &dyn Env) -> Value {
    match eval_scalar(e, env) {
        Value::Empty => Value::Num(0.0),
        v => v,
    }
}

fn eval_scalar(e: &Expr, env: &dyn Env) -> Value {
    match e {
        Expr::Num(v) => Value::Num(*v),
        Expr::Str(s) => Value::Text(s.clone()),
        Expr::Err(e) => Value::Err(*e),
        Expr::Ref(r) => env.value(r.pos),
        Expr::Range(a, b) if a.pos == b.pos => env.value(a.pos),
        Expr::Range(..) => Value::Err(CellErr::Value),
        Expr::Name(n) => name(n, env),
        Expr::Neg(a) => match num(a, env) {
            Ok(x) => Value::Num(-x),
            Err(e) => Value::Err(e),
        },
        Expr::Bin('&', a, b) => {
            let (a, b) = (eval_scalar(a, env), eval_scalar(b, env));
            match (text_of(&a), text_of(&b)) {
                (Ok(x), Ok(y)) => Value::Text(x + &y),
                (Err(e), _) | (_, Err(e)) => Value::Err(e),
            }
        }
        Expr::Bin(op, a, b) => {
            let (x, y) = match (num(a, env), num(b, env)) {
                (Ok(x), Ok(y)) => (x, y),
                (Err(e), _) | (_, Err(e)) => return Value::Err(e),
            };
            match op {
                '+' => fin(x + y),
                '-' => fin(x - y),
                '*' => fin(x * y),
                '/' if y == 0.0 => Value::Err(CellErr::Div0),
                '/' => fin(x / y),
                _ => fin(libm::pow(x, y)),
            }
        }
        Expr::Cmp(op, a, b) => compare(op, &eval_scalar(a, env), &eval_scalar(b, env)),
        Expr::Call(f, args) => call(f, args, env),
        Expr::Data(m, k, args) => {
            let mut ix = Vec::new();
            for a in args {
                match num(a, env) {
                    Ok(v) if v >= 1.0 && v == libm::trunc(v) && v < 1e9 => ix.push(v as usize - 1),
                    Ok(_) => return Value::Err(CellErr::NA),
                    Err(e) => return Value::Err(e),
                }
            }
            if ix.len() != if *m { 2 } else { 1 } {
                return Value::Err(CellErr::Value);
            }
            match env.data(*m, *k, &ix) {
                Ok(v) => Value::Num(v),
                Err(e) => Value::Err(e),
            }
        }
    }
}

/// A value as text for `&`: numbers as Calc writes them.
fn text_of(v: &Value) -> Result<String, CellErr> {
    match v {
        Value::Empty => Ok(String::new()),
        Value::Num(x) => Ok(math::format(*x)),
        Value::Text(s) => Ok(s.clone()),
        Value::Err(e) => Err(*e),
    }
}

fn name(n: &str, env: &dyn Env) -> Value {
    let ctx = env.ctx();
    if let Some(i) = math::var_index(n) {
        return match ctx.vars[i] {
            Some(v) => Value::Num(v),
            None => Value::Err(CellErr::Name),
        };
    }
    match n.to_ascii_lowercase().as_str() {
        "pi" => Value::Num(core::f64::consts::PI),
        "e" => Value::Num(core::f64::consts::E),
        "true" => Value::Num(1.0),
        "false" => Value::Num(0.0),
        _ => Value::Err(CellErr::Name),
    }
}

fn compare(op: &str, a: &Value, b: &Value) -> Value {
    use core::cmp::Ordering;
    let ord = match (a, b) {
        (Value::Err(e), _) | (_, Value::Err(e)) => return Value::Err(*e),
        (Value::Text(x), Value::Text(y)) => x.to_ascii_lowercase().cmp(&y.to_ascii_lowercase()),
        (Value::Text(x), Value::Empty) => x.as_str().cmp(""),
        (Value::Empty, Value::Text(y)) => "".cmp(y.as_str()),
        // Numbers before texts, as other spreadsheets sort them.
        (Value::Text(_), _) => Ordering::Greater,
        (_, Value::Text(_)) => Ordering::Less,
        (x, y) => {
            let (x, y) = (x.number().unwrap_or(0.0), y.number().unwrap_or(0.0));
            x.partial_cmp(&y).unwrap_or(Ordering::Equal)
        }
    };
    let yes = match op {
        "=" => ord == Ordering::Equal,
        "<>" => ord != Ordering::Equal,
        "<" => ord == Ordering::Less,
        ">" => ord == Ordering::Greater,
        "<=" => ord != Ordering::Greater,
        _ => ord != Ordering::Less,
    };
    Value::Num(if yes { 1.0 } else { 0.0 })
}

/// The values of the arguments, ranges spread out cell by cell. In a range (or a reference),
/// texts and empty cells are left out; an error stops it.
fn gather(args: &[Expr], env: &dyn Env, out: &mut Vec<Value>, keep_all: bool) -> Result<(), CellErr> {
    for a in args {
        let cells: Option<Range> = match a {
            Expr::Ref(r) => Some(Range::cell(r.pos)),
            Expr::Range(x, y) => Some(Range::new(x.pos, y.pos)),
            _ => None,
        };
        match cells {
            Some(r) => {
                for p in r.cells() {
                    match env.value(p) {
                        Value::Err(e) if !keep_all => return Err(e),
                        v @ Value::Num(_) => out.push(v),
                        v if keep_all => out.push(v),
                        _ => {}
                    }
                }
            }
            None => match eval_scalar(a, env) {
                Value::Err(e) if !keep_all => return Err(e),
                Value::Text(_) if !keep_all => return Err(CellErr::Value),
                Value::Empty if !keep_all => {}
                v => out.push(v),
            },
        }
    }
    Ok(())
}

fn numbers(args: &[Expr], env: &dyn Env) -> Result<Vec<f64>, CellErr> {
    let mut vals = Vec::new();
    gather(args, env, &mut vals, false)?;
    Ok(vals.iter().filter_map(Value::number).collect())
}

fn mean(v: &[f64]) -> Result<f64, CellErr> {
    if v.is_empty() {
        return Err(CellErr::Div0);
    }
    Ok(v.iter().sum::<f64>() / v.len() as f64)
}

fn variance(v: &[f64]) -> Result<f64, CellErr> {
    if v.len() < 2 {
        return Err(CellErr::Div0);
    }
    let m = mean(v)?;
    Ok(v.iter().map(|x| (x - m) * (x - m)).sum::<f64>() / (v.len() - 1) as f64)
}

/// Round half away from zero to `n` decimals (negative: tens, hundreds).
fn round_to(x: f64, n: f64) -> f64 {
    let n = libm::trunc(n).clamp(-15.0, 15.0);
    let f = libm::pow(10.0, n);
    // 2.345 * 100 is 234.49999999999997: nudge by a few ulps so halves written in decimal
    // round as they read.
    let y = x * f;
    libm::round(y + libm::fabs(y) * 4.0 * f64::EPSILON * if y < 0.0 { -1.0 } else { 1.0 }) / f
}

/// The functions the **fn** menu offers (typed with the cursor between the brackets), with
/// how they are called.
pub const FUNCTIONS: [(&str, &str); 19] = [
    ("SUM()", "SUM(range): the total"),
    ("AVERAGE()", "AVERAGE(range): the mean"),
    ("MIN()", "MIN(range)"),
    ("MAX()", "MAX(range)"),
    ("COUNT()", "COUNT(range): how many numbers"),
    ("COUNTA()", "COUNTA(range): how many filled"),
    ("PRODUCT()", "PRODUCT(range)"),
    ("MEDIAN()", "MEDIAN(range)"),
    ("STDEV()", "STDEV(range): sample deviation"),
    ("VAR()", "VAR(range): sample variance"),
    ("IF()", "IF(test, then, else)"),
    ("AND()", "AND(a, b, ...)"),
    ("OR()", "OR(a, b, ...)"),
    ("NOT()", "NOT(a)"),
    ("ROUND()", "ROUND(x, decimals)"),
    ("MOD()", "MOD(a, b)"),
    ("POWER()", "POWER(x, y)"),
    ("sqrt()", "sqrt(x), and Calc's functions"),
    ("abs()", "abs(x)"),
];

fn call(f: &str, args: &[Expr], env: &dyn Env) -> Value {
    let r = |res: Result<f64, CellErr>| match res {
        Ok(x) => fin(x),
        Err(e) => Value::Err(e),
    };
    let nums = || numbers(args, env);
    let arity = |lo: usize, hi: usize| (lo..=hi).contains(&args.len());
    match f {
        "SUM" => r(nums().map(|v| v.iter().sum())),
        "PRODUCT" => r(nums().map(|v| v.iter().product())),
        "AVERAGE" | "MEAN" => r(nums().and_then(|v| mean(&v))),
        "MIN" => r(nums().map(|v| if v.is_empty() { 0.0 } else { v.iter().copied().fold(f64::INFINITY, f64::min) })),
        "MAX" => {
            r(nums().map(|v| if v.is_empty() { 0.0 } else { v.iter().copied().fold(f64::NEG_INFINITY, f64::max) }))
        }
        "MEDIAN" => r(nums().and_then(|mut v| {
            if v.is_empty() {
                return Err(CellErr::Num);
            }
            v.sort_by(f64::total_cmp);
            let n = v.len();
            Ok(if n % 2 == 1 { v[n / 2] } else { (v[n / 2 - 1] + v[n / 2]) / 2.0 })
        })),
        "STDEV" => r(nums().and_then(|v| variance(&v)).map(libm::sqrt)),
        "VAR" => r(nums().and_then(|v| variance(&v))),
        "COUNT" | "COUNTA" => {
            let mut vals = Vec::new();
            let _ = gather(args, env, &mut vals, true);
            let n = vals
                .iter()
                .filter(|v| if f == "COUNT" { matches!(v, Value::Num(_)) } else { !matches!(v, Value::Empty) })
                .count();
            Value::Num(n as f64)
        }
        "AND" | "OR" => r(nums().and_then(|v| {
            if v.is_empty() {
                return Err(CellErr::Value);
            }
            let yes = if f == "AND" { v.iter().all(|x| *x != 0.0) } else { v.iter().any(|x| *x != 0.0) };
            Ok(yes as u8 as f64)
        })),
        "NOT" if arity(1, 1) => r(num(&args[0], env).map(|x| (x == 0.0) as u8 as f64)),
        "IF" if arity(2, 3) => match num(&args[0], env) {
            Ok(c) if c != 0.0 => eval(&args[1], env),
            Ok(_) => args.get(2).map_or(Value::Num(0.0), |a| eval(a, env)),
            Err(e) => Value::Err(e),
        },
        "ROUND" if arity(1, 2) => {
            let n = args.get(1).map_or(Ok(0.0), |a| num(a, env));
            r(num(&args[0], env).and_then(|x| Ok(round_to(x, n?))))
        }
        "MOD" if arity(2, 2) => r(num(&args[0], env).and_then(|a| {
            let b = num(&args[1], env)?;
            if b == 0.0 {
                return Err(CellErr::Div0);
            }
            Ok(a - b * libm::floor(a / b))
        })),
        "POWER" if arity(2, 2) => r(num(&args[0], env).and_then(|a| Ok(libm::pow(a, num(&args[1], env)?)))),
        "PI" if args.is_empty() => Value::Num(core::f64::consts::PI),
        "NOT" | "IF" | "ROUND" | "MOD" | "POWER" | "PI" => Value::Err(CellErr::Value),
        _ => {
            let lower = f.to_ascii_lowercase();
            if !math::FUNCTIONS.contains(&lower.as_str()) {
                return Value::Err(CellErr::Name);
            }
            if args.len() != 1 {
                return Value::Err(CellErr::Value);
            }
            match num(&args[0], env) {
                Ok(x) => match math::apply(&lower, x, &env.ctx()) {
                    Ok(y) => fin(y),
                    Err(e) => Value::Err(CellErr::of_math(&e)),
                },
                Err(e) => Value::Err(e),
            }
        }
    }
}

/// How references change when cells move.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shift {
    /// Copied (dr rows down, dc columns right): relative parts move, `$` parts stay.
    Offset(isize, isize),
    /// `n` rows inserted before row `at`: what is below moves down.
    InsertRows(usize, usize),
    /// Rows `at..at+n` deleted: references to them become #REF!, what is below moves up.
    DeleteRows(usize, usize),
    InsertCols(usize, usize),
    DeleteCols(usize, usize),
}

/// A shift along one axis: insert?, at, how many.
type Along = Option<(bool, usize, usize)>;

/// One coordinate (`row` or `col`) under a shift along its own axis.
fn moved(v: usize, abs: bool, along: Along, off: isize, max: usize) -> Option<usize> {
    let out = match along {
        None if abs => v as isize,
        None => v as isize + off,
        Some((true, at, n)) if v >= at => (v + n) as isize,
        Some((false, at, n)) if v >= at + n => (v - n) as isize,
        Some((false, at, _)) if v >= at => return None,
        Some(_) => v as isize,
    };
    (0..max as isize).contains(&out).then_some(out as usize)
}

impl Shift {
    /// (rows: insert?, at, n) and (cols: ...), and the offset.
    fn parts(self) -> (Along, Along, isize, isize) {
        match self {
            Shift::Offset(dr, dc) => (None, None, dr, dc),
            Shift::InsertRows(at, n) => (Some((true, at, n)), None, 0, 0),
            Shift::DeleteRows(at, n) => (Some((false, at, n)), None, 0, 0),
            Shift::InsertCols(at, n) => (None, Some((true, at, n)), 0, 0),
            Shift::DeleteCols(at, n) => (None, Some((false, at, n)), 0, 0),
        }
    }

    /// Where `r` points after the shift; `None`: nowhere (#REF!).
    pub fn apply(self, r: Ref) -> Option<Ref> {
        let (rows, cols, dr, dc) = self.parts();
        let row = moved(r.pos.row, r.abs_row, rows, dr, MAX_ROWS)?;
        let col = moved(r.pos.col, r.abs_col, cols, dc, MAX_COLS)?;
        Some(Ref { pos: Pos::new(row, col), ..r })
    }

    /// A range after the shift: deleting part of it shrinks it; deleting all of it is #REF!.
    pub fn apply_range(self, a: Ref, b: Ref) -> Option<(Ref, Ref)> {
        match self {
            Shift::DeleteRows(at, n) | Shift::DeleteCols(at, n) => {
                let rows = matches!(self, Shift::DeleteRows(..));
                let get = |r: &Ref| if rows { r.pos.row } else { r.pos.col };
                let (lo, hi) = (get(&a).min(get(&b)), get(&a).max(get(&b)));
                let new_lo = if lo < at {
                    lo
                } else if lo >= at + n {
                    lo - n
                } else {
                    at
                };
                let new_hi = if hi < at {
                    hi
                } else if hi >= at + n {
                    hi - n
                } else {
                    at.checked_sub(1)?
                };
                if new_hi < new_lo {
                    return None;
                }
                let set = |r: Ref, v: usize| {
                    let mut r = r;
                    if rows {
                        r.pos.row = v;
                    } else {
                        r.pos.col = v;
                    }
                    r
                };
                let a_lo = get(&a) <= get(&b);
                let (na, nb) = if a_lo { (new_lo, new_hi) } else { (new_hi, new_lo) };
                Some((set(a, na), set(b, nb)))
            }
            _ => Some((self.apply(a)?, self.apply(b)?)),
        }
    }
}

/// The formula text `src` (after its `=`) with its references moved by `shift`; references
/// that no longer point anywhere become `#REF!`. Text that cannot be read is left as it is.
pub fn rewrite(src: &str, shift: Shift) -> String {
    let Ok(toks) = lex(src) else { return src.into() };
    let mut out = String::with_capacity(src.len());
    let mut last = 0;
    let mut i = 0;
    while i < toks.len() {
        let Tok::Ref(a) = toks[i].tok else {
            i += 1;
            continue;
        };
        let range = match (toks.get(i + 1).map(|t| &t.tok), toks.get(i + 2).map(|t| &t.tok)) {
            (Some(Tok::Colon), Some(Tok::Ref(b))) => Some(*b),
            _ => None,
        };
        let (start, end, text) = match range {
            Some(b) => {
                let text = match shift.apply_range(a, b) {
                    Some((x, y)) => format!("{}:{}", x.text(), y.text()),
                    None => CellErr::Ref.text().into(),
                };
                let span = (toks[i].start, toks[i + 2].end, text);
                i += 3;
                span
            }
            None => {
                let text = shift.apply(a).map_or_else(|| CellErr::Ref.text().into(), |r| r.text());
                let span = (toks[i].start, toks[i].end, text);
                i += 1;
                span
            }
        };
        out.push_str(&src[last..start]);
        out.push_str(&text);
        last = end;
    }
    out.push_str(&src[last..]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::collections::BTreeMap;

    struct T {
        cells: BTreeMap<Pos, Value>,
        ctx: Ctx,
        list: Vec<f64>,
    }

    impl Env for T {
        fn value(&self, p: Pos) -> Value {
            self.cells.get(&p).cloned().unwrap_or_default()
        }
        fn ctx(&self) -> Ctx {
            self.ctx
        }
        fn data(&self, matrix: bool, k: usize, ix: &[usize]) -> Result<f64, CellErr> {
            if matrix || k != 1 {
                return Err(CellErr::NA);
            }
            self.list.get(ix[0]).copied().ok_or(CellErr::NA)
        }
    }

    fn env() -> T {
        let mut cells = BTreeMap::new();
        for (i, v) in [1.0, 2.0, 3.0, 4.0].iter().enumerate() {
            cells.insert(Pos::new(i, 0), Value::Num(*v));
        }
        cells.insert(Pos::new(0, 1), Value::Text("x".into()));
        cells.insert(Pos::new(1, 1), Value::Err(CellErr::Div0));
        let mut ctx = Ctx::default();
        ctx.vars[0] = Some(10.0);
        T { cells, ctx, list: vec![5.0, 6.0] }
    }

    fn ev(src: &str) -> Value {
        match parse(src) {
            Ok(e) => eval(&e, &env()),
            Err(_) => Value::Err(CellErr::Syntax),
        }
    }

    fn n(src: &str) -> f64 {
        match ev(src) {
            Value::Num(x) => x,
            other => panic!("{src}: {other:?}"),
        }
    }

    #[test]
    fn arithmetic_as_calc_spells_it() {
        assert_eq!(n("1+2*3"), 7.0);
        assert_eq!(n("-2^2"), -4.0);
        assert_eq!(n("2^3^2"), 512.0);
        assert_eq!(n("1.5E3"), 1500.0);
        assert!((n("2pi") - 2.0 * core::f64::consts::PI).abs() < 1e-12);
        assert_eq!(n("3(1+1)"), 6.0);
        assert_eq!(n("sqrt(16)+abs(-2)"), 6.0);
        assert_eq!(n("A+1"), 11.0, "the Home variable A");
        assert_eq!(ev("B"), Value::Err(CellErr::Name), "B is not set");
    }

    #[test]
    fn references_and_ranges() {
        assert_eq!(n("A1+A4"), 5.0);
        assert_eq!(n("a2*$A$3"), 6.0);
        assert_eq!(n("2A2"), 4.0, "implicit multiplication");
        assert_eq!(n("C9"), 0.0, "an empty cell is 0");
        assert_eq!(n("SUM(A1:A4)"), 10.0);
        assert_eq!(n("sum(A4:A1)"), 10.0, "corners in any order");
        assert_eq!(n("AVERAGE(A1:A4)"), 2.5);
        assert_eq!(n("MEAN(A1:A4, 10)"), 4.0);
        assert_eq!(n("MIN(A1:A4)") + n("MAX(A1:A4)"), 5.0);
        assert_eq!(n("COUNT(A1:B4)"), 4.0);
        assert_eq!(n("COUNTA(A1:B4)"), 6.0);
        assert_eq!(n("PRODUCT(A1:A4)"), 24.0);
        assert_eq!(n("MEDIAN(A1:A4)"), 2.5);
        assert!((n("STDEV(A1:A4)") - 1.2909944487358056).abs() < 1e-12);
        assert_eq!(n("SUM(A1, A1:A2, 3)"), 7.0);
        assert_eq!(ev("A1:A4"), Value::Err(CellErr::Value), "a range is not one number");
        assert_eq!(n("L1(2)"), 6.0, "a shared list's item");
        assert_eq!(ev("L1(3)"), Value::Err(CellErr::NA));
        assert_eq!(ev("L1"), Value::Num(0.0), "bare L1 is the cell");
    }

    #[test]
    fn logic_text_and_errors() {
        assert_eq!(n("IF(A1>0, 5, 6)"), 5.0);
        assert_eq!(n("IF(A1<>1, 5, 6)"), 6.0);
        assert_eq!(n("IF(0, 1)"), 0.0);
        assert_eq!(ev("IF(A1>=1, \"yes\", \"no\")"), Value::Text("yes".into()));
        assert_eq!(ev("IF(1, 2, 1/0)"), Value::Num(2.0), "only the branch taken");
        assert_eq!(n("AND(1, A1)") + n("OR(0, 0)") + n("NOT(0)"), 2.0);
        assert_eq!(ev("B1&\"y\"&A2"), Value::Text("xy2".into()));
        assert_eq!(n("B1=\"X\""), 1.0, "texts compare without case");
        assert_eq!(n("ROUND(2.345, 2)"), 2.35);
        assert_eq!(n("ROUND(-2.5)"), -3.0);
        assert_eq!(n("MOD(-7, 3)"), 2.0);
        assert_eq!(n("POWER(2, 10)"), 1024.0);
        assert_eq!(ev("1/0"), Value::Err(CellErr::Div0));
        assert_eq!(ev("MOD(1, 0)"), Value::Err(CellErr::Div0));
        assert_eq!(ev("sqrt(-1)"), Value::Err(CellErr::Num));
        assert_eq!(ev("ln(0)"), Value::Err(CellErr::Num));
        assert_eq!(ev("B1+1"), Value::Err(CellErr::Value), "text in arithmetic");
        assert_eq!(ev("B2+1"), Value::Err(CellErr::Div0), "errors flow on");
        assert_eq!(ev("SUM(A1:B4)"), Value::Err(CellErr::Div0));
        assert_eq!(ev("FOO(1)"), Value::Err(CellErr::Name));
        assert_eq!(ev("AB1"), Value::Err(CellErr::Ref), "off the sheet");
        assert_eq!(ev("#REF!+1"), Value::Err(CellErr::Ref));
        assert_eq!(ev("AVERAGE(C1:C3)"), Value::Err(CellErr::Div0));
        assert!(parse("1+").is_err());
        assert!(parse("SUM(A1:)").is_err());
        assert!(parse("A$").is_err());
        assert!(parse("\"open").is_err());
    }

    #[test]
    fn what_a_formula_reads() {
        let mut out = Vec::new();
        parse("SUM(A1:B3)+C4*A").unwrap().refs(&mut out);
        assert_eq!(out, vec![Range::parse("A1:B3").unwrap(), Range::parse("C4").unwrap()]);
        assert!(parse("C4*A").unwrap().external());
        assert!(parse("L1(2)").unwrap().external());
        assert!(!parse("C4*2").unwrap().external());
    }

    #[test]
    fn references_move_with_copies_and_inserts() {
        let off = Shift::Offset(1, 1);
        assert_eq!(rewrite("A1+$A$1+$A1+A$1", off), "B2+$A$1+$A2+B$1");
        assert_eq!(rewrite("SUM(A1:A3)*2", Shift::Offset(0, 2)), "SUM(C1:C3)*2");
        assert_eq!(rewrite("A1", Shift::Offset(-1, 0)), "#REF!");
        assert_eq!(rewrite("L1(2)+L1", off), "L1(2)+M2", "a list item is not a cell");
        assert_eq!(rewrite("A1+A5", Shift::InsertRows(2, 1)), "A1+A6");
        assert_eq!(rewrite("$A$5", Shift::InsertRows(0, 2)), "$A$7", "inserts move absolute ones too");
        assert_eq!(rewrite("A1+A3+A5", Shift::DeleteRows(2, 1)), "A1+#REF!+A4");
        assert_eq!(rewrite("SUM(A1:A5)", Shift::DeleteRows(1, 2)), "SUM(A1:A3)", "a range shrinks");
        assert_eq!(rewrite("SUM(A2:A3)", Shift::DeleteRows(1, 2)), "SUM(#REF!)");
        assert_eq!(rewrite("SUM(A3:A5)", Shift::DeleteRows(2, 1)), "SUM(A3:A4)");
        assert_eq!(rewrite("SUM(B1:D1)", Shift::DeleteCols(1, 1)), "SUM(B1:C1)");
        assert_eq!(rewrite("SUM(B1:D1)", Shift::InsertCols(2, 1)), "SUM(B1:E1)", "an insert inside grows it");
        assert_eq!(rewrite("1+", off), "1+", "left as it is when it cannot be read");
        assert_eq!(ev("SUM(#REF!)"), Value::Err(CellErr::Ref));
    }
}
