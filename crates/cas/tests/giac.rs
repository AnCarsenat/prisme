//! Real Giac, end to end. Only with the `giac` feature:
//!   PRISME_GIAC_DIR=~/.cache/prisme/giac/install cargo test -p prisme-cas --features giac
#![cfg(feature = "giac")]

use prisme_cas::{giac::Giac, Cas, Settings};

fn exact(input: &str) -> String {
    Giac::new().eval(input, Settings::default()).unwrap_or_else(|e| panic!("{input}: {e}"))
}

#[test]
fn algebra() {
    assert_eq!(exact("factor(x^2-1)"), "(x-1)*(x+1)");
    assert_eq!(exact("expand((x+1)^3)"), "x^3+3*x^2+3*x+1");
    assert_eq!(exact("simplify(sqrt(8)/2)"), "sqrt(2)");
}

#[test]
fn calculus() {
    assert_eq!(exact("diff(sin(x)^2,x)"), "2*cos(x)*sin(x)");
    assert_eq!(exact("int(1/(1+x^2),x)"), "atan(x)");
    assert_eq!(exact("limit(sin(x)/x,x,0)"), "1");
}

#[test]
fn solving() {
    assert_eq!(exact("solve(x^2=2,x)"), "[-sqrt(2),sqrt(2)]");
}

#[test]
fn settings_reach_giac() {
    let mut g = Giac::new();
    let approx = g.eval("sqrt(2)", Settings { degrees: false, approx: true }).unwrap();
    assert!(approx.starts_with("1.41421"), "{approx}");
    let deg = g.eval("sin(30)", Settings { degrees: true, approx: false }).unwrap();
    assert_eq!(deg, "1/2");
    let rad = g.eval("sin(pi/6)", Settings::default()).unwrap();
    assert_eq!(rad, "1/2");
}

#[test]
fn errors_come_back_as_errors() {
    let r = Giac::new().eval("factor(", Settings::default());
    assert!(r.is_err(), "{r:?}");
}

#[test]
fn version() {
    assert!(Giac::new().name().starts_with("Giac 2."), "{}", Giac::new().name());
}
