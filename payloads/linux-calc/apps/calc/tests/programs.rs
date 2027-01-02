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

// ---- autocompletion ----

fn type_keys(c: &mut Calc, sys: &mut System, keys: &[Key]) {
    for &k in keys {
        c.handle(Event::Key { key: k, pressed: true }, sys);
    }
}

#[test]
fn completion_offers_program_functions() {
    let (mut c, calls) = mock("3");
    let mut sys = algebraic();
    c.handle(Event::Key { key: Key::Esc, pressed: true }, &mut sys);
    c.insert("1+ar");
    assert_eq!(c.completion().names(), ["area"]);
    assert_eq!(c.completion().help().unwrap(), "area(r)  from geo.py");
    type_keys(&mut c, &mut sys, &[Key::Right]); // area(|)
    assert_eq!(c.completion().call_hint().unwrap(), "area(r): from geo.py", "the argument hint");
    type_keys(&mut c, &mut sys, &[Key::D2, Key::Enter]);
    assert_eq!(*calls.borrow(), ["__r = area(2)"], "area() was typed, the cursor inside");
    assert_eq!(c.last_result(), Some(&Ok("4".into())));
    c.insert("si");
    assert_eq!(c.completion().names(), ["sin", "sinh"], "the program's sin is not offered: Calc's wins");
}

#[test]
fn programs_are_read_once_a_name() {
    let mut sys = algebraic();
    let fs = prisme_fs::shared();
    let mut c =
        Calc::new().with_programs(Programs::new(Box::new(Mock { calls: Default::default(), answer: "1" }), fs.clone()));
    c.handle(Event::Key { key: Key::Esc, pressed: true }, &mut sys);
    c.insert("a");
    fs.borrow_mut().write("/home/user/programs/geo.py", "@export\ndef arc(r):\n    return r\n", false).unwrap();
    c.insert("r");
    assert!(c.completion().names().is_empty(), "the same name: not read again at each key");
    c.insert("+");
    c.insert("ar");
    assert_eq!(c.completion().names(), ["arc"], "a new name: read again");
}

#[test]
fn exam_mode_offers_no_programs() {
    let (mut c, _) = mock("1");
    let mut sys = System { exam: true, ..algebraic() };
    c.handle(Event::Key { key: Key::Esc, pressed: true }, &mut sys);
    c.insert("ar");
    assert!(c.completion().names().is_empty());
    c.insert("ea(");
    assert_eq!(c.completion().call_hint(), None);
    // Leaving exam mode offers them again; entering it takes them away at once.
    sys.exam = false;
    type_keys(&mut c, &mut sys, &[Key::Esc]);
    c.insert("ar");
    assert_eq!(c.completion().names(), ["area"]);
    sys.exam = true;
    type_keys(&mut c, &mut sys, &[Key::Backspace]);
    assert!(c.completion().names().is_empty(), "{:?}", c.completion().names());
    // The Toolbox, which reads the programs too, gives none either.
    let _ = c.toolbox(&sys);
    c.insert("a");
    assert!(c.completion().names().is_empty());
}

// ---- tools: answers other than a number, app commands ----

fn enter_action(c: &mut Calc, sys: &mut System, line: &str) -> prisme_ui::AppAction {
    c.handle(Event::Key { key: Key::Esc, pressed: true }, sys);
    c.insert(line);
    c.handle(Event::Key { key: Key::Enter, pressed: true }, sys)
}

#[test]
fn a_tool_alone_on_the_line_may_answer_a_list_or_a_text() {
    let (mut c, _) = mock("L1.0,4.0,9.5");
    let mut sys = algebraic();
    enter(&mut c, &mut sys, "area(3)");
    assert_eq!(c.last_result(), Some(&Ok("[1, 4, 9.5]".into())));
    enter(&mut c, &mut sys, "area(3)+1");
    assert_eq!(c.last_result(), Some(&Err("area returned list, not a number".into())), "in a sum: numbers only");
    let (mut c, _) = mock("M1.0,2.0;3.0,4.0");
    enter(&mut c, &mut sys, "area(1)");
    assert_eq!(c.last_result(), Some(&Ok("[[1, 2], [3, 4]]".into())));
    let (mut c, _) = mock("Shi\\nthere");
    enter(&mut c, &mut sys, "area(1)");
    assert_eq!(c.last_result(), Some(&Ok("hi there".into())));
}

#[test]
fn a_tool_answering_a_graph_sends_it_to_graph() {
    use prisme_ui::request::Request;
    let (mut c, _) = mock("G3*x^2\u{1f}y=sin(x)");
    let mut sys = algebraic();
    assert_eq!(enter_action(&mut c, &mut sys, "area(3)"), prisme_ui::AppAction::Request);
    assert_eq!(c.take_request(), Some(Request::Graph(vec!["3*x^2".into(), "y=sin(x)".into()])));
    assert_eq!(c.last_result(), Some(&Ok("\u{2192} Graph".into())));
    c.answered(Ok("3*x^2 added (F3), y=sin(x) is F1 already".into()));
    assert_eq!(c.last_result(), Some(&Ok("\u{2192} Graph: 3*x^2 added (F3), y=sin(x) is F1 already".into())));
}

#[test]
fn app_commands_make_requests() {
    use prisme_ui::request::Request;
    let (mut c, calls) = mock("1");
    let mut sys = algebraic();
    assert_eq!(enter_action(&mut c, &mut sys, "graph(x^2)"), prisme_ui::AppAction::Request);
    assert_eq!(c.take_request(), Some(Request::Graph(vec!["x^2".into()])));
    c.answered(Err("graph: x^: syntax error".into()));
    assert_eq!(c.last_result(), Some(&Err("graph: x^: syntax error".into())));
    sys.lists[1] = vec![1.0, 2.0];
    assert_eq!(enter_action(&mut c, &mut sys, "stats(L1, {3, 2*2})"), prisme_ui::AppAction::Request);
    assert_eq!(c.take_request(), Some(Request::Stats(vec![vec![1.0, 2.0], vec![3.0, 4.0]])));
    // Wrong arguments: no request, the error at once.
    assert_eq!(enter_action(&mut c, &mut sys, "stats(L5)"), prisme_ui::AppAction::Redraw);
    assert_eq!(c.last_result(), Some(&Err("L5 is empty".into())));
    assert_eq!(c.take_request(), None);
    // In a sum it is no command: Calc does not know the name.
    enter(&mut c, &mut sys, "graph(2)+1");
    assert!(c.last_result().unwrap().is_err());
    assert!(calls.borrow().is_empty(), "a program's function named like a command is never called");
}

#[test]
fn completion_and_the_toolbox_show_the_commands_and_docstrings() {
    let calls = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let fs = fs_with(&[("geo.py", "@export\ndef area(r):\n    \"\"\"Area of a disc.\"\"\"\n    return 1\n")]);
    let p = Programs::new(Box::new(Mock { calls, answer: "1" }), fs);
    let mut c = Calc::new().with_programs(p);
    let mut sys = algebraic();
    c.handle(Event::Key { key: Key::Esc, pressed: true }, &mut sys);
    c.insert("gr");
    assert_eq!(c.completion().names(), ["graph"]);
    assert_eq!(c.completion().help().unwrap(), "graph(f[, g...]): add to Graph, open its plot  e.g. graph(x^2)");
    c.handle(Event::Key { key: Key::Esc, pressed: true }, &mut sys);
    c.handle(Event::Key { key: Key::Esc, pressed: true }, &mut sys);
    c.insert("ar");
    assert_eq!(c.completion().help().unwrap(), "area(r)  Area of a disc. (geo.py)");
}

#[test]
fn a_tools_list_feeds_an_app_command() {
    use prisme_ui::request::Request;
    let (mut c, _) = mock("L1.0,2.0");
    let mut sys = algebraic();
    assert_eq!(enter_action(&mut c, &mut sys, "stats(area(1))"), prisme_ui::AppAction::Request);
    assert_eq!(c.take_request(), Some(Request::Stats(vec![vec![1.0, 2.0]])));
    let (mut c, _) = mock("Sno");
    enter(&mut c, &mut sys, "sheet(area(1))");
    assert_eq!(c.last_result(), Some(&Err("sheet: area(1) gives a str, not a list".into())));
}
