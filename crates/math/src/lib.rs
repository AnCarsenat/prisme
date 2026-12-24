//! Pr1sme numeric engine, shared by the Calc and Shell apps.
//!
//! - [`eval`]: algebraic expressions with the HP Prime's spelling (`sin(30)`, `2^3`, `5E-3`,
//!   implicit multiplication `2pi`), honouring the angle mode.
//! - [`Rpn`]: an RPN stack with SWAP/DROP/DUP/ROT/UNDO, a timeline of every state to go back to,
//!   and optional zero-filled empty levels.
//! - [`format`]: numbers as a calculator shows them (12 significant digits, `E` notation).
//!
//! This is the *numeric* engine. Symbolic algebra is Giac's job (ADR-0005).

#![no_std]

extern crate alloc;

mod expr;
mod format;
mod rpn;

pub use expr::{eval, parse, parse_display, parse_letters, var_index, Ctx, Node};
pub use format::{format, format_as, NumFormat};
pub use rpn::{Op, Rpn, State};

use alloc::string::String;

/// Why a calculation failed. Messages are short enough for one line of the screen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// Malformed input; the position (in characters) where it went wrong.
    Syntax(usize),
    UnknownName(String),
    /// Wrong number of arguments for a function.
    Arity(String),
    /// Result undefined (ln of a negative number, 0/0...).
    Domain,
    /// Division by zero or overflow.
    Infinite,
    /// Not enough values on the RPN stack.
    TooFewArguments,
}

impl core::fmt::Display for Error {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Error::Syntax(at) => write!(f, "Syntax error (character {})", at + 1),
            Error::UnknownName(n) => write!(f, "Unknown name: {n}"),
            Error::Arity(n) => write!(f, "Wrong number of arguments for {n}"),
            Error::Domain => f.write_str("Undefined result"),
            Error::Infinite => f.write_str("Division by 0 or overflow"),
            Error::TooFewArguments => f.write_str("Too few arguments"),
        }
    }
}

/// A finite result, or the error a non-finite one means.
pub(crate) fn checked(x: f64) -> Result<f64, Error> {
    if x.is_nan() {
        Err(Error::Domain)
    } else if x.is_infinite() {
        Err(Error::Infinite)
    } else {
        Ok(x)
    }
}

/// One-argument functions by name, shared by algebraic and RPN entry.
pub fn apply(name: &str, x: f64, ctx: &Ctx) -> Result<f64, Error> {
    let to_rad = |v: f64| if ctx.degrees { v * core::f64::consts::PI / 180.0 } else { v };
    let from_rad = |v: f64| if ctx.degrees { v * 180.0 / core::f64::consts::PI } else { v };
    // Trig of exact multiples (sin(180°), cos(90°)) gives ~1e-16 in floating point; the Prime
    // shows 0, so do we.
    let snap = |v: f64| if libm::fabs(v) < 1e-14 { 0.0 } else { v };
    let y = match name {
        "sin" => snap(libm::sin(to_rad(x))),
        "cos" => snap(libm::cos(to_rad(x))),
        "tan" => {
            let c = snap(libm::cos(to_rad(x)));
            if c == 0.0 {
                return Err(Error::Infinite);
            }
            snap(libm::sin(to_rad(x))) / c
        }
        "asin" => from_rad(libm::asin(x)),
        "acos" => from_rad(libm::acos(x)),
        "atan" => from_rad(libm::atan(x)),
        "sqrt" => libm::sqrt(x),
        "ln" => {
            if x <= 0.0 {
                return Err(Error::Domain);
            }
            libm::log(x)
        }
        "log" => {
            if x <= 0.0 {
                return Err(Error::Domain);
            }
            libm::log10(x)
        }
        "exp" => libm::exp(x),
        "sinh" => libm::sinh(x),
        "cosh" => libm::cosh(x),
        "tanh" => libm::tanh(x),
        "asinh" => libm::asinh(x),
        "acosh" => {
            if x < 1.0 {
                return Err(Error::Domain);
            }
            libm::acosh(x)
        }
        "atanh" => {
            if libm::fabs(x) >= 1.0 {
                return Err(Error::Domain);
            }
            libm::atanh(x)
        }
        "alog" => libm::pow(10.0, x),
        "abs" => libm::fabs(x),
        "floor" => libm::floor(x),
        "ceil" => libm::ceil(x),
        "round" => libm::round(x),
        "neg" => -x,
        "inv" => {
            if x == 0.0 {
                return Err(Error::Infinite);
            }
            1.0 / x
        }
        "sq" => x * x,
        _ => return Err(Error::UnknownName(name.into())),
    };
    checked(y)
}

/// Names [`apply`] accepts as functions in expressions.
pub const FUNCTIONS: [&str; 20] = [
    "sin", "cos", "tan", "asin", "acos", "atan", "sqrt", "ln", "log", "exp", "abs", "floor", "ceil", "round", "sinh",
    "cosh", "tanh", "asinh", "acosh", "atanh",
];
