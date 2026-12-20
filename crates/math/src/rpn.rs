//! RPN stack. Level 1 (`x`) is the top.
//!
//! Every change can be undone, and every state is kept on a **timeline** you can go back to
//! ([`Rpn::revert`]). With [`Rpn::zero_fill`], missing levels count as 0 (`55 −` gives −55), so an
//! operation never fails for lack of arguments.

use alloc::string::String;
use alloc::vec::Vec;

use crate::{apply, checked, format, Ctx, Error};

/// A stack operation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    Add,
    Sub,
    Mul,
    Div,
    Pow,
    /// One-argument function on level 1, by name (see [`crate::apply`]).
    Func(&'static str),
    Swap,
    Drop,
    Dup,
    /// Rotate the top three: level 3 comes to level 1.
    Rot,
    Clear,
}

impl Op {
    /// How the operation is shown on the timeline.
    pub fn label(self) -> &'static str {
        match self {
            Op::Add => "+",
            Op::Sub => "-",
            Op::Mul => "*",
            Op::Div => "/",
            Op::Pow => "^",
            Op::Func(name) => name,
            Op::Swap => "SWAP",
            Op::Drop => "DROP",
            Op::Dup => "DUP",
            Op::Rot => "ROT",
            Op::Clear => "CLEAR",
        }
    }
}

/// One step of the timeline: what was done, and the stack after it.
#[derive(Clone, Debug, PartialEq)]
pub struct State {
    pub label: String,
    pub stack: Vec<f64>,
    /// What each level is, as an expression (see [`Rpn::exprs`]).
    pub exprs: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Rpn {
    stack: Vec<f64>,
    /// The expression behind each level, same length as `stack`: "3+4" for 7 made by 3 4 +.
    exprs: Vec<String>,
    undo: Vec<(Vec<f64>, Vec<String>)>,
    timeline: Vec<State>,
    /// Missing levels count as 0 instead of failing.
    pub zero_fill: bool,
}

impl Default for Rpn {
    fn default() -> Self {
        Self {
            stack: Vec::new(),
            exprs: Vec::new(),
            undo: Vec::new(),
            timeline: alloc::vec![State { label: "start".into(), stack: Vec::new(), exprs: Vec::new() }],
            zero_fill: false,
        }
    }
}

const UNDO_DEPTH: usize = 32;
const TIMELINE_DEPTH: usize = 500;

impl Rpn {
    pub fn new() -> Self {
        Self::default()
    }

    /// Bottom to top; the last element is level 1.
    pub fn stack(&self) -> &[f64] {
        &self.stack
    }

    /// The expression of each level, bottom to top (same order as [`Self::stack`]).
    pub fn exprs(&self) -> &[String] {
        &self.exprs
    }

    /// Level `n` (1 = top).
    pub fn level(&self, n: usize) -> Option<f64> {
        self.stack.len().checked_sub(n).map(|i| self.stack[i])
    }

    fn save(&mut self) {
        if self.undo.len() == UNDO_DEPTH {
            self.undo.remove(0);
        }
        self.undo.push((self.stack.clone(), self.exprs.clone()));
    }

    fn record(&mut self, label: impl Into<String>) {
        if self.timeline.len() == TIMELINE_DEPTH {
            self.timeline.remove(0);
        }
        self.timeline.push(State { label: label.into(), stack: self.stack.clone(), exprs: self.exprs.clone() });
    }

    /// Every state so far, oldest first; the last one is the current stack.
    pub fn timeline(&self) -> &[State] {
        &self.timeline
    }

    pub fn push(&mut self, x: f64) {
        self.push_expr(x, &format(x));
    }

    /// Push a value with the expression it came from (what was typed: `2sqrt(3)`).
    pub fn push_expr(&mut self, x: f64, expr: &str) {
        self.save();
        self.stack.push(x);
        self.exprs.push(expr.into());
        self.record(expr);
    }

    /// Undo the last change. Returns false when there is nothing to undo.
    pub fn undo(&mut self) -> bool {
        match self.undo.pop() {
            Some((s, e)) => {
                self.stack = s;
                self.exprs = e;
                self.record("UNDO");
                true
            }
            None => false,
        }
    }

    /// Go back to timeline state `i`. The jump is itself a new step, so it can be undone and
    /// nothing later is lost.
    pub fn revert(&mut self, i: usize) -> bool {
        let Some(state) = self.timeline.get(i) else { return false };
        let (stack, exprs) = (state.stack.clone(), state.exprs.clone());
        self.save();
        self.stack = stack;
        self.exprs = exprs;
        self.record(alloc::format!("back to {}", i + 1));
        true
    }

    /// Apply `op`. On error the stack is unchanged.
    pub fn apply(&mut self, op: Op, ctx: &Ctx) -> Result<(), Error> {
        let n = self.stack.len();
        let need = match op {
            Op::Add | Op::Sub | Op::Mul | Op::Div | Op::Pow | Op::Swap => 2,
            Op::Func(_) | Op::Drop | Op::Dup => 1,
            Op::Rot => 3,
            Op::Clear => 0,
        };
        let mut next = self.stack.clone();
        let mut ex = self.exprs.clone();
        if n < need {
            if !self.zero_fill {
                return Err(Error::TooFewArguments);
            }
            // Missing levels are zeros below the stack.
            next.splice(0..0, core::iter::repeat(0.0).take(need - n));
            ex.splice(0..0, core::iter::repeat(String::from("0")).take(need - n));
        }
        let n = next.len();
        match op {
            Op::Add | Op::Sub | Op::Mul | Op::Div | Op::Pow => {
                let x = next.pop().unwrap_or_default();
                let y = next.pop().unwrap_or_default();
                let xe = ex.pop().unwrap_or_default();
                let ye = ex.pop().unwrap_or_default();
                ex.push(combine(op, &ye, &xe));
                let r = match op {
                    Op::Add => y + x,
                    Op::Sub => y - x,
                    Op::Mul => y * x,
                    Op::Div if x == 0.0 => return Err(if y == 0.0 { Error::Domain } else { Error::Infinite }),
                    Op::Div => y / x,
                    _ => libm::pow(y, x),
                };
                next.push(checked(r)?);
            }
            Op::Func(name) => {
                let x = next.pop().unwrap_or_default();
                next.push(apply(name, x, ctx)?);
                let xe = ex.pop().unwrap_or_default();
                ex.push(func_expr(name, &xe));
            }
            Op::Swap => {
                next.swap(n - 1, n - 2);
                ex.swap(n - 1, n - 2);
            }
            Op::Drop => {
                next.pop();
                ex.pop();
            }
            Op::Dup => {
                next.push(next[n - 1]);
                ex.push(ex[n - 1].clone());
            }
            Op::Rot => {
                let z = next.remove(n - 3);
                next.push(z);
                let ze = ex.remove(n - 3);
                ex.push(ze);
            }
            Op::Clear => {
                next.clear();
                ex.clear();
            }
        }
        self.save();
        self.stack = next;
        self.exprs = ex;
        self.record(op.label());
        Ok(())
    }
}

/// The operators at the top level of `e` (outside brackets); a leading minus counts as '-'.
fn top_ops(e: &str) -> Vec<char> {
    let mut depth = 0i32;
    let mut out = Vec::new();
    for (i, c) in e.char_indices() {
        match c {
            '(' | '[' => depth += 1,
            ')' | ']' => depth -= 1,
            '+' | '-' | '*' | '/' | '^' if depth == 0 => {
                // A minus right after 'E' is part of a number (1E-5).
                if c == '-'
                    && i > 0
                    && e[..i].ends_with(['E', 'e'])
                    && e[..i - 1].ends_with(|d: char| d.is_ascii_digit())
                {
                    continue;
                }
                out.push(c);
            }
            _ => {}
        }
    }
    out
}

fn wrap(e: &str) -> String {
    alloc::format!("({e})")
}

/// The expression for `y op x`, with brackets only where they are needed.
fn combine(op: Op, y: &str, x: &str) -> String {
    let has = |e: &str, ops: &[char]| top_ops(e).iter().any(|c| ops.contains(c));
    let sum = ['+', '-'];
    match op {
        Op::Add => alloc::format!("{y}+{}", if x.starts_with('-') { wrap(x) } else { x.into() }),
        Op::Sub => alloc::format!("{y}-{}", if has(x, &sum) { wrap(x) } else { x.into() }),
        Op::Mul => {
            let y = if has(y, &sum) { wrap(y) } else { y.into() };
            let x = if has(x, &sum) { wrap(x) } else { x.into() };
            alloc::format!("{y}*{x}")
        }
        Op::Div => {
            // Drawn as a fraction: the brackets only keep the parts together.
            let y = if has(y, &sum) { wrap(y) } else { y.into() };
            let x = if has(x, &['+', '-', '*', '/']) { wrap(x) } else { x.into() };
            alloc::format!("{y}/{x}")
        }
        _ => {
            let y = if !top_ops(y).is_empty() { wrap(y) } else { y.into() };
            let x = if !top_ops(x).is_empty() { wrap(x) } else { x.into() };
            alloc::format!("{y}^{x}")
        }
    }
}

/// `name(x)`, written the way it is typed (sq: x^2, alog: 10^x, neg: -x, inv: 1/x).
fn func_expr(name: &str, x: &str) -> String {
    let atom = top_ops(x).is_empty();
    match name {
        "sq" => alloc::format!("{}^2", if atom { x.into() } else { wrap(x) }),
        "alog" => alloc::format!("10^{}", if atom { x.into() } else { wrap(x) }),
        "neg" => alloc::format!("-{}", if atom { x.into() } else { wrap(x) }),
        "inv" => alloc::format!("1/{}", if atom { x.into() } else { wrap(x) }),
        _ => alloc::format!("{name}({x})"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rpn(values: &[f64]) -> Rpn {
        let mut r = Rpn::new();
        for &v in values {
            r.push(v);
        }
        r
    }

    #[test]
    fn arithmetic_uses_level_2_then_level_1() {
        let ctx = Ctx::default();
        let mut r = rpn(&[10.0, 4.0]);
        r.apply(Op::Sub, &ctx).unwrap();
        assert_eq!(r.stack(), [6.0]);
        let mut r = rpn(&[2.0, 10.0]);
        r.apply(Op::Pow, &ctx).unwrap();
        assert_eq!(r.stack(), [1024.0]);
    }

    #[test]
    fn stack_operations() {
        let ctx = Ctx::default();
        let mut r = rpn(&[1.0, 2.0, 3.0]);
        r.apply(Op::Swap, &ctx).unwrap();
        assert_eq!(r.stack(), [1.0, 3.0, 2.0]);
        r.apply(Op::Rot, &ctx).unwrap();
        assert_eq!(r.stack(), [3.0, 2.0, 1.0]);
        r.apply(Op::Dup, &ctx).unwrap();
        assert_eq!(r.level(1), Some(1.0));
        assert_eq!(r.level(4), Some(3.0));
        r.apply(Op::Drop, &ctx).unwrap();
        r.apply(Op::Clear, &ctx).unwrap();
        assert!(r.stack().is_empty());
    }

    #[test]
    fn functions_follow_the_angle_mode() {
        let mut r = rpn(&[30.0]);
        r.apply(Op::Func("sin"), &Ctx { degrees: true, ..Ctx::default() }).unwrap();
        assert!(libm::fabs(r.level(1).unwrap() - 0.5) < 1e-12);
    }

    #[test]
    fn zero_fill_treats_missing_levels_as_zero() {
        let ctx = Ctx::default();
        let mut r = rpn(&[55.0]);
        r.zero_fill = true;
        r.apply(Op::Sub, &ctx).unwrap();
        assert_eq!(r.stack(), [-55.0], "55 - gives -55");
        let mut r = Rpn { zero_fill: true, ..Rpn::new() };
        r.apply(Op::Add, &ctx).unwrap();
        assert_eq!(r.stack(), [0.0], "+ on an empty stack is 0 + 0");
        r.apply(Op::Swap, &ctx).unwrap();
        assert_eq!(r.stack(), [0.0, 0.0]);
    }

    #[test]
    fn timeline_records_every_step_and_revert_is_undoable() {
        let ctx = Ctx::default();
        let mut r = rpn(&[3.0, 4.0]);
        r.apply(Op::Add, &ctx).unwrap();
        r.push(10.0);
        r.apply(Op::Mul, &ctx).unwrap();
        let labels: Vec<&str> = r.timeline().iter().map(|s| s.label.as_str()).collect();
        assert_eq!(labels, ["start", "3", "4", "+", "10", "*"]);
        assert_eq!(r.stack(), [70.0]);
        // Back to the state after "+".
        assert!(r.revert(3));
        assert_eq!(r.stack(), [7.0]);
        assert_eq!(r.timeline().last().unwrap().label, "back to 4");
        // The later states are still there, and the revert itself can be undone.
        assert_eq!(r.timeline()[5].stack, [70.0]);
        r.undo();
        assert_eq!(r.stack(), [70.0]);
        assert!(!r.revert(99));
    }

    #[test]
    fn errors_leave_the_stack_alone_and_undo_works() {
        let ctx = Ctx::default();
        let mut r = rpn(&[5.0]);
        assert_eq!(r.apply(Op::Add, &ctx), Err(Error::TooFewArguments));
        r.push(0.0);
        assert_eq!(r.apply(Op::Div, &ctx), Err(Error::Infinite));
        assert_eq!(r.stack(), [5.0, 0.0]);
        r.apply(Op::Add, &ctx).unwrap();
        assert_eq!(r.stack(), [5.0]);
        assert!(r.undo());
        assert_eq!(r.stack(), [5.0, 0.0]);
        assert!(r.undo());
        assert!(r.undo());
        assert!(!r.undo(), "nothing left");
    }

    #[test]
    fn levels_keep_their_expressions() {
        let ctx = Ctx::default();
        let mut r = rpn(&[3.0, 4.0]);
        r.apply(Op::Add, &ctx).unwrap();
        assert_eq!(r.exprs(), ["3+4"]);
        assert_eq!(r.stack(), [7.0]);
        r.push(2.0);
        r.apply(Op::Mul, &ctx).unwrap();
        assert_eq!(r.exprs(), ["(3+4)*2"], "brackets only where needed");
        r.push(5.0);
        r.apply(Op::Swap, &ctx).unwrap();
        r.apply(Op::Div, &ctx).unwrap();
        assert_eq!(r.exprs(), ["5/((3+4)*2)"]);
        r.apply(Op::Func("sqrt"), &ctx).unwrap();
        assert_eq!(r.exprs(), ["sqrt(5/((3+4)*2))"]);
        r.undo();
        assert_eq!(r.exprs(), ["5/((3+4)*2)"], "undo brings the expression back");
        let mut r = rpn(&[2.0]);
        r.push_expr(1.0, "1-3/2");
        r.apply(Op::Sub, &ctx).unwrap();
        assert_eq!(r.exprs(), ["2-(1-3/2)"]);
        r.apply(Op::Func("sq"), &ctx).unwrap();
        assert_eq!(r.exprs(), ["(2-(1-3/2))^2"]);
        assert_eq!(top_ops("1.5E-5"), Vec::<char>::new(), "an exponent's minus is part of the number");
    }
}
