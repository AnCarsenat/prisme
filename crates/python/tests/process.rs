//! The real interpreter. On desktops (CI included) `python3` is there; under qemu-arm there is
//! no ARM interpreter, so these run on the host only.
#![cfg(not(target_arch = "arm"))]

use std::time::Duration;

use prisme_python::process::Process;
use prisme_python::Python;

fn ok(p: &mut Process, code: &str) -> String {
    let out = p.run(code);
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
    assert!(p.run("r").error.unwrap().starts_with("NameError"));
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
    assert_eq!(p.run("1/0").error.as_deref(), Some("ZeroDivisionError: division by zero"));
    let out = p.run("print('before')\nnope");
    assert_eq!(out.text, "before\n");
    assert!(out.error.unwrap().starts_with("NameError"));
    assert!(p.run("def (").error.unwrap().starts_with("SyntaxError"));
}

#[test]
fn unfinished_last_line_is_kept() {
    let mut p = Process::new();
    assert_eq!(ok(&mut p, "print('a', end='')"), "a");
}

#[test]
fn input_is_refused_not_hanging() {
    let mut p = Process::with_limit(Duration::from_secs(5));
    assert_eq!(p.run("input()").error.as_deref(), Some("OSError: input() is not supported yet"));
}

#[test]
fn endless_loop_is_stopped_and_session_restarts() {
    let mut p = Process::with_limit(Duration::from_millis(500));
    ok(&mut p, "k = 1");
    assert!(p.run("while True: pass").error.unwrap().starts_with("stopped after"));
    assert!(p.run("k").error.unwrap().starts_with("NameError"));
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
