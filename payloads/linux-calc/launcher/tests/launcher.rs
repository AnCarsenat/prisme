use std::path::PathBuf;

use prisme_hal::headless::{read_png_rgb, write_png, Headless};
use prisme_hal::{Battery, Clock, Event, Framebuffer, Key, TouchPhase};
use prisme_launcher::{run, Action, AppId, Launcher, Theme, DARK, LIGHT};

fn key(k: Key) -> Event {
    Event::Key { key: k, pressed: true }
}

const CLOCK: Clock = Clock { year: 2026, month: 12, day: 17, hour: 14, minute: 32 };
const BATTERY: Battery = Battery { percent: 87, charging: false };

#[test]
fn light_is_the_default_theme() {
    assert_eq!(Launcher::new().theme, LIGHT);
    assert_eq!(Theme::default(), LIGHT);
}

#[test]
fn left_right_step_through_all_apps_and_wrap() {
    let mut l = Launcher::new();
    assert_eq!(l.selected(), AppId::Cas);
    assert_eq!(l.handle(key(Key::Right)), Action::Redraw);
    assert_eq!(l.selected(), AppId::Calc);
    l.handle(key(Key::Left));
    l.handle(key(Key::Left));
    assert_eq!(l.selected(), AppId::About, "left from the first app wraps to the last");
}

#[test]
fn up_down_stay_in_the_column_and_skip_empty_cells() {
    let mut l = Launcher::new();
    l.handle(key(Key::Down));
    assert_eq!(l.selected(), AppId::Files);
    l.handle(key(Key::Down));
    assert_eq!(l.selected(), AppId::Cas, "down past the last row wraps to the top");
    l.handle(key(Key::Up));
    assert_eq!(l.selected(), AppId::Files, "up from the top wraps to the lowest app in the column");
    // Column 4 has a single app: up/down do nothing.
    let mut l = Launcher::new();
    for _ in 0..3 {
        l.handle(key(Key::Right));
    }
    assert_eq!(l.selected(), AppId::Python);
    assert_eq!(l.handle(key(Key::Down)), Action::None);
}

#[test]
fn digits_open_directly() {
    let mut l = Launcher::new();
    assert_eq!(l.handle(key(Key::D3)), Action::Launch(AppId::Graph));
    assert_eq!(l.handle(key(Key::D8)), Action::Launch(AppId::About));
    assert_eq!(l.handle(key(Key::D9)), Action::None);
    assert_eq!(l.handle(key(Key::D0)), Action::None);
}

#[test]
fn enter_opens_selected_and_on_suspends() {
    let mut l = Launcher::new();
    l.handle(key(Key::Down));
    assert_eq!(l.handle(key(Key::Enter)), Action::Launch(AppId::Files));
    assert_eq!(l.handle(key(Key::On)), Action::Suspend);
}

#[test]
fn tap_opens_the_cell_under_the_finger() {
    let mut l = Launcher::new();
    // First cell of the second row.
    let up = Event::Touch { x: 10, y: 90, phase: TouchPhase::Up };
    assert_eq!(l.handle(up), Action::Launch(AppId::Files));
    // Top bar, an empty cell, the bottom line: nothing.
    assert_eq!(Launcher::hit(10, 5), None);
    assert_eq!(Launcher::hit(300, 90), None);
    assert_eq!(Launcher::hit(10, 220), None);
}

#[test]
fn run_loop_suspends_with_backlight_off_and_on() {
    let mut p = Headless::new();
    p.tap_key(Key::On).tap_key(Key::D1).tap_key(Key::Esc);
    run(&mut p, LIGHT);
    assert_eq!(p.suspends, 1);
    assert_eq!(p.backlight, Some(255), "backlight restored after resume");
    assert!(p.presents >= 3, "home, after resume, app, back home");
}

/// Golden images of the home screen. Regenerate with `UPDATE_GOLDEN=1 cargo test`.
fn golden(theme: Theme, file: &str) {
    let mut fb = Framebuffer::new();
    Launcher::with_theme(theme).draw(&mut fb, Some(BATTERY), Some(CLOCK));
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

#[test]
fn home_light_matches_golden() {
    golden(LIGHT, "home-light.png");
}

#[test]
fn home_dark_matches_golden() {
    golden(DARK, "home-dark.png");
}
