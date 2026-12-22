//! The template's tests: the SDK's harness drives the app as the launcher would.

use prisme_app_template::Units;
use prisme_sdk::prelude::*;
use prisme_sdk::testing::Harness;

#[test]
fn typing_a_value_converts_it() {
    let mut h = Harness::new(Units::new());
    h.press(Key::Esc); // clear the 1 it starts with
    h.keys(&[Key::D1, Key::D0]);
    assert_eq!(h.app.result(0), "6.21371192237 mi");
    assert_eq!(h.app.result(5), "50 °F");
    h.golden("tests/golden/units.png");
}

#[test]
fn enter_takes_a_result_and_swap_turns_around() {
    let mut h = Harness::new(Units::new());
    h.keys(&[Key::Down, Key::Enter]); // 1 m = 3.28... ft: the value is now 3.28...
    assert!(h.app.result(1).starts_with("10.76"), "{}", h.app.result(1));
    h.tap_softkey("swap");
    assert_eq!(h.app.result(1), "1 m", "ft back to m");
    h.sys.theme = DARK;
    h.golden("tests/golden/units-swapped-dark.png");
}

#[test]
fn errors_show_and_esc_clears_then_leaves() {
    let mut h = Harness::new(Units::new());
    h.press(Key::Plus); // "1+": incomplete
    assert_eq!(h.app.result(0), "");
    assert_eq!(h.app.help(&h.sys), None, "the error line replaces the help");
    h.golden("tests/golden/units-error.png");
    h.press(Key::Esc);
    assert!(!h.exited(), "the first Esc clears the value");
    h.press(Key::Esc);
    assert!(h.exited());
}

#[test]
fn a_tap_selects_a_line_then_picks_it() {
    let mut h = Harness::new(Units::new());
    let y = (TOP + 36 + 3 * ROW + 4) as u16; // the fourth line, kg → lb
    h.tap(100, y);
    h.tap(100, y);
    assert!(h.app.result(3).starts_with("4.86"), "{}", h.app.result(3));
    h.tap(300, 232); // "back"
    assert!(h.exited());
}
