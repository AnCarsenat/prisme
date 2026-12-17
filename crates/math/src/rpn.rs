//! RPN stack. Level 1 (`x`) is the top. Every change can be undone.

use alloc::vec::Vec;

use crate::{apply, checked, Ctx, Error};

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

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Rpn {
    stack: Vec<f64>,
    undo: Vec<Vec<f64>>,
}

const UNDO_DEPTH: usize = 32;

impl Rpn {
    pub fn new() -> Self {
        Self::default()
    }

    /// Bottom to top; the last element is level 1.
    pub fn stack(&self) -> &[f64] {
        &self.stack
    }

    /// Level `n` (1 = top).
    pub fn level(&self, n: usize) -> Option<f64> {
        self.stack.len().checked_sub(n).map(|i| self.stack[i])
    }

    fn save(&mut self) {
        if self.undo.len() == UNDO_DEPTH {
            self.undo.remove(0);
        }
        self.undo.push(self.stack.clone());
    }

    pub fn push(&mut self, x: f64) {
        self.save();
        self.stack.push(x);
    }

    /// Undo the last change. Returns false when there is nothing to undo.
    pub fn undo(&mut self) -> bool {
        match self.undo.pop() {
            Some(s) => {
                self.stack = s;
                true
            }
            None => false,
        }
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
        if n < need {
            return Err(Error::TooFewArguments);
        }
        let mut next = self.stack.clone();
        match op {
            Op::Add | Op::Sub | Op::Mul | Op::Div | Op::Pow => {
                let x = next.pop().unwrap_or_default();
                let y = next.pop().unwrap_or_default();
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
            }
            Op::Swap => next.swap(n - 1, n - 2),
            Op::Drop => {
                next.pop();
            }
            Op::Dup => next.push(next[n - 1]),
            Op::Rot => {
                let z = next.remove(n - 3);
                next.push(z);
            }
            Op::Clear => next.clear(),
        }
        self.save();
        self.stack = next;
        Ok(())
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
        r.apply(Op::Func("sin"), &Ctx { degrees: true, ans: 0.0 }).unwrap();
        assert!(libm::fabs(r.level(1).unwrap() - 0.5) < 1e-12);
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
}
