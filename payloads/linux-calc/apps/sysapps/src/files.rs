//! Files: browse and manage the session's files (the same ones the Shell sees).
//!
//! ↑↓ choose, Enter or → open (folders open, files are shown), ← or Backspace go up a folder.
//! Soft keys: open, up, new folder, rename, delete (asks first). Touch: tap to choose, tap the
//! chosen item again to open it. In a file: ↑↓ or drag scroll, Esc back.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use embedded_graphics::mono_font::MonoTextStyle;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::{Line, PrimitiveStyle, Rectangle};
use prisme_fs::{name, parent, DirEntry, SharedFs};
use prisme_hal::{Event, Framebuffer, Key, TouchPhase};
use prisme_ui::font::{BODY, LABEL};
use prisme_ui::input::{draw_line, tap_line, Alpha, Input, TextInput};
use prisme_ui::{icons, text, text_width, App, AppAction, System, CONTENT, WIDTH_I};

const TOP: i32 = CONTENT.top_left.y;
const ROW: i32 = prisme_ui::font::ROW + 3;
/// Below the path line.
const HEAD: i32 = prisme_ui::font::LROW + 4;
const LIST_TOP: i32 = TOP + HEAD + 2;
/// The bottom line: a prompt, a question or a message.
const PROMPT_Y: i32 = CONTENT.top_left.y + CONTENT.size.height as i32 - 17;

/// A tap on the prompt line puts the cursor where it lands.
fn tap_prompt(inp: &mut TextInput, prefix: &str, x: u16, y: u16) -> AppAction {
    if !(PROMPT_Y - 2..PROMPT_Y + prisme_ui::font::ROW + 2).contains(&(y as i32)) {
        return AppAction::None;
    }
    tap_line(inp, prefix, x as i32);
    AppAction::Redraw
}

const ROWS: usize = ((CONTENT.size.height as i32 - HEAD - 4) / ROW) as usize;

enum Mode {
    Browse,
    View { path: String, lines: Vec<String>, scroll: usize },
    NewFolder(TextInput),
    Rename(TextInput),
    ConfirmDelete,
}

pub struct Files {
    fs: SharedFs,
    cwd: String,
    entries: Vec<DirEntry>,
    sel: usize,
    first: usize,
    mode: Mode,
    message: Option<String>,
    drag: Option<u16>,
}

fn join(dir: &str, n: &str) -> String {
    if dir == "/" {
        format!("/{n}")
    } else {
        format!("{dir}/{n}")
    }
}

impl Files {
    /// Files on the session's filesystem, starting in the home folder.
    pub fn new(fs: SharedFs) -> Self {
        let mut f = Files {
            fs,
            cwd: "/home/user".into(),
            entries: Vec::new(),
            sel: 0,
            first: 0,
            mode: Mode::Browse,
            message: None,
            drag: None,
        };
        if !f.fs.borrow().is_dir(&f.cwd) {
            f.cwd = "/".into();
        }
        f.refresh();
        f
    }

    pub fn cwd(&self) -> &str {
        &self.cwd
    }

    /// Names in the current folder, folders first, as listed.
    pub fn names(&self) -> Vec<String> {
        self.entries.iter().map(|e| e.name.clone()).collect()
    }

    pub fn message(&self) -> Option<&str> {
        self.message.as_deref()
    }

    /// Lines of the file being viewed, if any.
    pub fn viewing(&self) -> Option<&[String]> {
        match &self.mode {
            Mode::View { lines, .. } => Some(lines),
            _ => None,
        }
    }

    fn refresh(&mut self) {
        let mut e = self.fs.borrow().list(&self.cwd).unwrap_or_default();
        e.sort_by(|a, b| b.dir.cmp(&a.dir).then(a.name.cmp(&b.name)));
        self.entries = e;
        self.sel = self.sel.min(self.entries.len().saturating_sub(1));
        self.keep_visible();
    }

    fn keep_visible(&mut self) {
        if self.sel < self.first {
            self.first = self.sel;
        }
        if self.sel >= self.first + ROWS {
            self.first = self.sel + 1 - ROWS;
        }
    }

    fn selected_path(&self) -> Option<String> {
        self.entries.get(self.sel).map(|e| join(&self.cwd, &e.name))
    }

    fn open(&mut self) {
        let Some(e) = self.entries.get(self.sel).cloned() else { return };
        let path = join(&self.cwd, &e.name);
        if e.dir {
            self.cwd = path;
            self.sel = 0;
            self.first = 0;
            self.refresh();
        } else {
            match self.fs.borrow().read(&path) {
                Ok(data) => {
                    let lines = data.lines().map(String::from).collect();
                    self.mode = Mode::View { path, lines, scroll: 0 };
                }
                Err(err) => self.message = Some(format!("{}: {err}", e.name)),
            }
        }
    }

    fn up(&mut self) {
        if self.cwd == "/" {
            return;
        }
        let from = name(&self.cwd).to_string();
        self.cwd = parent(&self.cwd).into();
        self.refresh();
        // Land on the folder we came from.
        if let Some(i) = self.entries.iter().position(|e| e.name == from) {
            self.sel = i;
            self.keep_visible();
        }
    }

    fn prompt_done(&mut self, line: String) {
        let line = line.trim().to_string();
        let mode = core::mem::replace(&mut self.mode, Mode::Browse);
        if line.is_empty() || line.contains('/') {
            self.message = Some("a name, without /".into());
            return;
        }
        let target = join(&self.cwd, &line);
        let result = match mode {
            Mode::NewFolder(_) => self.fs.borrow_mut().mkdir(&target).map_err(|e| e.to_string()),
            Mode::Rename(_) => {
                let Some(from) = self.selected_path() else { return };
                let is_dir = self.fs.borrow().is_dir(&from);
                if is_dir {
                    Err("renaming folders is not supported yet".into())
                } else if self.fs.borrow().exists(&target) {
                    Err("a file with that name exists".into())
                } else {
                    let data = self.fs.borrow().read(&from).map_err(|e| e.to_string());
                    data.and_then(|d| {
                        let mut fs = self.fs.borrow_mut();
                        fs.write(&target, &d, false).map_err(|e| e.to_string())?;
                        fs.remove(&from, false).map_err(|e| e.to_string())
                    })
                }
            }
            _ => Ok(()),
        };
        self.message = result.err();
        self.refresh();
        if let Some(i) = self.entries.iter().position(|e| e.name == line) {
            self.sel = i;
            self.keep_visible();
        }
    }

    fn delete(&mut self) {
        self.mode = Mode::Browse;
        let Some(path) = self.selected_path() else { return };
        let removed = self.fs.borrow_mut().remove(&path, true);
        self.message = removed.err().map(|e| e.to_string());
        self.refresh();
    }

    fn key_browse(&mut self, key: Key) -> AppAction {
        match key {
            Key::Up if !self.entries.is_empty() => {
                self.sel = (self.sel + self.entries.len() - 1) % self.entries.len();
                self.keep_visible();
            }
            Key::Down if !self.entries.is_empty() => {
                self.sel = (self.sel + 1) % self.entries.len();
                self.keep_visible();
            }
            Key::Enter | Key::Right => self.open(),
            Key::Left | Key::Backspace => self.up(),
            Key::Esc => return AppAction::Exit,
            _ => return AppAction::None,
        }
        AppAction::Redraw
    }

    fn rename_prompt(&mut self) {
        if let Some(e) = self.entries.get(self.sel) {
            let mut inp = TextInput::new();
            inp.set(&e.name);
            self.mode = Mode::Rename(inp);
        }
    }
}

impl App for Files {
    fn name(&self) -> &str {
        "Files"
    }

    fn alpha(&self) -> Alpha {
        match &self.mode {
            Mode::NewFolder(t) | Mode::Rename(t) => t.alpha,
            _ => Alpha::Off,
        }
    }

    fn shift(&self) -> Option<bool> {
        match &self.mode {
            Mode::NewFolder(t) | Mode::Rename(t) => Some(t.shift),
            _ => None,
        }
    }

    /// The clipboard on the name being typed (new folder, rename).
    fn clip(&mut self, op: prisme_ui::clipboard::Clip, sys: &mut System) -> bool {
        match &mut self.mode {
            Mode::NewFolder(t) | Mode::Rename(t) => t.clip(op, sys),
            _ => false,
        }
    }

    fn softkeys(&self, _: &System) -> [&str; 6] {
        match self.mode {
            Mode::Browse => ["open", "up", "folder", "rename", "delete", "back"],
            Mode::View { .. } => ["", "", "", "", "", "close"],
            Mode::NewFolder(_) | Mode::Rename(_) => ["", "", "", "", "cancel", "ok"],
            Mode::ConfirmDelete => ["", "", "", "", "no", "delete"],
        }
    }

    fn handle(&mut self, ev: Event, _: &mut System) -> AppAction {
        if let Event::Key { pressed: true, .. } | Event::Touch { phase: TouchPhase::Up, .. } = ev {
            self.message = None;
        }
        match (&mut self.mode, ev) {
            (Mode::Browse, Event::Key { key, pressed: true }) => self.key_browse(key),
            (Mode::Browse, Event::Touch { y, phase: TouchPhase::Up, .. }) => {
                let row = (y as i32 - LIST_TOP) / ROW;
                let i = self.first as i32 + row;
                if row < 0 || i >= self.entries.len() as i32 {
                    return AppAction::None;
                }
                if i as usize == self.sel {
                    self.open();
                } else {
                    self.sel = i as usize;
                }
                AppAction::Redraw
            }
            (Mode::View { scroll, lines, .. }, Event::Key { key, pressed: true }) => {
                let max = lines.len().saturating_sub(ROWS);
                match key {
                    Key::Up => *scroll = scroll.saturating_sub(1),
                    Key::Down => *scroll = (*scroll + 1).min(max),
                    Key::Esc | Key::Left | Key::Backspace => self.mode = Mode::Browse,
                    _ => return AppAction::None,
                }
                AppAction::Redraw
            }
            (Mode::View { scroll, lines, .. }, Event::Touch { y, phase, .. }) => {
                let max = lines.len().saturating_sub(ROWS);
                match (phase, self.drag) {
                    (TouchPhase::Down, _) => self.drag = Some(y),
                    (TouchPhase::Move, Some(ly)) => {
                        let rows = (ly as i32 - y as i32) / 12;
                        if rows != 0 {
                            *scroll = (*scroll as i32 + rows).clamp(0, max as i32) as usize;
                            self.drag = Some((ly as i32 - rows * 12) as u16);
                            return AppAction::Redraw;
                        }
                    }
                    _ => self.drag = None,
                }
                AppAction::None
            }
            (Mode::NewFolder(inp), Event::Touch { x, y, phase: TouchPhase::Up }) => {
                tap_prompt(inp, "new folder:", x, y)
            }
            (Mode::Rename(inp), Event::Touch { x, y, phase: TouchPhase::Up }) => tap_prompt(inp, "rename to:", x, y),
            (Mode::NewFolder(inp) | Mode::Rename(inp), Event::Key { key, pressed: true }) => {
                if key == Key::Esc && !inp.selecting() {
                    self.mode = Mode::Browse;
                    return AppAction::Redraw;
                }
                match inp.key(key) {
                    Input::Submit(line) => {
                        self.prompt_done(line);
                        AppAction::Redraw
                    }
                    Input::Changed => AppAction::Redraw,
                    Input::Unhandled(_) => AppAction::None,
                }
            }
            (Mode::ConfirmDelete, Event::Key { key, pressed: true }) => {
                match key {
                    Key::Enter => self.delete(),
                    Key::Esc => self.mode = Mode::Browse,
                    _ => return AppAction::None,
                }
                AppAction::Redraw
            }
            _ => AppAction::None,
        }
    }

    fn softkey(&mut self, index: usize, sys: &mut System) -> AppAction {
        self.message = None;
        match (&self.mode, index) {
            (Mode::Browse, 0) => self.open(),
            (Mode::Browse, 1) => self.up(),
            (Mode::Browse, 2) => self.mode = Mode::NewFolder(TextInput::new()),
            (Mode::Browse, 3) => self.rename_prompt(),
            (Mode::Browse, 4) if !self.entries.is_empty() => self.mode = Mode::ConfirmDelete,
            (Mode::Browse, 5) => return AppAction::Exit,
            (Mode::View { .. }, 5) | (Mode::NewFolder(_) | Mode::Rename(_), 4) | (Mode::ConfirmDelete, 4) => {
                self.mode = Mode::Browse
            }
            (Mode::NewFolder(_) | Mode::Rename(_), 5) => {
                return self.handle(Event::Key { key: Key::Enter, pressed: true }, sys);
            }
            (Mode::ConfirmDelete, 5) => self.delete(),
            _ => return AppAction::None,
        }
        AppAction::Redraw
    }

    fn draw(&self, fb: &mut Framebuffer, sys: &System) {
        let t = sys.theme;
        let _ = fb.clear(t.paper);
        let small = MonoTextStyle::new(LABEL, t.muted);
        let hair = PrimitiveStyle::with_stroke(t.hair, 1);

        if let Mode::View { path, lines, scroll } = &self.mode {
            text(fb, path, Point::new(6, TOP + 3), small);
            let _ =
                Line::new(Point::new(0, TOP + HEAD), Point::new(WIDTH_I - 1, TOP + HEAD)).into_styled(hair).draw(fb);
            if lines.is_empty() {
                text(fb, "(empty file)", Point::new(6, TOP + HEAD + 4), small);
            }
            let st = MonoTextStyle::new(LABEL, t.ink);
            for (k, l) in lines.iter().skip(*scroll).take(ROWS + 2).enumerate() {
                text(fb, l, Point::new(6, TOP + HEAD + 3 + k as i32 * prisme_ui::font::ROW), st);
            }
            return;
        }

        // Path, then the list.
        text(fb, &self.cwd, Point::new(6, TOP + 3), small);
        let n = self.entries.len();
        let count = format!("{n} item{}", if n == 1 { "" } else { "s" });
        text(fb, &count, Point::new(WIDTH_I - 6 - text_width(&count, small), TOP + 3), small);
        let _ = Line::new(Point::new(0, TOP + HEAD), Point::new(WIDTH_I - 1, TOP + HEAD)).into_styled(hair).draw(fb);
        if self.entries.is_empty() {
            text(fb, "(empty folder)", Point::new(26, LIST_TOP + 3), small);
        }
        for (k, e) in self.entries.iter().enumerate().skip(self.first).take(ROWS) {
            let y = LIST_TOP + (k - self.first) as i32 * ROW;
            let on = k == self.sel;
            if on {
                let _ = Rectangle::new(Point::new(0, y), Size::new(WIDTH_I as u32, ROW as u32))
                    .into_styled(PrimitiveStyle::with_fill(t.sel))
                    .draw(fb);
            }
            let (ink, muted) = if on { (t.sel_ink, t.sel_ink) } else { (t.ink, t.muted) };
            let icon = if e.dir { icons::FILES } else { icons::EDITOR };
            icons::draw(fb, icon, Point::new(8, y + 2), ink, t.accent);
            let label = if e.dir { format!("{}/", e.name) } else { e.name.clone() };
            text(fb, &label, Point::new(26, y + 2), MonoTextStyle::new(BODY, ink));
            if !e.dir {
                let size = format!("{} B", e.size);
                let st = MonoTextStyle::new(LABEL, muted);
                text(fb, &size, Point::new(WIDTH_I - 6 - text_width(&size, st), y + 4), st);
            }
        }

        // Bottom line: a prompt, a confirmation or a message.
        let y = PROMPT_Y;
        match &self.mode {
            Mode::NewFolder(inp) => draw_line(fb, inp, "new folder:", y, sys),
            Mode::Rename(inp) => draw_line(fb, inp, "rename to:", y, sys),
            Mode::ConfirmDelete => {
                let what = self.entries.get(self.sel).map_or(String::new(), |e| {
                    if e.dir {
                        format!("Delete {}/ and everything in it?", e.name)
                    } else {
                        format!("Delete {}?", e.name)
                    }
                });
                text(fb, &what, Point::new(6, y + 2), MonoTextStyle::new(BODY, t.accent));
            }
            _ => {
                if let Some(m) = &self.message {
                    text(fb, m, Point::new(6, y + 3), MonoTextStyle::new(LABEL, t.accent));
                }
            }
        }
    }
}
