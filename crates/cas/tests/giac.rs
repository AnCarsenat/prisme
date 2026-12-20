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

#[test]
fn sampling_for_plots() {
    let mut g = Giac::new();
    let ys = g.sample("x^2", "x", -1.0, 1.0, 4).unwrap();
    assert_eq!(ys, [Some(1.0), Some(0.25), Some(0.0), Some(0.25), Some(1.0)]);
    // A pole and a range with no real values: None, not an error.
    let ys = g.sample("1/x", "x", -1.0, 1.0, 2).unwrap();
    assert_eq!((ys[0], ys[1], ys[2]), (Some(-1.0), None, Some(1.0)));
    let ys = g.sample("ln(x)", "x", -2.0, -1.0, 2).unwrap();
    assert!(ys.iter().all(Option::is_none), "{ys:?}");
}

#[test]
fn variables_and_functions_persist() {
    let mut g = Giac::new();
    let s = Settings::default();
    g.eval("purge(aa,ff)", s).ok();
    g.eval("aa:=5", s).unwrap();
    assert_eq!(g.eval("aa+1", s).unwrap(), "6");
    g.eval("ff(x):=x^2+aa", s).unwrap();
    assert_eq!(g.eval("ff(3)", s).unwrap(), "14");
    g.eval("7=>aa", s).unwrap(); // HP's Sto: value => name
    assert_eq!(g.eval("aa", s).unwrap(), "7");
    g.eval("purge(aa)", s).unwrap();
    assert_eq!(g.eval("aa", s).unwrap(), "aa", "forgotten");
}

#[test]
fn variables_are_listed() {
    let mut g = Giac::new();
    g.eval("vv1:=3", Settings::default()).unwrap();
    let vars = g.variables();
    assert!(vars.iter().any(|(n, v)| n == "vv1" && v == "3"), "{vars:?}");
}
