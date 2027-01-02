//! The browser simulator without the browser: a [`Platform`] fed by the page, and the launcher
//! driven one turn at a time ([`prisme_launcher::Session`]), because code running in a page must
//! return to the page's event loop instead of waiting for the next key. Plain Rust, tested on
//! the host; `web.rs` only passes values between it and JavaScript.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::rc::Rc;

use prisme_fs::{MemFs, SharedFs};
use prisme_hal::{Battery, BootSource, Clock, Event, Framebuffer, Platform, PowerReadout, TouchPhase, HEIGHT, WIDTH};
use prisme_launcher::{Ended, Session, Theme};

use crate::files::{self, WebFs};
use crate::pckeys::{self, PcKey};

/// Bytes in one RGBA frame for the canvas.
pub const FRAME_BYTES: usize = (WIDTH * HEIGHT * 4) as usize;

/// Most turns (a frame and an event) in one [`Core::step`], so a flood of input cannot keep the
/// page from drawing: the rest waits for the next step, at once.
const MAX_TURNS: usize = 256;

/// What the launcher sees: a framebuffer, the events the page queued, the page's clocks.
pub struct WebPlatform {
    fb: Framebuffer,
    queue: VecDeque<Event>,
    /// The last frame shown, RGBA, dimmed by the backlight; `frame_ready` until the page takes it.
    rgba: Vec<u8>,
    frame_ready: bool,
    backlight: u8,
    /// Off or screen off (Shift+On, On, the idle timer): the panel is dark and the calculator
    /// waits for a key or a touch.
    asleep: bool,
    now_ms: u64,
    clock: Option<Clock>,
    /// When it went to sleep, and the time spent asleep before: the made-up power readout.
    slept_at: u64,
    asleep_ms: u64,
    /// Woken since the last step: the next step's clock ends the time asleep.
    waking: bool,
}

impl WebPlatform {
    fn new() -> Self {
        Self {
            fb: Framebuffer::new(),
            queue: VecDeque::new(),
            rgba: vec![0; FRAME_BYTES],
            frame_ready: false,
            backlight: 255,
            asleep: false,
            now_ms: 0,
            clock: None,
            slept_at: 0,
            asleep_ms: 0,
            waking: false,
        }
    }

    /// The framebuffer into `rgba`, dimmed as the desktop simulator does (a backlight of 0
    /// still shows a little).
    fn publish(&mut self) {
        let level = (self.backlight as u32 + 30).min(255);
        let dim = |c: u8| (c as u32 * level / 255) as u8;
        for (dst, [r, g, b]) in self.rgba.chunks_exact_mut(4).zip(self.fb.to_rgb888()) {
            dst.copy_from_slice(&[dim(r), dim(g), dim(b), 255]);
        }
        self.frame_ready = true;
    }
}

impl Platform for WebPlatform {
    fn framebuffer(&mut self) -> &mut Framebuffer {
        &mut self.fb
    }

    fn present(&mut self) {
        self.publish();
    }

    /// Never waits: the page calls [`Core::step`] again after the wait or at the next input.
    fn next_event(&mut self, _timeout_ms: Option<u32>) -> Option<Event> {
        self.queue.pop_front()
    }

    fn set_backlight(&mut self, level: u8) {
        self.backlight = level;
        self.publish();
    }

    /// Returns at once: the page shows a dark panel and [`Core::step`] does nothing until a
    /// key or a touch wakes it (the desktop simulator waits here instead).
    fn suspend(&mut self) {
        self.asleep = true;
        self.slept_at = self.now_ms;
    }

    /// A made-up calculator, as in the desktop simulator: Settings > Power has something to show.
    fn power(&self) -> Option<PowerReadout> {
        let awake = self.now_ms.saturating_sub(self.asleep_ms);
        Some(prisme_hal::power::Fake::default().read(awake, self.asleep_ms))
    }

    fn boot_source(&self) -> BootSource {
        BootSource::Ram
    }

    fn battery(&self) -> Option<Battery> {
        Some(Battery { percent: 87, charging: false, plugged: false, full: false })
    }

    fn clock(&self) -> Option<Clock> {
        self.clock
    }

    fn millis(&self) -> Option<u64> {
        Some(self.now_ms)
    }
}

/// Why the simulator stopped (there is no HP OS or boot ROM in a browser).
fn stop_reason(ended: Ended) -> Option<&'static str> {
    match ended {
        Ended::RestartToHpOs => Some("This would restart the calculator into HP OS."),
        Ended::RestartToUsbLoading => Some("This would restart the calculator into USB loading mode."),
        Ended::Closed | Ended::RestartPr1sme => None,
    }
}

/// The whole simulator.
pub struct Core {
    p: WebPlatform,
    session: Session,
    theme: Theme,
    fs: SharedFs,
    /// Set by the files on every change; the page saves them.
    changed: Rc<Cell<bool>>,
    stopped: Option<&'static str>,
    log: Vec<String>,
}

impl Core {
    /// A simulator on the files of a [`files::snapshot`] (`saved`), or on the example files.
    /// A damaged snapshot is not used (and not overwritten until the files change): the
    /// example files, and a log line says why.
    pub fn new(dark: bool, saved: Option<&str>) -> Self {
        let mut log = Vec::new();
        let mem = match saved.map(files::restore) {
            Some(Ok(fs)) => fs,
            Some(Err(e)) => {
                log.push(format!("files: the saved files cannot be read ({}): starting from the example files", e.0));
                MemFs::seeded()
            }
            None => MemFs::seeded(),
        };
        let mut mem = mem;
        if !prisme_fs::Fs::is_dir(&mem, "/home/user") {
            prisme_fs::seed(&mut mem);
        }
        let changed = Rc::new(Cell::new(false));
        let fs: SharedFs = Rc::new(RefCell::new(WebFs::new(mem, changed.clone())));
        let theme = if dark { prisme_launcher::DARK } else { prisme_launcher::LIGHT };
        let p = WebPlatform::new();
        let session = Session::new(&p, theme, fs.clone());
        Self { p, session, theme, fs, changed, stopped: None, log }
    }

    /// Queue an event. While asleep it only wakes the calculator, as on the desktop: a key or
    /// a finger down, nothing else happens with it. Stopped, it is dropped.
    pub fn push(&mut self, ev: Event) {
        if self.stopped.is_some() {
            return; // until Start again
        }
        if self.p.asleep {
            let wakes = match ev {
                Event::Key { pressed, .. } => pressed,
                Event::Touch { phase, .. } => phase == TouchPhase::Down,
                Event::Char(_) | Event::Softkey(_) => true,
                Event::Pinch { .. } => false,
            };
            if wakes {
                self.p.asleep = false;
                self.p.waking = true;
                self.p.queue.clear();
            }
            return;
        }
        self.p.queue.push_back(ev);
    }

    /// A PC key from the page (`KeyboardEvent.key`, Ctrl and Shift held). False when it means
    /// nothing here (the page then leaves it to the browser).
    pub fn pc_key(&mut self, key: &str, ctrl: bool, shift: bool) -> bool {
        let pk = if key.chars().count() == 1 { PcKey::Character(key) } else { PcKey::Named(key) };
        let events = pckeys::translate(pk, None, ctrl, shift);
        if events.is_empty() {
            return false;
        }
        for ev in events {
            self.push(ev);
        }
        true
    }

    /// One G2 key from the on-screen keypad going down or up: Shift and Alpha, which hold for
    /// every key pressed while they are down (`prisme_ui::held`; a finger on them, another on
    /// the keys).
    pub fn key(&mut self, key: prisme_hal::Key, pressed: bool) {
        self.push(Event::Key { key, pressed });
    }

    /// One G2 key from the on-screen keypad, pressed and released.
    pub fn tap(&mut self, key: prisme_hal::Key) {
        for ev in pckeys::taps([key]) {
            self.push(ev);
        }
    }

    /// Run what is waiting, with the page's clocks. Returns how long the page waits before the
    /// next step if nothing happens meanwhile (milliseconds); `None`: until the next input
    /// (asleep, or stopped).
    pub fn step(&mut self, now_ms: u64, clock: Option<Clock>) -> Option<u32> {
        // The page's clock never goes back (performance.now()); keep it so whatever it sends.
        self.p.now_ms = self.p.now_ms.max(now_ms);
        if std::mem::take(&mut self.p.waking) {
            self.p.asleep_ms += self.p.now_ms.saturating_sub(self.p.slept_at);
        }
        self.p.clock = clock;
        let mut log = core::mem::take(&mut self.log);
        let mut say = |l: &str| log.push(l.to_string());
        let mut turns = 0;
        let wait = loop {
            if self.stopped.is_some() || self.p.asleep {
                break None;
            }
            if turns == MAX_TURNS {
                break Some(0);
            }
            turns += 1;
            let ended = match self.session.frame(&mut self.p, &mut say) {
                Some(e) => Some(e),
                None => match self.session.take_pending().or_else(|| self.p.queue.pop_front()) {
                    Some(ev) => self.session.handle(&mut self.p, ev, &mut say),
                    None => break Some(self.session.wait_ms()),
                },
            };
            match ended {
                None => {}
                Some(Ended::RestartPr1sme) => {
                    // As the desktop simulator: the launcher again, on the same files.
                    say("Simulator: restarting Pr1sme (files kept).");
                    self.session = Session::new(&self.p, self.theme, self.fs.clone());
                }
                Some(e) => {
                    self.p.queue.clear();
                    self.stopped = stop_reason(e);
                    if let Some(why) = self.stopped {
                        say(&format!("Simulator: {why}"));
                    }
                }
            }
        };
        self.log = log;
        wait
    }

    /// After a stop (Restart to HP OS, USB loading mode): Pr1sme again, on the same files.
    pub fn restart(&mut self) {
        self.stopped = None;
        self.p.asleep = false;
        self.p.queue.clear();
        self.session = Session::new(&self.p, self.theme, self.fs.clone());
    }

    /// The frame to show, once per change.
    pub fn take_frame(&mut self) -> Option<&[u8]> {
        if !self.p.frame_ready {
            return None;
        }
        self.p.frame_ready = false;
        Some(&self.p.rgba)
    }

    pub fn asleep(&self) -> bool {
        self.p.asleep
    }

    pub fn stopped(&self) -> Option<&'static str> {
        self.stopped
    }

    /// Did the files change since the last call?
    pub fn files_changed(&mut self) -> bool {
        self.changed.replace(false)
    }

    /// The files, to save ([`files::restore`] reads them back).
    pub fn save_files(&self) -> String {
        files::snapshot(&*self.fs.borrow())
    }

    /// Log lines since the last call (exam mode, your files, restarts).
    pub fn take_log(&mut self) -> Vec<String> {
        core::mem::take(&mut self.log)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use prisme_hal::Key;

    fn clock() -> Option<Clock> {
        Some(Clock { year: 2027, month: 1, day: 1, hour: 12, minute: 0 })
    }

    /// Steps until idle, with time passing.
    fn settle(c: &mut Core, t: &mut u64) {
        for _ in 0..10 {
            *t += 50;
            if c.step(*t, clock()) != Some(0) {
                break;
            }
        }
    }

    fn frame(c: &mut Core) -> Vec<u8> {
        c.take_frame().map(<[u8]>::to_vec).expect("a frame")
    }

    #[test]
    fn draws_the_home_screen_then_waits() {
        let mut c = Core::new(false, None);
        let wait = c.step(0, clock()).expect("running");
        assert!(wait > 0 && wait <= 1000, "{wait}");
        let f = frame(&mut c);
        assert_eq!(f.len(), FRAME_BYTES);
        assert!(f.chunks(4).all(|p| p[3] == 255), "opaque");
        assert!(f.chunks(4).any(|p| p[..3] != f[..3]), "something drawn");
        assert!(c.step(10, clock()).is_some());
        assert!(c.take_frame().is_none(), "nothing changed: no new frame");
    }

    #[test]
    fn keys_reach_the_launcher() {
        let mut c = Core::new(false, None);
        let mut t = 0;
        settle(&mut c, &mut t);
        let home = frame(&mut c);
        // The arrows move the selection, and back.
        assert!(c.pc_key("ArrowRight", false, false));
        settle(&mut c, &mut t);
        let moved = frame(&mut c);
        assert_ne!(home, moved);
        assert!(c.pc_key("ArrowLeft", false, false));
        settle(&mut c, &mut t);
        assert_eq!(frame(&mut c), home);
        // Home is the Home view: Calc, typed into from the keypad.
        c.tap(Key::Home);
        settle(&mut c, &mut t);
        let calc = frame(&mut c);
        assert_ne!(calc, home);
        c.tap(Key::D7);
        settle(&mut c, &mut t);
        assert_ne!(frame(&mut c), calc);
        assert!(!c.pc_key("Shift", false, true), "a modifier alone is not a key");
        assert!(!c.pc_key("é", false, false), "no G2 key types it");
    }

    /// Alpha held on the keypad (its press, then its release later): the keys tapped meanwhile
    /// all type their letter, and the release is a key-up the launcher sees.
    #[test]
    fn keypad_alpha_held_for_several_keys() {
        let mut c = Core::new(false, None);
        let mut t = 0;
        settle(&mut c, &mut t);
        c.tap(Key::D5); // Shell
        c.key(Key::Alpha, true);
        assert_eq!(c.p.queue.back(), Some(&Event::Key { key: Key::Alpha, pressed: true }));
        for k in [Key::AbC, Key::Template, Key::Cos, Key::Comma] {
            c.tap(k); // e c h o
        }
        c.key(Key::Alpha, false);
        assert_eq!(c.p.queue.back(), Some(&Event::Key { key: Key::Alpha, pressed: false }));
        for k in [Key::Space, Key::D4, Key::D2, Key::Space, Key::Shift, Key::D5, Key::Space] {
            c.tap(k); // " 42 > "
        }
        c.key(Key::Alpha, true);
        c.tap(Key::Pow); // f
        c.key(Key::Alpha, false);
        c.tap(Key::Enter);
        settle(&mut c, &mut t);
        assert!(c.save_files().contains("F /home/user/f 3\n42\n"), "{}", c.save_files());
    }

    #[test]
    fn on_puts_it_to_sleep_and_a_key_wakes_it() {
        let mut c = Core::new(true, None);
        let mut t = 0;
        settle(&mut c, &mut t);
        assert!(c.pc_key("F12", false, false), "On");
        assert_eq!(c.step(100, clock()), None, "asleep: nothing until an input");
        assert!(c.asleep());
        c.pc_key("ArrowDown", false, false);
        assert!(!c.asleep(), "a key wakes it");
        assert!(c.step(5000, clock()).is_some());
        let _ = c.take_frame();
        assert_eq!(c.p.asleep_ms, 4900, "asleep from 100 to 5000 ms");
        assert!(c.p.power().is_some(), "a made-up power readout, as on the desktop");
        // The key that woke it did nothing else.
        assert!(c.step(5100, clock()).is_some());
        assert!(c.take_frame().is_none());
    }

    #[test]
    fn files_are_kept_across_visits() {
        let mut c = Core::new(false, None);
        c.step(0, clock());
        assert!(!c.files_changed(), "starting changes no file");
        let saved = c.save_files();
        assert!(saved.contains("/home/user/notes.txt"));
        let mut fs = files::restore(&saved).unwrap();
        prisme_fs::Fs::write(&mut fs, "/home/user/mine.txt", "kept", false).unwrap();
        let c2 = Core::new(false, Some(&files::snapshot(&fs)));
        assert!(c2.save_files().contains("F /home/user/mine.txt 4\nkept\n"));
        // Damaged: the example files, and it says so.
        let mut c3 = Core::new(false, Some("garbage"));
        assert!(c3.save_files().contains("/home/user/notes.txt"));
        assert!(c3.take_log()[0].starts_with("files: the saved files cannot be read"));
    }

    #[test]
    fn touches_and_floods() {
        let mut c = Core::new(false, None);
        let mut t = 0;
        settle(&mut c, &mut t);
        for i in 0..1000u16 {
            c.push(Event::Touch { x: i % 320, y: 120, phase: TouchPhase::Move });
        }
        c.push(Event::Touch { x: 10, y: 120, phase: TouchPhase::Up });
        settle(&mut c, &mut t);
        assert!(c.p.queue.is_empty(), "all handled");
    }

    #[test]
    fn restart_to_hp_os_stops_it_until_start_again() {
        let mut c = Core::new(false, None);
        let mut t = 0;
        settle(&mut c, &mut t);
        // Settings (8), System page (3), Restart to HP OS, confirmed: as the launcher's own test.
        for k in [Key::D8, Key::D3, Key::Down, Key::Down, Key::Enter, Key::Enter] {
            c.tap(k);
        }
        assert_eq!(c.step(1000, clock()), None);
        assert!(c.stopped().unwrap().contains("HP OS"));
        assert!(c.take_log().iter().any(|l| l.contains("HP OS")));
        c.tap(Key::D1);
        assert!(c.p.queue.is_empty(), "stopped: input dropped");
        c.restart();
        assert_eq!(c.stopped(), None);
        assert!(c.step(1100, clock()).is_some(), "running again");
        assert!(c.save_files().contains("/home/user/notes.txt"), "on the same files");
    }

    #[test]
    fn stop_reasons() {
        assert!(stop_reason(Ended::RestartToHpOs).unwrap().contains("HP OS"));
        assert!(stop_reason(Ended::RestartToUsbLoading).unwrap().contains("USB"));
        assert_eq!(stop_reason(Ended::RestartPr1sme), None);
    }
}
