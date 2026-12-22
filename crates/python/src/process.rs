//! A Python interpreter in a child process, driven by `driver.py` over its stdin and stdout.

use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant};

use crate::{Host, Names, Output, Python};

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
            return "no Python interpreter found".into();
        }
        match self.request(&["N".into()], &mut NoCalls) {
            Ok((_, name)) => name,
            Err(_) => "Python".into(),
        }
    }

    fn run(&mut self, code: &str, host: &mut dyn Host) -> Output {
        if !self.start() {
            return Output {
                text: String::new(),
                error: Some("no Python interpreter found (micropython or python3)".into()),
            };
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
        if !self.start() {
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
    }
}
