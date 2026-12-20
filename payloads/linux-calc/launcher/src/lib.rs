//! Pr1sme home screen and app host — "paper" design.
//!
//! Home: thin top bar, a hairline grid of square app cells (5 × 3, 64 px), and a line describing
//! the selection. Light theme by default, dark available.
//!
//! The launcher hosts apps the HP Prime way: the **top bar** stays on every screen (tap RAD/DEG or
//! EXACT/APPROX to switch them, tap the time or battery for the status panel), apps get a
//! **soft-key menu** of six touch buttons at the bottom, and global keys work everywhere:
//! **On** suspends, **Apps** or **Home** go back to the home screen, **Shift+Home** opens the
//! status panel (date, time, battery; angle, CAS mode, entry, theme).
//!
//! Keyboard-first: arrows move, **digits 1–9 open an app**, Enter opens the selected one,
//! Alpha + letter jumps to the app starting with that letter.

#![no_std]

extern crate alloc;

use alloc::boxed::Box;
use alloc::format;
use alloc::vec::Vec;

use embedded_graphics::mono_font::MonoTextStyle;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::{Line, PrimitiveStyle, Rectangle};
use embedded_graphics::text::{Alignment, Baseline, Text, TextStyleBuilder};
use prisme_hal::{Event, Framebuffer, Key, Platform, TouchPhase, WIDTH};
use prisme_ui::font::{BODY, LABEL};
use prisme_ui::panel::{Panel, PanelAction};
use prisme_ui::procs::{Proc, SharedProcs, LAUNCHER_PID};
use prisme_ui::system::ExamData;

const HOME: &str = "/home/user";
/// Where your files wait while an exam hides them.
const EXAM_STORE: &str = "/var/exam-hidden";
use prisme_ui::toolbox::{Toolbox, ToolboxAction};
use prisme_ui::topbar::{self, TopBarHit};
use prisme_ui::{icons, softkeys, App, AppAction, System, BAR_H};

pub use prisme_ui::{Theme, DARK, LIGHT};

/// The apps on the home screen, in grid order. Digit `n` opens the `n`-th.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AppId {
    Cas,
    Calc,
    Graph,
    Python,
    Shell,
    Editor,
    Files,
    Settings,
    About,
}

struct AppInfo {
    id: AppId,
    name: &'static str,
    about: &'static str,
    icon: icons::Bitmap,
}

const APPS: [AppInfo; 9] = [
    AppInfo { id: AppId::Cas, name: "CAS", about: "symbolic algebra", icon: icons::CAS },
    AppInfo { id: AppId::Calc, name: "Calc", about: "textbook, algebraic or RPN", icon: icons::CALC },
    AppInfo { id: AppId::Graph, name: "Graph", about: "functions and plots", icon: icons::GRAPH },
    AppInfo { id: AppId::Python, name: "Python", about: "scripts and REPL", icon: icons::PYTHON },
    AppInfo { id: AppId::Shell, name: "Shell", about: "files and system", icon: icons::SHELL },
    AppInfo { id: AppId::Editor, name: "Editor", about: "code and notes", icon: icons::EDITOR },
    AppInfo { id: AppId::Files, name: "Files", about: "programs and data", icon: icons::FILES },
    AppInfo { id: AppId::Settings, name: "Settings", about: "modes, theme, power", icon: icons::SETTINGS },
    AppInfo { id: AppId::About, name: "About", about: "Pr1sme, versions", icon: icons::ABOUT },
];

// Layout. The grid fills the width exactly: 5 × 64 = 320.
const CELL: i32 = 64;
const COLS: usize = 5;
const GRID_ROWS: i32 = 3;
const GRID_TOP: i32 = BAR_H;
const GRID_BOTTOM: i32 = GRID_TOP + GRID_ROWS * CELL;

/// What the caller should do after an event on the home screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    None,
    Redraw,
    Launch(AppId),
    Suspend,
}

/// Home screen state.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Launcher {
    selected: usize,
    /// Alpha was pressed: the next key is a letter and jumps to the app starting with it.
    alpha: bool,
}

impl Launcher {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn selected(&self) -> AppId {
        APPS[self.selected].id
    }

    /// Top-left corner of cell `i`.
    fn cell(i: usize) -> Point {
        Point::new((i % COLS) as i32 * CELL, GRID_TOP + (i / COLS) as i32 * CELL)
    }

    /// Which app cell is at (x, y), if any.
    pub fn hit(x: u16, y: u16) -> Option<usize> {
        let (x, y) = (x as i32, y as i32);
        if !(GRID_TOP..GRID_BOTTOM).contains(&y) || x >= WIDTH as i32 {
            return None;
        }
        let i = ((y - GRID_TOP) / CELL) as usize * COLS + (x / CELL) as usize;
        (i < APPS.len()).then_some(i)
    }

    pub fn handle(&mut self, ev: Event) -> Action {
        match ev {
            Event::Key { key, pressed: true } => self.key(key),
            Event::Touch { x, y, phase: TouchPhase::Up } => match Self::hit(x, y) {
                Some(i) => {
                    self.selected = i;
                    Action::Launch(APPS[i].id)
                }
                None => Action::None,
            },
            _ => Action::None,
        }
    }

    fn key(&mut self, key: Key) -> Action {
        let n = APPS.len();
        if key == Key::Alpha {
            self.alpha = !self.alpha;
            return Action::None;
        }
        if key == Key::Shift {
            return Action::None;
        }
        if core::mem::take(&mut self.alpha) {
            // Alpha + letter: select the first app whose name starts with it.
            let Some(c) = key.alpha() else { return Action::None };
            return match APPS.iter().position(|a| a.name.starts_with(c)) {
                Some(j) if j != self.selected => {
                    self.selected = j;
                    Action::Redraw
                }
                _ => Action::None,
            };
        }
        let i = self.selected;
        let cells = COLS * GRID_ROWS as usize;
        let target = match key {
            Key::Left => (i + n - 1) % n,
            Key::Right => (i + 1) % n,
            // Up/down stay in the column; rows without an app there are skipped.
            Key::Down => (1..=GRID_ROWS as usize).map(|k| (i + k * COLS) % cells).find(|&j| j < n).unwrap_or(i),
            Key::Up => (1..=GRID_ROWS as usize)
                .map(|k| (i + (GRID_ROWS as usize - k) * COLS) % cells)
                .find(|&j| j < n)
                .unwrap_or(i),
            Key::Enter => return Action::Launch(APPS[i].id),
            Key::On => return Action::Suspend,
            k => {
                return match k.digit() {
                    Some(d) if (1..=n as u8).contains(&d) => {
                        self.selected = d as usize - 1;
                        Action::Launch(APPS[self.selected].id)
                    }
                    _ => Action::None,
                }
            }
        };
        if target == i {
            Action::None
        } else {
            self.selected = target;
            Action::Redraw
        }
    }

    pub fn draw(&self, fb: &mut Framebuffer, sys: &System) {
        let t = sys.theme;
        let _ = fb.clear(t.paper);
        topbar::draw(fb, sys);

        let center = TextStyleBuilder::new().alignment(Alignment::Center).baseline(Baseline::Top).build();
        for (i, app) in APPS.iter().enumerate() {
            let at = Self::cell(i);
            let on = i == self.selected;
            let blocked = sys.exam && exam_blocked(app.id, sys);
            let (ink, muted) = match (on, blocked) {
                (true, _) => (t.sel_ink, t.sel_ink),
                (false, true) => (t.hair, t.hair),
                (false, false) => (t.ink, t.muted),
            };
            if on {
                let _ = Rectangle::new(at, Size::new(CELL as u32, CELL as u32))
                    .into_styled(PrimitiveStyle::with_fill(t.sel))
                    .draw(fb);
            }
            let _ = Text::with_baseline(
                &format!("{}", i + 1),
                at + Point::new(5, 4),
                MonoTextStyle::new(LABEL, muted),
                Baseline::Top,
            )
            .draw(fb);
            icons::draw(fb, app.icon, at + Point::new((CELL - 12) / 2, 19), ink, t.accent);
            let _ =
                Text::with_text_style(app.name, at + Point::new(CELL / 2, 40), MonoTextStyle::new(BODY, ink), center)
                    .draw(fb);
        }

        // Hairline grid.
        let hair = PrimitiveStyle::with_stroke(t.hair, 1);
        for c in 1..COLS as i32 {
            let _ = Line::new(Point::new(c * CELL, GRID_TOP), Point::new(c * CELL, GRID_BOTTOM - 1))
                .into_styled(hair)
                .draw(fb);
        }
        for r in 1..=GRID_ROWS {
            let y = GRID_TOP + r * CELL;
            let _ = Line::new(Point::new(0, y), Point::new(WIDTH as i32 - 1, y)).into_styled(hair).draw(fb);
        }

        // Bottom line: what the selection is, and how to open things.
        let app = &APPS[self.selected];
        let y = GRID_BOTTOM + 10;
        let x = Text::with_baseline(app.name, Point::new(6, y), MonoTextStyle::new(BODY, t.ink), Baseline::Top)
            .draw(fb)
            .map_or(6, |p| p.x);
        let _ =
            Text::with_baseline(app.about, Point::new(x + 8, y + 2), MonoTextStyle::new(LABEL, t.muted), Baseline::Top)
                .draw(fb);
        let right = TextStyleBuilder::new().alignment(Alignment::Right).baseline(Baseline::Top).build();
        let _ = Text::with_text_style(
            "1-9 open",
            Point::new(WIDTH as i32 - 6, y + 2),
            MonoTextStyle::new(LABEL, t.muted),
            right,
        )
        .draw(fb);
    }
}

/// Apps that don't exist yet, or are blocked in exam mode: icon, name, why, and a way back.
struct Placeholder(&'static AppInfo, &'static str);

impl App for Placeholder {
    fn name(&self) -> &str {
        self.0.name
    }

    fn softkeys(&self, _: &System) -> [&str; 6] {
        ["", "", "", "", "", "back"]
    }

    fn handle(&mut self, ev: Event, _: &mut System) -> AppAction {
        match ev {
            Event::Key { key: Key::Esc, pressed: true } => AppAction::Exit,
            _ => AppAction::None,
        }
    }

    fn softkey(&mut self, index: usize, _: &mut System) -> AppAction {
        if index == 5 {
            AppAction::Exit
        } else {
            AppAction::None
        }
    }

    fn draw(&self, fb: &mut Framebuffer, sys: &System) {
        let t = sys.theme;
        let _ = fb.clear(t.paper);
        let center = TextStyleBuilder::new().alignment(Alignment::Center).baseline(Baseline::Top).build();
        icons::draw(fb, self.0.icon, Point::new(154, 92), t.ink, t.accent);
        let _ =
            Text::with_text_style(self.0.name, Point::new(160, 112), MonoTextStyle::new(BODY, t.ink), center).draw(fb);
        let _ =
            Text::with_text_style(self.1, Point::new(160, 132), MonoTextStyle::new(LABEL, t.muted), center).draw(fb);
    }
}

fn info(id: AppId) -> &'static AppInfo {
    APPS.iter().find(|a| a.id == id).expect("every AppId is in APPS")
}

/// Blocked while exam mode is on (the list is shown in Settings > Exam).
pub fn exam_blocked(id: AppId, sys: &System) -> bool {
    sys.exam_cfg.blocks(info(id).name)
}

/// Create the app for an id, on the session's filesystem and process list.
pub fn open(id: AppId, fs: &prisme_fs::SharedFs, procs: &SharedProcs) -> Box<dyn App> {
    let cas = prisme_cas::engine();
    let engine = cas.name();
    match id {
        AppId::Cas => Box::new(prisme_cas_app::CasApp::new(cas)),
        AppId::Calc => Box::new(prisme_calc::Calc::new()),
        AppId::Graph => Box::new(prisme_graph::Graph::new()),
        AppId::Python => Box::new(prisme_python_app::PythonApp::new(prisme_python::engine(), fs.clone())),
        AppId::Shell => Box::new(prisme_shell::Shell::with_fs(fs.clone()).with_procs(procs.clone())),
        AppId::Files => Box::new(prisme_sysapps::Files::new(fs.clone())),
        AppId::Editor => Box::new(prisme_sysapps::Editor::new(fs.clone())),
        AppId::Settings => Box::new(prisme_sysapps::Settings::new(&engine, prisme_ui::build::this())),
        AppId::About => Box::new(prisme_sysapps::About::new(&engine)),
    }
}

/// The whole UI: home screen, the open app, the status panel, global keys.
pub struct Host {
    pub sys: System,
    pub home: Launcher,
    app: Option<Box<dyn App>>,
    panel: Option<Panel>,
    /// Shift was pressed and not yet used: Shift+Home opens the status panel.
    shift: bool,
    pressed_softkey: Option<usize>,
    /// The session's filesystem, shared by Shell and Files.
    fs: prisme_fs::SharedFs,
    /// The Toolbox menu, when open over an app.
    toolbox: Option<Toolbox>,
    /// Which app is on screen (`None` for test and placeholder apps, which are not kept) and
    /// its pid.
    fg: (Option<AppId>, u32),
    /// Apps left but kept with their data, until killed (`kill` in the Shell).
    background: Vec<Kept>,
    next_pid: u32,
    /// Exam mode as of the last event, to notice it starting and ending.
    was_exam: bool,
    /// Published for `ps`; `kill` requests come back through it.
    procs: SharedProcs,
}

struct Kept {
    id: AppId,
    pid: u32,
    app: Box<dyn App>,
}

/// What the host wants from the platform after an event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HostAction {
    None,
    Redraw,
    Suspend,
}

impl Host {
    pub fn new(sys: System) -> Self {
        let mut h = Self {
            sys,
            home: Launcher::new(),
            app: None,
            panel: None,
            shift: false,
            pressed_softkey: None,
            fs: prisme_fs::shared(),
            toolbox: None,
            fg: (None, 0),
            background: Vec::new(),
            next_pid: LAUNCHER_PID + 1,
            was_exam: false,
            procs: prisme_ui::procs::shared(),
        };
        h.sync();
        h
    }

    fn pid(&mut self) -> u32 {
        let p = self.next_pid;
        self.next_pid += 1;
        p
    }

    /// Back to the home screen. A real app stays in the background with its data.
    fn leave(&mut self) {
        if let (Some(app), (Some(id), pid)) = (self.app.take(), self.fg) {
            self.background.push(Kept { id, pid, app });
        }
        self.fg = (None, 0);
        self.toolbox = None;
    }

    /// Exam mode starting or ending: the time limit, and what happens to your files.
    fn exam_transitions(&mut self) {
        if self.sys.exam && self.sys.exam_left() == Some(0) {
            self.sys.exam = false; // time is up
        }
        if self.sys.exam == self.was_exam {
            return;
        }
        self.was_exam = self.sys.exam;
        let data = self.sys.exam_cfg.data;
        let mut fs = self.fs.borrow_mut();
        let fs: &mut dyn prisme_fs::Fs = &mut *fs;
        if self.sys.exam {
            self.sys.exam_since = self.sys.clock.map(|c| prisme_ui::system::minutes(&c));
            match data {
                ExamData::Keep => {}
                ExamData::Hide => {
                    let _ = fs.mkdir("/var");
                    let _ = fs.remove(EXAM_STORE, true);
                    let _ = prisme_fs::move_tree(fs, HOME, EXAM_STORE);
                }
                ExamData::Erase => {
                    let _ = fs.remove(HOME, true);
                }
            }
            if data != ExamData::Keep {
                let _ = fs.mkdir(HOME);
                let _ = fs.mkdir(&format!("{HOME}/programs"));
                // Apps kept from before may hold the old data.
                self.background.clear();
            }
        } else {
            self.sys.exam_since = None;
            if data == ExamData::Hide && fs.exists(EXAM_STORE) {
                // Your files come back; what was made during the exam goes to ~/exam.
                let _ = fs.remove("/var/exam-work", true);
                let _ = prisme_fs::move_tree(fs, HOME, "/var/exam-work");
                let _ = prisme_fs::move_tree(fs, EXAM_STORE, HOME);
                let _ = fs.remove(&format!("{HOME}/exam"), true);
                let _ = prisme_fs::move_tree(fs, "/var/exam-work", &format!("{HOME}/exam"));
            }
        }
    }

    /// Called by the run loop as time passes: ends exam mode at its time limit.
    /// Returns true when the screen must be redrawn.
    pub fn tick(&mut self) -> bool {
        let before = self.sys.exam;
        self.sync();
        before != self.sys.exam
    }

    /// Carry out `kill` requests, drop what exam mode blocks, publish the process list.
    fn sync(&mut self) {
        self.exam_transitions();
        let kill = core::mem::take(&mut self.procs.borrow_mut().kill);
        self.background.retain(|k| !kill.contains(&k.pid));
        if self.app.is_some() && kill.contains(&self.fg.1) {
            self.app = None;
            self.fg = (None, 0);
            self.toolbox = None;
        }
        if self.sys.exam {
            // Blocked apps lose their state: nothing from before the exam stays reachable.
            let sys = self.sys;
            self.background.retain(|k| !exam_blocked(k.id, &sys));
        }
        let mut list = alloc::vec![Proc { pid: LAUNCHER_PID, name: "launcher".into(), foreground: self.app.is_none() }];
        if let Some(app) = &self.app {
            list.push(Proc { pid: self.fg.1, name: app.name().to_lowercase(), foreground: true });
        }
        for k in &self.background {
            list.push(Proc { pid: k.pid, name: k.app.name().to_lowercase(), foreground: false });
        }
        list.sort_by_key(|p| p.pid);
        self.procs.borrow_mut().list = list;
    }

    /// The session's filesystem (tests; the Shell and Files see the same one).
    pub fn fs(&self) -> prisme_fs::SharedFs {
        self.fs.clone()
    }

    /// Apps kept in the background, for tests.
    pub fn kept(&self) -> usize {
        self.background.len()
    }

    /// Name of the open app, `None` on the home screen.
    pub fn app_name(&self) -> Option<&str> {
        self.app.as_ref().map(|a| a.name())
    }

    pub fn panel_open(&self) -> bool {
        self.panel.is_some()
    }

    pub fn toolbox_open(&self) -> bool {
        self.toolbox.is_some()
    }

    /// Open an app: the kept one if it ran before (with its data), else a new one.
    pub fn open(&mut self, id: AppId) {
        self.leave();
        if self.sys.exam && exam_blocked(id, &self.sys) {
            self.app = Some(Box::new(Placeholder(info(id), "not available in exam mode")));
            let pid = self.pid();
            self.fg = (None, pid);
        } else if let Some(i) = self.background.iter().position(|k| k.id == id) {
            let k = self.background.remove(i);
            self.app = Some(k.app);
            self.fg = (Some(id), k.pid);
        } else {
            self.app = Some(open(id, &self.fs, &self.procs));
            let pid = self.pid();
            self.fg = (Some(id), pid);
        }
        self.sync();
    }

    /// Open a given app instance (tests, and apps built with other engines). Not kept on leaving.
    pub fn open_app(&mut self, app: Box<dyn App>) {
        self.leave();
        self.app = Some(app);
        let pid = self.pid();
        self.fg = (None, pid);
        self.sync();
    }

    pub fn draw(&self, fb: &mut Framebuffer) {
        match &self.app {
            None => self.home.draw(fb, &self.sys),
            Some(app) => {
                app.draw(fb, &self.sys);
                topbar::draw(fb, &self.sys);
                softkeys::draw(fb, &self.sys.theme, &app.softkeys(&self.sys), self.pressed_softkey);
            }
        }
        if let Some(tb) = &self.toolbox {
            tb.draw(fb, &self.sys);
        }
        if let Some(p) = &self.panel {
            p.draw(fb, &self.sys);
        }
    }

    fn app_action(&mut self, a: AppAction) -> HostAction {
        match a {
            AppAction::None => HostAction::None,
            AppAction::Redraw => HostAction::Redraw,
            AppAction::Exit => {
                self.leave();
                HostAction::Redraw
            }
        }
    }

    pub fn handle(&mut self, ev: Event) -> HostAction {
        let a = self.handle_event(ev);
        let before = self.app.is_some();
        self.sync();
        if before && self.app.is_none() {
            return HostAction::Redraw; // the app on screen was killed
        }
        a
    }

    fn handle_event(&mut self, ev: Event) -> HostAction {
        // Global keys first.
        if let Event::Key { key, pressed: true } = ev {
            match key {
                Key::On => return HostAction::Suspend,
                Key::Home if self.shift => {
                    self.shift = false;
                    // The app saw Shift too; a second Shift cancels its pending shift.
                    if let Some(app) = &mut self.app {
                        app.handle(Event::Key { key: Key::Shift, pressed: true }, &mut self.sys);
                    }
                    self.panel = Some(Panel::new());
                    return HostAction::Redraw;
                }
                Key::Apps | Key::Home if self.panel.is_none() && self.app.is_some() => {
                    self.leave();
                    self.shift = false;
                    return HostAction::Redraw;
                }
                Key::Shift => self.shift = !self.shift,
                _ => self.shift = false,
            }
        }

        if let Some(tb) = &mut self.toolbox {
            return match tb.handle(ev) {
                ToolboxAction::None => HostAction::None,
                ToolboxAction::Redraw => HostAction::Redraw,
                ToolboxAction::Close => {
                    self.toolbox = None;
                    HostAction::Redraw
                }
                ToolboxAction::Insert(text) => {
                    self.toolbox = None;
                    if let Some(app) = &mut self.app {
                        app.insert(text);
                    }
                    HostAction::Redraw
                }
            };
        }

        if let Some(p) = &mut self.panel {
            return match p.handle(ev, &mut self.sys) {
                PanelAction::None => HostAction::None,
                PanelAction::Redraw => HostAction::Redraw,
                PanelAction::Close => {
                    self.panel = None;
                    HostAction::Redraw
                }
            };
        }

        if let Event::Touch { x, y, phase } = ev {
            // Top bar: switch modes, or open the status panel.
            if let Some(hit) = topbar::hit(&self.sys, x, y) {
                if phase != TouchPhase::Up {
                    return HostAction::None;
                }
                match hit {
                    TopBarHit::Angle => self.sys.angle = self.sys.angle.toggled(),
                    TopBarHit::Cas => self.sys.cas = self.sys.cas.toggled(),
                    TopBarHit::Status => self.panel = Some(Panel::new()),
                }
                return HostAction::Redraw;
            }
            // Soft keys, highlighted while pressed.
            if let Some(app) = &mut self.app {
                if let Some(i) = softkeys::hit(x, y) {
                    return match phase {
                        TouchPhase::Down | TouchPhase::Move => {
                            let was = self.pressed_softkey.replace(i);
                            if was == Some(i) {
                                HostAction::None
                            } else {
                                HostAction::Redraw
                            }
                        }
                        TouchPhase::Up => {
                            self.pressed_softkey = None;
                            let a = app.softkey(i, &mut self.sys);
                            match self.app_action(a) {
                                HostAction::None => HostAction::Redraw,
                                other => other,
                            }
                        }
                    };
                }
                if self.pressed_softkey.take().is_some() && phase == TouchPhase::Up {
                    return HostAction::Redraw;
                }
            }
        }

        match &mut self.app {
            Some(app) => {
                let a = app.handle(ev, &mut self.sys);
                // The Toolbox key: the app had no use for it (with Alpha on it types B), so
                // open the Toolbox if the app has a text entry to insert into.
                if a == AppAction::None {
                    if let Event::Key { key: Key::Toolbox, pressed: true } = ev {
                        if app.insert("").is_some() {
                            self.toolbox = Some(match app.name() {
                                "Python" => Toolbox::python(),
                                name => Toolbox::new(name == "CAS"),
                            });
                            return HostAction::Redraw;
                        }
                    }
                }
                self.app_action(a)
            }
            None => match self.home.handle(ev) {
                Action::None => HostAction::None,
                Action::Redraw => HostAction::Redraw,
                Action::Launch(id) => {
                    self.open(id);
                    HostAction::Redraw
                }
                Action::Suspend => HostAction::Suspend,
            },
        }
    }
}

/// The main loop. Returns when the platform closes.
pub fn run<P: Platform>(p: &mut P, theme: Theme) {
    let mut host = Host::new(System { theme, ..System::default() });
    let mut dirty = true;
    let mut shown_minute = None;
    let mut backlight = None;
    while p.is_open() {
        // Brightness setting -> backlight, whenever it changes.
        let want = host.sys.backlight();
        if backlight != Some(want) {
            p.set_backlight(want);
            backlight = Some(want);
        }
        host.sys.clock = p.clock();
        host.sys.battery = p.battery();
        if host.tick() {
            dirty = true;
        }
        // Redraw when the minute changes so the clock stays right.
        let minute = host.sys.clock.map(|c| (c.hour, c.minute));
        if minute != shown_minute {
            dirty = true;
        }
        if dirty {
            host.draw(p.framebuffer());
            p.present();
            shown_minute = minute;
            dirty = false;
        }
        // Wake up at least every second to keep the clock current.
        let Some(ev) = p.next_event(Some(1000)) else { continue };
        match host.handle(ev) {
            HostAction::None => {}
            HostAction::Redraw => dirty = true,
            HostAction::Suspend => {
                p.set_backlight(0);
                p.suspend();
                p.set_backlight(host.sys.backlight());
                dirty = true;
            }
        }
    }
}
