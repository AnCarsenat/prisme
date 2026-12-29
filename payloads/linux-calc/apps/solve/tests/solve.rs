use prisme_sdk::prelude::*;
use prisme_sdk::testing::Harness;
use prisme_solve::linear::Solution;
use prisme_solve::{Page, Solve, View};

/// The G2 keys that type `s`.
fn keys_for(s: &str) -> Vec<Key> {
    const DIGITS: [Key; 10] =
        [Key::D0, Key::D1, Key::D2, Key::D3, Key::D4, Key::D5, Key::D6, Key::D7, Key::D8, Key::D9];
    let mut out = Vec::new();
    for c in s.chars() {
        let k = match c {
            '0'..='9' => DIGITS[c as usize - '0' as usize],
            '+' => Key::Plus,
            '-' => Key::Minus,
            '*' => Key::Multiply,
            '/' => Key::Divide,
            '^' => Key::Pow,
            '.' => Key::Dot,
            '=' => {
                out.push(Key::Shift);
                Key::Dot
            }
            c if c.is_ascii_lowercase() => {
                out.extend([Key::Shift, Key::Alpha]);
                Key::for_alpha(c).unwrap()
            }
            c if c.is_ascii_uppercase() => {
                out.push(Key::Alpha);
                Key::for_alpha(c.to_ascii_lowercase()).unwrap()
            }
            c => panic!("no key for {c:?}"),
        };
        out.push(k);
    }
    out
}

fn type_line(h: &mut Harness<Solve>, s: &str) {
    h.keys(&keys_for(s));
    h.press(Key::Enter);
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-9 * b.abs().max(1.0)
}

/// The value of variable `name` as the app shows it.
fn value(h: &Harness<Solve>, name: &str) -> f64 {
    h.app.value(name, &h.sys)
}

/// Select variable `name` in the Num view, with ↓.
fn select(h: &mut Harness<Solve>, name: &str) {
    for _ in 0..h.app.variables().len() {
        if h.app.selected_variable().as_deref() == Some(name) {
            return;
        }
        h.press(Key::Down);
    }
    assert_eq!(h.app.selected_variable().as_deref(), Some(name), "in {:?}", h.app.variables());
}

#[test]
fn typed_equations_are_checked_and_listed() {
    let mut h = Harness::new(Solve::new());
    type_line(&mut h, "X^2=A");
    type_line(&mut h, "V=L*W*H");
    assert_eq!(h.app.equation(0), "X^2=A");
    assert!(h.app.checked(0) && h.app.checked(1));
    // A typo shows its error and is not checked.
    type_line(&mut h, "2*=3");
    assert!(!h.app.checked(2));
    h.press(Key::Up);
    h.golden("tests/golden/solve-symb.png");
    h.tap_softkey("check"); // E2 off
    assert!(!h.app.checked(1));
    h.press(Key::Num);
    assert_eq!(h.app.view(), View::Num);
    assert_eq!(h.app.variables(), ["A", "x"]);
}

#[test]
fn solves_for_the_selected_variable_and_stores_it_for_calc() {
    let mut h = Harness::new(Solve::new());
    h.app.set_equation(0, "V=L*W*H");
    h.sys.vars[(b'L' - b'A') as usize] = Some(2.0);
    h.sys.vars[(b'W' - b'A') as usize] = Some(3.0);
    h.press(Key::Num);
    select(&mut h, "H");
    // Typing over a value sets it.
    type_line(&mut h, "4");
    assert_eq!(h.sys.var("H"), Some(4.0));
    select(&mut h, "V");
    h.tap_softkey("Solve");
    assert_eq!(h.app.result(), Some("Zero"));
    assert_eq!(h.sys.var("V"), Some(24.0), "stored in the Home variable");
    // And back: V = 30, solve for W.
    type_line(&mut h, "30");
    select(&mut h, "W");
    h.tap_softkey("Solve");
    assert!(close(h.sys.var("W").unwrap(), 3.75));
    h.golden("tests/golden/solve-num.png");
}

#[test]
fn reports_extremum_and_no_solution_like_hp() {
    let mut h = Harness::new(Solve::new());
    h.app.set_equation(0, "X^2+1=0");
    h.press(Key::Num);
    type_line(&mut h, "3");
    h.tap_softkey("Solve");
    assert_eq!(h.app.result(), Some("Extremum"));
    assert!(value(&h, "x").abs() < 1e-6);
    h.golden("tests/golden/solve-extremum.png");

    h.app.set_equation(0, "sqrt(X)+1");
    h.tap_softkey("Solve");
    assert_eq!(h.app.result(), Some("No solution found"));

    h.app.set_equation(0, "1/X");
    h.tap_softkey("Solve");
    assert_eq!(h.app.result(), Some("Sign reversal"));
}

#[test]
fn the_guess_picks_the_root_and_the_angle_mode_counts() {
    let mut h = Harness::new(Solve::new());
    h.sys.angle = Angle::Deg;
    h.app.set_equation(0, "sin(X)=0.5");
    h.press(Key::Num);
    type_line(&mut h, "140");
    h.tap_softkey("Solve");
    assert!(close(value(&h, "x"), 150.0), "{}", value(&h, "x"));
    type_line(&mut h, "10");
    h.tap_softkey("Solve");
    assert_eq!(value(&h, "x"), 30.0);
    // Small letters are variables too, kept by the app.
    h.sys.angle = Angle::Rad;
    h.app.set_equation(0, "k*X=6");
    h.press(Key::Num);
    assert_eq!(h.app.variables(), ["x", "k"]);
    select(&mut h, "k");
    type_line(&mut h, "2");
    select(&mut h, "x");
    h.tap_softkey("Solve");
    assert_eq!(value(&h, "x"), 3.0);
}

#[test]
fn solves_a_system_for_as_many_unknowns_as_equations() {
    let mut h = Harness::new(Solve::new());
    h.app.set_equation(0, "X^2+Y^2=25");
    h.app.set_equation(1, "Y=X+1");
    h.press(Key::Num);
    type_line(&mut h, "2"); // X
    h.press(Key::Down);
    type_line(&mut h, "2"); // Y
    h.tap_softkey("Solve");
    assert_eq!(h.app.result(), Some("Zero"));
    assert!(close(value(&h, "x"), 3.0) && close(value(&h, "y"), 4.0));
    // With a third variable, the unknowns must be marked.
    h.app.set_equation(1, "Y=X+B");
    h.sys.vars[1] = Some(1.0);
    h.press(Key::Num);
    h.tap_softkey("Solve");
    assert_eq!(h.app.result(), Some("Mark 2 unknowns for 2 equations"));
    select(&mut h, "x");
    h.tap_softkey("unknown");
    select(&mut h, "B");
    h.tap_softkey("unknown");
    select(&mut h, "y");
    type_line(&mut h, "3");
    h.tap_softkey("Solve");
    // From X = 3: X = 4 (X² = 16), B = 3 − 4.
    assert!(close(value(&h, "x"), 4.0), "{}", value(&h, "x"));
    assert!(close(h.sys.var("B").unwrap(), -1.0));
    h.golden("tests/golden/solve-system.png");
}

#[test]
fn linear_system_three_by_three() {
    let mut h = Harness::new(Solve::new());
    h.tap_softkey("linear");
    assert_eq!(h.app.page(), Page::Linear);
    assert_eq!(h.app.size(), 3);
    // HP's example, typed row by row: Enter moves on to the next cell.
    for row in [["6", "9", "6", "5"], ["7", "10", "8", "10"], ["6", "4", "0", "6"]] {
        for c in row {
            type_line(&mut h, c);
        }
    }
    let Ok(Solution::One(x)) = h.app.linear_solution(&h.sys) else { panic!() };
    let back = [6.0 * x[0] + 9.0 * x[1] + 6.0 * x[2], 7.0 * x[0] + 10.0 * x[1] + 8.0 * x[2], 6.0 * x[0] + 4.0 * x[1]];
    assert!(back.iter().zip([5.0, 10.0, 6.0]).all(|(a, b)| close(*a, b)), "{x:?}");
    h.golden("tests/golden/solve-linear.png");
    h.press(Key::Enter);
    h.golden("tests/golden/solve-linear-edit.png");
    h.press(Key::Esc);
    h.press(Key::Esc);
    assert!(h.exited());
}

#[test]
fn linear_system_none_infinite_and_expressions() {
    let mut h = Harness::new(Solve::new());
    h.tap_softkey("linear");
    h.tap_softkey("2×2");
    for (r, c, s) in [(0, 0, "1"), (0, 1, "1"), (0, 2, "1"), (1, 0, "2"), (1, 1, "2"), (1, 2, "3")] {
        h.app.set_cell(r, c, s);
    }
    assert_eq!(h.app.linear_solution(&h.sys), Ok(Solution::None));
    h.golden("tests/golden/solve-linear-none.png");
    h.app.set_cell(1, 2, "2");
    assert_eq!(h.app.linear_solution(&h.sys), Ok(Solution::Infinite));
    // Expressions, with the Home variables.
    h.sys.vars[0] = Some(4.0);
    h.app.set_cell(1, 0, "sqrt(A)+1");
    h.app.set_cell(1, 2, "2*pi");
    let Ok(Solution::One(x)) = h.app.linear_solution(&h.sys) else { panic!() };
    assert!(close(x[0] + x[1], 1.0) && close(3.0 * x[0] + 2.0 * x[1], 2.0 * std::f64::consts::PI));
    h.app.set_cell(0, 0, "2*");
    assert!(h.app.linear_solution(&h.sys).is_err());
}

#[test]
fn linear_system_six_by_six_dark() {
    let mut h = Harness::new(Solve::new()).dark();
    h.tap_softkey("linear");
    h.tap_softkey(">size");
    h.golden("tests/golden/solve-linear-size-menu.png");
    h.press(Key::D5); // the fifth line: 6×6
    assert_eq!(h.app.size(), 6);
    for r in 0..6 {
        for c in 0..6 {
            h.app.set_cell(
                r,
                c,
                if r == c {
                    "4"
                } else if c == r + 1 {
                    "1"
                } else {
                    ""
                },
            );
        }
        h.app.set_cell(r, 6, &format!("{}", r + 1));
    }
    assert!(matches!(h.app.linear_solution(&h.sys), Ok(Solution::One(_))));
    h.golden("tests/golden/solve-linear-6-dark.png");
}

#[test]
fn views_and_pages_by_key_and_touch() {
    let mut h = Harness::new(Solve::new());
    assert_eq!(h.app.view(), View::Symb);
    h.press(Key::Num);
    h.golden("tests/golden/solve-num-empty.png");
    h.press(Key::Symb);
    // Tap E1, tap it again to edit.
    h.tap(100, 22);
    h.tap(100, 22);
    h.keys(&keys_for("X-1"));
    h.golden("tests/golden/solve-symb-edit.png");
    h.tap_softkey("ok");
    assert_eq!(h.app.equation(0), "X-1");
    // The box unchecks it.
    h.tap(12, 22);
    assert!(!h.app.checked(0));
    // Shift+Esc (the launcher's Clear) empties the list.
    assert!(h.app.clear(&mut h.sys));
    assert_eq!(h.app.equation(0), "");
}

#[test]
fn a_tap_in_an_equation_puts_the_cursor_there() {
    let mut h = Harness::new(Solve::new());
    h.app.set_equation(0, "X=A");
    let lx = 22 + font::width("E1:") + 5;
    let y = (TOP + 5) as u16;
    // E1 is selected: a tap after the X edits it with the cursor there.
    h.tap((lx + font::advance("X")) as u16, y);
    h.press(Key::Square);
    // While typing, a tap at the start of the line moves the cursor there.
    assert_eq!(h.tap(lx as u16, y), AppAction::Redraw);
    h.keys(&[Key::D2, Key::Enter]);
    assert_eq!(h.app.equation(0), "2X^2=A");
}
