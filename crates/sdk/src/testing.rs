//! Test an app without the launcher (feature `std`).
//!
//! ```ignore
//! use prisme_sdk::prelude::*;
//! use prisme_sdk::testing::Harness;
//!
//! #[test]
//! fn converts() {
//!     let mut h = Harness::new(MyApp::new());
//!     h.keys(&[Key::D1, Key::D2, Key::Enter]);
//!     h.tap_softkey("swap");
//!     h.golden("tests/golden/converted.png");
//!     h.press(Key::Esc);
//!     assert!(h.exited());
//! }
//! ```
//!
//! The harness plays the launcher's part: it hands keys and touches to the app, turns a tap on
//! the soft-key row into [`App::softkey`], keeps the global keys from the app as the launcher
//! does (Apps leaves; On, Home and CAS do nothing here; Shift+Help, Shift+View and Shift+Menu
//! cut, copy and paste through [`App::clip`] with `sys.clipboard`), and draws frames with the top bar, help
//! line and soft keys ([`crate::render`]). Its [`System`] has a fixed clock and battery, so
//! frames do not change with the time of day, and a steady clock (`sys.millis`) that starts at
//! 0 and moves only when the test says: [`Harness::advance`] or [`Harness::run_for`].

use std::path::Path;
use std::string::String;
use std::vec::Vec;

use prisme_hal::headless::{read_png_rgb, write_png};
use prisme_hal::{Battery, Clock, Event, Framebuffer, Key, TouchPhase};
use prisme_ui::{App, AppAction, System};

/// The clock frames show: 2026-12-17 14:32.
pub const CLOCK: Clock = Clock { year: 2026, month: 12, day: 17, hour: 14, minute: 32 };
/// The battery frames show: 87 %, not charging.
pub const BATTERY: Battery = Battery { percent: 87, charging: false, plugged: false, full: false };

/// An app under test, with the shared state the launcher would lend it.
pub struct Harness<A: App> {
    pub app: A,
    /// Settings, Home variables, clock; change them freely (`h.sys.theme = DARK`).
    pub sys: System,
    exited: bool,
    toolbox: bool,
    last: AppAction,
    /// Shift pressed and not yet used, as the launcher tracks it for its combinations.
    shift: bool,
    /// The requests the app made for other apps ([`prisme_ui::request`]), oldest first. No
    /// other app is there to answer them: the test may call [`App::answered`] itself.
    pub requests: Vec<prisme_ui::request::Request>,
}

impl<A: App> Harness<A> {
    pub fn new(app: A) -> Self {
        let sys = System { clock: Some(CLOCK), battery: Some(BATTERY), millis: Some(0), ..System::default() };
        Harness { app, sys, exited: false, toolbox: false, last: AppAction::None, shift: false, requests: Vec::new() }
    }

    /// The same, in the dark theme.
    pub fn dark(mut self) -> Self {
        self.sys.theme = prisme_ui::DARK;
        self
    }

    fn after(&mut self, a: AppAction) -> AppAction {
        match a {
            AppAction::Exit => self.exited = true,
            AppAction::Toolbox => self.toolbox = true,
            AppAction::Request => self.requests.extend(self.app.take_request()),
            _ => {}
        }
        self.last = a;
        a
    }

    /// Send any event, as the launcher would.
    pub fn event(&mut self, ev: Event) -> AppAction {
        if let Event::Key { key, pressed: true } = ev {
            match key {
                Key::Apps => return self.after(AppAction::Exit),
                Key::On | Key::Home | Key::Cas => return AppAction::None,
                // The clipboard, as the launcher does it: the app forgets its Shift, then
                // cuts, copies or pastes (with nothing to do, the keys do nothing here).
                Key::Help | Key::View | Key::Menu if self.shift => {
                    self.shift = false;
                    let op = prisme_ui::clipboard::Clip::after_shift(key).expect("a clipboard key");
                    self.app.cancel_shift(&mut self.sys);
                    let done = self.app.clip(op, &mut self.sys);
                    return self.after(if done { AppAction::Redraw } else { AppAction::None });
                }
                Key::Shift if self.app.alpha() != prisme_ui::input::Alpha::Off => self.shift = false,
                Key::Shift => self.shift = !self.shift,
                _ => self.shift = false,
            }
        }
        let a = self.app.handle(ev, &mut self.sys);
        self.after(a)
    }

    /// Press (and release) a key.
    pub fn press(&mut self, key: Key) -> AppAction {
        let a = self.event(Event::Key { key, pressed: true });
        self.app.handle(Event::Key { key, pressed: false }, &mut self.sys);
        a
    }

    /// Press keys one after the other.
    pub fn keys(&mut self, keys: &[Key]) -> &mut Self {
        for &k in keys {
            self.press(k);
        }
        self
    }

    /// A finger down and up at (x, y). On the soft-key row (when shown) it taps that soft key.
    pub fn tap(&mut self, x: u16, y: u16) -> AppAction {
        if self.app.softkeys_shown() {
            if let Some(i) = prisme_ui::softkeys::hit(x, y) {
                return self.softkey(i);
            }
        }
        self.event(Event::Touch { x, y, phase: TouchPhase::Down });
        self.event(Event::Touch { x, y, phase: TouchPhase::Up })
    }

    /// Tap soft key `index` (0..6).
    pub fn softkey(&mut self, index: usize) -> AppAction {
        let a = self.app.softkey(index, &mut self.sys);
        self.after(a)
    }

    /// Tap the soft key labelled `label`. Panics if no soft key has that label.
    pub fn tap_softkey(&mut self, label: &str) -> AppAction {
        let keys = self.softkeys();
        let i = keys.iter().position(|k| k == label);
        let i = i.unwrap_or_else(|| panic!("no soft key {label:?}; the soft keys are {keys:?}"));
        self.softkey(i)
    }

    /// The soft-key labels now.
    pub fn softkeys(&self) -> Vec<String> {
        self.app.softkeys(&self.sys).iter().map(|s| String::from(*s)).collect()
    }

    /// One [`App::tick`], the clock standing still.
    pub fn tick(&mut self) -> AppAction {
        let a = self.app.tick(&mut self.sys);
        self.after(a)
    }

    /// The steady clock now, in milliseconds (`sys.millis`; 0 at the start).
    pub fn millis(&self) -> u64 {
        self.sys.millis.unwrap_or(0)
    }

    /// `ms` milliseconds pass, then one [`App::tick`], as when the launcher wakes up.
    pub fn advance(&mut self, ms: u64) -> AppAction {
        self.sys.millis = Some(self.millis() + ms);
        self.tick()
    }

    /// `ms` milliseconds pass as on the calculator: the app is ticked whenever the launcher
    /// would tick it ([`prisme_ui::tick_wait`]: a second when idle, sooner when busy or when
    /// [`App::next_tick`] asks), the last time at the end. Returns how many ticks asked for a
    /// redraw (frames shown).
    pub fn run_for(&mut self, ms: u64) -> usize {
        let end = self.millis() + ms;
        let mut redraws = 0;
        while self.millis() < end {
            let wait = prisme_ui::tick_wait(self.app.busy(), self.app.next_tick(&self.sys)) as u64;
            if self.advance(wait.min(end - self.millis())) != AppAction::None {
                redraws += 1;
            }
            if self.exited {
                break;
            }
        }
        redraws
    }

    /// The app asked to leave (Esc, a "back" soft key, or the Apps key).
    pub fn exited(&self) -> bool {
        self.exited
    }

    /// The app asked for the Toolbox (`AppAction::Toolbox`).
    pub fn toolbox_requested(&self) -> bool {
        self.toolbox
    }

    /// What the last event returned.
    pub fn last(&self) -> AppAction {
        self.last
    }

    /// The screen, as the launcher would show it.
    pub fn frame(&self) -> Framebuffer {
        let mut fb = Framebuffer::new();
        crate::render(&self.app, &self.sys, &mut fb);
        fb
    }

    /// Compare the screen with a PNG file (relative paths are from the package's folder, where
    /// `cargo test` runs). A missing file is written and the test fails, so you look at it and
    /// commit it; `UPDATE_GOLDEN=1 cargo test` rewrites every one after a deliberate change.
    pub fn golden(&self, path: impl AsRef<Path>) {
        golden(&self.frame(), path.as_ref());
    }
}

/// Compare a framebuffer with a golden PNG file (see [`Harness::golden`]).
pub fn golden(fb: &Framebuffer, path: &Path) {
    let update = std::env::var_os("UPDATE_GOLDEN").is_some();
    if update || !path.exists() {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).expect("make the golden folder");
        }
        write_png(fb, path).expect("write the golden image");
        assert!(update, "golden image was missing: created {}, review and commit it", path.display());
    }
    let want = read_png_rgb(path).expect("read the golden image");
    let diff = want.iter().zip(&fb.to_rgb888()).filter(|(a, b)| a != b).count();
    assert_eq!(diff, 0, "{diff} pixels differ from {}", path.display());
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prelude::*;

    /// Counts Enter presses; "reset" soft key; Esc leaves.
    struct Counter(u32);

    impl App for Counter {
        fn name(&self) -> &str {
            "Counter"
        }
        fn softkeys(&self, _: &System) -> [&str; 6] {
            ["reset", "", "", "", "", "back"]
        }
        fn handle(&mut self, ev: Event, _: &mut System) -> AppAction {
            match pressed(&ev) {
                Some(Key::Enter) => {
                    self.0 += 1;
                    AppAction::Redraw
                }
                Some(Key::Esc) => AppAction::Exit,
                _ => AppAction::None,
            }
        }
        fn softkey(&mut self, i: usize, _: &mut System) -> AppAction {
            match i {
                0 => {
                    self.0 = 0;
                    AppAction::Redraw
                }
                5 => AppAction::Exit,
                _ => AppAction::None,
            }
        }
        fn draw(&self, fb: &mut Framebuffer, sys: &System) {
            let mut s = Screen::new(fb, sys);
            s.clear();
            s.text(LEFT, TOP + 4, &format!("{}", self.0));
        }
    }

    #[test]
    fn drives_keys_soft_keys_and_global_keys() {
        let mut h = Harness::new(Counter(0));
        h.keys(&[Key::Enter, Key::Enter, Key::Home]);
        assert_eq!(h.app.0, 2, "Home is the launcher's");
        assert_eq!(h.tap_softkey("reset"), AppAction::Redraw);
        assert_eq!(h.app.0, 0);
        h.press(Key::Enter);
        assert_eq!(h.tap(5, 232), AppAction::Redraw, "a tap on the first soft key");
        assert_eq!(h.app.0, 0);
        assert!(!h.exited());
        h.press(Key::Apps);
        assert!(h.exited());
    }

    #[test]
    fn frames_have_the_launchers_chrome() {
        let h = Harness::new(Counter(3));
        let light = h.frame();
        let dark = Harness::new(Counter(3)).dark().frame();
        assert_ne!(light, dark);
        // The soft-key row is drawn: not all paper at the bottom.
        let paper = prisme_ui::LIGHT.paper;
        assert!((0..320).any(|x| light.pixel(x, 235) != Some(paper)));
    }

    /// A dot that moves 4 px every 50 ms while it goes; the "go" soft key starts and stops it.
    struct Dot {
        x: i32,
        every: Every,
        going: bool,
    }

    impl App for Dot {
        fn name(&self) -> &str {
            "Dot"
        }
        fn softkeys(&self, _: &System) -> [&str; 6] {
            ["go", "", "", "", "", "back"]
        }
        fn handle(&mut self, _: Event, _: &mut System) -> AppAction {
            AppAction::None
        }
        fn softkey(&mut self, i: usize, _: &mut System) -> AppAction {
            match i {
                0 => {
                    self.going = !self.going;
                    self.every.reset();
                    AppAction::Redraw
                }
                5 => AppAction::Exit,
                _ => AppAction::None,
            }
        }
        fn tick(&mut self, sys: &mut System) -> AppAction {
            if self.going && self.every.fired(sys) {
                self.x += 4;
                return AppAction::Redraw;
            }
            AppAction::None
        }
        fn next_tick(&self, sys: &System) -> Option<u32> {
            if self.going {
                self.every.left(sys)
            } else {
                None
            }
        }
        fn draw(&self, fb: &mut Framebuffer, sys: &System) {
            let mut s = Screen::new(fb, sys);
            s.clear();
            let ink = s.t.ink;
            s.fill(Rectangle::new(Point::new(self.x, 100), Size::new(4, 4)), ink);
        }
    }

    fn dot() -> Harness<Dot> {
        Harness::new(Dot { x: 10, every: Every::new(50), going: false })
    }

    #[test]
    fn the_clock_starts_at_zero_and_moves_when_told() {
        let mut h = dot();
        assert_eq!(h.millis(), 0);
        assert_eq!(h.sys.millis, Some(0));
        h.tick();
        assert_eq!(h.millis(), 0, "a tick alone takes no time");
        h.advance(1234);
        assert_eq!(h.millis(), 1234);
        assert_eq!(h.run_for(3000), 0, "a still app is not redrawn");
        assert_eq!(h.millis(), 4234);
    }

    #[test]
    fn an_animation_runs_on_the_fake_clock() {
        let mut h = dot();
        let still = h.frame();
        h.tap_softkey("go");
        assert_eq!(h.advance(0), AppAction::None, "the first tick starts the timer");
        assert_eq!(h.advance(49), AppAction::None);
        assert_eq!(h.advance(1), AppAction::Redraw);
        assert_eq!(h.app.x, 14);
        assert_ne!(h.frame(), still, "the dot moved");
        // A second at the rate the app asks for: 20 frames.
        assert_eq!(h.run_for(1000), 20);
        assert_eq!(h.app.x, 14 + 20 * 4);
        // A late tick moves it once, not for every period missed.
        h.advance(500);
        assert_eq!(h.app.x, 14 + 21 * 4);
        h.tap_softkey("go");
        assert_eq!(h.run_for(1000), 0, "stopped");
        let frame = h.frame();
        assert_eq!(dot().frame(), still, "the same start gives the same frame");
        assert_ne!(frame, still);
    }

    #[test]
    #[should_panic(expected = "no soft key")]
    fn a_missing_soft_key_is_named() {
        Harness::new(Counter(0)).tap_softkey("nope");
    }
}
