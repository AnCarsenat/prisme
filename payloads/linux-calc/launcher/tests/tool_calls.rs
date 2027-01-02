//! Python tools (a program's `@export` functions) called from Calc and the CAS, answering more
//! than a number: a list, a text, or `prisme.graph(...)` that opens Graph. Runs on the real
//! interpreter (CPython in the gauntlet), not under qemu-arm.
#![cfg(not(target_arch = "arm"))]

use prisme_hal::{Event, Key};
use prisme_launcher::{AppId, Host};
use prisme_ui::{Entry, System};

const TOOLS: &str = r#"import prisme

@export
def parabola(a):
    """Plot y = a x^2."""
    return prisme.graph("%g*x^2" % a)

@export
def squares(n):
    """The first n squares."""
    return [k * k for k in range(1, n + 1)]

@export
def hello():
    return "hi\nthere"
"#;

fn host() -> Host {
    let h = Host::new(System { entry: Entry::Algebraic, ..System::default() });
    h.fs().borrow_mut().write("/home/user/programs/tools.py", TOOLS, false).unwrap();
    h
}

fn key(h: &mut Host, k: Key) {
    h.handle(Event::Key { key: k, pressed: true });
    h.handle(Event::Key { key: k, pressed: false });
}

fn enter(h: &mut Host, line: &str) {
    for c in line.chars() {
        h.handle(Event::Char(c));
    }
    key(h, Key::Enter);
}

#[test]
fn a_tool_returning_a_graph_opens_graph() {
    let mut h = host();
    h.open(AppId::Calc);
    enter(&mut h, "parabola(3)");
    assert_eq!(h.app_name(), Some("Graph"), "the tool's prisme.graph opened Graph");
    assert_eq!(h.app_title().as_deref(), Some("Graph Plot"));
}

#[test]
fn a_tool_returning_a_list_or_a_text_shows_it() {
    let mut h = host();
    h.open(AppId::Calc);
    enter(&mut h, "squares(4)");
    enter(&mut h, "hello()");
    enter(&mut h, "squares(2)+1");
    assert_eq!(h.app_name(), Some("Calc"));
    let mut fb = prisme_hal::Framebuffer::new();
    h.draw(&mut fb); // drawn without a panic; the words are checked in the apps' own tests
}

#[test]
fn exam_mode_hides_and_blocks_the_tools() {
    let mut h = host();
    h.sys.exam = true; // blocks Python, and the programs with it
    h.open(AppId::Calc);
    enter(&mut h, "parabola(3)");
    assert_eq!(h.app_name(), Some("Calc"), "nothing ran, nothing opened");
    key(&mut h, Key::Toolbox);
    assert!(h.toolbox_open());
}
