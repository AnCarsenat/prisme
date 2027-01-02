//! Random keys and taps on every app: nothing may panic. A fixed seed, so a failure replays.

use prisme_hal::{Event, Framebuffer, Key, TouchPhase};
use prisme_launcher::Host;
use prisme_ui::{Entry, System};

/// A small deterministic generator (xorshift).
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

fn event(r: &mut Rng) -> Event {
    if r.below(8) == 0 {
        let phase = [TouchPhase::Down, TouchPhase::Move, TouchPhase::Up][r.below(3) as usize];
        Event::Touch { x: r.below(320) as u16, y: r.below(240) as u16, phase }
    } else {
        let keys = Key::ALL;
        let mut k = keys[r.below(keys.len() as u64) as usize];
        // Fewer app switches and suspends, so each app gets a long run.
        if matches!(k, Key::Apps | Key::Home | Key::Cas | Key::On) && r.below(10) != 0 {
            k = Key::Enter;
        }
        // Releases too, some missing or out of order: Shift and Alpha held down (prisme_ui::held).
        Event::Key { key: k, pressed: r.below(3) != 0 }
    }
}

#[test]
fn random_input_never_panics() {
    let d = System::default();
    let rpn = System { entry: Entry::Rpn, ..d.clone() };
    let rpn_plus = System { entry: Entry::RpnPlus, ..d.clone() };
    let alg = System { entry: Entry::Algebraic, ..d.clone() };
    let exam = System { exam: true, ..d.clone() };
    let runs = [
        (1u64, Key::D1, d.clone()),
        (2, Key::D2, d.clone()),
        (3, Key::D3, d.clone()),
        (4, Key::D5, d.clone()),
        (5, Key::D6, d.clone()),
        (6, Key::D7, d.clone()),
        (7, Key::D8, d.clone()),
        (8, Key::D9, d.clone()),
        (9, Key::Apps, d.clone()),
        (10, Key::D2, rpn),
        (11, Key::D2, rpn_plus),
        (12, Key::D1, alg.clone()),
        (13, Key::D2, alg.clone()),
        (14, Key::D8, exam),
    ];
    for (seed, open, sys) in runs {
        let mut r = Rng(0x9E37_79B9_7F4A_7C15 ^ seed);
        let mut h = Host::new(sys);
        h.handle(Event::Key { key: open, pressed: true });
        let mut fb = Framebuffer::new();
        // Lighter under emulated ARM (the gauntlet runs every test there too).
        let events = if cfg!(target_arch = "arm") { 800 } else { 6000 };
        for i in 0..events {
            let ev = event(&mut r);
            h.handle(ev);
            if i % 7 == 0 {
                h.draw(&mut fb);
            }
        }
    }
}
