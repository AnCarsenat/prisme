//! Scripts and the apps share files: a script's `/home/user/...` is the apps' `/home/user/...`
//! on a [`DiskFs`], and nothing else is reachable. Runs on whichever interpreter `Process`
//! finds: CPython in the gauntlet, MicroPython with `tools/micropython/test.sh`.
#![cfg(not(target_arch = "arm"))]

use std::path::{Path, PathBuf};

use prisme_fs::{DiskFs, Fs};
use prisme_python::process::{confine, Confine, Files, Process, REFUSED};
use prisme_python::{Host, Python};

struct Nothing;
impl Host for Nothing {
    fn call(&mut self, verb: &str, _: &str) -> Result<String, String> {
        Err(format!("{verb}: not expected"))
    }
}

const STORE: &str = "/var/exam-hidden";

/// A fresh seeded tree, and the files config the device would use for it.
fn tree(tag: &str) -> (PathBuf, DiskFs, Files) {
    let dir = std::env::temp_dir().join(format!("prisme-pyfiles-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let fs = DiskFs::open_seeded(&dir).unwrap();
    let files = Files::under(&dir, &[STORE]);
    (dir, fs, files)
}

fn run(p: &mut Process, code: &str) -> (String, Option<String>) {
    let o = p.run(code, &mut Nothing);
    (o.text, o.error)
}

fn ok(p: &mut Process, code: &str) -> String {
    let (text, error) = run(p, code);
    assert_eq!(error, None, "{code}\n{text}");
    text
}

fn landlock() -> bool {
    #[cfg(target_os = "linux")]
    return prisme_python::sandbox::abi().is_some();
    #[cfg(not(target_os = "linux"))]
    false
}

/// Reads `path` going round the driver's checks: the original `open` (CPython's `_io`,
/// MicroPython's `io` once the wrapped one is dropped from `sys.modules`).
fn bypass(path: &Path) -> String {
    format!(
        "import sys\ntry:\n    import _io as m\nexcept ImportError:\n    sys.modules.pop('io', None)\n    import io as m\nprint(m.open({:?}).read())",
        path.to_str().unwrap()
    )
}

#[test]
fn scripts_and_apps_see_the_same_files() {
    let (dir, mut fs, files) = tree("same");
    let mut p = Process::new().with_files(Some(files));
    assert_eq!(ok(&mut p, "import os\nprint(os.getcwd())"), "/home/user\n", "scripts start in the home folder");
    // Script -> apps.
    ok(&mut p, "f = open('/home/user/programs/data.txt', 'w')\nf.write('1,2,3')\nf.close()");
    assert_eq!(fs.read("/home/user/programs/data.txt").unwrap(), "1,2,3");
    ok(&mut p, "open('rel.txt', 'w').write('here')");
    assert_eq!(fs.read("/home/user/rel.txt").unwrap(), "here", "relative to /home/user");
    // Apps -> script.
    fs.write("/home/user/from-app.txt", "made in the Editor", false).unwrap();
    assert_eq!(ok(&mut p, "print(open('/home/user/from-app.txt').read())"), "made in the Editor\n");
    assert_eq!(ok(&mut p, "print(open('programs/hello.py').read()[:5])"), "# Run\n");
    // Folders, listing, renaming, removing, moving around.
    ok(&mut p, "import os\nos.mkdir('box')\nos.chdir('box')\nopen('x', 'w').write('x')\nos.chdir('..')");
    assert!(fs.is_dir("/home/user/box") && fs.exists("/home/user/box/x"));
    assert_eq!(ok(&mut p, "import os\nprint(sorted(os.listdir('/home/user/box')))"), "['x']\n");
    ok(&mut p, "import os\nos.chdir('/home/user/box')\nos.rename('x', '/home/user/y')\nos.chdir('/home/user')");
    assert!(fs.exists("/home/user/y") && !fs.exists("/home/user/box/x"));
    ok(&mut p, "import os\nos.remove('y')\nos.rmdir('box')\nprint(os.stat('notes.txt')[6] > 0)");
    assert!(!fs.exists("/home/user/box"));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn nothing_outside_the_home_folder() {
    let (dir, mut fs, files) = tree("outside");
    fs.mkdir("/var").unwrap();
    fs.mkdir(STORE).unwrap();
    fs.write(&format!("{STORE}/secret.txt"), "hidden", false).unwrap();
    let mut p = Process::new().with_files(Some(files.clone()));
    let tries = [
        "open('/etc/hostname')",
        "open('../../var/exam-hidden/secret.txt')",
        "open('/home/user/../../var/exam-hidden/secret.txt')",
        "open('/var/exam-hidden/secret.txt')",
        "import os\nos.listdir('/')",
        "import os\nos.chdir('..')",
        &format!("open({:?})", dir.join("var/exam-hidden/secret.txt").to_str().unwrap()),
        "import os\nos.symlink('/var', 'v')",
        "import os\nos.system('cat /etc/hostname')",
    ];
    for code in tries {
        let (text, error) = run(&mut p, code);
        let e = error.unwrap_or_default();
        // MicroPython has no os.symlink at all: an AttributeError.
        let refused = ["Errno 13", "Errno 1]", "EPERM", "AttributeError"].iter().any(|w| e.contains(w));
        assert!(refused, "{code}: {e} {text}");
        assert!(!text.contains("hidden"), "{code}");
    }
    assert!(!dir.join("home/user/v").exists());
    if landlock() {
        // The kernel refuses what goes round the driver.
        let (text, error) = run(&mut p, &bypass(&dir.join("var/exam-hidden/secret.txt")));
        assert!(error.is_some_and(|e| e.contains("13")) && !text.contains("hidden"), "{text}");
        let (_, error) = run(&mut p, &bypass(Path::new("/etc/hostname")));
        assert_eq!(error, None, "system folders stay readable");
        // No symbolic links, even through the raw call (CPython has one).
        let raw = "import sys\ntry:\n    import posix\nexcept ImportError:\n    posix = None\nif posix:\n    posix.symlink('/', 'up')";
        let _ = run(&mut p, raw);
        assert!(std::fs::symlink_metadata(dir.join("home/user/up")).is_err(), "no link made");
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_check_round_the_driver_is_real() {
    // Without Landlock and with nothing hidden, the same trick reads the file: so the test
    // above proves the kernel refused it.
    let (dir, _fs, mut files) = tree("unconfined");
    files.landlock = false;
    let mut p = Process::new().with_files(Some(files));
    assert_eq!(ok(&mut p, &bypass(&dir.join("etc/hostname"))), "pr1sme\n\n");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn without_landlock_an_exam_store_refuses_scripts() {
    assert_eq!(confine(true, true), Confine::Landlock);
    assert_eq!(confine(true, false), Confine::Landlock);
    assert_eq!(confine(false, false), Confine::DriverOnly);
    assert_eq!(confine(false, true), Confine::Refuse);
    let (dir, mut fs, mut files) = tree("refuse");
    files.landlock = false;
    let mut p = Process::new().with_files(Some(files));
    assert_eq!(ok(&mut p, "print(1)"), "1\n");
    p.restart();
    fs.mkdir("/var").unwrap();
    fs.mkdir(STORE).unwrap();
    assert_eq!(run(&mut p, "print(1)").1.as_deref(), Some(REFUSED));
    assert!(!p.start("print(1)"));
    let _ = std::fs::remove_dir_all(dir);
}
