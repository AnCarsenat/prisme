//! Calc and CAS history through the launcher, with the touch events a finger makes (down, moves,
//! up): a drag scrolls, a tap chooses, Enter puts the choice on the line; Shift+Backspace
//! clears. Golden images: regenerate with `UPDATE_GOLDEN=1 cargo test`.

use std::path::PathBuf;

use prisme_hal::headless::{read_png_rgb, write_png, Headless};
use prisme_hal::{Battery, Clock, Event, Framebuffer, Key, TouchPhase};
use prisme_launcher::{run, Host, LIGHT};
use prisme_ui::{Entry, System, BAR_H, CONTENT, WIDTH_I};

const CLOCK: Clock = Clock { year: 2026, month: 12, day: 17, hour: 14, minute: 32 };
const BATTERY: Battery = Battery { percent: 87, charging: false, plugged: false, full: false };

/// The bottom of the history in Algebraic entry, just above the line.
const BOTTOM: i32 = CONTENT.top_left.y + CONTENT.size.height as i32 - prisme_ui::font::ROW - 2 - 4;

fn host(entry: Entry) -> Host {
    Host::new(System { theme: LIGHT, entry, clock: Some(CLOCK), battery: Some(BATTERY), ..System::default() })
}

fn key(k: Key) -> Event {
    Event::Key { key: k, pressed: true }
}

fn finger(x: i32, y: i32, phase: TouchPhase) -> Event {
    Event::Touch { x: x as u16, y: y as u16, phase }
}

/// A finger down at `from`, through each of `to` (on a real panel, a move every few ms).
fn drag_events(x: i32, from: i32, to: i32) -> Vec<Event> {
    let mut ev = vec![finger(x, from, TouchPhase::Down)];
    let step = if to > from { 4 } else { -4 };
    let mut y = from;
    while (to - y).abs() > 4 {
        y += step;
        ev.push(finger(x, y, TouchPhase::Move));
    }
    ev.push(finger(x, to, TouchPhase::Move));
    ev.push(finger(x, to, TouchPhase::Up));
    ev
}

fn tap_events(x: i32, y: i32) -> Vec<Event> {
    vec![finger(x, y, TouchPhase::Down), finger(x, y, TouchPhase::Up)]
}

fn send(h: &mut Host, events: &[Event]) {
    for &ev in events {
        h.handle(ev);
    }
}

fn keys_for(s: &str) -> Vec<Key> {
    const DIGITS: [Key; 10] =
        [Key::D0, Key::D1, Key::D2, Key::D3, Key::D4, Key::D5, Key::D6, Key::D7, Key::D8, Key::D9];
    s.chars()
        .flat_map(|c| match c {
            '0'..='9' => vec![DIGITS[c as usize - '0' as usize]],
            '+' => vec![Key::Plus],
            '-' => vec![Key::Minus],
            '*' => vec![Key::Multiply],
            '/' => vec![Key::Divide],
            '^' => vec![Key::Pow],
            '(' => vec![Key::Paren],
            ')' => vec![Key::Right],
            'x' => vec![Key::Xttn],
            c => panic!("no key for {c:?}"),
        })
        .collect()
}

/// Press and release each key, as the keyboard does.
fn type_keys(h: &mut Host, s: &str) {
    for k in keys_for(s) {
        h.handle(key(k));
        h.handle(Event::Key { key: k, pressed: false });
    }
}

fn type_line(h: &mut Host, s: &str) {
    type_keys(h, s);
    h.handle(key(Key::Enter));
}

fn screen(h: &Host) -> Vec<[u8; 3]> {
    let mut fb = Framebuffer::new();
    h.draw(&mut fb);
    fb.to_rgb888()
}

/// Below the top bar (which shows the clock, different in the run loop).
fn below_bar(px: &[[u8; 3]]) -> &[[u8; 3]] {
    &px[(BAR_H * WIDTH_I) as usize..]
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

/// Calc with `n*3` for n = 1..=count, in Algebraic entry.
fn calc_lines(count: u32) -> Host {
    let mut h = host(Entry::Algebraic);
    h.handle(key(Key::Home));
    for n in 1..=count {
        type_line(&mut h, &format!("{n}*3"));
    }
    h
}

#[test]
fn a_drag_scrolls_the_calc_history_a_tap_chooses_enter_inserts() {
    let mut h = calc_lines(14);
    type_keys(&mut h, "100+");
    let rest = screen(&h);
    // Drag down 60 px: older entries come into view; nothing is chosen.
    send(&mut h, &drag_events(200, 50, 110));
    let scrolled = screen(&h);
    assert_ne!(scrolled, rest, "the history moved");
    golden(&h, "home-history-scrolled.png");
    // A tap on the lowest result now on screen chooses it.
    send(&mut h, &tap_events(300, BOTTOM - 2));
    assert_ne!(screen(&h), scrolled, "chosen: highlighted");
    golden(&h, "home-history-selected.png");
    // Enter puts it at the cursor, after the "100+" typed before.
    h.handle(key(Key::Enter));
    golden(&h, "home-history-inserted.png");
}

#[test]
fn a_drag_ending_on_an_entry_does_not_choose_it() {
    // The same drag, then the same finger lifted where a tap would choose: no highlight.
    let mut a = calc_lines(14);
    send(&mut a, &drag_events(200, BOTTOM - 2 - 40, BOTTOM - 2));
    let mut b = calc_lines(14);
    send(&mut b, &drag_events(200, BOTTOM - 2 - 40, BOTTOM - 2));
    send(&mut b, &tap_events(300, BOTTOM - 2));
    assert_ne!(screen(&a), screen(&b), "only the tap chose an entry");
    // And the drag moved the list by its length: dragging back restores the first view.
    let rest = screen(&calc_lines(14));
    send(&mut a, &drag_events(200, BOTTOM - 2, BOTTOM - 2 - 40));
    assert_eq!(screen(&a), rest);
}

#[test]
fn textbook_entry_inserts_the_choice_in_2d() {
    let mut h = host(Entry::Textbook);
    h.handle(key(Key::Home));
    type_line(&mut h, "2^10");
    type_line(&mut h, "1/4");
    // Tap the input 1/4 (the newest entry's top half), then Enter on the line "3+".
    type_keys(&mut h, "3+");
    send(&mut h, &tap_events(10, 170));
    golden(&h, "home-history-2d-selected.png");
    h.handle(key(Key::Enter));
    golden(&h, "home-history-2d-inserted.png");
}

#[test]
fn shift_backspace_empties_the_line_then_clears_the_history() {
    let mut h = calc_lines(2);
    let typed_nothing = screen(&h);
    type_keys(&mut h, "45");
    send(&mut h, &[key(Key::Shift), Event::Key { key: Key::Shift, pressed: false }, key(Key::Backspace)]);
    assert_eq!(screen(&h), typed_nothing, "the line is empty again, the history kept");
    send(&mut h, &[key(Key::Shift), Event::Key { key: Key::Shift, pressed: false }, key(Key::Backspace)]);
    let mut empty = host(Entry::Algebraic);
    empty.handle(key(Key::Home));
    assert_eq!(screen(&h), screen(&empty), "then the history goes");
    assert_eq!(h.app_name(), Some("Calc"));
}

struct Stand;

impl prisme_cas::Cas for Stand {
    fn eval(&mut self, input: &str, _: prisme_cas::Settings) -> Result<String, String> {
        Ok(format!("x^{}/{}", input.len(), input.len() + 1))
    }
    fn name(&self) -> String {
        "stand-in".into()
    }
}

#[test]
fn the_cas_history_scrolls_and_chooses_by_touch() {
    let mut h = host(Entry::Algebraic);
    h.open_app(Box::new(prisme_cas_app::CasApp::new(Box::new(Stand))));
    for n in 1..=12 {
        type_line(&mut h, &format!("{n}*x"));
    }
    send(&mut h, &drag_events(150, 40, 100));
    send(&mut h, &tap_events(300, BOTTOM - 4));
    golden(&h, "cas-history-selected.png");
    // Enter: the chosen answer at the cursor.
    h.handle(key(Key::Enter));
    golden(&h, "cas-history-inserted.png");
}

#[test]
fn the_run_loop_scrolls_with_a_real_drag() {
    // Through `run`: the moves come one after another and are handled without a frame between
    // them (#77). The panel shows what the same events give through `Host::handle`.
    let mut events = vec![key(Key::Home)];
    for n in 1..=14 {
        for k in keys_for(&format!("{n}*3")) {
            events.push(key(k));
        }
        events.push(key(Key::Enter));
    }
    let mut p = Headless::new();
    // Algebraic entry: the Entry soft key (the sixth) switches from Textbook.
    let soft_y = (prisme_hal::HEIGHT as i32 - prisme_ui::SOFT_H / 2) as u16;
    p.script([key(Key::Home)]);
    p.tap(300, soft_y);
    p.script(events[1..].iter().copied());
    p.script(drag_events(200, 50, 110));
    run(&mut p, LIGHT);
    let shown = p.shown().expect("a frame").to_rgb888();
    let mut h = calc_lines(14);
    send(&mut h, &drag_events(200, 50, 110));
    assert_eq!(below_bar(&shown), below_bar(&screen(&h)), "scrolled the same, nothing chosen");
}

#[test]
fn backspace_deletes_the_chosen_calc_entry() {
    let mut h = calc_lines(3);
    // ↑↑: 2*3 chosen; Backspace deletes it, 1*3 is chosen; Esc leaves the history.
    send(&mut h, &[key(Key::Up), key(Key::Up), key(Key::Backspace), key(Key::Esc)]);
    let mut want = host(Entry::Algebraic);
    want.handle(key(Key::Home));
    type_line(&mut want, "1*3");
    type_line(&mut want, "3*3");
    assert_eq!(screen(&h), screen(&want));
}
