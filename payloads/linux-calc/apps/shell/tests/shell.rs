use prisme_hal::{Battery, Clock};
use prisme_shell::{Kind, Shell};
use prisme_ui::{Angle, AppAction, Entry, System};

fn sys() -> System {
    System {
        clock: Some(Clock { year: 2026, month: 12, day: 17, hour: 14, minute: 32 }),
        battery: Some(Battery { percent: 87, charging: true, plugged: true, full: false }),
        ..System::default()
    }
}

fn out(sh: &mut Shell, s: &mut System, cmd: &str) -> (Kind, String) {
    sh.run(cmd, s);
    sh.lines().last().cloned().unwrap()
}

#[test]
fn starts_in_home_and_navigates_like_linux() {
    let (mut sh, mut s) = (Shell::new(), sys());
    assert_eq!(out(&mut sh, &mut s, "pwd").1, "/home/user");
    assert_eq!(out(&mut sh, &mut s, "ls").1, "notes.txt  programs/");
    sh.run("cd programs", &mut s);
    assert_eq!(sh.cwd(), "/home/user/programs");
    sh.run("cd ../..", &mut s);
    assert_eq!(sh.cwd(), "/home");
    sh.run("cd", &mut s);
    assert_eq!(sh.cwd(), "/home/user", "cd alone goes home");
    assert_eq!(out(&mut sh, &mut s, "cd nowhere"), (Kind::Error, "cd: nowhere: No such file or directory".into()));
    assert_eq!(out(&mut sh, &mut s, "cat /etc/hostname").1, "pr1sme");
}

#[test]
fn files_redirect_copy_move_remove() {
    let (mut sh, mut s) = (Shell::new(), sys());
    sh.run("echo \"hello  world\" > a.txt", &mut s);
    sh.run("echo again >> a.txt", &mut s);
    assert_eq!(sh.fs().read("/home/user/a.txt").unwrap(), "hello  world\nagain\n");
    sh.run("mkdir -p x/y/z", &mut s);
    assert!(sh.fs().is_dir("/home/user/x/y/z"));
    sh.run("cp a.txt x/y", &mut s);
    assert!(sh.fs().exists("/home/user/x/y/a.txt"));
    sh.run("mv a.txt b.txt", &mut s);
    assert!(!sh.fs().exists("/home/user/a.txt") && sh.fs().exists("/home/user/b.txt"));
    assert_eq!(out(&mut sh, &mut s, "rm x"), (Kind::Error, "rm: x: Is a directory (use rm -r)".into()));
    sh.run("rm -r x", &mut s);
    assert!(!sh.fs().exists("/home/user/x"));
    sh.run("touch empty", &mut s);
    sh.run("ls -l", &mut s);
    let listing: Vec<&str> = sh.lines().iter().rev().take(4).map(|(_, l)| l.as_str()).collect();
    assert!(listing.contains(&"-      0  empty"), "{listing:?}");
    assert!(listing.contains(&"d      0  programs/"), "{listing:?}");
}

#[test]
fn system_commands() {
    let (mut sh, mut s) = (Shell::new(), sys());
    assert_eq!(out(&mut sh, &mut s, "date").1, "Thu 17 Dec 2026 14:32");
    assert_eq!(out(&mut sh, &mut s, "battery").1, "Battery 0: Charging, 87%");
    assert_eq!(out(&mut sh, &mut s, "whoami").1, "user");
    assert!(out(&mut sh, &mut s, "uname -a").1.starts_with("Pr1sme pr1sme"));
    sh.run("settings angle deg", &mut s);
    assert_eq!(s.angle, Angle::Deg);
    sh.run("settings entry rpn+", &mut s);
    assert_eq!(s.entry, Entry::RpnPlus);
    assert_eq!(out(&mut sh, &mut s, "settings angle sideways").0, Kind::Error);
}

#[test]
fn it_is_not_a_calculator() {
    let (mut sh, mut s) = (Shell::new(), sys());
    assert_eq!(out(&mut sh, &mut s, "2+3"), (Kind::Error, "2+3: command not found".into()));
}

#[test]
fn history_clear_exit() {
    let (mut sh, mut s) = (Shell::new(), sys());
    sh.run("pwd", &mut s);
    sh.run("ls", &mut s);
    assert_eq!(out(&mut sh, &mut s, "history").1, "   3  history");
    sh.run("clear", &mut s);
    assert!(sh.lines().is_empty());
    assert_eq!(sh.run("exit", &mut s), AppAction::Exit);
}

/// Evaluates sums like "1+2" and records what it ran.
struct Py(std::rc::Rc<std::cell::RefCell<Vec<String>>>);

impl prisme_python::Python for Py {
    fn name(&mut self) -> String {
        "Python 3.13.0".into()
    }
    fn run(&mut self, code: &str, _: &mut dyn prisme_python::Host) -> prisme_python::Output {
        self.0.borrow_mut().push(code.into());
        let text = match code {
            "1+2" => "3\n".to_string(),
            c if c.starts_with("for") => "0\n1\n".to_string(),
            c if c.contains("print('hi')") => "hi\n".to_string(),
            _ => String::new(),
        };
        let error = (code == "1/0").then(|| "ZeroDivisionError: division by zero".to_string());
        prisme_python::Output { text, error }
    }
    fn restart(&mut self) {}
}

#[test]
fn python_in_the_shell() {
    let ran = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let mut sh = Shell::new().with_python(Box::new(Py(ran.clone())), Box::new(prisme_cas::Unavailable));
    let mut s = sys();
    // One line, then a file.
    assert_eq!(out(&mut sh, &mut s, "python -c 1+2"), (Kind::Output, "3".into()));
    out(&mut sh, &mut s, "echo \"print('hi')\" > hi.py");
    assert_eq!(out(&mut sh, &mut s, "python hi.py"), (Kind::Output, "hi".into()));
    // Interactive: >>> prompt, a block, an error, exit().
    out(&mut sh, &mut s, "python");
    assert_eq!(out(&mut sh, &mut s, "1+2"), (Kind::Output, "3".into()));
    sh.run("for i in range(2):", &mut s);
    sh.run("    print(i)", &mut s);
    assert_eq!(out(&mut sh, &mut s, ""), (Kind::Output, "1".into()));
    assert_eq!(ran.borrow().last().unwrap(), "for i in range(2):\n    print(i)");
    assert_eq!(out(&mut sh, &mut s, "1/0").0, Kind::Error);
    sh.run("exit()", &mut s);
    assert_eq!(out(&mut sh, &mut s, "pwd").1, "/home/user", "back to the shell");
}

#[test]
fn python_in_the_shell_follows_exam_mode() {
    let ran = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let mut sh = Shell::new().with_python(Box::new(Py(ran)), Box::new(prisme_cas::Unavailable));
    let mut s = System { exam: true, ..sys() };
    assert_eq!(out(&mut sh, &mut s, "python -c 1+2"), (Kind::Error, "python: not available in exam mode".into()));
}

#[test]
fn an_exam_ends_python_already_open_in_the_shell() {
    let ran = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let mut sh = Shell::new().with_python(Box::new(Py(ran.clone())), Box::new(prisme_cas::Unavailable));
    let mut s = sys();
    out(&mut sh, &mut s, "python");
    s.exam = true;
    assert_eq!(out(&mut sh, &mut s, "1+2"), (Kind::Error, "python: not available in exam mode".into()));
    assert!(ran.borrow().is_empty());
    assert_eq!(out(&mut sh, &mut s, "pwd").1, "/home/user", "back to the shell");
}

#[test]
fn python_output_goes_to_a_file() {
    let ran = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let mut sh = Shell::new().with_python(Box::new(Py(ran)), Box::new(prisme_cas::Unavailable));
    let mut s = sys();
    sh.run("python -c 1+2 > r.txt", &mut s);
    assert_eq!(out(&mut sh, &mut s, "cat r.txt"), (Kind::Output, "3".into()));
    assert_eq!(out(&mut sh, &mut s, "python -c 1/0 > r.txt").0, Kind::Error);
}

#[test]
fn a_tap_on_the_entry_line_puts_the_cursor_there() {
    use prisme_hal::{Event, Key, TouchPhase};
    use prisme_ui::App;
    let (mut sh, mut s) = (Shell::new(), sys());
    let press = |sh: &mut Shell, s: &mut System, k: Key| sh.handle(Event::Key { key: k, pressed: true }, s);
    // Small letters locked, "pd" typed; a tap after the p (fixed cells after the "~$" prompt).
    for k in [Key::Alpha, Key::Alpha] {
        press(&mut sh, &mut s, k);
    }
    for c in ['p', 'd'] {
        press(&mut sh, &mut s, Key::for_alpha(c).unwrap());
    }
    let w = prisme_ui::font::MONO_W;
    let x = (6 + 2 * w + 2 + w) as u16;
    let y = (prisme_ui::CONTENT.top_left.y + prisme_ui::CONTENT.size.height as i32 - prisme_ui::font::ROW) as u16;
    assert_eq!(sh.handle(Event::Touch { x, y, phase: TouchPhase::Up }, &mut s), AppAction::Redraw);
    press(&mut sh, &mut s, Key::for_alpha('w').unwrap());
    press(&mut sh, &mut s, Key::Enter);
    assert_eq!(sh.lines().last().unwrap().1, "/home/user", "pwd ran");
}
