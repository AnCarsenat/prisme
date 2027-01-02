//! The history in Textbook and Algebraic entry: Shift+Backspace clears, a drag scrolls, a tap
//! chooses an entry and Enter puts it on the line at the cursor.

use prisme_calc::Calc;
use prisme_hal::{Event, Key, TouchPhase};
use prisme_ui::{App, AppAction, Entry, System, CONTENT};

const LINE: i32 = prisme_ui::font::ROW;

fn press(c: &mut Calc, sys: &mut System, keys: &[Key]) {
    for &k in keys {
        c.handle(Event::Key { key: k, pressed: true }, sys);
    }
}

fn touch(c: &mut Calc, sys: &mut System, x: i32, y: i32, phase: TouchPhase) -> AppAction {
    c.handle(Event::Touch { x: x as u16, y: y as u16, phase }, sys)
}

fn tap(c: &mut Calc, sys: &mut System, x: i32, y: i32) -> AppAction {
    touch(c, sys, x, y, TouchPhase::Down);
    touch(c, sys, x, y, TouchPhase::Up)
}

/// A finger down at `y`, moved to each of `to`, lifted at the last.
fn drag(c: &mut Calc, sys: &mut System, y: i32, to: &[i32]) -> AppAction {
    touch(c, sys, 100, y, TouchPhase::Down);
    for &t in to {
        touch(c, sys, 100, t, TouchPhase::Move);
    }
    touch(c, sys, 100, *to.last().unwrap(), TouchPhase::Up)
}

/// One-line history display (the Textbook display setting off), so each entry is two text
/// rows: the expression, then the result.
fn calc(entry: Entry) -> (Calc, System) {
    (Calc::new(), System { entry, textbook: false, ..System::default() })
}

const ENTRY_H: i32 = 2 * LINE + 3;

/// `2+3` then `6*7`: two entries.
fn two_entries(entry: Entry) -> (Calc, System) {
    let (mut c, mut s) = calc(entry);
    press(&mut c, &mut s, &[Key::D2, Key::Plus, Key::D3, Key::Enter]);
    press(&mut c, &mut s, &[Key::D6, Key::Multiply, Key::D7, Key::Enter]);
    (c, s)
}

/// Entries `1+1` up to `20+1`: more than a screen.
fn long_history(entry: Entry) -> (Calc, System) {
    let (mut c, mut s) = calc(entry);
    for n in 1..=20 {
        const DIGITS: [Key; 10] =
            [Key::D0, Key::D1, Key::D2, Key::D3, Key::D4, Key::D5, Key::D6, Key::D7, Key::D8, Key::D9];
        let digits: Vec<Key> = n.to_string().bytes().map(|d| DIGITS[(d - b'0') as usize]).collect();
        press(&mut c, &mut s, &digits);
        press(&mut c, &mut s, &[Key::Plus, Key::D1, Key::Enter]);
    }
    (c, s)
}

const BOTH: [Entry; 2] = [Entry::Textbook, Entry::Algebraic];

#[test]
fn shift_backspace_empties_the_line_then_clears_the_history() {
    for entry in BOTH {
        let (mut c, mut s) = two_entries(entry);
        press(&mut c, &mut s, &[Key::D1, Key::D2]);
        press(&mut c, &mut s, &[Key::Backspace]);
        assert_eq!(c.line(&s), "1", "{entry:?}: plain Backspace deletes one character");
        press(&mut c, &mut s, &[Key::Shift, Key::Backspace]);
        assert_eq!((c.line(&s).as_str(), c.history_len()), ("", 2), "{entry:?}: the line is emptied");
        press(&mut c, &mut s, &[Key::Shift, Key::Backspace]);
        assert_eq!(c.history_len(), 0, "{entry:?}: an empty line: the history goes");
        // Typing goes on normally: Shift was used up.
        press(&mut c, &mut s, &[Key::D4, Key::Enter]);
        assert_eq!(c.last_result(), Some(&Ok("4".into())), "{entry:?}");
    }
}

#[test]
fn shift_backspace_on_a_chosen_entry_clears_the_history_and_keeps_the_line() {
    for entry in BOTH {
        let (mut c, mut s) = two_entries(entry);
        press(&mut c, &mut s, &[Key::D9, Key::Up]);
        assert_eq!(c.selected(), Some((1, true)), "{entry:?}");
        press(&mut c, &mut s, &[Key::Shift]);
        assert_eq!(c.selected(), Some((1, true)), "{entry:?}: Shift keeps the entry chosen");
        press(&mut c, &mut s, &[Key::Backspace]);
        assert_eq!(c.history_len(), 0, "{entry:?}");
        assert_eq!(c.selected(), None, "{entry:?}");
        assert_eq!(c.line(&s), "9", "{entry:?}: what was typed stays");
    }
}

#[test]
fn shift_backspace_in_rpn_is_unchanged() {
    // RPN has no history: Shift+Backspace still deletes forward, and leaves the stack alone.
    let mut c = Calc::new();
    let mut s = System { entry: Entry::Rpn, ..System::default() };
    press(&mut c, &mut s, &[Key::D5, Key::Enter, Key::D1, Key::D2, Key::Left]);
    press(&mut c, &mut s, &[Key::Shift, Key::Backspace, Key::Enter]);
    assert_eq!(c.stack(), [5.0, 1.0]);
}

#[test]
fn a_tap_chooses_an_input_or_a_result() {
    for entry in BOTH {
        let (mut c, mut s) = two_entries(entry);
        let bottom = c.history_bottom(&s);
        // The newest entry, 6*7 = 42, sits just above the line; 2+3 = 5 above it.
        assert_eq!(tap(&mut c, &mut s, 300, bottom - 2), AppAction::Redraw);
        assert_eq!(c.selected(), Some((1, true)), "{entry:?}: on 42");
        tap(&mut c, &mut s, 10, bottom - ENTRY_H + 2);
        assert_eq!(c.selected(), Some((1, false)), "{entry:?}: on 6*7");
        tap(&mut c, &mut s, 10, bottom - 2 * ENTRY_H + 2);
        assert_eq!(c.selected(), Some((0, false)), "{entry:?}: on 2+3");
        // Above every entry: nothing chosen.
        tap(&mut c, &mut s, 10, CONTENT.top_left.y + 2);
        assert_eq!(c.selected(), None, "{entry:?}");
    }
}

#[test]
fn a_tap_on_an_error_chooses_its_input() {
    let (mut c, mut s) = calc(Entry::Algebraic);
    press(&mut c, &mut s, &[Key::D1, Key::Divide, Key::Enter]); // 1/ : an error
    let bottom = c.history_bottom(&s);
    tap(&mut c, &mut s, 300, bottom - 2);
    assert_eq!(c.selected(), Some((0, false)));
}

#[test]
fn enter_puts_the_chosen_entry_at_the_cursor() {
    for entry in BOTH {
        let (mut c, mut s) = two_entries(entry);
        let bottom = c.history_bottom(&s);
        // "1+|9": the cursor before the 9.
        press(&mut c, &mut s, &[Key::D1, Key::Plus, Key::Multiply, Key::D9, Key::Left, Key::Left]);
        tap(&mut c, &mut s, 300, bottom - 2); // 42
        press(&mut c, &mut s, &[Key::Enter]);
        assert_eq!(c.selected(), None, "{entry:?}: Enter leaves the history");
        assert_eq!(c.history_len(), 2, "{entry:?}: and evaluates nothing");
        assert_eq!(c.line(&s), "1+42*9", "{entry:?}: inserted, not replacing the line");
        press(&mut c, &mut s, &[Key::D0]);
        assert_eq!(c.line(&s), "1+420*9", "{entry:?}: the cursor is after what went in");
        // An input, then Enter evaluates the line.
        tap(&mut c, &mut s, 10, bottom - 2 * ENTRY_H + 2); // 2+3
        press(&mut c, &mut s, &[Key::Enter]);
        assert_eq!(c.line(&s), "1+4202+3*9", "{entry:?}");
        press(&mut c, &mut s, &[Key::Enter]);
        assert_eq!(c.last_result(), Some(&Ok("4230".into())), "{entry:?}");
    }
}

#[test]
fn textbook_entry_gets_the_chosen_entry_in_2d() {
    // 1/4 in the history; on the line it is a fraction again: ← goes into its denominator.
    let (mut c, mut s) = calc(Entry::Textbook);
    press(&mut c, &mut s, &[Key::D1, Key::Divide, Key::D4, Key::Enter]);
    let y = c.history_bottom(&s) - ENTRY_H + 2;
    tap(&mut c, &mut s, 10, y);
    assert_eq!(c.selected(), Some((0, false)));
    press(&mut c, &mut s, &[Key::Enter, Key::Left, Key::D5]);
    assert_eq!(c.line(&s), "1/45", "the 5 went into the denominator");
    // In Algebraic entry the same is one line: the 5 goes before the 4.
    let (mut c, mut s) = calc(Entry::Algebraic);
    press(&mut c, &mut s, &[Key::D1, Key::Divide, Key::D4, Key::Enter]);
    let y = c.history_bottom(&s) - ENTRY_H + 2;
    tap(&mut c, &mut s, 10, y);
    press(&mut c, &mut s, &[Key::Enter, Key::Left, Key::D5]);
    assert_eq!(c.line(&s), "1/54");
}

#[test]
fn a_tap_on_the_line_leaves_the_history() {
    for entry in BOTH {
        let (mut c, mut s) = two_entries(entry);
        press(&mut c, &mut s, &[Key::Up]);
        assert!(c.selected().is_some());
        let line_y = CONTENT.top_left.y + CONTENT.size.height as i32 - LINE + 2;
        assert_eq!(tap(&mut c, &mut s, 8, line_y), AppAction::Redraw);
        assert_eq!(c.selected(), None, "{entry:?}");
        press(&mut c, &mut s, &[Key::D7, Key::Enter]);
        assert_eq!(c.last_result(), Some(&Ok("7".into())), "{entry:?}: Enter evaluates the line");
    }
}

#[test]
fn a_drag_scrolls_the_history_and_is_not_a_tap() {
    for entry in BOTH {
        let (mut c, mut s) = long_history(entry);
        let room = c.history_bottom(&s) - CONTENT.top_left.y;
        let max = 20 * ENTRY_H - room;
        // Down by 30 px, in steps; the lift chooses nothing.
        assert_eq!(drag(&mut c, &mut s, 60, &[64, 75, 90]), AppAction::None);
        assert_eq!(c.scrolled(), 30, "{entry:?}");
        assert_eq!(c.selected(), None, "{entry:?}: a drag is not a tap");
        // As far as it goes, and no further.
        drag(&mut c, &mut s, 40, &[120, 200, 200 + 2 * max]);
        assert_eq!(c.scrolled(), max, "{entry:?}");
        // A small wobble does not scroll: it is a tap, and chooses the entry under it (which
        // comes fully into view).
        drag(&mut c, &mut s, 200, &[203]);
        assert!(c.selected().is_some(), "{entry:?}: within the slop: a tap");
        assert!((max - c.scrolled()).abs() < ENTRY_H, "{entry:?}");
        // Up: back to the newest.
        for _ in 0..3 {
            drag(&mut c, &mut s, 220, &[200, 120, 20]);
        }
        assert_eq!(c.scrolled(), 0, "{entry:?}");
    }
}

#[test]
fn a_wobbling_tap_still_chooses() {
    let (mut c, mut s) = two_entries(Entry::Algebraic);
    let y = c.history_bottom(&s) - 2;
    touch(&mut c, &mut s, 300, y, TouchPhase::Down);
    touch(&mut c, &mut s, 302, y - 3, TouchPhase::Move);
    touch(&mut c, &mut s, 302, y - 3, TouchPhase::Up);
    assert_eq!(c.selected(), Some((1, true)));
}

#[test]
fn a_tap_after_scrolling_chooses_what_is_under_the_finger() {
    for entry in BOTH {
        let (mut c, mut s) = long_history(entry);
        let bottom = c.history_bottom(&s);
        // Scrolled back by exactly three entries: 17+1 is now the lowest.
        drag(&mut c, &mut s, 50, &[50 + 3 * ENTRY_H]);
        assert_eq!(c.scrolled(), 3 * ENTRY_H);
        tap(&mut c, &mut s, 10, bottom - ENTRY_H + 2);
        assert_eq!(c.selected(), Some((16, false)), "{entry:?}");
        press(&mut c, &mut s, &[Key::Enter]);
        assert_eq!(c.line(&s), "17+1", "{entry:?}");
        // The history stays where it was, to choose another entry; typing shows the newest.
        assert_eq!(c.scrolled(), 3 * ENTRY_H, "{entry:?}");
        press(&mut c, &mut s, &[Key::Multiply]);
        assert_eq!(c.scrolled(), 0, "{entry:?}");
    }
}

#[test]
fn browsing_with_the_keys_scrolls_to_the_entry() {
    for entry in BOTH {
        let (mut c, mut s) = long_history(entry);
        let room = c.history_bottom(&s) - CONTENT.top_left.y;
        press(&mut c, &mut s, &[Key::Up]);
        assert_eq!(c.scrolled(), 0, "{entry:?}: the newest is on screen");
        for _ in 0..19 {
            press(&mut c, &mut s, &[Key::Up]);
        }
        assert_eq!(c.selected(), Some((0, true)), "{entry:?}");
        assert_eq!(c.scrolled(), 20 * ENTRY_H - room, "{entry:?}: the oldest is at the top");
        // Down past the newest leaves the history, back at the bottom.
        for _ in 0..20 {
            press(&mut c, &mut s, &[Key::Down]);
        }
        assert_eq!((c.selected(), c.scrolled()), (None, 0), "{entry:?}");
    }
}

#[test]
fn clearing_resets_the_scroll() {
    let (mut c, mut s) = long_history(Entry::Algebraic);
    drag(&mut c, &mut s, 50, &[150]);
    assert!(c.scrolled() > 0);
    press(&mut c, &mut s, &[Key::Shift, Key::Backspace]);
    assert_eq!((c.history_len(), c.scrolled()), (0, 0));
    // The clear soft key and HP's Shift+Esc (App::clear) too.
    let (mut c, mut s) = long_history(Entry::Algebraic);
    drag(&mut c, &mut s, 50, &[150]);
    c.clear(&mut s);
    assert_eq!((c.history_len(), c.scrolled()), (0, 0));
}

#[test]
fn rpn_ignores_drags_and_taps_above_the_line() {
    let mut c = Calc::new();
    let mut s = System { entry: Entry::Rpn, ..System::default() };
    press(&mut c, &mut s, &[Key::D5, Key::Enter, Key::D6, Key::Enter]);
    drag(&mut c, &mut s, 50, &[150]);
    tap(&mut c, &mut s, 10, 60);
    assert_eq!((c.scrolled(), c.selected()), (0, None));
    assert_eq!(c.stack(), [5.0, 6.0]);
}

/// `1+1`, `2+1`, `3+1`: three entries (results 2, 3, 4).
fn three_entries(entry: Entry) -> (Calc, System) {
    let (mut c, mut s) = calc(entry);
    for d in [Key::D1, Key::D2, Key::D3] {
        press(&mut c, &mut s, &[d, Key::Plus, Key::D1, Key::Enter]);
    }
    (c, s)
}

#[test]
fn backspace_deletes_a_middle_entry_and_chooses_the_older_one() {
    for entry in BOTH {
        let (mut c, mut s) = three_entries(entry);
        press(&mut c, &mut s, &[Key::Up, Key::Up]);
        assert_eq!(c.selected(), Some((1, true)), "{entry:?}: on 3");
        press(&mut c, &mut s, &[Key::Backspace]);
        assert_eq!(c.history_inputs(), ["1+1", "3+1"], "{entry:?}");
        assert_eq!(c.selected(), Some((0, true)), "{entry:?}: the older one, same side");
        assert_eq!(c.line(&s), "", "{entry:?}: the line is untouched");
    }
}

#[test]
fn backspace_on_the_oldest_entry_chooses_the_newer_one() {
    for entry in BOTH {
        let (mut c, mut s) = three_entries(entry);
        press(&mut c, &mut s, &[Key::Up, Key::Up, Key::Up, Key::Left]);
        assert_eq!(c.selected(), Some((0, false)), "{entry:?}");
        press(&mut c, &mut s, &[Key::Backspace]);
        assert_eq!(c.history_inputs(), ["2+1", "3+1"], "{entry:?}");
        assert_eq!(c.selected(), Some((0, false)), "{entry:?}: the newer one, on its input");
    }
}

#[test]
fn backspace_on_the_newest_entry_keeps_ans() {
    for entry in BOTH {
        let (mut c, mut s) = three_entries(entry);
        press(&mut c, &mut s, &[Key::Up, Key::Backspace]);
        assert_eq!(c.history_inputs(), ["1+1", "2+1"], "{entry:?}");
        assert_eq!(c.selected(), Some((1, true)), "{entry:?}");
        assert_eq!(c.last_result(), Some(&Ok("3".into())), "{entry:?}");
        // Ans is the last answer computed (4), not the newest one left.
        press(&mut c, &mut s, &[Key::Esc]);
        c.softkey(0, &mut s);
        press(&mut c, &mut s, &[Key::Enter]);
        assert_eq!(c.last_result(), Some(&Ok("4".into())), "{entry:?}: ans is still 4");
        // Enter on an empty line repeats the newest entry left.
        press(&mut c, &mut s, &[Key::Up, Key::Backspace, Key::Esc, Key::Enter]);
        assert_eq!(c.history_inputs(), ["1+1", "2+1", "2+1"], "{entry:?}");
    }
}

#[test]
fn deleting_every_entry_gives_the_keys_back_to_the_line() {
    for entry in BOTH {
        let (mut c, mut s) = three_entries(entry);
        press(&mut c, &mut s, &[Key::D9, Key::Up]);
        press(&mut c, &mut s, &[Key::Backspace, Key::Backspace, Key::Backspace]);
        assert_eq!((c.history_len(), c.selected(), c.scrolled()), (0, None, 0), "{entry:?}");
        assert_eq!(c.line(&s), "9", "{entry:?}: what was typed stays");
        // Backspace is the line's again.
        press(&mut c, &mut s, &[Key::Backspace]);
        assert_eq!(c.line(&s), "", "{entry:?}");
        press(&mut c, &mut s, &[Key::D7, Key::Enter]);
        assert_eq!(c.last_result(), Some(&Ok("7".into())), "{entry:?}");
    }
}

#[test]
fn backspace_deletes_a_tapped_entry_and_moves_off_an_error_result() {
    let (mut c, mut s) = calc(Entry::Algebraic);
    press(&mut c, &mut s, &[Key::D1, Key::Divide, Key::Enter]); // 1/ : an error
    press(&mut c, &mut s, &[Key::D2, Key::Plus, Key::D1, Key::Enter]);
    let bottom = c.history_bottom(&s);
    tap(&mut c, &mut s, 300, bottom - 2);
    assert_eq!(c.selected(), Some((1, true)), "on 3");
    press(&mut c, &mut s, &[Key::Backspace]);
    assert_eq!(c.history_inputs(), ["1/"]);
    assert_eq!(c.selected(), Some((0, false)), "an error has no result to choose");
}

#[test]
fn deleting_while_scrolled_back_keeps_the_choice_on_screen() {
    let (mut c, mut s) = long_history(Entry::Algebraic);
    drag(&mut c, &mut s, 60, &[120, 200, 400]); // as far back as it goes
    let back = c.scrolled();
    assert!(back > 0);
    tap(&mut c, &mut s, 10, CONTENT.top_left.y + ENTRY_H + 2);
    let (i, _) = c.selected().expect("an entry chosen");
    for _ in 0..5 {
        press(&mut c, &mut s, &[Key::Backspace]);
    }
    assert_eq!(c.history_len(), 15);
    let (j, _) = c.selected().expect("still one chosen");
    assert_eq!(j, i.saturating_sub(5));
    assert!(c.scrolled() <= back, "never past the oldest entry");
}
