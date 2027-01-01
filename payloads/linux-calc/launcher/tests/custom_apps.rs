//! Custom apps (`/home/user/apps/NAME`, `prisme_external`) on the home screen, and exam mode:
//! their files are hidden or erased with the home folder, so during an exam none is listed,
//! none opens, and one running when the exam starts is ended. Fail closed: if the home folder
//! cannot be emptied, the exam does not start and the app stays as it was.

use std::cell::RefCell;
use std::rc::Rc;

use prisme_fs::{Faulty, Fs, MemFs, SharedFs};
use prisme_hal::headless::{read_png_rgb, write_png};
use prisme_hal::{Battery, Clock, Event, Framebuffer, Key};
use prisme_launcher::{AppId, Host, EXAM_STORE};
use prisme_ui::system::ExamData;
use prisme_ui::System;

const DOOM_MANIFEST: &str = include_str!("../../../../tools/image/external/package/pr1sme-doom/manifest");

type Disk = Rc<RefCell<Faulty<MemFs>>>;

/// A home folder with the Doom bundle installed (its manifest; the files that matter here).
fn disk() -> Disk {
    let mut fs = MemFs::seeded();
    fs.mkdir("/home/user/apps").unwrap();
    fs.mkdir("/home/user/apps/doom").unwrap();
    fs.write("/home/user/apps/doom/manifest", DOOM_MANIFEST, false).unwrap();
    fs.write("/home/user/apps/doom/pr1sme-doom", "(the program)", false).unwrap();
    Rc::new(RefCell::new(Faulty::new(fs)))
}

fn host(d: &Disk, data: ExamData) -> Host {
    let fs: SharedFs = d.clone();
    let mut h = Host::with_fs(System::default(), fs);
    h.sys.exam_cfg.data = data;
    h.tick();
    h
}

fn doom() -> AppId {
    AppId::Custom(prisme_external::id_of("doom"))
}

fn listed(h: &Host) -> Vec<String> {
    h.home.custom().iter().map(|a| a.manifest.name.clone()).collect()
}

fn key(h: &mut Host, k: Key) {
    h.handle(Event::Key { key: k, pressed: true });
    h.handle(Event::Key { key: k, pressed: false });
}

/// Select Doom with the keyboard (Left from the first cell wraps to the last), open it.
fn open_doom(h: &mut Host) {
    while h.home.selected() != AppId::Cas {
        key(h, Key::Left);
    }
    key(h, Key::Left);
    assert_eq!(h.home.selected(), doom(), "the custom app is the last cell");
    key(h, Key::Enter);
}

#[test]
fn an_installed_app_is_on_the_home_screen_and_opens() {
    let d = disk();
    let mut h = host(&d, ExamData::Keep);
    assert_eq!(listed(&h), ["Doom"]);
    assert_eq!(h.home.count(), 15);
    open_doom(&mut h);
    assert_eq!(h.app_name(), Some("Doom"));
    // Files in memory: it cannot run, and says so (back with Esc, or the soft key).
    h.tick();
    key(&mut h, Key::Esc);
    assert_eq!(h.app_name(), None);
    // Uninstalled: gone from the home screen.
    d.borrow_mut().remove("/home/user/apps/doom", true).unwrap();
    h.tick();
    assert!(listed(&h).is_empty());
    assert_eq!(h.home.count(), 14);
}

#[test]
fn a_custom_app_opens_with_its_cells_letter_not_in_an_exam() {
    let d = disk();
    let mut h = host(&d, ExamData::Hide);
    // The 15th cell is E (the a b/c key); D is Sheet.
    key(&mut h, Key::Xttn);
    assert_eq!(h.app_name(), Some("Sheet"));
    key(&mut h, Key::Apps);
    key(&mut h, Key::AbC);
    assert_eq!(h.app_name(), Some("Doom"));
    h.tick();
    key(&mut h, Key::Esc);
    assert_eq!(h.app_name(), None);
    // During an exam it is not listed, so its letter opens nothing.
    h.sys.exam = true;
    h.tick();
    assert!(h.sys.exam, "{:?}", h.sys.exam_note);
    key(&mut h, Key::AbC);
    assert_eq!(h.app_name(), None, "E: no 15th app in an exam");
    assert_ne!(h.home.selected(), doom());
}

#[test]
fn the_home_screen_with_a_custom_app() {
    let d = disk();
    let mut h = host(&d, ExamData::Keep);
    h.sys.clock = Some(Clock { year: 2026, month: 12, day: 29, hour: 14, minute: 2 });
    h.sys.battery = Some(Battery { percent: 87, charging: false, plugged: false, full: false });
    while h.home.selected() != AppId::Cas {
        key(&mut h, Key::Left);
    }
    key(&mut h, Key::Left);
    let mut fb = Framebuffer::new();
    h.draw(&mut fb);
    let path = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/golden/home-custom-app.png"));
    if std::env::var_os("UPDATE_GOLDEN").is_some() {
        write_png(&fb, path).unwrap();
    }
    assert_eq!(fb.to_rgb888(), read_png_rgb(path).expect("golden image (UPDATE_GOLDEN=1 cargo test)"));
}

#[test]
fn a_bad_manifest_is_left_out_and_logged_once() {
    let d = disk();
    d.borrow_mut().mkdir("/home/user/apps/broken").unwrap();
    d.borrow_mut().write("/home/user/apps/broken/manifest", "format=1\nname=X\nexec=/bin/sh\n", false).unwrap();
    let mut h = host(&d, ExamData::Keep);
    assert_eq!(listed(&h), ["Doom"]);
    h.tick();
    let log = h.take_log();
    assert_eq!(log.iter().filter(|l| l.contains("apps/broken left out")).count(), 1, "{log:?}");
}

#[test]
fn hide_takes_it_away_for_the_exam_and_brings_it_back() {
    let d = disk();
    let mut h = host(&d, ExamData::Hide);
    open_doom(&mut h);
    assert_eq!(h.app_name(), Some("Doom"));
    h.sys.exam = true;
    h.tick();
    assert!(h.sys.exam, "{:?}", h.sys.exam_note);
    assert_eq!(h.app_name(), None, "the running app is ended when the exam starts");
    assert_eq!(h.kept(), 0);
    assert!(listed(&h).is_empty(), "not listed during the exam");
    assert!(!d.borrow().exists("/home/user/apps"), "its files are hidden with the home folder");
    assert!(d.borrow().exists(&format!("{EXAM_STORE}/apps/doom/manifest")));
    // Not even by its id.
    h.open(doom());
    assert_eq!(h.app_name(), None);
    // An app installed during the exam would not show either.
    d.borrow_mut().mkdir("/home/user/apps").unwrap();
    d.borrow_mut().mkdir("/home/user/apps/doom").unwrap();
    d.borrow_mut().write("/home/user/apps/doom/manifest", DOOM_MANIFEST, false).unwrap();
    h.tick();
    assert!(listed(&h).is_empty());
    d.borrow_mut().remove("/home/user/apps", true).unwrap();
    // The exam ends: back.
    h.sys.exam = false;
    h.tick();
    assert_eq!(listed(&h), ["Doom"]);
    assert!(d.borrow().exists("/home/user/apps/doom/manifest"));
    open_doom(&mut h);
    assert_eq!(h.app_name(), Some("Doom"));
}

#[test]
fn erase_deletes_it() {
    let d = disk();
    let mut h = host(&d, ExamData::Erase);
    open_doom(&mut h);
    key(&mut h, Key::Apps); // kept in the background
    assert_eq!(h.kept(), 1);
    h.sys.exam = true;
    h.tick();
    assert!(h.sys.exam);
    assert_eq!(h.kept(), 0, "ended at the start");
    assert!(listed(&h).is_empty());
    h.sys.exam = false;
    h.tick();
    assert!(listed(&h).is_empty(), "erased for good");
    assert!(!d.borrow().exists("/home/user/apps/doom"));
}

#[test]
fn if_it_cannot_be_hidden_the_exam_does_not_start() {
    for data in [ExamData::Hide, ExamData::Erase] {
        let d = disk();
        let mut h = host(&d, data);
        d.borrow_mut().rename = false; // copy then remove: and the program will not go
        d.borrow_mut().stuck.push("/home/user/apps/doom/pr1sme-doom".into());
        h.sys.exam = true;
        h.tick();
        assert!(!h.sys.exam, "{data:?}: an exam home with the app still in it is no exam home");
        assert!(h.sys.exam_note.as_deref().unwrap().starts_with("Exam mode not started"));
        if data == ExamData::Hide {
            assert_eq!(listed(&h), ["Doom"], "still there, exam off");
        } // Erase: what was erased stays erased; the rest waits out of reach (exam_files.rs).
    }
}

/// Speed: the home screen read the apps folder and every manifest twice per key (its tick and
/// the key). Now at most once a second there, and at once when coming back to it.
#[test]
fn the_home_screen_looks_for_apps_once_a_second() {
    let d = disk();
    let fs: SharedFs = d.clone();
    let mut h = Host::with_fs(System { millis: Some(10_000), ..System::default() }, fs);
    h.tick();
    assert_eq!(listed(&h), ["Doom"]);
    d.borrow_mut().remove("/home/user/apps/doom", true).unwrap();
    h.sys.millis = Some(10_500);
    h.tick();
    key(&mut h, Key::Right);
    assert_eq!(listed(&h), ["Doom"], "not looked for again yet");
    h.sys.millis = Some(11_000);
    h.tick();
    assert!(listed(&h).is_empty(), "a second later: gone");
    // Back from an app: at once.
    d.borrow_mut().mkdir("/home/user/apps/doom").unwrap();
    d.borrow_mut().write("/home/user/apps/doom/manifest", DOOM_MANIFEST, false).unwrap();
    h.open(AppId::Calc);
    h.tick();
    key(&mut h, Key::Apps);
    assert_eq!(h.app_name(), None);
    assert_eq!(listed(&h), ["Doom"]);
}
