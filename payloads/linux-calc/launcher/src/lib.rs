//! Pr1sme home screen and app host — "paper" design.
//!
//! Home: thin top bar, a hairline grid of square app cells (5 × 3, 64 px), and a line describing
//! the selection. Light theme by default, dark available.
//!
//! The launcher hosts apps the HP Prime way: the **top bar** stays on every screen (tap RAD/DEG or
//! EXACT/APPROX to switch them, tap the time or battery for the status panel), apps get a
//! **soft-key menu** of six touch buttons at the bottom, and global keys work everywhere:
//! **On** turns the screen off (a key wakes it), **Shift+On** is Off, as on HP OS: at once, a
//! suspend to RAM that keeps everything (apps, files, exam mode; the On key wakes it), **Apps**
//! or **Home** go back to the home screen,
//! **Shift+Home** opens the status panel (date, time, battery; angle, CAS mode, entry, theme).
//!
//! The soft keys are touch buttons, as on HP OS; **Shift+Menu** reaches them from the keyboard
//! on every screen (an app, the Toolbox, a form, a full-screen plot, a running script): the
//! labels get numbers, then **1–6** (or ←→ and Enter) presses one and Esc cancels.
//!
//! The clipboard ([`prisme_ui::clipboard`]): **Shift+Help** cuts, **Shift+View** copies,
//! **Shift+Menu** pastes in the app's text entry ([`App::clip`]); Shift+Menu arms the soft
//! keys only when there is nothing to paste or nowhere to paste it. A PC keyboard's Ctrl+1..6
//! ([`Event::Softkey`]) press a soft key either way. Exam mode empties the clipboard as it
//! starts and as it ends.
//!
//! Keyboard-first: arrows move, Enter opens the selected one, and the cells are numbered as the
//! Toolbox numbers its lines ([`prisme_ui::menu`]): **1–9, 0, then A–E**; the key with that
//! label opens the app (A–E are the Vars, Toolbox, Template, x t θ n and a b/c keys, no Alpha
//! needed). Alpha + letter selects the first app whose name starts with that letter.

#![no_std]

extern crate alloc;

use alloc::boxed::Box;
use alloc::format;
use alloc::vec::Vec;

use embedded_graphics::mono_font::MonoTextStyle;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::{Line, PrimitiveStyle, Rectangle};
use embedded_graphics::text::{Alignment, Baseline, TextStyleBuilder};
use prisme_hal::{BootSource, Event, Framebuffer, Key, Platform, TouchPhase, HEIGHT, WIDTH};
use prisme_ui::font::{BODY, LABEL};
use prisme_ui::held::{self, Held, Mods};
use prisme_ui::input::Alpha;
use prisme_ui::panel::{Panel, PanelAction};
use prisme_ui::procs::{Proc, SharedProcs, LAUNCHER_PID};
use prisme_ui::system::ExamData;
pub use prisme_ui::system::{
    off_question, OFF_QUESTION_NAND, OFF_QUESTION_NAND_KEPT, OFF_QUESTION_RAM, OFF_QUESTION_UNKNOWN,
};

pub mod exam_files;
pub use exam_files::{EXAM_STORE, EXAM_STORES, EXAM_TRASH, HOME};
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
    Program,
    Shell,
    Editor,
    Files,
    Settings,
    About,
    Matrix,
    Solve,
    Stats,
    Sheet,
    /// A custom app installed in `/home/user/apps` ([`prisme_external`]): its folder's
    /// [`prisme_external::id_of`].
    Custom(u32),
}

struct AppInfo {
    id: AppId,
    name: &'static str,
    about: &'static str,
    icon: icons::Bitmap,
}

const APPS: [AppInfo; 14] = [
    AppInfo { id: AppId::Cas, name: "CAS", about: "symbolic algebra", icon: icons::CAS },
    AppInfo { id: AppId::Calc, name: "Calc", about: "textbook, algebraic or RPN", icon: icons::CALC },
    AppInfo { id: AppId::Graph, name: "Graph", about: "functions and plots", icon: icons::GRAPH },
    AppInfo { id: AppId::Python, name: "Python", about: "scripts and REPL", icon: icons::PYTHON },
    AppInfo { id: AppId::Shell, name: "Shell", about: "files and system", icon: icons::SHELL },
    AppInfo { id: AppId::Editor, name: "Editor", about: "code and notes", icon: icons::EDITOR },
    AppInfo { id: AppId::Files, name: "Files", about: "programs and data", icon: icons::FILES },
    AppInfo { id: AppId::Settings, name: "Settings", about: "modes, theme, power", icon: icons::SETTINGS },
    AppInfo { id: AppId::About, name: "About", about: "Pr1sme, versions", icon: icons::ABOUT },
    AppInfo { id: AppId::Program, name: "Program", about: "write and run programs", icon: icons::PROGRAM },
    AppInfo { id: AppId::Matrix, name: "Matrices", about: "matrices M0-M9, lists L0-L9", icon: icons::MATRIX },
    AppInfo { id: AppId::Solve, name: "Solve", about: "equations and linear systems", icon: icons::SOLVE },
    AppInfo { id: AppId::Stats, name: "Stats", about: "1Var and 2Var statistics", icon: icons::STATS },
    AppInfo { id: AppId::Sheet, name: "Sheet", about: "spreadsheet and charts", icon: icons::SHEET },
];

// Layout. The grid fills the width exactly: 5 × 64 = 320.
const CELL: i32 = 64;
const COLS: usize = 5;
const GRID_ROWS: i32 = 3;
/// Cells on the home screen: the built-in apps, then the custom apps that fit.
const CELLS: usize = COLS * GRID_ROWS as usize;
const GRID_TOP: i32 = BAR_H;
const GRID_BOTTOM: i32 = GRID_TOP + GRID_ROWS * CELL;

/// What the caller should do after an event on the home screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    None,
    Redraw,
    Launch(AppId),
    /// Back to its first-use state: the host drops what the app kept (HP OS: Reset).
    Reset(AppId),
    /// The On key: the screen off.
    ScreenOff,
}

/// Order of the Application Library (HP OS: Sort).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Sort {
    /// The built-in order; digits 1-9 and 0 always open the same app.
    #[default]
    Fixed,
    Alphabetical,
    /// Most recently used first.
    Recent,
}

impl Sort {
    fn next(self) -> Self {
        match self {
            Sort::Fixed => Sort::Alphabetical,
            Sort::Alphabetical => Sort::Recent,
            Sort::Recent => Sort::Fixed,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Sort::Fixed => "fixed order",
            Sort::Alphabetical => "A to Z",
            Sort::Recent => "recent first",
        }
    }
}

/// The Application Library: the home screen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Launcher {
    /// Position in [`Self::order`].
    selected: usize,
    /// Alpha was pressed: the next key is a letter and selects the app starting with it.
    alpha: bool,
    /// The cell labels' keys, as the Toolbox picks its lines.
    keys: prisme_ui::menu::MenuKeys,
    sort: Sort,
    /// Apps by last use, most recent first.
    recent: Vec<AppId>,
    /// Reset asked, waiting for OK.
    asking_reset: bool,
    /// Custom apps installed (by folder name), after the built-in ones; none during an exam.
    custom: Vec<prisme_external::Installed>,
}

impl Default for Launcher {
    fn default() -> Self {
        Self {
            selected: 0,
            alpha: false,
            keys: Default::default(),
            sort: Sort::Fixed,
            recent: Vec::new(),
            asking_reset: false,
            custom: Vec::new(),
        }
    }
}

impl Launcher {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn selected(&self) -> AppId {
        self.id_at(self.order()[self.selected])
    }

    /// How many apps are on the home screen: the built-in ones and the custom ones that fit.
    pub fn count(&self) -> usize {
        (APPS.len() + self.custom.len()).min(CELLS)
    }

    /// The custom apps listed (installed and not hidden by an exam).
    pub fn custom(&self) -> &[prisme_external::Installed] {
        &self.custom
    }

    /// The custom apps found in `/home/user/apps` (none during an exam: they are hidden with
    /// the home folder). Keeps the selection on the same app when it can.
    pub fn set_custom(&mut self, list: Vec<prisme_external::Installed>) {
        if list == self.custom {
            return;
        }
        let was = self.selected();
        self.custom = list;
        let order = self.order();
        self.selected = order.iter().position(|&j| self.id_at(j) == was).unwrap_or(0);
    }

    /// The app at index `j` (built-in apps first, then the custom ones).
    fn id_at(&self, j: usize) -> AppId {
        match APPS.get(j) {
            Some(a) => a.id,
            None => AppId::Custom(self.custom[j - APPS.len()].id()),
        }
    }

    fn name_at(&self, j: usize) -> &str {
        match APPS.get(j) {
            Some(a) => a.name,
            None => &self.custom[j - APPS.len()].manifest.name,
        }
    }

    fn about_at(&self, j: usize) -> &str {
        match APPS.get(j) {
            Some(a) => a.about,
            None => &self.custom[j - APPS.len()].manifest.about,
        }
    }

    /// The custom app with launcher id `id`, if it is listed.
    pub fn custom_app(&self, id: u32) -> Option<&prisme_external::Installed> {
        self.custom.iter().find(|c| c.id() == id)
    }

    pub fn sort(&self) -> Sort {
        self.sort
    }

    /// Indexes into `APPS`, in display order.
    fn order(&self) -> Vec<usize> {
        let mut o: Vec<usize> = (0..self.count()).collect();
        match self.sort {
            Sort::Fixed => {}
            Sort::Alphabetical => o.sort_by(|&i, &j| self.name_at(i).cmp(self.name_at(j))),
            Sort::Recent => {
                o.sort_by_key(|&i| self.recent.iter().position(|r| *r == self.id_at(i)).unwrap_or(usize::MAX))
            }
        }
        o
    }

    /// The host opened `id`: remember it for the recent order.
    pub fn used(&mut self, id: AppId) {
        self.recent.retain(|r| *r != id);
        self.recent.insert(0, id);
    }

    fn launch(&mut self, pos: usize) -> Action {
        self.selected = pos;
        Action::Launch(self.selected())
    }

    pub fn softkeys(&self) -> [&'static str; 6] {
        if self.asking_reset {
            ["", "", "", "", "cancel", "OK"]
        } else {
            ["Reset", "Sort", "", "", "", "Start"]
        }
    }

    fn softkey(&mut self, i: usize) -> Action {
        match (self.asking_reset, i) {
            (true, 4) => self.asking_reset = false,
            (true, 5) => {
                self.asking_reset = false;
                return Action::Reset(self.selected());
            }
            (false, 0) => self.asking_reset = true,
            (false, 1) => {
                let id = self.selected();
                self.sort = self.sort.next();
                self.selected = self.order().iter().position(|&j| self.id_at(j) == id).unwrap_or(0);
            }
            (false, 5) => return self.launch(self.selected),
            _ => return Action::None,
        }
        Action::Redraw
    }

    /// Top-left corner of cell `i`.
    fn cell(i: usize) -> Point {
        Point::new((i % COLS) as i32 * CELL, GRID_TOP + (i / COLS) as i32 * CELL)
    }

    /// Which app cell is at (x, y), if any.
    pub fn hit(&self, x: u16, y: u16) -> Option<usize> {
        let (x, y) = (x as i32, y as i32);
        if !(GRID_TOP..GRID_BOTTOM).contains(&y) || x >= WIDTH as i32 {
            return None;
        }
        let i = ((y - GRID_TOP) / CELL) as usize * COLS + (x / CELL) as usize;
        // Position in display order.
        (i < self.count()).then_some(i)
    }

    pub fn handle(&mut self, ev: Event) -> Action {
        match ev {
            Event::Key { key, pressed: true } if self.asking_reset => match key {
                Key::Enter => self.softkey(5),
                Key::Esc => self.softkey(4),
                _ => Action::None,
            },
            Event::Key { key, pressed: true } => self.key(key),
            Event::Touch { x, y, phase: TouchPhase::Up } => {
                if let Some(i) = softkeys::hit(x, y) {
                    return self.softkey(i);
                }
                match self.hit(x, y) {
                    Some(i) if !self.asking_reset => self.launch(i),
                    _ => Action::None,
                }
            }
            _ => Action::None,
        }
    }

    fn key(&mut self, key: Key) -> Action {
        let n = self.count();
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
            return match self.order().iter().position(|&j| self.name_at(j).starts_with(c)) {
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
            Key::Enter => return self.launch(i),
            Key::On => return Action::ScreenOff,
            // 1-9, 0, then the letters A-E, as the Toolbox numbers its lines.
            k => {
                return match self.keys.key(k) {
                    prisme_ui::menu::MenuKey::Pick(p) if p < n => self.launch(p),
                    _ => Action::None,
                };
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
        topbar::draw(fb, sys, "Application Library");
        let order = self.order();

        let _center = TextStyleBuilder::new().alignment(Alignment::Center).baseline(Baseline::Top).build();
        for (i, &j) in order.iter().enumerate() {
            let at = Self::cell(i);
            let on = i == self.selected;
            let blocked = sys.exam && exam_blocked(self.id_at(j), sys);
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
            // The key that opens it: 1-9, 0, then A-E, as the Toolbox numbers its lines.
            if let Some(c) = prisme_ui::menu::label(i) {
                prisme_ui::text(fb, &format!("{c}"), at + Point::new(5, 3), MonoTextStyle::new(LABEL, muted));
            }
            let icon_at = at + Point::new((CELL - 12) / 2, 19);
            match APPS.get(j) {
                Some(app) => icons::draw(fb, app.icon, icon_at, ink, t.accent),
                None => {
                    prisme_external::draw_icon(fb, &self.custom[j - APPS.len()].manifest.icon, icon_at, ink, t.accent)
                }
            }
            let name = MonoTextStyle::new(BODY, ink);
            let label = self.name_at(j);
            let nx = CELL / 2 - prisme_ui::text_width(label, name) / 2;
            prisme_ui::text(fb, label, at + Point::new(nx, 38), name);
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

        // Bottom line: what the selection is, and the keys that open apps.
        let j = order[self.selected];
        let y = GRID_BOTTOM + 6;
        let hint = if self.asking_reset {
            format!("Reset {}? Its data is lost.", self.name_at(j))
        } else {
            let keys = match order.len().checked_sub(1).and_then(prisme_ui::menu::label) {
                Some(c) if order.len() > 10 => format!("1-9 0 A-{c}"),
                _ => "1-9 0".into(),
            };
            format!("{}, {keys}", self.sort.name())
        };
        let ink = if self.asking_reset { t.accent } else { t.muted };
        let st = MonoTextStyle::new(LABEL, ink);
        let hint_x = WIDTH as i32 - 6 - prisme_ui::text_width(&hint, st);
        prisme_ui::text(fb, &hint, Point::new(hint_x, y), st);
        let x = prisme_ui::text(fb, self.name_at(j), Point::new(6, y), MonoTextStyle::new(BODY, t.ink));
        if !self.asking_reset {
            // The description, cut short where the hint begins (a custom app's can be long).
            let about = MonoTextStyle::new(LABEL, t.muted);
            let room = hint_x - 8 - (x + 6);
            let mut s = alloc::string::String::from(self.about_at(j));
            if prisme_ui::text_width(&s, about) > room {
                while !s.is_empty() && prisme_ui::text_width(&s, about) + prisme_ui::text_width("..", about) > room {
                    s.pop();
                }
                s.push_str("..");
            }
            prisme_ui::text(fb, &s, Point::new(x + 6, y), about);
        }
        softkeys::draw(fb, &t, &self.softkeys(), None);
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
        icons::draw(fb, self.0.icon, Point::new(154, 92), t.ink, t.accent);
        for (s, st, y) in
            [(self.0.name, MonoTextStyle::new(BODY, t.ink), 112), (self.1, MonoTextStyle::new(LABEL, t.muted), 130)]
        {
            prisme_ui::text(fb, s, Point::new(160 - prisme_ui::text_width(s, st) / 2, y), st);
        }
    }
}

fn info(id: AppId) -> &'static AppInfo {
    APPS.iter().find(|a| a.id == id).expect("every AppId is in APPS")
}

/// Blocked while exam mode is on (the list is shown in Settings > Exam).
pub fn exam_blocked(id: AppId, sys: &System) -> bool {
    // Custom apps: never (their files are hidden or erased with the home folder anyway).
    if let AppId::Custom(_) = id {
        return true;
    }
    // Programs are Python: they are blocked with it.
    sys.exam_cfg.blocks(if id == AppId::Program { "Python" } else { info(id).name })
}

/// The functions of the programs in the Program app, run by a Python of their own. `cas`
/// answers `prisme.cas` in them (the CAS app lends its own instead).
fn programs(fs: &prisme_fs::SharedFs, cas: Option<Box<dyn prisme_cas::Cas>>) -> prisme_python::Programs {
    let p = prisme_python::Programs::new(prisme_python::engine(), fs.clone());
    match cas {
        Some(c) => p.with_cas(c),
        None => p,
    }
}

/// The built-in shell (the simulator, tests, and exams that allow the Shell).
fn builtin_shell(fs: &prisme_fs::SharedFs, procs: &SharedProcs) -> prisme_shell::Shell {
    prisme_shell::Shell::with_fs(fs.clone()).with_procs(procs.clone())
}

/// What the browser simulator shows in place of the apps it cannot run.
pub const IN_BROWSER: &str = "not available in the browser yet";

/// Create the app for an id, on the session's filesystem and process list. The Shell is the
/// built-in one here; [`Host::open`] makes it a real shell where the platform has one.
pub fn open(id: AppId, fs: &prisme_fs::SharedFs, procs: &SharedProcs) -> Box<dyn App> {
    let cas = prisme_cas::engine();
    let engine = cas.name();
    // The browser simulator has neither Giac (C++) nor an interpreter to start
    // (tools/websim/README.md).
    if cfg!(target_arch = "wasm32") && matches!(id, AppId::Cas | AppId::Python) {
        return Box::new(Placeholder(info(id), IN_BROWSER));
    }
    match id {
        // Calc and the CAS call the programs' functions by name.
        AppId::Cas => Box::new(prisme_cas_app::CasApp::new(cas).with_programs(programs(fs, None))),
        AppId::Calc => Box::new(prisme_calc::Calc::new().with_programs(programs(fs, Some(cas)))),
        AppId::Graph => Box::new(prisme_graph::Graph::new()),
        AppId::Python => Box::new(prisme_python_app::PythonApp::new(prisme_python::engine(), fs.clone()).with_cas(cas)),
        AppId::Program => {
            let runner = prisme_python_app::PythonApp::new(prisme_python::engine(), fs.clone()).with_cas(cas);
            Box::new(prisme_program::Program::new(fs.clone(), runner))
        }
        AppId::Shell => Box::new(builtin_shell(fs, procs).with_python(prisme_python::engine(), cas)),
        AppId::Files => Box::new(prisme_sysapps::Files::new(fs.clone())),
        AppId::Editor => Box::new(prisme_sysapps::Editor::new(fs.clone())),
        AppId::Settings => Box::new(prisme_sysapps::Settings::new(&engine, prisme_ui::build::this())),
        AppId::About => Box::new(prisme_sysapps::About::new(&engine)),
        AppId::Matrix => Box::new(prisme_matrix::Matrices::new()),
        AppId::Solve => Box::new(prisme_solve::Solve::new()),
        AppId::Stats => Box::new(prisme_stats::Stats::new(fs.clone())),
        AppId::Sheet => Box::new(prisme_sheet::SheetApp::new(fs.clone())),
        // Opened by the host, which has the list of custom apps ([`Host::open`]).
        AppId::Custom(_) => Box::new(Placeholder(info(AppId::About), "custom apps open from the home screen")),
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
    /// Shift+Menu armed the soft keys for the keyboard: the one Enter presses.
    armed: Option<usize>,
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
    /// When the custom apps were last looked for ([`System::millis`]), while on the home
    /// screen; `None`: look on the next event.
    custom_at: Option<u64>,
    /// The Home variables from before an exam that hides them.
    hidden_vars: Option<[Option<f64>; 26]>,
    /// The matrices and lists from before an exam that hides them (with the Home variables).
    hidden_data: Option<HiddenData>,
    /// Published for `ps`; `kill` requests come back through it.
    procs: SharedProcs,
    /// Lines for the device's log, taken by the run loop ([`Host::take_log`]).
    log: Vec<alloc::string::String>,
    /// An app asked to restart (into HP OS or into USB loading mode) and the host agreed
    /// ([`Host::restart_requested`], [`Host::restart`]).
    restart: Option<Ended>,
    /// The platform can start a real shell: the Shell app is then a terminal, outside exams.
    terminal: Option<prisme_hal::PtySpawn>,
    /// Custom app folders already logged as not valid (each is logged once).
    bad_apps: Vec<alloc::string::String>,
    /// Shift and Alpha held down: every key gets them ([`prisme_ui::held`]).
    held: Held,
    /// The app the hold in progress is for (its pid).
    held_pid: u32,
}

/// The matrices M0..M9 and lists L0..L9 set aside by an exam.
type HiddenData = ([prisme_ui::data::Matrix; prisme_ui::data::COUNT], [Vec<f64>; prisme_ui::data::COUNT]);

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
    /// The On key: the screen off until a key ([`Platform::screen_off`]).
    ScreenOff,
    /// Off (Shift+On): suspend to RAM, everything kept ([`Platform::suspend`]).
    Suspend,
    /// Close Pr1sme and start it again (the calculator stays on): the run loop returns
    /// [`Ended::RestartPr1sme`].
    RestartPr1sme,
    /// Close Pr1sme and restart the calculator into HP OS: the run loop returns
    /// [`Ended::RestartToHpOs`].
    RestartToHpOs,
    /// Close Pr1sme and restart the chip into the boot ROM's USB loading mode: the run loop
    /// returns [`Ended::RestartToUsbLoading`].
    RestartToUsbLoading,
    /// Turn the calculator off for real (Settings > System > Power off, confirmed there):
    /// [`Platform::power_off`]; if the machine is still on afterwards, Off (suspend) instead.
    PowerOff,
}

/// Why the main loop ([`run`], [`run_with_fs`], [`run_logged`]) returned.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ended {
    /// The platform closed (SIGTERM, the simulator's window).
    Closed,
    /// The user chose Settings > System > Restart Pr1sme and confirmed. The device program syncs
    /// the files and exits with its own code, and the session script starts it again at once;
    /// the simulator starts the launcher again in-process. Nothing reboots.
    RestartPr1sme,
    /// The user chose Settings > System > Restart to HP OS and confirmed. The caller restarts
    /// the calculator (the device program exits with its restart code, the session script
    /// reboots); the launcher itself never reboots anything.
    RestartToHpOs,
    /// The user chose Settings > System > USB loading mode and confirmed. The device program
    /// exits with its own code, and the session script runs `reboot -s`: the chip restarts into
    /// the boot ROM's Serial Download mode (USB `15a2:0080`), ready for the next RAM boot.
    RestartToUsbLoading,
}

impl Host {
    /// A host on a fresh in-memory filesystem (simulator, tests).
    pub fn new(sys: System) -> Self {
        Self::with_fs(sys, prisme_fs::shared())
    }

    /// A host whose apps share `fs` (the device passes its on-disk filesystem).
    pub fn with_fs(sys: System, fs: prisme_fs::SharedFs) -> Self {
        let mut h = Self {
            sys,
            home: Launcher::new(),
            app: None,
            panel: None,
            shift: false,
            pressed_softkey: None,
            armed: None,
            fs,
            toolbox: None,
            fg: (None, 0),
            background: Vec::new(),
            next_pid: LAUNCHER_PID + 1,
            was_exam: false,
            custom_at: None,
            hidden_vars: None,
            hidden_data: None,
            procs: prisme_ui::procs::shared(),
            log: Vec::new(),
            restart: None,
            terminal: None,
            bad_apps: Vec::new(),
            held: Held::new(),
            held_pid: 0,
        };
        if !h.sys.exam {
            // A restart ends exam mode (ADR-0016): files an exam kept aside come back.
            let note = exam_files::recover(&mut *h.fs.borrow_mut());
            h.note(note);
        }
        // The Offs measured before this start (Settings > Power's Off drain).
        if let Ok(text) = h.fs.borrow().read(prisme_ui::power::FILE) {
            h.sys.power.load(&text);
        }
        h.sync();
        h
    }

    /// A power reading from the platform ([`prisme_ui::power`]), at [`System::millis`]; the
    /// Offs are saved when one was added. True: redraw (the top bar's high-power mark came or
    /// went).
    pub fn power_reading(&mut self, r: prisme_hal::PowerReadout) -> bool {
        let was = self.sys.power.warning().is_some();
        self.sys.power.sample(r, self.sys.millis.unwrap_or(0));
        self.save_power();
        was != self.sys.power.warning().is_some()
    }

    /// Save the Offs and the power setting ([`prisme_ui::power::FILE`]) when they changed.
    pub fn save_power(&mut self) {
        if !self.sys.power.unsaved {
            return;
        }
        self.sys.power.unsaved = false;
        let text = self.sys.power.save();
        let mut fs = self.fs.borrow_mut();
        let _ = fs.mkdir("/var");
        if let Err(e) = fs.write(prisme_ui::power::FILE, &text, false) {
            self.log.push(format!("power: cannot save {}: {e:?}", prisme_ui::power::FILE));
        }
    }

    /// Show a note about exam mode and your files in Settings, and log it.
    fn note(&mut self, note: Option<alloc::string::String>) {
        if let Some(n) = &note {
            self.log.push(format!("exam: {n}"));
        }
        self.sys.exam_note = note;
    }

    /// Let the Shell app run a real shell with `spawn` (from [`Platform::terminal`]); `None`:
    /// the built-in shell. Never used during an exam: see [`Host::open`].
    pub fn set_terminal(&mut self, spawn: Option<prisme_hal::PtySpawn>) {
        self.terminal = spawn;
    }

    /// Drop every app that must not run during an exam ([`App::exam_safe`]: the real shell),
    /// open or kept, which kills what it runs. Returns how many.
    fn drop_exam_unsafe(&mut self) -> usize {
        let before = self.background.len();
        self.background.retain(|k| k.app.exam_safe());
        let mut dropped = before - self.background.len();
        if self.app.as_ref().is_some_and(|a| !a.exam_safe()) {
            self.app = None;
            self.fg = (None, 0);
            self.toolbox = None;
            self.armed = None;
            dropped += 1;
        }
        dropped
    }

    /// The user asked to restart (Pr1sme, into HP OS or into USB loading mode) and it was allowed: the
    /// run loop stops.
    pub fn restart_requested(&self) -> bool {
        self.restart.is_some()
    }

    /// Which restart the user asked for and the host allowed, if any.
    pub fn restart(&self) -> Option<Ended> {
        self.restart
    }

    /// Log lines since the last call (exam mode and your files), for the device's log.
    pub fn take_log(&mut self) -> Vec<alloc::string::String> {
        core::mem::take(&mut self.log)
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
        self.armed = None;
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
        // The clipboard is emptied as the exam starts (nothing copied before comes into it) and
        // as it ends (nothing goes out of it).
        self.sys.clipboard.clear();
        let data = self.sys.exam_cfg.data;
        if self.sys.exam {
            // Before anything else, a real shell goes (ADR-0016): it could read what the exam is
            // about to hide, and it never runs during an exam, whatever the exam allows.
            if self.drop_exam_unsafe() > 0 {
                self.log.push("exam: the real shell was ended".into());
            }
            // Files first: if the home folder cannot be emptied, exam mode does not start.
            let done = {
                let mut fs = self.fs.borrow_mut();
                let fs: &mut dyn prisme_fs::Fs = &mut *fs;
                match data {
                    ExamData::Keep => Ok(None),
                    ExamData::Hide => exam_files::hide(fs).map(|()| None),
                    ExamData::Erase => exam_files::erase(fs),
                }
            };
            let note = match done {
                Ok(note) => note,
                Err(why) => {
                    (self.sys.exam, self.was_exam) = (false, false);
                    self.note(Some(why));
                    return;
                }
            };
            self.note(note);
            self.sys.exam_since = self.sys.clock.map(|c| prisme_ui::system::minutes(&c));
            // The Home variables are data too: they go with the files, and with Calc if blocked.
            if data != ExamData::Keep || exam_blocked(AppId::Calc, &self.sys) {
                let vars = core::mem::take(&mut self.sys.vars);
                self.hidden_vars = (data != ExamData::Erase).then_some(vars);
                // The matrices and lists likewise.
                let kept = (core::mem::take(&mut self.sys.matrices), core::mem::take(&mut self.sys.lists));
                self.hidden_data = (data != ExamData::Erase).then_some(kept);
            }
            if data != ExamData::Keep {
                // Apps kept from before may hold the old data.
                self.background.clear();
            }
        } else {
            self.sys.exam_since = None;
            if self.terminal.is_some() {
                // The built-in shell stood in during the exam: the next Shell is the real one.
                self.background.retain(|k| k.id != AppId::Shell);
            }
            if let Some(vars) = self.hidden_vars.take() {
                self.sys.vars = vars;
            }
            if let Some((matrices, lists)) = self.hidden_data.take() {
                (self.sys.matrices, self.sys.lists) = (matrices, lists);
            }
            let note = {
                let mut fs = self.fs.borrow_mut();
                let fs: &mut dyn prisme_fs::Fs = &mut *fs;
                // Your files come back; what was made during the exam goes to ~/exam.
                let restored = if data == ExamData::Hide { exam_files::restore(fs).err() } else { None };
                // And anything an earlier exam left aside.
                restored.or_else(|| exam_files::recover(fs))
            };
            self.note(note);
        }
    }

    /// Called by the run loop as time passes: ends exam mode at its time limit.
    /// Returns true when the screen must be redrawn.
    pub fn tick(&mut self) -> bool {
        let before = self.sys.exam;
        self.sync();
        let app = match &mut self.app {
            Some(app) => app.tick(&mut self.sys),
            None => AppAction::None,
        };
        let redraw = self.app_action(app) != HostAction::None;
        redraw || before != self.sys.exam
    }

    /// The app on screen is running something (a script): tick it often.
    pub fn busy(&self) -> bool {
        self.app.as_ref().is_some_and(|a| a.busy())
    }

    /// How long to wait for an event before the next [`Host::tick`] (milliseconds): see
    /// [`prisme_ui::tick_wait`] and [`App::next_tick`].
    pub fn tick_wait(&self) -> u32 {
        let next = self.app.as_ref().and_then(|a| a.next_tick(&self.sys));
        prisme_ui::tick_wait(self.busy(), next)
    }

    /// Carry out `kill` requests, drop what exam mode blocks, publish the process list.
    fn sync(&mut self) {
        let was_exam = self.was_exam;
        self.exam_transitions();
        // The custom apps: looked for on the home screen and whenever exam mode changes; none
        // during an exam (their files are hidden or erased with the home folder, and an app
        // still listed would be refused anyway).
        // On the home screen at most once a second (each look reads the apps folder and every
        // manifest, and the home screen sees two per key: its tick and the key), at once when
        // coming back to it.
        let due = match (self.custom_at, self.sys.millis) {
            (Some(at), Some(now)) => now.saturating_sub(at) >= CUSTOM_APPS_EVERY_MS,
            _ => true,
        };
        if self.app.is_some() {
            self.custom_at = None;
        }
        if (self.app.is_none() && due) || was_exam != self.was_exam {
            self.refresh_custom();
            self.custom_at = self.sys.millis;
        }
        let kill = core::mem::take(&mut self.procs.borrow_mut().kill);
        self.background.retain(|k| !kill.contains(&k.pid));
        if self.app.is_some() && kill.contains(&self.fg.1) {
            self.app = None;
            self.fg = (None, 0);
            self.toolbox = None;
        }
        if self.sys.exam {
            // Blocked apps lose their state: nothing from before the exam stays reachable.
            let sys = &self.sys;
            self.background.retain(|k| !exam_blocked(k.id, sys));
            // And never a real shell, however it got here.
            if self.drop_exam_unsafe() > 0 {
                self.log.push("exam: a real shell was ended".into());
            }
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

    /// Look for custom apps again; drop kept ones that are gone (uninstalled, or hidden by an
    /// exam).
    fn refresh_custom(&mut self) {
        let list = if self.sys.exam {
            Vec::new()
        } else {
            let (ok, bad) = prisme_external::scan(&*self.fs.borrow());
            for (folder, why) in bad {
                if !self.bad_apps.contains(&folder) {
                    self.log.push(format!("apps: {}/{folder} left out: {why}", prisme_external::APPS_DIR));
                    self.bad_apps.push(folder);
                }
            }
            ok
        };
        let listed = |id: &AppId| match id {
            AppId::Custom(c) => list.iter().any(|a| a.id() == *c),
            _ => true,
        };
        self.background.retain(|k| listed(&k.id));
        if self.fg.0.is_some_and(|id| !listed(&id)) {
            self.app = None;
            self.fg = (None, 0);
            self.toolbox = None;
        }
        self.home.set_custom(list);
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

    /// The open app's screen title ("Graph Plot"), `None` on the home screen.
    pub fn app_title(&self) -> Option<alloc::string::String> {
        self.app.as_ref().map(|a| a.title(&self.sys))
    }

    pub fn panel_open(&self) -> bool {
        self.panel.is_some()
    }

    pub fn toolbox_open(&self) -> bool {
        self.toolbox.is_some()
    }

    /// Shift+Menu armed the soft keys: the one Enter would press.
    pub fn softkeys_armed(&self) -> Option<usize> {
        self.armed
    }

    /// The soft keys on screen, whoever draws them (the Toolbox over an app, the app, the
    /// Application Library); `None` while the status panel is open.
    fn softkey_labels(&self) -> Option<[alloc::string::String; 6]> {
        let own = |k: [&str; 6]| k.map(alloc::string::String::from);
        if self.panel.is_some() {
            None
        } else if let Some(tb) = &self.toolbox {
            Some(own(tb.softkeys()))
        } else if let Some(app) = &self.app {
            Some(own(app.softkeys(&self.sys)))
        } else {
            Some(own(self.home.softkeys()))
        }
    }

    /// Shift+Menu: number the soft keys for the keyboard (the app has forgotten its Shift).
    fn arm_softkeys(&mut self) -> HostAction {
        let Some(labels) = self.softkey_labels().filter(|l| l.iter().any(|s| !s.is_empty())) else {
            return HostAction::Redraw;
        };
        // Start on the Toolbox's current tab, else on the first key there is.
        let current = self.toolbox.as_ref().map(|tb| tb.tab()).filter(|&t| !labels[t].is_empty());
        self.armed = Some(current.unwrap_or_else(|| labels.iter().position(|s| !s.is_empty()).unwrap_or(0)));
        HostAction::Redraw
    }

    /// Press soft key `i` from the keyboard, as a tap on it would.
    fn press_softkey(&mut self, i: usize) -> HostAction {
        if self.toolbox.is_none() {
            if let Some(app) = &mut self.app {
                // Directly, so a full-screen plot (soft keys hidden) gets the key, not a tap.
                let a = app.softkey(i, &mut self.sys);
                return match self.app_action(a) {
                    HostAction::None => HostAction::Redraw,
                    other => other,
                };
            }
        }
        let x = (i as i32 * softkeys::KEY_W + softkeys::KEY_W / 2) as u16;
        match self.handle_event(Event::Touch { x, y: HEIGHT as u16 - 2, phase: TouchPhase::Up }) {
            HostAction::None => HostAction::Redraw,
            other => other,
        }
    }

    /// A key while the soft keys are armed: 1–6 or ←→ Enter press one, Esc or Menu cancel.
    /// Any other key or a touch disarms them and goes on as usual (`None`).
    fn armed_event(&mut self, ev: Event) -> Option<HostAction> {
        let sel = self.armed?;
        let Event::Key { key, pressed: true } = ev else {
            if matches!(ev, Event::Touch { .. }) {
                self.armed = None;
            }
            return None;
        };
        let used = self.softkey_labels().map_or([false; 6], |l| l.map(|s| !s.is_empty()));
        let step = |d: usize| (1..=6).map(|k| (sel + k * d) % 6).find(|&j| used[j]).unwrap_or(sel);
        Some(match key {
            Key::Left => {
                self.armed = Some(step(5));
                HostAction::Redraw
            }
            Key::Right => {
                self.armed = Some(step(1));
                HostAction::Redraw
            }
            Key::Enter => {
                self.armed = None;
                self.press_softkey(sel)
            }
            Key::Esc | Key::Menu => {
                self.armed = None;
                HostAction::Redraw
            }
            k => match k.digit() {
                Some(d @ 1..=6) if used[d as usize - 1] => {
                    self.armed = None;
                    self.press_softkey(d as usize - 1)
                }
                // An empty slot: nothing to press, stay armed.
                Some(1..=6) => HostAction::None,
                _ => {
                    self.armed = None;
                    return None;
                }
            },
        })
    }

    /// Open an app: the kept one if it ran before (with its data), else a new one.
    pub fn open(&mut self, id: AppId) {
        if let AppId::Custom(c) = id {
            // Only a listed app, never during an exam (fail closed: not even a kept one).
            let Some(inst) = self.home.custom_app(c).filter(|_| !self.sys.exam).cloned() else {
                self.log.push("apps: a custom app was refused (not installed, or exam mode)".into());
                return;
            };
            self.leave();
            self.home.used(id);
            if let Some(i) = self.background.iter().position(|k| k.id == id) {
                let k = self.background.remove(i);
                self.app = Some(k.app);
                self.fg = (Some(id), k.pid);
            } else {
                self.app = Some(Box::new(prisme_external::ExternalApp::new(inst)));
                let pid = self.pid();
                self.fg = (Some(id), pid);
            }
            self.sync();
            return;
        }
        self.leave();
        self.home.used(id);
        if self.sys.exam && exam_blocked(id, &self.sys) {
            self.app = Some(Box::new(Placeholder(info(id), "not available in exam mode")));
            let pid = self.pid();
            self.fg = (None, pid);
        } else if let Some(i) = self.background.iter().position(|k| k.id == id) {
            let k = self.background.remove(i);
            self.app = Some(k.app);
            self.fg = (Some(id), k.pid);
        } else {
            let app = match (id, &self.terminal) {
                // The real shell, outside exams only (ADR-0016).
                (AppId::Shell, Some(spawn)) if !self.sys.exam => match prisme_shell::RealShell::spawn(spawn.clone()) {
                    Ok(shell) => {
                        self.log.push(format!("shell: started (pid {})", shell.pid().unwrap_or(0)));
                        Box::new(shell) as Box<dyn App>
                    }
                    Err(e) => {
                        self.log.push(format!("shell: cannot start a real shell: {e}"));
                        let why = format!("No real shell ({e}): the built-in one.");
                        let shell = builtin_shell(&self.fs, &self.procs)
                            .with_python(prisme_python::engine(), prisme_cas::engine());
                        Box::new(shell.note(&why, true))
                    }
                },
                _ => open(id, &self.fs, &self.procs),
            };
            self.app = Some(app);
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
                topbar::draw(fb, &self.sys, &app.title(&self.sys));
                if app.softkeys_shown() {
                    if let Some(help) = app.help(&self.sys) {
                        let t = self.sys.theme;
                        let y = HEIGHT as i32 - prisme_ui::SOFT_H - prisme_ui::HELP_H;
                        let strip = Rectangle::new(Point::new(0, y), Size::new(WIDTH, prisme_ui::HELP_H as u32));
                        let _ = strip.into_styled(PrimitiveStyle::with_fill(t.paper)).draw(fb);
                        let st = MonoTextStyle::new(LABEL, t.muted);
                        prisme_ui::text(fb, &help, Point::new(4, y), st);
                    }
                    softkeys::draw(fb, &self.sys.theme, &app.softkeys(&self.sys), self.pressed_softkey);
                }
            }
        }
        if let Some(tb) = &self.toolbox {
            tb.draw(fb, &self.sys);
        }
        // Armed by Shift+Menu: the soft keys numbered, shown even over a full-screen plot.
        if let (Some(sel), Some(labels)) = (self.armed, self.softkey_labels()) {
            let t = self.sys.theme;
            let y = HEIGHT as i32 - prisme_ui::SOFT_H - prisme_ui::HELP_H;
            let strip = Rectangle::new(Point::new(0, y), Size::new(WIDTH, prisme_ui::HELP_H as u32));
            let _ = strip.into_styled(PrimitiveStyle::with_fill(t.paper)).draw(fb);
            let hint = "Soft keys: 1-6, or < > and Enter. Esc: cancel";
            prisme_ui::text(fb, hint, Point::new(4, y), MonoTextStyle::new(LABEL, t.muted));
            softkeys::draw_numbered(fb, &t, &labels.each_ref().map(|s| s.as_str()), Some(sel));
        }
        if let Some(p) = &self.panel {
            p.draw(fb, &self.sys);
        }
    }

    fn app_action(&mut self, a: AppAction) -> HostAction {
        match a {
            AppAction::None => HostAction::None,
            AppAction::Redraw => HostAction::Redraw,
            AppAction::Toolbox => {
                if let Some(app) = &mut self.app {
                    self.toolbox = Some(toolbox_for(&mut **app, &self.sys));
                }
                HostAction::Redraw
            }
            AppAction::Exit => {
                self.leave();
                HostAction::Redraw
            }
            // Never during an exam either: a restart would end it, and the next start's recovery
            // would bring hidden files back.
            AppAction::RestartPr1sme if self.sys.exam => {
                self.log.push("restart of Pr1sme refused: exam mode is on".into());
                HostAction::Redraw
            }
            AppAction::RestartPr1sme => {
                self.restart = Some(Ended::RestartPr1sme);
                self.log.push("restart of Pr1sme requested".into());
                HostAction::RestartPr1sme
            }
            // Never during an exam: leaving early goes through Settings > Exam (and its
            // password), which brings hidden files back first. Settings does not offer it
            // then; this guards against any other app asking.
            AppAction::RestartToHpOs if self.sys.exam => {
                self.log.push("restart to HP OS refused: exam mode is on".into());
                HostAction::Redraw
            }
            // Started from the NAND: HP's firmware was erased to install Pr1sme, there is no HP
            // OS to restart into. Settings does not offer it then; this guards any other app.
            AppAction::RestartToHpOs if self.sys.boot == BootSource::Nand => {
                self.log.push("restart to HP OS refused: Pr1sme is installed in the NAND, HP OS is erased".into());
                HostAction::Redraw
            }
            AppAction::RestartToHpOs => {
                self.restart = Some(Ended::RestartToHpOs);
                self.log.push("restart to HP OS requested".into());
                HostAction::RestartToHpOs
            }
            // The same rule: no software restart during an exam.
            AppAction::RestartToUsbLoading if self.sys.exam => {
                self.log.push("restart into USB loading mode refused: exam mode is on".into());
                HostAction::Redraw
            }
            AppAction::RestartToUsbLoading => {
                self.restart = Some(Ended::RestartToUsbLoading);
                self.log.push("restart into USB loading mode requested".into());
                HostAction::RestartToUsbLoading
            }
            AppAction::Request => self.request(),
            // Allowed during an exam, as on HP OS: the power-off ends Pr1sme and the exam with
            // it (nothing of it survives: exam mode and the files are in RAM, whatever the boot).
            AppAction::PowerOff => {
                self.log.push(if self.sys.exam {
                    "off: power-off requested during an exam (it ends with Pr1sme)".into()
                } else {
                    "off: power-off requested".into()
                });
                HostAction::PowerOff
            }
        }
    }

    /// The app on screen asked another for something ([`prisme_ui::request`]: Calc's
    /// `graph(x^2)`): that app (kept, or a new one) does it, the first one hears what came of
    /// it, and the host shows the other app when it was done. An app the exam blocks is not
    /// opened: the first app stays, with the reason.
    fn request(&mut self) -> HostAction {
        let Some(req) = self.app.as_mut().and_then(|a| a.take_request()) else { return HostAction::Redraw };
        let Some(id) = APPS.iter().find(|a| a.name == req.app()).map(|a| a.id) else {
            return HostAction::Redraw;
        };
        let answer = |h: &mut Self, r: Result<alloc::string::String, alloc::string::String>| {
            if let Some(app) = &mut h.app {
                app.answered(r);
            }
        };
        if self.sys.exam && exam_blocked(id, &self.sys) {
            answer(self, Err(format!("{} is not available in exam mode", req.app())));
            return HostAction::Redraw;
        }
        let (mut target, pid) = match self.background.iter().position(|k| k.id == id) {
            Some(i) => {
                let k = self.background.remove(i);
                (k.app, k.pid)
            }
            None => {
                let pid = self.pid();
                (open(id, &self.fs, &self.procs), pid)
            }
        };
        let r = target.receive(&req, &mut self.sys);
        let done = r.is_ok();
        self.log.push(format!("request to {}: {}", req.app(), if done { "done" } else { "refused" }));
        answer(self, r);
        if done {
            self.leave();
            self.home.used(id);
            self.app = Some(target);
            self.fg = (Some(id), pid);
        } else {
            self.background.push(Kept { id, pid, app: target });
        }
        self.sync();
        HostAction::Redraw
    }

    pub fn handle(&mut self, ev: Event) -> HostAction {
        if let Event::Char(c) = ev {
            return self.type_char(c);
        }
        if let Event::Softkey(i) = ev {
            return self.softkey_from_keyboard(i as usize);
        }
        if matches!(ev, Event::Key { pressed: true, .. } | Event::Touch { phase: TouchPhase::Down, .. }) {
            // Someone is there: a busy CPU is then no cause for the high-power mark.
            self.sys.power.input(self.sys.millis.unwrap_or(0));
        }
        let armed = self.armed.is_some();
        // A pinch: the finger that came first ended without an Up (the device backend sends
        // none, so it taps nothing); a soft key it held is let go.
        let released = matches!(ev, Event::Pinch { .. }) && self.pressed_softkey.take().is_some();
        // Shift or Alpha held down: the taps that give this key the held modifiers.
        let tapped = self.hold(ev, true);
        let mut a = self.handle_event(ev);
        // Shift or Alpha let go after a hold: the taps that undo it.
        let untapped = self.hold(ev, false);
        if a == HostAction::None && (tapped || untapped) {
            a = HostAction::Redraw;
        }
        let before = self.app.is_some();
        self.sync();
        if before && self.app.is_none() {
            self.armed = None;
            return HostAction::Redraw; // the app on screen was killed
        }
        if a == HostAction::None && (armed != self.armed.is_some() || released) {
            return HostAction::Redraw; // the numbers on the soft keys come or go, or one is let go
        }
        a
    }

    /// The Shift and Alpha of the text entry the keys go to, when an app with one gets them.
    fn entry_mods(&self) -> Option<Mods> {
        let to_app = self.toolbox.is_none() && self.panel.is_none() && self.armed.is_none();
        let app = self.app.as_ref().filter(|_| to_app)?;
        Some((app.alpha(), app.shift()?))
    }

    /// Shift and Alpha held down ([`prisme_ui::held`]): before a key goes on (`before`), or
    /// after a modifier's release went on, tap the modifiers the text entry needs. True when
    /// something was tapped.
    fn hold(&mut self, ev: Event, before: bool) -> bool {
        let Event::Key { key, pressed } = ev else { return false };
        if pressed != before {
            return false;
        }
        if self.held.active() && self.held_pid != self.fg.1 {
            self.held.detach(); // another app since the hold started
        }
        let now = self.entry_mods();
        let taps = match (held::is_modifier(key), pressed) {
            (true, true) => {
                if !self.held.active() {
                    self.held_pid = self.fg.1;
                }
                self.held.press(key, now)
            }
            (true, false) => self.held.release(key, now),
            (false, true) => self.held.key(now),
            (false, false) => return false, // a key's own release changes nothing
        };
        for &k in &taps {
            for pressed in [true, false] {
                self.handle_event(Event::Key { key: k, pressed });
            }
        }
        if !taps.is_empty() {
            // The host's own pending Shift (Shift+Home...) follows the entry's: the taps may
            // have toggled it where the entry had kept a Shift that no key used.
            if let Some((alpha, shift)) = self.entry_mods() {
                self.shift = shift && alpha == Alpha::Off;
            }
        }
        !taps.is_empty()
    }

    /// A PC keyboard's Ctrl+1..6 ([`Event::Softkey`]): soft key `i`, as Shift+Menu then its
    /// number presses it, on every screen that has it.
    fn softkey_from_keyboard(&mut self, i: usize) -> HostAction {
        if i >= 6 {
            return HostAction::None;
        }
        if !self.softkey_labels().is_some_and(|l| !l[i].is_empty()) {
            return HostAction::None;
        }
        self.armed = None;
        let a = self.press_softkey(i);
        self.sync();
        a
    }

    /// A PC keyboard's character: the G2 keys that type it from the current Shift and Alpha of
    /// the text entry the keys go to, so an Alpha lock stays on (the app's state when an app
    /// gets the keys, nothing pending otherwise).
    fn type_char(&mut self, c: char) -> HostAction {
        let to_app = self.toolbox.is_none() && self.panel.is_none() && self.armed.is_none();
        let alpha = match &self.app {
            Some(app) if to_app => app.alpha(),
            _ => Alpha::Off,
        };
        let mut action = HostAction::None;
        for key in prisme_ui::input::keys_for_char(c, alpha, self.shift) {
            for pressed in [true, false] {
                // The strongest wins: Redraw over None, anything else (Suspend...) over Redraw.
                let a = self.handle(Event::Key { key, pressed });
                if matches!(action, HostAction::None | HostAction::Redraw) && a != HostAction::None {
                    action = a;
                }
            }
        }
        action
    }

    fn handle_event(&mut self, ev: Event) -> HostAction {
        if let Some(a) = self.armed_event(ev) {
            return a;
        }

        // Global keys first.
        if let Event::Key { key, pressed: true } = ev {
            match key {
                // Shift+Help, Shift+View, Shift+Menu: cut, copy, paste in the app's text entry
                // (prisme_ui::clipboard). Shift+Menu with nothing to paste, or nowhere to paste
                // it, presses the soft keys (below).
                Key::Help | Key::View | Key::Menu if self.shift && self.toolbox.is_none() && self.panel.is_none() => {
                    let op = prisme_ui::clipboard::Clip::after_shift(key).unwrap_or(prisme_ui::clipboard::Clip::Copy);
                    self.shift = false;
                    if let Some(app) = &mut self.app {
                        // The app saw Shift too: it forgets it first, then cuts, copies or pastes.
                        app.cancel_shift(&mut self.sys);
                        if app.clip(op, &mut self.sys) {
                            return HostAction::Redraw;
                        }
                    }
                    return if key == Key::Menu { self.arm_softkeys() } else { HostAction::Redraw };
                }
                // Shift+Menu: the soft keys from the keyboard, on every screen that has some.
                Key::Menu if self.shift && self.softkey_labels().is_some_and(|l| l.iter().any(|s| !s.is_empty())) => {
                    self.shift = false;
                    // The app saw Shift too: it forgets it (a running script that reads keys keeps
                    // seeing the Shift that was pressed; its input() line does not stay shifted).
                    if self.toolbox.is_none() {
                        if let Some(app) = &mut self.app {
                            app.cancel_shift(&mut self.sys);
                        }
                    }
                    return self.arm_softkeys();
                }
                // Shift+On: Off, as on HP OS: at once, a suspend to RAM that keeps everything.
                Key::On if self.shift => {
                    self.shift = false;
                    if self.toolbox.is_none() {
                        if let Some(app) = &mut self.app {
                            app.cancel_shift(&mut self.sys);
                        }
                    }
                    self.armed = None;
                    self.pressed_softkey = None;
                    self.log.push(if self.sys.exam {
                        "off: suspend (Shift+On) during an exam: it is still on after the wake".into()
                    } else {
                        "off: suspend (Shift+On)".into()
                    });
                    return HostAction::Suspend;
                }
                // On stops a running script, as on HP's Python; otherwise it turns the screen off.
                Key::On => {
                    let stopped = match &mut self.app {
                        Some(app) if app.busy() => app.interrupt(&mut self.sys),
                        _ => false,
                    };
                    return if stopped { HostAction::Redraw } else { HostAction::ScreenOff };
                }
                // As on HP OS: Shift+Home = settings, Home = the Home view (the calculator),
                // CAS = the CAS, Apps = the Application Library, Shift+Esc = Clear.
                Key::Home | Key::Cas | Key::Esc if self.shift && self.panel.is_none() => {
                    self.shift = false;
                    // The app saw Shift too: it forgets it.
                    if let Some(app) = &mut self.app {
                        app.cancel_shift(&mut self.sys);
                    }
                    match key {
                        Key::Esc => {
                            if let Some(app) = &mut self.app {
                                app.clear(&mut self.sys);
                            }
                        }
                        _ => self.open(AppId::Settings),
                    }
                    return HostAction::Redraw;
                }
                Key::Home | Key::Cas => {
                    // As on HP OS, these keys close any menu and go.
                    self.panel = None;
                    self.toolbox = None;
                    let id = if key == Key::Home { AppId::Calc } else { AppId::Cas };
                    if self.fg.0 != Some(id) {
                        self.open(id);
                    }
                    self.shift = false;
                    return HostAction::Redraw;
                }
                Key::Apps if self.app.is_some() || self.panel.is_some() => {
                    self.panel = None;
                    self.leave();
                    self.shift = false;
                    return HostAction::Redraw;
                }
                // With Alpha on in the app's text entry, Shift picks the letters' case (as on
                // NumWorks): no Shift combination starts.
                Key::Shift
                    if self.toolbox.is_none()
                        && self.panel.is_none()
                        && self.app.as_ref().is_some_and(|a| a.alpha() != Alpha::Off) =>
                {
                    self.shift = false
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
                        app.insert(&text);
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
                if let Some(i) = softkeys::hit(x, y).filter(|_| app.softkeys_shown()) {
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
                            self.toolbox = Some(toolbox_for(&mut **app, &self.sys));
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
                Action::Reset(id) => {
                    self.background.retain(|k| k.id != id);
                    HostAction::Redraw
                }
                Action::ScreenOff => HostAction::ScreenOff,
            },
        }
    }
}

/// The Toolbox an app gets: its own if it makes one (Python); the CAS opens on its commands.
fn toolbox_for(app: &mut dyn App, sys: &System) -> Toolbox {
    app.toolbox(sys).unwrap_or_else(|| if app.name() == "CAS" { Toolbox::cas() } else { Toolbox::new(false) })
}

/// The main loop, on an in-memory filesystem. Returns when the platform closes or the user
/// asks to restart ([`Ended`]: into HP OS or into USB loading mode).
pub fn run<P: Platform>(p: &mut P, theme: Theme) -> Ended {
    run_with_fs(p, theme, prisme_fs::shared())
}

/// The main loop with the apps' files on `fs` (the device: `prisme_fs::DiskFs`). Returns when
/// the platform closes or the user asks to restart ([`Ended`]).
pub fn run_with_fs<P: Platform>(p: &mut P, theme: Theme, fs: prisme_fs::SharedFs) -> Ended {
    run_logged(p, theme, fs, &mut |_| {})
}

/// [`run_with_fs`], giving `log` the host's log lines (exam mode and your files).
pub fn run_logged<P: Platform>(p: &mut P, theme: Theme, fs: prisme_fs::SharedFs, log: &mut dyn FnMut(&str)) -> Ended {
    let mut s = Session::new(p, theme, fs);
    while p.is_open() || s.pending.is_some() {
        if let Some(ended) = s.frame(p, log) {
            return ended;
        }
        // Wake up at least every second to keep the clock current; often while a script runs,
        // or when the app asked for an earlier tick.
        let Some(ev) = s.pending.take().or_else(|| p.next_event(Some(s.wait_ms()))) else { continue };
        if let Some(ended) = s.handle(p, ev, log) {
            return ended;
        }
    }
    Ended::Closed
}

/// The main loop one turn at a time: [`run_logged`] is a loop around it that waits in
/// [`Platform::next_event`]. A backend that cannot wait there (the browser simulator, whose
/// code must return to the page's event loop) drives it itself: [`Session::frame`], then
/// [`Session::handle`] for each event it has, then again after [`Session::wait_ms`] or at the
/// next event.
pub struct Session {
    pub host: Host,
    dirty: bool,
    shown_minute: Option<(u8, u8)>,
    backlight: Option<u8>,
    /// The "Charge to 90%" setting last given to the platform.
    charge_to_90: Option<bool>,
    /// An event read while draining moves ([`Session::handle`]) that is not one: handled after
    /// the frame.
    pending: Option<Event>,
}

impl Session {
    /// A fresh session on `fs`, with `p`'s boot source, storage and terminal.
    pub fn new<P: Platform>(p: &P, theme: Theme, fs: prisme_fs::SharedFs) -> Self {
        let mut host =
            Host::with_fs(System { theme, boot: p.boot_source(), files_kept: p.files_kept(), ..System::default() }, fs);
        host.set_terminal(p.terminal());
        Self { host, dirty: true, shown_minute: None, backlight: None, charge_to_90: None, pending: None }
    }

    /// Time passed: the backlight, the clock, the timers; the screen drawn and shown if it
    /// changed. `Some` when a timer asked to restart.
    pub fn frame<P: Platform>(&mut self, p: &mut P, log: &mut dyn FnMut(&str)) -> Option<Ended> {
        let host = &mut self.host;
        // Brightness setting -> backlight, whenever it changes.
        let want = host.sys.backlight();
        if self.backlight != Some(want) {
            p.set_backlight(want);
            self.backlight = Some(want);
        }
        // "Charge to 90%" -> the charger, whenever it changes (and once at the start).
        let want = host.sys.power.charge_to_90;
        if self.charge_to_90 != Some(want) {
            p.set_charge_to_90(want);
            self.charge_to_90 = Some(want);
        }
        host.save_power();
        host.sys.clock = p.clock();
        host.sys.millis = p.millis();
        host.sys.battery = p.battery();
        if host.sys.power.due(host.sys.millis.unwrap_or(0)) {
            if let Some(r) = p.power() {
                self.dirty |= host.power_reading(r);
            }
        }
        if host.tick() {
            self.dirty = true;
        }
        for line in host.take_log() {
            log(&line);
        }
        if let Some(ended) = host.restart() {
            return Some(ended); // asked from a tick (a timer)
        }
        // Redraw when the minute changes so the clock stays right.
        let minute = host.sys.clock.map(|c| (c.hour, c.minute));
        if minute != self.shown_minute {
            self.dirty = true;
        }
        if self.dirty {
            host.draw(p.framebuffer());
            p.present();
            self.shown_minute = minute;
            self.dirty = false;
        }
        None
    }

    /// How long to wait for the next event before the next [`Session::frame`] (milliseconds).
    pub fn wait_ms(&self) -> u32 {
        self.host.tick_wait()
    }

    /// The event [`Session::handle`] read and left for after the next frame, if any.
    pub fn take_pending(&mut self) -> Option<Event> {
        self.pending.take()
    }

    /// Handle `ev`. A move (or a pinch step) takes the ones already waiting with it
    /// (`p.next_event(Some(0))`) before the next frame: a finger sends about a hundred a second,
    /// and one frame each would fall further and further behind the finger, and delay every key
    /// pressed after it. `Some` when the user asked to restart.
    pub fn handle<P: Platform>(&mut self, p: &mut P, mut ev: Event, log: &mut dyn FnMut(&str)) -> Option<Ended> {
        let host = &mut self.host;
        let mut handled = 0;
        loop {
            host.sys.millis = p.millis();
            let action = host.handle(ev);
            for line in host.take_log() {
                log(&line);
            }
            match action {
                HostAction::None => {}
                HostAction::Redraw => self.dirty = true,
                HostAction::ScreenOff => {
                    p.set_backlight(0);
                    let t0 = p.millis();
                    p.screen_off();
                    if let (Some(a), Some(b)) = (t0, p.millis()) {
                        host.sys.power.screen_off(b.saturating_sub(a));
                    }
                    p.set_backlight(host.sys.backlight());
                    self.dirty = true;
                    break;
                }
                HostAction::Suspend => {
                    p.set_backlight(0);
                    power_around_off(host, p);
                    p.suspend();
                    host.sys.millis = p.millis();
                    power_around_off(host, p);
                    p.set_backlight(host.sys.backlight());
                    self.dirty = true;
                    break;
                }
                HostAction::PowerOff => {
                    p.set_backlight(0);
                    // Returns only if the machine is still on: then Off (a suspend), as Shift+On.
                    if !p.power_off() {
                        log("off: the calculator is still on; Off (suspend) instead (On wakes it)");
                        power_around_off(host, p);
                        p.suspend();
                        host.sys.millis = p.millis();
                        power_around_off(host, p);
                    }
                    p.set_backlight(host.sys.backlight());
                    self.dirty = true;
                    break;
                }
                HostAction::RestartPr1sme => return Some(Ended::RestartPr1sme),
                HostAction::RestartToHpOs => return Some(Ended::RestartToHpOs),
                HostAction::RestartToUsbLoading => return Some(Ended::RestartToUsbLoading),
            }
            handled += 1;
            if !coalesces(&ev) || handled == MAX_EVENTS_PER_FRAME {
                break;
            }
            match p.next_event(Some(0)) {
                Some(next) if coalesces(&next) => ev = next,
                Some(next) => {
                    self.pending = Some(next);
                    break;
                }
                None => break,
            }
        }
        None
    }
}

/// A power reading just before and just after an Off: the charge it took, over the time asleep,
/// is the Off drain ([`prisme_ui::power`]).
fn power_around_off<P: Platform>(host: &mut Host, p: &mut P) {
    if let Some(r) = p.power() {
        host.power_reading(r);
    }
}

/// How often the home screen looks for custom apps installed meanwhile (milliseconds).
pub const CUSTOM_APPS_EVERY_MS: u64 = 1000;

/// The most moves handled between two frames: the screen still follows a flood of input.
pub const MAX_EVENTS_PER_FRAME: usize = 64;

/// Events that need no frame of their own when more of them are already waiting.
fn coalesces(ev: &Event) -> bool {
    matches!(ev, Event::Touch { phase: TouchPhase::Move, .. } | Event::Pinch { .. })
}
