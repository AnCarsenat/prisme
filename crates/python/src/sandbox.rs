//! Keeping a script inside the home folder, at the OS level (Linux Landlock).
//!
//! The interpreter is a native program: a check in `driver.py` alone can be got around (a module
//! the driver did not wrap, `os.system`, a copy of `open` kept before the wrap). Landlock, a
//! Linux security module that needs no privileges, is applied to the interpreter between `fork`
//! and `exec`, and inherited by anything it starts: from then on the kernel refuses every file
//! outside the folders granted here, whatever the script does.
//!
//! Granted: the home folder (read, write, make files and folders, rename; no links, no device
//! nodes, no running programs from it), read-only and run the system folders an interpreter
//! needs (`/usr`, `/lib`, `/bin`, `/etc`...), the interpreter's own installation, `/dev/null`
//! and the random devices. Never granted: a folder that holds the apps' tree
//! ([`crate::process::Files::private`]), so the exam store under it stays out of reach.
//!
//! When `pr1sme` runs as root (the image), the interpreter also loses every capability (the
//! bounding set is emptied before `exec`): it keeps uid 0, so it owns the home files as the apps
//! do, but cannot load kernel modules, mount, or reach raw devices.

use std::fs::File;
use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

// The same numbers on every architecture (system calls added after the 5.1 unification).
const SYS_LANDLOCK_CREATE_RULESET: libc::c_long = 444;
const SYS_LANDLOCK_ADD_RULE: libc::c_long = 445;
const SYS_LANDLOCK_RESTRICT_SELF: libc::c_long = 446;
const LANDLOCK_CREATE_RULESET_VERSION: u32 = 1;
const LANDLOCK_RULE_PATH_BENEATH: libc::c_int = 1;

const EXECUTE: u64 = 1 << 0;
const WRITE_FILE: u64 = 1 << 1;
const READ_FILE: u64 = 1 << 2;
const READ_DIR: u64 = 1 << 3;
const REMOVE_DIR: u64 = 1 << 4;
const REMOVE_FILE: u64 = 1 << 5;
// 6 MAKE_CHAR: never granted.
const MAKE_DIR: u64 = 1 << 7;
const MAKE_REG: u64 = 1 << 8;
// 9 MAKE_SOCK, 10 MAKE_FIFO, 11 MAKE_BLOCK, 12 MAKE_SYM: never granted. A link in the home
// folder could otherwise lead the apps (which follow links) somewhere a script must not see.
#[cfg(test)]
const MAKE_SYM: u64 = 1 << 12;
const REFER: u64 = 1 << 13;
const TRUNCATE: u64 = 1 << 14;
const IOCTL_DEV: u64 = 1 << 15;

/// What a rule on a single file (not a folder) may carry.
const FILE_RIGHTS: u64 = EXECUTE | WRITE_FILE | READ_FILE | TRUNCATE | IOCTL_DEV;

/// The rights each Landlock version knows. Everything known is handled, so refused unless granted.
fn handled(abi: u32) -> u64 {
    match abi {
        0 => 0,
        1 => REFER - 1,
        2 => TRUNCATE - 1,
        3 | 4 => IOCTL_DEV - 1,
        _ => (IOCTL_DEV << 1) - 1,
    }
}

/// The home folder's rights.
const HOME: u64 = WRITE_FILE | READ_FILE | READ_DIR | REMOVE_DIR | REMOVE_FILE | MAKE_DIR | MAKE_REG | REFER | TRUNCATE;
/// System folders: read and run.
const SYSTEM: u64 = EXECUTE | READ_FILE | READ_DIR;

/// Folders an interpreter may need to read, if they exist.
const SYSTEM_DIRS: [&str; 10] =
    ["/usr", "/lib", "/lib64", "/lib32", "/bin", "/sbin", "/etc", "/opt", "/nix/store", "/gnu/store"];

/// The Landlock version this kernel offers; `None` if it has none (not built in, not enabled
/// at boot, or an emulator that does not know the calls).
pub fn abi() -> Option<u32> {
    // SAFETY: the version query reads no memory.
    let v = unsafe {
        libc::syscall(SYS_LANDLOCK_CREATE_RULESET, core::ptr::null::<u8>(), 0usize, LANDLOCK_CREATE_RULESET_VERSION)
    };
    (v > 0).then_some(v as u32)
}

#[repr(C)]
struct RulesetAttr {
    handled_access_fs: u64,
    /// Landlock 4+: TCP rights handled (so refused, none being granted).
    handled_access_net: u64,
}

/// Landlock 4+: binding and connecting TCP sockets.
const NET_BIND_TCP: u64 = 1 << 0;
const NET_CONNECT_TCP: u64 = 1 << 1;

#[repr(C, packed)]
struct PathBeneath {
    allowed_access: u64,
    parent_fd: i32,
}

/// What may be read and run, and the one folder that may also be written.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Grants {
    pub home: PathBuf,
    /// Read and run (folders or single files).
    pub read: Vec<PathBuf>,
    /// Read and write single files (`/dev/null`).
    pub devices: Vec<PathBuf>,
    /// Refuse TCP (binding and connecting) where Landlock can (version 4+); custom apps
    /// (`prisme-external`). Python keeps its sockets.
    pub no_network: bool,
}

/// The grants for a script whose home folder is `home`, run by `interpreter` (its path, if
/// found), with `extra` read-only paths (`PRISME_PYTHON_PATHS`). A read-only path that holds
/// one of `private` is left out, so nothing under `private` is ever granted except the home.
pub fn grants(home: &Path, interpreter: Option<&Path>, extra: &[PathBuf], private: &[PathBuf]) -> Grants {
    let mut read: Vec<PathBuf> = SYSTEM_DIRS.iter().map(PathBuf::from).collect();
    if let Some(i) = interpreter {
        read.push(i.to_path_buf());
        // Its installation (CPython's library sits next to its bin folder).
        if let Some(prefix) = i.parent().and_then(Path::parent) {
            read.push(prefix.to_path_buf());
        }
    }
    read.extend(extra.iter().cloned());
    read.retain(|d| !private.iter().any(|p| p.starts_with(d)));
    read.dedup();
    let devices = ["/dev/null", "/dev/zero", "/dev/random", "/dev/urandom"].iter().map(PathBuf::from).collect();
    Grants { home: home.to_path_buf(), read, devices, no_network: false }
}

fn open_path(p: &Path) -> io::Result<File> {
    std::fs::OpenOptions::new().read(true).custom_flags(libc::O_PATH | libc::O_CLOEXEC).open(p)
}

fn add(ruleset: &OwnedFd, path: &Path, rights: u64, handled: u64) -> io::Result<()> {
    let f = open_path(path)?;
    let mut allowed = rights & handled;
    if !f.metadata()?.is_dir() {
        allowed &= FILE_RIGHTS;
    }
    if allowed == 0 {
        return Ok(());
    }
    let attr = PathBeneath { allowed_access: allowed, parent_fd: f.as_raw_fd() };
    // SAFETY: attr lives for the call; the kernel copies it and checks the descriptor.
    let r = unsafe {
        libc::syscall(
            SYS_LANDLOCK_ADD_RULE,
            ruleset.as_raw_fd(),
            LANDLOCK_RULE_PATH_BENEATH,
            &attr as *const PathBeneath,
            0u32,
        )
    };
    if r != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// A Landlock ruleset for `g`, to apply in the child with [`restrict_self`]. Paths that do not
/// exist are skipped, except the home folder.
pub fn ruleset(g: &Grants) -> io::Result<OwnedFd> {
    let abi = abi().ok_or_else(|| io::Error::from(io::ErrorKind::Unsupported))?;
    let handled = handled(abi);
    let net = g.no_network && abi >= 4;
    let attr = RulesetAttr {
        handled_access_fs: handled,
        handled_access_net: if net { NET_BIND_TCP | NET_CONNECT_TCP } else { 0 },
    };
    // Versions before 4 know only the first field: give them its size.
    let size = if net { core::mem::size_of::<RulesetAttr>() } else { core::mem::size_of::<u64>() };
    // SAFETY: attr lives for the call, and is at least `size` bytes.
    let fd = unsafe { libc::syscall(SYS_LANDLOCK_CREATE_RULESET, &attr as *const RulesetAttr, size, 0u32) };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: a new descriptor nothing else owns (the kernel opens it close-on-exec).
    let ruleset = unsafe { OwnedFd::from_raw_fd(fd as i32) };
    add(&ruleset, &g.home, HOME, handled)?;
    for p in &g.read {
        if p.exists() {
            add(&ruleset, p, SYSTEM, handled)?;
        }
    }
    for p in &g.devices {
        if p.exists() {
            add(&ruleset, p, READ_FILE | WRITE_FILE, handled)?;
        }
    }
    Ok(ruleset)
}

/// In the child, between `fork` and `exec`: no new privileges, (as root) no capabilities, then
/// the ruleset. Only system calls, as `pre_exec` requires.
pub fn restrict_self(ruleset: i32, drop_capabilities: bool) -> io::Result<()> {
    // SAFETY: plain system calls on integers.
    unsafe {
        if libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) != 0 {
            return Err(io::Error::last_os_error());
        }
        if drop_capabilities {
            for cap in 0..64 {
                // A capability this kernel does not know gives EINVAL: nothing to drop.
                libc::prctl(libc::PR_CAPBSET_DROP, cap, 0, 0, 0);
            }
        }
        if libc::syscall(SYS_LANDLOCK_RESTRICT_SELF, ruleset, 0u32) != 0 {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(())
}

/// Is this process root (the image runs `pr1sme` as root)?
pub fn is_root() -> bool {
    // SAFETY: no arguments.
    unsafe { libc::geteuid() == 0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rights_per_version() {
        assert_eq!(handled(1) & REFER, 0, "version 1 has no REFER: renames across folders are refused");
        assert_eq!(handled(1) & MAKE_SYM, MAKE_SYM);
        assert_eq!(handled(2) & REFER, REFER);
        assert_eq!(handled(3) & TRUNCATE, TRUNCATE);
        assert_eq!(handled(6), handled(5));
        assert_eq!(HOME & MAKE_SYM, 0, "no symbolic links");
        assert_eq!(HOME & EXECUTE, 0);
    }

    #[test]
    fn nothing_holding_the_apps_tree_is_granted() {
        let private = [PathBuf::from("/var/lib/pr1sme")];
        let home = Path::new("/var/lib/pr1sme/home/user");
        let g = grants(home, Some(Path::new("/usr/bin/micropython")), &[], &private);
        assert!(g.read.contains(&PathBuf::from("/usr")));
        assert!(g.read.contains(&PathBuf::from("/usr/bin/micropython")));
        // An extra path, or an interpreter's installation, that holds the tree is left out.
        let extra = [PathBuf::from("/var"), PathBuf::from("/srv/py")];
        let g = grants(home, Some(Path::new("/var/lib/py/bin/py")), &extra, &private);
        assert!(!g.read.iter().any(|d| d == Path::new("/var")), "{:?}", g.read);
        assert!(g.read.contains(&PathBuf::from("/var/lib/py")));
        assert!(g.read.contains(&PathBuf::from("/srv/py")));
        // The tree at / (PRISME_ROOT=/): the system folders stay granted, / and /var do not.
        let g = grants(Path::new("/home/user"), Some(Path::new("/micropython")), &[], &[PathBuf::from("/")]);
        assert!(g.read.contains(&PathBuf::from("/etc")));
        assert!(!g.read.iter().any(|d| d == Path::new("/") || d == Path::new("/var")), "{:?}", g.read);
    }
}
