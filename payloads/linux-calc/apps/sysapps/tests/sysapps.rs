use prisme_hal::{Event, Key, TouchPhase};
use prisme_sysapps::{About, Files, Settings};
use prisme_ui::{Angle, App, AppAction, CasMode, Entry, System};

fn press(app: &mut dyn App, s: &mut System, keys: &[Key]) {
    for &k in keys {
        app.handle(Event::Key { key: k, pressed: true }, s);
    }
}

#[test]
fn settings_change_every_setting() {
    let (mut app, mut s) = (Settings::new("none"), System::default());
    press(&mut app, &mut s, &[Key::D1, Key::D2, Key::D4]);
    assert_eq!((s.angle, s.cas, s.is_dark()), (Angle::Deg, CasMode::Approx, true));
    press(&mut app, &mut s, &[Key::D3]);
    assert_eq!(s.entry, Entry::Algebraic);
    press(&mut app, &mut s, &[Key::Left]);
    assert_eq!(s.entry, Entry::Textbook, "left steps back through the entry modes");
    app.handle(Event::Touch { x: 100, y: 14 + 2 + 30 + 10, phase: TouchPhase::Up }, &mut s);
    assert_eq!(s.cas, CasMode::Exact, "tap the second row");
    assert_eq!(app.handle(Event::Key { key: Key::Esc, pressed: true }, &mut s), AppAction::Exit);
}

#[test]
fn about_names_the_engine_and_licence() {
    let a = About::new("Giac 2.1.0");
    assert!(a.lines().iter().any(|l| l.contains("Giac 2.1.0")));
    assert!(a.lines().iter().any(|l| l.contains("GPL-3.0")));
    assert!(a.lines().iter().any(|l| l.contains("Not affiliated")));
}

#[test]
fn files_browse_open_view_and_go_up() {
    let fs = prisme_fs::shared();
    let (mut f, mut s) = (Files::new(fs), System::default());
    assert_eq!(f.cwd(), "/home/user");
    assert_eq!(f.names(), ["programs", "notes.txt"], "folders first");
    press(&mut f, &mut s, &[Key::Down, Key::Enter]);
    assert_eq!(f.viewing().unwrap()[0], "Welcome to Pr1sme.");
    press(&mut f, &mut s, &[Key::Esc, Key::Left]);
    assert_eq!(f.cwd(), "/home");
    assert_eq!(f.names(), ["user"], "back on the folder we came from");
}

#[test]
fn files_new_folder_rename_delete() {
    let fs = prisme_fs::shared();
    let (mut f, mut s) = (Files::new(fs.clone()), System::default());
    f.softkey(2, &mut s); // new folder
                          // "lab": Shift Alpha twice locks small letters; L = x², A = Vars, B = Toolbox.
    press(
        &mut f,
        &mut s,
        &[Key::Shift, Key::Alpha, Key::Shift, Key::Alpha, Key::Square, Key::Vars, Key::Toolbox, Key::Enter],
    );
    assert!(fs.borrow().is_dir("/home/user/lab"));
    // Rename notes.txt to n.
    let i = f.names().iter().position(|n| n == "notes.txt").unwrap();
    for _ in 0..i {
        press(&mut f, &mut s, &[Key::Down]);
    }
    f.softkey(3, &mut s);
    press(&mut f, &mut s, &[Key::Shift, Key::Left, Key::Shift, Key::Backspace]);
    for _ in 0..12 {
        press(&mut f, &mut s, &[Key::Shift, Key::Backspace]);
    }
    press(&mut f, &mut s, &[Key::Shift, Key::Alpha, Key::Paren, Key::Enter]);
    assert!(fs.borrow().exists("/home/user/n") && !fs.borrow().exists("/home/user/notes.txt"));
    // Delete asks first; Esc keeps the file.
    f.softkey(4, &mut s);
    press(&mut f, &mut s, &[Key::Esc]);
    assert!(fs.borrow().exists("/home/user/n"));
    f.softkey(4, &mut s);
    press(&mut f, &mut s, &[Key::Enter]);
    assert!(!fs.borrow().exists("/home/user/n"));
}

// ---- Editor ----

use prisme_sysapps::Editor;

#[test]
fn editor_types_lines_and_saves_to_the_shared_files() {
    let fs = prisme_fs::shared();
    let (mut e, mut s) = (Editor::new(fs.clone()), System::default());
    press(&mut e, &mut s, &[Key::D1, Key::Plus, Key::D2, Key::Enter, Key::D3]);
    assert_eq!(e.text(), "1+2\n3");
    assert!(e.is_dirty());
    press(&mut e, &mut s, &[Key::Left, Key::Backspace]);
    assert_eq!(e.text(), "1+23", "backspace at a line start joins the lines");
    e.softkey(1, &mut s); // save: no name yet, asks for one
                          // "m": Shift, Alpha, M (the +/- key).
    press(&mut e, &mut s, &[Key::Shift, Key::Alpha, Key::Neg, Key::Enter]);
    assert_eq!(fs.borrow().read("/home/user/m").unwrap(), "1+23\n");
    assert!(!e.is_dirty());
    assert_eq!(e.path(), Some("/home/user/m"));
}

#[test]
fn editor_asks_before_losing_changes() {
    let fs = prisme_fs::shared();
    let (mut e, mut s) = (Editor::new(fs), System::default());
    press(&mut e, &mut s, &[Key::D7]);
    assert_eq!(
        e.handle(Event::Key { key: Key::Esc, pressed: true }, &mut s),
        AppAction::Redraw,
        "asks, does not leave"
    );
    assert_eq!(e.handle(Event::Key { key: Key::Esc, pressed: true }, &mut s), AppAction::Redraw, "Esc: keep editing");
    assert_eq!(e.text(), "7");
    e.softkey(5, &mut s); // close: asks again
    assert_eq!(e.softkey(5, &mut s), AppAction::Exit, "discard leaves");
}

#[test]
fn editor_opens_a_file_from_the_list() {
    let fs = prisme_fs::shared();
    let (mut e, mut s) = (Editor::new(fs), System::default());
    e.softkey(0, &mut s); // open: lists files under home
    press(&mut e, &mut s, &[Key::Enter]); // the first file, notes.txt
    assert_eq!(e.path(), Some("/home/user/notes.txt"));
    assert_eq!(e.text(), "Welcome to Pr1sme.\nThis is your home folder.");
    assert!(!e.is_dirty());
}
