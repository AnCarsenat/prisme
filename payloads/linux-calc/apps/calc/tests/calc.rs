use prisme_calc::Calc;
use prisme_hal::{Event, Key};
use prisme_ui::{Angle, App, AppAction, Entry, System};

fn press(c: &mut Calc, sys: &mut System, keys: &[Key]) {
    for &k in keys {
        c.handle(Event::Key { key: k, pressed: true }, sys);
    }
}

fn rpn() -> (Calc, System) {
    (Calc::new(), System { entry: Entry::Rpn, ..System::default() })
}

#[test]
fn rpn_add_pow_and_functions() {
    let (mut c, mut s) = rpn();
    press(&mut c, &mut s, &[Key::D3, Key::Enter, Key::D4, Key::Plus]);
    assert_eq!(c.stack(), [7.0]);
    press(&mut c, &mut s, &[Key::D2, Key::Enter, Key::D1, Key::D0, Key::Pow]);
    assert_eq!(c.stack(), [7.0, 1024.0]);
    s.angle = Angle::Deg;
    press(&mut c, &mut s, &[Key::D3, Key::D0, Key::Sin]);
    assert!((c.stack()[2] - 0.5).abs() < 1e-12, "30 SIN in degrees");
    press(&mut c, &mut s, &[Key::Shift, Key::Sin]);
    assert!((c.stack()[2] - 30.0).abs() < 1e-9, "Shift SIN = ASIN");
}

#[test]
fn rpn_enter_dups_backspace_drops_neg_flips() {
    let (mut c, mut s) = rpn();
    press(&mut c, &mut s, &[Key::D5, Key::Enter, Key::Enter]);
    assert_eq!(c.stack(), [5.0, 5.0], "Enter on an empty line duplicates");
    press(&mut c, &mut s, &[Key::Backspace]);
    assert_eq!(c.stack(), [5.0], "Backspace on an empty line drops");
    press(&mut c, &mut s, &[Key::D2, Key::Neg, Key::Enter]);
    assert_eq!(c.stack(), [5.0, -2.0], "+/- changes the sign while typing");
    press(&mut c, &mut s, &[Key::Neg]);
    assert_eq!(c.stack(), [5.0, 2.0], "+/- on level 1");
}

#[test]
fn rpn_soft_keys_and_errors() {
    let (mut c, mut s) = rpn();
    press(&mut c, &mut s, &[Key::D1, Key::Enter, Key::D2, Key::Enter]);
    c.softkey(0, &mut s); // SWAP
    assert_eq!(c.stack(), [2.0, 1.0]);
    c.softkey(4, &mut s); // UNDO
    assert_eq!(c.stack(), [1.0, 2.0]);
    c.softkey(5, &mut s); // CLEAR
    assert!(c.stack().is_empty());
    press(&mut c, &mut s, &[Key::Plus]);
    assert!(c.stack().is_empty(), "too few arguments leaves the stack alone");
}

#[test]
fn rpn_typed_expressions_are_evaluated_and_pushed() {
    let (mut c, mut s) = rpn();
    // Shift 3 types "pi".
    press(&mut c, &mut s, &[Key::Shift, Key::D3, Key::Enter]);
    assert!((c.stack()[0] - std::f64::consts::PI).abs() < 1e-12);
}

#[test]
fn textbook_and_algebraic_evaluate_and_repeat() {
    let mut c = Calc::new();
    let mut s = System { angle: Angle::Deg, ..System::default() };
    assert_eq!(s.entry, Entry::Textbook);
    press(&mut c, &mut s, &[Key::Sin, Key::D3, Key::D0, Key::Enter]);
    assert_eq!(c.last_result(), Some(&Ok("0.5".into())));
    press(&mut c, &mut s, &[Key::D1, Key::Divide, Key::D0, Key::Enter]);
    assert_eq!(c.last_result(), Some(&Err("Division by 0 or overflow".into())));
    s.entry = Entry::Algebraic;
    press(&mut c, &mut s, &[Key::D2, Key::Multiply, Key::D2, Key::Enter, Key::Enter]);
    assert_eq!(c.last_result(), Some(&Ok("4".into())), "Enter on an empty line repeats the last entry");
}

#[test]
fn esc_leaves_when_the_line_is_empty() {
    let mut c = Calc::new();
    let mut s = System::default();
    press(&mut c, &mut s, &[Key::D1]);
    assert_eq!(c.handle(Event::Key { key: Key::Esc, pressed: true }, &mut s), AppAction::Redraw);
    assert_eq!(c.handle(Event::Key { key: Key::Esc, pressed: true }, &mut s), AppAction::Exit);
}

fn rpn_plus() -> (Calc, System) {
    (Calc::new(), System { entry: Entry::RpnPlus, ..System::default() })
}

#[test]
fn rpn_plus_empty_levels_are_zero() {
    let (mut c, mut s) = rpn_plus();
    press(&mut c, &mut s, &[Key::D5, Key::D5, Key::Minus]);
    assert_eq!(c.stack(), [-55.0], "55 - gives -55");
    // Strict RPN refuses the same thing.
    let (mut c, mut s) = rpn();
    press(&mut c, &mut s, &[Key::D5, Key::D5, Key::Minus]);
    assert_eq!(c.stack(), [55.0]);
}

#[test]
fn rpn_plus_timeline_goes_back_to_any_state() {
    let (mut c, mut s) = rpn_plus();
    // 3 Enter 4 +  ->  7, then 10 *  ->  70
    press(&mut c, &mut s, &[Key::D3, Key::Enter, Key::D4, Key::Plus, Key::D1, Key::D0, Key::Multiply]);
    assert_eq!(c.stack(), [70.0]);
    c.softkey(4, &mut s); // HIST opens the timeline on the newest step
    press(&mut c, &mut s, &[Key::Up, Key::Up, Key::Enter]); // the step after "+"
    assert_eq!(c.stack(), [7.0]);
    // Going back is itself a step: UNDO-like recovery through the timeline again.
    c.softkey(4, &mut s);
    press(&mut c, &mut s, &[Key::Up, Key::Enter]);
    assert_eq!(c.stack(), [70.0], "the later state is still reachable");
}

#[test]
fn toolbox_text_goes_into_the_current_input() {
    let mut c = Calc::new();
    let mut s = System { angle: Angle::Deg, ..System::default() };
    press(&mut c, &mut s, &[Key::Left]); // any key: Calc notes the entry mode (textbook)
    c.insert("sin()");
    press(&mut c, &mut s, &[Key::D3, Key::D0, Key::Enter]);
    assert_eq!(c.last_result(), Some(&Ok("0.5".into())));
}

#[test]
fn rpn_levels_show_expressions_and_brackets_type_normally() {
    let (mut c, mut s) = (Calc::new(), System { entry: Entry::Rpn, ..System::default() });
    let press = |c: &mut Calc, s: &mut System, keys: &[Key]| {
        for &k in keys {
            c.handle(Event::Key { key: k, pressed: true }, s);
        }
    };
    press(&mut c, &mut s, &[Key::D3, Key::Enter, Key::D4, Key::Plus]);
    assert_eq!(c.stack(), [7.0]);
    assert_eq!(c.exprs(), ["3+4"]);
    // Inside brackets, + types: (1+2) Enter pushes it as one level, then * combines.
    press(&mut c, &mut s, &[Key::Paren, Key::D1, Key::Plus, Key::D2, Key::Right, Key::Enter, Key::Multiply]);
    assert_eq!(c.stack(), [21.0]);
    assert_eq!(c.exprs(), ["(3+4)*(1+2)"]);
}

#[test]
fn home_variables_store_and_use() {
    let (mut c, mut s) = (Calc::new(), System { entry: Entry::Algebraic, ..System::default() });
    let cap = |ch: char| [Key::Alpha, Key::for_alpha(ch).unwrap()];
    // A:=5
    press(&mut c, &mut s, &cap('a'));
    c.insert(":=");
    press(&mut c, &mut s, &[Key::D5, Key::Enter]);
    assert_eq!(s.var("A"), Some(5.0));
    // 2A+1
    press(&mut c, &mut s, &[Key::D2]);
    press(&mut c, &mut s, &cap('a'));
    press(&mut c, &mut s, &[Key::Plus, Key::D1, Key::Enter]);
    assert_eq!(c.last_result(), Some(&Ok("11".into())));
    // 7 Sto B, with the Sto soft key (=>)
    press(&mut c, &mut s, &[Key::D7]);
    c.softkey(2, &mut s);
    press(&mut c, &mut s, &cap('b'));
    press(&mut c, &mut s, &[Key::Enter]);
    assert_eq!(s.var("B"), Some(7.0));
    assert_eq!(s.vars_set(), [("A".to_string(), 5.0), ("B".to_string(), 7.0)]);
    // a lowercase name is not a Home variable: a clear error, nothing stored.
    press(&mut c, &mut s, &[Key::Shift, Key::Alpha, Key::for_alpha('q').unwrap()]);
    c.insert(":=");
    press(&mut c, &mut s, &[Key::D1, Key::Enter]);
    assert!(matches!(c.last_result(), Some(Err(e)) if e.starts_with("Home variables are A to Z")));
}

/// A finger down and up at (x, y).
fn tap(c: &mut Calc, sys: &mut System, x: i32, y: i32) -> AppAction {
    use prisme_hal::TouchPhase;
    c.handle(Event::Touch { x: x as u16, y: y as u16, phase: TouchPhase::Down }, sys);
    c.handle(Event::Touch { x: x as u16, y: y as u16, phase: TouchPhase::Up }, sys)
}

/// The entry line's text row (the one-line entry is drawn there; the 2D one sits on it).
const LINE_Y: i32 = prisme_ui::CONTENT.top_left.y + prisme_ui::CONTENT.size.height as i32 - prisme_ui::font::ROW;

#[test]
fn a_tap_on_the_entry_line_puts_the_cursor_there() {
    // Between the 1 and the 2 of "12+3", in each entry mode; typing then goes there.
    let between = 6 + prisme_ui::font::advance("1");
    for entry in [Entry::Textbook, Entry::Algebraic] {
        let mut c = Calc::new();
        let mut s = System { entry, ..System::default() };
        press(&mut c, &mut s, &[Key::D1, Key::D2, Key::Plus, Key::D3]);
        assert_eq!(tap(&mut c, &mut s, between, LINE_Y + 2), AppAction::Redraw);
        press(&mut c, &mut s, &[Key::D9, Key::Enter]);
        assert_eq!(c.last_result(), Some(&Ok("195".into())), "{entry:?}: 192+3");
    }
    // RPN: after its "RPN" prefix.
    let (mut c, mut s) = rpn();
    press(&mut c, &mut s, &[Key::D1, Key::D2]);
    let x = 6 + prisme_ui::font::advance("RPN") + 4 + prisme_ui::font::advance("1");
    tap(&mut c, &mut s, x, LINE_Y + 2);
    press(&mut c, &mut s, &[Key::D9, Key::Enter]);
    assert_eq!(c.stack(), [192.0]);
}

#[test]
fn a_tap_above_the_entry_line_leaves_the_cursor() {
    let mut c = Calc::new();
    let mut s = System { entry: Entry::Algebraic, ..System::default() };
    press(&mut c, &mut s, &[Key::D1, Key::D2]);
    tap(&mut c, &mut s, 6, 60);
    press(&mut c, &mut s, &[Key::D3, Key::Enter]);
    assert_eq!(c.last_result(), Some(&Ok("123".into())));
}

#[test]
fn a_tap_in_a_textbook_fraction_goes_into_it() {
    use prisme_ui::mathinput::MathInput;
    // 1/2 + 1, then a tap on the left of the numerator and a 3: 31/2 + 1.
    let keys = [Key::D1, Key::Divide, Key::D2, Key::Right, Key::Plus, Key::D1];
    let mut c = Calc::new();
    let mut s = System::default();
    press(&mut c, &mut s, &keys);
    // The same expression, to know where the app draws it (on the line, growing upwards).
    let mut m = MathInput::new();
    for k in keys {
        m.key(k);
    }
    let (_, _, down) = m.metrics();
    let input_y = LINE_Y - 2;
    let ch = prisme_ui::font::CH;
    let base = (input_y + ch - 3).min(input_y + ch - down);
    let bar = base - ch / 3;
    tap(&mut c, &mut s, 6 + 4, bar - 3);
    press(&mut c, &mut s, &[Key::D3, Key::Enter]);
    assert_eq!(c.last_result(), Some(&Ok("16.5".into())), "the 3 went into the numerator");
}
