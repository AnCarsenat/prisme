//! Settings > Power and the top bar's high-power mark: the launcher feeds the platform's power
//! readings to `prisme_ui::power`, saves the Offs, and shows what uses power.

use std::path::PathBuf;

use prisme_hal::headless::{read_png_rgb, write_png, Headless};
use prisme_hal::power::Fake;
use prisme_hal::{Battery, Clock, Event, Framebuffer, Key, PowerReadout};
use prisme_launcher::{run_with_fs, Host, Theme, DARK, LIGHT};
use prisme_ui::power::{Rate, Sleep, Warning, FILE, SAMPLE_EVERY_MS};
use prisme_ui::System;

const CLOCK: Clock = Clock { year: 2026, month: 12, day: 17, hour: 14, minute: 32 };
const MIN: u64 = 60_000;
const HOUR: u64 = 60 * MIN;

fn key(k: Key) -> Event {
    Event::Key { key: k, pressed: true }
}

fn host(theme: Theme) -> Host {
    let battery = Some(Battery { percent: 68, charging: false, plugged: false, full: false });
    Host::new(System { theme, clock: Some(CLOCK), battery, ..System::default() })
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

fn settings(h: &mut Host) {
    let b = prisme_ui::build::Build::Development { commit: "0123456789ab", modified: false };
    h.open_app(Box::new(prisme_sysapps::Settings::new("none", b)));
}

/// A Python script in a busy loop: 92% of the CPU, the battery draining fast.
fn busy_script() -> Fake {
    Fake {
        start_milli: 71_000,
        drain_milli_per_h: 21_000,
        load_pct: 92,
        procs: vec![
            (1, "init".into(), 0),
            (210, "pr1sme".into(), 6),
            (412, "spin.py".into(), 85),
            (305, "giac".into(), 1),
        ],
        ..Fake::default()
    }
}

/// Readings every 10 s for `minutes`, after an hour awake and three asleep since boot.
fn feed(h: &mut Host, f: &Fake, minutes: u64) {
    for i in 0..=(minutes * MIN / SAMPLE_EVERY_MS) {
        let t = i * SAMPLE_EVERY_MS;
        h.sys.millis = Some(t);
        h.power_reading(f.read(HOUR + t, 3 * HOUR));
    }
    // The top bar's percentage, as the platform would report it with the same reading.
    let percent = (h.sys.power.charge_milli.unwrap_or(0) / 1000) as u8;
    h.sys.battery = Some(Battery { percent, charging: false, plugged: false, full: false });
}

#[test]
fn golden_power_tab_light_and_dark() {
    for (theme, file) in [(LIGHT, "settings-power-light.png"), (DARK, "settings-power-dark.png")] {
        let mut h = host(theme);
        h.sys.power.load("pr1sme-power 1\nsleep 600 14400\nsleep 400 10800\n");
        h.sys.brightness = 60;
        feed(&mut h, &busy_script(), 20);
        settings(&mut h);
        h.handle(key(Key::D5));
        assert_eq!(h.sys.power.warning(), Some(Warning::Cpu { pct: 92, by: Some("spin.py".into()) }));
        golden(&h, file);
    }
}

#[test]
fn golden_power_tab_gathering() {
    let mut h = host(LIGHT);
    feed(&mut h, &Fake::default(), 3);
    settings(&mut h);
    h.handle(key(Key::D5));
    assert!(matches!(h.sys.power.awake(), Rate::Gathering { .. }));
    assert_eq!(h.sys.power.warning(), None, "no mark in the top bar");
    golden(&h, "settings-power-gathering.png");
}

#[test]
fn the_mark_comes_and_goes_with_the_load() {
    let mut h = host(LIGHT);
    let mut f = busy_script();
    f.drain_milli_per_h = 5_000;
    let mut changed = 0;
    for i in 0..=30u64 {
        let t = i * SAMPLE_EVERY_MS;
        h.sys.millis = Some(t);
        changed += h.power_reading(f.read(HOUR + t, 0)) as u32;
    }
    assert!(matches!(h.sys.power.warning(), Some(Warning::Cpu { .. })));
    assert_eq!(changed, 1, "one redraw when the mark came");
    // The script ends: the mark goes at the next reading.
    let calm = Fake { load_pct: 5, ..f.clone() };
    let mut went = 0;
    for i in 31..=32u64 {
        let t = i * SAMPLE_EVERY_MS;
        h.sys.millis = Some(t);
        went += h.power_reading(calm.read(HOUR + t, 0)) as u32;
    }
    assert_eq!(went, 1, "one redraw when the mark went");
    assert_eq!(h.sys.power.warning(), None);
}

/// Keys pressed while a long computation runs: the user is there, no mark.
#[test]
fn no_mark_while_someone_types() {
    let mut h = host(LIGHT);
    let f = busy_script();
    for i in 0..=30u64 {
        let t = i * SAMPLE_EVERY_MS;
        h.sys.millis = Some(t);
        h.power_reading(Fake { drain_milli_per_h: 5_000, ..f.clone() }.read(HOUR + t, 0));
        if i % 6 == 0 {
            h.handle(key(Key::Up));
        }
    }
    assert_eq!(h.sys.power.warning(), None);
}

/// The run loop reads the platform every 10 s and just before and after an Off; the Off's drain
/// is saved in the files and read back by the next start.
#[test]
fn run_loop_measures_an_off_and_saves_it() {
    let fs = prisme_fs::shared();
    let mut p = Headless::new();
    p.millis = Some(1_000);
    let before = PowerReadout { boot_ms: HOUR, asleep_ms: 0, charge_milli: Some(70_000), ..Default::default() };
    p.power = Some(before.clone());
    p.power_after_off =
        Some(PowerReadout { boot_ms: 9 * HOUR, asleep_ms: 8 * HOUR, charge_milli: Some(68_000), ..before });
    p.script([key(Key::Shift), key(Key::On), key(Key::Up)]);
    run_with_fs(&mut p, LIGHT, fs.clone());
    assert_eq!(p.suspends, 1);
    let saved = fs.borrow().read(FILE).expect("the Offs are saved");
    assert_eq!(saved, "pr1sme-power 1\nsleep 2000 28800\n");

    let h = Host::with_fs(System::default(), fs);
    assert_eq!(h.sys.power.sleeps, [Sleep { drop_milli: 2000, asleep_s: 28800 }]);
    assert_eq!(h.sys.power.off(), Rate::Drain { milli_per_h: 250 }, "6 %/day");
}

/// Without a readout (headless by default, a platform that has none) nothing changes.
#[test]
fn no_readout_no_power_data() {
    let mut p = Headless::new();
    p.millis = Some(1_000);
    p.script([key(Key::D8), key(Key::D5), key(Key::Esc)]);
    run_with_fs(&mut p, LIGHT, prisme_fs::shared());
    let h = host(LIGHT);
    assert_eq!(h.sys.power.samples, 0);
}
