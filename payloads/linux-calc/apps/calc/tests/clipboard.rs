//! Cut, copy and paste in Calc (prisme_ui::clipboard): the entry line in every entry mode, and
//! the history entry chosen. The host calls `clip` for Shift+Help, Shift+View, Shift+Menu.

use prisme_calc::Calc;
use prisme_hal::{Event, Key};
use prisme_ui::clipboard::Clip;
use prisme_ui::{App, Entry, System};

fn press(c: &mut Calc, sys: &mut System, keys: &[Key]) {
    for &k in keys {
        c.handle(Event::Key { key: k, pressed: true }, sys);
    }
}

fn calc(entry: Entry) -> (Calc, System) {
    (Calc::new(), System { entry, textbook: false, ..System::default() })
}

#[test]
fn algebraic_line_select_cut_paste() {
    let (mut c, mut s) = calc(Entry::Algebraic);
    press(&mut c, &mut s, &[Key::D2, Key::Plus, Key::D3, Key::Enter]);
    press(&mut c, &mut s, &[Key::D1, Key::Plus, Key::D2]);
    // Shift+↑ selects to the start of the line, it does not browse the history.
    press(&mut c, &mut s, &[Key::Shift, Key::Up]);
    assert_eq!(c.selected(), None, "not browsing");
    assert!(c.clip(Clip::Cut, &mut s));
    assert_eq!((s.clipboard.as_str(), c.line(&s).as_str()), ("1+2", ""));
    assert!(c.clip(Clip::Paste, &mut s));
    assert!(c.clip(Clip::Paste, &mut s));
    assert_eq!(c.line(&s), "1+21+2");
    // Esc ends a selection, it does not empty the line.
    press(&mut c, &mut s, &[Key::Shift, Key::Left, Key::Esc]);
    assert_eq!(c.line(&s), "1+21+2");
    press(&mut c, &mut s, &[Key::Enter]);
    assert_eq!(c.last_result(), Some(&Ok("24".into())));
}

#[test]
fn a_chosen_history_entry_is_copied() {
    let (mut c, mut s) = calc(Entry::Algebraic);
    press(&mut c, &mut s, &[Key::D6, Key::Multiply, Key::D7, Key::Enter]);
    press(&mut c, &mut s, &[Key::Up]); // the result, chosen
    assert_eq!(c.selected(), Some((0, true)));
    // Shift, then View (the host cancels the Shift before calling clip).
    press(&mut c, &mut s, &[Key::Shift]);
    c.cancel_shift(&mut s);
    assert!(c.clip(Clip::Copy, &mut s));
    assert_eq!(s.clipboard, "42");
    assert_eq!(c.selected(), Some((0, true)), "still chosen");
    press(&mut c, &mut s, &[Key::Left]); // its input
    assert!(c.clip(Clip::Copy, &mut s));
    assert_eq!(s.clipboard, "6*7");
    // Paste leaves the history and puts it on the line.
    assert!(c.clip(Clip::Paste, &mut s));
    assert_eq!((c.selected(), c.line(&s).as_str()), (None, "6*7"));
}

#[test]
fn textbook_copies_one_line_and_pastes_in_2d() {
    let (mut c, mut s) = calc(Entry::Textbook);
    press(&mut c, &mut s, &[Key::D1, Key::Divide, Key::D3, Key::Right]);
    assert!(c.clip(Clip::Copy, &mut s), "nothing selected: the whole line");
    assert_eq!(s.clipboard, "1/3");
    press(&mut c, &mut s, &[Key::Plus]);
    assert!(c.clip(Clip::Paste, &mut s));
    press(&mut c, &mut s, &[Key::Enter]);
    assert_eq!(c.history_len(), 1);
    // The same clipboard, in Algebraic entry: as typed.
    s.entry = Entry::Algebraic;
    press(&mut c, &mut s, &[Key::D2, Key::Multiply]);
    assert!(c.clip(Clip::Paste, &mut s));
    assert_eq!(c.line(&s), "2*1/3");
}

#[test]
fn rpn_line_too() {
    let (mut c, mut s) = calc(Entry::Rpn);
    press(&mut c, &mut s, &[Key::D1, Key::D2, Key::D3, Key::Shift, Key::Left, Key::Left]);
    assert!(c.clip(Clip::Cut, &mut s));
    assert_eq!((s.clipboard.as_str(), c.line(&s).as_str()), ("23", "1"));
    assert!(c.clip(Clip::Paste, &mut s));
    assert_eq!(c.line(&s), "123");
}
