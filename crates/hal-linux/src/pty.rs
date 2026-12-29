//! A real shell on a pseudo-terminal, for the Shell app's terminal ([`prisme_hal::Pty`]).
//!
//! `openpty(3)` gives the pair; the shell is started with [`std::process::Command`] on the
//! terminal side, as the leader of a new session (`setsid`) whose controlling terminal it is
//! (`TIOCSCTTY`), so Ctrl-C, job control and `SIGWINCH` work as on a console. The launcher keeps
//! the other side, non-blocking, and reads it on its ticks.
//!
//! Ending it ([`PtyShell::kill`], also on drop) kills the shell's process group, then every
//! process still in its session (found in `/proc`), with `SIGKILL`, before the shell is reaped
//! (so its pid, which names the session, cannot have been reused). Exam mode relies on this
//! (ADR-0016). A process that left the session on purpose (`setsid`, a daemon) is not reached.
//!
//! **All of this module's `unsafe` is here**, each block with its reason (the crate's other
//! system calls are in `sys`).

use std::fs::File;
use std::io::{self, Read, Write};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

use prisme_hal::{Pty, PtyRead};

/// What to start, and where.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShellConfig {
    /// The shell: `$SHELL`, else `/bin/sh`.
    pub program: PathBuf,
    /// Its arguments: `-l` (a login shell reads `/etc/profile`).
    pub args: Vec<String>,
    /// Where it starts, and its `HOME`.
    pub home: PathBuf,
}

impl ShellConfig {
    /// A login shell (`$SHELL -l`, else `/bin/sh -l`) starting in `home`.
    pub fn login(home: &Path) -> ShellConfig {
        let program = std::env::var_os("SHELL").filter(|s| !s.is_empty()).map_or("/bin/sh".into(), PathBuf::from);
        ShellConfig { program, args: vec!["-l".into()], home: home.into() }
    }

    /// The environment the shell gets: a fresh one (none of the launcher's settings), with the
    /// launcher's `PATH` and `TZ` if set.
    pub fn env(&self) -> Vec<(String, String)> {
        let path = std::env::var("PATH").unwrap_or_else(|_| "/usr/sbin:/usr/bin:/sbin:/bin".into());
        let mut env = vec![
            ("PATH".into(), path),
            ("HOME".into(), self.home.display().to_string()),
            ("SHELL".into(), self.program.display().to_string()),
            ("TERM".into(), TERM.into()),
            ("LANG".into(), "C.UTF-8".into()),
            ("PS1".into(), "\\w \\$ ".into()),
        ];
        if let Ok(tz) = std::env::var("TZ") {
            env.push(("TZ".into(), tz));
        }
        env
    }
}

/// The launcher's [`prisme_hal::PtySpawn`] for `cfg`: each call starts a new shell.
pub fn spawner(cfg: ShellConfig) -> prisme_hal::PtySpawn {
    std::rc::Rc::new(move |cols, rows| {
        PtyShell::spawn(&cfg, cols, rows)
            .map(|p| Box::new(p) as Box<dyn Pty>)
            .map_err(|e| format!("{}: {e}", cfg.program.display()))
    })
}

/// What the terminal says it is: the VT100 family the app's emulator follows.
pub const TERM: &str = "vt102";

/// A shell running on a pseudo-terminal.
pub struct PtyShell {
    master: File,
    child: Child,
    /// Killed and reaped.
    ended: bool,
}

impl PtyShell {
    /// Start `cfg` on a new pseudo-terminal of `cols` × `rows`.
    pub fn spawn(cfg: &ShellConfig, cols: u16, rows: u16) -> io::Result<PtyShell> {
        let (master, slave) = open_pty(cols, rows)?;
        set_nonblocking(master.as_raw_fd())?;
        let mut cmd = Command::new(&cfg.program);
        cmd.args(&cfg.args)
            .current_dir(&cfg.home)
            .env_clear()
            .envs(cfg.env())
            .stdin(Stdio::from(slave.try_clone()?))
            .stdout(Stdio::from(slave.try_clone()?))
            .stderr(Stdio::from(slave));
        // SAFETY: the closure runs in the child between fork and exec, so it may only make
        // async-signal-safe calls: `setsid` and `ioctl` are (no allocation, no locks). fd 0 is
        // the terminal side, already in place.
        unsafe {
            cmd.pre_exec(|| {
                if libc::setsid() < 0 {
                    return Err(io::Error::last_os_error());
                }
                if libc::ioctl(0, libc::TIOCSCTTY as _, 0) < 0 {
                    return Err(io::Error::last_os_error());
                }
                Ok(())
            });
        }
        let child = cmd.spawn()?;
        // `cmd` (and with it our copies of the terminal side) is dropped here: once the shell
        // and its children close theirs, reading the master side fails with EIO.
        Ok(PtyShell { master: File::from(master), child, ended: false })
    }

    /// The window size of the terminal, as the programs on it see it.
    pub fn size(&self) -> io::Result<(u16, u16)> {
        let mut ws = libc::winsize { ws_row: 0, ws_col: 0, ws_xpixel: 0, ws_ypixel: 0 };
        // SAFETY: TIOCGWINSZ writes one `winsize` into the live struct we pass.
        if unsafe { libc::ioctl(self.master.as_raw_fd(), libc::TIOCGWINSZ as _, &mut ws) } < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok((ws.ws_col, ws.ws_row))
    }

    fn end(&mut self) {
        if self.ended {
            return;
        }
        self.ended = true;
        let pid = self.child.id();
        // The shell is not reaped yet, so its pid (= its process group and session) is still
        // ours: no other process can have it.
        signal(-(pid as i32), libc::SIGKILL);
        // Jobs in other process groups of the session; twice, for anything forked meanwhile.
        for _ in 0..2 {
            for p in session_members(Path::new("/proc"), pid) {
                signal(p as i32, libc::SIGKILL);
            }
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Pty for PtyShell {
    fn read(&mut self, buf: &mut [u8]) -> PtyRead {
        if self.ended {
            return PtyRead::Closed;
        }
        match self.master.read(buf) {
            Ok(0) => {
                self.end();
                PtyRead::Closed
            }
            Ok(n) => PtyRead::Data(n),
            Err(e) if matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted) => PtyRead::Empty,
            // EIO: every process has closed the terminal side, the shell has ended.
            Err(_) => {
                self.end();
                PtyRead::Closed
            }
        }
    }

    fn write(&mut self, data: &[u8]) -> bool {
        if self.ended {
            return false;
        }
        match self.master.write(data) {
            Ok(_) => true,
            // The terminal's input queue is full: drop the key, as a busy console would.
            Err(e) if matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted) => true,
            Err(_) => false,
        }
    }

    fn resize(&mut self, cols: u16, rows: u16) {
        let ws = libc::winsize { ws_row: rows, ws_col: cols, ws_xpixel: 0, ws_ypixel: 0 };
        // SAFETY: TIOCSWINSZ reads one `winsize` from the live struct we pass.
        unsafe { libc::ioctl(self.master.as_raw_fd(), libc::TIOCSWINSZ as _, &ws) };
    }

    fn pid(&self) -> u32 {
        self.child.id()
    }

    fn kill(&mut self) {
        self.end();
    }
}

impl Drop for PtyShell {
    fn drop(&mut self) {
        self.end();
    }
}

/// The pids in `/proc` (`proc`) whose session is `sid`, `sid` itself excepted.
pub fn session_members(proc: &Path, sid: u32) -> Vec<u32> {
    let Ok(dir) = std::fs::read_dir(proc) else { return Vec::new() };
    dir.filter_map(|e| {
        let e = e.ok()?;
        let pid: u32 = e.file_name().to_str()?.parse().ok()?;
        let stat = std::fs::read_to_string(e.path().join("stat")).ok()?;
        (pid != sid && stat_session(&stat) == Some(sid)).then_some(pid)
    })
    .collect()
}

/// The session id in a `/proc/PID/stat` line: the 6th field, counted after the command name
/// (which is in brackets and may hold spaces or brackets itself).
pub fn stat_session(stat: &str) -> Option<u32> {
    let rest = &stat[stat.rfind(')')? + 1..];
    // state ppid pgrp session
    rest.split_whitespace().nth(3)?.parse().ok()
}

fn signal(pid: i32, sig: libc::c_int) {
    // SAFETY: `kill` takes plain integers; a pid that no longer exists only gives ESRCH.
    unsafe { libc::kill(pid, sig) };
}

/// A new pseudo-terminal pair of `cols` × `rows`: (master, terminal side), both close-on-exec.
pub(crate) fn open_pty(cols: u16, rows: u16) -> io::Result<(OwnedFd, OwnedFd)> {
    let (mut m, mut s): (libc::c_int, libc::c_int) = (-1, -1);
    let ws = libc::winsize { ws_row: rows, ws_col: cols, ws_xpixel: 0, ws_ypixel: 0 };
    // SAFETY: `m` and `s` are live ints openpty fills in; a null name and termios are allowed
    // (no name wanted, default settings); `ws` is a live winsize it only reads.
    let rc = unsafe { libc::openpty(&mut m, &mut s, std::ptr::null_mut(), std::ptr::null(), &ws as *const _ as _) };
    if rc < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: openpty succeeded, so both are open descriptors that nothing else owns.
    let (m, s) = unsafe { (OwnedFd::from_raw_fd(m), OwnedFd::from_raw_fd(s)) };
    set_cloexec(m.as_raw_fd())?;
    set_cloexec(s.as_raw_fd())?;
    Ok((m, s))
}

fn set_cloexec(fd: RawFd) -> io::Result<()> {
    // SAFETY: F_GETFD/F_SETFD on a descriptor we own; no pointers.
    unsafe {
        let flags = libc::fcntl(fd, libc::F_GETFD);
        if flags < 0 || libc::fcntl(fd, libc::F_SETFD, flags | libc::FD_CLOEXEC) < 0 {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(())
}

fn set_nonblocking(fd: RawFd) -> io::Result<()> {
    // SAFETY: F_GETFL/F_SETFL on a descriptor we own; no pointers.
    unsafe {
        let flags = libc::fcntl(fd, libc::F_GETFL);
        if flags < 0 || libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK) < 0 {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn session_field() {
        assert_eq!(stat_session("123 (sh) S 1 123 123 34816 123 4194560"), Some(123));
        // A command name with spaces and brackets.
        assert_eq!(stat_session("77 (a) b (c) R 5 70 71 0 -1"), Some(71));
        assert_eq!(stat_session("garbage"), None);
    }

    fn sh(script: &str) -> PtyShell {
        let cfg = ShellConfig { program: "/bin/sh".into(), args: vec!["-c".into(), script.into()], home: "/".into() };
        PtyShell::spawn(&cfg, 52, 19).expect("spawn /bin/sh on a pty")
    }

    /// Everything the shell prints until `want` shows up (or a few seconds pass).
    fn read_until(p: &mut PtyShell, want: &str) -> (String, bool) {
        let mut out = Vec::new();
        let mut buf = [0u8; 512];
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(10) {
            match p.read(&mut buf) {
                PtyRead::Data(n) => out.extend_from_slice(&buf[..n]),
                PtyRead::Empty => std::thread::sleep(Duration::from_millis(5)),
                PtyRead::Closed => return (String::from_utf8_lossy(&out).into(), true),
            }
            if String::from_utf8_lossy(&out).contains(want) {
                return (String::from_utf8_lossy(&out).into(), false);
            }
        }
        (String::from_utf8_lossy(&out).into(), false)
    }

    #[test]
    fn runs_a_command_on_a_terminal_of_the_right_size() {
        let mut p = sh("test -t 0 && test -t 1 && echo TTY-$((6*7)); stty size; echo HOME=$HOME TERM=$TERM");
        let (out, _) = read_until(&mut p, "TERM=");
        assert!(out.contains("TTY-42"), "{out:?}");
        assert!(out.contains("19 52"), "stty size sees the window: {out:?}");
        assert!(out.contains("HOME=/ TERM=vt102"), "{out:?}");
        assert!(out.contains("\r\n"), "the terminal turns \\n into \\r\\n: {out:?}");
        let (_, closed) = read_until(&mut p, "never printed");
        assert!(closed, "the shell ended: the master side reads EOF/EIO");
    }

    #[test]
    fn typed_input_reaches_the_shell_and_resize_is_seen() {
        let mut p = sh("read line; echo GOT-$line; stty size; read x");
        assert!(p.write(b"hello\r"));
        let (out, _) = read_until(&mut p, "GOT-hello");
        assert!(out.contains("GOT-hello"), "{out:?}");
        let _ = read_until(&mut p, "19 52");
        p.resize(40, 10);
        assert_eq!(p.size().unwrap(), (40, 10));
    }

    #[test]
    fn kill_ends_the_whole_session_at_once() {
        // A job in its own process group (as an interactive shell puts each job), in the session.
        let mut p = sh("sh -c 'set -m; sleep 300 & echo JOB=$!; wait' ; sleep 300");
        let (out, _) = read_until(&mut p, "JOB=");
        let job: u32 = out.split("JOB=").nth(1).unwrap().split_whitespace().next().unwrap().trim().parse().unwrap();
        let shell = p.pid();
        assert!(Path::new(&format!("/proc/{job}")).exists());
        assert!(session_members(Path::new("/proc"), shell).contains(&job), "the job is in the shell's session");
        drop(p);
        // Killed, not just signalled: gone (or a zombie of init) right away.
        let start = Instant::now();
        let alive = |pid: u32| std::fs::read_to_string(format!("/proc/{pid}/stat")).is_ok_and(|s| !s.contains(") Z "));
        while alive(job) && start.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(!alive(job), "the background job was killed with the shell");
        assert!(session_members(Path::new("/proc"), shell).iter().all(|&p| !alive(p)));
    }
}
