//! App commands in Calc and the CAS (`graph(x^2)`, `stats(...)`, `sheet(...)`): the host gives
//! the request to the app, switches to it, and the command's history line says what was done.
//! Golden images: `UPDATE_GOLDEN=1 cargo test` rewrites them.

use std::path::PathBuf;

use prisme_hal::headless::{read_png_rgb, write_png};
use prisme_hal::{Battery, Clock, Event, Framebuffer, Key};
use prisme_launcher::{AppId, Host, Theme, DARK, LIGHT};
use prisme_ui::{Entry, System};

const CLOCK: Clock = Clock { year: 2026, month: 12, day: 17, hour: 14, minute: 32 };
const BATTERY: Battery = Battery { percent: 87, charging: false, plugged: false, full: false };

fn host(theme: Theme) -> Host {
    let sys =
        System { theme, clock: Some(CLOCK), battery: Some(BATTERY), entry: Entry::Algebraic, ..System::default() };
    Host::new(sys)
}

fn key(h: &mut Host, k: Key) {
    h.handle(Event::Key { key: k, pressed: true });
    h.handle(Event::Key { key: k, pressed: false });
}

/// Type a line as a PC keyboard does, then Enter.
fn enter(h: &mut Host, line: &str) {
    for c in line.chars() {
        h.handle(Event::Char(c));
    }
    key(h, Key::Enter);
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

#[test]
fn graph_from_calc_adds_the_line_and_opens_the_plot() {
    let mut h = host(LIGHT);
    h.open(AppId::Calc);
    enter(&mut h, "graph(x^2)");
    assert_eq!(h.app_name(), Some("Graph"));
    assert_eq!(h.app_title().as_deref(), Some("Graph Plot"));
    golden(&h, "app-calls-graph-plot.png");
    // In Symb, the new line after the two Graph starts with.
    key(&mut h, Key::Symb);
    golden(&h, "app-calls-graph-symb.png");
    // Calc was kept, its line saying what was done.
    h.open(AppId::Calc);
    golden(&h, "app-calls-calc.png");
}

#[test]
fn twice_the_same_equation_is_one_line_and_a_bad_one_stays_in_calc() {
    let mut h = host(DARK);
    h.open(AppId::Calc);
    enter(&mut h, "graph(x^2, y=sin(x))");
    assert_eq!(h.app_name(), Some("Graph"));
    h.open(AppId::Calc);
    // sin(x) is Graph's F1 already; (x^2) its F3: no new line.
    enter(&mut h, "graph(sin(x))");
    assert_eq!(h.app_name(), Some("Graph"));
    key(&mut h, Key::Symb);
    golden(&h, "app-calls-graph-symb-dark.png");
    h.open(AppId::Calc);
    // Graph cannot read it: Calc stays, the error in its history.
    enter(&mut h, "graph(x^)");
    assert_eq!(h.app_name(), Some("Calc"));
    enter(&mut h, "graph()");
    assert_eq!(h.app_name(), Some("Calc"));
    golden(&h, "app-calls-calc-dark.png");
}

#[test]
fn graph_from_the_cas() {
    let mut h = host(LIGHT);
    h.open(AppId::Cas);
    // Without Giac (tests), the equation goes as typed.
    enter(&mut h, "graph(x^3-x)");
    assert_eq!(h.app_name(), Some("Graph"));
    assert_eq!(h.app_title().as_deref(), Some("Graph Plot"));
    h.open(AppId::Cas);
    golden(&h, "app-calls-cas.png");
}

#[test]
fn stats_and_sheet_take_lists() {
    let mut h = host(LIGHT);
    h.sys.lists[1] = vec![1.0, 2.0, 2.0, 3.0, 5.0];
    h.open(AppId::Calc);
    enter(&mut h, "stats(L1)");
    assert_eq!(h.app_name(), Some("Stats"));
    assert!(h.app_title().unwrap().contains("Plot"), "{:?}", h.app_title());
    h.open(AppId::Calc);
    enter(&mut h, "stats([1,2,3],[2,4,7])");
    assert_eq!(h.app_name(), Some("Stats"));
    h.open(AppId::Calc);
    enter(&mut h, "stats([1,2],[3])");
    assert_eq!(h.app_name(), Some("Calc"), "lists of different lengths");
    enter(&mut h, "sheet([[1,2],[3,4]])");
    assert_eq!(h.app_name(), Some("Sheet"));
    h.open(AppId::Calc);
    enter(&mut h, "sheet(L1)");
    assert_eq!(h.app_name(), Some("Sheet"));
    h.open(AppId::Calc);
    // The history says where each went: A1:B2, then C1:C5 beside it (nothing overwritten).
    golden(&h, "app-calls-stats-sheet.png");
}

#[test]
fn exam_mode_keeps_blocked_apps_closed() {
    let mut h = host(LIGHT);
    h.sys.exam_cfg.toggle(2); // block Graph too
    assert!(h.sys.exam_cfg.blocks("Graph"));
    h.sys.exam = true;
    h.open(AppId::Calc);
    enter(&mut h, "graph(x^2)");
    assert_eq!(h.app_name(), Some("Calc"), "Graph is blocked: Calc stays");
    assert_eq!(h.kept(), 0, "and no Graph was started");
    // Stats is not blocked by exams.
    enter(&mut h, "stats([1,2,3])");
    assert_eq!(h.app_name(), Some("Stats"));
}

#[test]
fn autocompletion_and_the_toolbox_offer_the_commands() {
    let mut h = host(LIGHT);
    h.open(AppId::Calc);
    for c in "gr".chars() {
        h.handle(Event::Char(c));
    }
    golden(&h, "app-calls-complete.png");
    key(&mut h, Key::Esc);
    key(&mut h, Key::Esc);
    key(&mut h, Key::Toolbox);
    assert!(h.toolbox_open());
    // Math > Apps: the fifth menu.
    key(&mut h, Key::D5);
    golden(&h, "app-calls-toolbox.png");
    key(&mut h, Key::D1);
    key(&mut h, Key::Right); // out of the brackets... the line is graph()
    assert!(!h.toolbox_open());
}
