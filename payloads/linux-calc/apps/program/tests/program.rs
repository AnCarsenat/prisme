use std::cell::RefCell;
use std::rc::Rc;

use prisme_hal::{Event, Key};
use prisme_program::{Program, TEMPLATES};
use prisme_python::{Host, Output, Python};
use prisme_python_app::PythonApp;
use prisme_ui::{App, System};

/// Records what it runs; code with `boom` on its second line fails there.
struct Mock(Rc<RefCell<Vec<String>>>);

impl Python for Mock {
    fn name(&mut self) -> String {
        "Mock".into()
    }
    fn run(&mut self, code: &str, _: &mut dyn Host) -> Output {
        self.0.borrow_mut().push(code.into());
        match code.lines().position(|l| l.contains("boom")) {
            Some(i) => Output {
                text: String::new(),
                error: Some(format!("NameError: name 'boom' is not defined (line {})", i + 1)),
            },
            None => Output { text: "ran\n".into(), error: None },
        }
    }
    fn restart(&mut self) {}
}

fn program() -> (Program, prisme_fs::SharedFs, Rc<RefCell<Vec<String>>>) {
    let fs = prisme_fs::shared();
    let log = Rc::new(RefCell::new(Vec::new()));
    let runner = PythonApp::new(Box::new(Mock(log.clone())), fs.clone());
    (Program::new(fs.clone(), runner), fs, log)
}

fn press(p: &mut Program, s: &mut System, keys: &[Key]) {
    for k in keys {
        p.handle(Event::Key { key: *k, pressed: true }, s);
    }
}

fn letters(s: &str) -> Vec<Key> {
    s.chars().map(|c| Key::for_alpha(c).unwrap()).collect()
}

#[test]
fn new_program_from_a_template_then_run() {
    let (mut p, fs, log) = program();
    let mut s = System::default();
    assert_eq!(p.names(), ["hello.py"], "the programs folder as it comes");
    p.softkey(1, &mut s); // new
    press(&mut p, &mut s, &letters("quad"));
    press(&mut p, &mut s, &[Key::Enter]);
    press(&mut p, &mut s, &[Key::D3]); // Ask and answer
    let file = fs.borrow().read("/home/user/programs/quad.py").unwrap();
    assert_eq!(file, TEMPLATES[2].1);
    assert_eq!(p.editor().path(), Some("/home/user/programs/quad.py"));
    assert_eq!(p.title(&s), "Program quad.py");
    p.softkey(0, &mut s); // run
    assert_eq!(log.borrow().last().unwrap(), TEMPLATES[2].1);
    assert_eq!(p.softkeys(&s)[0], "edit");
    press(&mut p, &mut s, &[Key::Esc]); // back to the editor
    assert_eq!(p.title(&s), "Program quad.py");
    press(&mut p, &mut s, &[Key::Esc]); // saved, to the catalog
    assert_eq!(p.names(), ["hello.py", "quad.py"]);
}

#[test]
fn an_error_opens_the_editor_on_its_line() {
    let (mut p, fs, _) = program();
    let mut s = System::default();
    fs.borrow_mut().write("/home/user/programs/bad.py", "x = 1\ny = 2\n    boom\nprint(x)\n", false).unwrap();
    p.tick(&mut s); // the catalog sees the new file
    assert_eq!(p.names(), ["bad.py", "hello.py"]);
    p.softkey(2, &mut s); // run bad.py from the catalog
    assert_eq!(p.runner().last_error(), Some("NameError: name 'boom' is not defined (line 3)"));
    assert_eq!(p.softkeys(&s)[0], "fix");
    p.softkey(0, &mut s);
    assert_eq!(p.editor().cursor(), (2, 4), "line 3, after its indentation");
    assert_eq!(p.editor().message(), Some("NameError: name 'boom' is not defined (line 3)"));
}

#[test]
fn the_editor_indents_python_and_inserts_snippets() {
    let (mut p, _, _) = program();
    let mut s = System::default();
    p.softkey(1, &mut s);
    press(&mut p, &mut s, &letters("t"));
    press(&mut p, &mut s, &[Key::Enter, Key::D1]); // Empty
    p.insert("def f(x):");
    press(&mut p, &mut s, &[Key::Enter]);
    assert_eq!(p.editor().cursor(), (1, 4), "one level in after the colon");
    p.insert("return x");
    press(&mut p, &mut s, &[Key::Enter]);
    assert_eq!(p.editor().cursor(), (2, 0), "one level out after return");
    p.softkey(2, &mut s); // snip
    press(&mut p, &mut s, &[Key::D1]); // if / else
    assert_eq!(p.editor().text(), "def f(x):\n    return x\nif :\n    pass\nelse:\n    pass");
}

#[test]
fn the_bracket_key_closes_an_open_bracket_in_the_editor() {
    // The owner's report: (), the cursor after it, Backspace, the bracket key: "()" not "(()".
    let (mut p, _, _) = program();
    let mut s = System::default();
    p.softkey(1, &mut s);
    press(&mut p, &mut s, &letters("t"));
    press(&mut p, &mut s, &[Key::Enter, Key::D1]); // Empty
    press(&mut p, &mut s, &[Key::Paren]);
    assert_eq!((p.editor().text().as_str(), p.editor().cursor()), ("()", (0, 1)));
    press(&mut p, &mut s, &[Key::Right, Key::Backspace]);
    assert_eq!((p.editor().text().as_str(), p.editor().cursor()), ("(", (0, 1)));
    press(&mut p, &mut s, &[Key::Paren]);
    assert_eq!((p.editor().text().as_str(), p.editor().cursor()), ("()", (0, 2)));
    press(&mut p, &mut s, &[Key::Paren]);
    assert_eq!((p.editor().text().as_str(), p.editor().cursor()), ("()()", (0, 3)), "balanced: a new pair");
}

#[test]
fn names_are_checked_and_delete_asks() {
    let (mut p, fs, _) = program();
    let mut s = System::default();
    p.softkey(1, &mut s);
    press(&mut p, &mut s, &[Key::Alpha]); // Alpha off: digits
    press(&mut p, &mut s, &[Key::D2]);
    press(&mut p, &mut s, &[Key::Alpha, Key::Alpha]); // lowercase lock again
    press(&mut p, &mut s, &letters("x"));
    press(&mut p, &mut s, &[Key::Enter]);
    assert_eq!(p.names(), ["hello.py"], "2x is not a name");
    p.softkey(1, &mut s);
    press(&mut p, &mut s, &letters("hello"));
    press(&mut p, &mut s, &[Key::Enter]);
    assert!(
        fs.borrow().read("/home/user/programs/hello.py").unwrap().contains("Run me"),
        "an existing program is kept"
    );
    p.softkey(4, &mut s); // delete
    press(&mut p, &mut s, &[Key::Esc]);
    assert_eq!(p.names(), ["hello.py"], "Esc: kept");
    p.softkey(4, &mut s);
    press(&mut p, &mut s, &[Key::Enter]);
    assert!(p.names().is_empty());
}

/// Every template runs on the real interpreter, given a key, a line or a CAS answer when it asks.
#[cfg(not(target_arch = "arm"))]
#[test]
fn every_template_runs() {
    use prisme_python::Live;
    for (name, code) in TEMPLATES {
        let mut py = prisme_python::process::Process::new();
        assert!(py.start(code), "{name}");
        let end = std::time::Instant::now() + std::time::Duration::from_secs(10);
        let error = loop {
            assert!(std::time::Instant::now() < end, "{name} still runs");
            match py.next() {
                None => std::thread::sleep(std::time::Duration::from_millis(2)),
                Some(Live::Print(_)) => {}
                Some(Live::Call(verb, _)) => py.answer(Ok(match verb.as_str() {
                    "input" => "3".into(),
                    "wait_key" => "enter".into(),
                    "cas" => "x".into(),
                    _ => String::new(),
                })),
                Some(Live::Done(e)) => break e,
            }
        };
        assert_eq!(error, None, "{name}");
    }
}

#[test]
fn a_tap_on_the_name_being_typed_puts_the_cursor_there() {
    use prisme_hal::TouchPhase;
    let (mut p, fs, _) = program();
    let mut s = System::default();
    p.softkey(1, &mut s); // new: asks for a name
    press(&mut p, &mut s, &letters("qd"));
    let x = 6 + prisme_ui::font::advance("Name:") + 4 + prisme_ui::font::advance("q");
    let y = prisme_ui::CONTENT.top_left.y + prisme_ui::CONTENT.size.height as i32 - prisme_ui::font::ROW - 4 + 3;
    p.handle(Event::Touch { x: x as u16, y: y as u16, phase: TouchPhase::Up }, &mut s);
    press(&mut p, &mut s, &letters("ua"));
    press(&mut p, &mut s, &[Key::Enter, Key::D3]);
    assert!(fs.borrow().exists("/home/user/programs/quad.py"));
}
