//! Exam mode and your files on a disk that fails (ADR-0016): whatever call fails, at the start
//! or the end of an exam, no old file is in the home folder during the exam, and none is lost.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use prisme_fs::{DiskFs, Faulty, Fs, MemFs, SharedFs};
use prisme_launcher::{Host, EXAM_STORE, EXAM_TRASH, HOME};
use prisme_ui::system::ExamData;
use prisme_ui::System;

type Disk = Rc<RefCell<Faulty<MemFs>>>;

/// The user's files before the exam: the seeded ones and a few more, nested.
fn user_files() -> MemFs {
    let mut fs = MemFs::seeded();
    fs.mkdir("/home/user/maths").unwrap();
    fs.mkdir("/home/user/maths/deep").unwrap();
    fs.write("/home/user/maths/cheat.txt", "the answers", false).unwrap();
    fs.write("/home/user/maths/deep/more.txt", "more answers", false).unwrap();
    fs.write("/home/user/programs/solve.py", "print(42)", false).unwrap();
    fs
}

/// Every file under `dir`: (path below `dir`, content).
fn files(fs: &dyn Fs, dir: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for e in fs.list(dir).unwrap_or_default() {
        let p = format!("{dir}/{}", e.name);
        if e.dir {
            out.extend(files(fs, &p).into_iter().map(|(q, c)| (format!("{}/{q}", e.name), c)));
        } else {
            out.push((e.name.clone(), fs.read(&p).unwrap()));
        }
    }
    out.sort();
    out
}

fn originals() -> Vec<(String, String)> {
    files(&user_files(), HOME)
}

fn disk() -> Disk {
    Rc::new(RefCell::new(Faulty::new(user_files())))
}

fn host(d: &Disk, data: ExamData) -> Host {
    let fs: SharedFs = d.clone();
    let mut h = Host::with_fs(System::default(), fs);
    h.sys.exam_cfg.data = data;
    h
}

/// The home folder holds nothing from before: only an empty `programs`.
fn fresh(fs: &dyn Fs) -> bool {
    let names: Vec<_> = fs.list(HOME).unwrap().into_iter().map(|e| e.name).collect();
    names == ["programs"] && fs.list("/home/user/programs").unwrap().is_empty()
}

/// Every original file, with its content, is in the home folder or in the store, at the same
/// place: none lost.
fn none_lost(fs: &dyn Fs, why: &str) {
    let (home, store) = (files(fs, HOME), files(fs, EXAM_STORE));
    for f in originals() {
        assert!(home.contains(&f) || store.contains(&f), "{f:?} lost ({why})\nhome {home:?}\nstore {store:?}");
    }
}

/// Changing calls a clean run of `steps` makes, to inject a failure at each of them.
fn calls(data: ExamData, steps: impl Fn(&mut Host)) -> usize {
    let d = disk();
    let mut h = host(&d, data);
    let before = d.borrow().calls;
    steps(&mut h);
    let n = d.borrow().calls - before;
    n
}

fn start(h: &mut Host) {
    h.sys.exam = true;
    h.tick();
}

fn end(h: &mut Host) {
    h.sys.exam = false;
    h.tick();
}

#[test]
fn hide_fails_closed_at_every_step_of_the_start() {
    for rename in [true, false] {
        let n = calls(ExamData::Hide, |h| {
            h.sys.exam = true;
            h.tick();
        });
        for budget in 0..=n + 1 {
            let why = format!("rename {rename}, fails after {budget}");
            let d = disk();
            let mut h = host(&d, ExamData::Hide);
            (d.borrow_mut().rename, d.borrow_mut().budget) = (rename, Some(budget));
            start(&mut h);
            {
                let fs = d.borrow();
                none_lost(&*fs, &why);
                if h.sys.exam {
                    assert!(fresh(&*fs), "old files in the exam's home ({why}): {:?}", files(&*fs, HOME));
                    assert_eq!(files(&*fs, EXAM_STORE), originals(), "{why}");
                    assert_eq!(h.sys.exam_note, None);
                } else {
                    let note = h.sys.exam_note.clone().unwrap_or_default();
                    assert!(note.starts_with("Exam mode not started"), "{why}: {note}");
                }
            }
            // The disk works again: the exam's work goes to ~/exam, your files come back (a
            // refused start may have left some in the store: back at the next start).
            d.borrow_mut().budget = None;
            let was = h.sys.exam;
            if was {
                d.borrow_mut().write("/home/user/answer.txt", "42", false).unwrap();
                end(&mut h);
            } else {
                let _ = host(&d, ExamData::Hide);
            }
            let fs = d.borrow();
            let home = files(&*fs, HOME);
            for f in originals() {
                assert!(home.contains(&f), "{f:?} not back ({why}): {home:?}");
            }
            assert!(!fs.exists(EXAM_STORE), "{why}");
            if was {
                assert_eq!(fs.read("/home/user/exam/answer.txt").unwrap(), "42", "{why}");
            }
            assert_eq!(home.len(), originals().len() + was as usize, "nothing twice ({why}): {home:?}");
        }
    }
}

#[test]
fn a_file_that_cannot_be_removed_keeps_the_exam_from_starting() {
    // Another disk (copy, then remove the originals); one original will not go.
    let d = disk();
    let mut h = host(&d, ExamData::Hide);
    d.borrow_mut().rename = false;
    d.borrow_mut().stuck.push("/home/user/maths/cheat.txt".into());
    start(&mut h);
    assert!(!h.sys.exam, "a home with an old file in it is no exam home");
    assert!(h.sys.exam_note.as_deref().unwrap().contains("could not be hidden"));
    let fs = d.borrow();
    assert_eq!(files(&*fs, HOME), originals(), "all back, none twice");
    assert!(!fs.exists(EXAM_STORE));
    assert!(h.take_log().iter().any(|l| l.starts_with("exam: Exam mode not started")), "logged");
}

#[test]
fn a_failing_restore_keeps_the_store_and_says_so() {
    for rename in [true, false] {
        let n = calls(ExamData::Hide, |h| {
            start(h);
            end(h);
        });
        for budget in 0..=n + 1 {
            let why = format!("rename {rename}, fails after {budget}");
            let d = disk();
            let mut h = host(&d, ExamData::Hide);
            d.borrow_mut().rename = rename;
            start(&mut h);
            assert!(h.sys.exam);
            d.borrow_mut().write("/home/user/answer.txt", "42", false).unwrap();
            d.borrow_mut().budget = Some(budget);
            end(&mut h);
            assert!(!h.sys.exam, "the exam ends anyway ({why})");
            {
                let fs = d.borrow();
                let all: Vec<_> = files(&*fs, HOME).into_iter().chain(files(&*fs, EXAM_STORE)).collect();
                for f in originals() {
                    let in_store_exam = (format!("exam/{}", f.0), f.1.clone());
                    assert!(all.contains(&f) || all.contains(&in_store_exam), "{f:?} lost ({why}): {all:?}");
                }
                assert!(all.iter().any(|(_, c)| c == "42"), "exam work lost ({why}): {all:?}");
                if fs.exists(EXAM_STORE) {
                    let note = h.sys.exam_note.clone().unwrap_or_default();
                    assert!(note.contains(EXAM_STORE), "store kept, but not said ({why})");
                }
            }
            // The next start puts everything back.
            d.borrow_mut().budget = None;
            let h = host(&d, ExamData::Hide);
            let fs = d.borrow();
            let home = files(&*fs, HOME);
            for f in originals() {
                assert!(home.contains(&f), "{f:?} not back after a restart ({why}): {home:?}");
            }
            assert!(home.iter().any(|(_, c)| c == "42"), "{why}");
            assert!(!fs.exists(EXAM_STORE), "{why}");
            assert_eq!(h.sys.exam_note, None, "{why}");
        }
    }
}

#[test]
fn erase_fails_closed_at_every_step() {
    for rename in [true, false] {
        let n = calls(ExamData::Erase, start);
        for budget in 0..=n + 1 {
            let why = format!("rename {rename}, fails after {budget}");
            let d = disk();
            let mut h = host(&d, ExamData::Erase);
            (d.borrow_mut().rename, d.borrow_mut().budget) = (rename, Some(budget));
            start(&mut h);
            if h.sys.exam {
                assert!(fresh(&*d.borrow()), "old files in the exam's home ({why})");
            } else {
                assert!(h.sys.exam_note.as_deref().unwrap().starts_with("Exam mode not started"), "{why}");
            }
            d.borrow_mut().budget = None;
            if h.sys.exam {
                end(&mut h);
            } else {
                let _ = host(&d, ExamData::Erase);
            }
            let fs = d.borrow();
            assert!(!fs.exists(EXAM_TRASH), "the rest is deleted at the end, or the next start ({why})");
        }
    }
}

#[test]
fn erased_files_that_will_not_go_wait_out_of_reach() {
    let d = disk();
    let mut h = host(&d, ExamData::Erase);
    d.borrow_mut().stuck.push(format!("{EXAM_TRASH}/maths/cheat.txt"));
    start(&mut h);
    assert!(h.sys.exam, "the home folder is fresh: the exam starts");
    assert!(fresh(&*d.borrow()));
    assert!(h.sys.exam_note.as_deref().unwrap().contains(EXAM_TRASH));
    assert!(prisme_launcher::EXAM_STORES.contains(&EXAM_TRASH), "out of scripts' reach");
    end(&mut h);
    assert!(d.borrow().exists(EXAM_TRASH), "still stuck");
    d.borrow_mut().stuck.clear();
    let _ = host(&d, ExamData::Erase);
    assert!(!d.borrow().exists(EXAM_TRASH), "gone at the next start");
}

#[test]
fn a_store_from_an_earlier_exam_comes_back_and_earlier_work_stays() {
    let d = disk();
    let mut h = host(&d, ExamData::Hide);
    start(&mut h);
    d.borrow_mut().write("/home/user/answer.txt", "first", false).unwrap();
    end(&mut h);
    // A second exam: its work goes beside the first one's, not over it.
    start(&mut h);
    d.borrow_mut().write("/home/user/answer.txt", "second", false).unwrap();
    end(&mut h);
    let fs = d.borrow();
    assert_eq!(fs.read("/home/user/exam/answer.txt").unwrap(), "first");
    assert_eq!(fs.read("/home/user/exam-2/answer.txt").unwrap(), "second");
    drop(fs);
    // A restart during an exam (exam mode ends): the store is put back.
    let mut h = host(&d, ExamData::Hide);
    start(&mut h);
    drop(h);
    let h = host(&d, ExamData::Hide);
    assert!(!h.sys.exam && !d.borrow().exists(EXAM_STORE));
    let home = files(&*d.borrow(), HOME);
    for f in originals() {
        assert!(home.contains(&f), "{f:?}");
    }
    // A store left by a failed restore, and a home with new files: merged, nothing replaced.
    d.borrow_mut().inner.rename(HOME, EXAM_STORE).unwrap();
    d.borrow_mut().mkdir(HOME).unwrap();
    d.borrow_mut().write("/home/user/notes.txt", "new notes", false).unwrap();
    let mut h = host(&d, ExamData::Hide);
    let fs = d.borrow();
    assert_eq!(fs.read("/home/user/notes.txt").unwrap(), "new notes");
    assert!(fs.read("/home/user/notes-2.txt").unwrap().starts_with("Welcome"));
    assert!(!fs.exists(EXAM_STORE));
    drop(fs);
    start(&mut h);
    assert!(h.sys.exam && fresh(&*d.borrow()));
}

// ---- on a real disk ----

fn temp(tag: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!("prisme-exam-files-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&p);
    p
}

fn real_files(dir: &Path) -> Vec<String> {
    let mut out: Vec<String> = std::fs::read_dir(dir)
        .map(|r| r.filter_map(|e| e.ok()).map(|e| e.file_name().to_string_lossy().into_owned()).collect())
        .unwrap_or_default();
    out.sort();
    out
}

#[test]
fn on_disk_hide_is_one_rename_and_the_interpreters_home_is_empty() {
    use std::os::unix::fs::MetadataExt;
    let dir = temp("rename");
    let d = Rc::new(RefCell::new(DiskFs::open_seeded(&dir).unwrap()));
    std::fs::write(dir.join("home/user/data.bin"), [0u8, 0xff, 0xfe, 7]).unwrap();
    std::fs::write(dir.join("home/user/cheat.txt"), "the answers").unwrap();
    let inode = std::fs::metadata(dir.join("home/user")).unwrap().ino();
    let fs: SharedFs = d.clone();
    let mut h = Host::with_fs(System::default(), fs);
    h.sys.exam_cfg.data = ExamData::Hide;
    start(&mut h);
    assert!(h.sys.exam);
    let store = dir.join("var/exam-hidden");
    assert_eq!(std::fs::metadata(&store).unwrap().ino(), inode, "moved by rename, not copied");
    assert_eq!(std::fs::read(store.join("data.bin")).unwrap(), [0u8, 0xff, 0xfe, 7]);
    // The folder a script starts in, and the only one it reaches: nothing old.
    assert_eq!(real_files(&dir.join("home/user")), ["programs"]);
    assert!(real_files(&dir.join("home/user/programs")).is_empty());
    std::fs::write(dir.join("home/user/answer.txt"), "42").unwrap();
    end(&mut h);
    assert_eq!(std::fs::metadata(dir.join("home/user")).unwrap().ino(), inode, "back by rename");
    assert_eq!(std::fs::read(dir.join("home/user/data.bin")).unwrap(), [0u8, 0xff, 0xfe, 7], "bytes kept");
    assert_eq!(std::fs::read_to_string(dir.join("home/user/exam/answer.txt")).unwrap(), "42");
    assert!(!store.exists() && !dir.join("var/exam-erased").exists());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn on_disk_a_failing_copy_route_never_starts_the_exam_with_old_files() {
    // Another disk, failing at each step: the interpreter's folder is fresh or exam is off.
    let n = {
        let dir = temp("count");
        let d = Rc::new(RefCell::new(Faulty::new(DiskFs::open_seeded(&dir).unwrap())));
        d.borrow_mut().rename = false;
        let fs: SharedFs = d.clone();
        let mut h = Host::with_fs(System::default(), fs);
        h.sys.exam_cfg.data = ExamData::Hide;
        let before = d.borrow().calls;
        start(&mut h);
        let n = d.borrow().calls - before;
        let _ = std::fs::remove_dir_all(dir);
        n
    };
    for budget in 0..=n {
        let dir = temp(&format!("copy-{budget}"));
        let d = Rc::new(RefCell::new(Faulty::new(DiskFs::open_seeded(&dir).unwrap())));
        std::fs::write(dir.join("home/user/data.bin"), [1u8, 0xff]).unwrap();
        (d.borrow_mut().rename, d.borrow_mut().budget) = (false, Some(budget));
        let fs: SharedFs = d.clone();
        let mut h = Host::with_fs(System::default(), fs);
        h.sys.exam_cfg.data = ExamData::Hide;
        start(&mut h);
        if h.sys.exam {
            assert_eq!(real_files(&dir.join("home/user")), ["programs"], "fails after {budget}");
        }
        d.borrow_mut().budget = None;
        if h.sys.exam {
            end(&mut h);
        } else {
            let fs: SharedFs = d.clone();
            let _ = Host::with_fs(System::default(), fs);
        }
        assert_eq!(std::fs::read(dir.join("home/user/data.bin")).unwrap(), [1u8, 0xff], "fails after {budget}");
        assert!(std::fs::read_to_string(dir.join("home/user/notes.txt")).unwrap().starts_with("Welcome"));
        assert!(!dir.join("var/exam-hidden").exists());
        let _ = std::fs::remove_dir_all(dir);
    }
}
