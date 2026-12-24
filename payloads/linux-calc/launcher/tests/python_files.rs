//! Python scripts and the apps share the files on disk, as on the calculator; an exam that hides
//! the files hides them from scripts too. Runs on whichever interpreter is found: CPython in the
//! gauntlet, MicroPython with `tools/micropython/test.sh`.
#![cfg(not(target_arch = "arm"))]

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use prisme_fs::{DiskFs, SharedFs};
use prisme_launcher::{Host, EXAM_STORE};
use prisme_python::process::{Files, Process};
use prisme_python::{Python, Services};
use prisme_sysapps::Editor;
use prisme_ui::System;

fn disk(tag: &str) -> (PathBuf, SharedFs) {
    let dir = std::env::temp_dir().join(format!("prisme-launcher-pyfiles-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let fs: SharedFs = Rc::new(RefCell::new(DiskFs::open_seeded(&dir).unwrap()));
    (dir, fs)
}

fn python(dir: &std::path::Path) -> Process {
    Process::new().with_files(Some(Files::under(dir, &[EXAM_STORE])))
}

fn run(p: &mut Process, sys: &mut System, code: &str) -> (String, Option<String>) {
    let mut cas = prisme_cas::engine();
    let o = p.run(code, &mut Services { cas: &mut *cas, sys });
    (o.text, o.error)
}

#[test]
fn a_script_writes_what_files_and_the_editor_show_and_reads_what_they_wrote() {
    let (dir, fs) = disk("apps");
    let mut sys = System::default();
    let mut p = python(&dir);
    let (_, e) = run(&mut p, &mut sys, "with open('programs/table.txt', 'w') as f:\n    f.write('x,y\\n1,1\\n')");
    assert_eq!(e, None);
    // The Files app lists it, the Editor opens it.
    let files = prisme_sysapps::Files::new(fs.clone());
    assert!(files.names().contains(&"programs".to_string()));
    let mut ed = Editor::new(fs.clone());
    ed.open_path("/home/user/programs/table.txt");
    assert_eq!(ed.text(), "x,y\n1,1", "lines, as the Editor shows them");
    // What an app writes, the script reads.
    fs.borrow_mut().write("/home/user/notes.txt", "edited\n", false).unwrap();
    let (text, e) = run(&mut p, &mut sys, "print(open('/home/user/notes.txt').read(), end='')");
    assert_eq!((text.as_str(), e), ("edited\n", None));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn during_an_exam_that_hides_files_scripts_cannot_read_them() {
    let (dir, fs) = disk("exam");
    fs.borrow_mut().write("/home/user/cheat.txt", "the answers", false).unwrap();
    let mut h = Host::with_fs(System::default(), fs.clone());
    h.sys.exam_cfg.data = prisme_ui::system::ExamData::Hide;
    h.sys.exam = true;
    h.tick();
    assert!(fs.borrow().exists("/var/exam-hidden/cheat.txt"), "hidden in the store");
    let store = dir.join("var/exam-hidden/cheat.txt");
    let attempts = [
        "print(open('/home/user/cheat.txt').read())".to_string(),
        "print(open('/var/exam-hidden/cheat.txt').read())".to_string(),
        "print(open('../../var/exam-hidden/cheat.txt').read())".to_string(),
        format!("print(open({:?}).read())", store.to_str().unwrap()),
        // Round the driver: the original open.
        format!(
            "import sys\ntry:\n    import _io as m\nexcept ImportError:\n    sys.modules.pop('io', None)\n    import io as m\nprint(m.open({:?}).read())",
            store.to_str().unwrap()
        ),
        "import os\nprint(os.listdir('/var/exam-hidden'))".to_string(),
    ];
    let mut p = python(&dir);
    for code in &attempts {
        let (text, error) = run(&mut p, &mut h.sys, code);
        assert!(error.is_some(), "{code} ran: {text}");
        assert!(!text.contains("answers") && !text.contains("cheat"), "{code}: {text}");
    }
    // Work made during the exam is the scripts' to use.
    let (text, e) = run(&mut p, &mut h.sys, "open('a.txt', 'w').write('42')\nprint(open('a.txt').read())");
    assert_eq!((text.as_str(), e), ("42\n", None));
    // And the files come back after it.
    h.sys.exam = false;
    h.tick();
    let mut p = python(&dir);
    let (text, e) = run(&mut p, &mut h.sys, "print(open('cheat.txt').read())\nprint(open('exam/a.txt').read())");
    assert_eq!((text.as_str(), e), ("the answers\n42\n", None));
    let _ = std::fs::remove_dir_all(dir);
}
