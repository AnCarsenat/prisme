//! The Shell app on the calculator: a real Linux shell (BusyBox ash, as root) in a terminal.
//!
//! The platform starts the shell on a pseudo-terminal ([`prisme_hal::PtySpawn`]); this app
//! shows it with [`Terminal`] and types into it. Only the Linux device backend can (the G2 and
//! QEMU); elsewhere the launcher opens the built-in [`crate::Shell`].
//!
//! Keys, with the calculator's Alpha and Shift rules ([`prisme_ui::input`]): letters, digits and
//! signs type as in every text entry (a key that types `()` leaves the cursor between them, as
//! in the other apps, so `)` is →). Enter, Backspace (Shift: Delete), the arrows (Shift+←→: line
//! start and end). Esc is Ctrl-C. The Toolbox key
//! (and the `keys` soft key) gives the other signs (`| & $ ~ \ '`…), control keys (Ctrl-C, D, Z,
//! L, Esc, Tab) and common commands.
//!
//! Soft keys: Ctrl-C, Tab, Ctrl-D, clear, keys, exit. `exit` (or Apps) leaves the app with the
//! shell still running; it comes back as it was. When the shell ends (`exit`, Ctrl-D), Enter
//! starts a new one.
//!
//! **Clipboard** ([`prisme_ui::clipboard`]): Shift+Menu types what was copied in the other
//! apps into the shell, on one line (a pasted line break would run a command). The command
//! line is ash's own, so there is no selection here: Shift+←→ stay its start and end, and
//! Shift+Help and Shift+View do nothing.
//!
//! **Scrolling back** ([`crate::scroll`]): a drag, or Shift+↑↓, goes through the last
//! [`SCROLLBACK`] rows that left the top of the screen; while scrolled back ↑↓ go a line and ←→ a
//! page, Esc goes back to the bottom, and any other key or new output does too. A full-screen
//! program (the alternate screen: `vi`, `less`, `top`) has no scrollback: there Shift+↑↓ are the
//! arrows.
//!
//! **Exam mode** (ADR-0016): this app is never open during an exam. It says so
//! ([`App::exam_safe`] is false): the launcher drops it, which kills the shell and everything
//! it started, the moment an exam starts, and opens the built-in shell instead during one (if
//! the exam allows the Shell at all). As a second guard the app kills its shell itself if it
//! ever sees exam mode on.

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use embedded_graphics::mono_font::MonoTextStyle;
use embedded_graphics::pixelcolor::Rgb565;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::{Line, PrimitiveStyle, Rectangle};
use prisme_hal::{Event, Framebuffer, Key, Pty, PtyRead, PtySpawn};
use prisme_ui::font::{CODE, MONO_W};
use prisme_ui::input::{modifier_key, typed_text, Alpha};
use prisme_ui::toolbox::{Line as ToolLine, Toolbox};
use prisme_ui::{App, AppAction, System, Theme, CONTENT};

use crate::scroll::{self, View};
use crate::term::{Attr, Color, Terminal};

/// Terminal size: 52 × 19 cells of 6 × 11 pixels in the content area.
pub const COLS: usize = ((prisme_ui::WIDTH_I - 8) / MONO_W) as usize;
/// Line pitch: the 10-pixel font and one pixel between lines.
pub const PITCH: i32 = prisme_ui::font::CH + 1;
pub const ROWS: usize = ((CONTENT.size.height as i32 - 2) / PITCH) as usize;
const LEFT: i32 = (prisme_ui::WIDTH_I - COLS as i32 * MONO_W) / 2;
const TOP: i32 = CONTENT.top_left.y + 1;
/// Rows kept after they leave the top of the screen.
pub const SCROLLBACK: usize = 1000;
/// Most bytes taken from the shell per tick, so a flood of output keeps the keys responsive.
const READ_PER_TICK: usize = 16 * 1024;
/// Tick often for this long after output or a key, then slow down.
const ACTIVE_MS: u64 = 600;
const FAST_TICK: u32 = 15;
const IDLE_TICK: u32 = 200;

const SOFTKEYS: [&str; 6] = ["Ctrl-C", "Tab", "Ctrl-D", "clear", "keys", "exit"];

pub struct RealShell {
    term: Terminal,
    pty: Option<Box<dyn Pty>>,
    spawn: Option<PtySpawn>,
    alpha: Alpha,
    shift: bool,
    /// How far back the screen looks (0: following the output).
    view: View,
    /// When there was output or a key last ([`System::millis`]).
    active: u64,
    now: u64,
}

impl RealShell {
    /// Start a shell with `spawn` (the platform's), on a terminal of [`COLS`] × [`ROWS`].
    pub fn spawn(spawn: PtySpawn) -> Result<Self, String> {
        let pty = spawn(COLS as u16, ROWS as u16)?;
        Ok(Self::with_pty(pty, Some(spawn)))
    }

    /// A terminal on a given pseudo-terminal (tests pass a scripted one). `respawn` starts a new
    /// shell when this one has ended.
    pub fn with_pty(pty: Box<dyn Pty>, respawn: Option<PtySpawn>) -> Self {
        RealShell {
            term: Terminal::new(COLS, ROWS, SCROLLBACK),
            pty: Some(pty),
            spawn: respawn,
            alpha: Alpha::Off,
            shift: false,
            view: View::new(),
            active: 0,
            now: 0,
        }
    }

    pub fn terminal(&self) -> &Terminal {
        &self.term
    }

    /// Rows the view is scrolled back (0: at the bottom, following the output).
    pub fn scrolled_back(&self) -> usize {
        self.view.back()
    }

    /// Furthest back the view goes: none on the alternate screen.
    fn max_back(&self) -> usize {
        if self.term.alt_screen() {
            0
        } else {
            self.term.scrollback_len()
        }
    }

    /// The shell is running (not ended, not killed).
    pub fn running(&self) -> bool {
        self.pty.is_some()
    }

    /// The shell's process id.
    pub fn pid(&self) -> Option<u32> {
        self.pty.as_ref().map(|p| p.pid())
    }

    /// End the shell and its whole session now.
    pub fn kill(&mut self) {
        if let Some(mut p) = self.pty.take() {
            p.kill();
        }
    }

    fn send(&mut self, bytes: &[u8]) -> AppAction {
        self.active = self.now;
        self.view.bottom(); // typing follows the output again
        match &mut self.pty {
            Some(p) => {
                p.write(bytes);
                AppAction::Redraw
            }
            None => AppAction::None,
        }
    }

    /// Take what the shell printed. True if anything changed.
    fn pump(&mut self) -> bool {
        let Some(pty) = &mut self.pty else { return false };
        let mut buf = [0u8; 1024];
        let mut taken = 0;
        let mut changed = false;
        let mut ended = false;
        while taken < READ_PER_TICK {
            match pty.read(&mut buf) {
                PtyRead::Data(n) => {
                    self.term.feed(&buf[..n]);
                    taken += n;
                    changed = true;
                }
                PtyRead::Empty => break,
                PtyRead::Closed => {
                    ended = true;
                    break;
                }
            }
        }
        let replies = self.term.take_replies();
        if !replies.is_empty() {
            pty.write(&replies);
        }
        if ended {
            self.pty = None;
            let note = if self.spawn.is_some() {
                "\r\n[shell ended: Enter starts a new one]\r\n"
            } else {
                "\r\n[shell ended]\r\n"
            };
            self.term.feed(note.as_bytes());
            changed = true;
        }
        if changed {
            self.active = self.now;
            self.view.bottom(); // new output: the live view, as terminals do
        }
        changed
    }

    fn restart(&mut self) -> AppAction {
        let Some(spawn) = self.spawn.clone() else { return AppAction::None };
        match spawn(COLS as u16, ROWS as u16) {
            Ok(p) => {
                self.term.clear_all();
                self.view.bottom();
                self.pty = Some(p);
            }
            Err(e) => self.term.feed(alloc::format!("cannot start a shell: {e}\r\n").as_bytes()),
        }
        AppAction::Redraw
    }

    fn arrow(&self, c: u8) -> Vec<u8> {
        let lead = if self.term.app_cursor() { b'O' } else { b'[' };
        vec![0x1B, lead, c]
    }

    fn key(&mut self, key: Key) -> AppAction {
        if self.pty.is_none() {
            self.view.bottom();
            return match key {
                Key::Enter => self.restart(),
                Key::Esc => AppAction::Exit,
                _ => AppAction::None,
            };
        }
        if modifier_key(key, &mut self.alpha, &mut self.shift) {
            return AppAction::Redraw;
        }
        let shift = core::mem::take(&mut self.shift);
        // Scrolling back (not on the alternate screen: there the keys are the program's).
        if !self.term.alt_screen() {
            if let Some(n) = scroll::key_step(key, shift, self.view.scrolled(), ROWS - 1) {
                return if self.view.by(n, self.max_back()) { AppAction::Redraw } else { AppAction::None };
            }
            if key == Key::Esc && self.view.bottom() {
                return AppAction::Redraw;
            }
        }
        let bytes: Vec<u8> = match key {
            Key::Enter => b"\r".to_vec(),
            Key::Esc => vec![0x03],
            Key::Backspace if shift => b"\x1b[3~".to_vec(),
            Key::Backspace => vec![0x7F],
            Key::Left if shift => self.home_end(b'H'),
            Key::Right if shift => self.home_end(b'F'),
            Key::Up => self.arrow(b'A'),
            Key::Down => self.arrow(b'B'),
            Key::Right => self.arrow(b'C'),
            Key::Left => self.arrow(b'D'),
            _ => {
                self.shift = shift;
                let Some(s) = typed_text(key, &mut self.alpha, &mut self.shift) else { return AppAction::None };
                let mut b = s.clone().into_bytes();
                // Like the other text entries: the cursor goes between the brackets.
                if s.len() > 1 && (s.ends_with("()") || s.ends_with("[]")) {
                    b.extend_from_slice(&self.arrow(b'D'));
                }
                b
            }
        };
        self.send(&bytes)
    }

    fn home_end(&self, c: u8) -> Vec<u8> {
        if self.term.app_cursor() {
            vec![0x1B, b'O', c]
        } else {
            vec![0x1B, b'[', c]
        }
    }

    fn mode(&self) -> &'static str {
        match (self.alpha, self.shift) {
            (Alpha::Off, false) => "",
            (Alpha::Off, true) => "S",
            (Alpha::Upper, _) => "A",
            (Alpha::UpperLock, _) => "A*",
            (Alpha::Lower, _) => "a",
            (Alpha::LowerLock, _) => "a*",
        }
    }
}

/// The Toolbox in the terminal: signs the keys do not type, control keys, commands.
pub fn toolbox() -> Toolbox {
    let item = |label: &str, code: &str, help: &str| ToolLine::item(label, code, help.into());
    let signs: Vec<ToolLine> = [
        ("|", "pipe"),
        ("&", "background, and"),
        ("$", "variable"),
        ("~", "home folder"),
        ("'", "quote"),
        ("\\", "backslash"),
        ("`", "backquote"),
        ("!", "not"),
        ("?", "any character"),
        ("%", "percent"),
        ("@", "at"),
        ("{", "brace"),
        ("}", "brace"),
        ("=", "equals"),
        ("<", "input from"),
        (">", "output to"),
        (">>", "append to"),
        ("2>&1", "errors with the output"),
        ("&&", "then, if it worked"),
        ("||", "else"),
        (")", "closing bracket"),
        ("]", "closing bracket"),
    ]
    .iter()
    .map(|(s, h)| item(s, s, h))
    .collect();
    let ctrl = vec![
        item("Ctrl-C  interrupt", "\x03", "stop the running command, drop the line"),
        item("Ctrl-D  end of input", "\x04", "end input; on an empty line, end the shell"),
        item("Ctrl-Z  suspend", "\x1a", "suspend the command (fg, bg)"),
        item("Ctrl-L  clear", "\x0c", "clear the screen"),
        item("Ctrl-U  kill line", "\x15", "delete the line typed so far"),
        item("Ctrl-W  kill word", "\x17", "delete the word before the cursor"),
        item("Ctrl-R  search", "\x12", "search the history"),
        item("Esc", "\x1b", "the Escape key (vi)"),
        item("Tab", "\t", "complete the name"),
    ];
    let cmds: Vec<ToolLine> = [
        ("ls -l", "files, with sizes"),
        ("cd ", "change folder"),
        ("cat ", "show a file"),
        ("vi ", "edit a file"),
        ("dmesg | tail", "the kernel's last messages"),
        ("ls /dev/input", "input devices"),
        ("micropython", "Python"),
        ("top", "processes, live"),
        ("ps", "processes"),
        ("free", "memory"),
        ("df -h", "disk space"),
        ("uname -a", "the kernel"),
        ("reboot -h", "restart into HP OS"),
        ("reboot", "restart into USB loading mode"),
    ]
    .iter()
    .map(|(s, h)| item(s, s, h))
    .collect();
    Toolbox::custom(vec![("Signs", signs), ("Ctrl", ctrl), ("Cmds", cmds)])
}

/// Foreground colour of a cell on the theme.
fn fg(c: Color, t: &Theme) -> Rgb565 {
    match c {
        Color::Default => t.ink,
        Color::Ansi(n) => ansi(n, t),
    }
}

fn ansi(n: u8, t: &Theme) -> Rgb565 {
    match n {
        0 => t.muted,
        1 => t.accent,
        2 => t.code_str,
        3 => Rgb565::new(0xB5 >> 3, 0x89 >> 2, 0),
        4 => t.code_name,
        5 => Rgb565::new(0xA0 >> 3, 0x46 >> 2, 0x9A >> 3),
        6 => Rgb565::new(0x2A >> 3, 0x9D >> 2, 0x8F >> 3),
        _ => t.ink,
    }
}

/// (ink, paper) of a cell.
fn colours(a: &Attr, t: &Theme) -> (Rgb565, Option<Rgb565>) {
    let bg = match a.bg {
        Color::Default => None,
        Color::Ansi(0) => Some(t.ink),
        Color::Ansi(7) => Some(t.hair),
        Color::Ansi(n) => Some(ansi(n, t)),
    };
    let mut ink = fg(a.fg, t);
    if a.fg == Color::Default && bg.is_some() && a.bg != Color::Ansi(7) {
        ink = t.paper; // default text on a coloured background
    }
    if a.reverse {
        (bg.unwrap_or(t.paper), Some(ink))
    } else {
        (ink, bg)
    }
}

impl App for RealShell {
    fn name(&self) -> &str {
        "Shell"
    }

    fn title(&self, _: &System) -> String {
        if self.pty.is_none() {
            return "Shell (ended)".into();
        }
        scroll::title("Shell", self.view.back().min(self.max_back()))
    }

    fn alpha(&self) -> Alpha {
        self.alpha
    }

    fn shift(&self) -> Option<bool> {
        Some(self.shift)
    }

    fn softkeys(&self, _: &System) -> [&str; 6] {
        SOFTKEYS
    }

    fn exam_safe(&self) -> bool {
        false
    }

    fn handle(&mut self, ev: Event, sys: &mut System) -> AppAction {
        self.now = sys.millis.unwrap_or(self.now);
        if sys.exam {
            self.kill();
            return AppAction::Exit;
        }
        match ev {
            Event::Key { key, pressed: true } => self.key(key),
            // A drag scrolls back through the output (not on the alternate screen).
            Event::Touch { x, y, phase } => match self.view.touch(x, y, phase, PITCH, self.max_back()) {
                scroll::Touch::Moved => AppAction::Redraw,
                _ => AppAction::None,
            },
            _ => AppAction::None,
        }
    }

    fn softkey(&mut self, index: usize, sys: &mut System) -> AppAction {
        self.now = sys.millis.unwrap_or(self.now);
        match index {
            0 => self.send(&[0x03]),
            1 => self.send(b"\t"),
            2 => self.send(&[0x04]),
            3 => {
                self.clear(sys);
                AppAction::Redraw
            }
            4 => AppAction::Toolbox,
            _ => AppAction::Exit,
        }
    }

    /// Shift+Esc and the `clear` soft key: blank the screen and the scrollback; Ctrl-L has the
    /// shell draw its prompt again.
    fn clear(&mut self, _: &mut System) -> bool {
        self.term.clear_all();
        self.view.bottom();
        if let Some(p) = &mut self.pty {
            p.write(&[0x0C]);
        }
        true
    }

    fn insert(&mut self, text: &str) -> Option<AppAction> {
        self.pty.as_ref()?; // an ended shell takes nothing
        if text.is_empty() {
            return Some(AppAction::None); // the Toolbox may open
        }
        Some(self.send(text.as_bytes()))
    }

    fn toolbox(&mut self, _: &System) -> Option<Toolbox> {
        Some(toolbox())
    }

    fn clip(&mut self, op: prisme_ui::clipboard::Clip, sys: &mut System) -> bool {
        if op != prisme_ui::clipboard::Clip::Paste || sys.clipboard.is_empty() || self.pty.is_none() {
            return false;
        }
        let line = prisme_ui::clipboard::one_line(&sys.clipboard);
        self.send(line.as_bytes());
        true
    }

    fn tick(&mut self, sys: &mut System) -> AppAction {
        self.now = sys.millis.unwrap_or(self.now);
        if sys.exam {
            // Never a real shell during an exam (the launcher has dropped this app already).
            self.kill();
            return AppAction::Exit;
        }
        if self.pump() {
            AppAction::Redraw
        } else {
            AppAction::None
        }
    }

    fn next_tick(&self, _: &System) -> Option<u32> {
        self.pty.as_ref()?;
        Some(if self.now.saturating_sub(self.active) < ACTIVE_MS { FAST_TICK } else { IDLE_TICK })
    }

    fn cancel_shift(&mut self, _: &mut System) {
        self.shift = false;
    }

    fn draw(&self, fb: &mut Framebuffer, sys: &System) {
        let t = sys.theme;
        let _ = fb.clear(t.paper);
        let mut buf = String::new();
        let back = self.view.back();
        for r in 0..ROWS {
            let row = self.term.row(r, back);
            let y = TOP + r as i32 * PITCH;
            let mut c = 0;
            while c < row.len() {
                // A run of cells drawn alike.
                let attr = row[c].attr;
                let start = c;
                buf.clear();
                while c < row.len() && row[c].attr == attr {
                    buf.push(row[c].c);
                    c += 1;
                }
                let x = LEFT + start as i32 * MONO_W;
                let (ink, paper) = colours(&attr, &t);
                if let Some(p) = paper {
                    let size = Size::new(((c - start) as i32 * MONO_W) as u32, PITCH as u32);
                    let _ = Rectangle::new(Point::new(x, y), size).into_styled(PrimitiveStyle::with_fill(p)).draw(fb);
                }
                if !buf.trim_end().is_empty() {
                    prisme_ui::text(fb, buf.trim_end(), Point::new(x, y), MonoTextStyle::new(CODE, ink));
                }
                if attr.underline {
                    let uy = y + prisme_ui::font::BASELINE + 1;
                    let end = x + (c - start) as i32 * MONO_W - 1;
                    let _ = Line::new(Point::new(x, uy), Point::new(end, uy))
                        .into_styled(PrimitiveStyle::with_stroke(ink, 1))
                        .draw(fb);
                }
            }
        }
        // The cursor: the cell in reverse.
        if (back == 0 || self.term.alt_screen()) && self.pty.is_some() && self.term.cursor_visible() {
            let (cx, cy) = self.term.cursor();
            let cell = self.term.row(cy, 0)[cx];
            let (x, y) = (LEFT + cx as i32 * MONO_W, TOP + cy as i32 * PITCH);
            let _ = Rectangle::new(Point::new(x, y), Size::new(MONO_W as u32, PITCH as u32))
                .into_styled(PrimitiveStyle::with_fill(t.ink))
                .draw(fb);
            let mut b = [0u8; 4];
            prisme_ui::text(fb, cell.c.encode_utf8(&mut b), Point::new(x, y), MonoTextStyle::new(CODE, t.paper));
        }
        // The letter mode, at the bottom right, as in the other text entries.
        let mode = self.mode();
        if !mode.is_empty() {
            let st = MonoTextStyle::new(prisme_ui::font::LABEL, t.sel_ink);
            let w = prisme_ui::text_width(mode, st) + 4;
            let at = Point::new(prisme_ui::WIDTH_I - w - 1, CONTENT.top_left.y + CONTENT.size.height as i32 - 12);
            let _ =
                Rectangle::new(at, Size::new(w as u32, 11)).into_styled(PrimitiveStyle::with_fill(t.accent)).draw(fb);
            prisme_ui::text(fb, mode, at + Point::new(2, 0), st);
        }
    }
}

impl Drop for RealShell {
    fn drop(&mut self) {
        self.kill();
    }
}
