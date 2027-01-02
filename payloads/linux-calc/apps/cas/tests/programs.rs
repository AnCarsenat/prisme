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

#[test]
fn completion_offers_program_functions() {
    let mut s = setup();
    let mut sys = System::default();
    s.app.handle(Event::Key { key: Key::Esc, pressed: true }, &mut sys);
    s.app.insert("2*vo");
    assert_eq!(s.app.completion().names(), ["vol"]);
    assert_eq!(s.app.completion().help().unwrap(), "vol(r, h)  from geo.py");
    s.app.handle(Event::Key { key: Key::Right, pressed: true }, &mut sys); // vol(|)
    s.app.insert("1,");
    assert_eq!(s.app.completion().call_hint().unwrap(), "vol(r, h): from geo.py");
    s.app.insert("2");
    s.app.handle(Event::Key { key: Key::Enter, pressed: true }, &mut sys);
    assert_eq!(*s.calls.borrow(), ["__r = vol(1, 2)"], "vol() was typed, the cursor inside");
    s.app.insert("fac");
    assert_eq!(s.app.completion().names(), ["factor", "factorial"], "Giac's factor, not the program's");
}

#[test]
fn exam_mode_offers_no_programs() {
    let mut s = setup();
    let mut sys = System { exam: true, ..System::default() };
    s.app.handle(Event::Key { key: Key::Esc, pressed: true }, &mut sys);
    s.app.insert("vo");
    assert!(s.app.completion().names().is_empty());
    s.app.insert("l(");
    assert_eq!(s.app.completion().call_hint(), None);
    let _ = s.app.toolbox(&sys);
    assert!(s.app.completion().extra().is_empty(), "the Toolbox's read gives none either");
    sys.exam = false;
    let _ = s.app.toolbox(&sys);
    assert_eq!(s.app.completion().extra().len(), 2, "vol and area; factor is Giac's");
}

// ---- tools: answers other than a number, app commands ----

/// Answers every call with `answer`, as `_prisme_answer` writes it.
struct Answer(&'static str);

impl Python for Answer {
    fn name(&mut self) -> String {
        "answer".into()
    }
    fn run(&mut self, code: &str, _: &mut dyn Host) -> Output {
        if code.starts_with("__r =") {
            return Output { text: format!("\u{1e}={}\n", self.0), error: None };
        }
        Output::default()
    }
    fn restart(&mut self) {}
}

fn with_answer(answer: &'static str) -> CasApp {
    let fs = prisme_fs::shared();
    fs.borrow_mut().write("/home/user/programs/t.py", "@export\ndef data(n):\n    return 0\n", false).unwrap();
    let seen = Rc::new(RefCell::new(Vec::new()));
    CasApp::new(Box::new(Fake { seen })).with_programs(Programs::new(Box::new(Answer(answer)), fs))
}

#[test]
fn a_tools_list_goes_to_giac_as_a_list() {
    let mut app = with_answer("L1.0,2.5");
    let mut sys = System::default();
    enter(&mut app, &mut sys, "data(2)");
    assert_eq!(app.last(), Some(&Ok("<[1,2.5]>".into())), "alone on the line: the CAS shows it");
    enter(&mut app, &mut sys, "mean(data(2))");
    assert_eq!(app.last(), Some(&Ok("<mean(([1,2.5]))>".into())), "inside a command too");
    let mut app = with_answer("Shello");
    enter(&mut app, &mut sys, "data(1)");
    assert_eq!(app.last(), Some(&Ok("hello".into())), "a text is shown as it is");
}

#[test]
fn a_tools_graph_and_graph_commands_are_requests() {
    use prisme_ui::request::Request;
    let mut app = with_answer("Gx^2");
    let mut sys = System::default();
    app.insert("data(1)");
    let a = app.handle(Event::Key { key: Key::Enter, pressed: true }, &mut sys);
    assert_eq!(a, prisme_ui::AppAction::Request);
    assert_eq!(app.take_request(), Some(Request::Graph(vec!["x^2".into()])));
    app.answered(Ok("x^2 added (F3)".into()));
    assert_eq!(app.last(), Some(&Ok("\u{2192} Graph: x^2 added (F3)".into())));
    enter(&mut app, &mut sys, "mean(data(1))");
    assert_eq!(app.last(), Some(&Err("data gives a graph: use it alone on the line".into())));
    // graph(): the CAS works out each equation; relations and pairs go as typed.
    app.insert("graph(a+1, y=a+1, x^2+y^2=16, (cos(t),sin(t)))");
    let a = app.handle(Event::Key { key: Key::Enter, pressed: true }, &mut sys);
    assert_eq!(a, prisme_ui::AppAction::Request);
    let want = ["4.0", "y=4.0", "x^2+y^2=16", "(cos(t),sin(t))"].map(String::from).to_vec();
    assert_eq!(app.take_request(), Some(Request::Graph(want)));
    assert_eq!(app.last(), Some(&Ok("\u{2192} Graph".into())));
}
