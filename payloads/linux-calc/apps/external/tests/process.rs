//! Custom apps for real (Linux): a fake app (a Python script behind a shell script) is started
//! confined, draws through the protocol, gets keys, and cannot reach what Landlock refuses.
//! Without Landlock (qemu-arm user mode may not pass its calls) an app must refuse to start.

#![cfg(target_os = "linux")]

use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use prisme_external::{manifest, process, set_root, ExternalApp, Installed};
use prisme_hal::{Event, Framebuffer, Key};
use prisme_ui::{App, AppAction, System};

/// One test at a time: the root and the environment are global.
static LOCK: Mutex<()> = Mutex::new(());

const FAKE: &str = r#"
import os, sys, socket
secret, port, code = sys.argv[1], int(sys.argv[2]), int(sys.argv[3])
r = []
def tryit(name, f):
    try:
        f(); r.append(name + "=ok")
    except Exception:
        r.append(name + "=no")
tryit("read-bundle", lambda: open("../manifest").read())
tryit("write-data", lambda: open("saved.txt", "w").write("x"))
tryit("write-bundle", lambda: open("../evil.txt", "w").write("x"))
tryit("read-home", lambda: open(secret).read())
tryit("read-etc", lambda: open("/etc/hostname").read())
tryit("connect", lambda: socket.create_connection(("127.0.0.1", port), timeout=2))
open("report.txt", "w").write(" ".join(r))
out, inp = sys.stdout.buffer, sys.stdin.buffer
def msg(kind, data):
    out.write(b"PD" + kind + b"\0" + len(data).to_bytes(4, "little") + data); out.flush()
pal = bytearray(768); pal[3:6] = b"\xff\xff\xff"
msg(b"P", bytes(pal))
keys = []
for n in range(3):
    msg(b"F", bytes([n % 2]) * 64000)
    while True:
        m = inp.read(2)
        if len(m) < 2:
            sys.exit(5)
        if m[0] == 3:
            break
        keys.append("%d:%d" % (m[0], m[1]))
# Then wait for Enter (HP key 30) going down, and end.
while "1:30" not in keys:
    m = inp.read(2)
    if len(m) < 2:
        sys.exit(5)
    keys.append("%d:%d" % (m[0], m[1]))
open("keys.txt", "w").write(" ".join(keys))
if code == 99:
    out.write(b"garbage!"); out.flush(); sys.stdin.read()
print("fake app: bye", file=sys.stderr)
sys.exit(code)
"#;

struct Tmp(PathBuf);
impl Drop for Tmp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn tmp(tag: &str) -> Tmp {
    let d = std::env::temp_dir().join(format!("prisme-external-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    Tmp(std::fs::canonicalize(&d).unwrap())
}

/// A bundle folder with the fake app, run with `args`.
fn bundle(dir: &Path, args: &str) {
    use std::os::unix::fs::PermissionsExt;
    std::fs::create_dir_all(dir).unwrap();
    std::fs::write(dir.join("manifest"), format!("format=1\nname=Fake\nexec=run\nargs={args}\nhelp=fake\n")).unwrap();
    std::fs::write(dir.join("fake.py"), FAKE).unwrap();
    std::fs::write(dir.join("run"), "#!/bin/sh\nexec python3 -I ../fake.py \"$@\"\n").unwrap();
    std::fs::set_permissions(dir.join("run"), std::fs::Permissions::from_mode(0o755)).unwrap();
}

fn installed(dir: &Path) -> Installed {
    let m = manifest::parse(&std::fs::read_to_string(dir.join("manifest")).unwrap()).unwrap();
    Installed { folder: dir.file_name().unwrap().to_str().unwrap().into(), manifest: m }
}

fn setup() {
    // What the fake app's interpreter needs to read and run (never set on the calculator).
    std::env::set_var(process::EXTRA_PATHS, "/usr:/bin:/lib:/lib64");
}

/// Tick `app` until `until` says so or 20 s pass; returns the last action.
fn run(app: &mut ExternalApp, sys: &mut System, mut until: impl FnMut(&ExternalApp, AppAction) -> bool) -> AppAction {
    let start = Instant::now();
    loop {
        sys.millis = Some(start.elapsed().as_millis() as u64);
        let a = app.tick(sys);
        if until(app, a) {
            return a;
        }
        assert!(start.elapsed() < Duration::from_secs(20), "timed out; error {:?}", app.error());
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn landlock() -> bool {
    prisme_python::sandbox::abi().is_some()
}

#[test]
fn an_app_runs_confined_draws_and_gets_keys() {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    setup();
    let root = tmp("run");
    let home = root.0.join("home/user");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::write(home.join("notes.txt"), "private").unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let dir = home.join("apps/fake");
    bundle(&dir, &format!("{} {port} 0", home.join("notes.txt").display()));
    set_root(Some(root.0.clone()));
    let mut app = ExternalApp::new(installed(&dir));
    let mut sys = System::default();
    if !landlock() {
        run(&mut app, &mut sys, |a, _| a.error().is_some());
        assert!(app.error().unwrap().contains("Landlock"), "{:?}", app.error());
        eprintln!("no Landlock here: the app was refused, as it must be");
        return;
    }
    run(&mut app, &mut sys, |a, _| a.frames() >= 1);
    assert!(app.running());
    let mut fb = Framebuffer::new();
    app.draw(&mut fb, &sys);
    // The first frame is all index 0 (black); its help line is drawn below it.
    assert_eq!(fb.pixels()[14 * 320 + 5], 0);
    // A key while it waits; then the rest of its frames, then Enter ends it with status 0.
    app.handle(Event::Key { key: Key::Left, pressed: true }, &mut sys);
    app.handle(Event::Key { key: Key::Left, pressed: false }, &mut sys);
    run(&mut app, &mut sys, |a, _| a.frames() >= 3);
    app.draw(&mut fb, &sys);
    assert_eq!(fb.pixels()[14 * 320 + 5], 0, "frame 3 is index 0 again");
    app.handle(Event::Key { key: Key::Enter, pressed: true }, &mut sys);
    let a = run(&mut app, &mut sys, |_, a| a != AppAction::None && a != AppAction::Redraw);
    assert_eq!(a, AppAction::Exit, "status 0: back to the launcher; error {:?}", app.error());
    assert!(!app.running());
    let data = dir.join("data");
    let report = std::fs::read_to_string(data.join("report.txt")).unwrap();
    assert!(report.contains("read-bundle=ok"), "{report}");
    assert!(report.contains("write-data=ok"), "{report}");
    assert!(report.contains("write-bundle=no"), "the bundle is read-only: {report}");
    assert!(report.contains("read-home=no"), "the rest of the home folder is out of reach: {report}");
    assert!(report.contains("read-etc=no"), "so is the system: {report}");
    if prisme_python::sandbox::abi().unwrap() >= 4 {
        assert!(report.contains("connect=no"), "no TCP: {report}");
    }
    assert!(!dir.join("evil.txt").exists());
    let keys = std::fs::read_to_string(data.join("keys.txt")).unwrap();
    assert!(keys.starts_with("1:7 2:7"), "Left down and up (HP key 7): {keys}");
    assert!(keys.ends_with("1:30"), "{keys}");
    // Opened again: a new process.
    run(&mut app, &mut sys, |a, _| a.frames() >= 1);
    assert!(app.running());
    app.quit();
    assert!(!app.running());
    set_root(None);
}

#[test]
fn an_app_that_fails_or_breaks_the_protocol_is_ended() {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    setup();
    if !landlock() {
        return; // covered by the first test
    }
    let root = tmp("fail");
    let home = root.0.join("home/user");
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    set_root(Some(root.0.clone()));
    for (code, want) in [(3, "status 3: fake app: bye"), (99, "protocol")] {
        let dir = home.join(format!("apps/fake{code}"));
        bundle(&dir, &format!("/nothing {port} {code}"));
        let mut app = ExternalApp::new(installed(&dir));
        let mut sys = System::default();
        run(&mut app, &mut sys, |a, _| a.frames() >= 3);
        app.handle(Event::Key { key: Key::Enter, pressed: true }, &mut sys);
        let a = run(&mut app, &mut sys, |a, _| a.error().is_some());
        assert_eq!(a, AppAction::Redraw);
        assert!(app.error().unwrap().contains(want), "{:?}", app.error());
        assert!(!app.running());
        assert_eq!(app.softkeys(&sys)[5], "back");
        assert_eq!(app.handle(Event::Key { key: Key::Esc, pressed: true }, &mut sys), AppAction::Exit);
    }
    // No program: refused with why.
    let dir = home.join("apps/empty");
    std::fs::create_dir_all(&dir).unwrap();
    let m = manifest::parse("format=1\nname=Empty\nexec=missing\n").unwrap();
    let mut app = ExternalApp::new(Installed { folder: "empty".into(), manifest: m });
    let mut sys = System::default();
    run(&mut app, &mut sys, |a, _| a.error().is_some());
    assert!(app.error().unwrap().contains("missing"));
    set_root(None);
}

#[test]
fn without_files_on_disk_apps_do_not_run() {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    set_root(None);
    let m = manifest::parse("format=1\nname=X\nexec=run\n").unwrap();
    let mut app = ExternalApp::new(Installed { folder: "x".into(), manifest: m });
    let mut sys = System::default();
    app.tick(&mut sys);
    assert!(app.error().unwrap().contains("disk"));
}

#[test]
fn install_copies_keeps_data_and_refuses_during_exams() {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let t = tmp("install");
    let src = t.0.join("src/fake.p1app");
    bundle(&src, "1 2 3");
    let root = t.0.join("root");
    std::fs::create_dir_all(root.join("home/user")).unwrap();
    let dest = process::install(&root, &src, &["/var/exam-hidden"]).unwrap();
    assert_eq!(dest, root.join("home/user/apps/fake"));
    assert!(dest.join("manifest").is_file());
    {
        use std::os::unix::fs::PermissionsExt;
        assert_ne!(std::fs::metadata(dest.join("run")).unwrap().permissions().mode() & 0o111, 0, "still a program");
    }
    // Same file system: linked, not copied (no room for two copies in the calculator's RAM).
    {
        use std::os::unix::fs::MetadataExt;
        assert_eq!(
            std::fs::metadata(dest.join("fake.py")).unwrap().ino(),
            std::fs::metadata(src.join("fake.py")).unwrap().ino()
        );
    }
    // Saved games survive a reinstall.
    std::fs::create_dir_all(dest.join("data")).unwrap();
    std::fs::write(dest.join("data/save"), "kept").unwrap();
    std::fs::remove_file(src.join("fake.py")).unwrap();
    std::fs::write(src.join("fake.py"), "# new version").unwrap();
    process::install(&root, &src, &["/var/exam-hidden"]).unwrap();
    assert_eq!(std::fs::read_to_string(dest.join("data/save")).unwrap(), "kept");
    assert_eq!(std::fs::read_to_string(dest.join("fake.py")).unwrap(), "# new version");
    assert!(!root.join("home/user/apps/.fake.installing").exists());
    // An exam keeps files aside: nothing is installed.
    std::fs::create_dir_all(root.join("var/exam-hidden")).unwrap();
    let e = process::install(&root, &src, &["/var/exam-hidden"]).unwrap_err();
    assert!(e.contains("exam"), "{e}");
    std::fs::remove_dir_all(root.join("var/exam-hidden")).unwrap();
    // Links, bad names, bad manifests: refused.
    std::os::unix::fs::symlink("/etc/passwd", src.join("link")).unwrap();
    assert!(process::install(&root, &src, &[]).unwrap_err().contains("link"));
    std::fs::remove_file(src.join("link")).unwrap();
    let bad = t.0.join("src/Bad Name.p1app");
    bundle(&bad, "");
    assert!(process::install(&root, &bad, &[]).is_err());
    let nomanifest = t.0.join("src/none.p1app");
    std::fs::create_dir_all(&nomanifest).unwrap();
    assert!(process::install(&root, &nomanifest, &[]).unwrap_err().contains("manifest"));
}
