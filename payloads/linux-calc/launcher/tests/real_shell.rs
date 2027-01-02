//! The Shell app as a real shell (where the platform can start one) and the exam rule
//! (ADR-0016): never a real shell during an exam; one running when an exam starts is killed.
//!
//! A scripted pseudo-terminal stands in for the shell (deterministic: no host shell in the
//! golden images); on Linux one test also runs a real `/bin/sh` on a real pseudo-terminal.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::path::PathBuf;
use std::rc::Rc;

use prisme_hal::headless::{read_png_rgb, write_png};
use prisme_hal::{Battery, Clock, Event, Framebuffer, Key, Pty, PtyRead, PtySpawn};
use prisme_launcher::{AppId, Host, Theme, DARK, LIGHT};
use prisme_ui::System;

const CLOCK: Clock = Clock { year: 2026, month: 12, day: 17, hour: 14, minute: 32 };
const BATTERY: Battery = Battery { percent: 87, charging: false, plugged: false, full: false };

fn key(k: Key) -> Event {
    Event::Key { key: k, pressed: true }
}

/// Press and release each key, as the keyboard does (a modifier held down holds for every
/// key pressed while it is down: prisme_ui::held).
fn press(h: &mut Host, keys: &[Key]) {
    for &k in keys {
        h.handle(key(k));
        h.handle(Event::Key { key: k, pressed: false });
    }
}

/// The keys a person presses to type `s`: Key::for_char, as the device's PC keyboard does; `|`
/// from the Toolbox (the first of its signs).
fn type_text(h: &mut Host, s: &str) {
    for c in s.chars() {
        if c == '|' {
            press(h, &[Key::Toolbox, Key::Enter]);
            continue;
        }
        let keys = Key::for_char(c);
        assert!(!keys.is_empty(), "no key types {c:?}");
        press(h, &keys);
    }
}

/// What a scripted shell has seen and done.
#[derive(Default)]
struct State {
    /// Waiting to be read by the terminal.
    out: VecDeque<u8>,
    /// Everything typed into it.
    typed: Vec<u8>,
    /// The line being typed (the script answers it on Enter).
    line: Vec<u8>,
    size: (u16, u16),
    ended: bool,
    killed: bool,
    dropped: bool,
}

/// A pseudo-terminal whose "shell" echoes what is typed and answers a few command lines.
struct Scripted(Rc<RefCell<State>>);

const PROMPT: &str = "~ # ";

fn answer(line: &str) -> String {
    match line {
        "ls -l" => concat!(
            "total 12\r\n",
            "drwxr-xr-x    2 root     root          60 Dec 17 14:30 \x1b[1;34mprograms\x1b[0m\r\n",
            "-rw-r--r--    1 root     root         112 Dec 17 14:30 notes.txt\r\n",
            "-rwxr-xr-x    1 root     root          48 Dec 17 14:31 \x1b[1;32mrun.sh\x1b[0m\r\n",
            "lrwxrwxrwx    1 root     root           9 Dec 17 14:31 \x1b[1;36mlog\x1b[0m -> /var/log\r\n",
        )
        .into(),
        "dmesg | tail -3" => concat!(
            "[    1.204511] imx-sdma 20ec000.sdma: firmware not found\r\n",
            "[    1.873920] input: 20b8000.kpp as /devices/soc0/kpp\r\n",
            "[    2.310044] \x1b[31mmxsfb 21c8000.lcdif: no panel\x1b[0m\r\n",
        )
        .into(),
        "echo PRISME-42" => "PRISME-42\r\n".into(),
        "seq 40" => (1..=40).map(|i| format!("{i}\r\n")).collect(),
        "exit" => String::new(),
        "" => String::new(),
        other => format!("sh: {}: not found\r\n", other.split(' ').next().unwrap_or("")),
    }
}

impl Pty for Scripted {
    fn read(&mut self, buf: &mut [u8]) -> PtyRead {
        let mut s = self.0.borrow_mut();
        if s.out.is_empty() {
            return if s.ended { PtyRead::Closed } else { PtyRead::Empty };
        }
        let n = buf.len().min(s.out.len()).min(7); // a few bytes at a time: sequences get split
        for b in buf.iter_mut().take(n) {
            *b = s.out.pop_front().unwrap();
        }
        PtyRead::Data(n)
    }

    fn write(&mut self, data: &[u8]) -> bool {
        let mut s = self.0.borrow_mut();
        if s.ended {
            return false;
        }
        s.typed.extend_from_slice(data);
        for &b in data {
            match b {
                b'\r' => {
                    let line = String::from_utf8_lossy(&std::mem::take(&mut s.line)).to_string();
                    let mut reply = format!("\r\n{}", answer(&line));
                    if line == "exit" {
                        s.ended = true;
                    } else {
                        reply.push_str(PROMPT);
                    }
                    s.out.extend(reply.bytes());
                }
                0x7F => {
                    if s.line.pop().is_some() {
                        s.out.extend(b"\x08\x1b[K");
                    }
                }
                0x20..=0x7E => {
                    s.line.push(b);
                    s.out.push_back(b);
                }
                _ => {}
            }
        }
        true
    }

    fn resize(&mut self, cols: u16, rows: u16) {
        self.0.borrow_mut().size = (cols, rows);
    }

    fn pid(&self) -> u32 {
        4242
    }

    fn kill(&mut self) {
        let mut s = self.0.borrow_mut();
        s.killed = true;
        s.ended = true;
    }
}

impl Drop for Scripted {
    fn drop(&mut self) {
        self.0.borrow_mut().dropped = true;
    }
}

/// The scripted shells a platform terminal started, first first.
type Started = Rc<RefCell<Vec<Rc<RefCell<State>>>>>;

/// A platform terminal starting scripted shells; the states of those it started.
fn scripted() -> (PtySpawn, Started) {
    let started: Started = Default::default();
    let list = started.clone();
    let spawn: PtySpawn = Rc::new(move |cols, rows| {
        let s = Rc::new(RefCell::new(State { size: (cols, rows), ..State::default() }));
        s.borrow_mut().out.extend(PROMPT.bytes());
        list.borrow_mut().push(s.clone());
        Ok(Box::new(Scripted(s)) as Box<dyn Pty>)
    });
    (spawn, started)
}

fn host(theme: Theme) -> Host {
    let mut sys = System { theme, clock: Some(CLOCK), battery: Some(BATTERY), ..System::default() };
    sys.millis = Some(0);
    Host::new(sys)
}

/// Let time pass so the terminal reads what the shell printed.
fn settle(h: &mut Host) {
    for _ in 0..50 {
        h.sys.millis = Some(h.sys.millis.unwrap_or(0) + 20);
        h.tick();
    }
}

fn allow_shell_in_exams(h: &mut Host) {
    let i = prisme_ui::system::EXAM_APPS.iter().position(|a| *a == "Shell").unwrap();
    h.sys.exam_cfg.toggle(i);
    assert!(!h.sys.exam_cfg.blocks("Shell"));
}

/// Draw the screen and return it as RGB, for comparing two moments.
fn screen(h: &Host) -> Vec<[u8; 3]> {
    let mut fb = Framebuffer::new();
    h.draw(&mut fb);
    fb.to_rgb888()
}

fn golden(h: &Host, file: &str) {
    let mut fb = Framebuffer::new();
    h.draw(&mut fb);
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/golden").join(file);
    if std::env::var_os("UPDATE_GOLDEN").is_some() || !path.exists() {
        write_png(&fb, &path).unwrap();
        if std::env::var_os("UPDATE_GOLDEN").is_none() {
            panic!("golden image was missing: created {}, review and commit it", path.display());
        }
    }
    let want = read_png_rgb(&path).unwrap();
    let diff = want.iter().zip(&fb.to_rgb888()).filter(|(a, b)| a != b).count();
    assert_eq!(diff, 0, "{diff} pixels differ from {}", path.display());
}

#[test]
fn without_a_platform_terminal_the_shell_is_the_built_in_one() {
    let mut h = host(LIGHT);
    h.open(AppId::Shell);
    type_text(&mut h, "pwd");
    h.handle(key(Key::Enter));
    assert!(h.take_log().iter().all(|l| !l.starts_with("shell:")));
    assert_eq!(h.app_name(), Some("Shell"));
}

#[test]
fn the_shell_app_runs_the_platform_shell_and_types_into_it() {
    let (spawn, started) = scripted();
    let mut h = host(LIGHT);
    h.set_terminal(Some(spawn));
    h.handle(key(Key::D5)); // Shell
    assert_eq!(h.app_name(), Some("Shell"));
    assert_eq!(started.borrow().len(), 1);
    let s = started.borrow()[0].clone();
    assert_eq!(s.borrow().size, (52, 19), "the terminal's size, given when the shell starts");
    assert!(h.take_log().iter().any(|l| l == "shell: started (pid 4242)"));

    type_text(&mut h, "ls -l");
    h.handle(key(Key::Enter));
    assert_eq!(s.borrow().typed, b"ls -l\r");
    s.borrow_mut().typed.clear();
    // Calculator keys: Esc is Ctrl-C, arrows and Backspace as a terminal sends them, the
    // bracket key types "()" and steps back between them, Shift+Backspace deletes forward.
    press(&mut h, &[Key::Esc, Key::Up, Key::Left, Key::Backspace, Key::Paren, Key::Shift, Key::Backspace]);
    press(&mut h, &[Key::Shift, Key::Left, Key::Shift, Key::Right, Key::Sin]);
    assert_eq!(s.borrow().typed, b"\x03\x1b[A\x1b[D\x7f()\x1b[D\x1b[3~\x1b[H\x1b[Fsin()\x1b[D");
    s.borrow_mut().typed.clear();
    // Soft keys: Ctrl-C, Tab, Ctrl-D; `keys` opens the Toolbox, which types what it holds.
    h.handle(Event::Touch { x: 10, y: 235, phase: prisme_hal::TouchPhase::Up });
    h.handle(Event::Touch { x: 60, y: 235, phase: prisme_hal::TouchPhase::Up });
    h.handle(Event::Touch { x: 110, y: 235, phase: prisme_hal::TouchPhase::Up });
    assert_eq!(s.borrow().typed, b"\x03\t\x04");
    s.borrow_mut().typed.clear();
    h.handle(Event::Touch { x: 220, y: 235, phase: prisme_hal::TouchPhase::Up });
    assert!(h.toolbox_open());
    h.handle(key(Key::Enter)); // the first sign: |
    assert!(!h.toolbox_open());
    assert_eq!(s.borrow().typed, b"|");
    // The Toolbox key does the same.
    h.handle(key(Key::Toolbox));
    assert!(h.toolbox_open());
    h.handle(key(Key::Esc));
    assert!(!s.borrow().killed);
}

#[test]
fn leaving_keeps_the_shell_running_and_coming_back_shows_it() {
    let (spawn, started) = scripted();
    let mut h = host(LIGHT);
    h.set_terminal(Some(spawn));
    h.open(AppId::Shell);
    type_text(&mut h, "echo PRISME-42");
    h.handle(key(Key::Enter));
    settle(&mut h);
    let before = screen(&h);
    // The `exit` soft key leaves the app; the shell goes on.
    h.handle(Event::Touch { x: 300, y: 235, phase: prisme_hal::TouchPhase::Up });
    assert_eq!(h.app_name(), None);
    assert_eq!(h.kept(), 1);
    assert!(!started.borrow()[0].borrow().dropped);
    h.open(AppId::Shell);
    assert_eq!(started.borrow().len(), 1, "the same shell, not a new one");
    assert_eq!(screen(&h), before);
}

#[test]
fn when_the_shell_ends_enter_starts_a_new_one() {
    let (spawn, started) = scripted();
    let mut h = host(LIGHT);
    h.set_terminal(Some(spawn));
    h.open(AppId::Shell);
    type_text(&mut h, "exit");
    h.handle(key(Key::Enter));
    settle(&mut h);
    assert_eq!(h.app_name(), Some("Shell"));
    h.handle(key(Key::Enter));
    assert_eq!(started.borrow().len(), 2);
    settle(&mut h);
    // Esc leaves an ended shell.
    type_text(&mut h, "exit");
    h.handle(key(Key::Enter));
    settle(&mut h);
    h.handle(key(Key::Esc));
    assert_eq!(h.app_name(), None);
}

#[test]
fn a_shell_that_cannot_start_falls_back_to_the_built_in_one() {
    let mut h = host(LIGHT);
    h.set_terminal(Some(Rc::new(|_, _| Err("/bin/sh: No such file or directory".into()))));
    h.open(AppId::Shell);
    assert_eq!(h.app_name(), Some("Shell"));
    assert!(h.take_log().iter().any(|l| l.contains("cannot start a real shell: /bin/sh")));
    type_text(&mut h, "pwd");
    h.handle(key(Key::Enter)); // the built-in shell answers
}

// ---- exam mode (ADR-0016) ----

#[test]
fn an_exam_kills_a_real_shell_kept_in_the_background_even_if_it_allows_the_shell() {
    for allow in [false, true] {
        let (spawn, started) = scripted();
        let mut h = host(LIGHT);
        h.set_terminal(Some(spawn));
        if allow {
            allow_shell_in_exams(&mut h);
        }
        h.open(AppId::Shell);
        h.handle(key(Key::Apps));
        h.open(AppId::Calc);
        h.handle(key(Key::Apps));
        assert_eq!(h.kept(), 2);
        h.take_log();
        h.sys.exam = true;
        h.tick(); // the exam starts
        let s = started.borrow()[0].clone();
        assert!(s.borrow().killed && s.borrow().dropped, "allowed {allow}: the shell and its session were killed");
        assert_eq!(h.kept(), 1, "Calc stays");
        assert!(h.take_log().iter().any(|l| l == "exam: the real shell was ended"));
    }
}

#[test]
fn an_exam_starting_while_the_real_shell_is_open_closes_it() {
    let (spawn, started) = scripted();
    let mut h = host(LIGHT);
    h.set_terminal(Some(spawn));
    allow_shell_in_exams(&mut h);
    h.open(AppId::Shell);
    h.sys.exam = true; // however it started (a timer, another way in)
    h.handle(key(Key::D1));
    assert_eq!(h.app_name(), None, "back to the home screen");
    let s = started.borrow()[0].clone();
    assert!(s.borrow().killed && s.borrow().dropped);
    assert!(s.borrow().typed.is_empty(), "the key never reached the shell");
}

#[test]
fn no_real_shell_starts_during_an_exam() {
    let (spawn, started) = scripted();
    let mut h = host(LIGHT);
    h.set_terminal(Some(spawn));
    h.sys.exam = true;
    h.tick();
    // Blocked (the default): the placeholder.
    h.open(AppId::Shell);
    assert_eq!(started.borrow().len(), 0);
    h.handle(key(Key::Apps));
    // Allowed: the built-in shell, which runs its own commands (no Python: blocked too).
    allow_shell_in_exams(&mut h);
    h.open(AppId::Shell);
    assert_eq!(h.app_name(), Some("Shell"));
    type_text(&mut h, "ls");
    h.handle(key(Key::Enter));
    assert_eq!(started.borrow().len(), 0, "no shell was started");
    h.handle(key(Key::Apps));
    assert_eq!(h.kept(), 1, "the built-in shell is kept during the exam");
    // After the exam the Shell is the real one again.
    h.sys.exam = false;
    h.tick();
    assert_eq!(h.kept(), 0, "the exam's built-in shell is dropped");
    h.open(AppId::Shell);
    assert_eq!(started.borrow().len(), 1);
}

// ---- golden images ----

fn golden_session(theme: Theme, file: &str) {
    let (spawn, _) = scripted();
    let mut h = host(theme);
    h.set_terminal(Some(spawn));
    h.open(AppId::Shell);
    for cmd in ["ls -l", "dmesg | tail -3", "echo PRISME-42", "reboto"] {
        type_text(&mut h, cmd);
        h.handle(key(Key::Enter));
        settle(&mut h);
    }
    type_text(&mut h, "micropytho");
    press(&mut h, &[Key::Shift]); // Shift, Alpha: a capital for the next key: "A" at the bottom right
    press(&mut h, &[Key::Alpha]);
    settle(&mut h);
    golden(&h, file);
}

#[test]
fn golden_real_shell_light() {
    golden_session(LIGHT, "realshell-light.png");
}

#[test]
fn golden_real_shell_dark() {
    golden_session(DARK, "realshell-dark.png");
}

/// Scrolled back after `seq 40`, by a drag and Shift+↑: the top bar says how far.
#[test]
fn golden_real_shell_scrolled_back() {
    let (spawn, _) = scripted();
    let mut h = host(LIGHT);
    h.set_terminal(Some(spawn));
    h.open(AppId::Shell);
    for cmd in ["ls -l", "seq 40"] {
        type_text(&mut h, cmd);
        h.handle(key(Key::Enter));
        settle(&mut h);
    }
    // A drag down by 15 rows of 11 px, then Shift+↑ and ↑ (two more), ← (a page: the top).
    h.handle(Event::Touch { x: 150, y: 30, phase: prisme_hal::TouchPhase::Down });
    for y in (40..=200).step_by(10) {
        h.handle(Event::Touch { x: 150, y, phase: prisme_hal::TouchPhase::Move });
    }
    h.handle(Event::Touch { x: 150, y: 200, phase: prisme_hal::TouchPhase::Up });
    press(&mut h, &[Key::Shift, Key::Up, Key::Up, Key::Left]);
    golden(&h, "realshell-scrolled.png");
    // A key goes back to the bottom: the live screen with the cursor.
    let back = screen(&h);
    h.handle(key(Key::Esc));
    assert_ne!(screen(&h), back);
}

#[test]
fn golden_real_shell_toolbox() {
    let (spawn, _) = scripted();
    let mut h = host(LIGHT);
    h.set_terminal(Some(spawn));
    h.open(AppId::Shell);
    settle(&mut h);
    h.handle(key(Key::Toolbox));
    h.handle(key(Key::Down));
    golden(&h, "realshell-toolbox.png");
}

// ---- a real shell on a real pseudo-terminal ----

#[cfg(target_os = "linux")]
mod linux {
    use super::*;
    use prisme_hal_linux::pty::{spawner, ShellConfig};
    use std::time::{Duration, Instant};

    fn alive(pid: u32) -> bool {
        std::fs::read_to_string(format!("/proc/{pid}/stat")).is_ok_and(|s| !s.contains(") Z "))
    }

    /// Tick in real time until the screen shows `want`.
    fn wait_for(h: &mut Host, shell: &dyn Fn(&Host) -> String, want: &str) -> String {
        let start = Instant::now();
        loop {
            h.sys.millis = Some(start.elapsed().as_millis() as u64);
            h.tick();
            let text = shell(h);
            if text.contains(want) || start.elapsed() > Duration::from_secs(10) {
                return text;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn a_real_sh_runs_typed_commands_and_an_exam_kills_it_with_its_jobs() {
        let home = std::env::temp_dir().join(format!("prisme-realshell-{}", std::process::id()));
        std::fs::create_dir_all(&home).unwrap();
        let cfg = ShellConfig { program: "/bin/sh".into(), args: vec![], home: home.clone() };
        let mut h = host(LIGHT);
        h.set_terminal(Some(spawner(cfg)));
        h.open(AppId::Shell);
        let pid: u32 = h
            .take_log()
            .iter()
            .find_map(|l| l.strip_prefix("shell: started (pid ")?.strip_suffix(')')?.parse().ok())
            .expect("the shell's pid is logged");
        assert!(alive(pid));
        // Read the screen through the host's drawing? The emulator's text is enough: the pwd
        // and the arithmetic come back from a real shell, typed with calculator keys.
        let marker = home.join("out");
        type_text(&mut h, &format!("expr 6 \"*\" 7 > {}; pwd >> {}; sleep 300 ; ", marker.display(), marker.display()));
        h.handle(key(Key::Enter));
        let read = |_: &Host| std::fs::read_to_string(&marker).unwrap_or_default();
        let out = wait_for(&mut h, &read, &home.display().to_string());
        assert_eq!(out, format!("42\n{}\n", home.display()), "a real shell ran it, in the home folder");
        // `sleep 300` runs in the foreground now. The exam starts: everything goes at once.
        let session: Vec<u32> = prisme_hal_linux::pty::session_members(std::path::Path::new("/proc"), pid);
        assert!(!session.is_empty(), "sleep runs in the shell's session");
        allow_shell_in_exams(&mut h);
        h.handle(key(Key::Apps));
        h.sys.exam = true;
        h.tick();
        let start = Instant::now();
        while (alive(pid) || session.iter().any(|&p| alive(p))) && start.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(!alive(pid), "the shell was killed when the exam started");
        assert!(session.iter().all(|&p| !alive(p)), "and what it ran");
        assert_eq!(h.kept(), 0);
        let _ = std::fs::remove_dir_all(&home);
    }
}
