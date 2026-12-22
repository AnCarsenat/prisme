//! The real interpreter. On desktops (CI included) `python3` is there; under qemu-arm there is
//! no ARM interpreter, so these run on the host only.
#![cfg(not(target_arch = "arm"))]

use std::time::Duration;

use prisme_cas::{Cas, Settings};
use prisme_python::process::Process;
use prisme_python::{Host, Python, Services};
use prisme_ui::{Angle, System};

/// For scripts that do not use `prisme`.
struct Nothing;
impl Host for Nothing {
    fn call(&mut self, verb: &str, _: &str) -> Result<String, String> {
        Err(format!("{verb}: not expected"))
    }
}

/// Answers with the command it got, and how it was asked.
struct EchoCas;
impl Cas for EchoCas {
    fn eval(&mut self, input: &str, s: Settings) -> Result<String, String> {
        if input == "bad(" {
            return Err("syntax error\nline 1".into());
        }
        if input == "slow" {
            std::thread::sleep(Duration::from_millis(700));
        }
        Ok(format!("<{input}>{}{}", if s.degrees { " deg" } else { "" }, if s.approx { " approx" } else { "" }))
    }
    fn name(&self) -> String {
        "echo".into()
    }
}

fn with(p: &mut Process, sys: &mut System, code: &str) -> prisme_python::Output {
    p.run(code, &mut Services { cas: &mut EchoCas, sys })
}

fn ok(p: &mut Process, code: &str) -> String {
    let out = p.run(code, &mut Nothing);
    assert_eq!(out.error, None, "{code}");
    out.text
}

#[test]
fn expressions_print_their_value() {
    let mut p = Process::new();
    assert_eq!(ok(&mut p, "1+1"), "2\n");
    assert_eq!(ok(&mut p, "x = 6*7"), "");
    assert_eq!(ok(&mut p, "x"), "42\n");
}

#[test]
fn session_keeps_variables_and_imports_until_restart() {
    let mut p = Process::new();
    ok(&mut p, "import math\nr = 2");
    assert_eq!(ok(&mut p, "print(round(math.pi * r**2, 3))"), "12.566\n");
    p.restart();
    assert!(p.run("r", &mut Nothing).error.unwrap().starts_with("NameError"));
}

#[test]
fn blocks_and_functions() {
    let mut p = Process::new();
    ok(&mut p, "def sq(n):\n    return n*n\n");
    assert_eq!(ok(&mut p, "for i in range(3):\n    print(sq(i))\n"), "0\n1\n4\n");
}

#[test]
fn errors_are_one_line() {
    let mut p = Process::new();
    assert_eq!(p.run("1/0", &mut Nothing).error.as_deref(), Some("ZeroDivisionError: division by zero"));
    let out = p.run("print('before')\nnope", &mut Nothing);
    assert_eq!(out.text, "before\n");
    assert!(out.error.unwrap().starts_with("NameError"));
    assert!(p.run("def (", &mut Nothing).error.unwrap().starts_with("SyntaxError"));
}

#[test]
fn unfinished_last_line_is_kept() {
    let mut p = Process::new();
    assert_eq!(ok(&mut p, "print('a', end='')"), "a");
}

#[test]
fn input_is_refused_not_hanging() {
    let mut p = Process::with_limit(Duration::from_secs(5));
    assert_eq!(p.run("input()", &mut Nothing).error.as_deref(), Some("OSError: input() is not supported yet"));
}

#[test]
fn endless_loop_is_stopped_and_session_restarts() {
    let mut p = Process::with_limit(Duration::from_millis(500));
    ok(&mut p, "k = 1");
    assert!(p.run("while True: pass", &mut Nothing).error.unwrap().starts_with("stopped after"));
    assert!(p.run("k", &mut Nothing).error.unwrap().starts_with("NameError"));
    assert_eq!(ok(&mut p, "2**10"), "1024\n");
}

#[test]
fn math_is_ready_like_on_a_calculator() {
    let mut p = Process::new();
    assert_eq!(ok(&mut p, "sin(pi/2), sqrt(16), round(ln(e), 6)"), "(1.0, 4.0, 1.0)\n");
}

#[test]
fn version() {
    assert!(Process::new().name().contains("Python 3."));
}

#[test]
fn scripts_use_the_cas_and_the_calculator() {
    let mut p = Process::new();
    let mut s = System { angle: Angle::Deg, ..System::default() };
    assert_eq!(
        with(&mut p, &mut s, "from prisme import *\ncas('factor(x^2-1)')\nprint(cas('1/3'))").text,
        "<1/3> deg\n"
    );
    assert_eq!(with(&mut p, &mut s, "print('a', end=''); print(cas('1/3', approx=True))").text, "a<1/3> deg approx\n");
    assert_eq!(with(&mut p, &mut s, "print(round(calc('sin(30)'), 12), angle())").text, "0.5 deg\n");
    // Errors are Python exceptions, on one line, and the session goes on.
    let out = with(&mut p, &mut s, "cas('bad(')");
    assert_eq!(out.error.as_deref(), Some("ValueError: syntax error line 1"));
    assert_eq!(
        with(&mut p, &mut s, "try:\n    calc('1/0')\nexcept ValueError as e:\n    print(e)").text,
        "Division by 0 or overflow\n"
    );
    assert_eq!(with(&mut p, &mut s, "1+1").text, "2\n");
}

#[test]
fn scripts_share_the_home_variables() {
    let mut p = Process::new();
    let mut s = System::default();
    s.vars[0] = Some(0.1);
    let code = "import prisme\nv = prisme.vars\nv['B'] = v['A'] * 3\nprint(v['B'] == 0.1*3, 'A' in v, 'C' in v, len(v), v.keys())";
    assert_eq!(with(&mut p, &mut s, code).text, "True True False 2 ['A', 'B']\n");
    assert_eq!(s.var("B"), Some(0.1 * 3.0), "every digit is kept");
    assert_eq!(with(&mut p, &mut s, "del v['A']\nv['C'] = 1e-300").error, None);
    assert_eq!(s.vars_set(), [("B".to_string(), 0.1 * 3.0), ("C".to_string(), 1e-300)]);
    assert_eq!(with(&mut p, &mut s, "v['A']").error.as_deref(), Some("KeyError: 'A'"));
    for bad in ["v['E'] = 1", "v['A'] = float('nan')", "v['xy'] = 1", "v['A B'] = 1"] {
        assert!(with(&mut p, &mut s, bad).error.unwrap().starts_with("ValueError"), "{bad}");
    }
    assert_eq!(s.var("A"), None);
}

#[test]
fn a_cas_blocked_by_the_exam_is_blocked_from_scripts() {
    let mut p = Process::new();
    let mut s = System { exam: true, ..System::default() };
    assert!(s.exam_cfg.blocks("CAS"));
    let out = with(&mut p, &mut s, "import prisme\nprisme.cas('1+1')");
    assert_eq!(out.error.as_deref(), Some("ValueError: the CAS is not available in exam mode"));
}

#[test]
fn a_slow_cas_command_does_not_use_up_the_time_limit() {
    let mut p = Process::with_limit(Duration::from_millis(500));
    let mut s = System::default();
    assert_eq!(with(&mut p, &mut s, "import prisme\nprint(prisme.cas('slow'))").text, "<slow>\n");
    // A script that never stops asking still ends.
    let out = with(&mut p, &mut s, "import prisme\nwhile True:\n    prisme.cas('slow')");
    assert!(out.error.unwrap().starts_with("stopped after"));
}

#[test]
fn names_follow_the_session() {
    let mut p = Process::new();
    let n = p.names();
    for m in ["prisme", "math", "random", "json"] {
        assert!(n.available.iter().any(|a| a == m), "{m}");
    }
    assert!(n.imported.is_empty() && n.defined.is_empty(), "what is there from the start is not listed: {n:?}");

    ok(&mut p, "import random as r, prisme\nfrom json import dumps\nx = 3\ndef area(a): return a*a\n");
    let n = p.names();
    let names: Vec<&str> = n.imported.iter().map(|m| m.0.as_str()).collect();
    assert_eq!(names, ["prisme", "r"], "under the name the session uses");
    assert_eq!(n.imported[0].1, ["angle()", "calc()", "cas()", "vars"]);
    assert!(n.imported[1].1.iter().any(|f| f == "randint()"));
    assert_eq!(n.defined, ["area()", "dumps()", "x"]);
    // Asking changes nothing in the session.
    assert!(p.run("json", &mut Nothing).error.unwrap().starts_with("NameError"));

    p.restart();
    assert!(p.names().imported.is_empty());
}

#[test]
fn every_offered_module_imports() {
    let mut p = Process::new();
    for m in p.names().available {
        ok(&mut p, &format!("import {m}"));
    }
    let n = p.names();
    for (m, holds) in &n.imported {
        assert!(!holds.is_empty(), "{m} shows nothing");
        for item in holds {
            ok(&mut p, &format!("_ = {m}.{}", item.trim_end_matches("()")));
        }
    }
}
