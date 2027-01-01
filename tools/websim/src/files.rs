//! The apps' files in the browser: a [`MemFs`] that notes when it changes, saved by the page
//! (in `localStorage`) as one text snapshot of the whole tree and read back at the next visit.
//!
//! Snapshot format, version 1, UTF-8:
//!
//! ```text
//! PR1SME-FS 1
//! D /etc
//! F /etc/hostname 7
//! pr1sme
//! ```
//!
//! A `D path` line per folder, parents first; an `F path length` line per file, then exactly
//! `length` bytes of content and a newline. Paths have no newline (the apps' paths never do).

use std::cell::Cell;
use std::rc::Rc;

use prisme_fs::{DirEntry, Fs, FsError, MemFs};

const MAGIC: &str = "PR1SME-FS 1";

/// A [`MemFs`] that sets `changed` on every change.
pub struct WebFs {
    inner: MemFs,
    changed: Rc<Cell<bool>>,
}

impl WebFs {
    pub fn new(inner: MemFs, changed: Rc<Cell<bool>>) -> Self {
        Self { inner, changed }
    }

    fn mark<T>(&self, r: Result<T, FsError>) -> Result<T, FsError> {
        if r.is_ok() {
            self.changed.set(true);
        }
        r
    }
}

impl Fs for WebFs {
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
        let r = self.inner.write(path, data, append);
        self.mark(r)
    }
    fn mkdir(&mut self, path: &str) -> Result<(), FsError> {
        let r = self.inner.mkdir(path);
        self.mark(r)
    }
    fn remove(&mut self, path: &str, recursive: bool) -> Result<(), FsError> {
        let r = self.inner.remove(path, recursive);
        self.mark(r)
    }
    fn rename(&mut self, from: &str, to: &str) -> Result<(), FsError> {
        let r = self.inner.rename(from, to);
        self.mark(r)
    }
    fn copy_file(&mut self, from: &str, to: &str) -> Result<(), FsError> {
        let r = self.inner.copy_file(from, to);
        self.mark(r)
    }
}

/// The whole tree under `/`, as text.
pub fn snapshot(fs: &dyn Fs) -> String {
    let mut out = String::from(MAGIC);
    out.push('\n');
    let mut dirs = vec![String::from("/")];
    while let Some(dir) = dirs.pop() {
        let Ok(mut entries) = fs.list(&dir) else { continue };
        entries.sort_by(|a, b| a.name.cmp(&b.name));
        // Folders after their parent: depth-first, each pushed once it is written.
        for e in entries.iter().rev() {
            let path = if dir == "/" { format!("/{}", e.name) } else { format!("{dir}/{}", e.name) };
            if e.dir {
                dirs.push(path);
            }
        }
        for e in &entries {
            let path = if dir == "/" { format!("/{}", e.name) } else { format!("{dir}/{}", e.name) };
            if e.dir {
                out.push_str(&format!("D {path}\n"));
            } else if let Ok(data) = fs.read(&path) {
                out.push_str(&format!("F {path} {}\n", data.len()));
                out.push_str(&data);
                out.push('\n');
            }
        }
    }
    out
}

/// Why a snapshot could not be read back.
#[derive(Debug, PartialEq, Eq)]
pub struct BadSnapshot(pub String);

/// A filesystem from a [`snapshot`]. All or nothing: any damage and nothing is read.
pub fn restore(text: &str) -> Result<MemFs, BadSnapshot> {
    let bad = |why: &str| BadSnapshot(why.into());
    let rest =
        text.strip_prefix(MAGIC).and_then(|r| r.strip_prefix('\n')).ok_or_else(|| bad("not a Pr1sme file list"))?;
    let mut fs = MemFs::new();
    let mut rest = rest;
    while !rest.is_empty() {
        let end = rest.find('\n').ok_or_else(|| bad("a line without its end"))?;
        let line = &rest[..end];
        rest = &rest[end + 1..];
        if let Some(path) = line.strip_prefix("D ") {
            fs.mkdir(path).map_err(|e| BadSnapshot(format!("folder {path}: {e}")))?;
        } else if let Some(f) = line.strip_prefix("F ") {
            let (path, len) = f.rsplit_once(' ').ok_or_else(|| bad("a file without its length"))?;
            let len: usize = len.parse().map_err(|_| bad("a file length that is not a number"))?;
            let data = rest.get(..len).ok_or_else(|| BadSnapshot(format!("file {path}: cut short")))?;
            rest = rest[len..].strip_prefix('\n').ok_or_else(|| BadSnapshot(format!("file {path}: wrong length")))?;
            fs.write(path, data, false).map_err(|e| BadSnapshot(format!("file {path}: {e}")))?;
        } else {
            return Err(bad("a line that is neither a folder nor a file"));
        }
    }
    Ok(fs)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let mut fs = MemFs::seeded();
        fs.mkdir("/home/user/a b").unwrap();
        fs.write("/home/user/a b/x.txt", "two\nlines\n\nand é, ∑, 🙂", false).unwrap();
        fs.write("/home/user/empty", "", false).unwrap();
        fs.write("/home/user/F x 3", "F /y 99\nD /z\n", false).unwrap();
        let text = snapshot(&fs);
        let back = restore(&text).unwrap();
        assert_eq!(back, fs);
        assert_eq!(snapshot(&back), text, "stable");
    }

    #[test]
    fn damage_reads_nothing() {
        let mut fs = MemFs::seeded();
        fs.write("/home/user/n.txt", "hello", false).unwrap();
        let text = snapshot(&fs);
        assert!(restore("").is_err());
        assert!(restore("something else\n").is_err());
        assert!(restore(&text[..text.len() - 3]).is_err(), "cut short");
        assert!(restore(&text.replace("F /home/user/n.txt 5", "F /home/user/n.txt 4")).is_err());
        assert!(restore(&text.replace("F /home/user/n.txt 5", "F /home/user/n.txt x")).is_err());
        assert!(restore(&format!("{MAGIC}\nD /no/parent\n")).is_err());
        assert!(restore(&format!("{MAGIC}\nX /what\n")).is_err());
        assert_eq!(restore(&format!("{MAGIC}\n")).unwrap(), MemFs::new());
    }

    #[test]
    fn changes_are_noted() {
        let changed = Rc::new(Cell::new(false));
        let mut fs = WebFs::new(MemFs::seeded(), changed.clone());
        let _ = fs.read("/etc/hostname");
        let _ = fs.list("/");
        assert!(!changed.get(), "reading changes nothing");
        assert!(fs.write("/no/such", "x", false).is_err());
        assert!(!changed.get(), "a failed write changes nothing");
        fs.write("/home/user/n", "x", false).unwrap();
        assert!(changed.replace(false));
        fs.rename("/home/user/n", "/home/user/m").unwrap();
        assert!(changed.replace(false));
        fs.copy_file("/home/user/m", "/home/user/o").unwrap();
        assert!(changed.replace(false));
        fs.remove("/home/user/m", false).unwrap();
        assert!(changed.replace(false));
        fs.mkdir("/home/user/d").unwrap();
        assert!(changed.replace(false));
    }
}
