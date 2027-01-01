use prisme_hal::{BootSource, Event, Key, TouchPhase};
use prisme_sysapps::{About, Files, Settings};
use prisme_ui::{Angle, App, AppAction, CasMode, Entry, System};

fn press(app: &mut dyn App, s: &mut System, keys: &[Key]) {
    for &k in keys {
        app.handle(Event::Key { key: k, pressed: true }, s);
    }
}

fn settings() -> Settings {
    Settings::new("none", prisme_ui::build::Build::Development { commit: "abc", modified: false })
}

#[test]
fn settings_pages_and_choice_lists() {
    let (mut app, mut s) = (settings(), System::default());
    // Enter opens the list under the field (HP OS input form); Down, Enter picks.
    press(&mut app, &mut s, &[Key::Enter, Key::Down, Key::Enter]);
    assert_eq!(s.angle, Angle::Deg);
    press(&mut app, &mut s, &[Key::Down, Key::Enter, Key::Down, Key::Enter]);
    assert_eq!(s.cas, CasMode::Approx);
    press(&mut app, &mut s, &[Key::Down, Key::Enter, Key::D2]); // a digit picks directly
    assert_eq!(s.entry, Entry::Algebraic);
    press(&mut app, &mut s, &[Key::Enter, Key::Esc]); // Esc closes the list, changes nothing
    assert_eq!(s.entry, Entry::Algebraic);
    app.softkey(2, &mut s); // Page 2/5: Display
    press(&mut app, &mut s, &[Key::Enter, Key::Down, Key::Enter]);
    assert!(s.is_dark());
    assert_eq!(app.handle(Event::Key { key: Key::Esc, pressed: true }, &mut s), AppAction::Exit);
}

#[test]
fn brightness_steps_and_limits() {
    let (mut app, mut s) = (settings(), System::default());
    press(&mut app, &mut s, &[Key::D2, Key::Down]); // Display tab, brightness row
    assert_eq!(s.brightness, 100);
    press(&mut app, &mut s, &[Key::Plus]);
    assert_eq!(s.brightness, 100, "already at the top");
    for _ in 0..12 {
        press(&mut app, &mut s, &[Key::Minus]);
    }
    assert_eq!(s.brightness, 10, "never fully dark");
    assert_eq!(s.backlight(), 25);
}

#[test]
fn reset_asks_first_and_keeps_exam_mode() {
    let (mut app, mut s) = (settings(), System { angle: Angle::Deg, exam: true, brightness: 40, ..System::default() });
    press(&mut app, &mut s, &[Key::D3, Key::Enter]); // System: reset
    press(&mut app, &mut s, &[Key::Esc]);
    assert_eq!(s.angle, Angle::Deg, "Esc: nothing reset");
    press(&mut app, &mut s, &[Key::Enter, Key::Enter]);
    assert_eq!((s.angle, s.brightness, s.exam), (Angle::Rad, 100, true), "settings reset, exam mode kept");
}

#[test]
fn restart_prisme_asks_and_is_refused_during_an_exam() {
    let enter = Event::Key { key: Key::Enter, pressed: true };
    let esc = Event::Key { key: Key::Esc, pressed: true };
    let (mut app, mut s) = (settings(), System::default());
    press(&mut app, &mut s, &[Key::D3, Key::Down]); // System: Restart Pr1sme
    assert_eq!(app.handle(enter, &mut s), AppAction::Redraw, "asks first");
    assert_eq!(app.handle(esc, &mut s), AppAction::Redraw, "Esc: no");
    assert_eq!(app.handle(enter, &mut s), AppAction::Redraw);
    assert_eq!(app.softkey(4, &mut s), AppAction::Redraw, "cancel: no");
    app.handle(enter, &mut s);
    assert_eq!(app.handle(enter, &mut s), AppAction::RestartPr1sme, "Enter: yes");
    app.handle(enter, &mut s);
    assert_eq!(app.softkey(5, &mut s), AppAction::RestartPr1sme, "OK: yes");

    // Exam mode started while the question was open: refused.
    app.handle(enter, &mut s);
    s.exam = true;
    assert_eq!(app.handle(enter, &mut s), AppAction::Redraw);

    // During an exam no restart row is a choice.
    let (mut app, mut s) = (settings(), System { exam: true, ..System::default() });
    press(&mut app, &mut s, &[Key::D3]);
    for k in [Key::Down, Key::Enter, Key::Enter, Key::Down, Key::Down, Key::Enter, Key::Enter] {
        let a = app.handle(Event::Key { key: k, pressed: true }, &mut s);
        assert!(!matches!(a, AppAction::RestartPr1sme | AppAction::RestartToHpOs | AppAction::RestartToUsbLoading));
    }
    assert!(s.exam);
}

#[test]
fn restart_to_hp_os_asks_and_is_refused_during_an_exam() {
    let enter = Event::Key { key: Key::Enter, pressed: true };
    let esc = Event::Key { key: Key::Esc, pressed: true };
    let (mut app, mut s) = (settings(), System::default());
    press(&mut app, &mut s, &[Key::D3, Key::Down, Key::Down]); // System: Restart to HP OS
    assert_eq!(app.handle(enter, &mut s), AppAction::Redraw, "asks first");
    assert_eq!(app.handle(esc, &mut s), AppAction::Redraw, "Esc: no");
    assert_eq!(app.handle(enter, &mut s), AppAction::Redraw);
    assert_eq!(app.softkey(4, &mut s), AppAction::Redraw, "cancel: no");
    app.handle(enter, &mut s);
    assert_eq!(app.handle(enter, &mut s), AppAction::RestartToHpOs, "Enter: yes");
    app.handle(enter, &mut s);
    assert_eq!(app.softkey(5, &mut s), AppAction::RestartToHpOs, "OK: yes");

    // Exam mode started while the question was open: refused.
    app.handle(enter, &mut s);
    s.exam = true;
    assert_eq!(app.handle(enter, &mut s), AppAction::Redraw);

    // During an exam the row is not a choice at all.
    let (mut app, mut s) = (settings(), System { exam: true, ..System::default() });
    press(&mut app, &mut s, &[Key::D3]);
    for k in [Key::Down, Key::Enter, Key::Enter, Key::Down, Key::Enter, Key::Enter] {
        assert_ne!(app.handle(Event::Key { key: k, pressed: true }, &mut s), AppAction::RestartToHpOs);
    }
    assert!(s.exam);
}

#[test]
fn restart_into_usb_loading_mode_asks_and_is_refused_during_an_exam() {
    let enter = Event::Key { key: Key::Enter, pressed: true };
    let esc = Event::Key { key: Key::Esc, pressed: true };
    let (mut app, mut s) = (settings(), System::default());
    press(&mut app, &mut s, &[Key::D3, Key::Down, Key::Down, Key::Down]); // System: USB loading mode
    assert_eq!(app.handle(enter, &mut s), AppAction::Redraw, "asks first");
    assert_eq!(app.handle(esc, &mut s), AppAction::Redraw, "Esc: no");
    assert_eq!(app.handle(enter, &mut s), AppAction::Redraw);
    assert_eq!(app.softkey(4, &mut s), AppAction::Redraw, "cancel: no");
    app.handle(enter, &mut s);
    assert_eq!(app.handle(enter, &mut s), AppAction::RestartToUsbLoading, "Enter: yes");
    app.handle(enter, &mut s);
    assert_eq!(app.softkey(5, &mut s), AppAction::RestartToUsbLoading, "OK: yes");

    // Exam mode started while the question was open: refused.
    app.handle(enter, &mut s);
    s.exam = true;
    assert_eq!(app.handle(enter, &mut s), AppAction::Redraw);

    // During an exam neither restart row is a choice.
    let (mut app, mut s) = (settings(), System { exam: true, ..System::default() });
    press(&mut app, &mut s, &[Key::D3]);
    for k in [Key::Down, Key::Down, Key::Enter, Key::Enter, Key::Down, Key::Enter, Key::Enter] {
        let a = app.handle(Event::Key { key: k, pressed: true }, &mut s);
        assert!(!matches!(a, AppAction::RestartToUsbLoading | AppAction::RestartToHpOs));
    }
    assert!(s.exam);
}

#[test]
fn exam_mode_asks_on_the_way_in_and_out() {
    let (mut app, mut s) = (settings(), System::default());
    press(&mut app, &mut s, &[Key::D4, Key::Enter]);
    assert!(!s.exam, "asks first");
    press(&mut app, &mut s, &[Key::Enter]);
    assert!(s.exam);
    press(&mut app, &mut s, &[Key::Enter, Key::Enter]);
    assert!(!s.exam);
}

#[test]
fn about_names_the_engine_and_licence() {
    let a = About::new("Giac 2.1.0");
    let lines = a.lines(&System::default());
    assert!(lines.iter().any(|l| l.contains("Giac 2.1.0")));
    assert!(lines.iter().any(|l| l.contains("GPL-3.0")));
    assert!(lines.iter().any(|l| l.contains("Not affiliated")));
}

#[test]
fn about_says_where_pr1sme_runs_from() {
    let a = About::new("none");
    let at = |boot| a.lines(&System { boot, ..System::default() });
    assert!(at(BootSource::Ram).iter().any(|l| l == "Runs from RAM, next to HP OS."));
    assert!(at(BootSource::Nand).iter().any(|l| l == "Installed in the NAND, in place of HP OS."));
    assert!(!at(BootSource::Nand).iter().any(|l| l.contains("next to HP OS")), "HP OS is erased");
    assert!(!at(BootSource::Unknown).iter().any(|l| l.contains("HP OS")));
}

/// After a NAND boot HP's firmware is erased: Restart to HP OS is information, not a choice;
/// Restart Pr1sme and USB loading mode stay.
#[test]
fn restart_to_hp_os_is_not_offered_after_a_nand_boot() {
    let enter = Event::Key { key: Key::Enter, pressed: true };
    let nand = || System { boot: BootSource::Nand, ..System::default() };
    let (mut app, mut s) = (settings(), nand());
    press(&mut app, &mut s, &[Key::D3]);
    for k in [Key::Down, Key::Down, Key::Enter, Key::Enter, Key::Up, Key::Enter, Key::Enter] {
        assert_ne!(app.handle(Event::Key { key: k, pressed: true }, &mut s), AppAction::RestartToHpOs);
    }
    // The two other restarts are still choices: Restart Pr1sme, then USB loading mode.
    let (mut app, mut s) = (settings(), nand());
    press(&mut app, &mut s, &[Key::D3, Key::Down]);
    app.handle(enter, &mut s);
    assert_eq!(app.handle(enter, &mut s), AppAction::RestartPr1sme);
    let (mut app, mut s) = (settings(), nand());
    press(&mut app, &mut s, &[Key::D3, Key::Down, Key::Down]); // the HP OS row is skipped
    app.handle(enter, &mut s);
    assert_eq!(app.handle(enter, &mut s), AppAction::RestartToUsbLoading);
    // Asked on a RAM boot, answered after a NAND boot (cannot happen, but refused): a message.
    let (mut app, mut s) = (settings(), System { boot: BootSource::Ram, ..System::default() });
    press(&mut app, &mut s, &[Key::D3, Key::Down, Key::Down, Key::Enter]);
    s.boot = BootSource::Nand;
    assert_eq!(app.handle(enter, &mut s), AppAction::Redraw);
    // A NAND boot in an exam: still not offered, and the exam goes on.
    let (mut app, mut s) = (settings(), System { exam: true, ..nand() });
    press(&mut app, &mut s, &[Key::D3]);
    for k in [Key::Down, Key::Enter, Key::Enter, Key::Down, Key::Enter, Key::Enter] {
        let a = app.handle(Event::Key { key: k, pressed: true }, &mut s);
        assert!(!matches!(a, AppAction::RestartPr1sme | AppAction::RestartToHpOs | AppAction::RestartToUsbLoading));
    }
    assert!(s.exam);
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
                          // "lab": Alpha twice locks small letters; L = x², A = Vars, B = Toolbox.
    press(&mut f, &mut s, &[Key::Alpha, Key::Alpha, Key::Square, Key::Vars, Key::Toolbox, Key::Enter]);
    assert!(fs.borrow().is_dir("/home/user/lab"));
    // Rename notes.txt to n.
    let i = f.names().iter().position(|n| n == "notes.txt").unwrap();
    for _ in 0..i {
        press(&mut f, &mut s, &[Key::Down]);
    }
    f.softkey(3, &mut s);
    press(&mut f, &mut s, &[Key::Shift, Key::Up, Key::Backspace]); // select the name, delete it
    for _ in 0..12 {
        press(&mut f, &mut s, &[Key::Shift, Key::Backspace]);
    }
    press(&mut f, &mut s, &[Key::Alpha, Key::Paren, Key::Enter]);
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
                          // "m": Alpha, M (the +/- key).
    press(&mut e, &mut s, &[Key::Alpha, Key::Neg, Key::Enter]);
    assert_eq!(fs.borrow().read("/home/user/m").unwrap(), "1+23\n");
    assert!(!e.is_dirty());
    assert_eq!(e.path(), Some("/home/user/m"));
}

/// Selection and the clipboard in the Editor (prisme_ui::clipboard): Shift+arrows, across
/// lines; cut, copy, paste with line breaks; Esc ends a selection without leaving.
#[test]
fn editor_selects_across_lines_cuts_and_pastes() {
    use prisme_ui::clipboard::Clip;
    let fs = prisme_fs::shared();
    let (mut e, mut s) = (Editor::new(fs), System::default());
    press(&mut e, &mut s, &[Key::D1, Key::D2, Key::Enter, Key::D3, Key::D4, Key::Enter, Key::D5]);
    assert_eq!(e.text(), "12\n34\n5");
    // From the end, Shift+↑ a line up, ← one more: "4\n5".
    press(&mut e, &mut s, &[Key::Shift, Key::Up, Key::Left]);
    assert_eq!(e.cursor(), (1, 0));
    assert!(e.clip(Clip::Cut, &mut s));
    assert_eq!((s.clipboard.as_str(), e.text().as_str()), ("34\n5", "12\n"));
    // Paste: the lines come back, the cursor after them.
    assert!(e.clip(Clip::Paste, &mut s));
    assert_eq!((e.text().as_str(), e.cursor()), ("12\n34\n5", (2, 1)));
    // Shift+← then Shift+←: to the line's start; Esc ends it and stays in the Editor.
    press(&mut e, &mut s, &[Key::Up, Key::Shift, Key::Left, Key::Shift, Key::Left]);
    assert_eq!(e.cursor(), (1, 0));
    assert_eq!(e.handle(Event::Key { key: Key::Esc, pressed: true }, &mut s), AppAction::Redraw);
    assert_eq!(e.text(), "12\n34\n5", "Esc: nothing deleted, no question");
    // Typing replaces a selection, one undo step.
    press(&mut e, &mut s, &[Key::Shift, Key::Right, Key::D9]);
    assert_eq!(e.text(), "12\n94\n5");
    // Nothing selected: copy takes the line; cut takes it away.
    assert!(e.clip(Clip::Copy, &mut s));
    assert_eq!(s.clipboard, "94");
    assert!(e.clip(Clip::Cut, &mut s));
    assert_eq!(e.text(), "12\n5");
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

#[test]
fn settings_touch_fields_and_lists() {
    let (mut app, mut s) = (settings(), System::default());
    let tap = |app: &mut Settings, s: &mut System, x: u16, y: u16| {
        app.handle(Event::Touch { x, y, phase: TouchPhase::Up }, s);
    };
    app.softkey(2, &mut s); // Display page
    tap(&mut app, &mut s, 200, 22); // the Theme field: its list opens below it
    tap(&mut app, &mut s, 200, 46); // second option: Dark
    assert!(s.is_dark());
    tap(&mut app, &mut s, 140, 36); // brightness, left half: darker
    assert_eq!(s.brightness, 90);
    tap(&mut app, &mut s, 260, 36); // right half: brighter
    assert_eq!(s.brightness, 100);
}

#[test]
fn a_tap_on_a_prompt_line_puts_the_cursor_there() {
    // Files, "new folder:": "13" typed, a tap between the 1 and the 3, then a 2.
    let fs = prisme_fs::shared();
    let (mut f, mut s) = (Files::new(fs.clone()), System::default());
    f.softkey(2, &mut s);
    press(&mut f, &mut s, &[Key::D1, Key::D3]);
    let x = 6 + prisme_ui::font::advance("new folder:") + 4 + prisme_ui::font::advance("1");
    let y = prisme_ui::CONTENT.top_left.y + prisme_ui::CONTENT.size.height as i32 - 17 + 3;
    let up = |x: i32, y: i32| Event::Touch { x: x as u16, y: y as u16, phase: TouchPhase::Up };
    assert_eq!(f.handle(up(x, y), &mut s), AppAction::Redraw);
    press(&mut f, &mut s, &[Key::D2, Key::Enter]);
    assert!(fs.borrow().is_dir("/home/user/123"));
    // Editor, "save as ~/": the same.
    let (mut e, mut s) = (Editor::new(fs.clone()), System::default());
    press(&mut e, &mut s, &[Key::D7]);
    e.softkey(1, &mut s); // save: asks for a name
    press(&mut e, &mut s, &[Key::D4, Key::D6]);
    let x = 6 + prisme_ui::font::advance("save as ~/") + 4 + prisme_ui::font::advance("4");
    let y = prisme_ui::CONTENT.top_left.y + prisme_ui::CONTENT.size.height as i32 - prisme_ui::font::ROW - 4 + 3;
    assert_eq!(e.handle(up(x, y), &mut s), AppAction::Redraw);
    press(&mut e, &mut s, &[Key::D5, Key::Enter]);
    assert_eq!(fs.borrow().read("/home/user/456").unwrap(), "7\n");
}

#[test]
fn power_tab_is_information_and_follows_the_readings() {
    let (mut app, mut s) = (settings(), System::default());
    press(&mut app, &mut s, &[Key::D4, Key::Right]); // Exam, then the next tab
    assert_eq!(app.title(&s), "Power Settings");
    assert_eq!(app.softkeys(&s), ["Edit", "", ">Page 5/5", "", "", "back"], "one choice: Charge to 90%");
    let before = s.clone();
    press(&mut app, &mut s, &[Key::Plus, Key::Minus]);
    assert_eq!(s, before, "+ and - change nothing here");
    // Charge to 90%: Enter opens its choice, Down and Enter turn it on, saved with the Offs.
    assert!(!s.power.charge_to_90);
    press(&mut app, &mut s, &[Key::Enter, Key::Down, Key::Enter]);
    assert!(s.power.charge_to_90, "on");
    assert!(s.power.unsaved, "to be saved");
    assert!(s.power.save().contains("charge-to 90"));
    press(&mut app, &mut s, &[Key::Enter, Key::Up, Key::Enter]);
    assert!(!s.power.charge_to_90, "off again");
    // A new reading: the tab redraws once.
    assert_eq!(app.tick(&mut s), AppAction::None);
    s.power.sample(prisme_hal::power::Fake::default().read(60_000, 0), 0);
    assert_eq!(app.tick(&mut s), AppAction::Redraw);
    assert_eq!(app.tick(&mut s), AppAction::None);
    // Not on the other tabs.
    press(&mut app, &mut s, &[Key::D1]);
    s.power.sample(prisme_hal::power::Fake::default().read(70_000, 0), 10_000);
    assert_eq!(app.tick(&mut s), AppAction::None);
    press(&mut app, &mut s, &[Key::Right, Key::Right, Key::Right, Key::Right]);
    assert_eq!(app.title(&s), "Power Settings");
    press(&mut app, &mut s, &[Key::Right]);
    assert_eq!(app.title(&s), "Calc Settings", "wraps round");
    assert_eq!(app.handle(Event::Key { key: Key::Esc, pressed: true }, &mut s), AppAction::Exit);
}
