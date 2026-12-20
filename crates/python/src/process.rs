//! A Python interpreter in a child process, driven by `driver.py` over its stdin and stdout.

use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant};

use crate::{Output, Python};

const DRIVER: &str = include_str!("driver.py");
const MARK: &str = "\u{0}\u{1}prisme\u{1}\u{0}";
/// A run longer than this is stopped (an endless loop, most of the time).
pub const TIME_LIMIT: Duration = Duration::from_secs(10);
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

fn spawn(program: &str) -> Option<Running> {
    let mut cmd = Command::new(program);
    if program.contains("micropython") {
        cmd.arg("-c");
    } else {
        // Isolated (no user site, no current folder on the path), unbuffered.
        cmd.args(["-I", "-u", "-c"]);
    }
    let mut child = cmd.arg(DRIVER).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
    let stdin = child.stdin.take()?;
    let stdout = child.stdout.take()?;
    let (tx, lines) = mpsc::channel();
    thread::spawn(move || {
        for line in BufReader::new(stdout).lines() {
            let Ok(line) = line else { break };
            if tx.send(line).is_err() {
                break;
            }
        }
    });
    Some(Running { child, stdin, lines })
}

/// Why a request got no reply.
enum Fail {
    Timeout,
    Died,
}

pub struct Process {
    running: Option<Running>,
    program: Option<String>,
    limit: Duration,
}

impl Default for Process {
    fn default() -> Self {
        Self::new()
    }
}

impl Process {
    /// Nothing starts until the first run.
    pub fn new() -> Self {
        Self { running: None, program: None, limit: TIME_LIMIT }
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
        for p in tries {
            if let Some(mut r) = spawn(&p) {
                // A program that is not a working Python fails the handshake.
                if writeln!(r.stdin, "N").and_then(|_| r.stdin.flush()).is_ok()
                    && matches!(wait_reply(&r, Duration::from_secs(5)), Ok((_, s)) if !s.is_empty())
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
    fn request(&mut self, lines: &[String]) -> Result<(String, String), Fail> {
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
        let reply = wait_reply(r, self.limit);
        if reply.is_err() {
            self.running = None; // kills it
        }
        reply
    }
}

fn wait_reply(r: &Running, limit: Duration) -> Result<(String, String), Fail> {
    let end = Instant::now() + limit;
    let mut out = String::new();
    let mut marked = false;
    loop {
        let left = end.saturating_duration_since(Instant::now());
        let line = match r.lines.recv_timeout(left) {
            Ok(l) => l,
            Err(RecvTimeoutError::Timeout) => return Err(Fail::Timeout),
            Err(RecvTimeoutError::Disconnected) => return Err(Fail::Died),
        };
        if marked {
            return Ok((out, line));
        }
        // The mark follows the program's output, possibly on its last, unfinished line.
        let (text, is_mark) = match line.find(MARK) {
            Some(i) => (&line[..i], true),
            None => (line.as_str(), false),
        };
        if out.len() < MAX_OUTPUT {
            out.push_str(text);
            if !is_mark {
                out.push('\n');
            }
        }
        marked = is_mark;
    }
}

impl Python for Process {
    fn name(&mut self) -> String {
        if !self.start() {
            return "no Python interpreter found".into();
        }
        match self.request(&["N".into()]) {
            Ok((_, name)) => name,
            Err(_) => "Python".into(),
        }
    }

    fn run(&mut self, code: &str) -> Output {
        if !self.start() {
            return Output {
                text: String::new(),
                error: Some("no Python interpreter found (micropython or python3)".into()),
            };
        }
        let mut lines: Vec<String> = code.lines().map(|l| format!("L{l}")).collect();
        lines.push("E".into());
        match self.request(&lines) {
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

    fn restart(&mut self) {
        self.running = None;
    }
}
