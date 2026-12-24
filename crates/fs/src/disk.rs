//! [`DiskFs`]: the apps' filesystem on a real disk, under a root directory.
//!
//! App paths are mapped below the root: with root `/var/lib/pr1sme`, the app path
//! `/home/user/programs/hello.py` is the file `/var/lib/pr1sme/home/user/programs/hello.py`.
//! A root of `/` maps paths one to one. Paths with `.` or `..` components are refused
//! (apps normalise them first), so nothing outside the root is reachable through a path.
//! Symbolic links are followed, as the Linux tools do, only while they stay inside the root: a
//! link (or a folder on the way) that leads outside is refused, and left out of listings.

use alloc::string::String;
use alloc::vec::Vec;
use std::fs;
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};

use crate::{name, parent, DirEntry, Fs, FsError};

/// Files on disk, below `root`.
#[derive(Clone, Debug)]
pub struct DiskFs {
    root: PathBuf,
    /// `root` with its links resolved, to compare where links lead.
    canonical: PathBuf,
}

/// `EXDEV` (Linux and the BSDs): a rename across filesystems.
const EXDEV: i32 = 18;

fn io(e: std::io::Error) -> FsError {
    if e.raw_os_error() == Some(EXDEV) {
        return FsError::CrossDevice;
    }
    match e.kind() {
        ErrorKind::NotFound => FsError::NotFound,
        ErrorKind::AlreadyExists => FsError::Exists,
        ErrorKind::PermissionDenied => FsError::PermissionDenied,
        _ => FsError::Io,
    }
}

impl DiskFs {
    /// A filesystem rooted at `root`, which is created if missing. Nothing is seeded: see
    /// [`DiskFs::open_seeded`].
    pub fn open(root: impl Into<PathBuf>) -> std::io::Result<Self> {
        let root = root.into();
        fs::create_dir_all(&root)?;
        let canonical = fs::canonicalize(&root)?;
        Ok(Self { root, canonical })
    }

    /// [`DiskFs::open`], then lay down the starting tree ([`crate::seed`]) if the home folder
    /// is missing (first boot). User files are never overwritten.
    pub fn open_seeded(root: impl Into<PathBuf>) -> std::io::Result<Self> {
        let mut fs = Self::open(root)?;
        if !fs.is_dir("/home/user") {
            crate::seed(&mut fs);
        }
        Ok(fs)
    }

    /// The directory app paths live under.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The disk path for an app path, `None` for a relative path or one with `.`/`..`.
    pub fn real(&self, path: &str) -> Option<PathBuf> {
        let rest = path.strip_prefix('/')?;
        let mut p = self.root.clone();
        for c in rest.split('/').filter(|c| !c.is_empty()) {
            if c == "." || c == ".." {
                return None;
            }
            p.push(c);
        }
        Some(p)
    }

    /// Does `real` lead inside the root, links resolved? A path that does not exist leads where
    /// its folder does; a dangling link leads nowhere.
    fn inside(&self, real: &Path, follow_last: bool) -> bool {
        let at = if follow_last && fs::symlink_metadata(real).is_ok() {
            fs::canonicalize(real)
        } else {
            match real.parent() {
                Some(dir) if real != self.root => fs::canonicalize(dir),
                _ => return true,
            }
        };
        match at {
            Ok(p) => p.starts_with(&self.canonical),
            // A folder on the way is missing: the call fails with NotFound anyway.
            Err(e) => e.kind() == ErrorKind::NotFound && fs::symlink_metadata(real).is_err(),
        }
    }

    /// [`DiskFs::real`], refused if a link leads outside the root (`follow_last`: the last
    /// part too, for calls that follow it).
    fn checked(&self, path: &str, follow_last: bool) -> Result<PathBuf, FsError> {
        let real = self.real(path).ok_or(FsError::NotFound)?;
        if !self.inside(&real, follow_last) {
            return Err(FsError::PermissionDenied);
        }
        Ok(real)
    }

    fn meta(&self, path: &str) -> Result<fs::Metadata, FsError> {
        fs::metadata(self.checked(path, true)?).map_err(io)
    }
}

impl Fs for DiskFs {
    fn is_dir(&self, path: &str) -> bool {
        self.meta(path).is_ok_and(|m| m.is_dir())
    }

    fn exists(&self, path: &str) -> bool {
        self.meta(path).is_ok()
    }

    fn list(&self, path: &str) -> Result<Vec<DirEntry>, FsError> {
        let m = self.meta(path)?;
        if !m.is_dir() {
            return Ok(alloc::vec![DirEntry { name: name(path).into(), dir: false, size: m.len() as usize }]);
        }
        let real = self.checked(path, true)?;
        let mut out = Vec::new();
        for e in fs::read_dir(real).map_err(io)? {
            let e = e.map_err(io)?;
            // Follow links, as `ls` shows a link to a folder as a folder; not out of the root.
            if !self.inside(&e.path(), true) {
                continue;
            }
            let Ok(m) = fs::metadata(e.path()) else { continue };
            let Ok(name) = e.file_name().into_string() else { continue };
            out.push(DirEntry { name, dir: m.is_dir(), size: if m.is_dir() { 0 } else { m.len() as usize } });
        }
        out.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(out)
    }

    fn read(&self, path: &str) -> Result<String, FsError> {
        if self.meta(path)?.is_dir() {
            return Err(FsError::IsADirectory);
        }
        let bytes = fs::read(self.checked(path, true)?).map_err(io)?;
        Ok(String::from_utf8(bytes).unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned()))
    }

    fn write(&mut self, path: &str, data: &str, append: bool) -> Result<(), FsError> {
        let dir = parent(path);
        if !self.is_dir(dir) {
            return Err(if self.exists(dir) { FsError::NotADirectory } else { FsError::NotFound });
        }
        if self.is_dir(path) {
            return Err(FsError::IsADirectory);
        }
        let real = self.checked(path, true)?;
        let mut f =
            fs::OpenOptions::new().create(true).write(true).append(append).truncate(!append).open(real).map_err(io)?;
        f.write_all(data.as_bytes()).map_err(io)
    }

    fn mkdir(&mut self, path: &str) -> Result<(), FsError> {
        if self.exists(path) {
            return Err(FsError::Exists);
        }
        if !self.is_dir(parent(path)) {
            return Err(FsError::NotFound);
        }
        fs::create_dir(self.checked(path, false)?).map_err(io)
    }

    fn remove(&mut self, path: &str, recursive: bool) -> Result<(), FsError> {
        let real = self.checked(path, false)?;
        // Not following links: removing a link removes the link, not what it points to.
        let m = fs::symlink_metadata(&real).map_err(io)?;
        if !m.is_dir() {
            return fs::remove_file(real).map_err(io);
        }
        if real == self.root {
            return Err(FsError::NotEmpty);
        }
        let empty = fs::read_dir(&real).map_err(io)?.next().is_none();
        if !empty && !recursive {
            return Err(FsError::NotEmpty);
        }
        let done = if empty { fs::remove_dir(real) } else { fs::remove_dir_all(real) };
        done.map_err(io)
    }

    /// One `rename(2)`: all or nothing. Links are moved as links, not followed.
    fn rename(&mut self, from: &str, to: &str) -> Result<(), FsError> {
        let (src, dst) = (self.checked(from, false)?, self.checked(to, false)?);
        fs::symlink_metadata(&src).map_err(io)?;
        if src == self.root {
            return Err(FsError::PermissionDenied);
        }
        // rename(2) silently replaces a file or an empty folder: never over something.
        if fs::symlink_metadata(&dst).is_ok() {
            return Err(FsError::Exists);
        }
        if !self.is_dir(parent(to)) {
            return Err(FsError::NotFound);
        }
        fs::rename(src, dst).map_err(io)
    }

    /// Byte for byte (`read` turns invalid UTF-8 into U+FFFD).
    fn copy_file(&mut self, from: &str, to: &str) -> Result<(), FsError> {
        if self.meta(from)?.is_dir() {
            return Err(FsError::IsADirectory);
        }
        if !self.is_dir(parent(to)) {
            return Err(FsError::NotFound);
        }
        if self.is_dir(to) {
            return Err(FsError::IsADirectory);
        }
        fs::copy(self.checked(from, true)?, self.checked(to, true)?).map(|_| ()).map_err(io)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{move_tree, MemFs};
    use alloc::format;

    /// A fresh, empty directory for one test.
    fn temp(tag: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("prisme-diskfs-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&p);
        p
    }

    #[test]
    fn behaves_like_memfs() {
        let dir = temp("like");
        let mut d = DiskFs::open_seeded(&dir).unwrap();
        let mut m = MemFs::seeded();
        let both: [&mut dyn Fs; 2] = [&mut d, &mut m];
        let mut outcomes = Vec::new();
        for fs in both {
            let mut o = Vec::new();
            o.push(format!("{:?}", fs.list("/").map(|v| v.into_iter().map(|e| e.name).collect::<Vec<_>>())));
            o.push(format!("{:?}", fs.list("/home/user")));
            o.push(format!("{:?}", fs.read("/home/user/notes.txt")));
            o.push(format!("{:?}", fs.write("/tmp/a", "x", false)));
            o.push(format!("{:?}", fs.write("/tmp/a", "y", true)));
            o.push(format!("{:?}", fs.read("/tmp/a")));
            o.push(format!("{:?}", fs.write("/tmp/a", "z", false)));
            o.push(format!("{:?}", fs.read("/tmp/a")));
            o.push(format!("{:?}", fs.write("/nope/a", "x", false)));
            o.push(format!("{:?}", fs.write("/tmp/a/b", "x", false)));
            o.push(format!("{:?}", fs.write("/tmp", "x", false)));
            o.push(format!("{:?}", fs.mkdir("/tmp")));
            o.push(format!("{:?}", fs.mkdir("/x/y")));
            o.push(format!("{:?}", fs.read("/tmp")));
            o.push(format!("{:?}", fs.read("/missing")));
            o.push(format!("{:?}", fs.list("/tmp/a")));
            o.push(format!("{:?}", fs.remove("/home", false)));
            o.push(format!("{:?}", fs.remove("/", true)));
            o.push(format!("{:?}", move_tree(fs, "/home/user/programs", "/tmp/p")));
            o.push(format!("{:?}", fs.list("/tmp/p")));
            o.push(format!("{:?}", fs.exists("/home/user/programs")));
            o.push(format!("{:?}", fs.remove("/home", true)));
            o.push(format!("{:?}", fs.exists("/home/user/notes.txt")));
            o.push(format!("{:?}", fs.remove("/missing", true)));
            outcomes.push(o);
        }
        assert_eq!(outcomes[0], outcomes[1]);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn paths_stay_under_the_root() {
        let dir = temp("root");
        let mut d = DiskFs::open(&dir).unwrap();
        assert_eq!(d.real("/home/user/a"), Some(dir.join("home/user/a")));
        assert_eq!(d.real("/"), Some(dir.clone()));
        assert_eq!(d.real("/../etc/passwd"), None);
        assert_eq!(d.real("/a/./b"), None);
        assert_eq!(d.real("relative"), None);
        assert_eq!(d.read("/../x"), Err(FsError::NotFound));
        assert_eq!(d.write("/../escape", "x", false), Err(FsError::NotFound));
        assert!(!dir.parent().unwrap().join("escape").exists());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn links_out_of_the_root_are_refused() {
        use std::os::unix::fs::symlink;
        let dir = temp("links");
        let outside = temp("links-outside");
        fs::create_dir_all(&outside).unwrap();
        fs::write(outside.join("secret"), "out").unwrap();
        let mut d = DiskFs::open_seeded(&dir).unwrap();
        let home = dir.join("home/user");
        symlink(&outside, home.join("out")).unwrap();
        symlink(outside.join("secret"), home.join("out-file")).unwrap();
        symlink(outside.join("new"), home.join("dangling")).unwrap();
        symlink(dir.join("etc"), home.join("etc")).unwrap();
        symlink("notes.txt", home.join("notes-link")).unwrap();
        // Out of the root: not followed, not listed.
        assert_eq!(d.read("/home/user/out/secret"), Err(FsError::PermissionDenied));
        assert_eq!(d.read("/home/user/out-file"), Err(FsError::PermissionDenied));
        assert_eq!(d.list("/home/user/out"), Err(FsError::PermissionDenied));
        assert!(!d.exists("/home/user/out") && !d.is_dir("/home/user/out"));
        assert_eq!(d.write("/home/user/out-file", "x", false), Err(FsError::PermissionDenied));
        assert_eq!(d.write("/home/user/out/new", "x", false), Err(FsError::NotFound));
        assert_eq!(d.write("/home/user/dangling", "x", false), Err(FsError::PermissionDenied));
        assert_eq!(d.mkdir("/home/user/out/d"), Err(FsError::NotFound));
        assert_eq!(d.remove("/home/user/out/secret", false), Err(FsError::PermissionDenied));
        assert!(!outside.join("new").exists() && !outside.join("d").exists());
        assert_eq!(fs::read_to_string(outside.join("secret")).unwrap(), "out");
        let names: Vec<_> = d.list("/home/user").unwrap().into_iter().map(|e| e.name).collect();
        assert!(!names.iter().any(|n| n == "out" || n == "out-file" || n == "dangling"), "{names:?}");
        // Inside the root: followed, as before.
        assert!(names.contains(&"etc".into()) && names.contains(&"notes-link".into()));
        assert_eq!(d.read("/home/user/etc/hostname").unwrap(), "pr1sme\n");
        assert!(d.read("/home/user/notes-link").unwrap().starts_with("Welcome"));
        // Removing a link removes the link only.
        d.remove("/home/user/out", true).unwrap();
        assert!(outside.join("secret").exists());
        let _ = fs::remove_dir_all(dir);
        let _ = fs::remove_dir_all(outside);
    }

    #[test]
    fn seeding_keeps_user_files() {
        let dir = temp("seed");
        let mut d = DiskFs::open_seeded(&dir).unwrap();
        d.write("/home/user/notes.txt", "mine", false).unwrap();
        d.remove("/home/user/programs/hello.py", false).unwrap();
        let d = DiskFs::open_seeded(&dir).unwrap();
        assert_eq!(d.read("/home/user/notes.txt").unwrap(), "mine");
        assert!(!d.exists("/home/user/programs/hello.py"), "a deleted example stays deleted");
        assert_eq!(fs::read_to_string(dir.join("etc/hostname")).unwrap(), "pr1sme\n");
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn rename_is_one_step_and_never_replaces() {
        use std::os::unix::fs::symlink;
        let dir = temp("rename");
        let outside = temp("rename-outside");
        fs::create_dir_all(&outside).unwrap();
        let mut d = DiskFs::open_seeded(&dir).unwrap();
        fs::write(dir.join("home/user/bin"), [0u8, 0xff, 1]).unwrap();
        symlink("notes.txt", dir.join("home/user/link")).unwrap();
        d.mkdir("/var").unwrap();
        d.rename("/home/user", "/var/kept").unwrap();
        assert!(!dir.join("home/user").exists());
        assert_eq!(fs::read(dir.join("var/kept/bin")).unwrap(), [0u8, 0xff, 1], "bytes kept");
        assert!(fs::symlink_metadata(dir.join("var/kept/link")).unwrap().file_type().is_symlink());
        d.mkdir("/home/user").unwrap();
        assert_eq!(d.rename("/var/kept", "/home/user"), Err(FsError::Exists), "not even an empty folder");
        d.write("/tmp/f", "x", false).unwrap();
        assert_eq!(d.rename("/var/kept/notes.txt", "/tmp/f"), Err(FsError::Exists));
        assert_eq!(d.rename("/var/kept", "/no/where"), Err(FsError::NotFound));
        assert_eq!(d.rename("/missing", "/tmp/m"), Err(FsError::NotFound));
        assert_eq!(d.rename("/", "/tmp/root"), Err(FsError::PermissionDenied));
        assert_eq!(d.rename("/var/kept", "/var/kept/in"), Err(FsError::Io));
        assert_eq!(d.rename("/../x", "/tmp/x"), Err(FsError::NotFound));
        // Not out of the root through a link.
        symlink(&outside, dir.join("out")).unwrap();
        assert_eq!(d.rename("/tmp/f", "/out/f"), Err(FsError::PermissionDenied));
        assert!(!outside.join("f").exists());
        d.remove("/home/user", false).unwrap();
        move_tree(&mut d, "/var/kept", "/home/user").unwrap();
        assert_eq!(fs::read(dir.join("home/user/bin")).unwrap(), [0u8, 0xff, 1]);
        let _ = fs::remove_dir_all(dir);
        let _ = fs::remove_dir_all(outside);
    }

    #[test]
    fn copy_file_keeps_the_bytes() {
        let dir = temp("copy");
        let mut d = DiskFs::open_seeded(&dir).unwrap();
        fs::write(dir.join("tmp/bin"), [b'a', 0xff, b'b']).unwrap();
        d.copy_file("/tmp/bin", "/home/user/bin").unwrap();
        assert_eq!(fs::read(dir.join("home/user/bin")).unwrap(), [b'a', 0xff, b'b']);
        assert_eq!(d.copy_file("/tmp", "/home/user/t"), Err(FsError::IsADirectory));
        assert_eq!(d.copy_file("/tmp/bin", "/no/where"), Err(FsError::NotFound));
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn invalid_utf8_is_read_lossily() {
        let dir = temp("utf8");
        let d = DiskFs::open(&dir).unwrap();
        fs::write(dir.join("bin"), [b'a', 0xff, b'b']).unwrap();
        assert_eq!(d.read("/bin").unwrap(), "a\u{fffd}b");
        let _ = fs::remove_dir_all(dir);
    }
}
