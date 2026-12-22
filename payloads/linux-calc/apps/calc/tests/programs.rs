//! Calc calling the functions programs define.

use std::cell::RefCell;
use std::rc::Rc;

use prisme_calc::Calc;
use prisme_hal::{Event, Key};
use prisme_python::programs::{Programs, EXAM};
use prisme_python::{Host, Output, Python};
use prisme_ui::{App, Entry, System};

/// Answers every call with `answer`; records the calls.
struct Mock {
    calls: Rc<RefCell<Vec<String>>>,
    answer: &'static str,
}

impl Python for Mock {
    fn name(&mut self) -> String {
        "mock".into()
    }
    fn run(&mut self, code: &str, _: &mut dyn Host) -> Output {
        if code.starts_with("__r =") {
            self.calls.borrow_mut().push(code.split(';').next().unwrap().into());
            return Output { text: format!("\u{1e}={}\n", self.answer), error: None };
        }
        Output::default()
    }
    fn restart(&mut self) {}
}

fn fs_with(files: &[(&str, &str)]) -> prisme_fs::SharedFs {
    let fs = prisme_fs::shared();
    for (name, src) in files {
        fs.borrow_mut().write(&format!("/home/user/programs/{name}"), src, false).unwrap();
    }
    fs
}

fn mock(answer: &'static str) -> (Calc, Rc<RefCell<Vec<String>>>) {
    let calls = Rc::new(RefCell::new(Vec::new()));
    let fs = fs_with(&[("geo.py", "@export\ndef area(r):\n    return pi*r*r\n\n@export\ndef sin(x):\n    return 0\n")]);
    let p = Programs::new(Box::new(Mock { calls: calls.clone(), answer }), fs);
    (Calc::new().with_programs(p), calls)
}

fn enter(c: &mut Calc, sys: &mut System, line: &str) {
    c.handle(Event::Key { key: Key::Esc, pressed: true }, sys); // fresh line
    c.insert(line);
    c.handle(Event::Key { key: Key::Enter, pressed: true }, sys);
}

fn algebraic() -> System {
    System { entry: Entry::Algebraic, ..System::default() }
}

#[test]
fn arguments_are_evaluated_here_the_call_in_python() {
    let (mut c, calls) = mock("12.5");
    let mut sys = algebraic();
    sys.vars[0] = Some(3.0); // A
    enter(&mut c, &mut sys, "2area(A+1)+1");
    assert_eq!(c.last_result(), Some(&Ok("26".into())));
    assert_eq!(*calls.borrow(), ["__r = area(4)"]);
    enter(&mut c, &mut sys, "area(area(1))");
    assert_eq!(calls.borrow()[2], "__r = area(12.5)", "inner call first, its value to the outer");
}

#[test]
fn built_in_names_stay_built_in() {
    let (mut c, calls) = mock("1");
    let mut sys = algebraic();
    enter(&mut c, &mut sys, "sin(0)+2");
    assert_eq!(c.last_result(), Some(&Ok("2".into())));
    assert!(calls.borrow().is_empty(), "the program's sin is not used");
}

#[test]
fn unknown_names_are_still_unknown() {
    let (mut c, _) = mock("1");
    let mut sys = algebraic();
    enter(&mut c, &mut sys, "volume(2)");
    assert_eq!(c.last_result(), Some(&Err("Unknown name: volume".into())));
}

#[test]
fn assignment_and_rpn_take_program_calls() {
    let (mut c, _) = mock("7");
    let mut sys = algebraic();
    enter(&mut c, &mut sys, "area(1)=>B");
    assert_eq!(sys.vars[1], Some(7.0));
    sys.entry = Entry::Rpn;
    c.insert("area(1)");
    c.handle(Event::Key { key: Key::Enter, pressed: true }, &mut sys);
    assert_eq!(c.stack(), [7.0]);
}

#[test]
fn a_bad_answer_is_an_error() {
    let (mut c, _) = mock("!str");
    let mut sys = algebraic();
    enter(&mut c, &mut sys, "area(1)");
    assert_eq!(c.last_result(), Some(&Err("area returned str, not a number".into())));
}

#[test]
fn exam_mode_refuses_programs() {
    let (mut c, calls) = mock("1");
    let mut sys = System { exam: true, ..algebraic() };
    enter(&mut c, &mut sys, "area(1)");
    assert_eq!(c.last_result(), Some(&Err(EXAM.into())));
    assert!(calls.borrow().is_empty());
    let tabs: Vec<&str> = c.toolbox(&sys).unwrap().tab_names().collect();
    assert!(!tabs.contains(&"Program"), "{tabs:?}");
}

#[test]
fn the_toolbox_lists_the_functions() {
    let (mut c, _) = mock("1");
    let tabs: Vec<&str> = c.toolbox(&algebraic()).unwrap().tab_names().collect();
    assert_eq!(tabs, ["Math", "Const", "Catlg", "Program"]);
}

/// The real interpreter (host only: no ARM Python under qemu-arm).
#[cfg(not(target_arch = "arm"))]
#[test]
fn calc_runs_a_real_program() {
    let fs = fs_with(&[("geo.py", "@export\ndef hyp(a, b):\n    return (a*a + b*b) ** 0.5\n")]);
    let mut c = Calc::new().with_programs(Programs::new(prisme_python::engine(), fs.clone()));
    let mut sys = algebraic();
    enter(&mut c, &mut sys, "hyp(3,4)+1");
    assert_eq!(c.last_result(), Some(&Ok("6".into())));
    // An edit in the Program app counts at once.
    fs.borrow_mut().write("/home/user/programs/geo.py", "@export\ndef hyp(a, b):\n    return a + b\n", false).unwrap();
    enter(&mut c, &mut sys, "hyp(3,4)");
    assert_eq!(c.last_result(), Some(&Ok("7".into())));
    sys.exam = true;
    enter(&mut c, &mut sys, "hyp(3,4)");
    assert_eq!(c.last_result(), Some(&Err(EXAM.into())));
}
