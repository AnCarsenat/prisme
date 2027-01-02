//! Program: write, run and fix Python programs, as HP OS's Program Catalog does for its own
//! language.
//!
//! - **Catalog**: the programs in `/home/user/programs`. Enter or **edit** opens one, **new** asks
//!   for a name and a template to start from, **run** runs it, **delete** asks, then deletes.
//! - Functions marked `@export` can be called from Calc and the CAS by name.
//! - **Edit**: the Editor, for code: Python in colour, completion as names are typed (→
//!   completes), the arguments of the call the cursor is in, brackets and quotes that close
//!   themselves, Python indentation. **run** saves and runs, **check** finds syntax errors
//!   without running (and goes to the line), **snip** inserts a construct (if/else, loops,
//!   def...), **undo**, and **more** (or the Menu key) has redo, find, go to line, comment, and
//!   duplicate, move or delete the line. The Toolbox has the language and the modules. Esc or
//!   **close** saves and goes back to the catalog.
//! - **Run**: the Python app runs the program in a fresh session, with the screen, the keys and
//!   `input()`; On stops it. If it fails, **fix** opens the editor on the line of the error. After
//!   the run, the `>>>` prompt sees its variables.

#![no_std]

extern crate alloc;

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use embedded_graphics::mono_font::MonoTextStyle;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::Rectangle;
use prisme_fs::SharedFs;
use prisme_hal::{Event, Framebuffer, Key, TouchPhase};
use prisme_python_app::{PythonApp, PROGRAMS};
use prisme_sysapps::Editor;
use prisme_ui::font::{BODY, LABEL, LROW, ROW};
use prisme_ui::input::{draw_line, tap_line, Alpha, Input, TextInput};
use prisme_ui::picker::{Picked, Picker};
use prisme_ui::toolbox::Toolbox;
use prisme_ui::{fill_rect, text, text_width, App, AppAction, System, CONTENT, WIDTH_I};

/// What a new program starts from: (name, code).
pub const TEMPLATES: &[(&str, &str)] = &[
    ("Empty", ""),
    (
        "Function",
        "# @export: Calc and the CAS can call f.\n@export\ndef f(x):\n    return x**2 + 1\n\n\nif __name__ == \"__main__\":\n    for x in range(5):\n        print(x, f(x))\n",
    ),
    ("Ask and answer", "n = int(input(\"n? \"))\nprint(n, \"squared is\", n**2)\n"),
    (
        "Table of values",
        "print(\"x  x^2  sqrt(x)\")\nfor x in range(1, 11):\n    print(x, x**2, round(sqrt(x), 4))\n",
    ),
    (
        "CAS",
        "from prisme import *\n\nf = \"x^3-2*x\"\nprint(\"f'(x) =\", cas(\"diff(%s,x)\" % f))\nprint(\"roots:\", cas(\"solve(%s=0,x)\" % f))\n",
    ),
    (
        "Drawing",
        "from prisme import *\n\nclear()\nfor r in range(10, 110, 10):\n    circle(WIDTH // 2, HEIGHT // 2, r, \"blue\")\ntext(\"Any key to end\", 8, 8)\nwait_key()\n",
    ),
    (
        "Game (keys)",
        "from prisme import *\n\nx = WIDTH // 2\nwhile True:\n    clear()\n    circle(x, HEIGHT // 2, 12, \"red\", fill=True)\n    text(\"arrows move, Enter ends\", 8, 8)\n    k = wait_key()\n    if k == \"enter\":\n        break\n    if k == \"left\":\n        x -= 10\n    if k == \"right\":\n        x += 10\n",
    ),
];

/// What **more** offers in the editor: (name, action).
pub const ACTIONS: &[(&str, Action)] = &[
    ("Redo", Action::Redo),
    ("Find", Action::Find),
    ("Find next", Action::FindNext),
    ("Go to line", Action::GoTo),
    ("Comment / uncomment line", Action::Comment),
    ("Duplicate line", Action::Duplicate),
    ("Move line up", Action::Up),
    ("Move line down", Action::Down),
    ("Delete line", Action::Delete),
    ("Save", Action::Save),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Redo,
    Find,
    FindNext,
    GoTo,
    Comment,
    Duplicate,
    Up,
    Down,
    Delete,
    Save,
}

/// Constructs the **snip** soft key inserts at the cursor: (name, code).
pub const SNIPPETS: &[(&str, &str)] = &[
    ("if / else", "if :\n    pass\nelse:\n    pass"),
    ("for in range", "for i in range():\n    pass"),
    ("while", "while :\n    pass"),
    ("def", "def name():\n    return"),
    ("exported def (Calc, CAS)", "@export\ndef name(x):\n    return x"),
    ("try / except", "try:\n    pass\nexcept Exception as e:\n    print(e)"),
    ("input", "x = float(input(\"x? \"))"),
    ("print with values", "print(\"x =\", x)"),
    ("list loop", "for item in items:\n    print(item)"),
];

enum View {
    Catalog,
    /// Typing the new program's name.
    NewName(TextInput),
    /// Choosing its template.
    NewTemplate(String, Picker),
    /// Asking before deleting.
    Delete(String),
    Edit,
    /// Choosing a snippet over the editor.
    Snip(Picker),
    /// Choosing an editing action (**more**) over the editor.
    Actions(Picker),
    /// Running; Esc goes back to the editor, or the catalog if it was run from there.
    Run {
        from_catalog: bool,
    },
}

pub struct Program {
    fs: SharedFs,
    /// (name, lines) of each program.
    files: Vec<(String, usize)>,
    sel: usize,
    view: View,
    editor: Editor,
    runner: PythonApp,
    /// The program being edited or run.
    name: Option<String>,
    message: Option<String>,
}

fn path(name: &str) -> String {
    format!("{PROGRAMS}/{name}")
}

/// A name a program can have: letters, digits, `_`, not starting with a digit (so it could be
/// imported). `.py` is added.
fn file_name(typed: &str) -> Result<String, &'static str> {
    let n = typed.trim().trim_end_matches(".py");
    let ok = n.chars().next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && n.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    if ok {
        Ok(format!("{n}.py"))
    } else {
        Err("A name is letters, digits and _, starting with a letter.")
    }
}

/// The line an error names: "NameError: ... (line 3)" is line 3.
pub fn error_line(e: &str) -> Option<usize> {
    let n = e.strip_suffix(')')?.rsplit_once("(line ")?.1;
    n.parse().ok().filter(|n| *n > 0)
}

const LIST_TOP: i32 = CONTENT.top_left.y + LROW + 6;
/// The bottom line: the name being typed, a question or a message.
const NAME_Y: i32 = CONTENT.top_left.y + CONTENT.size.height as i32 - ROW - 4;
const SHOWN: usize = ((CONTENT.size.height as i32 - LROW - 6 - ROW - 6) / ROW) as usize;

impl Program {
    /// `runner` runs the programs: the Python app, on the same files.
    pub fn new(fs: SharedFs, runner: PythonApp) -> Self {
        let mut p = Program {
            editor: Editor::for_code(fs.clone()),
            fs,
            files: Vec::new(),
            sel: 0,
            view: View::Catalog,
            runner,
            name: None,
            message: None,
        };
        p.refresh();
        p
    }

    /// The programs listed, for tests.
    pub fn names(&self) -> Vec<&str> {
        self.files.iter().map(|f| f.0.as_str()).collect()
    }

    /// The editor, for tests.
    pub fn editor(&self) -> &Editor {
        &self.editor
    }

    /// The runner, for tests.
    pub fn runner(&self) -> &PythonApp {
        &self.runner
    }

    fn refresh(&mut self) {
        let fs = self.fs.borrow();
        let mut files: Vec<(String, usize)> = fs
            .list(PROGRAMS)
            .unwrap_or_default()
            .into_iter()
            .filter(|e| !e.dir && e.name.ends_with(".py"))
            .map(|e| {
                let lines = fs.read(&path(&e.name)).map(|s| s.lines().count()).unwrap_or(0);
                (e.name, lines)
            })
            .collect();
        drop(fs);
        files.sort();
        self.files = files;
        self.sel = self.sel.min(self.files.len().saturating_sub(1));
    }

    fn selected(&self) -> Option<String> {
        self.files.get(self.sel).map(|f| f.0.clone())
    }

    fn open(&mut self, name: &str) {
        self.editor = Editor::for_code(self.fs.clone());
        self.editor.open_path(&path(name));
        self.name = Some(name.into());
        self.view = View::Edit;
    }

    fn back_to_catalog(&mut self) {
        self.refresh();
        if let Some(n) = &self.name {
            if let Some(i) = self.files.iter().position(|f| &f.0 == n) {
                self.sel = i;
            }
        }
        self.view = View::Catalog;
    }

    fn create(&mut self, name: &str, template: &str) {
        let _ = self.fs.borrow_mut().mkdir(PROGRAMS);
        let written = self.fs.borrow_mut().write(&path(name), template, false);
        match written {
            Ok(()) => {
                self.open(name);
                // The cursor where there is something to write: the end of an empty program.
                if template.is_empty() {
                    self.editor.say("Write the program; run runs it, snip and Toolbox help.");
                }
            }
            Err(e) => {
                self.message = Some(format!("{name}: {e}"));
                self.back_to_catalog();
            }
        }
    }

    /// Run `name` from its file; from the editor, save first.
    fn run(&mut self, name: &str, from_catalog: bool, sys: &mut System) {
        if !from_catalog && !self.editor.save_now() {
            self.editor.say("Could not save: not run.");
            return;
        }
        let code = self.fs.borrow().read(&path(name));
        match code {
            Ok(code) => {
                self.name = Some(name.into());
                self.view = View::Run { from_catalog };
                self.runner.run_program(name, &code, sys);
            }
            Err(e) => self.message = Some(format!("{name}: {e}")),
        }
    }

    /// Back to the editor, on the line of the error if the run failed there.
    fn fix(&mut self) {
        let Some(name) = self.name.clone() else { return };
        let error = self.runner.last_error().map(String::from);
        self.open(&name);
        if let Some(e) = error {
            match error_line(&e) {
                Some(n) => {
                    self.editor.go_to(n - 1);
                    self.editor.say(&e);
                }
                None => self.editor.say(&e),
            }
        }
    }

    /// Check the program for syntax errors without running it; on an error, go to its line.
    fn check(&mut self, sys: &mut System) {
        let code = self.editor.text();
        match self.runner.check(&code, sys) {
            Ok(()) => self.editor.say("No syntax errors."),
            Err(e) => {
                if let Some(n) = error_line(&e) {
                    self.editor.go_to(n - 1);
                }
                self.editor.say(&e);
            }
        }
    }

    fn act(&mut self, a: Action) {
        let e = &mut self.editor;
        match a {
            Action::Redo => {
                if !e.redo() {
                    e.say("Nothing to redo.");
                }
            }
            Action::Find => e.start_find(),
            Action::FindNext => {
                e.find_next();
            }
            Action::GoTo => e.start_go_to(),
            Action::Comment => e.toggle_comment(),
            Action::Duplicate => e.duplicate_line(),
            Action::Up => e.move_line(true),
            Action::Down => e.move_line(false),
            Action::Delete => e.delete_line(),
            Action::Save => {
                let saved = e.save_now();
                e.say(if saved { "Saved." } else { "Could not save." });
            }
        }
    }

    fn more(&mut self) {
        let items = ACTIONS.iter().enumerate().map(|(i, (n, _))| (String::from(*n), i.to_string())).collect();
        self.view = View::Actions(Picker::new("Edit", items, ""));
    }

    fn catalog_key(&mut self, key: Key) -> AppAction {
        let n = self.files.len();
        match key {
            Key::Up if n > 0 => self.sel = (self.sel + n - 1) % n,
            Key::Down if n > 0 => self.sel = (self.sel + 1) % n,
            Key::Enter => {
                if let Some(f) = self.selected() {
                    self.open(&f);
                }
            }
            Key::Esc => return AppAction::Exit,
            _ => return AppAction::None,
        }
        AppAction::Redraw
    }

    fn new_name(&mut self) {
        let mut inp = TextInput::new();
        // Names are typed in letters: lowercase Alpha on, as HP OS does for new names.
        inp.alpha = Alpha::LowerLock;
        self.view = View::NewName(inp);
    }
}

impl App for Program {
    fn name(&self) -> &str {
        "Program"
    }

    fn title(&self, sys: &System) -> String {
        match (&self.view, &self.name) {
            // A script's form names itself, as HP OS's INPUT does.
            (View::Run { .. }, _) if self.runner.form_title().is_some() => self.runner.title(sys),
            (View::Edit | View::Snip(_) | View::Actions(_), Some(n)) => format!("Program {n}"),
            (View::Run { .. }, Some(n)) => format!("Run {n}"),
            (View::Run { .. }, None) => self.runner.title(sys),
            _ => "Program Catalog".into(),
        }
    }

    /// The clipboard in the editor, the name being typed, or the running program's line.
    fn clip(&mut self, op: prisme_ui::clipboard::Clip, sys: &mut System) -> bool {
        match &mut self.view {
            View::NewName(t) => t.clip(op, sys),
            View::Edit => self.editor.clip(op, sys),
            View::Run { .. } => self.runner.clip(op, sys),
            _ => false,
        }
    }

    fn alpha(&self) -> Alpha {
        match &self.view {
            View::NewName(t) => t.alpha,
            View::Edit => self.editor.alpha(),
            View::Run { .. } => self.runner.alpha(),
            _ => Alpha::Off,
        }
    }

    fn shift(&self) -> Option<bool> {
        match &self.view {
            View::NewName(t) => Some(t.shift),
            View::Edit => self.editor.shift(),
            View::Run { .. } => self.runner.shift(),
            _ => None,
        }
    }

    fn softkeys(&self, sys: &System) -> [&str; 6] {
        match &self.view {
            View::Catalog => ["edit", "new", "run", "", "delete", ""],
            View::NewName(_) => ["", "", "", "", "cancel", "OK"],
            View::NewTemplate(..) | View::Snip(_) | View::Actions(_) => ["", "", "", "", "cancel", "OK"],
            View::Delete(_) => ["", "", "", "", "cancel", "delete"],
            View::Edit if self.editor.prompting() => ["", "", "", "", "cancel", "OK"],
            View::Edit => ["run", "check", "snip", "undo", "more", "close"],
            View::Run { .. } if self.runner.is_running() => self.runner.softkeys(sys),
            View::Run { .. } => {
                [if self.runner.last_error().is_some() { "fix" } else { "edit" }, "again", "", "", "", "back"]
            }
        }
    }

    fn softkeys_shown(&self) -> bool {
        !matches!(self.view, View::Run { .. }) || self.runner.softkeys_shown()
    }

    fn handle(&mut self, ev: Event, sys: &mut System) -> AppAction {
        if let Event::Key { pressed: true, .. } = ev {
            self.message = None;
        }
        let key = match ev {
            Event::Key { key, pressed: true } => Some(key),
            _ => None,
        };
        match &mut self.view {
            View::Catalog => match (key, ev) {
                (Some(k), _) => self.catalog_key(k),
                (None, Event::Touch { y, phase: TouchPhase::Up, .. }) => {
                    let row = (y as i32 - LIST_TOP) / ROW;
                    let i = self.sel.saturating_sub(SHOWN - 1) + row.max(0) as usize;
                    if row >= 0 && i < self.files.len() {
                        if i == self.sel {
                            let f = self.files[i].0.clone();
                            self.open(&f);
                        }
                        self.sel = i;
                        return AppAction::Redraw;
                    }
                    AppAction::None
                }
                _ => AppAction::None,
            },
            View::NewName(inp) => {
                if let Event::Touch { x, y, phase: TouchPhase::Up } = ev {
                    // On the line being typed: the cursor goes where the tap lands.
                    if !(NAME_Y - 2..NAME_Y + ROW + 2).contains(&(y as i32)) {
                        return AppAction::None;
                    }
                    tap_line(inp, "Name:", x as i32);
                    return AppAction::Redraw;
                }
                let Some(k) = key else { return AppAction::None };
                if k == Key::Esc {
                    self.back_to_catalog();
                    return AppAction::Redraw;
                }
                match inp.key(k) {
                    Input::Submit(typed) => self.softkey_name(&typed),
                    Input::Changed => AppAction::Redraw,
                    Input::Unhandled(_) => AppAction::None,
                }
            }
            View::NewTemplate(name, picker) => match picker.handle(ev) {
                Picked::Insert(i) => {
                    let name = name.clone();
                    let code = TEMPLATES[i.parse::<usize>().unwrap_or(0)].1;
                    self.create(&name, code);
                    AppAction::Redraw
                }
                Picked::Close => {
                    self.back_to_catalog();
                    AppAction::Redraw
                }
                Picked::Redraw => AppAction::Redraw,
                Picked::None => AppAction::None,
            },
            View::Delete(_) => match key {
                Some(Key::Enter) => self.softkey(5, sys),
                Some(Key::Esc) => {
                    self.back_to_catalog();
                    AppAction::Redraw
                }
                _ => AppAction::None,
            },
            View::Snip(picker) => match picker.handle(ev) {
                Picked::Insert(i) => {
                    self.view = View::Edit;
                    let code = SNIPPETS[i.parse::<usize>().unwrap_or(0)].1;
                    self.editor.insert(code);
                    AppAction::Redraw
                }
                Picked::Close => {
                    self.view = View::Edit;
                    AppAction::Redraw
                }
                Picked::Redraw => AppAction::Redraw,
                Picked::None => AppAction::None,
            },
            View::Actions(picker) => match picker.handle(ev) {
                Picked::Insert(i) => {
                    self.view = View::Edit;
                    let a = ACTIONS[i.parse::<usize>().unwrap_or(0)].1;
                    self.act(a);
                    AppAction::Redraw
                }
                Picked::Close => {
                    self.view = View::Edit;
                    AppAction::Redraw
                }
                Picked::Redraw => AppAction::Redraw,
                Picked::None => AppAction::None,
            },
            View::Edit => {
                if key == Some(Key::Menu) && !self.editor.prompting() {
                    self.more();
                    return AppAction::Redraw;
                }
                if key == Some(Key::Esc) && !self.editor.wants_esc() {
                    self.editor.save_now();
                    self.back_to_catalog();
                    return AppAction::Redraw;
                }
                self.editor.handle(ev, sys)
            }
            View::Run { from_catalog } => {
                let from_catalog = *from_catalog;
                match self.runner.handle(ev, sys) {
                    AppAction::Exit => {
                        if from_catalog {
                            self.back_to_catalog();
                        } else {
                            self.fix();
                        }
                        AppAction::Redraw
                    }
                    a => a,
                }
            }
        }
    }

    fn softkey(&mut self, index: usize, sys: &mut System) -> AppAction {
        match &mut self.view {
            View::Catalog => match index {
                0 => {
                    if let Some(f) = self.selected() {
                        self.open(&f);
                    }
                }
                1 => self.new_name(),
                2 => {
                    if let Some(f) = self.selected() {
                        self.run(&f, true, sys);
                    }
                }
                4 => {
                    if let Some(f) = self.selected() {
                        self.view = View::Delete(f);
                    }
                }
                _ => return AppAction::None,
            },
            View::NewName(inp) => match index {
                4 => self.view = View::Catalog,
                5 => {
                    let typed = inp.text().to_string();
                    return self.softkey_name(&typed);
                }
                _ => return AppAction::None,
            },
            View::NewTemplate(..) | View::Snip(_) | View::Actions(_) => match index {
                4 => return self.handle(Event::Key { key: Key::Esc, pressed: true }, sys),
                5 => return self.handle(Event::Key { key: Key::Enter, pressed: true }, sys),
                _ => return AppAction::None,
            },
            View::Delete(name) => match index {
                4 => self.view = View::Catalog,
                5 => {
                    let name = name.clone();
                    let removed = self.fs.borrow_mut().remove(&path(&name), false);
                    self.message = Some(match removed {
                        Ok(()) => format!("{name} deleted."),
                        Err(e) => format!("{name}: {e}"),
                    });
                    self.back_to_catalog();
                }
                _ => return AppAction::None,
            },
            View::Edit if self.editor.prompting() => return self.editor.softkey(index, sys),
            View::Edit => match index {
                0 => {
                    if let Some(n) = self.name.clone() {
                        self.run(&n, false, sys);
                    }
                }
                1 => self.check(sys),
                2 => {
                    let items =
                        SNIPPETS.iter().enumerate().map(|(i, (n, _))| (String::from(*n), i.to_string())).collect();
                    self.view = View::Snip(Picker::new("Insert", items, ""));
                }
                3 => {
                    if !self.editor.undo() {
                        self.editor.say("Nothing to undo.");
                    }
                }
                4 => self.more(),
                5 => {
                    self.editor.save_now();
                    self.back_to_catalog();
                }
                _ => return AppAction::None,
            },
            View::Run { from_catalog } => {
                if self.runner.is_running() {
                    return self.runner.softkey(index, sys);
                }
                let from_catalog = *from_catalog;
                match index {
                    0 => self.fix(),
                    1 => {
                        if let Some(n) = self.name.clone() {
                            self.run(&n, from_catalog, sys);
                        }
                    }
                    5 if from_catalog => self.back_to_catalog(),
                    5 => self.fix(),
                    _ => return AppAction::None,
                }
            }
        }
        AppAction::Redraw
    }

    fn help(&self, sys: &System) -> Option<String> {
        match self.view {
            View::Run { .. } => self.runner.help(sys),
            _ => None,
        }
    }

    fn clear(&mut self, sys: &mut System) -> bool {
        // Shift+Esc puts a script's form back to its defaults.
        matches!(self.view, View::Run { .. }) && self.runner.asking() && self.runner.clear(sys)
    }

    fn insert(&mut self, text: &str) -> Option<AppAction> {
        match &self.view {
            View::Edit => self.editor.insert(text),
            View::Run { .. } => self.runner.insert(text),
            _ => None,
        }
    }

    fn toolbox(&mut self, sys: &System) -> Option<Toolbox> {
        match self.view {
            View::Edit | View::Run { .. } => self.runner.toolbox(sys),
            _ => None,
        }
    }

    fn tick(&mut self, sys: &mut System) -> AppAction {
        if matches!(self.view, View::Catalog) {
            // Programs made or removed elsewhere (Shell, Editor, Files) show up.
            let before = self.files.clone();
            self.refresh();
            return if self.files != before { AppAction::Redraw } else { AppAction::None };
        }
        self.runner.tick(sys)
    }

    fn cancel_shift(&mut self, sys: &mut System) {
        if matches!(self.view, View::Run { .. }) {
            self.runner.cancel_shift(sys);
        } else {
            let _ = self.handle(Event::Key { key: Key::Shift, pressed: true }, sys);
        }
    }

    fn busy(&self) -> bool {
        self.runner.busy()
    }

    fn interrupt(&mut self, sys: &mut System) -> bool {
        self.runner.interrupt(sys)
    }

    fn draw(&self, fb: &mut Framebuffer, sys: &System) {
        match &self.view {
            View::Edit => return self.editor.draw(fb, sys),
            View::Snip(p) | View::Actions(p) => {
                self.editor.draw(fb, sys);
                return p.draw(fb, sys);
            }
            View::Run { .. } => return self.runner.draw(fb, sys),
            _ => {}
        }
        let t = sys.theme;
        let _ = fb.clear(t.paper);
        let small = MonoTextStyle::new(LABEL, t.muted);
        let top = CONTENT.top_left.y;
        text(fb, &format!("Programs in {PROGRAMS}"), Point::new(6, top + 3), small);
        if self.files.is_empty() {
            text(fb, "None yet: new makes one from a template.", Point::new(6, LIST_TOP + 2), small);
        }
        let first = self.sel.saturating_sub(SHOWN - 1);
        for (k, (name, lines)) in self.files.iter().enumerate().skip(first).take(SHOWN) {
            let y = LIST_TOP + (k - first) as i32 * ROW;
            let on = k == self.sel;
            if on {
                fill_rect(fb, Rectangle::new(Point::new(0, y - 1), Size::new(WIDTH_I as u32, ROW as u32)), t.sel);
            }
            let ink = if on { t.sel_ink } else { t.ink };
            if let Some(c) = prisme_ui::menu::label(k) {
                text(
                    fb,
                    &format!("{c}"),
                    Point::new(4, y + 1),
                    MonoTextStyle::new(LABEL, if on { ink } else { t.muted }),
                );
            }
            text(fb, name.trim_end_matches(".py"), Point::new(16, y), MonoTextStyle::new(BODY, ink));
            let info = format!("{lines} line{}", if *lines == 1 { "" } else { "s" });
            let st = MonoTextStyle::new(LABEL, if on { ink } else { t.muted });
            text(fb, &info, Point::new(WIDTH_I - 6 - text_width(&info, st), y + 1), st);
        }
        // Bottom: the name being typed, a question, or a message.
        let y = NAME_Y;
        let band = Rectangle::new(Point::new(0, y - 2), Size::new(WIDTH_I as u32, ROW as u32 + 4));
        match &self.view {
            View::NewName(inp) => {
                fill_rect(fb, band, t.paper);
                draw_line(fb, inp, "Name:", y, sys);
            }
            View::Delete(name) => {
                fill_rect(fb, band, t.paper);
                let q = format!("Delete {name}? Enter: yes, Esc: no");
                text(fb, &q, Point::new(6, y + 2), MonoTextStyle::new(LABEL, t.accent));
            }
            View::NewTemplate(_, p) => p.draw(fb, sys),
            _ => {
                if let Some(m) = &self.message {
                    text(fb, m, Point::new(6, y + 2), MonoTextStyle::new(LABEL, t.accent));
                }
            }
        }
    }
}

impl Program {
    /// The name typed for a new program: check it, then choose a template.
    fn softkey_name(&mut self, typed: &str) -> AppAction {
        match file_name(typed) {
            Ok(name) if self.files.iter().any(|f| f.0 == name) => {
                self.message = Some(format!("{name} exists: choose another name."));
                self.back_to_catalog();
            }
            Ok(name) => {
                let items = TEMPLATES.iter().enumerate().map(|(i, (n, _))| (String::from(*n), i.to_string())).collect();
                let title = format!("Start {name} from");
                self.view = View::NewTemplate(name, Picker::new(&title, items, ""));
            }
            Err(e) => self.message = Some(e.into()),
        }
        AppAction::Redraw
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_error_lines() {
        assert_eq!(file_name("quad"), Ok("quad.py".into()));
        assert_eq!(file_name(" game_2.py "), Ok("game_2.py".into()));
        assert!(file_name("2fast").is_err() && file_name("a b").is_err() && file_name("").is_err());
        assert_eq!(error_line("NameError: name 'y' is not defined (line 3)"), Some(3));
        assert_eq!(error_line("ZeroDivisionError: division by zero"), None);
        assert_eq!(error_line("ValueError: f(line 2) (line 7)"), Some(7));
    }
}
