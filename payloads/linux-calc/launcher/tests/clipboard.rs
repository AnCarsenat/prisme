//! The clipboard across apps (prisme_ui::clipboard): Shift+Help cut, Shift+View copy,
//! Shift+Menu paste, caught by the host for the app on screen; Shift+Menu still arms the soft
//! keys when there is nothing to paste; exam mode empties it; a PC keyboard's Ctrl+1..6
//! (`Event::Softkey`) presses a soft key whatever the clipboard holds.

use prisme_hal::{Event, Key};
use prisme_launcher::Host;
use prisme_ui::System;

fn key(k: Key) -> Event {
    Event::Key { key: k, pressed: true }
}

fn press(h: &mut Host, keys: &[Key]) {
    for &k in keys {
        h.handle(key(k));
        h.handle(Event::Key { key: k, pressed: false });
    }
}

fn host() -> Host {
    Host::new(System::default())
}

#[test]
fn copy_in_calc_paste_in_the_cas() {
    let mut h = host();
    press(&mut h, &[Key::Home]); // Calc
    assert_eq!(h.app_name(), Some("Calc"));
    press(&mut h, &[Key::D1, Key::Plus, Key::D2, Key::Shift, Key::Left, Key::Left]);
    press(&mut h, &[Key::Shift, Key::View]);
    assert_eq!(h.sys.clipboard, "+2");
    // The CAS: 7, then paste; copy with nothing selected takes the line.
    press(&mut h, &[Key::Cas]);
    assert_eq!(h.app_name(), Some("CAS"));
    press(&mut h, &[Key::D7, Key::Shift, Key::Menu]);
    assert_eq!(h.softkeys_armed(), None, "pasted, not the soft keys");
    press(&mut h, &[Key::Shift, Key::View]);
    assert_eq!(h.sys.clipboard, "7+2");
    // The Shift of each combination is used up: the next key types plainly.
    press(&mut h, &[Key::Shift, Key::Help, Key::D3]);
    press(&mut h, &[Key::Shift, Key::View]);
    assert_eq!(h.sys.clipboard, "3", "cut took the line, then 3 was typed");
}

#[test]
fn shift_menu_arms_the_soft_keys_when_there_is_nothing_to_paste() {
    let mut h = host();
    press(&mut h, &[Key::Home]);
    press(&mut h, &[Key::Shift, Key::Menu]);
    assert_eq!(h.softkeys_armed(), Some(0), "an empty clipboard: the soft keys");
    press(&mut h, &[Key::Esc]);
    assert_eq!(h.softkeys_armed(), None);
    // On the home screen there is no text entry: the soft keys too.
    h.sys.clipboard = "42".into();
    press(&mut h, &[Key::Apps]);
    assert_eq!(h.app_name(), None);
    press(&mut h, &[Key::Shift, Key::Menu]);
    assert!(h.softkeys_armed().is_some(), "nowhere to paste: the soft keys");
    press(&mut h, &[Key::Esc]);
    // Cut and copy with nothing to take do nothing, and leave the clipboard alone.
    press(&mut h, &[Key::Home, Key::Shift, Key::View, Key::Shift, Key::Help]);
    assert_eq!(h.sys.clipboard, "42");
}

#[test]
fn ctrl_digit_presses_a_soft_key_even_with_a_clipboard() {
    let mut h = host();
    press(&mut h, &[Key::Home]);
    h.sys.clipboard = "9".into();
    // Calc's first soft key types "ans".
    h.handle(Event::Softkey(0));
    assert_eq!(h.softkeys_armed(), None);
    press(&mut h, &[Key::Shift, Key::View]);
    assert_eq!(h.sys.clipboard, "ans", "the soft key, not a paste");
    assert_eq!(format!("{:?}", h.handle(Event::Softkey(9))), "None", "no tenth soft key");
}

#[test]
fn exam_mode_empties_the_clipboard_as_it_starts_and_ends() {
    let mut h = host();
    press(&mut h, &[Key::Home]);
    h.sys.clipboard = "before the exam".into();
    h.sys.exam = true;
    press(&mut h, &[Key::D1]);
    assert!(h.sys.exam);
    assert_eq!(h.sys.clipboard, "", "nothing comes into the exam");
    press(&mut h, &[Key::Shift, Key::View]);
    assert_eq!(h.sys.clipboard, "1", "copying works during the exam");
    press(&mut h, &[Key::Shift, Key::Menu]);
    h.sys.exam = false;
    press(&mut h, &[Key::D2]);
    assert_eq!(h.sys.clipboard, "", "nothing goes out of it");
}

#[test]
fn a_pc_keyboard_cuts_copies_and_pastes_through_the_same_keys() {
    // What the keymaps send for Ctrl+X, C, V and Shift+←: Shift, then the key.
    let mut h = host();
    press(&mut h, &[Key::Home]);
    for c in "12".chars() {
        h.handle(Event::Char(c));
    }
    press(&mut h, &[Key::Shift, Key::Left]); // Shift+←
    press(&mut h, &[Key::Shift, Key::Help]); // Ctrl+X
    assert_eq!(h.sys.clipboard, "2");
    press(&mut h, &[Key::Shift, Key::Menu, Key::Shift, Key::Menu]); // Ctrl+V twice
    press(&mut h, &[Key::Shift, Key::View]); // Ctrl+C: the whole line
    assert_eq!(h.sys.clipboard, "122");
}

#[test]
fn copy_in_calc_paste_in_a_sheet_cell() {
    let mut h = host();
    press(&mut h, &[Key::Home]);
    press(&mut h, &[Key::D6, Key::Multiply, Key::D7, Key::Shift, Key::View]);
    assert_eq!(h.sys.clipboard, "6*7");
    h.open(prisme_launcher::AppId::Sheet);
    assert_eq!(h.app_name(), Some("Sheet"));
    press(&mut h, &[Key::Shift, Key::Menu]);
    assert_eq!(h.softkeys_armed(), None, "pasted, not the soft keys");
    // A1 holds the calculation, worked out: its value is what Shift+View copies.
    press(&mut h, &[Key::Shift, Key::View]);
    assert_eq!(h.sys.clipboard, "42\n");
    // And back into Calc, as text.
    press(&mut h, &[Key::Home, Key::Esc, Key::Shift, Key::Menu, Key::Enter]);
    press(&mut h, &[Key::Up, Key::Shift, Key::View]); // the result, chosen
    assert_eq!(h.sys.clipboard, "42");
}

#[test]
fn a_sheet_range_pastes_into_the_editor_as_lines() {
    let mut h = host();
    h.open(prisme_launcher::AppId::Sheet);
    // A1 1, A2 3, B1 2, B2 4; then A1:B2 selected.
    press(&mut h, &[Key::D1, Key::Enter, Key::D3, Key::Enter, Key::Up, Key::Up, Key::Right]);
    press(&mut h, &[Key::D2, Key::Enter, Key::D4, Key::Enter, Key::Up, Key::Up, Key::Left]);
    press(&mut h, &[Key::Shift, Key::Down, Key::Shift, Key::Right, Key::Shift, Key::View]);
    assert_eq!(h.sys.clipboard, "1\t2\n3\t4\n");
    h.open(prisme_launcher::AppId::Editor);
    press(&mut h, &[Key::Shift, Key::Menu]);
    // Select back to the start (Shift+↑, then Shift+↑ a page and Shift+← the line start) and
    // copy: the same lines, tabs and all.
    press(&mut h, &[Key::Shift, Key::Up, Key::Shift, Key::Up, Key::Shift, Key::Left, Key::Shift, Key::View]);
    assert_eq!(h.sys.clipboard, "1\t2\n3\t4\n");
}

/// Copy `6*7` in Calc, select B1:B5 in the Sheet (Shift+↓ then ↓ ↓ ↓: Shift lasts one key,
/// the range goes on growing), Shift+Menu: all five cells get it.
#[test]
fn copy_in_calc_fills_a_sheet_range() {
    let mut h = host();
    press(&mut h, &[Key::Home]);
    press(&mut h, &[Key::D6, Key::Multiply, Key::D7, Key::Shift, Key::View]);
    assert_eq!(h.sys.clipboard, "6*7");
    h.open(prisme_launcher::AppId::Sheet);
    press(&mut h, &[Key::Right, Key::Shift, Key::Down, Key::Down, Key::Down, Key::Down]);
    press(&mut h, &[Key::Shift, Key::Menu]);
    assert_eq!(h.softkeys_armed(), None, "pasted, not the soft keys");
    // B1:B5 is still selected: Shift+View copies the five values.
    press(&mut h, &[Key::Shift, Key::View]);
    assert_eq!(h.sys.clipboard, "42\n42\n42\n42\n42\n");
}
