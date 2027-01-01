//! The computer algebra engine behind the CAS app (ADR-0004, ADR-0005).
//!
//! [`Cas`] is what the app needs: evaluate one command (`factor(x^2-1)`, `solve(x^2=2,x)`,
//! `diff(sin(x)^2,x)`, `int(1/x,x)`) with the calculator's settings, and get text back. The
//! engine is **Giac**, the same one HP's firmware uses, in a newer release; it is linked
//! through a small C++ shim when the `giac` feature is on ([`giac::Giac`]). Without it,
//! [`Unavailable`] answers every request with an explanation, so the rest of Pr1sme builds and
//! runs anywhere.

#![no_std]

extern crate alloc;
#[cfg(feature = "giac")]
extern crate std;

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

#[cfg(feature = "giac")]
pub mod giac;

/// Settings a CAS evaluation depends on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Settings {
    /// Trigonometry in degrees.
    pub degrees: bool,
    /// Approximate (decimal) results instead of exact ones.
    pub approx: bool,
}

/// A computer algebra engine.
pub trait Cas {
    /// Evaluate one command. `Ok` is the result as text (Giac syntax: `2*x+1`, `[x=1,x=-1]`),
    /// `Err` an error message.
    fn eval(&mut self, input: &str, settings: Settings) -> Result<String, String>;

    /// Name and version, for About and the status line.
    fn name(&self) -> String;

    /// What the engine printed while evaluating the last command (Giac's warnings, such as
    /// `Warning : using implicit multiplication for (x+1)(x-1)`), then forgotten; empty if
    /// nothing. Engines never print to stderr: the app shows these.
    fn take_notes(&mut self) -> String {
        String::new()
    }

    /// The variables and functions defined so far (`a:=5`, `f(x):=x^2`), as (name, value).
    fn variables(&mut self) -> Vec<(String, String)> {
        let Ok(list) = self.eval("VARS(1)", Settings::default()) else { return Vec::new() };
        let inner = list.trim().trim_start_matches('[').trim_end_matches(']');
        let mut out = Vec::new();
        let mut depth = 0i32;
        let mut start = 0;
        let bytes: Vec<char> = inner.chars().collect();
        for (i, c) in bytes.iter().enumerate() {
            match c {
                '(' | '[' => depth += 1,
                ')' | ']' => depth -= 1,
                ',' if depth == 0 => {
                    out.push(bytes[start..i].iter().collect::<String>());
                    start = i + 1;
                }
                _ => {}
            }
        }
        if start < bytes.len() {
            out.push(bytes[start..].iter().collect::<String>());
        }
        out.into_iter()
            .filter_map(|p| p.split_once('=').map(|(n, v)| (String::from(n.trim()), String::from(v.trim()))))
            .collect()
    }

    /// Values of `expr` at `n + 1` evenly spaced points of `var` from `a` to `b`, for plots;
    /// `None` where it is undefined. One engine call: Giac's `seq`.
    fn sample(&mut self, expr: &str, var: &str, a: f64, b: f64, n: usize) -> Result<Vec<Option<f64>>, String> {
        let cmd = format!("seq(evalf(subst({expr},{var}=({a})+k*(({b})-({a}))/{n})),k,0,{n})");
        let out = self.eval(&cmd, Settings { degrees: false, approx: true })?;
        let inner = out.trim().trim_start_matches('[').trim_end_matches(']');
        let values: Vec<Option<f64>> =
            inner.split(',').map(|v| v.trim().parse::<f64>().ok().filter(|x| x.is_finite())).collect();
        if values.len() != n + 1 {
            return Err(format!("cannot plot {expr}"));
        }
        Ok(values)
    }
}

/// Stand-in when no engine is built in.
#[derive(Clone, Copy, Debug, Default)]
pub struct Unavailable;

impl Cas for Unavailable {
    fn eval(&mut self, _: &str, _: Settings) -> Result<String, String> {
        Err(if cfg!(target_arch = "wasm32") {
            "the CAS is not available in the browser yet".into()
        } else {
            "no CAS engine in this build (build with the giac feature)".into()
        })
    }

    fn name(&self) -> String {
        "none".into()
    }
}

/// The engine this build has: Giac when compiled in, otherwise [`Unavailable`].
pub fn engine() -> alloc::boxed::Box<dyn Cas> {
    #[cfg(feature = "giac")]
    {
        alloc::boxed::Box::new(giac::Giac::new())
    }
    #[cfg(not(feature = "giac"))]
    {
        alloc::boxed::Box::new(Unavailable)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unavailable_explains_itself() {
        let mut c = Unavailable;
        let e = c.eval("factor(x^2-1)", Settings::default()).unwrap_err();
        assert!(e.contains("giac"));
    }
}
