//! Draw timings of the main screens, for work on drawing speed: how long `Host::draw` takes on
//! each, and the device's present (RGB565 → XRGB8888, whole frame and one changed line).
//!
//! ```text
//! cargo run --release -p prisme-launcher --example drawbench
//! ```
//!
//! For the G2's own core, build it for `armv7-unknown-linux-musleabihf` and run it on the
//! calculator's console, or under `qemu-arm` (slower than the chip, but the ratios between
//! screens hold). Each line: the median and the fastest of the runs, in microseconds.

use std::time::Instant;

use prisme_hal::{Battery, Clock, Event, Framebuffer, Key, TouchPhase};
use prisme_launcher::Host;
use prisme_ui::{System, LIGHT};

fn key(k: Key) -> Event {
    Event::Key { key: k, pressed: true }
}

fn press(h: &mut Host, ks: &[Key]) {
    for &k in ks {
        h.handle(key(k));
    }
}

/// Type digits and operators, then Enter.
fn line(h: &mut Host, s: &str) {
    for c in s.chars() {
        let k = match c {
            '0'..='9' => Key::for_char(c)[0],
            '+' => Key::Plus,
            '-' => Key::Minus,
            '*' => Key::Multiply,
            '/' => Key::Divide,
            '^' => Key::Pow,
            '.' => Key::Dot,
            '(' => Key::Paren,
            ')' => Key::Right,
            _ => continue,
        };
        h.handle(key(k));
    }
    h.handle(key(Key::Enter));
}

fn host() -> Host {
    Host::new(System {
        theme: LIGHT,
        clock: Some(Clock { year: 2026, month: 12, day: 30, hour: 9, minute: 41 }),
        battery: Some(Battery { percent: 80, charging: false, plugged: false, full: false }),
        ..System::default()
    })
}

/// Median and fastest of `runs` timings of `f`, in microseconds.
fn time(runs: usize, f: &mut dyn FnMut()) -> (u128, u128) {
    f(); // warm the caches
    let mut t: Vec<u128> = (0..runs)
        .map(|_| {
            let s = Instant::now();
            f();
            s.elapsed().as_micros()
        })
        .collect();
    t.sort_unstable();
    (t[runs / 2], t[0])
}

fn report(name: &str, (median, best): (u128, u128)) {
    println!("{name:<28} {median:>7} us  (best {best} us)");
}

fn main() {
    let runs: usize = std::env::args().nth(1).and_then(|s| s.parse().ok()).unwrap_or(40).max(1);
    // Only the timings whose name contains this (all when absent).
    let only = std::env::args().nth(2).unwrap_or_default();
    let wanted = |name: &str| name.contains(only.as_str());
    let mut fb = Framebuffer::new();
    let mut scene = |name: &str, h: &Host| {
        if wanted(name) {
            report(name, time(runs, &mut || h.draw(&mut fb)))
        }
    };

    let mut h = host();
    scene("home (app library)", &h);

    h.handle(key(Key::Home));
    scene("calc, empty", &h);
    for l in ["2^64", "1/3+1/4", "123456789*987654321", "(1+2)*3/7", "2^0.5", "355/113", "10/4", "7*6"] {
        line(&mut h, l);
    }
    scene("calc, 8 lines of history", &h);
    for i in 0..40 {
        line(&mut h, &format!("{i}*{i}+1/{}", i + 2));
    }
    scene("calc, 48 lines of history", &h);
    press(&mut h, &[Key::D1, Key::Divide, Key::D2, Key::Plus, Key::D3]);
    scene("calc, typing a fraction", &h);
    press(&mut h, &[Key::Up, Key::Up]);
    scene("calc, history selected", &h);
    press(&mut h, &[Key::Esc, Key::Esc]);

    h.handle(key(Key::Cas));
    line(&mut h, "1+2");
    scene("cas", &h);

    h.handle(key(Key::Apps));
    h.handle(key(Key::D3));
    scene("graph, plot", &h);
    h.handle(key(Key::Enter));
    press(&mut h, &[Key::Right, Key::Right]);
    scene("graph, trace", &h);
    h.handle(key(Key::Num));
    scene("graph, table", &h);

    h.handle(key(Key::Apps));
    h.handle(key(Key::D4));
    scene("python", &h);

    h.handle(key(Key::Home));
    h.handle(key(Key::Toolbox));
    scene("toolbox over calc", &h);
    h.handle(key(Key::Esc));
    let _ = h.handle(Event::Touch { x: 30, y: 6, phase: TouchPhase::Up });
    scene("status panel", &h);

    // What one key costs in the run loop: tick, handle (press and release), draw, on the
    // device's kind of filesystem (files on disk).
    let dir = std::env::temp_dir().join(format!("prisme-drawbench-{}", std::process::id()));
    let disk = prisme_fs::DiskFs::open_seeded(&dir).expect("a folder for the files");
    let fs: prisme_fs::SharedFs = std::rc::Rc::new(std::cell::RefCell::new(disk));
    let mut d = Host::with_fs(System { theme: LIGHT, ..System::default() }, fs);
    let mut step = |d: &mut Host, k: Key| {
        d.tick();
        d.handle(Event::Key { key: k, pressed: true });
        d.tick();
        d.handle(Event::Key { key: k, pressed: false });
        d.draw(&mut fb);
    };
    let timed = |name: &str, f: &mut dyn FnMut()| {
        if wanted(name) {
            report(name, time(runs, f));
        }
    };
    timed("key on home (disk files)", &mut || step(&mut d, Key::Right));
    d.handle(key(Key::Home));
    timed("2 keys in calc (disk files)", &mut || {
        step(&mut d, Key::D7);
        step(&mut d, Key::Backspace);
    });
    let _ = std::fs::remove_dir_all(&dir);

    #[cfg(target_os = "linux")]
    {
        use prisme_hal_linux::fbdev::{Blitter, Layout, PixelFormat};
        let layout = Layout {
            format: PixelFormat { bytes: 4, red: (16, 8), green: (8, 8), blue: (0, 8) },
            line_length: 320 * 4,
            start: 0,
            xres: 320,
            yres: 240,
        };
        let mut dst = vec![0u8; layout.needed()];
        let mut b = Blitter::new(layout);
        h.draw(&mut fb);
        let px = fb.pixels().to_vec();
        let mut other = px.clone();
        timed("present, whole frame", &mut || {
            b.invalidate();
            b.show(&px, &mut dst);
        });
        timed("present, one line changed", &mut || {
            other[120 * 320 + 7] ^= 0xffff;
            b.show(&other, &mut dst);
        });
        timed("present, nothing changed", &mut || {
            b.show(&other, &mut dst);
        });
    }
}
