//! A custom app's process: started confined, talked to through non-blocking pipes.
//!
//! The program is the bundle's `exec`, started in the bundle's `data` folder with the
//! manifest's arguments and an empty environment (but `PATH`, `HOME`, `LANG`). Between `fork`
//! and `exec` (the same code as Python's, [`prisme_python::sandbox`]):
//! - it dies with pr1sme (`PR_SET_PDEATHSIG`);
//! - no new privileges, and (pr1sme runs as root) no capabilities: no raw devices, mounts,
//!   modules, time, reboot;
//! - Landlock: read and run the bundle's folder, read and write its `data` folder, nothing
//!   else: not the framebuffer or the input devices (pr1sme keeps the screen and the keys), not
//!   the rest of the home folder or the exam store; TCP refused (Landlock 4+).
//!
//! Without Landlock in the kernel a custom app does not start: it is native code from the home
//! folder, running as root.

use std::io::{self, Read, Write};
use std::os::fd::AsRawFd;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStderr, ChildStdin, ChildStdout, Command, Stdio};

use crate::manifest::Manifest;

/// The most bytes waiting to go to the app: keys beyond it are dropped (an app that reads
/// nothing), never the acknowledgement of a frame.
const MAX_PENDING: usize = 4096;
/// What is kept of the app's standard error (its last lines, for the log).
const MAX_STDERR: usize = 4096;

/// Read-only paths added for tests (`:`-separated): an interpreter that a test's fake app
/// needs. Never set on the calculator.
pub const EXTRA_PATHS: &str = "PRISME_APP_PATHS";

/// How a start went.
pub struct Started {
    pub running: Running,
    /// The Landlock version confining it.
    pub landlock: u32,
}

/// The running app. Dropping it kills the process (and waits for it).
pub struct Running {
    child: Child,
    stdin: ChildStdin,
    stdout: ChildStdout,
    stderr: ChildStderr,
    pending: Vec<u8>,
    stderr_tail: Vec<u8>,
    out_closed: bool,
}

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn nonblocking(fd: &impl AsRawFd) -> io::Result<()> {
    // SAFETY: fcntl on a descriptor we own.
    unsafe {
        let flags = libc::fcntl(fd.as_raw_fd(), libc::F_GETFL);
        if flags < 0 || libc::fcntl(fd.as_raw_fd(), libc::F_SETFL, flags | libc::O_NONBLOCK) < 0 {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(())
}

/// The program to run: `dir/exec`, a regular file inside `dir` (no link out of it).
pub fn program(dir: &Path, exec: &str) -> Result<PathBuf, String> {
    let dir = std::fs::canonicalize(dir).map_err(|e| format!("no app folder {} ({e})", dir.display()))?;
    let p = dir.join(exec);
    let meta = std::fs::symlink_metadata(&p).map_err(|e| format!("no program {exec} ({e})"))?;
    if !meta.file_type().is_file() {
        return Err(format!("{exec} is not a plain file"));
    }
    Ok(p)
}

/// Start the app of `dir` (its bundle folder on disk).
pub fn spawn(dir: &Path, m: &Manifest) -> Result<Started, String> {
    use prisme_python::sandbox;
    let prog = program(dir, &m.exec)?;
    let dir = prog.parent().map(Path::to_path_buf).unwrap_or_default();
    let data = dir.join("data");
    std::fs::create_dir_all(&data).map_err(|e| format!("cannot make {} ({e})", data.display()))?;
    let abi =
        sandbox::abi().ok_or("this kernel has no Landlock: custom apps cannot be confined, so they do not run")?;
    let mut read = vec![dir.clone()];
    if let Some(extra) = std::env::var_os(EXTRA_PATHS) {
        read.extend(std::env::split_paths(&extra));
    }
    let grants = sandbox::Grants { home: data.clone(), read, devices: Vec::new(), no_network: true };
    let ruleset = sandbox::ruleset(&grants).map_err(|e| format!("cannot confine it (Landlock: {e})"))?;
    let mut cmd = Command::new(&prog);
    cmd.args(&m.args)
        .current_dir(&data)
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("HOME", &data)
        .env("LANG", "C.UTF-8")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    {
        use std::os::unix::process::CommandExt;
        let (fd, root) = (ruleset.as_raw_fd(), sandbox::is_root());
        // SAFETY: system calls only (no allocation, no locks), as pre_exec requires.
        unsafe {
            cmd.pre_exec(move || {
                if libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL as libc::c_ulong, 0, 0, 0) != 0 {
                    return Err(io::Error::last_os_error());
                }
                sandbox::restrict_self(fd, root)
            });
        }
    }
    let mut child = cmd.spawn().map_err(|e| format!("cannot start {} ({e})", m.exec))?;
    drop(ruleset);
    let (Some(stdin), Some(stdout), Some(stderr)) = (child.stdin.take(), child.stdout.take(), child.stderr.take())
    else {
        let _ = child.kill();
        let _ = child.wait();
        return Err("no pipes".into());
    };
    for r in [nonblocking(&stdin), nonblocking(&stdout), nonblocking(&stderr)] {
        if let Err(e) = r {
            let _ = child.kill();
            let _ = child.wait();
            return Err(format!("pipes: {e}"));
        }
    }
    Ok(Started {
        running: Running {
            child,
            stdin,
            stdout,
            stderr,
            pending: Vec::new(),
            stderr_tail: Vec::new(),
            out_closed: false,
        },
        landlock: abi,
    })
}

impl Running {
    pub fn pid(&self) -> u32 {
        self.child.id()
    }

    /// Queue a 2-byte message; `important` ones (acknowledgements) are never dropped.
    pub fn send(&mut self, msg: [u8; 2], important: bool) {
        if important || self.pending.len() < MAX_PENDING {
            self.pending.extend_from_slice(&msg);
        }
        self.flush();
    }

    /// Write what waits, as far as the pipe takes it.
    pub fn flush(&mut self) {
        while !self.pending.is_empty() {
            match self.stdin.write(&self.pending) {
                Ok(0) => break,
                Ok(n) => {
                    self.pending.drain(..n);
                }
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                // Full (WouldBlock), or the app has ended (its exit is noticed by `read`).
                Err(_) => break,
            }
        }
    }

    /// Append what the app wrote to `out`, without waiting. False once its output has ended.
    pub fn read(&mut self, out: &mut Vec<u8>) -> bool {
        drain(&mut self.stderr, &mut self.stderr_tail, Some(MAX_STDERR));
        if !self.out_closed {
            self.out_closed = !drain(&mut self.stdout, out, None);
        }
        !self.out_closed
    }

    /// The app's last line on standard error, if any.
    pub fn last_error_line(&self) -> Option<String> {
        String::from_utf8_lossy(&self.stderr_tail)
            .lines()
            .rev()
            .map(str::trim)
            .find(|l| !l.is_empty())
            .map(String::from)
    }

    /// Its exit status once it has ended (`None`: still running). A signal gives -signal.
    pub fn exited(&mut self) -> Option<i32> {
        use std::os::unix::process::ExitStatusExt;
        match self.child.try_wait() {
            Ok(Some(s)) => Some(s.code().unwrap_or_else(|| -s.signal().unwrap_or(0))),
            _ => None,
        }
    }

    /// Wait for it to end (its output has closed).
    pub fn wait(&mut self) -> i32 {
        use std::os::unix::process::ExitStatusExt;
        match self.child.wait() {
            Ok(s) => s.code().unwrap_or_else(|| -s.signal().unwrap_or(0)),
            Err(_) => -1,
        }
    }
}

/// Read all that is there; with `keep`, only its last `keep` bytes stay in `out`. False when
/// the pipe has closed.
fn drain(from: &mut impl Read, out: &mut Vec<u8>, keep: Option<usize>) -> bool {
    let mut buf = [0u8; 16384];
    loop {
        match from.read(&mut buf) {
            Ok(0) => return false,
            Ok(n) => {
                out.extend_from_slice(&buf[..n]);
                if let Some(k) = keep {
                    if out.len() > k {
                        out.drain(..out.len() - k);
                    }
                }
            }
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(_) => return true, // WouldBlock: nothing more now
        }
    }
}

/// Install the bundle folder `bundle` (`NAME.p1app`, with its `manifest`) as
/// `root/home/user/apps/NAME`: its files hard-linked (on the calculator the image's bundle and
/// the apps' files are in the same RAM file system, which has no room for a second copy of
/// Doom's 28 MiB), copied if they are on another file system (links refused), then put in
/// place in one rename; an app
/// already there is replaced, its `data` folder (saved games, the owner's files) kept. Refused
/// while an exam keeps files aside (`exam_stores`, app paths under `root`). Returns the app's
/// folder.
pub fn install(root: &Path, bundle: &Path, exam_stores: &[&str]) -> Result<PathBuf, String> {
    for s in exam_stores {
        if root.join(s.trim_start_matches('/')).exists() {
            return Err(format!("an exam keeps files aside ({s}): no app is installed until it ends"));
        }
    }
    let base = bundle.file_name().and_then(|n| n.to_str()).unwrap_or("");
    let name = base.strip_suffix(".p1app").unwrap_or(base);
    if !crate::is_app_folder_name(name) {
        return Err(format!("{base}: a bundle is a folder NAME.p1app, NAME of a-z 0-9 -"));
    }
    let text = std::fs::read_to_string(bundle.join("manifest")).map_err(|e| format!("no manifest ({e})"))?;
    let m = crate::manifest::parse(&text).map_err(|e| format!("manifest: {e}"))?;
    program(bundle, &m.exec)?;
    let apps = root.join(crate::APPS_DIR.trim_start_matches('/'));
    std::fs::create_dir_all(&apps).map_err(|e| format!("cannot make {} ({e})", apps.display()))?;
    let dest = apps.join(name);
    let tmp = apps.join(format!(".{name}.installing"));
    let _ = std::fs::remove_dir_all(&tmp);
    let res = copy_tree(bundle, &tmp, true).and_then(|()| {
        if dest.join("data").is_dir() {
            let _ = std::fs::remove_dir_all(tmp.join("data"));
            std::fs::rename(dest.join("data"), tmp.join("data"))?;
        }
        if dest.exists() {
            std::fs::remove_dir_all(&dest)?;
        }
        std::fs::rename(&tmp, &dest)
    });
    if let Err(e) = res {
        let _ = std::fs::remove_dir_all(&tmp);
        return Err(format!("cannot install into {} ({e})", dest.display()));
    }
    Ok(dest)
}

fn copy_tree(from: &Path, to: &Path, top: bool) -> io::Result<()> {
    std::fs::create_dir_all(to)?;
    for e in std::fs::read_dir(from)? {
        let e = e?;
        let t = e.file_type()?;
        let dest = to.join(e.file_name());
        if t.is_symlink() {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, format!("{}: a link", e.path().display())));
        } else if t.is_dir() {
            // A bundle's own data folder is not copied: the app makes it.
            if !(top && e.file_name() == "data") {
                copy_tree(&e.path(), &dest, false)?;
            }
        } else if std::fs::hard_link(e.path(), &dest).is_err() {
            // Another file system: a copy (it keeps the permissions: the program's x bit).
            std::fs::copy(e.path(), &dest)?;
        }
    }
    Ok(())
}
