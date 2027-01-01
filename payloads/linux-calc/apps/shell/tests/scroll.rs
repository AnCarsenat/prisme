//! Scrolling back in both shells: a drag, Shift+↑↓, then ↑↓ ←→; typing, new output and Esc go
//! back to the bottom; a full-screen program (the alternate screen) has no scrollback.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;

use prisme_hal::{Event, Key, Pty, PtyRead, TouchPhase};
use prisme_shell::{RealShell, Shell};
use prisme_ui::{App, AppAction, System};

fn key(k: Key) -> Event {
    Event::Key { key: k, pressed: true }
}

fn touch(x: u16, y: u16, phase: TouchPhase) -> Event {
    Event::Touch { x, y, phase }
}

/// A finger down at `y`, moved to `to` in steps of 5 px, lifted there.
fn drag(app: &mut dyn App, s: &mut System, y: u16, to: u16) -> AppAction {
    let mut last = app.handle(touch(100, y, TouchPhase::Down), s);
    let mut at = y as i32;
    while at != to as i32 {
        at += (to as i32 - at).clamp(-5, 5);
        let a = app.handle(touch(100, at as u16, TouchPhase::Move), s);
        if a != AppAction::None {
            last = a;
        }
    }
    app.handle(touch(100, to, TouchPhase::Up), s);
    last
}

// ---- the built-in shell ----

/// A built-in shell with 50 lines of output (more than a screen).
fn long_shell(s: &mut System) -> Shell {
    let mut sh = Shell::new();
    for i in 0..50 {
        sh.run(&format!("echo line{i}"), s);
    }
    sh
}

#[test]
fn built_in_a_drag_scrolls_back_and_a_tap_is_still_a_tap() {
    let mut s = System::default();
    let mut sh = long_shell(&mut s);
    assert_eq!(sh.scrolled_back(), 0);
    // Down by 60 px: five 12-pixel lines back.
    assert_eq!(drag(&mut sh, &mut s, 60, 120), AppAction::Redraw);
    assert_eq!(sh.scrolled_back(), 5);
    assert_eq!(sh.title(&s), "Shell  \u{2191} 5 lines");
    drag(&mut sh, &mut s, 120, 96);
    assert_eq!(sh.scrolled_back(), 3, "up: towards the bottom");
    // Far down: no further than the first line at the top.
    for _ in 0..10 {
        drag(&mut sh, &mut s, 20, 200);
    }
    let max = sh.lines().len() - 16;
    assert_eq!(sh.scrolled_back(), max);
    // A tap on the text does nothing; a tap on the entry line goes back to the bottom.
    sh.handle(touch(30, 60, TouchPhase::Down), &mut s);
    assert_eq!(sh.handle(touch(32, 62, TouchPhase::Up), &mut s), AppAction::None);
    assert_eq!(sh.scrolled_back(), max);
    sh.handle(touch(30, 215, TouchPhase::Down), &mut s);
    assert_eq!(sh.handle(touch(30, 215, TouchPhase::Up), &mut s), AppAction::Redraw);
    assert_eq!(sh.scrolled_back(), 0);
}

#[test]
fn built_in_keys_scroll_and_typing_goes_back_to_the_bottom() {
    let mut s = System::default();
    let mut sh = long_shell(&mut s);
    // Shift+↑: a line back; then ↑ alone goes on (not the history while scrolled back).
    sh.handle(key(Key::Shift), &mut s);
    assert_eq!(sh.handle(key(Key::Up), &mut s), AppAction::Redraw);
    sh.handle(key(Key::Up), &mut s);
    assert_eq!(sh.scrolled_back(), 2);
    // ← a page (15 lines), → a page forward, ↓ a line.
    sh.handle(key(Key::Left), &mut s);
    assert_eq!(sh.scrolled_back(), 17);
    sh.handle(key(Key::Right), &mut s);
    sh.handle(key(Key::Down), &mut s);
    assert_eq!(sh.scrolled_back(), 1);
    // Shift alone does not leave; a typed key does, and types.
    sh.handle(key(Key::Shift), &mut s);
    sh.handle(key(Key::Shift), &mut s);
    assert_eq!(sh.scrolled_back(), 1);
    sh.handle(key(Key::D7), &mut s);
    assert_eq!(sh.scrolled_back(), 0);
    // At the bottom ↑ is the history again.
    sh.handle(key(Key::Backspace), &mut s);
    sh.handle(key(Key::Up), &mut s);
    assert_eq!(sh.scrolled_back(), 0);
    sh.handle(key(Key::Enter), &mut s);
    assert_eq!(sh.lines().last().unwrap().1, "line49", "the last command came back and ran");
    // Esc goes back to the bottom without clearing the line or leaving.
    sh.handle(key(Key::D7), &mut s);
    sh.handle(key(Key::Shift), &mut s);
    sh.handle(key(Key::Up), &mut s);
    assert_eq!(sh.handle(key(Key::Esc), &mut s), AppAction::Redraw);
    assert_eq!(sh.scrolled_back(), 0);
    assert_eq!(sh.handle(key(Key::Esc), &mut s), AppAction::Redraw, "the line is cleared, the shell stays");
}

#[test]
fn built_in_new_output_goes_back_to_the_bottom_and_the_buffer_is_bounded() {
    let mut s = System::default();
    let mut sh = long_shell(&mut s);
    drag(&mut sh, &mut s, 40, 140);
    assert!(sh.scrolled_back() > 0);
    sh.softkey(0, &mut s); // help
    assert_eq!(sh.scrolled_back(), 0);
    for _ in 0..1200 {
        sh.run("echo x", &mut s);
    }
    assert_eq!(sh.lines().len(), prisme_shell::MAX_LINES, "the oldest lines went");
    // A long line wraps into several.
    sh.run(&format!("echo {}", "w".repeat(120)), &mut s);
    let wrapped: Vec<_> = sh.lines().iter().rev().take(3).map(|(_, l)| l.len()).collect();
    assert_eq!(wrapped.iter().sum::<usize>(), 120, "{wrapped:?}");
}

// ---- the real shell's terminal ----

#[derive(Default)]
struct Io {
    out: VecDeque<u8>,
    typed: Vec<u8>,
}

struct Fake(Rc<RefCell<Io>>);

impl Pty for Fake {
    fn read(&mut self, buf: &mut [u8]) -> PtyRead {
        let mut io = self.0.borrow_mut();
        let n = buf.len().min(io.out.len());
        if n == 0 {
            return PtyRead::Empty;
        }
        for b in buf.iter_mut().take(n) {
            *b = io.out.pop_front().unwrap();
        }
        PtyRead::Data(n)
    }
    fn write(&mut self, data: &[u8]) -> bool {
        self.0.borrow_mut().typed.extend_from_slice(data);
        true
    }
    fn resize(&mut self, _: u16, _: u16) {}
    fn pid(&self) -> u32 {
        7
    }
    fn kill(&mut self) {}
}

/// A terminal that printed 100 numbered lines.
fn terminal() -> (RealShell, Rc<RefCell<Io>>, System) {
    let io = Rc::new(RefCell::new(Io::default()));
    let mut t = RealShell::with_pty(Box::new(Fake(io.clone())), None);
    let mut s = System { millis: Some(0), ..System::default() };
    print(&mut t, &io, &mut s, &(0..100).map(|i| format!("line {i}\r\n")).collect::<String>());
    (t, io, s)
}

fn print(t: &mut RealShell, io: &Rc<RefCell<Io>>, s: &mut System, text: &str) {
    io.borrow_mut().out.extend(text.bytes());
    t.tick(s);
}

#[test]
fn terminal_a_drag_and_keys_scroll_and_typing_goes_back() {
    let (mut t, io, mut s) = terminal();
    assert_eq!(t.terminal().scrollback_len(), 100 - 18, "19 rows, the cursor on the last");
    // Down by 55 px: five 11-pixel rows back.
    assert_eq!(drag(&mut t, &mut s, 50, 105), AppAction::Redraw);
    assert_eq!(t.scrolled_back(), 5);
    assert_eq!(t.title(&s), "Shell  \u{2191} 5 lines");
    // ↑ a line, ← a page (18 rows), → back, ↓ a line: nothing reached the shell.
    t.handle(key(Key::Up), &mut s);
    t.handle(key(Key::Left), &mut s);
    assert_eq!(t.scrolled_back(), 24);
    t.handle(key(Key::Right), &mut s);
    t.handle(key(Key::Down), &mut s);
    assert_eq!(t.scrolled_back(), 5);
    assert!(io.borrow().typed.is_empty());
    // A typed key goes back to the bottom, and is typed.
    t.handle(key(Key::D1), &mut s);
    assert_eq!((t.scrolled_back(), io.borrow().typed.as_slice()), (0, &b"1"[..]));
    // At the bottom ↑ is the shell's (history); Shift+↑ scrolls a line.
    t.handle(key(Key::Up), &mut s);
    assert_eq!(io.borrow().typed, b"1\x1b[A");
    t.handle(key(Key::Shift), &mut s);
    t.handle(key(Key::Up), &mut s);
    assert_eq!(t.scrolled_back(), 1);
    // Esc goes back to the bottom; it is not Ctrl-C then.
    t.handle(key(Key::Esc), &mut s);
    assert_eq!((t.scrolled_back(), io.borrow().typed.len()), (0, 4));
    t.handle(key(Key::Esc), &mut s);
    assert_eq!(io.borrow().typed, b"1\x1b[A\x03", "at the bottom Esc is Ctrl-C");
    // No further back than the oldest row.
    for _ in 0..10 {
        drag(&mut t, &mut s, 20, 200);
    }
    assert_eq!(t.scrolled_back(), 82);
}

#[test]
fn terminal_new_output_goes_back_to_the_bottom() {
    let (mut t, io, mut s) = terminal();
    t.handle(key(Key::Shift), &mut s);
    t.handle(key(Key::Up), &mut s);
    t.handle(key(Key::Left), &mut s);
    assert_eq!(t.scrolled_back(), 19);
    // Nothing new: the view stays.
    t.tick(&mut s);
    assert_eq!(t.scrolled_back(), 19);
    print(&mut t, &io, &mut s, "more\r\n");
    assert_eq!(t.scrolled_back(), 0);
    assert_eq!(t.title(&s), "Shell");
}

#[test]
fn terminal_full_screen_programs_have_no_scrollback() {
    let (mut t, io, mut s) = terminal();
    let before = t.terminal().scrollback_len();
    // `less`: the alternate screen, which scrolls on its own.
    print(&mut t, &io, &mut s, "\x1b[?1049h\x1b[H\x1b[2Jpage 1");
    print(&mut t, &io, &mut s, &"\r\nmore".repeat(40));
    assert_eq!(t.terminal().scrollback_len(), before, "less's lines do not join the scrollback");
    // A drag does nothing there, and Shift+↑↓ are the arrows (less scrolls).
    assert_eq!(drag(&mut t, &mut s, 40, 140), AppAction::None);
    assert_eq!(t.scrolled_back(), 0);
    t.handle(key(Key::Shift), &mut s);
    t.handle(key(Key::Up), &mut s);
    t.handle(key(Key::Shift), &mut s);
    t.handle(key(Key::Down), &mut s);
    assert_eq!(io.borrow().typed, b"\x1b[A\x1b[B");
    assert_eq!(t.title(&s), "Shell");
    // less ends: the main screen and its scrollback are back.
    print(&mut t, &io, &mut s, "\x1b[?1049l");
    drag(&mut t, &mut s, 40, 84);
    assert_eq!(t.scrolled_back(), 4);
    assert_eq!(t.terminal().row(0, 4)[..7].iter().map(|c| c.c).collect::<String>(), "line 78");
}

// ---- the clipboard (prisme_ui::clipboard) ----

/// Built-in shell: Shift+↑↓ still scroll back; Shift+←→ select on the command line, and then
/// ↑↓ are the selection's (not the history, not scrolling).
#[test]
fn built_in_selection_is_on_the_command_line() {
    use prisme_ui::clipboard::Clip;
    let mut s = System::default();
    let mut sh = long_shell(&mut s);
    for k in [Key::D1, Key::D2, Key::D3] {
        sh.handle(key(k), &mut s);
    }
    sh.handle(key(Key::Shift), &mut s);
    sh.handle(key(Key::Up), &mut s);
    assert_eq!((sh.scrolled_back(), sh.line()), (1, "123"), "Shift+↑ scrolls back");
    sh.handle(key(Key::Esc), &mut s);
    sh.handle(key(Key::Shift), &mut s);
    sh.handle(key(Key::Left), &mut s);
    sh.handle(key(Key::Up), &mut s); // to the start of the line
    assert_eq!(sh.scrolled_back(), 0, "selecting: ↑ does not scroll");
    assert!(sh.clip(Clip::Copy, &mut s));
    assert_eq!(s.clipboard, "123");
    // Esc ends a selection; the line stays.
    sh.handle(key(Key::Shift), &mut s);
    sh.handle(key(Key::Right), &mut s);
    assert_eq!(sh.handle(key(Key::Esc), &mut s), AppAction::Redraw);
    assert_eq!(sh.line(), "123");
    // Paste at the cursor (after the 1), from scrolled back: back to the bottom.
    drag(&mut sh, &mut s, 60, 120);
    assert!(sh.scrolled_back() > 0);
    assert!(sh.clip(Clip::Paste, &mut s));
    assert_eq!((sh.scrolled_back(), sh.line()), (0, "112323"));
    assert!(sh.clip(Clip::Cut, &mut s), "nothing selected: the whole line");
    assert_eq!((sh.line(), s.clipboard.as_str()), ("", "112323"));
}

/// The terminal: Shift+Menu types the clipboard on one line; nothing to cut or copy.
#[test]
fn terminal_pastes_on_one_line() {
    use prisme_ui::clipboard::Clip;
    let (mut t, io, mut s) = terminal();
    io.borrow_mut().typed.clear();
    assert!(!t.clip(Clip::Paste, &mut s), "an empty clipboard");
    s.clipboard = "ls\nrm -rf x".into();
    assert!(t.clip(Clip::Paste, &mut s));
    assert_eq!(io.borrow().typed, b"ls rm -rf x", "no line break: nothing runs by itself");
    assert!(!t.clip(Clip::Copy, &mut s) && !t.clip(Clip::Cut, &mut s));
}
