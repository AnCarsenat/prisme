//! An equation as typed in the Symbolic view: `X^2+Y^2=25`, or an expression meaning "= 0".

use alloc::collections::BTreeSet;
use alloc::string::{String, ToString};

use prisme_sdk::math::{parse_letters, var_index, Ctx, Node};

#[derive(Clone, Debug, PartialEq)]
pub struct Equation {
    pub lhs: Node,
    pub rhs: Node,
}

/// Read an equation: one `=` at most; without one the expression equals 0.
pub fn read(src: &str) -> Result<Equation, String> {
    let mut parts = src.split('=');
    let lhs = parts.next().unwrap_or("");
    let rhs = parts.next();
    if parts.next().is_some() {
        return Err("Only one =".into());
    }
    let side = |s: &str| parse_letters(s.trim()).map_err(|e| e.to_string());
    let lhs = side(lhs)?;
    let rhs = match rhs {
        Some(r) => side(r)?,
        None => Node::Num(0.0, "0".into()),
    };
    Ok(Equation { lhs, rhs })
}

/// Whether `name` (as the parser keeps it) is a variable: a Home variable, X, Y, T, or another
/// single letter. Not `pi`, `e` or `ans`.
pub fn is_variable(name: &str) -> bool {
    var_index(name).is_some() || matches!(name, "x" | "y" | "t") || (name.len() == 1 && name != "e")
}

/// How a variable is shown: the graphing variables in capitals, as on HP OS.
pub fn shown(name: &str) -> String {
    match name {
        "x" | "y" | "t" => name.to_ascii_uppercase(),
        _ => name.into(),
    }
}

fn collect(n: &Node, out: &mut BTreeSet<String>) {
    match n {
        Node::Name(v) if is_variable(v) => {
            out.insert(v.clone());
        }
        Node::Num(..) | Node::Name(_) => {}
        Node::Neg(a) | Node::Call(_, a) => collect(a, out),
        Node::Add(a, b)
        | Node::Sub(a, b)
        | Node::Mul(a, b)
        | Node::Implicit(a, b)
        | Node::Div(a, b)
        | Node::Pow(a, b) => {
            collect(a, out);
            collect(b, out);
        }
    }
}

impl Equation {
    /// The variables it uses, added to `out`.
    pub fn variables(&self, out: &mut BTreeSet<String>) {
        collect(&self.lhs, out);
        collect(&self.rhs, out);
    }

    /// Left side minus right side, with the variables' values from `var`; `None` where it is
    /// undefined.
    pub fn residual(&self, degrees: bool, var: &dyn Fn(&str) -> Option<f64>) -> Option<f64> {
        let ctx = Ctx { degrees, ..Ctx::default() };
        let l = self.lhs.eval_with(&ctx, var).ok()?;
        let r = self.rhs.eval_with(&ctx, var).ok()?;
        Some(l - r).filter(|v| v.is_finite())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec::Vec;

    fn vars(src: &str) -> Vec<String> {
        let mut s = BTreeSet::new();
        read(src).unwrap().variables(&mut s);
        let mut v: Vec<String> = s.into_iter().map(|v| shown(&v)).collect();
        v.sort();
        v
    }

    #[test]
    fn reads_both_forms() {
        let e = read("X^2=4").unwrap();
        assert_eq!(e.residual(false, &|_| Some(3.0)), Some(5.0));
        let e = read("X^2-4").unwrap();
        assert_eq!(e.residual(false, &|_| Some(3.0)), Some(5.0), "no = means = 0");
        assert!(read("X=1=2").is_err());
        assert!(read("X^2=").is_err());
        assert!(read("").is_err());
    }

    #[test]
    fn finds_the_variables() {
        assert_eq!(vars("V=L*W*H"), ["H", "L", "V", "W"]);
        assert_eq!(vars("x^2+2e*pi=k"), ["X", "k"], "e and pi are constants");
        assert_eq!(vars("sin(T)=A"), ["A", "T"]);
    }

    #[test]
    fn angle_mode_and_undefined_points() {
        let e = read("sin(X)=0.5").unwrap();
        let r = e.residual(true, &|_| Some(30.0)).unwrap();
        assert!(libm::fabs(r) < 1e-12);
        assert_eq!(read("1/X").unwrap().residual(false, &|_| Some(0.0)), None);
    }
}
