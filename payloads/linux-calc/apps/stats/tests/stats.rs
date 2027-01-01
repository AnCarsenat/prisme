//! The Stats app driven by keys, as a person uses it.

use prisme_sdk::prelude::*;
use prisme_sdk::testing::Harness;
use prisme_stats::stats::Fit;
use prisme_stats::{Mode, Stats, View};

fn app() -> Harness<Stats> {
    Harness::new(Stats::new(prisme_sdk::fs::shared()))
}

fn digit(c: char) -> Key {
    [Key::D0, Key::D1, Key::D2, Key::D3, Key::D4, Key::D5, Key::D6, Key::D7, Key::D8, Key::D9]
        [c as usize - '0' as usize]
}

/// Type each value and Enter, as in the Num view.
fn enter(h: &mut Harness<Stats>, values: &[&str]) {
    for v in values {
        for c in v.chars() {
            h.press(match c {
                '0'..='9' => digit(c),
                '.' => Key::Dot,
                '+' => Key::Plus,
                '*' => Key::Multiply,
                '-' => Key::Minus,
                _ => panic!("no key for {c}"),
            });
        }
        h.press(Key::Enter);
    }
}

#[test]
fn typing_values_fills_the_column_and_moves_down() {
    let mut h = app();
    enter(&mut h, &["3", "1+1", "2*4"]);
    assert_eq!(h.app.column(0), [3.0, 2.0, 8.0]);
    assert_eq!(h.app.cursor(), (3, 0));
    // Edit the second value: Up twice, Enter shows it, type over with Backspace.
    h.keys(&[Key::Up, Key::Up, Key::Enter, Key::Backspace, Key::D5, Key::Enter]);
    assert_eq!(h.app.column(0), [3.0, 5.0, 8.0]);
    // Backspace on a cell deletes it.
    h.keys(&[Key::Up, Key::Backspace]);
    assert_eq!(h.app.column(0), [3.0, 8.0]);
    // Next column.
    h.press(Key::Right);
    enter(&mut h, &["7"]);
    assert_eq!(h.app.column(1), [7.0]);
}

#[test]
fn a_bad_expression_keeps_the_entry_open() {
    let mut h = app();
    enter(&mut h, &["1+"]);
    assert!(h.app.column(0).is_empty());
    assert_eq!(h.softkeys()[5], "OK", "still typing");
    h.press(Key::Esc);
    assert_eq!(h.softkeys()[0], "edit");
}

#[test]
fn home_variables_and_angle_work_in_cells() {
    let mut h = app();
    h.sys.vars[0] = Some(4.0);
    h.keys(&[Key::Shift, Key::Alpha, Key::Vars, Key::Multiply, Key::D2, Key::Enter]);
    assert_eq!(h.app.column(0), [8.0]);
}

#[test]
fn insert_and_delete_rows_keep_pairs_together() {
    let mut h = app();
    h.app.set_column(0, &[1.0, 2.0, 3.0]);
    h.app.set_column(1, &[10.0, 20.0, 30.0]);
    h.press(Key::Down);
    h.tap_softkey("del");
    assert_eq!((h.app.column(0), h.app.column(1)), (&[1.0, 3.0][..], &[10.0, 30.0][..]));
    h.tap_softkey("ins");
    assert_eq!((h.app.column(0), h.app.column(1)), (&[1.0, 0.0, 3.0][..], &[10.0, 0.0, 30.0][..]));
}

#[test]
fn results_one_var() {
    let mut h = app();
    h.app.set_column(0, &[2.0, 4.0, 4.0, 4.0, 5.0, 5.0, 7.0, 9.0]);
    h.tap_softkey("stats");
    assert!(h.app.showing_results());
    let s = h.app.one_var(0).unwrap();
    assert_eq!((s.mean, s.sigma, s.median), (5.0, 2.0, 4.5));
    h.press(Key::Enter);
    assert!(!h.app.showing_results());
}

#[test]
fn frequencies_come_from_the_symb_form() {
    let mut h = app();
    h.app.set_column(0, &[1.0, 2.0]);
    h.app.set_column(1, &[3.0, 1.0]);
    h.press(Key::Symb);
    // H1's form: Frequency field, choose D2 (the third option).
    h.keys(&[Key::Enter, Key::Down, Key::Enter, Key::Down, Key::Down, Key::Enter]);
    h.tap_softkey("OK");
    assert_eq!(h.app.one_var(0).unwrap().n, 4.0);
    assert_eq!(h.app.one_var(0).unwrap().mean, 1.25);
}

#[test]
fn two_var_fit_chosen_from_the_list() {
    let mut h = app();
    h.tap_softkey("2Var");
    assert_eq!(h.app.mode(), Mode::Two);
    h.app.set_column(0, &[1.0, 2.0, 3.0, 4.0]);
    h.app.set_column(1, &[2.0, 4.0, 8.0, 16.0]);
    h.press(Key::Symb);
    // Fit is the third field; Exponential is the third option.
    h.keys(&[Key::Enter, Key::Down, Key::Down, Key::Enter, Key::Down, Key::Down, Key::Enter, Key::Esc]);
    let m = h.app.model(0).unwrap();
    assert_eq!(m.fit, Fit::Exponential);
    assert!((m.coef[0] - 2f64.ln()).abs() < 1e-9 && (m.coef[1] - 1.0).abs() < 1e-9);
    assert!((m.r2 - 1.0).abs() < 1e-12);
}

#[test]
fn shift_symb_switches_the_mode_and_each_mode_keeps_its_data() {
    let mut h = app();
    enter(&mut h, &["5"]);
    h.keys(&[Key::Shift, Key::Symb, Key::Enter, Key::Down, Key::Enter, Key::Esc]);
    assert_eq!(h.app.mode(), Mode::Two);
    assert!(h.app.column(0).is_empty());
    h.app.set_mode(Mode::One);
    assert_eq!(h.app.column(0), [5.0]);
}

#[test]
fn plot_traces_histogram_bins_and_scatter_points() {
    let mut h = app();
    h.app.set_column(0, &[1.0, 2.0, 2.0, 3.0, 9.0]);
    h.press(Key::Plot);
    assert_eq!(h.app.view(), View::Plot);
    assert!(!h.app.softkeys_shown(), "full screen");
    h.press(Key::Enter);
    let first = h.app.traced().unwrap();
    assert!(first.starts_with("H1  [") && first.ends_with("n = 1"), "{first}");
    h.press(Key::Right);
    assert!(h.app.traced().unwrap().ends_with("n = 2"));
    h.press(Key::Esc);
    assert!(h.app.traced().is_none());

    h.app.set_mode(Mode::Two);
    h.app.set_column(0, &[3.0, 1.0, 2.0]);
    h.app.set_column(1, &[6.0, 2.0, 4.0]);
    h.app.autoscale();
    h.press(Key::Enter);
    assert_eq!(h.app.traced().unwrap(), "S1  (1, 2)  fit 2");
    h.press(Key::Right);
    assert_eq!(h.app.traced().unwrap(), "S1  (2, 4)  fit 4");
    let w = h.app.window();
    assert!(w.xmin < 1.0 && w.xmax > 3.0 && w.ymin < 2.0 && w.ymax > 6.0);
}

#[test]
fn plot_setup_sets_the_bins() {
    let mut h = app();
    h.app.set_column(0, &[1.0, 2.0, 3.0]);
    h.press(Key::Plot);
    // H Width: 5.
    h.keys(&[Key::Shift, Key::Plot, Key::Enter, Key::Backspace, Key::Backspace, Key::Backspace, Key::D5, Key::Enter]);
    h.press(Key::Plot);
    h.press(Key::Enter);
    assert!(h.app.traced().unwrap().ends_with("n = 3"), "{:?}", h.app.traced());
}

#[test]
fn save_and_load_csv() {
    let fs = prisme_sdk::fs::shared();
    let mut h = Harness::new(Stats::new(fs.clone()));
    h.app.set_column(0, &[1.5, 2.0]);
    h.app.set_column(2, &[7.0]);
    h.app.data_command("save");
    assert_eq!(fs.borrow().read("/home/user/stats-1var.csv").unwrap(), "D1,D2,D3\n1.5,,7\n2,,\n");
    h.app.data_command("clear-all");
    assert!(h.app.column(0).is_empty());
    // Through the >Data menu: the last item loads the file.
    h.tap_softkey(">Data");
    h.press(Key::D6);
    assert_eq!((h.app.column(0), h.app.column(2)), (&[1.5, 2.0][..], &[7.0][..]));
}

#[test]
fn a_shared_list_loads_into_a_column() {
    let fs = prisme_sdk::fs::shared();
    let mut h = Harness::new(Stats::new(fs));
    h.sys.lists[2] = vec![4.0, 5.0, 6.0];
    // >Data: sort ×2, clear ×2, save, then L2 (no CSV file yet).
    h.tap_softkey(">Data");
    h.press(Key::D6);
    assert_eq!(h.app.column(0), [4.0, 5.0, 6.0]);
}

#[test]
fn esc_leaves_and_clear_empties_the_column() {
    let mut h = app();
    h.app.set_column(0, &[1.0]);
    assert!(h.app.clear(&mut h.sys.clone()));
    assert!(h.app.column(0).is_empty());
    h.press(Key::Esc); // the "cleared" note
    h.press(Key::Esc);
    assert!(h.exited());
}

#[test]
fn a_tap_on_the_line_being_typed_puts_the_cursor_there() {
    let mut h = app();
    h.keys(&[Key::D1, Key::D2]);
    // After the "D1(1)=" prefix, between the 1 and the 2.
    let x = LEFT + font::advance("D1(1)=") + 4 + font::advance("1");
    assert_eq!(h.tap(x as u16, (BOTTOM - prisme_sdk::ui::HELP_H + 3) as u16), AppAction::Redraw);
    h.keys(&[Key::D5, Key::Enter]);
    assert_eq!(h.app.column(0), [152.0]);
}

#[test]
fn a_pinch_zooms_the_axis_the_fingers_spread_along() {
    let mut h = app();
    h.press(Key::Plot);
    let w0 = h.app.window();
    let spans = |h: &Harness<Stats>| {
        let w = h.app.window();
        (w.xmax - w.xmin, w.ymax - w.ymin)
    };
    let (sx, sy) = spans(&h);
    let pinch = |spread| Event::Pinch { x: 160, y: 120, scale_milli: 2000, spread, change: (0, 0) };
    h.event(pinch((80, 0))); // side by side: x only
    assert_eq!(spans(&h), (sx / 2.0, sy));
    h.event(pinch((0, 80))); // one above the other: y only
    assert_eq!(spans(&h), (sx / 2.0, sy / 2.0));
    h.event(pinch((60, 60))); // diagonal: both
    assert_eq!(spans(&h), (sx / 4.0, sy / 4.0));
    assert_ne!(h.app.window(), w0);
}
