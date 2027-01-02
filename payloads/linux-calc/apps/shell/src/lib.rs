//! Shell: a system shell, the way you use one on Linux — files, the system, settings. It does not
//! calculate; that is Calc's job.
//!
//! Two shells. On the calculator (the Linux device backend, and QEMU) the Shell app is a **real
//! shell** ([`RealShell`]: BusyBox ash on a pseudo-terminal, in the terminal emulator of
//! [`term`]), never during an exam. Elsewhere (the desktop simulator, tests), and during an exam
//! that allows the Shell, it is the **built-in shell** below ([`Shell`]), which runs a few
//! commands itself on the apps' files.
//!
//! The built-in shell:
//! Commands: `ls cd pwd cat echo mkdir touch rm mv cp` on the filesystem (`> file` and `>> file`
//! redirect output), `date uname uptime whoami hostname battery`, `settings`, `history`, `clear`,
//! `help`, `exit`. Quotes group words: `echo "two  spaces" > note`.
//!
//! The filesystem is the session's shared [`prisme_fs::SharedFs`]: in memory for now
//! (simulator, tests), the device's real Linux filesystem later. ↑↓ recall earlier commands; Esc clears the line, or leaves the
//! shell when it is empty.
//!
//! Both shells keep what went off the screen (the built-in one its last [`MAX_LINES`] lines, the
//! terminal its last 1000 rows) and scroll back through it with a drag or Shift+↑↓: see
//! [`scroll`].
//!
//! **Clipboard** in the built-in shell ([`prisme_ui::clipboard`]): on the command line only.
//! Shift+↑↓ keep scrolling back (they do not select here); Shift+←→ select on the command line
//! (when the view is at the bottom), then ←→ and ↑↓ go on selecting (↑↓: to the line's start or
//! end) until Esc, typing, or Shift+Help (cut), Shift+View (copy). Shift+Menu pastes.

#![no_std]

extern crate alloc;

mod real;
pub mod scroll;
pub mod term;

pub use real::{toolbox as terminal_toolbox, RealShell};

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use embedded_graphics::mono_font::MonoTextStyle;
use embedded_graphics::prelude::*;
use prisme_hal::{Event, Framebuffer, Key};
use prisme_ui::input::{Alpha, Input, TextInput};
use prisme_ui::system::weekday;
use prisme_ui::{text, Angle, App, AppAction, CasMode, Entry, System, CONTENT};

use alloc::boxed::Box;
use prisme_cas::Cas;
use prisme_fs::{Fs, SharedFs};
use prisme_python::{Python, Services};
use prisme_ui::procs::{SharedProcs, LAUNCHER_PID};
use scroll::{Scrollback, View};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Command,
    Output,
    Error,
}

/// Characters per screen line in the 6×10 font, minus margins.
const COLS: usize = ((prisme_ui::WIDTH_I - 12) / prisme_ui::font::MONO_W) as usize;
const LINE: i32 = prisme_ui::font::ROW;
const INPUT_Y: i32 = CONTENT.top_left.y + CONTENT.size.height as i32 - prisme_ui::font::ROW - 2;
/// Lines kept, on the screen and above it.
pub const MAX_LINES: usize = 1000;
const HOME: &str = "/home/user";
const USER: &str = "user";

const HELP: &[&str] = &[
    "files     ls [-l] [dir]   cd [dir]   pwd   cat FILE",
    "          mkdir [-p] DIR  touch FILE  rm [-r] PATH",
    "          mv SRC DST      cp SRC DST",
    "          echo TEXT       > FILE  >> FILE  (redirect)",
    "system    date  uname [-a]  uptime  whoami  hostname",
    "          battery  ps  kill PID",
    "python    python  python FILE  python -c CODE",
    "settings  settings [angle|cas|entry|theme [VALUE]]",
    "shell     history  clear  help  exit",
];

const WEEKDAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

pub struct Shell {
    input: TextInput,
    lines: Scrollback<(Kind, String)>,
    /// How far back the screen looks.
    view: View,
    history: Vec<String>,
    recall: Option<usize>,
    fs: SharedFs,
    cwd: String,
    /// Commands run since the shell started, for `uptime` until the device reports real time.
    ran: usize,
    /// The running apps, for `ps` and `kill` (from the host).
    procs: Option<SharedProcs>,
    /// The Python interpreter for `python` (from the host).
    python: Option<Box<dyn Python>>,
    /// For `prisme.cas` in scripts.
    cas: Box<dyn Cas>,
    /// Inside `python`: the interactive prompt, and the lines of a block being typed.
    py: Option<Vec<String>>,
}

impl Default for Shell {
    fn default() -> Self {
        Self::with_fs(prisme_fs::shared())
    }
}

/// Split a command line into words. Double or single quotes keep spaces inside a word.
fn words(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    let mut started = false;
    for c in line.chars() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some(_), c) => cur.push(c),
            (None, '"' | '\'') => {
                quote = Some(c);
                started = true;
            }
            (None, c) if c.is_whitespace() => {
                if started || !cur.is_empty() {
                    out.push(core::mem::take(&mut cur));
                    started = false;
                }
            }
            (None, c) => cur.push(c),
        }
    }
    if started || !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// What a command produced.
enum Out {
    None,
    Text(String),
    /// Output, then the error that ended it (a Python script).
    Failed(String, String),
    Exit,
}

impl Shell {
    pub fn new() -> Self {
        Self::default()
    }

    /// Run Python with `python` (interactive), `python FILE`, `python -c CODE`; scripts use `cas`.
    pub fn with_python(mut self, python: Box<dyn Python>, cas: Box<dyn Cas>) -> Self {
        self.python = Some(python);
        self.cas = cas;
        self
    }

    /// See and end the running apps with `ps` and `kill`.
    pub fn with_procs(mut self, procs: SharedProcs) -> Self {
        self.procs = Some(procs);
        self
    }

    /// A shell on a given filesystem: the session's shared one (the device passes the real one).
    pub fn with_fs(fs: SharedFs) -> Self {
        let mut s = Self {
            input: TextInput::new(),
            lines: Scrollback::new(MAX_LINES),
            view: View::new(),
            history: Vec::new(),
            recall: None,
            fs,
            cwd: HOME.into(),
            procs: None,
            python: None,
            cas: Box::new(prisme_cas::Unavailable),
            py: None,
            ran: 0,
        };
        s.print(Kind::Output, "Pr1sme shell. Type help for the commands.");
        s
    }

    /// Print a line, as output (`error`: as an error): why the real shell could not start.
    pub fn note(mut self, line: &str, error: bool) -> Self {
        self.print(if error { Kind::Error } else { Kind::Output }, line);
        self
    }

    /// Everything on screen and above it, oldest first.
    pub fn lines(&self) -> &Scrollback<(Kind, String)> {
        &self.lines
    }

    /// The command line as typed.
    pub fn line(&self) -> &str {
        self.input.text()
    }

    /// Lines the view is scrolled back (0: at the bottom).
    pub fn scrolled_back(&self) -> usize {
        self.view.back()
    }

    pub fn cwd(&self) -> &str {
        &self.cwd
    }

    pub fn fs(&self) -> core::cell::Ref<'_, dyn Fs> {
        self.fs.borrow()
    }

    /// The working directory as the prompt shows it, `~` for the home folder; `>>>` (or `...`
    /// in a block) inside `python`.
    fn prompt(&self) -> String {
        if let Some(block) = &self.py {
            return String::from(if block.is_empty() { ">>>" } else { "..." });
        }
        match self.cwd.strip_prefix(HOME) {
            Some(rest) => format!("~{rest}$"),
            None => format!("{}$", self.cwd),
        }
    }

    fn print(&mut self, kind: Kind, s: &str) {
        for line in s.split('\n') {
            let chars: Vec<char> = line.chars().collect();
            if chars.is_empty() {
                self.lines.push((kind, String::new()));
            }
            for chunk in chars.chunks(COLS) {
                self.lines.push((kind, chunk.iter().collect()));
            }
        }
        self.view.bottom(); // new output: the live view
    }

    /// Text rows above the entry line.
    fn rows() -> usize {
        ((INPUT_Y - 4 - CONTENT.top_left.y) / LINE) as usize
    }

    /// Furthest back the view goes: the oldest line at the top.
    fn max_back(&self) -> usize {
        self.lines.len().saturating_sub(Self::rows())
    }

    /// Absolute, normalised path for `p` relative to the working directory.
    fn resolve(&self, p: &str) -> String {
        let full = if p == "~" {
            HOME.into()
        } else if let Some(rest) = p.strip_prefix("~/") {
            format!("{HOME}/{rest}")
        } else if p.starts_with('/') {
            p.into()
        } else {
            format!("{}/{}", self.cwd, p)
        };
        let mut parts: Vec<&str> = Vec::new();
        for c in full.split('/') {
            match c {
                "" | "." => {}
                ".." => {
                    parts.pop();
                }
                c => parts.push(c),
            }
        }
        if parts.is_empty() {
            "/".into()
        } else {
            format!("/{}", parts.join("/"))
        }
    }

    /// Run code; its output, and its error if it failed.
    fn run_python(&mut self, code: &str, sys: &mut System) -> (String, Option<String>) {
        let Some(p) = self.python.as_mut() else { return Default::default() };
        let out = p.run(code, &mut Services { cas: &mut *self.cas, sys });
        (out.text, out.error)
    }

    /// Run code typed at the `>>>` prompt and print what it gives.
    fn show_python(&mut self, code: &str, sys: &mut System) {
        let (text, error) = self.run_python(code, sys);
        if !text.is_empty() {
            self.print(Kind::Output, text.strip_suffix('\n').unwrap_or(&text));
        }
        if let Some(e) = error {
            self.print(Kind::Error, &e);
        }
    }

    /// A line typed at the `>>>` prompt.
    fn python_line(&mut self, line: &str, sys: &mut System) {
        let prompt = self.prompt();
        self.print(Kind::Command, &format!("{prompt} {line}"));
        let trimmed = line.trim();
        let Some(block) = self.py.as_mut() else { return };
        if block.is_empty() && matches!(trimmed, "exit()" | "quit()" | "exit" | "quit") {
            self.py = None;
            return;
        }
        let opens = trimmed.ends_with(':');
        if block.is_empty() && !opens {
            if trimmed.is_empty() {
                return;
            }
            self.show_python(line, sys);
            return;
        }
        if trimmed.is_empty() {
            // An empty line ends the block: run it.
            let code = block.join("\n");
            block.clear();
            self.show_python(&code, sys);
            return;
        }
        block.push(String::from(line));
        // The next line is indented like this one, one level more after a ':'.
        let indent = line.len() - line.trim_start().len() + if opens { 4 } else { 0 };
        self.input.set(&" ".repeat(indent));
    }

    /// Exam mode blocks Python in the Shell too when it blocks the Python app.
    fn python_blocked(sys: &System) -> bool {
        sys.exam && sys.exam_cfg.blocks("Python")
    }

    /// Run one command line, as if typed and submitted.
    pub fn run(&mut self, line: &str, sys: &mut System) -> AppAction {
        self.view.bottom();
        if self.py.is_some() && Self::python_blocked(sys) {
            // The exam started with the >>> prompt open: Python ends, its variables with it.
            self.py = None;
            if let Some(p) = self.python.as_mut() {
                p.restart();
            }
            self.print(Kind::Error, "python: not available in exam mode");
            return AppAction::Redraw;
        }
        if self.py.is_some() {
            self.python_line(line, sys);
            return AppAction::Redraw;
        }
        let line = line.trim();
        if line.is_empty() {
            return AppAction::Redraw;
        }
        let prompt = self.prompt();
        self.print(Kind::Command, &format!("{prompt} {line}"));
        if self.history.last().map(String::as_str) != Some(line) {
            self.history.push(line.into());
        }
        self.ran += 1;

        let mut argv = words(line);
        // Output redirection: `cmd ... > file` or `>> file`.
        let mut redirect: Option<(String, bool)> = None;
        if let Some(i) = argv.iter().position(|w| w == ">" || w == ">>") {
            let Some(target) = argv.get(i + 1).cloned() else {
                self.print(Kind::Error, "syntax error: no file after >");
                return AppAction::Redraw;
            };
            redirect = Some((self.resolve(&target), argv[i] == ">>"));
            argv.truncate(i);
        }
        if argv.is_empty() {
            return AppAction::Redraw;
        }
        let cmd = argv.remove(0);
        let (output, error) = match self.command(&cmd, &argv, sys) {
            Err(e) => (None, Some(e)),
            Ok(Out::Exit) => return AppAction::Exit,
            Ok(Out::None) => (None, None),
            Ok(Out::Text(t)) => (Some(t), None),
            Ok(Out::Failed(t, e)) => (Some(t), Some(e)),
        };
        match (output, redirect) {
            (Some(t), Some((file, append))) => {
                let data = if t.is_empty() { t } else { format!("{t}\n") };
                let written = self.fs.borrow_mut().write(&file, &data, append);
                if let Err(e) = written {
                    self.print(Kind::Error, &format!("{file}: {e}"));
                }
            }
            (Some(t), None) if !t.is_empty() => self.print(Kind::Output, &t),
            _ => {}
        }
        if let Some(e) = error {
            self.print(Kind::Error, &e);
        }
        AppAction::Redraw
    }

    fn command(&mut self, cmd: &str, args: &[String], sys: &mut System) -> Result<Out, String> {
        let flag = |f: &str| args.iter().any(|a| a == f);
        let operands: Vec<&str> = args.iter().map(String::as_str).filter(|a| !a.starts_with('-')).collect();
        let text = |s: String| Ok(Out::Text(s));
        match cmd {
            "help" => text(HELP.join("\n")),
            "clear" => {
                self.lines.clear();
                Ok(Out::None)
            }
            "exit" => Ok(Out::Exit),
            "history" => text(
                self.history
                    .iter()
                    .enumerate()
                    .map(|(i, h)| format!("{:4}  {h}", i + 1))
                    .collect::<Vec<_>>()
                    .join("\n"),
            ),
            "echo" => text(args.join(" ")),
            "pwd" => text(self.cwd.clone()),
            "cd" => {
                let shown = operands.first().copied().unwrap_or("~");
                let target = self.resolve(shown);
                if self.fs.borrow().is_dir(&target) {
                    self.cwd = target;
                    Ok(Out::None)
                } else if self.fs.borrow().exists(&target) {
                    Err(format!("cd: {shown}: Not a directory"))
                } else {
                    Err(format!("cd: {shown}: No such file or directory"))
                }
            }
            "ls" => {
                let shown = operands.first().copied().unwrap_or(".");
                let entries = self.fs.borrow().list(&self.resolve(shown)).map_err(|e| format!("ls: {shown}: {e}"))?;
                if flag("-l") {
                    let out: Vec<String> = entries
                        .iter()
                        .map(|e| {
                            let (kind, name) =
                                if e.dir { ('d', format!("{}/", e.name)) } else { ('-', e.name.clone()) };
                            format!("{kind} {:>6}  {name}", e.size)
                        })
                        .collect();
                    text(out.join("\n"))
                } else {
                    let out: Vec<String> =
                        entries.iter().map(|e| if e.dir { format!("{}/", e.name) } else { e.name.clone() }).collect();
                    text(out.join("  "))
                }
            }
            "cat" => {
                if operands.is_empty() {
                    return Err("cat: missing file".into());
                }
                let mut all = String::new();
                for f in &operands {
                    let data = self.fs.borrow().read(&self.resolve(f)).map_err(|e| format!("cat: {f}: {e}"))?;
                    all.push_str(&data);
                }
                text(all.strip_suffix('\n').unwrap_or(&all).into())
            }
            "mkdir" => {
                if operands.is_empty() {
                    return Err("mkdir: missing operand".into());
                }
                for d in &operands {
                    let path = self.resolve(d);
                    if flag("-p") {
                        // Create each missing parent.
                        let mut at = String::new();
                        for part in path.split('/').filter(|p| !p.is_empty()) {
                            at = format!("{at}/{part}");
                            if !self.fs.borrow().exists(&at) {
                                self.fs.borrow_mut().mkdir(&at).map_err(|e| format!("mkdir: {d}: {e}"))?;
                            }
                        }
                    } else {
                        self.fs.borrow_mut().mkdir(&path).map_err(|e| format!("mkdir: {d}: {e}"))?;
                    }
                }
                Ok(Out::None)
            }
            "touch" => {
                for f in &operands {
                    let path = self.resolve(f);
                    if !self.fs.borrow().exists(&path) {
                        self.fs.borrow_mut().write(&path, "", false).map_err(|e| format!("touch: {f}: {e}"))?;
                    }
                }
                Ok(Out::None)
            }
            "rm" => {
                if operands.is_empty() {
                    return Err("rm: missing operand".into());
                }
                let recursive = flag("-r") || flag("-rf") || flag("-R");
                for p in &operands {
                    let path = self.resolve(p);
                    if self.fs.borrow().is_dir(&path) && !recursive {
                        return Err(format!("rm: {p}: Is a directory (use rm -r)"));
                    }
                    self.fs.borrow_mut().remove(&path, recursive).map_err(|e| format!("rm: {p}: {e}"))?;
                    if self.cwd == path || self.cwd.starts_with(&format!("{path}/")) {
                        self.cwd = "/".into();
                    }
                }
                Ok(Out::None)
            }
            "cp" | "mv" => {
                let [src, dst] = operands[..] else { return Err(format!("{cmd}: usage: {cmd} SRC DST")) };
                let from = self.resolve(src);
                let mut to = self.resolve(dst);
                if self.fs.borrow().is_dir(&to) {
                    to = format!("{}/{}", to.trim_end_matches('/'), prisme_fs::name(&from));
                }
                let data = self.fs.borrow().read(&from).map_err(|e| format!("{cmd}: {src}: {e}"))?;
                self.fs.borrow_mut().write(&to, &data, false).map_err(|e| format!("{cmd}: {dst}: {e}"))?;
                if cmd == "mv" {
                    self.fs.borrow_mut().remove(&from, false).map_err(|e| format!("mv: {src}: {e}"))?;
                }
                Ok(Out::None)
            }
            "date" => {
                let c = sys.clock.ok_or("date: no clock")?;
                text(format!(
                    "{} {} {} {} {:02}:{:02}",
                    WEEKDAYS[weekday(&c)],
                    c.day,
                    MONTHS[(c.month.clamp(1, 12) - 1) as usize],
                    c.year,
                    c.hour,
                    c.minute
                ))
            }
            "uname" => text(if flag("-a") {
                format!("Pr1sme {} {} armv7l HP-Prime-G2", self.hostname(), env!("CARGO_PKG_VERSION"))
            } else {
                "Pr1sme".into()
            }),
            "uptime" => text(format!("{} commands since the shell started", self.ran)),
            "whoami" => text(USER.into()),
            "hostname" => text(self.hostname()),
            "battery" => {
                let b = sys.battery.ok_or("battery: no battery information")?;
                let state = match (b.charging, b.full, b.plugged) {
                    (true, _, _) => "Charging",
                    (false, true, _) => "Full",
                    (false, false, true) => "Not charging",
                    (false, false, false) => "Discharging",
                };
                text(format!("Battery 0: {state}, {}%", b.percent))
            }
            "settings" => self.settings(&operands, sys).map(Out::Text),
            "python" | "python3" if Self::python_blocked(sys) => Err(format!("{cmd}: not available in exam mode")),
            "python" | "python3" => self.python_command(args, sys),
            "ps" => {
                let procs = self.procs.as_ref().ok_or("ps: no process information")?.borrow();
                let mut out = String::from("  PID STAT CMD");
                for p in &procs.list {
                    out.push_str(&format!("\n{:>5} {:<4} {}", p.pid, if p.foreground { "R" } else { "S" }, p.name));
                }
                text(out)
            }
            "kill" => {
                let procs = self.procs.as_ref().ok_or("kill: no process information")?;
                if operands.is_empty() {
                    return Err("kill: usage: kill PID...".into());
                }
                let mut procs = procs.borrow_mut();
                for op in &operands {
                    let pid: u32 = op.parse().map_err(|_| format!("kill: {op}: arguments must be process IDs"))?;
                    if pid == LAUNCHER_PID {
                        return Err(format!("kill: ({pid}) - Operation not permitted"));
                    }
                    if !procs.list.iter().any(|p| p.pid == pid) {
                        return Err(format!("kill: ({pid}) - No such process"));
                    }
                    procs.kill.push(pid);
                }
                Ok(Out::None)
            }
            _ => Err(format!("{cmd}: command not found")),
        }
    }

    /// `python` (interactive), `python FILE`, `python -c CODE`.
    fn python_command(&mut self, args: &[String], sys: &mut System) -> Result<Out, String> {
        let Some(p) = self.python.as_mut() else { return Err("python: not available here".into()) };
        match args {
            [] => {
                let name = p.name();
                self.py = Some(Vec::new());
                Ok(Out::Text(format!("{name}\nType exit() or Esc on an empty line to leave.")))
            }
            [flag, code] if flag == "-c" => Ok(self.python_output(code, sys)),
            [file, ..] => {
                let path = self.resolve(file);
                let src = self.fs.borrow().read(&path).map_err(|e| format!("python: {file}: {e}"))?;
                Ok(self.python_output(&src, sys))
            }
        }
    }

    /// Run a script for its output, which `>` can send to a file; an error goes to the terminal.
    fn python_output(&mut self, code: &str, sys: &mut System) -> Out {
        let (text, error) = self.run_python(code, sys);
        let text = String::from(text.strip_suffix('\n').unwrap_or(&text));
        match error {
            None => Out::Text(text),
            Some(e) => Out::Failed(text, e),
        }
    }

    fn hostname(&self) -> String {
        self.fs.borrow().read("/etc/hostname").map(|h| h.trim().to_string()).unwrap_or_else(|_| "pr1sme".into())
    }

    fn settings(&self, args: &[&str], sys: &mut System) -> Result<String, String> {
        let bad = |k: &str, v: &str| Err(format!("settings: {k}: expected {v}"));
        match args {
            [] => Ok(format!(
                "angle={}\ncas={}\nentry={}\ntheme={}",
                sys.angle.long(),
                sys.cas.long(),
                sys.entry.long(),
                if sys.is_dark() { "Dark" } else { "Light" }
            )),
            ["angle"] => Ok(sys.angle.long().into()),
            ["cas"] => Ok(sys.cas.long().into()),
            ["entry"] => Ok(sys.entry.long().into()),
            ["theme"] => Ok(if sys.is_dark() { "Dark" } else { "Light" }.into()),
            ["angle", v] => {
                sys.angle = match *v {
                    "rad" | "radians" => Angle::Rad,
                    "deg" | "degrees" => Angle::Deg,
                    _ => return bad("angle", "rad or deg"),
                };
                Ok(sys.angle.long().into())
            }
            ["cas", v] => {
                sys.cas = match *v {
                    "exact" => CasMode::Exact,
                    "approx" | "approximate" => CasMode::Approx,
                    _ => return bad("cas", "exact or approx"),
                };
                Ok(sys.cas.long().into())
            }
            ["entry", v] => {
                sys.entry = match *v {
                    "text" | "textbook" => Entry::Textbook,
                    "alg" | "algebraic" => Entry::Algebraic,
                    "rpn" => Entry::Rpn,
                    "rpn+" => Entry::RpnPlus,
                    _ => return bad("entry", "text, alg, rpn or rpn+"),
                };
                Ok(sys.entry.long().into())
            }
            ["theme", v] => {
                sys.theme = match *v {
                    "light" => prisme_ui::LIGHT,
                    "dark" => prisme_ui::DARK,
                    _ => return bad("theme", "light or dark"),
                };
                Ok((*v).into())
            }
            [k, ..] => Err(format!("settings: {k}: unknown setting (angle, cas, entry, theme)")),
        }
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
        let line = self.history[i].clone();
        self.input.set(&line);
        AppAction::Redraw
    }
}

impl App for Shell {
    fn name(&self) -> &str {
        "Shell"
    }

    fn clear(&mut self, _: &mut System) -> bool {
        self.lines.clear();
        self.view.bottom();
        true
    }

    fn title(&self, _: &System) -> String {
        scroll::title("Shell", self.view.back())
    }

    fn alpha(&self) -> Alpha {
        self.input.alpha
    }

    fn shift(&self) -> Option<bool> {
        Some(self.input.shift)
    }

    fn clip(&mut self, op: prisme_ui::clipboard::Clip, sys: &mut System) -> bool {
        let done = self.input.clip(op, sys);
        if done {
            self.view.bottom();
        }
        done
    }

    fn softkeys(&self, _: &System) -> [&str; 6] {
        ["help", "ls", "cd ..", "hist", "clear", "exit"]
    }

    fn handle(&mut self, ev: Event, sys: &mut System) -> AppAction {
        // A drag scrolls through the output; a tap on the entry line puts the cursor where it
        // lands (and goes back to the bottom).
        if let Event::Touch { x, y, phase } = ev {
            return match self.view.touch(x, y, phase, LINE, self.max_back()) {
                scroll::Touch::Moved => AppAction::Redraw,
                scroll::Touch::None => AppAction::None,
                scroll::Touch::Tap(x, y) => {
                    let bottom = CONTENT.top_left.y + CONTENT.size.height as i32;
                    if (INPUT_Y - 2..bottom).contains(&y) {
                        self.view.bottom();
                        let prompt = self.prompt();
                        prisme_ui::input::tap_code_line(&mut self.input, &prompt, x);
                        AppAction::Redraw
                    } else {
                        AppAction::None
                    }
                }
            };
        }
        let Event::Key { key, pressed: true } = ev else { return AppAction::None };
        // Scrolling back: Shift+↑↓, then ↑↓ ←→ while scrolled; Esc goes back to the bottom.
        if !matches!(key, Key::Shift | Key::Alpha) && !self.input.selecting() {
            let page = Self::rows().saturating_sub(1);
            if let Some(n) = scroll::key_step(key, self.input.shift, self.view.scrolled(), page) {
                self.input.shift = false;
                return if self.view.by(n, self.max_back()) { AppAction::Redraw } else { AppAction::None };
            }
            if self.view.bottom() && key == Key::Esc {
                return AppAction::Redraw;
            }
        }
        match key {
            // While selecting, the arrows and Esc are the selection's.
            Key::Up | Key::Down | Key::Esc if self.input.selecting() => {}
            Key::Up | Key::Down => return self.recall(key),
            // Esc at an empty >>> prompt leaves Python, back to the shell.
            Key::Esc if self.py.is_some() && self.input.text().trim().is_empty() => {
                self.py = None;
                self.input.clear();
                self.print(Kind::Output, "(left Python)");
                return AppAction::Redraw;
            }
            Key::Esc if self.input.text().is_empty() => return AppAction::Exit,
            // At the >>> prompt the keys type Python: ^ is ** (^ would be xor).
            Key::Pow if self.py.is_some() && self.input.plain() => {
                self.input.type_text("**");
                return AppAction::Redraw;
            }
            Key::Esc => {
                self.input.clear();
                return AppAction::Redraw;
            }
            _ => {}
        }
        match self.input.key(key) {
            Input::Submit(line) => {
                self.recall = None;
                self.run(&line, sys)
            }
            Input::Changed => AppAction::Redraw,
            Input::Unhandled(_) => AppAction::None,
        }
    }

    fn softkey(&mut self, index: usize, sys: &mut System) -> AppAction {
        let cmd = ["help", "ls", "cd ..", "history", "clear", "exit"][index.min(5)];
        self.run(cmd, sys)
    }

    /// At the `>>>` prompt, the Python app's Toolbox.
    fn toolbox(&mut self, sys: &System) -> Option<prisme_ui::toolbox::Toolbox> {
        if self.py.is_none() || Self::python_blocked(sys) {
            return None;
        }
        self.python.as_mut().map(|p| prisme_python::toolbox(&mut **p))
    }

    fn insert(&mut self, text: &str) -> Option<AppAction> {
        self.view.bottom();
        self.input.type_text(text);
        Some(AppAction::Redraw)
    }

    fn draw(&self, fb: &mut Framebuffer, sys: &System) {
        let t = sys.theme;
        let _ = fb.clear(t.paper);
        let rows = Self::rows();
        let back = self.view.back().min(self.max_back());
        let start = self.lines.len().saturating_sub(rows + back);
        for (k, (kind, line)) in self.lines.iter().skip(start).take(rows).enumerate() {
            let color = match kind {
                Kind::Command => t.muted,
                Kind::Output => t.ink,
                Kind::Error => t.accent,
            };
            let y = CONTENT.top_left.y + 3 + k as i32 * LINE;
            text(fb, line, Point::new(6, y), MonoTextStyle::new(prisme_ui::font::CODE, color));
        }
        prisme_ui::input::draw_code_line(fb, &self.input, &self.prompt(), INPUT_Y, sys);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quoting() {
        assert_eq!(words(r#"echo "a  b" c"#), ["echo", "a  b", "c"]);
        assert_eq!(words("echo ''"), ["echo", ""]);
        assert_eq!(words("  ls   -l  "), ["ls", "-l"]);
    }
}
