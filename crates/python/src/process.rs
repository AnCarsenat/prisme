//! A Python interpreter in a child process, driven by `driver.py` over its stdin and stdout.

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::sync::Mutex;
use std::thread;
use std::time::{Duration, Instant};

use crate::{Host, Live, Names, Output, Python};

const DRIVER: &str = include_str!("driver.py");
const MARK: &str = "\u{0}\u{1}prisme\u{1}\u{0}";
/// A script asking for something from the `prisme` module.
const CALL: &str = "\u{0}\u{1}prisme?\u{1}\u{0}";
/// A run longer than this is stopped (an endless loop, most of the time).
pub const TIME_LIMIT: Duration = Duration::from_secs(10);
/// Time spent answering `prisme` calls (a slow CAS command) does not count, up to this many
/// times the limit in all, so a script looping on them still ends.
const CALLS_LIMIT: u32 = 6;
/// Output kept from one run.
const MAX_OUTPUT: usize = 64 * 1024;

/// The interpreters tried, in order: `$PRISME_PYTHON` first if set.
fn candidates() -> Vec<String> {
    let mut v = Vec::new();
    if let Ok(p) = std::env::var("PRISME_PYTHON") {
        v.push(p);
    }
    v.push("micropython".into());
    v.push("python3".into());
    v
}

/// Where scripts' files are: the apps' `/home/user` on disk ([`prisme_fs::DiskFs`]).
///
/// With files set, the interpreter starts in `home`, `driver.py` maps the app paths
/// (`/home/user/...`, relative paths) onto it and refuses any other path, and on Linux the
/// kernel keeps the interpreter inside it (Landlock, [`crate::sandbox`]). Without, the
/// interpreter sees the real filesystem from the launcher's folder (tests, files in memory).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Files {
    /// The disk folder that is the apps' `/home/user`: the only one a script reads or writes.
    pub home: PathBuf,
    /// Folders never granted, even read-only through a system folder: the apps' whole tree.
    pub private: Vec<PathBuf>,
    /// Folders that hold what an exam hides. If the kernel cannot keep a script out
    /// (no Landlock) while one of them exists, scripts are refused.
    pub hidden: Vec<PathBuf>,
    /// Try Landlock (default). Off only in tests of the refusal; off never opens anything up.
    pub landlock: bool,
}

impl Files {
    /// The files of a [`prisme_fs::DiskFs`] rooted at `root`: home `root/home/user`, the whole
    /// tree private, and `hidden` (app paths, such as the launcher's exam store) under it.
    pub fn under(root: &Path, hidden: &[&str]) -> Self {
        // Absolute and without links: the driver and the kernel both compare paths.
        let root = std::fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
        let below = |p: &str| root.join(p.trim_start_matches('/'));
        Self {
            home: below("/home/user"),
            private: vec![root.clone()],
            hidden: hidden.iter().map(|h| below(h)).collect(),
            landlock: true,
        }
    }
}

/// The files every new [`Process`] uses ([`set_files`]).
static FILES: Mutex<Option<Files>> = Mutex::new(None);

/// Set where scripts' files are, for every interpreter started from now on (the device and the
/// simulator call it once, with their [`prisme_fs::DiskFs`] root).
pub fn set_files(files: Option<Files>) {
    *FILES.lock().unwrap_or_else(|e| e.into_inner()) = files;
}

/// What to do about the OS-level confinement.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Confine {
    /// The kernel keeps the script in its home folder.
    Landlock,
    /// No confinement available, and nothing hidden to protect: run, with the driver's checks.
    DriverOnly,
    /// Something is hidden for an exam and the kernel cannot protect it: do not run.
    Refuse,
}

/// The rule: a script runs unconfined by the kernel only when nothing is hidden.
pub fn confine(landlock_ready: bool, something_hidden: bool) -> Confine {
    match (landlock_ready, something_hidden) {
        (true, _) => Confine::Landlock,
        (false, false) => Confine::DriverOnly,
        (false, true) => Confine::Refuse,
    }
}

/// Why scripts are refused when the kernel cannot keep them away from hidden files.
pub const REFUSED: &str = "Python is not available during this exam: this system cannot keep scripts away from your hidden files (no Landlock)";

/// The path of `program` as `exec` finds it.
#[cfg(target_os = "linux")]
fn which(program: &str) -> Option<PathBuf> {
    if program.contains('/') {
        return std::fs::canonicalize(program).ok();
    }
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|d| d.join(program))
        .find(|p| p.is_file())
        .and_then(|p| std::fs::canonicalize(p).ok())
}

/// Read-only paths added by `PRISME_PYTHON_PATHS` (`:`-separated): an interpreter installed
/// elsewhere, such as `tools/micropython/test.sh --arm`'s ARM build.
#[cfg(target_os = "linux")]
fn extra_paths() -> Vec<PathBuf> {
    std::env::var_os("PRISME_PYTHON_PATHS").map(|v| std::env::split_paths(&v).collect()).unwrap_or_default()
}

struct Running {
    child: Child,
    stdin: ChildStdin,
    lines: Receiver<String>,
}

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Start `program`; with `files`, in the home folder and confined to it. `Err` carries why
/// scripts are refused; `Ok(None)`: this program does not start.
fn spawn(program: &str, files: Option<&Files>) -> Result<Option<Running>, String> {
    let mut cmd = Command::new(program);
    if program.contains("micropython") {
        cmd.arg("-c");
    } else {
        // Isolated (no user site, no current folder on the path), unbuffered.
        cmd.args(["-I", "-u", "-c"]);
    }
    cmd.env_remove("PRISME_HOME");
    // Kept until the child has started (it is close-on-exec).
    #[cfg(target_os = "linux")]
    let mut _ruleset = None;
    if let Some(f) = files {
        if std::fs::create_dir_all(&f.home).is_err() {
            return Err(format!("cannot open the home folder {}", f.home.display()));
        }
        cmd.current_dir(&f.home).env("PRISME_HOME", &f.home);
        #[cfg(target_os = "linux")]
        let ready = if f.landlock {
            let g = crate::sandbox::grants(&f.home, which(program).as_deref(), &extra_paths(), &f.private);
            _ruleset = crate::sandbox::ruleset(&g).ok();
            _ruleset.is_some()
        } else {
            false
        };
        #[cfg(not(target_os = "linux"))]
        let ready = false;
        match confine(ready, f.hidden.iter().any(|h| h.exists())) {
            Confine::Refuse => return Err(REFUSED.into()),
            Confine::DriverOnly => {}
            Confine::Landlock => {
                #[cfg(target_os = "linux")]
                if let Some(r) = &_ruleset {
                    use std::os::fd::AsRawFd;
                    use std::os::unix::process::CommandExt;
                    let (fd, root) = (r.as_raw_fd(), crate::sandbox::is_root());
                    // SAFETY: the closure makes system calls only (no allocation, no locks).
                    unsafe {
                        cmd.pre_exec(move || crate::sandbox::restrict_self(fd, root));
                    }
                }
            }
        }
    }
    let Ok(mut child) = cmd.arg(DRIVER).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn()
    else {
        return Ok(None);
    };
    let Some(stdin) = child.stdin.take() else { return Ok(None) };
    let Some(stdout) = child.stdout.take() else { return Ok(None) };
    let (tx, lines) = mpsc::channel();
    thread::spawn(move || {
        for line in BufReader::new(stdout).lines() {
            let Ok(line) = line else { break };
            if tx.send(line).is_err() {
                break;
            }
        }
    });
    Ok(Some(Running { child, stdin, lines }))
}

/// Why a request got no reply.
enum Fail {
    Timeout,
    Died,
}

/// Where a background run is in the interpreter's output.
#[derive(Default)]
struct Follow {
    /// The verb of a request whose argument line is still to come; or waiting for the verb.
    call: Option<Option<String>>,
    /// The end mark came: the status line is next.
    ending: bool,
}

pub struct Process {
    running: Option<Running>,
    /// A run started with `start`, being followed.
    live: Option<Follow>,
    program: Option<String>,
    limit: Duration,
    files: Option<Files>,
    /// Why the last start was refused.
    refused: Option<String>,
}

impl Default for Process {
    fn default() -> Self {
        Self::new()
    }
}

impl Process {
    /// Nothing starts until the first run.
    pub fn new() -> Self {
        let files = FILES.lock().unwrap_or_else(|e| e.into_inner()).clone();
        Self { running: None, live: None, program: None, limit: TIME_LIMIT, files, refused: None }
    }

    /// Scripts' files in `files` instead of what [`set_files`] gave.
    pub fn with_files(self, files: Option<Files>) -> Self {
        Self { files, ..self }
    }

    /// Why no interpreter runs.
    fn unavailable(&self) -> String {
        self.refused.clone().unwrap_or_else(|| "no Python interpreter found (micropython or python3)".into())
    }

    /// Stop runs after `limit` instead of [`TIME_LIMIT`].
    pub fn with_limit(limit: Duration) -> Self {
        Self { limit, ..Self::new() }
    }

    fn start(&mut self) -> bool {
        if self.running.is_some() {
            return true;
        }
        let tries = match &self.program {
            Some(p) => vec![p.clone()],
            None => candidates(),
        };
        self.refused = None;
        for p in tries {
            let started = match spawn(&p, self.files.as_ref()) {
                Ok(r) => r,
                Err(why) => {
                    self.refused = Some(why);
                    return false;
                }
            };
            if let Some(mut r) = started {
                // A program that is not a working Python fails the handshake.
                if writeln!(r.stdin, "N").and_then(|_| r.stdin.flush()).is_ok()
                    && matches!(wait_reply(&mut r, Duration::from_secs(5), &mut NoCalls), Ok((_, s)) if !s.is_empty())
                {
                    self.program = Some(p);
                    self.running = Some(r);
                    return true;
                }
            }
        }
        false
    }

    /// Send a request, wait for its reply: (output, status line).
    fn request(&mut self, lines: &[String], host: &mut dyn Host) -> Result<(String, String), Fail> {
        let r = self.running.as_mut().ok_or(Fail::Died)?;
        let mut msg = String::new();
        for l in lines {
            msg.push_str(l);
            msg.push('\n');
        }
        if r.stdin.write_all(msg.as_bytes()).and_then(|_| r.stdin.flush()).is_err() {
            self.running = None;
            return Err(Fail::Died);
        }
        let reply = wait_reply(r, self.limit, host);
        if reply.is_err() {
            self.running = None; // kills it
        }
        reply
    }
}

/// For requests that run no program.
struct NoCalls;

impl Host for NoCalls {
    fn call(&mut self, _: &str, _: &str) -> Result<String, String> {
        Err("not available".into())
    }
}

/// The next line from the interpreter, before `end`.
fn next_line(r: &Running, end: Instant) -> Result<String, Fail> {
    r.lines.recv_timeout(end.saturating_duration_since(Instant::now())).map_err(|e| match e {
        RecvTimeoutError::Timeout => Fail::Timeout,
        RecvTimeoutError::Disconnected => Fail::Died,
    })
}

fn wait_reply(r: &mut Running, limit: Duration, host: &mut dyn Host) -> Result<(String, String), Fail> {
    let mut end = Instant::now() + limit;
    let last_end = Instant::now() + limit * CALLS_LIMIT;
    let mut out = String::new();
    loop {
        let line = next_line(r, end)?;
        // A mark follows the program's output, possibly on its last, unfinished line.
        let (done, call) = (line.find(MARK), line.find(CALL));
        let mark = done.or(call);
        if out.len() < MAX_OUTPUT {
            out.push_str(&line[..mark.unwrap_or(line.len())]);
            if mark.is_none() {
                out.push('\n');
            }
        }
        if done.is_some() {
            return Ok((out, next_line(r, end)?));
        }
        if call.is_some() {
            let (verb, arg) = (next_line(r, end)?, next_line(r, end)?);
            let asked = Instant::now();
            let answer = match host.call(&verb, &arg) {
                Ok(s) => format!("ok {s}"),
                Err(e) => format!("error {e}"),
            };
            end = (end + asked.elapsed()).min(last_end);
            let answer = answer.replace(['\n', '\r'], " ");
            if writeln!(r.stdin, "{answer}").and_then(|_| r.stdin.flush()).is_err() {
                return Err(Fail::Died);
            }
        }
    }
}

impl Python for Process {
    fn name(&mut self) -> String {
        if !self.start() {
            return self.refused.clone().unwrap_or_else(|| "no Python interpreter found".into());
        }
        match self.request(&["N".into()], &mut NoCalls) {
            Ok((_, name)) => name,
            Err(_) => "Python".into(),
        }
    }

    fn run(&mut self, code: &str, host: &mut dyn Host) -> Output {
        if self.live.is_some() {
            return Output { text: String::new(), error: Some("a script is already running".into()) };
        }
        if !self.start() {
            return Output { text: String::new(), error: Some(self.unavailable()) };
        }
        let mut lines: Vec<String> = code.lines().map(|l| format!("L{l}")).collect();
        lines.push("E".into());
        match self.request(&lines, host) {
            Ok((text, status)) => {
                let error = status.strip_prefix("error ").map(String::from);
                Output { text, error }
            }
            Err(Fail::Timeout) => Output {
                text: String::new(),
                error: Some(format!("stopped after {} s; variables were reset", self.limit.as_secs())),
            },
            Err(Fail::Died) => {
                Output { text: String::new(), error: Some("the interpreter stopped; variables were reset".into()) }
            }
        }
    }

    fn names(&mut self) -> Names {
        let mut names = Names::default();
        if self.live.is_some() || !self.start() {
            return names;
        }
        let Ok((text, _)) = self.request(&["M".into()], &mut NoCalls) else { return names };
        let mut defined = false;
        for line in text.lines() {
            let (kind, name) = line.split_once(' ').unwrap_or((line, ""));
            let item = match kind {
                "a" => {
                    names.available.push(name.into());
                    continue;
                }
                "m" => {
                    names.imported.push((name.into(), Vec::new()));
                    continue;
                }
                "d" => {
                    defined = true;
                    continue;
                }
                "f" => format!("{name}()"),
                "v" => String::from(name),
                _ => continue,
            };
            if defined {
                names.defined.push(item);
            } else if let Some((_, holds)) = names.imported.last_mut() {
                holds.push(item);
            }
        }
        names
    }

    fn restart(&mut self) {
        self.running = None;
        self.live = None;
    }

    fn start(&mut self, code: &str) -> bool {
        if self.live.is_some() || !self.start() {
            return false;
        }
        let Some(r) = self.running.as_mut() else { return false };
        let mut msg: String = code.lines().map(|l| format!("L{l}\n")).collect();
        msg.push_str("E\n");
        if r.stdin.write_all(msg.as_bytes()).and_then(|_| r.stdin.flush()).is_err() {
            self.running = None;
            return false;
        }
        self.live = Some(Follow::default());
        true
    }

    fn next(&mut self) -> Option<Live> {
        let f = self.live.as_mut()?;
        let Some(r) = self.running.as_mut() else {
            self.live = None;
            return Some(Live::Done(Some("the interpreter stopped; variables were reset".into())));
        };
        loop {
            let line = match r.lines.try_recv() {
                Ok(l) => l,
                Err(mpsc::TryRecvError::Empty) => return None,
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.running = None;
                    self.live = None;
                    return Some(Live::Done(Some("the interpreter stopped; variables were reset".into())));
                }
            };
            if f.ending {
                self.live = None;
                return Some(Live::Done(line.strip_prefix("error ").map(String::from)));
            }
            match f.call.take() {
                Some(None) => {
                    f.call = Some(Some(line));
                    continue;
                }
                Some(Some(verb)) => return Some(Live::Call(verb, line)),
                None => {}
            }
            let (done, call) = (line.find(MARK), line.find(CALL));
            let Some(mark) = done.or(call) else { return Some(Live::Print(line + "\n")) };
            f.ending = done.is_some();
            if call.is_some() {
                f.call = Some(None);
            }
            if mark > 0 {
                return Some(Live::Print(line[..mark].into()));
            }
        }
    }

    fn answer(&mut self, answer: Result<String, String>) {
        let line = match answer {
            Ok(s) => format!("ok {s}"),
            Err(e) => format!("error {e}"),
        };
        let line = line.replace(['\n', '\r'], " ");
        if let Some(r) = self.running.as_mut() {
            if writeln!(r.stdin, "{line}").and_then(|_| r.stdin.flush()).is_err() {
                self.running = None;
            }
        }
    }

    fn stop(&mut self) {
        self.restart();
    }
}
