//! The log forwarder (`pr1sme --log-forward`): what pr1sme and its session print goes through
//! here, never straight to the console.
//!
//! On the G2 the console is the USB serial port (`ttyGS0`). When the computer stops reading it
//! (cable out, terminal closed) a plain write to it **blocks** once its small buffer is full,
//! and pr1sme froze with it, Giac warning and all. So `pr1sme-session` starts pr1sme with its
//! standard output and error on a pipe to this forwarder, which:
//!
//! - appends each line, with the time since boot, to a size-capped log in RAM
//!   (`/var/log/pr1sme.log`, moved to `pr1sme.log.1` at [`LOG_MAX`]): the file to send when
//!   something went wrong;
//! - writes it to the console opened with `O_NONBLOCK`: when the console would block, the line
//!   is dropped and counted, and `[N lines dropped ...]` is written once it takes text again.
//!
//! It never waits on anything but its input, so the pipe always drains and pr1sme never
//! blocks on a log line.

use std::fs::{File, OpenOptions};
use std::io::{self, ErrorKind, Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::sys;

/// The log file is moved to `<name>.1` (replacing it) when it would grow past this.
pub const LOG_MAX: u64 = 256 * 1024;
/// Longer lines are cut into pieces of this size.
pub const LINE_MAX: usize = 1024;
/// How often a console that could not be opened, a log file that could not be opened, or text
/// the console refused is tried again while no line comes in.
pub const RETRY: Duration = Duration::from_secs(1);

/// The forwarder's state: the log file and the console.
pub struct Forwarder {
    log: LogFile,
    console: Console,
    /// An unfinished line from the input (no newline yet).
    partial: Vec<u8>,
}

impl Forwarder {
    /// Lines go to the file at `log` and the console at `console` (each optional).
    pub fn new(log: Option<PathBuf>, console: Option<PathBuf>) -> Forwarder {
        Forwarder { log: LogFile::new(log, LOG_MAX), console: Console::new(console), partial: Vec::new() }
    }

    /// As [`Forwarder::new`], moving the log file aside at `max` bytes.
    pub fn with_log_max(log: Option<PathBuf>, console: Option<PathBuf>, max: u64) -> Forwarder {
        Forwarder { log: LogFile::new(log, max), console: Console::new(console), partial: Vec::new() }
    }

    /// Text read from the input: whole lines are forwarded, the rest kept for later.
    pub fn feed(&mut self, mut bytes: &[u8]) {
        while let Some(i) = bytes.iter().position(|&b| b == b'\n') {
            self.partial.extend_from_slice(&bytes[..i]);
            let line = std::mem::take(&mut self.partial);
            self.forward(&line);
            bytes = &bytes[i + 1..];
        }
        self.partial.extend_from_slice(bytes);
        while self.partial.len() >= LINE_MAX {
            let rest = self.partial.split_off(LINE_MAX);
            let line = std::mem::replace(&mut self.partial, rest);
            self.forward(&line);
        }
    }

    /// One line (without its newline), to the file and the console.
    fn forward(&mut self, line: &[u8]) {
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        for piece in line.chunks(LINE_MAX).chain(line.is_empty().then_some(&[][..])) {
            let mut text = Vec::with_capacity(piece.len() + 1);
            text.extend_from_slice(piece);
            text.push(b'\n');
            self.log.append(&text);
            self.console.send(&text);
        }
    }

    /// Nothing came in for a while: retry what is pending (the console's backlog, the drop
    /// notice, a console or log file that could not be opened).
    pub fn tick(&mut self) {
        self.console.flush();
        self.log.reopen_if_due();
    }

    /// The input ended: forward an unfinished last line.
    pub fn finish(&mut self) {
        if !self.partial.is_empty() {
            let line = std::mem::take(&mut self.partial);
            self.forward(&line);
        }
        self.console.flush();
    }

    /// Lines the console refused since the last drop notice it took.
    pub fn dropped(&self) -> u64 {
        self.console.dropped
    }

    /// Lines the console refused in all.
    pub fn dropped_total(&self) -> u64 {
        self.console.dropped_total
    }
}

/// Forward `input` until it ends (every writer closed it). Waits only on `input`.
pub fn run(input: &mut File, log: Option<PathBuf>, console: Option<PathBuf>) -> io::Result<()> {
    sys::ignore_hangup();
    let mut f = Forwarder::new(log, console);
    let mut buf = [0u8; 4096];
    loop {
        match sys::poll(&[input.as_raw_fd()], Some(RETRY.as_millis() as u32)) {
            Ok(ready) if ready.is_empty() => {
                f.tick();
                continue;
            }
            Ok(_) => {}
            Err(e) if e.kind() == ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        }
        match input.read(&mut buf) {
            Ok(0) => {
                f.finish();
                return Ok(());
            }
            Ok(n) => f.feed(&buf[..n]),
            Err(e) if matches!(e.kind(), ErrorKind::Interrupted | ErrorKind::WouldBlock) => {}
            Err(e) => {
                f.finish();
                return Err(e);
            }
        }
        f.tick();
    }
}

/// The console, written without ever waiting.
struct Console {
    path: Option<PathBuf>,
    file: Option<File>,
    /// When to try to open it again (it could not be opened, or failed).
    retry_at: Option<Instant>,
    /// The end of a line the console took only part of: sent before anything else.
    pending: Vec<u8>,
    dropped: u64,
    dropped_total: u64,
}

enum Sent {
    All,
    /// Part of it: the rest is in `pending`.
    Part,
    /// None of it.
    Refused,
}

impl Console {
    fn new(path: Option<PathBuf>) -> Console {
        Console { path, file: None, retry_at: None, pending: Vec::new(), dropped: 0, dropped_total: 0 }
    }

    /// The console, opened if need be (`O_NONBLOCK`, and `O_NOCTTY`: it never becomes this
    /// process's terminal).
    fn file(&mut self) -> Option<&mut File> {
        if self.file.is_none() {
            let path = self.path.as_ref()?;
            if self.retry_at.is_some_and(|t| Instant::now() < t) {
                return None;
            }
            match OpenOptions::new().write(true).custom_flags(libc::O_NONBLOCK | libc::O_NOCTTY).open(path) {
                // Opened with O_NONBLOCK already; set it again in case the path names a
                // descriptor that is shared (/dev/stdout, /proc/self/fd/N).
                Ok(f) if sys::set_nonblocking(&f).is_ok() => {
                    self.file = Some(f);
                    self.retry_at = None;
                }
                _ => self.retry_at = Some(Instant::now() + RETRY),
            }
        }
        self.file.as_mut()
    }

    fn write(&mut self, text: &[u8]) -> Sent {
        let Some(f) = self.file() else { return Sent::Refused };
        let mut done = 0;
        while done < text.len() {
            match f.write(&text[done..]) {
                Ok(0) => break,
                Ok(n) => done += n,
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                // Hung up (EIO), gone: open it again later.
                Err(_) => {
                    self.file = None;
                    self.retry_at = Some(Instant::now() + RETRY);
                    break;
                }
            }
        }
        if done == text.len() {
            Sent::All
        } else if done == 0 {
            Sent::Refused
        } else {
            self.pending = text[done..].to_vec();
            Sent::Part
        }
    }

    /// Send the backlog and the drop notice. True if the console is ready for new lines.
    fn flush(&mut self) -> bool {
        if !self.pending.is_empty() {
            let pending = std::mem::take(&mut self.pending);
            match self.write(&pending) {
                Sent::All => {}
                Sent::Part => return false,
                Sent::Refused => {
                    self.pending = pending;
                    return false;
                }
            }
        }
        if self.dropped > 0 {
            let notice = format!(
                "pr1sme-log: [{} lines dropped: the console was not read; all are in the log file]\n",
                self.dropped
            );
            match self.write(notice.as_bytes()) {
                Sent::All => self.dropped = 0,
                Sent::Part => {
                    self.dropped = 0;
                    return false;
                }
                Sent::Refused => return false,
            }
        }
        true
    }

    fn send(&mut self, line: &[u8]) {
        if self.path.is_none() {
            return;
        }
        if !self.flush() || matches!(self.write(line), Sent::Refused) {
            self.dropped += 1;
            self.dropped_total += 1;
        }
    }
}

/// The log file, capped at `max` bytes (then moved to `<name>.1`).
struct LogFile {
    path: Option<PathBuf>,
    file: Option<File>,
    size: u64,
    max: u64,
    retry_at: Option<Instant>,
    /// The boot clock at start, for the time stamps.
    start: Instant,
    start_us: u64,
}

impl LogFile {
    fn new(path: Option<PathBuf>, max: u64) -> LogFile {
        let mut l = LogFile {
            path,
            file: None,
            size: 0,
            max: max.max(LINE_MAX as u64 * 2),
            retry_at: None,
            start: Instant::now(),
            start_us: sys::monotonic_us(),
        };
        l.open();
        l
    }

    fn open(&mut self) {
        let Some(path) = &self.path else { return };
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        match OpenOptions::new().create(true).append(true).open(path) {
            Ok(f) => {
                self.size = f.metadata().map(|m| m.len()).unwrap_or(0);
                self.file = Some(f);
                self.retry_at = None;
            }
            Err(_) => {
                self.file = None;
                self.retry_at = Some(Instant::now() + RETRY);
            }
        }
    }

    fn reopen_if_due(&mut self) {
        if self.file.is_none() && self.retry_at.is_some_and(|t| Instant::now() >= t) {
            self.open();
        }
    }

    fn append(&mut self, line: &[u8]) {
        self.reopen_if_due();
        let Some(path) = self.path.clone() else { return };
        let us = self.start_us + self.start.elapsed().as_micros() as u64;
        let stamp = format!("[{:5}.{:03}] ", us / 1_000_000, us / 1000 % 1000);
        let len = (stamp.len() + line.len()) as u64;
        if self.file.is_some() && self.size > 0 && self.size + len > self.max {
            self.file = None;
            let _ = std::fs::rename(&path, rotated(&path));
            self.open();
        }
        let Some(f) = self.file.as_mut() else { return };
        let mut text = Vec::with_capacity(len as usize);
        text.extend_from_slice(stamp.as_bytes());
        text.extend_from_slice(line);
        if f.write_all(&text).is_ok() {
            self.size += len;
        } else {
            self.file = None;
            self.retry_at = Some(Instant::now() + RETRY);
        }
    }
}

/// `/var/log/pr1sme.log` → `/var/log/pr1sme.log.1`.
pub fn rotated(path: &Path) -> PathBuf {
    let mut s = path.as_os_str().to_owned();
    s.push(".1");
    PathBuf::from(s)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::fd::{AsRawFd, OwnedFd};

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("pr1sme-logfwd-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// A pseudo-terminal nobody reads: its terminal side fills up and then refuses writes, as
    /// the USB serial console does when the computer stops reading it. (master, terminal path)
    fn unread_tty() -> (OwnedFd, OwnedFd, PathBuf) {
        let (m, s) = crate::pty::open_pty(80, 24).unwrap();
        let path = std::fs::read_link(format!("/proc/self/fd/{}", s.as_raw_fd())).unwrap();
        (m, s, path)
    }

    fn log_lines(p: &Path) -> Vec<String> {
        std::fs::read_to_string(p).unwrap_or_default().lines().map(|l| l.split_once("] ").unwrap().1.into()).collect()
    }

    #[test]
    fn lines_reach_the_file_and_the_console() {
        let d = dir("both");
        let (log, console) = (d.join("log/pr1sme.log"), d.join("console"));
        std::fs::write(&console, b"").unwrap();
        let mut f = Forwarder::new(Some(log.clone()), Some(console.clone()));
        f.feed(b"pr1sme: started\npr1sme: sh");
        f.feed(b"ell\r\n\nWarning : using implicit");
        f.finish();
        assert_eq!(log_lines(&log), ["pr1sme: started", "pr1sme: shell", "", "Warning : using implicit"]);
        let text = std::fs::read_to_string(&console).unwrap();
        assert_eq!(text, "pr1sme: started\npr1sme: shell\n\nWarning : using implicit\n");
        assert!(std::fs::read_to_string(&log).unwrap().starts_with('['), "time stamps in the file");
        assert_eq!(f.dropped_total(), 0);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn long_lines_are_cut() {
        let d = dir("long");
        let log = d.join("pr1sme.log");
        let mut f = Forwarder::new(Some(log.clone()), None);
        f.feed(&vec![b'a'; LINE_MAX * 2 + 5]);
        f.feed(b"\n");
        let lines = log_lines(&log);
        assert_eq!(lines.iter().map(String::len).collect::<Vec<_>>(), [LINE_MAX, LINE_MAX, 5]);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn the_log_file_is_moved_aside_at_its_cap() {
        let d = dir("rotate");
        let log = d.join("pr1sme.log");
        let mut f = Forwarder::with_log_max(Some(log.clone()), None, 4096);
        for i in 0..400 {
            f.feed(format!("pr1sme: line {i:04}\n").as_bytes());
        }
        let now = std::fs::metadata(&log).unwrap().len();
        let old = std::fs::metadata(rotated(&log)).unwrap().len();
        assert!(now <= 4096 && old <= 4096 && old > 3000, "capped: {now} and {old} bytes");
        assert_eq!(log_lines(&log).last().map(String::as_str), Some("pr1sme: line 0399"));
        let first_kept = &log_lines(&rotated(&log))[0];
        let all: Vec<String> = log_lines(&rotated(&log)).into_iter().chain(log_lines(&log)).collect();
        let n: usize = first_kept[13..].parse().unwrap();
        assert_eq!(all.len(), 400 - n, "no line lost between the two files");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// The console stops being read (a terminal side nobody reads): the forwarder keeps going,
    /// drops and counts the lines the console refuses, keeps every line in the file, and says
    /// how many were dropped once the console takes text again.
    #[test]
    fn an_unread_console_drops_and_counts_lines_but_never_blocks() {
        let d = dir("unread");
        let log = d.join("pr1sme.log");
        let (master, _slave, tty) = unread_tty();
        let mut f = Forwarder::with_log_max(Some(log.clone()), Some(tty), 1 << 20);
        let t0 = Instant::now();
        for i in 0..5000 {
            f.feed(format!("pr1sme: line {i:05} ........................................\n").as_bytes());
        }
        assert!(t0.elapsed() < Duration::from_secs(20), "never waits for the console: {:?}", t0.elapsed());
        // (The terminal may take a little text again as its buffers move on: a notice can
        // already have gone out, so only the total is sure.)
        assert!(f.dropped_total() > 0, "a pty holds far less than 300 KB: lines were dropped");
        let lines = log_lines(&log);
        assert_eq!(lines.len(), 5000, "the file has them all");
        // The computer reads the console again: the backlog and the notice come out.
        sys::set_nonblocking(&File::from(master.try_clone().unwrap())).unwrap();
        let mut m = File::from(master);
        let mut seen = Vec::new();
        let mut buf = [0u8; 4096];
        let t0 = Instant::now();
        // Until the last notice is out (an earlier one may have gone out while feeding), then
        // a little longer so the terminal passes it all on.
        let mut quiet_since: Option<Instant> = None;
        while t0.elapsed() < Duration::from_secs(10) {
            while let Ok(n) = m.read(&mut buf) {
                if n == 0 {
                    break;
                }
                seen.extend_from_slice(&buf[..n]);
            }
            f.tick();
            if f.dropped() == 0 {
                let since = *quiet_since.get_or_insert_with(Instant::now);
                if since.elapsed() > Duration::from_millis(300) {
                    break;
                }
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let text = String::from_utf8_lossy(&seen);
        let counted: u64 = text
            .match_indices("pr1sme-log: [")
            .filter_map(|(i, m)| text[i + m.len()..].split(' ').next()?.parse::<u64>().ok())
            .sum();
        assert_eq!(counted, f.dropped_total(), "every dropped line is counted on the console");
        assert_eq!(f.dropped(), 0);
        f.feed(b"pr1sme: after\n");
        while let Ok(n) = m.read(&mut buf) {
            if n == 0 {
                break;
            }
            seen.extend_from_slice(&buf[..n]);
        }
        assert!(String::from_utf8_lossy(&seen).contains("pr1sme: after"));
        let _ = std::fs::remove_dir_all(&d);
    }

    /// pr1sme's side: it logs into a pipe the forwarder drains, while the console is not read.
    /// However much it logs, it is never held up for long (the pipe always drains).
    #[test]
    fn a_writer_into_the_forwarder_never_blocks_on_an_unread_console() {
        let d = dir("pipe");
        let log = d.join("pr1sme.log");
        let (_master, _slave, tty) = unread_tty();
        let (mut r, mut w) = sys::pipe().unwrap();
        let fwd = std::thread::spawn({
            let log = log.clone();
            move || run(&mut r, Some(log), Some(tty))
        });
        let t0 = Instant::now();
        for i in 0..20_000 {
            crate::write_line(&mut w, &format!("pr1sme: line {i:05} ........................................"));
        }
        drop(w);
        assert!(t0.elapsed() < Duration::from_secs(30), "the writer was held up: {:?}", t0.elapsed());
        fwd.join().unwrap().unwrap();
        let lines = log_lines(&log);
        let old = log_lines(&rotated(&log));
        assert_eq!(
            lines.last().map(String::as_str),
            Some("pr1sme: line 19999 ........................................")
        );
        assert!(lines.len() + old.len() > 5000, "{} + {}", lines.len(), old.len());
        let _ = std::fs::remove_dir_all(&d);
    }

    /// A log line into a pipe whose reader is gone (the forwarder died), or into a full
    /// non-blocking one: no panic (the release build would abort), no wait.
    #[test]
    fn logging_into_a_dead_or_full_pipe_neither_panics_nor_waits() {
        let (r, mut w) = sys::pipe().unwrap();
        drop(r);
        crate::write_line(&mut w, "pr1sme: nobody reads this"); // EPIPE (SIGPIPE is ignored by Rust)
        let (_r, mut w) = sys::pipe().unwrap();
        sys::set_nonblocking(&w).unwrap();
        let t0 = Instant::now();
        for _ in 0..10_000 {
            crate::write_line(&mut w, "pr1sme: a full pipe ......................................");
        }
        assert!(t0.elapsed() < Duration::from_secs(10));
    }

    #[test]
    fn a_missing_console_or_log_folder_is_no_error() {
        let mut f = Forwarder::new(Some("/proc/no-such-dir/pr1sme.log".into()), Some("/dev/no-such-tty".into()));
        f.feed(b"pr1sme: started\n");
        f.tick();
        f.finish();
        assert_eq!(f.dropped_total(), 1, "counted, to be reported if the console comes");
    }
}
