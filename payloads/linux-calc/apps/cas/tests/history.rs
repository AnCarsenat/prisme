//! The CAS history in Textbook and Algebraic entry: Shift+Backspace clears, a drag scrolls, a
//! tap chooses an entry and Enter puts it on the line at the cursor.

use prisme_cas::{Cas, Settings};
use prisme_cas_app::CasApp;
use prisme_hal::{Event, Key, TouchPhase};
use prisme_ui::{App, AppAction, Entry, System, CONTENT};

const LINE: i32 = prisme_ui::font::ROW;

/// Answers `n` with `1/x^n`, and `0` with an error.
struct Fake;

impl Cas for Fake {
    fn eval(&mut self, input: &str, _: Settings) -> Result<String, String> {
        match input {
            "0" => Err("Division by 0".into()),
            n => Ok(format!("1/x^{n}")),
        }
    }
    fn name(&self) -> String {
        "fake".into()
    }
}

const DIGITS: [Key; 10] = [Key::D0, Key::D1, Key::D2, Key::D3, Key::D4, Key::D5, Key::D6, Key::D7, Key::D8, Key::D9];

fn press(c: &mut CasApp, sys: &mut System, keys: &[Key]) {
    for &k in keys {
        c.handle(Event::Key { key: k, pressed: true }, sys);
    }
}

fn enter_number(c: &mut CasApp, sys: &mut System, n: u32) {
    let keys: Vec<Key> = n.to_string().bytes().map(|d| DIGITS[(d - b'0') as usize]).collect();
    press(c, sys, &keys);
    press(c, sys, &[Key::Enter]);
}

fn touch(c: &mut CasApp, sys: &mut System, x: i32, y: i32, phase: TouchPhase) -> AppAction {
    c.handle(Event::Touch { x: x as u16, y: y as u16, phase }, sys)
}

fn tap(c: &mut CasApp, sys: &mut System, x: i32, y: i32) -> AppAction {
    touch(c, sys, x, y, TouchPhase::Down);
    touch(c, sys, x, y, TouchPhase::Up)
}

fn drag(c: &mut CasApp, sys: &mut System, y: i32, to: &[i32]) -> AppAction {
    touch(c, sys, 100, y, TouchPhase::Down);
    for &t in to {
        touch(c, sys, 100, t, TouchPhase::Move);
    }
    touch(c, sys, 100, *to.last().unwrap(), TouchPhase::Up)
}

/// One-line history display, so each entry is two text rows.
fn cas(entry: Entry, answers: &[u32]) -> (CasApp, System) {
    let mut c = CasApp::new(Box::new(Fake));
    let mut s = System { entry, textbook: false, ..System::default() };
    for &n in answers {
        enter_number(&mut c, &mut s, n);
    }
    (c, s)
}

const ENTRY_H: i32 = 2 * LINE + 3;
const BOTH: [Entry; 2] = [Entry::Textbook, Entry::Algebraic];

#[test]
fn shift_backspace_empties_the_line_then_clears_the_history() {
    for entry in BOTH {
        let (mut c, mut s) = cas(entry, &[2, 3]);
        press(&mut c, &mut s, &[Key::D1, Key::D2, Key::Backspace]);
        assert_eq!(c.line(), "1", "{entry:?}: plain Backspace deletes one character");
        press(&mut c, &mut s, &[Key::Shift, Key::Backspace]);
        assert_eq!((c.line().as_str(), c.history_len()), ("", 2), "{entry:?}");
        press(&mut c, &mut s, &[Key::Shift, Key::Backspace]);
        assert_eq!(c.history_len(), 0, "{entry:?}: an empty line: the history goes");
        // A chosen entry: the history goes, the line stays.
        let (mut c, mut s) = cas(entry, &[2, 3]);
        press(&mut c, &mut s, &[Key::D9, Key::Up, Key::Shift, Key::Backspace]);
        assert_eq!((c.history_len(), c.selected(), c.line().as_str()), (0, None, "9"), "{entry:?}");
    }
}

#[test]
fn a_tap_chooses_and_enter_inserts_at_the_cursor() {
    for entry in BOTH {
        let (mut c, mut s) = cas(entry, &[2, 3]);
        let bottom = c.history_bottom();
        // "x+|*y" with the cursor after the +.
        press(&mut c, &mut s, &[Key::Xttn, Key::Plus, Key::Multiply, Key::D5, Key::Left, Key::Left]);
        tap(&mut c, &mut s, 10, bottom - 2 * ENTRY_H + 2); // the entry 2
        assert_eq!(c.selected(), Some((0, false)), "{entry:?}");
        press(&mut c, &mut s, &[Key::Enter]);
        assert_eq!((c.selected(), c.history_len()), (None, 2), "{entry:?}: nothing evaluated");
        assert_eq!(c.line(), "x+2*5", "{entry:?}");
        press(&mut c, &mut s, &[Key::Minus]);
        assert_eq!(c.line(), "x+2-*5", "{entry:?}: the cursor is after what went in");
    }
}

#[test]
fn an_answer_goes_in_as_2d_in_textbook_entry() {
    // 1/x^3: a fraction with an exponent; its line form brackets the denominator.
    let (mut c, mut s) = cas(Entry::Textbook, &[3]);
    let y = c.history_bottom() - 2;
    tap(&mut c, &mut s, 300, y);
    assert_eq!(c.selected(), Some((0, true)));
    press(&mut c, &mut s, &[Key::Enter]);
    assert_eq!(c.line(), "1/(x^3)");
    let (mut c, mut s) = cas(Entry::Algebraic, &[3]);
    let y = c.history_bottom() - 2;
    tap(&mut c, &mut s, 300, y);
    press(&mut c, &mut s, &[Key::Enter]);
    assert_eq!(c.line(), "1/x^3", "one line: as the engine wrote it");
}

#[test]
fn a_tap_on_an_error_chooses_its_entry() {
    let (mut c, mut s) = cas(Entry::Algebraic, &[0]);
    let y = c.history_bottom() - 2;
    tap(&mut c, &mut s, 300, y);
    assert_eq!(c.selected(), Some((0, false)));
}

#[test]
fn a_tap_on_the_line_leaves_the_history() {
    for entry in BOTH {
        let (mut c, mut s) = cas(entry, &[2]);
        press(&mut c, &mut s, &[Key::Up]);
        let line_y = CONTENT.top_left.y + CONTENT.size.height as i32 - LINE + 2;
        assert_eq!(tap(&mut c, &mut s, 8, line_y), AppAction::Redraw);
        assert_eq!(c.selected(), None, "{entry:?}");
    }
}

#[test]
fn a_drag_scrolls_and_a_tap_then_chooses_what_is_under_the_finger() {
    let answers: Vec<u32> = (1..=20).collect();
    for entry in BOTH {
        let (mut c, mut s) = cas(entry, &answers);
        let bottom = c.history_bottom();
        let max = 20 * ENTRY_H - (bottom - CONTENT.top_left.y);
        assert_eq!(drag(&mut c, &mut s, 50, &[55, 50 + 3 * ENTRY_H]), AppAction::None);
        assert_eq!((c.scrolled(), c.selected()), (3 * ENTRY_H, None), "{entry:?}: a drag is not a tap");
        tap(&mut c, &mut s, 300, bottom - 2);
        assert_eq!(c.selected(), Some((16, true)), "{entry:?}: the answer to 17");
        // Bounded both ways.
        for _ in 0..3 {
            drag(&mut c, &mut s, 20, &[100, 220]);
        }
        assert_eq!(c.scrolled(), max, "{entry:?}");
        for _ in 0..3 {
            drag(&mut c, &mut s, 220, &[100, 20]);
        }
        assert_eq!(c.scrolled(), 0, "{entry:?}");
        // ↑ to the oldest scrolls to it; typing shows the newest again.
        for _ in 0..20 {
            press(&mut c, &mut s, &[Key::Up]);
        }
        assert_eq!((c.selected(), c.scrolled()), (Some((0, true)), max), "{entry:?}");
        press(&mut c, &mut s, &[Key::Esc, Key::D1]);
        assert_eq!(c.scrolled(), 0, "{entry:?}");
    }
}

#[test]
fn clearing_resets_the_scroll() {
    let answers: Vec<u32> = (1..=20).collect();
    let (mut c, mut s) = cas(Entry::Algebraic, &answers);
    drag(&mut c, &mut s, 50, &[150]);
    assert!(c.scrolled() > 0);
    c.clear(&mut s); // Shift+Esc
    assert_eq!((c.history_len(), c.scrolled()), (0, 0));
}

#[test]
fn backspace_deletes_the_chosen_entry() {
    for entry in BOTH {
        // The middle one: the older one is chosen, on the same side.
        let (mut c, mut s) = cas(entry, &[2, 3, 4]);
        press(&mut c, &mut s, &[Key::Up, Key::Up]);
        assert_eq!(c.selected(), Some((1, true)), "{entry:?}");
        press(&mut c, &mut s, &[Key::Backspace]);
        assert_eq!(c.history_inputs(), ["2", "4"], "{entry:?}");
        assert_eq!(c.selected(), Some((0, true)), "{entry:?}");
        // The oldest: the newer one is chosen.
        press(&mut c, &mut s, &[Key::Backspace]);
        assert_eq!((c.history_inputs(), c.selected()), (vec!["4"], Some((0, true))), "{entry:?}");
        // The last one: the keys go back to the line.
        press(&mut c, &mut s, &[Key::Backspace]);
        assert_eq!((c.history_len(), c.selected(), c.scrolled()), (0, None, 0), "{entry:?}");
        press(&mut c, &mut s, &[Key::D5, Key::Enter]);
        assert_eq!(c.last(), Some(&Ok("1/x^5".into())), "{entry:?}");
    }
}

#[test]
fn backspace_on_the_newest_entry_chooses_the_older_one_off_an_error_answer() {
    for entry in BOTH {
        let (mut c, mut s) = cas(entry, &[0, 3]);
        let bottom = c.history_bottom();
        tap(&mut c, &mut s, 300, bottom - 2); // the answer 1/x^3
        assert_eq!(c.selected(), Some((1, true)), "{entry:?}");
        press(&mut c, &mut s, &[Key::Backspace]);
        assert_eq!(c.history_inputs(), ["0"], "{entry:?}");
        assert_eq!(c.selected(), Some((0, false)), "{entry:?}: an error is not an answer to choose");
        assert_eq!(c.last(), Some(&Err("Division by 0".into())), "{entry:?}: the newest left");
        // Enter on an empty line repeats the newest entry left.
        press(&mut c, &mut s, &[Key::Esc, Key::Enter]);
        assert_eq!(c.history_inputs(), ["0", "0"], "{entry:?}");
    }
}
