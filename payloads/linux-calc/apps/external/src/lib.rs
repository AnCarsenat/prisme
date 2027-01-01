//! Pr1sme custom apps: programs the owner installs, run as confined child processes.
//!
//! A custom app is a folder in the home folder, **`/home/user/apps/NAME`**, holding a
//! [`manifest`] (name, icon, program), its program and its files. The launcher lists every such
//! folder after the built-in apps ([`scan`]); opening one starts its program ([`ExternalApp`]),
//! which draws through a pipe in Pr1sme's external-app protocol ([`proto`]): pr1sme keeps the
//! screen and the keyboard all along, draws the app's frames under its top bar and sends it the
//! keys. The global keys stay pr1sme's (On, Shift+On, Apps, Home, CAS), and pr1sme gets the
//! screen back whatever the app does: it never had it.
//!
//! The program runs confined ([`process`], Linux: Landlock, no capabilities), and is ended when
//! the app is closed, when pr1sme ends, and when exam mode starts ([`App::exam_safe`] is false).
//! Its files are in the home folder like any other, so exam mode hides them (or erases them)
//! with the rest: during an exam no custom app is listed, and none starts.
//!
//! Install a bundle (`NAME.p1app`, a folder) with `pr1sme --install-app PATH`
//! ([`process::install`]). The Doom bundle (doomgeneric + Freedoom) is built by
//! `tools/image/external/package/pr1sme-doom`.

extern crate alloc;

#[cfg(target_os = "linux")]
use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use embedded_graphics::mono_font::MonoTextStyle;
use embedded_graphics::pixelcolor::Rgb565;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::{PrimitiveStyle, Rectangle};
use prisme_fs::Fs;
use prisme_hal::{Event, Framebuffer, Key, WIDTH};
use prisme_ui::font::{BODY, LABEL};
use prisme_ui::{App, AppAction, System, BAR_H, MIN_TICK_MS};

pub mod manifest;
#[cfg(target_os = "linux")]
pub mod process;
pub mod proto;

pub use manifest::Manifest;

/// Where custom apps are installed (an app path: the apps' `/home/user/apps`).
pub const APPS_DIR: &str = "/home/user/apps";

/// A custom app found in [`APPS_DIR`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Installed {
    /// Its folder's name (`doom`).
    pub folder: String,
    pub manifest: Manifest,
}

impl Installed {
    /// A number for the launcher, the same for the same folder (FNV-1a of its name).
    pub fn id(&self) -> u32 {
        id_of(&self.folder)
    }

    /// Its folder, as an app path.
    pub fn path(&self) -> String {
        format!("{APPS_DIR}/{}", self.folder)
    }
}

/// The launcher's number for the app in folder `folder`.
pub fn id_of(folder: &str) -> u32 {
    folder.bytes().fold(0x811c_9dc5u32, |h, b| (h ^ b as u32).wrapping_mul(0x0100_0193))
}

/// An app folder's name: 1 to 16 of a-z, 0-9, `-`.
pub fn is_app_folder_name(s: &str) -> bool {
    (1..=16).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// The custom apps installed in `fs`, by folder name. Folders without a readable, valid
/// manifest are left out (and named in the second list, with why).
pub fn scan(fs: &dyn Fs) -> (Vec<Installed>, Vec<(String, String)>) {
    let (mut ok, mut bad) = (Vec::new(), Vec::new());
    let Ok(list) = fs.list(APPS_DIR) else { return (ok, bad) };
    for e in list.iter().filter(|e| e.dir) {
        if !is_app_folder_name(&e.name) {
            continue; // `.doom.installing` and other strays
        }
        match fs
            .read(&format!("{APPS_DIR}/{}/manifest", e.name))
            .map_err(|e| format!("{e:?}"))
            .and_then(|t| manifest::parse(&t))
        {
            Ok(manifest) => ok.push(Installed { folder: e.name.clone(), manifest }),
            Err(why) => bad.push((e.name.clone(), why)),
        }
    }
    ok.sort_by(|a, b| a.folder.cmp(&b.folder));
    (ok, bad)
}

/// Draw a manifest icon (`#` ink, `*` accent) with its top-left corner at `at`.
pub fn draw_icon(fb: &mut Framebuffer, icon: &[String], at: Point, ink: Rgb565, accent: Rgb565) {
    let px = icon.iter().enumerate().flat_map(|(y, row)| {
        row.bytes().enumerate().filter_map(move |(x, c)| {
            let color = match c {
                b'#' => ink,
                b'*' => accent,
                _ => return None,
            };
            Some(Pixel(at + Point::new(x as i32, y as i32), color))
        })
    });
    let _ = fb.draw_iter(px);
}

// Where the apps' files are on disk, and the log: set once by the device program.
#[cfg(target_os = "linux")]
static ROOT: std::sync::Mutex<Option<std::path::PathBuf>> = std::sync::Mutex::new(None);
#[cfg(target_os = "linux")]
static LOG: std::sync::Mutex<Option<fn(&str)>> = std::sync::Mutex::new(None);

/// The folder that holds the apps' tree on disk (`DiskFs`'s root): custom apps run only from
/// disk. `None` (files in memory): they do not run.
#[cfg(target_os = "linux")]
pub fn set_root(root: Option<std::path::PathBuf>) {
    *ROOT.lock().unwrap_or_else(|e| e.into_inner()) = root;
}

/// Where the apps' log lines go (`app NAME: ...`).
#[cfg(target_os = "linux")]
pub fn set_log(log: Option<fn(&str)>) {
    *LOG.lock().unwrap_or_else(|e| e.into_inner()) = log;
}

#[cfg(target_os = "linux")]
fn log(line: &str) {
    if let Some(f) = *LOG.lock().unwrap_or_else(|e| e.into_inner()) {
        f(line);
    }
}

/// Held keys are let go after a gap this long between two ticks (the app was in the
/// background, or the screen off): their key-up went to nobody.
const GAP_MS: u64 = 500;

enum State {
    /// Starts at the next tick.
    Idle,
    #[cfg(target_os = "linux")]
    Running(Box<process::Running>),
    /// Could not start, or ended badly: why.
    Ended(String),
}

/// A custom app on screen: its process's frames, its keys.
pub struct ExternalApp {
    app: Installed,
    state: State,
    #[cfg(target_os = "linux")]
    parser: proto::Parser,
    palette: [u16; 256],
    frame: Option<Vec<u8>>,
    /// Keys down (HP numbers), to let go after a gap.
    held: [bool; 64],
    last_tick: Option<u64>,
    /// Frames shown, and the clock at the first and the last.
    frames: u64,
    #[cfg(target_os = "linux")]
    first_ms: u64,
    #[cfg(target_os = "linux")]
    last_ms: u64,
}

impl ExternalApp {
    pub fn new(app: Installed) -> Self {
        Self {
            app,
            state: State::Idle,
            #[cfg(target_os = "linux")]
            parser: proto::Parser::new(),
            palette: [0; 256],
            frame: None,
            held: [false; 64],
            last_tick: None,
            frames: 0,
            #[cfg(target_os = "linux")]
            first_ms: 0,
            #[cfg(target_os = "linux")]
            last_ms: 0,
        }
    }

    /// Frames received since it started (tests).
    pub fn frames(&self) -> u64 {
        self.frames
    }

    /// The process is running.
    pub fn running(&self) -> bool {
        #[cfg(target_os = "linux")]
        return matches!(self.state, State::Running(_));
        #[cfg(not(target_os = "linux"))]
        false
    }

    /// Why it is not running, if it ended badly or could not start.
    pub fn error(&self) -> Option<&str> {
        match &self.state {
            State::Ended(why) => Some(why),
            _ => None,
        }
    }

    #[cfg(target_os = "linux")]
    fn tag(&self) -> String {
        format!("app {}", self.app.folder)
    }

    #[cfg(target_os = "linux")]
    fn rate(&self) -> String {
        if self.frames < 2 || self.last_ms <= self.first_ms {
            return format!("{} frames", self.frames);
        }
        let ms = self.last_ms - self.first_ms;
        let tenths = (self.frames - 1) * 10_000 / ms;
        format!(
            "{} frames in {}.{} s, {}.{} frames/s",
            self.frames,
            ms / 1000,
            ms % 1000 / 100,
            tenths / 10,
            tenths % 10
        )
    }

    #[cfg(target_os = "linux")]
    fn start(&mut self) {
        let root = ROOT.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let Some(root) = root else {
            self.state = State::Ended("Custom apps run only with the files on disk.".into());
            return;
        };
        let dir = root.join(self.app.path().trim_start_matches('/'));
        match process::spawn(&dir, &self.app.manifest) {
            Ok(s) => {
                log(&format!(
                    "{}: started (pid {}), confined to {} (Landlock {})",
                    self.tag(),
                    s.running.pid(),
                    dir.display(),
                    s.landlock
                ));
                self.state = State::Running(Box::new(s.running));
                self.frames = 0;
                self.frame = None;
                self.parser = proto::Parser::new();
            }
            Err(why) => {
                log(&format!("{}: not started: {why}", self.tag()));
                self.state = State::Ended(why);
            }
        }
    }

    #[cfg(not(target_os = "linux"))]
    fn start(&mut self) {
        self.state = State::Ended("Custom apps run on Linux only.".into());
    }

    /// Read what the app sent: frames, its end. Returns what the host should do.
    #[cfg(target_os = "linux")]
    fn poll(&mut self, now: u64) -> AppAction {
        let State::Running(run) = &mut self.state else { return AppAction::None };
        let mut bytes = Vec::new();
        let open = run.read(&mut bytes);
        self.parser.push(&bytes);
        let mut redraw = false;
        loop {
            match self.parser.take() {
                Ok(None) => break,
                Ok(Some(proto::Message::Palette(p))) => self.palette = *p,
                Ok(Some(proto::Message::Frame(f))) => {
                    self.frame = Some(f);
                    if self.frames == 0 {
                        self.first_ms = now;
                    }
                    self.frames += 1;
                    self.last_ms = now;
                    run.send([proto::FRAME_SHOWN, 0], true);
                    redraw = true;
                }
                Err(e) => {
                    let why = format!("It broke Pr1sme's app protocol ({e}) and was ended.");
                    log(&format!("{}: protocol error ({e}); ended", self.tag()));
                    self.state = State::Ended(why);
                    return AppAction::Redraw;
                }
            }
        }
        run.flush();
        if open {
            return if redraw { AppAction::Redraw } else { AppAction::None };
        }
        // Its output closed: it has ended (or is about to).
        let status = run.exited().unwrap_or_else(|| run.wait());
        let last = run.last_error_line();
        let rate = self.rate();
        if status == 0 {
            log(&format!("{}: ended ({rate})", self.tag()));
            self.state = State::Idle;
            self.release_all();
            AppAction::Exit
        } else {
            let line = last.map(|l| format!(": {l}")).unwrap_or_default();
            log(&format!("{}: ended with status {status} ({rate}){line}", self.tag()));
            self.state = State::Ended(format!("It ended with status {status}{line}"));
            AppAction::Redraw
        }
    }

    #[cfg(not(target_os = "linux"))]
    fn poll(&mut self, _now: u64) -> AppAction {
        AppAction::None
    }

    fn send_key(&mut self, key: Key, pressed: bool) {
        let k = key as u8;
        if (k as usize) < self.held.len() {
            self.held[k as usize] = pressed;
        }
        #[cfg(target_os = "linux")]
        if let State::Running(run) = &mut self.state {
            run.send([if pressed { proto::KEY_DOWN } else { proto::KEY_UP }, k], false);
        }
    }

    fn release_all(&mut self) {
        for k in Key::ALL {
            if self.held.get(k as usize).copied().unwrap_or(false) {
                self.send_key(k, false);
            }
        }
    }

    /// End the app now (the quit soft key).
    pub fn quit(&mut self) {
        #[cfg(target_os = "linux")]
        if matches!(self.state, State::Running(_)) {
            log(&format!("{}: closed from Pr1sme ({})", self.tag(), self.rate()));
        }
        self.state = State::Idle; // dropping the process kills it
        self.held = [false; 64];
    }
}

impl App for ExternalApp {
    fn name(&self) -> &str {
        &self.app.manifest.name
    }

    fn softkeys(&self, _: &System) -> [&str; 6] {
        match self.state {
            State::Ended(_) => ["", "", "", "", "", "back"],
            _ => ["", "", "", "", "", "quit"],
        }
    }

    fn handle(&mut self, ev: Event, _: &mut System) -> AppAction {
        match (&self.state, ev) {
            (State::Ended(_), Event::Key { key: Key::Esc | Key::Enter, pressed: true }) => {
                self.state = State::Idle;
                AppAction::Exit
            }
            (State::Ended(_), _) => AppAction::None,
            (_, Event::Key { key, pressed }) => {
                self.send_key(key, pressed);
                AppAction::None
            }
            _ => AppAction::None,
        }
    }

    fn softkey(&mut self, index: usize, _: &mut System) -> AppAction {
        if index != 5 {
            return AppAction::None;
        }
        self.quit();
        AppAction::Exit
    }

    fn tick(&mut self, sys: &mut System) -> AppAction {
        let now = sys.millis.unwrap_or(0);
        if self.last_tick.is_some_and(|t| now.saturating_sub(t) > GAP_MS) {
            self.release_all();
        }
        self.last_tick = Some(now);
        if matches!(self.state, State::Idle) {
            self.start();
            self.last_tick = Some(now);
            return AppAction::Redraw;
        }
        self.poll(now)
    }

    fn next_tick(&self, _: &System) -> Option<u32> {
        match self.state {
            State::Ended(_) => None,
            _ => Some(MIN_TICK_MS),
        }
    }

    /// Never during an exam: its files are hidden with the home folder, and it is ended first.
    fn exam_safe(&self) -> bool {
        false
    }

    fn draw(&self, fb: &mut Framebuffer, sys: &System) {
        let t = sys.theme;
        let top = BAR_H as usize;
        let area = Rectangle::new(
            Point::new(0, BAR_H),
            Size::new(WIDTH, proto::FRAME_H as u32 + prisme_ui::font::LROW as u32),
        );
        if let State::Ended(why) = &self.state {
            let _ = area.into_styled(PrimitiveStyle::with_fill(t.paper)).draw(fb);
            draw_icon(fb, &self.app.manifest.icon, Point::new(154, 70), t.ink, t.accent);
            let name = MonoTextStyle::new(BODY, t.ink);
            let nx = 160 - prisme_ui::text_width(&self.app.manifest.name, name) / 2;
            prisme_ui::text(fb, &self.app.manifest.name, Point::new(nx, 90), name);
            let st = MonoTextStyle::new(LABEL, t.muted);
            for (i, line) in prisme_ui::font::wrap(why, WIDTH as i32 - 24).iter().enumerate() {
                prisme_ui::text(fb, line, Point::new(12, 110 + i as i32 * prisme_ui::font::LROW), st);
            }
            return;
        }
        let _ = area.into_styled(PrimitiveStyle::with_fill(Rgb565::BLACK)).draw(fb);
        match &self.frame {
            Some(f) => {
                let px = fb.pixels_mut();
                for (y, row) in f.chunks_exact(proto::FRAME_W).enumerate() {
                    let start = (top + y) * WIDTH as usize;
                    for (d, &i) in px[start..start + proto::FRAME_W].iter_mut().zip(row) {
                        *d = self.palette[i as usize];
                    }
                }
            }
            None => {
                let st = MonoTextStyle::new(LABEL, Rgb565::new(20, 40, 20));
                let s = format!("Starting {}...", self.app.manifest.name);
                prisme_ui::text(fb, &s, Point::new(160 - prisme_ui::text_width(&s, st) / 2, 110), st);
            }
        }
        // The manifest's help, in the row between the frame and the soft keys.
        if !self.app.manifest.help.is_empty() {
            let y = BAR_H + proto::FRAME_H as i32;
            let strip = Rectangle::new(Point::new(0, y), Size::new(WIDTH, prisme_ui::font::LROW as u32));
            let _ = strip.into_styled(PrimitiveStyle::with_fill(t.paper)).draw(fb);
            prisme_ui::text(fb, &self.app.manifest.help, Point::new(4, y), MonoTextStyle::new(LABEL, t.muted));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use prisme_fs::MemFs;

    fn manifest(name: &str) -> String {
        format!("format=1\nname={name}\nexec=run\n")
    }

    #[test]
    fn scan_finds_valid_bundles_only() {
        let mut fs = MemFs::new();
        assert_eq!(scan(&fs).0, vec![], "no apps folder");
        for d in [
            "/home",
            "/home/user",
            APPS_DIR,
            "/home/user/apps/zeta",
            "/home/user/apps/doom",
            "/home/user/apps/bad",
            "/home/user/apps/.x.installing",
            "/home/user/apps/Up",
        ] {
            fs.mkdir(d).unwrap();
        }
        fs.write("/home/user/apps/zeta/manifest", &manifest("Zeta"), false).unwrap();
        fs.write("/home/user/apps/doom/manifest", &manifest("Doom"), false).unwrap();
        fs.write("/home/user/apps/bad/manifest", "format=9\n", false).unwrap();
        fs.write("/home/user/apps/.x.installing/manifest", &manifest("X"), false).unwrap();
        fs.write("/home/user/apps/Up/manifest", &manifest("Up"), false).unwrap();
        fs.write("/home/user/apps/file", "not a folder", false).unwrap();
        let (ok, bad) = scan(&fs);
        assert_eq!(ok.iter().map(|a| a.folder.as_str()).collect::<Vec<_>>(), ["doom", "zeta"]);
        assert_eq!(bad.len(), 1);
        assert_eq!(bad[0].0, "bad");
        assert_eq!(ok[0].path(), "/home/user/apps/doom");
        assert_ne!(ok[0].id(), ok[1].id());
        assert_eq!(ok[0].id(), id_of("doom"));
    }

    #[test]
    fn folder_names() {
        for good in ["doom", "a", "my-app2", "abcdefghijklmnop"] {
            assert!(is_app_folder_name(good), "{good}");
        }
        for bad in ["", "Doom", "a b", "..", ".x", "a/b", "abcdefghijklmnopq", "é"] {
            assert!(!is_app_folder_name(bad), "{bad}");
        }
    }

    #[test]
    fn never_during_an_exam() {
        let app = ExternalApp::new(Installed {
            folder: "doom".into(),
            manifest: manifest::parse(&manifest("Doom")).unwrap(),
        });
        assert!(!app.exam_safe());
    }
}
