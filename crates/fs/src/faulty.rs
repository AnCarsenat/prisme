//! [`Faulty`]: a filesystem that fails on purpose, for tests (feature `faults`). It wraps
//! another [`Fs`] and makes changing calls fail after a number of them, or for given paths, so
//! callers can be tested against a disk that gives up part-way (full, failing, a file that
//! cannot be removed).

use alloc::string::String;
use alloc::vec::Vec;

use crate::{DirEntry, Fs, FsError};

/// Wraps `inner`; reads always pass through.
#[derive(Clone, Debug)]
pub struct Faulty<F> {
    pub inner: F,
    /// Changing calls (write, mkdir, remove of one entry, rename, copy_file) that still
    /// succeed; every one after fails with `error`. `None`: no limit.
    pub budget: Option<usize>,
    /// Removing these paths always fails with `error` (a file the disk will not let go).
    pub stuck: Vec<String>,
    /// `false`: [`Fs::rename`] says [`FsError::CrossDevice`], as across two disks.
    pub rename: bool,
    pub error: FsError,
    /// Changing calls made so far (successful or not).
    pub calls: usize,
}

impl<F: Fs> Faulty<F> {
    /// No faults yet: set `budget`, `stuck` or `rename`.
    pub fn new(inner: F) -> Self {
        Faulty { inner, budget: None, stuck: Vec::new(), rename: true, error: FsError::Io, calls: 0 }
    }

    fn spend(&mut self) -> Result<(), FsError> {
        self.calls += 1;
        match &mut self.budget {
            Some(0) => Err(self.error),
            Some(n) => {
                *n -= 1;
                Ok(())
            }
            None => Ok(()),
        }
    }
}

impl<F: Fs> Fs for Faulty<F> {
    fn is_dir(&self, path: &str) -> bool {
        self.inner.is_dir(path)
    }

    fn exists(&self, path: &str) -> bool {
        self.inner.exists(path)
    }

    fn list(&self, path: &str) -> Result<Vec<DirEntry>, FsError> {
        self.inner.list(path)
    }

    fn read(&self, path: &str) -> Result<String, FsError> {
        self.inner.read(path)
    }

    fn write(&mut self, path: &str, data: &str, append: bool) -> Result<(), FsError> {
        self.spend()?;
        self.inner.write(path, data, append)
    }

    fn mkdir(&mut self, path: &str) -> Result<(), FsError> {
        self.spend()?;
        self.inner.mkdir(path)
    }

    /// Entry by entry, as `rm -r` and `remove_dir_all` do, so it can stop half-way.
    fn remove(&mut self, path: &str, recursive: bool) -> Result<(), FsError> {
        if recursive && self.inner.is_dir(path) {
            let mut first = Ok(());
            for e in self.inner.list(path)? {
                let r = self.remove(&alloc::format!("{path}/{}", e.name), true);
                if first.is_ok() {
                    first = r;
                }
            }
            first?;
        }
        self.spend()?;
        if self.stuck.iter().any(|s| s == path) {
            return Err(self.error);
        }
        self.inner.remove(path, false)
    }

    fn rename(&mut self, from: &str, to: &str) -> Result<(), FsError> {
        if !self.rename {
            return Err(FsError::CrossDevice);
        }
        self.spend()?;
        self.inner.rename(from, to)
    }

    fn copy_file(&mut self, from: &str, to: &str) -> Result<(), FsError> {
        self.spend()?;
        self.inner.copy_file(from, to)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{move_tree, MemFs};

    fn files(fs: &dyn Fs, dir: &str) -> Vec<String> {
        let mut out = Vec::new();
        for e in fs.list(dir).unwrap_or_default() {
            let p = alloc::format!("{dir}/{}", e.name);
            if e.dir {
                out.extend(files(fs, &p));
            } else {
                out.push(p);
            }
        }
        out
    }

    #[test]
    fn fails_after_its_budget() {
        let mut fs = Faulty::new(MemFs::seeded());
        fs.budget = Some(1);
        fs.write("/tmp/a", "x", false).unwrap();
        assert_eq!(fs.write("/tmp/b", "x", false), Err(FsError::Io));
        assert_eq!(fs.calls, 2);
        assert!(fs.exists("/tmp/a") && !fs.exists("/tmp/b"));
    }

    #[test]
    fn a_recursive_remove_can_stop_half_way() {
        let mut fs = Faulty::new(MemFs::seeded());
        fs.stuck.push("/home/user/notes.txt".into());
        assert_eq!(fs.remove("/home/user", true), Err(FsError::Io));
        assert_eq!(files(&fs, "/home/user"), ["/home/user/notes.txt"], "the rest went");
    }

    /// Whatever call fails, a move loses nothing: every file is at one end or the other.
    #[test]
    fn move_tree_never_loses_a_file() {
        let all = files(&MemFs::seeded(), "/home/user");
        for rename in [true, false] {
            for budget in 0..12 {
                let mut fs = Faulty::new(MemFs::seeded());
                fs.inner.mkdir("/var").unwrap();
                (fs.rename, fs.budget) = (rename, Some(budget));
                let r = move_tree(&mut fs, "/home/user", "/var/kept");
                for f in &all {
                    let moved = alloc::format!("/var/kept{}", &f["/home/user".len()..]);
                    assert!(fs.exists(f) || fs.exists(&moved), "{f} lost ({rename}, {budget}, {r:?})");
                }
                if r.is_ok() {
                    assert!(!fs.exists("/home/user"));
                }
            }
        }
    }
}
