//! Shift+Menu: the soft keys from the keyboard, on every kind of screen. Each test checks that
//! pressing a soft key by its number does exactly what tapping it does (same screen after).

use std::path::PathBuf;

use prisme_hal::headless::{read_png_rgb, write_png};
use prisme_hal::{Battery, Clock, Event, Framebuffer, Key, TouchPhase};
use prisme_launcher::{Host, Sort, Theme, DARK, LIGHT};
use prisme_ui::System;

fn key(k: Key) -> Event {
    Event::Key { key: k, pressed: true }
}

fn tap(x: u16, y: u16) -> Event {
    Event::Touch { x, y, phase: TouchPhase::Up }
}

/// A tap on soft key `i` (0..6).
fn tap_softkey(h: &mut Host, i: u16) {
    h.handle(tap(i * 53 + 10, 232));
}

const CLOCK: Clock = Clock { year: 2026, month: 12, day: 17, hour: 14, minute: 32 };
const BATTERY: Battery = Battery { percent: 87, charging: false, plugged: false, full: false };

fn host(theme: Theme) -> Host {
    Host::new(System { theme, clock: Some(CLOCK), battery: Some(BATTERY), ..System::default() })
}

/// Press and release each key, as the keyboard does (a modifier held down holds for every
/// key pressed while it is down: prisme_ui::held).
fn press(h: &mut Host, keys: &[Key]) {
    for &k in keys {
        h.handle(key(k));
        h.handle(Event::Key { key: k, pressed: false });
    }
}

fn screen(h: &Host) -> Vec<[u8; 3]> {
    let mut fb = Framebuffer::new();
    h.draw(&mut fb);
    fb.to_rgb888()
}

fn golden(h: &Host, file: &str) {
    let mut fb = Framebuffer::new();
    h.draw(&mut fb);
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/golden").join(file);
    if std::env::var_os("UPDATE_GOLDEN").is_some() || !path.exists() {
        write_png(&fb, &path).unwrap();
        if std::env::var_os("UPDATE_GOLDEN").is_none() {
            panic!("golden image was missing: created {}, review and commit it", path.display());
        }
    }
    let want = read_png_rgb(&path).unwrap();
    let diff = want.iter().zip(&fb.to_rgb888()).filter(|(a, b)| a != b).count();
    assert_eq!(diff, 0, "{diff} pixels differ from {}", path.display());
}

/// Two hosts brought to the same screen by `setup`.
fn twins(setup: impl Fn(&mut Host)) -> (Host, Host) {
    let (mut a, mut b) = (host(LIGHT), host(LIGHT));
    setup(&mut a);
    setup(&mut b);
    assert_eq!(screen(&a), screen(&b), "the setup is deterministic");
    (a, b)
}

/// Graph's Symbolic view: soft keys edit, on/off, delete, (empty), plot, num.
fn graph_symb(h: &mut Host) {
    press(h, &[Key::D3, Key::Symb]);
    assert_eq!(h.app_name(), Some("Graph"));
}

#[test]
fn shift_menu_arms_and_a_digit_presses_like_a_tap() {
    let (mut a, mut b) = twins(graph_symb);
    let before = screen(&a);
    press(&mut a, &[Key::Shift, Key::Menu]);
    assert_eq!(a.softkeys_armed(), Some(0), "armed on the first soft key");
    assert_ne!(screen(&a), before, "the labels are numbered");
    a.handle(key(Key::D6)); // num
    assert_eq!(a.softkeys_armed(), None, "a press disarms");
    tap_softkey(&mut b, 5);
    assert_eq!(screen(&a), screen(&b), "Shift+Menu 6 = tapping the sixth soft key");
}

#[test]
fn arrows_choose_and_enter_presses_skipping_empty_slots() {
    let (mut a, mut b) = twins(graph_symb);
    press(&mut a, &[Key::Shift, Key::Menu, Key::Left]);
    assert_eq!(a.softkeys_armed(), Some(5), "left from the first wraps to the last");
    press(&mut a, &[Key::Left, Key::Left]);
    assert_eq!(a.softkeys_armed(), Some(2), "the empty fourth slot is skipped");
    press(&mut a, &[Key::Right]);
    assert_eq!(a.softkeys_armed(), Some(4));
    a.handle(key(Key::Enter)); // plot
    tap_softkey(&mut b, 4);
    assert_eq!(a.softkeys_armed(), None);
    assert_eq!(screen(&a), screen(&b));
}

#[test]
fn esc_cancels_an_empty_slot_waits_and_other_keys_go_on() {
    let (mut a, b) = twins(graph_symb);
    press(&mut a, &[Key::Shift, Key::Menu, Key::D4]);
    assert_eq!(a.softkeys_armed(), Some(0), "nothing on the fourth key: still armed");
    a.handle(key(Key::Esc));
    assert_eq!(a.softkeys_armed(), None);
    assert_eq!(a.app_name(), Some("Graph"), "that Esc only cancelled, it did not leave the app");
    assert_eq!(screen(&a), screen(&b), "nothing else changed");
    // Menu again also cancels.
    press(&mut a, &[Key::Shift, Key::Menu, Key::Menu]);
    assert_eq!(a.softkeys_armed(), None);
    assert_eq!(screen(&a), screen(&b));
}

#[test]
fn in_calc_the_combination_leaves_no_shift_pending_and_typing_goes_on() {
    let (mut a, mut b) = twins(|h| {
        h.handle(key(Key::Home));
        press(h, &[Key::D2, Key::Plus]);
    });
    // Armed, then a key that is not 1-6: disarm and type it, unshifted (not Shift+7).
    press(&mut a, &[Key::Shift, Key::Menu, Key::D7, Key::D3]);
    press(&mut b, &[Key::D7, Key::D3]);
    assert_eq!(screen(&a), screen(&b), "7 and 3 typed, not pi");
    press(&mut a, &[Key::Enter]);
    press(&mut b, &[Key::Enter]);
    press(&mut a, &[Key::Shift, Key::Menu, Key::D2]); // clear
    tap_softkey(&mut b, 1);
    assert_eq!(screen(&a), screen(&b));
}

#[test]
fn the_toolbox_tabs_and_ok() {
    let (mut a, mut b) = twins(|h| {
        h.handle(key(Key::Home));
        h.handle(key(Key::Toolbox));
        assert!(h.toolbox_open());
    });
    press(&mut a, &[Key::Shift, Key::Menu]);
    assert!(a.softkeys_armed().is_some(), "the Toolbox's soft keys too");
    a.handle(key(Key::D2));
    tap_softkey(&mut b, 1);
    assert_eq!(screen(&a), screen(&b), "second tab");
    assert!(a.toolbox_open());
    press(&mut a, &[Key::Shift, Key::Menu, Key::D6]); // OK: insert
    tap_softkey(&mut b, 5);
    assert!(!a.toolbox_open());
    assert_eq!(screen(&a), screen(&b));
}

#[test]
fn a_form_cancel_and_ok() {
    let (mut a, mut b) = twins(|h| {
        press(h, &[Key::D3, Key::Shift, Key::Plot]); // the Plot Setup form
        press(h, &[Key::Down, Key::Enter]); // edit X max: cancel / OK
    });
    press(&mut a, &[Key::D9, Key::Shift, Key::Menu, Key::D5]); // cancel
    press(&mut b, &[Key::D9]);
    tap_softkey(&mut b, 4);
    assert_eq!(screen(&a), screen(&b));
    press(&mut a, &[Key::Enter, Key::D7, Key::Shift, Key::Menu, Key::D6]); // OK
    press(&mut b, &[Key::Enter, Key::D7]);
    tap_softkey(&mut b, 5);
    assert_eq!(screen(&a), screen(&b));
}

#[test]
fn a_full_screen_plot_shows_its_soft_keys_while_armed() {
    let (mut a, mut b) = twins(|h| {
        h.handle(key(Key::D3)); // Graph, Plot view, full screen
    });
    let plot = screen(&a);
    press(&mut a, &[Key::Shift, Key::Menu]);
    assert_eq!(a.softkeys_armed(), Some(0));
    golden(&a, "softkeys-armed-plot.png");
    // Zoom (a menu, as on HP OS), then its first line: In.
    press(&mut a, &[Key::D1, Key::D1]);
    // The same by touch: Menu shows the soft keys, tap Zoom, tap In, Menu hides them again.
    b.handle(key(Key::Menu));
    tap_softkey(&mut b, 0);
    b.handle(tap(20, 40)); // the Zoom menu's first line, top left
    b.handle(key(Key::Menu));
    assert_eq!(screen(&a), screen(&b));
    assert_ne!(screen(&a), plot, "zoomed");
}

#[test]
fn the_application_library() {
    let mut h = host(LIGHT);
    press(&mut h, &[Key::Shift, Key::Menu]);
    assert_eq!(h.softkeys_armed(), Some(0));
    h.handle(key(Key::D2)); // Sort
    assert_eq!(h.home.sort(), Sort::Alphabetical);
    assert_eq!(h.app_name(), None, "2 pressed Sort, it did not open the second app");
    press(&mut h, &[Key::Shift, Key::Menu, Key::D6]); // Start
    assert_eq!(h.app_name(), Some("CAS"), "Start opened the selected app, kept by the sort");
}

#[test]
fn not_over_the_status_panel_and_shift_home_still_works() {
    let mut h = host(LIGHT);
    h.handle(tap(30, 6));
    assert!(h.panel_open());
    press(&mut h, &[Key::Shift, Key::Menu]);
    assert_eq!(h.softkeys_armed(), None, "the panel has no soft keys");
    h.handle(key(Key::Esc));
    press(&mut h, &[Key::Shift, Key::Home]);
    assert_eq!(h.app_name(), Some("Settings"));
}

#[test]
fn a_touch_disarms() {
    let (mut a, mut b) = twins(graph_symb);
    press(&mut a, &[Key::Shift, Key::Menu]);
    tap_softkey(&mut a, 1);
    tap_softkey(&mut b, 1);
    assert_eq!(a.softkeys_armed(), None);
    assert_eq!(screen(&a), screen(&b), "the tap did what it always does");
}

#[test]
fn golden_armed_light_and_dark() {
    for (theme, file) in [(LIGHT, "softkeys-armed-light.png"), (DARK, "softkeys-armed-dark.png")] {
        let mut h = host(theme);
        graph_symb(&mut h);
        press(&mut h, &[Key::Shift, Key::Menu, Key::Right]);
        golden(&h, file);
    }
}

#[cfg(not(target_arch = "arm"))]
#[test]
fn a_running_script_stop() {
    let mut h = host(LIGHT);
    let fs = prisme_fs::shared();
    fs.borrow_mut().write("/home/user/programs/loop.py", "while True:\n    pass\n", false).unwrap();
    // The only program, so Enter runs it (hello.py would come first, and ends at once).
    fs.borrow_mut().remove("/home/user/programs/hello.py", false).unwrap();
    h.open_app(Box::new(prisme_python_app::PythonApp::new(prisme_python::engine(), fs)));
    tap_softkey(&mut h, 0); // run
    h.handle(key(Key::Enter)); // loop.py
    let end = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while !h.busy() {
        assert!(std::time::Instant::now() < end, "timed out");
        h.tick();
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    press(&mut h, &[Key::Shift, Key::Menu]);
    assert_eq!(h.softkeys_armed(), Some(5), "only stop: armed on it");
    h.handle(key(Key::Enter));
    assert!(!h.busy(), "stopped");
}

#[test]
fn the_toolbox_arms_on_its_current_tab() {
    let mut h = host(LIGHT);
    h.handle(key(Key::Home)); // Calc
    press(&mut h, &[Key::Toolbox, Key::Toolbox]); // open, then the second tab
    press(&mut h, &[Key::Shift, Key::Menu]);
    assert_eq!(h.softkeys_armed(), Some(1), "armed on the tab shown");
}

/// A script waiting at input(): Shift+Menu, then Esc, leaves its line unshifted.
#[cfg(not(target_arch = "arm"))]
#[test]
fn input_is_not_left_shifted() {
    let mut h = host(LIGHT);
    let fs = prisme_fs::shared();
    let code = "import prisme\nprisme.vars['A'] = float(input('n? '))\n";
    fs.borrow_mut().write("/home/user/programs/ask.py", code, false).unwrap();
    h.open_app(Box::new(prisme_python_app::PythonApp::new(prisme_python::engine(), fs)));
    tap_softkey(&mut h, 0); // run
    h.handle(key(Key::Enter)); // ask.py (first file, before hello.py)
    let wait = |h: &mut Host, done: &dyn Fn(&Host) -> bool| {
        let end = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while !done(h) {
            assert!(std::time::Instant::now() < end, "timed out");
            h.tick();
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    };
    wait(&mut h, &|h| h.busy());
    for _ in 0..50 {
        h.tick(); // let it reach input()
        std::thread::sleep(std::time::Duration::from_millis(4));
    }
    press(&mut h, &[Key::Shift, Key::Menu, Key::Esc, Key::D2, Key::Enter]);
    wait(&mut h, &|h| !h.busy());
    assert_eq!(h.sys.var("A"), Some(2.0), "2 was typed, not Shift+2");
}
