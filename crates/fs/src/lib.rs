//! The filesystem Pr1sme apps share (Shell, Files). A trait with two backends: [`MemFs`] keeps
//! files in memory (simulator and tests); `DiskFs` (feature `std`) keeps them on the device's
//! disk, under a root directory.
//!
//! Apps hold a [`SharedFs`]: one filesystem for the whole session, so a file made in the Shell
//! shows up in Files and survives leaving the app.
//!
//! Paths given to a [`Fs`] are absolute and normalised (`/home/user/notes.txt`); apps resolve
//! `~`, `.`, `..` and relative paths before calling it.

#![no_std]

extern crate alloc;
#[cfg(feature = "std")]
extern crate std;

#[cfg(feature = "std")]
mod disk;
#[cfg(feature = "std")]
pub use disk::DiskFs;
#[cfg(any(test, feature = "faults"))]
mod faulty;
#[cfg(any(test, feature = "faults"))]
pub use faulty::Faulty;

use alloc::collections::BTreeMap;
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::RefCell;

/// Why a filesystem call failed, worded like the Linux tools' messages.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FsError {
    NotFound,
    NotADirectory,
    IsADirectory,
    Exists,
    NotEmpty,
    /// The disk refused (read-only, not ours). Only from a disk backend.
    PermissionDenied,
    /// Any other disk failure. Only from a disk backend.
    Io,
    /// [`Fs::rename`] cannot move this in one step (another disk, or a backend without it);
    /// nothing was changed. [`move_tree`] copies instead.
    CrossDevice,
}

impl core::fmt::Display for FsError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(match self {
            FsError::NotFound => "No such file or directory",
            FsError::NotADirectory => "Not a directory",
            FsError::IsADirectory => "Is a directory",
            FsError::Exists => "File exists",
            FsError::NotEmpty => "Directory not empty",
            FsError::PermissionDenied => "Permission denied",
            FsError::Io => "Input/output error",
            FsError::CrossDevice => "Invalid cross-device link",
        })
    }
}

/// A directory listing entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DirEntry {
    pub name: String,
    pub dir: bool,
    pub size: usize,
}

/// One filesystem shared by every app of a session.
pub type SharedFs = Rc<RefCell<dyn Fs>>;

/// A fresh shared filesystem with the starting tree.
pub fn shared() -> SharedFs {
    Rc::new(RefCell::new(MemFs::seeded()))
}

pub trait Fs {
    fn is_dir(&self, path: &str) -> bool;
    fn exists(&self, path: &str) -> bool;
    fn list(&self, path: &str) -> Result<Vec<DirEntry>, FsError>;
    fn read(&self, path: &str) -> Result<String, FsError>;
    /// Create or replace (`append = false`) or extend (`append = true`) a file.
    fn write(&mut self, path: &str, data: &str, append: bool) -> Result<(), FsError>;
    fn mkdir(&mut self, path: &str) -> Result<(), FsError>;
    /// Remove a file, or a directory (`recursive` for a non-empty one).
    fn remove(&mut self, path: &str, recursive: bool) -> Result<(), FsError>;

    /// Move a file or a whole tree from `from` to `to` (which must not exist, in an existing
    /// folder) in one step: all or nothing. [`FsError::CrossDevice`] (the default) when the
    /// backend cannot, with nothing changed.
    fn rename(&mut self, from: &str, to: &str) -> Result<(), FsError> {
        let _ = (from, to);
        Err(FsError::CrossDevice)
    }

    /// Copy one file to `to` (created or replaced), its bytes unchanged where the backend can.
    fn copy_file(&mut self, from: &str, to: &str) -> Result<(), FsError> {
        let data = self.read(from)?;
        self.write(to, &data, false)
    }
}

/// Deeper than this, a copy gives up: a link loop, not a real tree.
const MAX_DEPTH: usize = 64;

/// Move a file or a whole tree from `from` to `to` (which must not exist), on any [`Fs`].
///
/// In one step when the backend can ([`Fs::rename`]: all or nothing). Otherwise (another disk)
/// the tree is copied, the copy checked against the original (names, kinds, sizes), and only
/// then the original removed. Nothing is ever lost: on an error either nothing moved (a partial
/// copy is removed again), or the copy is whole and some of the original could not be removed
/// and is still at `from`.
pub fn move_tree(fs: &mut dyn Fs, from: &str, to: &str) -> Result<(), FsError> {
    if !fs.exists(from) {
        return Err(FsError::NotFound);
    }
    if fs.exists(to) {
        return Err(FsError::Exists);
    }
    match fs.rename(from, to) {
        Err(FsError::CrossDevice) => {}
        done => return done,
    }
    let copied =
        copy_tree(fs, from, to, 0).and_then(|()| if same_tree(fs, from, to, 0)? { Ok(()) } else { Err(FsError::Io) });
    if let Err(e) = copied {
        // The original is whole: drop the partial copy (if that fails too, it is only a copy).
        let _ = fs.remove(to, true);
        return Err(e);
    }
    fs.remove(from, true)
}

fn copy_tree(fs: &mut dyn Fs, from: &str, to: &str, depth: usize) -> Result<(), FsError> {
    if depth > MAX_DEPTH {
        return Err(FsError::Io);
    }
    if fs.is_dir(from) {
        fs.mkdir(to)?;
        for e in fs.list(from)? {
            copy_tree(fs, &alloc::format!("{from}/{}", e.name), &alloc::format!("{to}/{}", e.name), depth + 1)?;
        }
        Ok(())
    } else {
        fs.copy_file(from, to)
    }
}

/// Do two trees hold the same names, kinds and file sizes?
fn same_tree(fs: &dyn Fs, a: &str, b: &str, depth: usize) -> Result<bool, FsError> {
    if depth > MAX_DEPTH {
        return Err(FsError::Io);
    }
    if fs.is_dir(a) != fs.is_dir(b) {
        return Ok(false);
    }
    let (la, lb) = (fs.list(a)?, fs.list(b)?);
    if !fs.is_dir(a) {
        return Ok(la == lb.into_iter().map(|e| DirEntry { name: name(a).into(), ..e }).collect::<Vec<_>>());
    }
    if la != lb {
        return Ok(false);
    }
    for e in la.iter().filter(|e| e.dir) {
        if !same_tree(fs, &alloc::format!("{a}/{}", e.name), &alloc::format!("{b}/{}", e.name), depth + 1)? {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Lay down the starting tree on an empty filesystem: `/etc` (hostname, os-release), the home
/// folder `/home/user` with `programs/hello.py` and `notes.txt`, and `/tmp`. Existing entries
/// are left alone.
pub fn seed(fs: &mut dyn Fs) {
    for d in ["/etc", "/home", "/home/user", "/home/user/programs", "/tmp"] {
        let _ = fs.mkdir(d);
    }
    let files = [
        ("/etc/hostname", "pr1sme\n"),
        ("/etc/os-release", "NAME=Pr1sme\nID=prisme\nVERSION=0.1.0\n"),
        (
            "/home/user/programs/hello.py",
            "# Run me from the Python app: run, then Enter.\nfor n in range(1, 6):\n    print(n, n**2, round(sqrt(n), 4))\n",
        ),
        ("/home/user/notes.txt", "Welcome to Pr1sme.\nThis is your home folder.\n"),
    ];
    for (path, data) in files {
        if !fs.exists(path) {
            let _ = fs.write(path, data, false);
        }
    }
}

/// Parent directory of a normalised absolute path ("/" for top-level entries).
pub fn parent(path: &str) -> &str {
    match path.rfind('/') {
        Some(0) | None => "/",
        Some(i) => &path[..i],
    }
}

/// Last component of a path.
pub fn name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Node {
    Dir,
    File(String),
}

/// Files kept in memory.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MemFs {
    nodes: BTreeMap<String, Node>,
}

impl Default for MemFs {
    fn default() -> Self {
        let mut nodes = BTreeMap::new();
        nodes.insert("/".into(), Node::Dir);
        Self { nodes }
    }
}

impl MemFs {
    pub fn new() -> Self {
        Self::default()
    }

    /// A small starting tree: a home folder, /etc and /tmp (see [`seed`]).
    pub fn seeded() -> Self {
        let mut fs = Self::new();
        seed(&mut fs);
        fs
    }

    fn children<'a>(&'a self, dir: &'a str) -> impl Iterator<Item = (&'a String, &'a Node)> + 'a {
        self.nodes.iter().filter(move |(p, _)| p.as_str() != "/" && parent(p) == dir)
    }
}

impl Fs for MemFs {
    fn is_dir(&self, path: &str) -> bool {
        matches!(self.nodes.get(path), Some(Node::Dir))
    }

    fn exists(&self, path: &str) -> bool {
        self.nodes.contains_key(path)
    }

    fn list(&self, path: &str) -> Result<Vec<DirEntry>, FsError> {
        match self.nodes.get(path) {
            None => Err(FsError::NotFound),
            Some(Node::File(data)) => {
                Ok(alloc::vec![DirEntry { name: name(path).into(), dir: false, size: data.len() }])
            }
            Some(Node::Dir) => Ok(self
                .children(path)
                .map(|(p, n)| DirEntry {
                    name: name(p).into(),
                    dir: *n == Node::Dir,
                    size: match n {
                        Node::File(d) => d.len(),
                        Node::Dir => 0,
                    },
                })
                .collect()),
        }
    }

    fn read(&self, path: &str) -> Result<String, FsError> {
        match self.nodes.get(path) {
            None => Err(FsError::NotFound),
            Some(Node::Dir) => Err(FsError::IsADirectory),
            Some(Node::File(d)) => Ok(d.clone()),
        }
    }

    fn write(&mut self, path: &str, data: &str, append: bool) -> Result<(), FsError> {
        if !self.is_dir(parent(path)) {
            return Err(if self.exists(parent(path)) { FsError::NotADirectory } else { FsError::NotFound });
        }
        match self.nodes.get_mut(path) {
            Some(Node::Dir) => Err(FsError::IsADirectory),
            Some(Node::File(d)) if append => {
                d.push_str(data);
                Ok(())
            }
            _ => {
                self.nodes.insert(path.into(), Node::File(data.into()));
                Ok(())
            }
        }
    }

    fn mkdir(&mut self, path: &str) -> Result<(), FsError> {
        if self.exists(path) {
            return Err(FsError::Exists);
        }
        if !self.is_dir(parent(path)) {
            return Err(FsError::NotFound);
        }
        self.nodes.insert(path.into(), Node::Dir);
        Ok(())
    }

    fn rename(&mut self, from: &str, to: &str) -> Result<(), FsError> {
        if !self.exists(from) {
            return Err(FsError::NotFound);
        }
        if self.exists(to) {
            return Err(FsError::Exists);
        }
        if !self.is_dir(parent(to)) {
            return Err(FsError::NotFound);
        }
        let prefix = alloc::format!("{from}/");
        if from == "/" || to.starts_with(&prefix) {
            return Err(FsError::Io); // into itself, as Linux refuses it
        }
        let moved: Vec<String> =
            self.nodes.keys().filter(|p| p.as_str() == from || p.starts_with(&prefix)).cloned().collect();
        for p in moved {
            if let Some(node) = self.nodes.remove(&p) {
                self.nodes.insert(alloc::format!("{to}{}", &p[from.len()..]), node);
            }
        }
        Ok(())
    }

    fn remove(&mut self, path: &str, recursive: bool) -> Result<(), FsError> {
        match self.nodes.get(path) {
            None => Err(FsError::NotFound),
            Some(Node::File(_)) => {
                self.nodes.remove(path);
                Ok(())
            }
            Some(Node::Dir) => {
                if path == "/" {
                    return Err(FsError::NotEmpty);
                }
                let prefix = alloc::format!("{path}/");
                let inside: Vec<String> = self.nodes.keys().filter(|p| p.starts_with(&prefix)).cloned().collect();
                if !inside.is_empty() && !recursive {
                    return Err(FsError::NotEmpty);
                }
                for p in inside {
                    self.nodes.remove(&p);
                }
                self.nodes.remove(path);
                Ok(())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_and_dirs() {
        let mut fs = MemFs::seeded();
        assert!(fs.is_dir("/home/user"));
        assert_eq!(fs.read("/etc/hostname").unwrap(), "pr1sme\n");
        fs.write("/tmp/a", "x", false).unwrap();
        fs.write("/tmp/a", "y", true).unwrap();
        assert_eq!(fs.read("/tmp/a").unwrap(), "xy");
        assert_eq!(fs.write("/nope/a", "x", false), Err(FsError::NotFound));
        assert_eq!(fs.mkdir("/tmp"), Err(FsError::Exists));
        assert_eq!(fs.read("/tmp"), Err(FsError::IsADirectory));
        let names: Vec<String> = fs.list("/").unwrap().into_iter().map(|e| e.name).collect();
        assert_eq!(names, ["etc", "home", "tmp"]);
    }

    #[test]
    fn remove_needs_recursive_for_full_dirs() {
        let mut fs = MemFs::seeded();
        assert_eq!(fs.remove("/home", false), Err(FsError::NotEmpty));
        fs.remove("/home", true).unwrap();
        assert!(!fs.exists("/home/user/notes.txt"));
        assert_eq!(fs.remove("/", true), Err(FsError::NotEmpty), "never remove the root");
    }

    #[test]
    fn rename_moves_a_tree_in_one_step() {
        let mut fs = MemFs::seeded();
        fs.mkdir("/var").unwrap();
        fs.rename("/home/user", "/var/kept").unwrap();
        assert!(!fs.exists("/home/user") && !fs.exists("/home/user/notes.txt"));
        assert!(fs.read("/var/kept/notes.txt").unwrap().starts_with("Welcome"));
        assert!(fs.exists("/var/kept/programs/hello.py"));
        assert_eq!(fs.rename("/var/kept", "/etc"), Err(FsError::Exists));
        assert_eq!(fs.rename("/var/kept", "/no/where"), Err(FsError::NotFound));
        assert_eq!(fs.rename("/var/kept", "/var/kept/in"), Err(FsError::Io));
        assert_eq!(fs.rename("/missing", "/x"), Err(FsError::NotFound));
        move_tree(&mut fs, "/var/kept", "/home/user").unwrap();
        assert_eq!(fs, MemFs::seeded().with_var());
    }

    impl MemFs {
        fn with_var(mut self) -> Self {
            self.mkdir("/var").unwrap();
            self
        }
    }

    /// A backend without `rename` (another disk): `move_tree` copies, checks, then removes.
    struct NoRename(MemFs);
    impl Fs for NoRename {
        fn is_dir(&self, p: &str) -> bool {
            self.0.is_dir(p)
        }
        fn exists(&self, p: &str) -> bool {
            self.0.exists(p)
        }
        fn list(&self, p: &str) -> Result<Vec<DirEntry>, FsError> {
            self.0.list(p)
        }
        fn read(&self, p: &str) -> Result<String, FsError> {
            self.0.read(p)
        }
        fn write(&mut self, p: &str, d: &str, a: bool) -> Result<(), FsError> {
            self.0.write(p, d, a)
        }
        fn mkdir(&mut self, p: &str) -> Result<(), FsError> {
            self.0.mkdir(p)
        }
        fn remove(&mut self, p: &str, r: bool) -> Result<(), FsError> {
            self.0.remove(p, r)
        }
    }

    #[test]
    fn move_tree_copies_when_rename_cannot() {
        let mut fs = NoRename(MemFs::seeded().with_var());
        assert_eq!(fs.rename("/home/user", "/var/kept"), Err(FsError::CrossDevice));
        move_tree(&mut fs, "/home/user", "/var/kept").unwrap();
        assert!(!fs.exists("/home/user"));
        assert!(fs.read("/var/kept/notes.txt").unwrap().starts_with("Welcome"));
        assert_eq!(move_tree(&mut fs, "/var/kept", "/etc"), Err(FsError::Exists), "never over something");
        assert!(fs.exists("/var/kept/notes.txt"));
        move_tree(&mut fs, "/var/kept", "/home/user").unwrap();
        assert_eq!(fs.0, MemFs::seeded().with_var());
    }

    #[test]
    fn path_helpers() {
        assert_eq!(parent("/home/user"), "/home");
        assert_eq!(parent("/etc"), "/");
        assert_eq!(name("/home/user/notes.txt"), "notes.txt");
    }
}
