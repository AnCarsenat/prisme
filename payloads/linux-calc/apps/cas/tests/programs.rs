//! The CAS calling the functions programs define, with numbers.

use std::cell::RefCell;
use std::rc::Rc;

use prisme_cas::{Cas, Settings};
use prisme_cas_app::CasApp;
use prisme_hal::{Event, Key};
use prisme_python::programs::{Programs, EXAM};
use prisme_python::{Host, Output, Python};
use prisme_ui::{App, System};

/// Numbers evaluate to themselves, `a` is 3, anything else is echoed back in brackets.
struct Fake {
    seen: Rc<RefCell<Vec<String>>>,
}

impl Cas for Fake {
    fn eval(&mut self, input: &str, _: Settings) -> Result<String, String> {
        self.seen.borrow_mut().push(input.into());
        match input {
            "VARS(1)" => Ok("[a=3,area=(r)->r^2]".into()),
            "a+1" => Ok("4.0".into()),
            s if s.parse::<f64>().is_ok() => Ok(s.into()),
            s => Ok(format!("<{s}>")),
        }
    }
    fn name(&self) -> String {
        "fake".into()
    }
}

/// Answers every call with 2.5; records them.
struct Mock(Rc<RefCell<Vec<String>>>);

impl Python for Mock {
    fn name(&mut self) -> String {
        "mock".into()
    }
    fn run(&mut self, code: &str, _: &mut dyn Host) -> Output {
        if code.starts_with("__r =") {
            self.0.borrow_mut().push(code.split(';').next().unwrap().into());
            return Output { text: "\u{1e}=2.5e-20\n".into(), error: None };
        }
        Output::default()
    }
    fn restart(&mut self) {}
}

struct Setup {
    app: CasApp,
    seen: Rc<RefCell<Vec<String>>>,
    calls: Rc<RefCell<Vec<String>>>,
}

fn setup() -> Setup {
    let fs = prisme_fs::shared();
    let src = "@export\ndef vol(r, h):\n    return r*h\n\n@export\ndef area(r):\n    return r\n\n@export\ndef factor(x):\n    return x\n";
    fs.borrow_mut().write("/home/user/programs/geo.py", src, false).unwrap();
    let (seen, calls) = (Rc::new(RefCell::new(Vec::new())), Rc::new(RefCell::new(Vec::new())));
    let programs = Programs::new(Box::new(Mock(calls.clone())), fs);
    let app = CasApp::new(Box::new(Fake { seen: seen.clone() })).with_programs(programs);
    Setup { app, seen, calls }
}

fn enter(app: &mut CasApp, sys: &mut System, line: &str) {
    app.insert(line);
    app.handle(Event::Key { key: Key::Enter, pressed: true }, sys);
}

#[test]
fn numeric_calls_become_values_for_giac() {
    let mut s = setup();
    let mut sys = System::default();
    enter(&mut s.app, &mut sys, "vol(2, a+1)*x");
    assert_eq!(*s.calls.borrow(), ["__r = vol(2, 4)"], "Giac evaluated the arguments");
    assert_eq!(s.app.last(), Some(&Ok("<(2.5*10^(-20))*x>".into())), "the value went to Giac in its place");
    let _ = s.seen;
}

#[test]
fn giac_names_and_cas_functions_keep_theirs() {
    let mut s = setup();
    let mut sys = System::default();
    enter(&mut s.app, &mut sys, "factor(4)+area(2)");
    assert!(s.calls.borrow().is_empty(), "factor is Giac's; area is defined in the CAS");
    enter(&mut s.app, &mut sys, "vol(r,h):=r*h");
    assert!(s.calls.borrow().is_empty(), "a CAS definition is not a call");
}

#[test]
fn symbolic_arguments_are_an_error() {
    let mut s = setup();
    let mut sys = System::default();
    enter(&mut s.app, &mut sys, "vol(x, 1)");
    assert_eq!(s.app.last(), Some(&Err("vol: arguments must be numbers (x is not)".into())));
}

#[test]
fn exam_mode_refuses_programs() {
    let mut s = setup();
    let mut sys = System { exam: true, ..System::default() };
    enter(&mut s.app, &mut sys, "vol(1, 2)");
    assert_eq!(s.app.last(), Some(&Err(EXAM.into())));
    assert!(s.calls.borrow().is_empty());
    let tabs: Vec<&str> = s.app.toolbox(&sys).unwrap().tab_names().collect();
    assert!(!tabs.contains(&"Program"));
    let tabs: Vec<&str> = s.app.toolbox(&System::default()).unwrap().tab_names().collect();
    assert_eq!(tabs.last(), Some(&"Program"));
}
