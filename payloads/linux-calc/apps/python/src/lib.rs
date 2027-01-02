//! Python: an interactive shell, the HP Prime's Python app on Pr1sme.
//!
//! Type a line and Enter: `2**10`, `print("hi")`, `x = 3`. A line ending in `:` opens a block;
//! the next lines are indented for you and an empty line runs the block. Variables stay until
//! **reset**. `from math import *` is already done, so `sin(pi/2)` and `sqrt(2)` work.
//!
//! Keys type Python: `^` gives `**`, x² gives `**2`, LOG gives `log10()`. The Toolbox has a
//! **Python** tab for what has no key (`:`, quotes, `def`, `while`, comparisons...), an
//! **Import** tab with the modules there are, and a **Module** tab with what the imported ones hold.
//! Soft keys: **run** a `.py` file from `/home/user/programs`, templates for `def`, `for`, `if`
//! and `print`, and **reset**. ↑↓ recall earlier lines; Esc clears, then leaves.
//!
//! Scripts reach the CAS and the Home variables with `import prisme` (docs/PYTHON.md).
//!
//! **Clipboard** ([`prisme_ui::clipboard`]) on the entry line (and `input()`'s): Shift+arrows
//! select (Shift+↑↓ to the line's start or end, not the recalled lines), Shift+Help cuts,
//! Shift+View copies, Shift+Menu pastes. While a script runs otherwise, Shift+Menu shows the
//! soft keys (stop).
//!
//! Code runs in the background, so the screen stays live: what it prints appears as it prints,
//! `input()` asks on the entry line, and with `prisme` it can draw, read keys and the touch
//! screen, and ask with menus, input forms and messages as the built-in apps do. **On** (or the
//! **stop** soft key) stops it; its variables go with it.

#![no_std]

extern crate alloc;

use alloc::boxed::Box;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use embedded_graphics::mono_font::MonoTextStyle;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::Rectangle;
use prisme_cas::Cas;
use prisme_fs::SharedFs;
use prisme_hal::{Event, Framebuffer, Key};
use prisme_python::dialog::{Dialog, Step};
use prisme_python::screen::{Answer, Screen};
use prisme_python::{Host, Live, Python, Services};
use prisme_ui::font::{BODY, LABEL};
use prisme_ui::input::{Alpha, Input, TextInput};
use prisme_ui::toolbox::Toolbox;
use prisme_ui::{fill_rect, text, App, AppAction, System, CONTENT, WIDTH_I};

const LABELS: [&str; 6] = ["run", "def", "for", "if", "print", "reset"];
/// Where `run` looks for scripts.
pub const PROGRAMS: &str = "/home/user/programs";

const LINE: i32 = prisme_ui::font::ROW;
const INPUT_Y: i32 = CONTENT.top_left.y + CONTENT.size.height as i32 - prisme_ui::font::ROW - 2;
/// Characters per console line (6 px margins).
const COLS: usize = ((WIDTH_I - 12) / prisme_ui::font::MONO_W) as usize;
const MAX_LINES: usize = 400;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// What was typed (`>>> `, `... `).
    Code,
    /// What it printed.
    Out,
    /// An error.
    Err,
    /// From the app: the interpreter's name, what `run` did.
    Info,
}

/// What a running script waits for from the user.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Wait {
    Key,
    /// A line for `input()`.
    Line,
    /// The answer to a menu, a form or a message ([`PythonApp::dialog`]).
    Dialog,
}

/// Requests followed in one tick, so the screen and the keys keep up with a busy script.
const PER_TICK: usize = 400;

struct Picker {
    files: Vec<String>,
    sel: usize,
}

pub struct PythonApp {
    engine: Box<dyn Python>,
    /// For `prisme.cas`.
    cas: Box<dyn Cas>,
    fs: SharedFs,
    input: TextInput,
    /// Lines of the block being typed.
    block: Vec<String>,
    console: Vec<(Kind, String)>,
    history: Vec<String>,
    recall: Option<usize>,
    picker: Option<Picker>,
    /// A script runs in the background.
    running: bool,
    wait: Option<Wait>,
    /// What scripts draw.
    screen: Screen,
    /// The menu, form or message a script waits on.
    dialog: Option<Box<Dialog>>,
    /// The script ended with a drawing on screen: it stays until a key.
    holding: bool,
    /// Printed text not yet ended by a newline.
    partial: String,
    /// The error that ended the last run, if it failed.
    last_error: Option<String>,
}

impl PythonApp {
    pub fn new(mut engine: Box<dyn Python>, fs: SharedFs) -> Self {
        let name = engine.name();
        let mut app = Self {
            engine,
            cas: Box::new(prisme_cas::Unavailable),
            fs,
            input: TextInput::for_python(),
            block: Vec::new(),
            console: Vec::new(),
            history: Vec::new(),
            recall: None,
            picker: None,
            running: false,
            wait: None,
            screen: Screen::new(),
            dialog: None,
            holding: false,
            partial: String::new(),
            last_error: None,
        };
        app.say(Kind::Info, &name);
        app
    }

    /// Let scripts use this CAS (`prisme.cas`).
    pub fn with_cas(mut self, cas: Box<dyn Cas>) -> Self {
        self.cas = cas;
        self
    }

    /// The console, one entry per screen line, for tests.
    pub fn console(&self) -> &[(Kind, String)] {
        &self.console
    }

    /// The line being typed, for tests.
    pub fn line(&self) -> &str {
        self.input.text()
    }

    fn say(&mut self, kind: Kind, s: &str) {
        for line in s.split('\n') {
            let chars: Vec<char> = line.chars().collect();
            if chars.is_empty() {
                self.console.push((kind, String::new()));
            }
            for part in chars.chunks(COLS) {
                self.console.push((kind, part.iter().collect()));
            }
        }
        if self.console.len() > MAX_LINES {
            self.console.drain(..self.console.len() - MAX_LINES);
        }
    }

    /// Printed text: whole lines to the console, the rest kept for the next print.
    fn print(&mut self, s: &str) {
        self.partial.push_str(s);
        while let Some(i) = self.partial.find('\n') {
            let line: String = self.partial.drain(..=i).collect();
            self.say(Kind::Out, &line[..line.len() - 1]);
        }
    }

    fn flush(&mut self) {
        if !self.partial.is_empty() {
            let line = core::mem::take(&mut self.partial);
            self.say(Kind::Out, &line);
        }
    }

    /// The script ended.
    fn ended(&mut self, error: Option<String>) {
        self.flush();
        if let Some(e) = &error {
            self.say(Kind::Err, e);
        }
        self.last_error = error;
        self.running = false;
        self.wait = None;
        self.dialog = None;
        self.holding = self.screen.drawn();
    }

    /// Stop the running script (On, the stop soft key).
    pub fn stop(&mut self) {
        if self.running {
            self.engine.stop();
            self.ended(None);
            self.holding = false;
            self.say(Kind::Info, "stopped; variables were reset");
        }
    }

    /// The script is running, for tests.
    pub fn is_running(&self) -> bool {
        self.running
    }

    /// A menu, form or message waits for the user.
    pub fn asking(&self) -> bool {
        self.dialog.is_some()
    }

    /// The title of the form a script shows, for the top bar.
    pub fn form_title(&self) -> Option<&str> {
        self.dialog.as_ref().and_then(|d| d.title())
    }

    /// The user answered the dialog, or not yet.
    fn dialog_step(&mut self, step: Step) -> AppAction {
        match step {
            Step::Done(a) => {
                self.dialog = None;
                self.wait = None;
                self.engine.answer(Ok(a));
                AppAction::Redraw
            }
            Step::Redraw => AppAction::Redraw,
            Step::None => AppAction::None,
        }
    }

    /// Follow the running script: its output, its requests.
    fn follow(&mut self, sys: &mut System) -> bool {
        if !self.running || self.wait.is_some() {
            return false;
        }
        if sys.exam && sys.exam_cfg.blocks("Python") {
            self.stop();
            return true;
        }
        let mut changed = false;
        for _ in 0..PER_TICK {
            let Some(step) = self.engine.next() else { break };
            changed = true;
            match step {
                Live::Print(t) => self.print(&t),
                Live::Done(e) => {
                    self.ended(e);
                    break;
                }
                Live::Call(verb, arg) => match self.screen.call(&verb, &arg) {
                    Answer::Now(a) => self.engine.answer(a),
                    Answer::WaitKey => {
                        self.wait = Some(Wait::Key);
                        break;
                    }
                    Answer::Input(_) => {
                        self.wait = Some(Wait::Line);
                        self.input.clear();
                        break;
                    }
                    Answer::Dialog(d) => {
                        self.dialog = Some(d);
                        self.wait = Some(Wait::Dialog);
                        break;
                    }
                    Answer::NotMine => {
                        let a = Services { cas: &mut *self.cas, sys }.call(&verb, &arg);
                        self.engine.answer(a);
                    }
                },
            }
        }
        changed
    }

    /// A key or touch while the script runs: for the script, or the line `input()` asks for.
    fn running_event(&mut self, ev: Event, sys: &System) -> AppAction {
        if let Some(d) = &mut self.dialog {
            if let Event::Key { pressed: false, .. } = ev {
                // Keys let go of while it is open are not held down any more.
                self.screen.event(&ev);
            }
            let step = d.handle(&ev, sys);
            return self.dialog_step(step);
        }
        if self.wait == Some(Wait::Line) {
            if self.tap_entry(ev) {
                return AppAction::Redraw;
            }
            let Event::Key { key, pressed: true } = ev else { return AppAction::None };
            if self.python_key(key) {
                return AppAction::Redraw;
            }
            return match self.input.key(key) {
                Input::Submit(line) => {
                    self.print(&format!("{line}\n"));
                    self.wait = None;
                    self.engine.answer(Ok(line));
                    AppAction::Redraw
                }
                Input::Changed => AppAction::Redraw,
                Input::Unhandled(_) => AppAction::None,
            };
        }
        self.screen.event(&ev);
        if self.wait == Some(Wait::Key) {
            if let Some(k) = self.screen.key_for_waiting() {
                self.wait = None;
                self.engine.answer(k);
            }
        }
        AppAction::None
    }

    /// The drawing covers the console: while the script draws, and after until a key.
    fn drawing(&self) -> bool {
        self.holding || (self.running && self.screen.drawn() && self.wait != Some(Wait::Line))
    }

    /// Run a program in a fresh session (the Program app): `name` is shown, then what it prints.
    /// Its variables stay for the >>> prompt until the next run.
    pub fn run_program(&mut self, name: &str, code: &str, sys: &mut System) {
        if self.running {
            self.stop();
        }
        self.engine.restart();
        self.block.clear();
        self.input.clear();
        self.say(Kind::Info, &format!("run {name}"));
        self.run(code, sys);
    }

    /// Check `code` for syntax errors without running it (the Program app's **check**): Python
    /// compiles it in the session and says what it found, as a run would:
    /// `Err("SyntaxError: invalid syntax (line 3)")`. Nothing of the program runs.
    pub fn check(&mut self, code: &str, sys: &mut System) -> Result<(), String> {
        if self.running {
            return Err("a program is running".into());
        }
        let out = self.engine.run(&check_script(code), &mut Services { cas: &mut *self.cas, sys });
        if let Some(e) = out.error {
            return Err(e);
        }
        match out.text.lines().find_map(|l| l.strip_prefix("CHECK|")) {
            None => Ok(()),
            Some(found) => {
                let mut parts = found.splitn(3, '|');
                let (kind, line, msg) =
                    (parts.next().unwrap_or(""), parts.next().unwrap_or("0"), parts.next().unwrap_or(""));
                let mut e = format!("{kind}: {msg}");
                if line != "0" {
                    e.push_str(&format!(" (line {line})"));
                }
                Err(e)
            }
        }
    }

    /// Why the last run failed: "NameError: name 'x' is not defined (line 3)".
    pub fn last_error(&self) -> Option<&str> {
        self.last_error.as_deref()
    }

    /// Showing a script's picture (the Program app then hides its own soft keys too).
    pub fn showing_drawing(&self) -> bool {
        self.drawing()
    }

    fn run(&mut self, code: &str, sys: &mut System) {
        self.holding = false;
        self.last_error = None;
        if self.engine.start(code) {
            self.screen = Screen::new();
            self.running = true;
            self.follow(sys);
            return;
        }
        let out = self.engine.run(code, &mut Services { cas: &mut *self.cas, sys });
        self.last_error = out.error.clone();
        let text = out.text.strip_suffix('\n').unwrap_or(&out.text);
        if !out.text.is_empty() {
            self.say(Kind::Out, text);
        }
        if let Some(e) = out.error {
            self.say(Kind::Err, &e);
        }
    }

    fn remember(&mut self, line: &str) {
        if !line.trim().is_empty() && self.history.last().map(String::as_str) != Some(line) {
            self.history.push(line.to_string());
            if self.history.len() > 100 {
                self.history.remove(0);
            }
        }
    }

    fn submit(&mut self, line: String, sys: &mut System) {
        self.recall = None;
        let opens = line.trim_end().ends_with(':');
        if self.block.is_empty() && !opens {
            if line.trim().is_empty() {
                return;
            }
            self.say(Kind::Code, &format!(">>> {line}"));
            self.remember(&line);
            self.run(&line, sys);
            return;
        }
        if line.trim().is_empty() {
            // An empty line ends the block: run it.
            let code = self.block.join("\n");
            self.block.clear();
            self.run(&code, sys);
            return;
        }
        let prompt = if self.block.is_empty() { ">>> " } else { "... " };
        self.say(Kind::Code, &format!("{prompt}{line}"));
        self.remember(line.trim_start());
        let indent = line.len() - line.trim_start().len() + if opens { 4 } else { 0 };
        self.block.push(line);
        let pad = " ".repeat(indent);
        self.input.set(&pad);
    }

    fn recall(&mut self, key: Key) -> AppAction {
        if self.history.is_empty() {
            return AppAction::None;
        }
        let last = self.history.len() - 1;
        let i = match (self.recall, key) {
            (None, Key::Up) => last,
            (Some(i), Key::Up) => i.saturating_sub(1),
            (Some(i), _) if i < last => i + 1,
            _ => {
                self.recall = None;
                self.input.clear();
                return AppAction::Redraw;
            }
        };
        self.recall = Some(i);
        let indent: String = self.input.text().chars().take_while(|c| *c == ' ').collect();
        let s = format!("{indent}{}", self.history[i]);
        self.input.set(&s);
        AppAction::Redraw
    }

    fn open_picker(&mut self) {
        let files: Vec<String> = match self.fs.borrow().list(PROGRAMS) {
            Ok(entries) => entries.into_iter().filter(|e| !e.dir && e.name.ends_with(".py")).map(|e| e.name).collect(),
            Err(_) => Vec::new(),
        };
        if files.is_empty() {
            self.say(Kind::Info, &format!("no .py files in {PROGRAMS}"));
        } else {
            self.picker = Some(Picker { files, sel: 0 });
        }
    }

    fn run_file(&mut self, name: &str, sys: &mut System) {
        let path = format!("{PROGRAMS}/{name}");
        let src = self.fs.borrow().read(&path);
        match src {
            Ok(src) => {
                self.say(Kind::Info, &format!("run {name}"));
                self.run(&src, sys);
            }
            Err(e) => self.say(Kind::Err, &format!("{path}: {e}")),
        }
    }

    fn picker_key(&mut self, key: Key, sys: &mut System) -> AppAction {
        let Some(p) = &mut self.picker else { return AppAction::None };
        let n = p.files.len();
        match key {
            Key::Up => p.sel = (p.sel + n - 1) % n,
            Key::Down => p.sel = (p.sel + 1) % n,
            Key::Enter => {
                let name = p.files[p.sel].clone();
                self.picker = None;
                self.run_file(&name, sys);
            }
            Key::Esc => self.picker = None,
            _ => return AppAction::None,
        }
        AppAction::Redraw
    }

    /// Keys that type something else in Python than in a maths entry.
    fn python_key(&mut self, key: Key) -> bool {
        if !self.input.plain() {
            return false;
        }
        match key {
            Key::Pow => self.input.type_text("**"),
            Key::Square => self.input.type_text("**2"),
            Key::Log => self.input.type_text("log10()"),
            _ => return false,
        }
        true
    }
}

impl App for PythonApp {
    fn name(&self) -> &str {
        "Python"
    }

    fn clear(&mut self, _: &mut System) -> bool {
        if let Some(d) = &mut self.dialog {
            return d.reset();
        }
        self.console.clear();
        true
    }

    fn title(&self, _: &System) -> String {
        self.form_title().unwrap_or("Python").into()
    }

    fn help(&self, _: &System) -> Option<String> {
        self.dialog.as_ref().and_then(|d| d.help()).map(String::from)
    }

    fn alpha(&self) -> Alpha {
        // The shell's line, or input()'s; not a script reading keys or showing a dialog.
        match (self.running, self.wait) {
            (false, _) | (true, Some(Wait::Line)) => self.input.alpha,
            _ => Alpha::Off,
        }
    }

    fn shift(&self) -> Option<bool> {
        match (self.running, self.wait) {
            (false, _) | (true, Some(Wait::Line)) => Some(self.input.shift),
            _ => None,
        }
    }

    fn softkeys(&self, _: &System) -> [&str; 6] {
        if let Some(k) = self.dialog.as_ref().and_then(|d| d.softkeys()) {
            return k;
        }
        if self.running {
            ["", "", "", "", "", "stop"]
        } else {
            LABELS
        }
    }

    fn softkeys_shown(&self) -> bool {
        !self.drawing() || self.dialog.as_ref().is_some_and(|d| d.is_form())
    }

    fn tick(&mut self, sys: &mut System) -> AppAction {
        if self.follow(sys) {
            AppAction::Redraw
        } else {
            AppAction::None
        }
    }

    fn busy(&self) -> bool {
        self.running
    }

    fn cancel_shift(&mut self, sys: &mut System) {
        match (self.running, self.wait) {
            // input()'s line: its own Shift only; nothing reaches the script.
            (true, Some(Wait::Line)) => self.input.shift = false,
            // A script reading keys saw the Shift that was pressed; leave it be.
            (true, _) => {}
            _ => {
                let _ = self.handle(Event::Key { key: Key::Shift, pressed: true }, sys);
            }
        }
    }

    fn interrupt(&mut self, _: &mut System) -> bool {
        self.stop();
        true
    }

    fn handle(&mut self, ev: Event, sys: &mut System) -> AppAction {
        if self.running {
            return self.running_event(ev, sys);
        }
        if self.holding {
            if matches!(ev, Event::Key { pressed: true, .. } | Event::Touch { phase: prisme_hal::TouchPhase::Up, .. }) {
                self.holding = false;
                return AppAction::Redraw;
            }
            return AppAction::None;
        }
        if self.picker.is_none() && self.tap_entry(ev) {
            return AppAction::Redraw;
        }
        let Event::Key { key, pressed: true } = ev else { return AppAction::None };
        if self.picker.is_some() {
            return self.picker_key(key, sys);
        }
        let selects = self.input.shift || self.input.selecting();
        match key {
            // Shift+↑↓, and ↑↓ or Esc while selecting: the selection's.
            Key::Up | Key::Down | Key::Esc if selects => {}
            Key::Up | Key::Down => return self.recall(key),
            Key::Esc if self.input.text().trim().is_empty() && self.block.is_empty() => return AppAction::Exit,
            Key::Esc => {
                // Clear the line; a second Esc drops an unfinished block.
                if self.input.text().trim().is_empty() {
                    self.block.clear();
                    self.say(Kind::Info, "block cancelled");
                }
                self.input.clear();
                return AppAction::Redraw;
            }
            _ => {}
        }
        if self.python_key(key) {
            return AppAction::Redraw;
        }
        match self.input.key(key) {
            Input::Submit(line) => {
                self.submit(line, sys);
                AppAction::Redraw
            }
            Input::Changed => AppAction::Redraw,
            Input::Unhandled(_) => AppAction::None,
        }
    }

    fn softkey(&mut self, index: usize, _: &mut System) -> AppAction {
        if let Some(d) = self.dialog.as_mut().filter(|d| d.is_form()) {
            let step = d.softkey(index);
            return self.dialog_step(step);
        }
        if self.running {
            if index == 5 {
                self.stop();
            }
            return AppAction::Redraw;
        }
        match index {
            0 => self.open_picker(),
            1 => self.input.type_template("def ():", 3),
            2 => self.input.type_template("for i in range():", 2),
            3 => self.input.type_template("if :", 1),
            4 => self.input.type_text("print()"),
            _ => {
                self.engine.restart();
                self.block.clear();
                self.input.clear();
                self.console.clear();
                let name = self.engine.name();
                self.say(Kind::Info, &format!("{name}, variables reset"));
            }
        }
        AppAction::Redraw
    }

    fn clip(&mut self, op: prisme_ui::clipboard::Clip, sys: &mut System) -> bool {
        // The shell's line, or input()'s; not a script reading keys, a dialog or the file list.
        let line = match (self.running, self.wait) {
            (false, _) => self.picker.is_none() && self.dialog.is_none(),
            (true, Some(Wait::Line)) => true,
            _ => false,
        };
        line && self.input.clip(op, sys)
    }

    fn insert(&mut self, text: &str) -> Option<AppAction> {
        if self.dialog.is_some() {
            return None;
        }
        if self.picker.is_none() {
            self.input.type_text(text);
        }
        Some(AppAction::Redraw)
    }

    fn toolbox(&mut self, _: &System) -> Option<Toolbox> {
        Some(prisme_python::toolbox(&mut *self.engine))
    }

    fn draw(&self, fb: &mut Framebuffer, sys: &System) {
        if self.drawing() {
            self.screen.draw(fb);
        } else {
            self.draw_console(fb, sys);
        }
        if let Some(d) = &self.dialog {
            d.draw(fb, sys);
        }
    }
}

impl PythonApp {
    /// What the entry line starts with: `>>>`, `...` in a block, input()'s question.
    fn prompt(&self) -> &str {
        match (self.running, self.wait) {
            (true, Some(Wait::Line)) if !self.partial.trim().is_empty() => self.partial.trim_end(),
            (true, Some(Wait::Line)) => "?",
            (true, _) => "",
            _ if self.block.is_empty() => ">>>",
            _ => "...",
        }
    }

    /// A tap on the entry line puts the cursor where it lands. False when the tap is elsewhere.
    fn tap_entry(&mut self, ev: Event) -> bool {
        let Event::Touch { x, y, phase: prisme_hal::TouchPhase::Up } = ev else { return false };
        let bottom = CONTENT.top_left.y + CONTENT.size.height as i32;
        if (y as i32) < INPUT_Y - 2 || y as i32 >= bottom {
            return false;
        }
        let prompt = String::from(self.prompt());
        prisme_ui::input::tap_code_line(&mut self.input, &prompt, x as i32);
        true
    }

    fn draw_console(&self, fb: &mut Framebuffer, sys: &System) {
        let t = sys.theme;
        let _ = fb.clear(t.paper);
        let top = CONTENT.top_left.y + 2;
        let rows = ((INPUT_Y - 2 - top) / LINE) as usize;
        // input()'s prompt goes on the entry line, as on HP OS; other unfinished lines show here.
        let asking = self.running && self.wait == Some(Wait::Line);
        let partial = (!self.partial.is_empty() && !asking).then(|| (Kind::Out, self.partial.clone()));
        let lines: Vec<&(Kind, String)> = self.console.iter().chain(partial.as_ref()).collect();
        let first = lines.len().saturating_sub(rows);
        for (i, (kind, line)) in lines[first..].iter().enumerate() {
            let ink = match kind {
                Kind::Code | Kind::Out => t.ink,
                Kind::Err => t.accent,
                Kind::Info => t.muted,
            };
            text(fb, line, Point::new(6, top + i as i32 * LINE), MonoTextStyle::new(prisme_ui::font::CODE, ink));
        }
        let prompt = self.prompt();
        if self.running && self.wait != Some(Wait::Line) {
            let st = MonoTextStyle::new(LABEL, t.muted);
            text(fb, "running: On or stop to stop it", Point::new(6, INPUT_Y), st);
            return;
        }
        prisme_ui::input::draw_code_line(fb, &self.input, prompt, INPUT_Y, sys);

        if let Some(p) = &self.picker {
            // A list over the console, as the Prime's menus.
            let h = (p.files.len().min(8) as i32) * LINE + prisme_ui::font::LROW + 8;
            let y0 = INPUT_Y - 4 - h;
            let area = Rectangle::new(Point::new(4, y0), Size::new((WIDTH_I - 8) as u32, h as u32));
            fill_rect(fb, area, t.hair);
            fill_rect(fb, Rectangle::new(area.top_left + Point::new(1, 1), area.size - Size::new(2, 2)), t.paper);
            let st = MonoTextStyle::new(LABEL, t.muted);
            text(fb, &format!("run a file from {PROGRAMS}"), Point::new(10, y0 + 4), st);
            let first = p.sel.saturating_sub(7);
            for (i, name) in p.files.iter().enumerate().skip(first).take(8) {
                let y = y0 + prisme_ui::font::LROW + 6 + (i - first) as i32 * LINE;
                let (ink, bg) = if i == p.sel { (t.sel_ink, Some(t.sel)) } else { (t.ink, None) };
                if let Some(bg) = bg {
                    fill_rect(
                        fb,
                        Rectangle::new(Point::new(6, y - 1), Size::new((WIDTH_I - 12) as u32, LINE as u32)),
                        bg,
                    );
                }
                text(fb, name, Point::new(10, y), MonoTextStyle::new(BODY, ink));
            }
        }
    }
}

/// `s` as a Python string literal, on one line and in ASCII: what it holds is never code.
pub fn py_literal(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            ' '..='~' => out.push(c),
            c if (c as u32) < 0x10000 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push_str(&format!("\\U{:08x}", c as u32)),
        }
    }
    out.push('"');
    out
}

/// The script that compiles `code` and prints `CHECK|type|line|message` if it does not.
/// Its names start with `_`, so the Toolbox does not list them.
fn check_script(code: &str) -> String {
    format!(
        "try:
    compile({}, \"<check>\", \"exec\")
except Exception as _e:
    import sys as _s
    _n = getattr(_e, \"lineno\", None)
    if _n is None and hasattr(_s, \"print_exception\"):
        import io as _io
        _b = _io.StringIO()
        _s.print_exception(_e, _b)
        for _l in _b.getvalue().split(\"\\n\"):
            if '\"<check>\", line ' in _l:
                _n = int(_l.split(\"line \")[1].split(\",\")[0])
    _m = getattr(_e, \"msg\", None) or (_e.args[0] if _e.args else \"\")
    print(\"CHECK|%s|%s|%s\" % (type(_e).__name__, _n or 0, str(_m).replace(\"\\n\", \" \")))
",
        py_literal(code)
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::rc::Rc;
    use core::cell::RefCell;
    use prisme_python::Output;

    /// Echoes what it was given; `boom` fails; counts restarts.
    struct Echo(Rc<RefCell<Vec<String>>>);

    impl Python for Echo {
        fn name(&mut self) -> String {
            "Echo 1.0".into()
        }
        fn run(&mut self, code: &str, _: &mut dyn prisme_python::Host) -> Output {
            self.0.borrow_mut().push(code.into());
            if code.contains("boom") {
                Output { text: "partial\n".into(), error: Some("ValueError: boom".into()) }
            } else {
                Output { text: format!("ran {}\n", code.lines().count()), error: None }
            }
        }
        fn restart(&mut self) {
            self.0.borrow_mut().push("<restart>".into());
        }
    }

    fn app() -> (PythonApp, Rc<RefCell<Vec<String>>>) {
        let log = Rc::new(RefCell::new(Vec::new()));
        (PythonApp::new(Box::new(Echo(log.clone())), prisme_fs::shared()), log)
    }

    fn key(a: &mut PythonApp, k: Key) -> AppAction {
        a.handle(Event::Key { key: k, pressed: true }, &mut System::default())
    }

    fn enter_line(a: &mut PythonApp, s: &str) {
        a.input.set(s);
        key(a, Key::Enter);
    }

    #[test]
    fn the_bracket_key_closes_an_open_bracket() {
        let (mut a, _) = app();
        // (), the cursor after it, Backspace, the bracket key: "()" again, not "(()".
        for k in [Key::Paren, Key::Right, Key::Backspace, Key::Paren] {
            key(&mut a, k);
        }
        assert_eq!(a.line(), "()");
        // A bracket in a string or a comment doesn't count.
        a.input.set("print(')'");
        key(&mut a, Key::Paren);
        assert_eq!(a.line(), "print(')')");
        a.input.set("x = 1 # (");
        key(&mut a, Key::Paren);
        assert_eq!(a.line(), "x = 1 # (()", "in a comment: a pair");
    }

    #[test]
    fn a_tap_on_the_entry_line_puts_the_cursor_there() {
        let (mut a, log) = app();
        a.input.set("12");
        // Fixed cells after the ">>>" prompt: between the 1 and the 2.
        let x = 6 + 3 * prisme_ui::font::MONO_W + 2 + prisme_ui::font::MONO_W;
        let up = Event::Touch { x: x as u16, y: (INPUT_Y + 2) as u16, phase: prisme_hal::TouchPhase::Up };
        assert_eq!(a.handle(up, &mut System::default()), AppAction::Redraw);
        key(&mut a, Key::Plus);
        key(&mut a, Key::Enter);
        assert_eq!(log.borrow().as_slice(), ["1+2"]);
    }

    #[test]
    fn the_clipboard_on_the_entry_line() {
        use prisme_ui::clipboard::Clip;
        let (mut a, log) = app();
        enter_line(&mut a, "1+1");
        let mut s = System::default();
        a.input.set("x = 12");
        // Shift+↑ selects to the start of the line; it does not recall "1+1".
        key(&mut a, Key::Shift);
        key(&mut a, Key::Up);
        assert_eq!(a.line(), "x = 12");
        key(&mut a, Key::Down);
        key(&mut a, Key::Shift);
        key(&mut a, Key::Left);
        key(&mut a, Key::Left);
        assert!(a.clip(Clip::Copy, &mut s));
        assert_eq!(s.clipboard, "12");
        assert!(a.clip(Clip::Paste, &mut s));
        assert_eq!(a.line(), "x = 1212");
        // Esc ends a selection, it does not clear the line.
        key(&mut a, Key::Shift);
        key(&mut a, Key::Left);
        key(&mut a, Key::Esc);
        assert_eq!(a.line(), "x = 1212");
        key(&mut a, Key::Enter);
        assert_eq!(log.borrow().last().map(String::as_str), Some("x = 1212"));
    }

    #[test]
    fn a_line_runs_and_its_output_shows() {
        let (mut a, log) = app();
        enter_line(&mut a, "1+1");
        assert_eq!(log.borrow().as_slice(), ["1+1"]);
        assert_eq!(&a.console()[1..], [(Kind::Code, ">>> 1+1".into()), (Kind::Out, "ran 1".into())]);
    }

    #[test]
    fn a_colon_opens_a_block_indented_and_an_empty_line_runs_it() {
        let (mut a, log) = app();
        enter_line(&mut a, "for i in range(3):");
        assert_eq!(a.line(), "    ");
        assert!(log.borrow().is_empty());
        enter_line(&mut a, "    if i:");
        assert_eq!(a.line(), "        ");
        enter_line(&mut a, "        print(i)");
        assert_eq!(a.line(), "        ");
        enter_line(&mut a, "        "); // whitespace only: run
        assert_eq!(log.borrow().as_slice(), ["for i in range(3):\n    if i:\n        print(i)"]);
        assert_eq!(a.console().last().unwrap(), &(Kind::Out, "ran 3".into()));
    }

    #[test]
    fn errors_show_after_partial_output() {
        let (mut a, _) = app();
        enter_line(&mut a, "boom");
        let tail = &a.console()[a.console().len() - 2..];
        assert_eq!(tail, [(Kind::Out, "partial".into()), (Kind::Err, "ValueError: boom".into())]);
    }

    #[test]
    fn keys_type_python() {
        let (mut a, _) = app();
        key(&mut a, Key::D2);
        key(&mut a, Key::Pow);
        key(&mut a, Key::D3);
        key(&mut a, Key::Plus);
        key(&mut a, Key::Log);
        assert_eq!(a.line(), "2**3+log10()");
        key(&mut a, Key::Shift);
        key(&mut a, Key::Square); // Shift x²: sqrt
        assert_eq!(a.line(), "2**3+log10(sqrt())");
    }

    #[test]
    fn templates_put_the_cursor_where_you_type_next() {
        let (mut a, _) = app();
        a.softkey(2, &mut System::default());
        a.input.type_text("5");
        assert_eq!(a.line(), "for i in range(5):");
        a.input.clear();
        a.softkey(1, &mut System::default());
        a.input.type_text("f");
        assert_eq!(a.line(), "def f():");
    }

    #[test]
    fn run_picks_a_file_from_programs() {
        let (mut a, log) = app();
        a.fs.borrow_mut().write("/home/user/programs/sq.py", "for i in range(4):\n    print(i*i)\n", false).unwrap();
        a.softkey(0, &mut System::default());
        assert!(a.picker.is_some());
        let n = a.picker.as_ref().unwrap().files.iter().position(|f| f == "sq.py").unwrap();
        for _ in 0..n {
            key(&mut a, Key::Down);
        }
        key(&mut a, Key::Enter);
        assert!(a.picker.is_none());
        assert_eq!(log.borrow().last().unwrap(), "for i in range(4):\n    print(i*i)\n");
    }

    #[test]
    fn recall_and_reset() {
        let (mut a, log) = app();
        enter_line(&mut a, "x = 1");
        enter_line(&mut a, "x");
        key(&mut a, Key::Up);
        assert_eq!(a.line(), "x");
        key(&mut a, Key::Up);
        assert_eq!(a.line(), "x = 1");
        a.softkey(5, &mut System::default());
        assert_eq!(log.borrow().last().unwrap(), "<restart>");
        assert_eq!(a.console(), [(Kind::Info, "Echo 1.0, variables reset".into())]);
    }

    #[test]
    fn esc_clears_cancels_block_then_leaves() {
        let (mut a, _) = app();
        enter_line(&mut a, "while x:");
        a.input.type_text("pass");
        assert_eq!(key(&mut a, Key::Esc), AppAction::Redraw); // clears "    pass"
        assert_eq!(a.block.len(), 1);
        assert_eq!(key(&mut a, Key::Esc), AppAction::Redraw); // only indent left: drops the block
        assert!(a.block.is_empty());
        assert_eq!(key(&mut a, Key::Esc), AppAction::Exit);
    }

    #[test]
    fn long_output_wraps_to_the_screen() {
        let (mut a, _) = app();
        a.say(Kind::Out, &"x".repeat(COLS + 5));
        let n = a.console().len();
        assert_eq!(a.console()[n - 2].1.len(), COLS);
        assert_eq!(a.console()[n - 1].1, "xxxxx");
    }

    #[test]
    fn literals_hold_any_text() {
        assert_eq!(py_literal("a\"b\\c\nd"), "\"a\\\"b\\\\c\\nd\"");
        assert_eq!(py_literal("π\t"), "\"\\u03c0\\u0009\"");
    }

    /// The real interpreter compiles without running (host only: no Python under qemu-arm).
    #[cfg(not(target_arch = "arm"))]
    #[test]
    fn check_finds_syntax_errors_without_running() {
        let mut a = PythonApp::new(prisme_python::engine(), prisme_fs::shared());
        let mut sys = System::default();
        let bad = "x = 1\nprint(\"a # (\")\ndef f(:\n    pass\n";
        let e = a.check(bad, &mut sys).unwrap_err();
        assert!(e.starts_with("SyntaxError: ") && e.ends_with(" (line 3)"), "{e}");
        let tricky = "s = \"\"\"quotes \\\" ' and \\\\ and é\"\"\"\nprint(s)\nraise SystemExit\n";
        assert_eq!(a.check(tricky, &mut sys), Ok(()), "compiled, not run");
        let indent = "if True:\nprint(1)\n";
        let e = a.check(indent, &mut sys).unwrap_err();
        // MicroPython reports a missing indent as a plain SyntaxError.
        assert!(
            (e.starts_with("IndentationError: ") || e.starts_with("SyntaxError: ")) && e.ends_with("(line 2)"),
            "{e}"
        );
        assert!(a.console().iter().all(|l| !l.1.contains("CHECK")), "nothing shows in the console");
    }
}
