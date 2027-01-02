//! Editor: text for notes and programs, on the session's files (the same ones Shell and Files
//! see).
//!
//! Typing follows every text entry's rules (Alpha, Shift, Shift+Alpha: [`prisme_ui::input`]). Enter breaks the line,
//! Backspace deletes (Shift+Backspace: the character after), arrows move. Soft keys: open, save,
//! save as, new, close. Leaving or opening another file with unsaved changes asks first. Touch:
//! tap to place the cursor, drag to scroll.
//!
//! **Selection and clipboard** ([`prisme_ui::clipboard`]): Shift+arrows select (←→ a character,
//! ↑↓ a line); then the arrows alone go on, and Shift+←→ take the selection to the line's start
//! or end, Shift+↑↓ a page. Typing (or Enter) replaces the selection, Backspace deletes it, Esc
//! ends it, the cursor staying where it is (Shift+→, Shift+→, Esc: the end of the line).
//! Shift+Help cuts, Shift+View copies (with nothing selected: the whole line), Shift+Menu pastes,
//! lines and all; each is one undo step.
//!
//! For code ([`Editor::for_code`], the Program app; `editor/code.rs`): Python is coloured, names
//! complete as they are typed, a hint shows a call's arguments, brackets and quotes close
//! themselves, Enter keeps the indentation (one level more after a `:`, one less after
//! `return`), Backspace in the indentation removes a level; undo and redo, find, go to line,
//! comment, duplicate and move lines.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

use embedded_graphics::mono_font::MonoTextStyle;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::{Line, PrimitiveStyle, Rectangle};
use prisme_fs::{Fs, SharedFs};
use prisme_hal::{Event, Framebuffer, Key, TouchPhase};
use prisme_ui::font::{BODY, LABEL};
use prisme_ui::input::{draw_line, modifier_key, tap_line, typed_text, Alpha, Input, TextInput};
use prisme_ui::{fill_rect, text, text_width, App, AppAction, System, CONTENT, WIDTH_I};

mod code;
use code::{Popup, Snap};

const HOME: &str = "/home/user";
const TOP: i32 = CONTENT.top_left.y;
const LINE_H: i32 = prisme_ui::font::ROW;
const TEXT_TOP: i32 = TOP + prisme_ui::font::LROW + 5;
const ROWS: usize = ((CONTENT.size.height as i32 - prisme_ui::font::LROW - 6) / LINE_H) as usize;
const CHAR_W: i32 = prisme_ui::font::MONO_W;
/// The bottom line: a prompt, a question or a message.
const PROMPT_Y: i32 = TOP + CONTENT.size.height as i32 - prisme_ui::font::ROW - 4;

/// A tap on the prompt line puts the cursor where it lands.
fn tap_prompt(inp: &mut TextInput, prefix: &str, x: u16, y: u16) -> AppAction {
    if !(PROMPT_Y - 2..PROMPT_Y + prisme_ui::font::ROW + 2).contains(&(y as i32)) {
        return AppAction::None;
    }
    tap_line(inp, prefix, x as i32);
    AppAction::Redraw
}

/// What to do once unsaved changes are dealt with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum After {
    Exit,
    Open,
    New,
}

enum Mode {
    Edit,
    Open {
        files: Vec<String>,
        sel: usize,
    },
    SaveAs(TextInput),
    Discard(After),
    /// Typing what to find (code mode).
    Find(TextInput),
    /// Typing a line number (code mode).
    GoTo(TextInput),
}

pub struct Editor {
    fs: SharedFs,
    path: Option<String>,
    lines: Vec<String>,
    row: usize,
    col: usize,
    top: usize,
    left: usize,
    alpha: Alpha,
    shift: bool,
    dirty: bool,
    mode: Mode,
    message: Option<String>,
    drag: Option<u16>,
    /// Python indentation on Enter.
    code: bool,
    /// A line shown in the accent colour (where an error is), until the next key.
    marked: Option<usize>,
    /// Before each change, for undo; and what undo took back, for redo.
    undo: Vec<Snap>,
    redo: Vec<Snap>,
    /// The last change was typing on this line: more typing joins the same undo step.
    typing_on: Option<usize>,
    /// Completion and the call hint (code mode).
    popup: Popup,
    /// What was last found, and where it is shown (row, col, chars) until the next key.
    find: String,
    found: Option<(usize, usize, usize)>,
    /// Where the selection started (row, column), while selecting; it runs to the cursor.
    anchor: Option<(usize, usize)>,
}

/// Every file under `dir`, as paths relative to it.
fn walk(fs: &dyn Fs, dir: &str, prefix: &str, out: &mut Vec<String>) {
    for e in fs.list(dir).unwrap_or_default() {
        let rel = if prefix.is_empty() { e.name.clone() } else { format!("{prefix}/{}", e.name) };
        if e.dir {
            walk(fs, &format!("{dir}/{}", e.name), &rel, out);
        } else {
            out.push(rel);
        }
    }
}

impl Editor {
    /// An empty, unnamed document on the session's filesystem.
    pub fn new(fs: SharedFs) -> Self {
        Editor {
            fs,
            path: None,
            lines: vec![String::new()],
            row: 0,
            col: 0,
            top: 0,
            left: 0,
            alpha: Alpha::Off,
            shift: false,
            dirty: false,
            mode: Mode::Edit,
            message: None,
            drag: None,
            code: false,
            marked: None,
            undo: Vec::new(),
            redo: Vec::new(),
            typing_on: None,
            popup: Popup::default(),
            find: String::new(),
            found: None,
            anchor: None,
        }
    }

    /// For programs: Enter indents as Python wants.
    pub fn for_code(fs: SharedFs) -> Self {
        Editor { code: true, ..Editor::new(fs) }
    }

    /// Put the cursor on line `row` (0-based), after its indentation, and mark it.
    pub fn go_to(&mut self, row: usize) {
        self.row = row.min(self.lines.len() - 1);
        self.col = self.lines[self.row].chars().take_while(|c| *c == ' ').count();
        self.marked = Some(self.row);
        self.keep_visible();
    }

    /// A message on the bottom line, until the next key.
    pub fn say(&mut self, message: &str) {
        self.message = Some(message.into());
    }

    /// Save to the file's own path. False if it has none or saving failed.
    pub fn save_now(&mut self) -> bool {
        match self.path.clone() {
            Some(p) => !self.dirty || self.save_to(&p),
            None => false,
        }
    }

    /// Type `s` at the cursor; its lines after the first get the current line's indentation.
    fn insert_block(&mut self, s: &str) {
        let indent: String = self.lines[self.row].chars().take_while(|c| *c == ' ').collect();
        for (i, part) in s.split('\n').enumerate() {
            if i > 0 {
                self.newline_plain();
                self.insert_str(&indent);
            }
            self.insert_str(part);
        }
    }

    pub fn text(&self) -> String {
        self.lines.join("\n")
    }

    /// The selection, start and end (row, column), in order; `None` without one. Kept inside
    /// the text, whatever changed it.
    fn selection(&self) -> Option<((usize, usize), (usize, usize))> {
        let (ar, ac) = self.anchor?;
        let ar = ar.min(self.lines.len() - 1);
        let a = (ar, ac.min(self.lines[ar].chars().count()));
        let c = (self.row, self.col);
        Some(if a <= c { (a, c) } else { (c, a) })
    }

    /// The text selected ("" without a selection), lines joined with `\n`.
    pub fn selected(&self) -> String {
        let Some(((r0, c0), (r1, c1))) = self.selection() else { return String::new() };
        let mut out = String::new();
        for (r, line) in self.lines.iter().enumerate().take(r1 + 1).skip(r0) {
            let from = if r == r0 { c0 } else { 0 };
            let to = if r == r1 { c1 } else { line.chars().count() };
            out.extend(line.chars().skip(from).take(to.saturating_sub(from)));
            if r < r1 {
                out.push('\n');
            }
        }
        out
    }

    /// Delete what is selected, the cursor at its start. False: nothing was selected.
    fn delete_selection(&mut self) -> bool {
        let Some(((r0, c0), (r1, c1))) = self.selection() else { return false };
        self.anchor = None;
        if (r0, c0) == (r1, c1) {
            return false;
        }
        let tail: String = self.lines[r1].chars().skip(c1).collect();
        let head: String = self.lines[r0].chars().take(c0).collect();
        self.lines.drain(r0 + 1..=r1);
        self.lines[r0] = head + &tail;
        self.row = r0;
        self.col = c0;
        self.dirty = true;
        true
    }

    /// Put `s` at the cursor as it is, line breaks and all; the cursor goes after it.
    fn paste_text(&mut self, s: &str) {
        let s = s.replace('\r', "");
        for (i, part) in s.split('\n').enumerate() {
            if i > 0 {
                self.newline_plain();
            }
            let at = self.byte(self.col);
            self.lines[self.row].insert_str(at, part);
            self.col += part.chars().count();
        }
        self.dirty = true;
    }

    /// A clipboard command (Shift+Help, Shift+View, Shift+Menu) while editing the text.
    fn clip_edit(&mut self, op: prisme_ui::clipboard::Clip, sys: &mut System) -> bool {
        use prisme_ui::clipboard::Clip;
        let picked = self.selection().is_some_and(|(a, b)| a != b);
        match op {
            Clip::Copy | Clip::Cut => {
                // Nothing selected: the whole line (cut takes the line away).
                let s = if picked { self.selected() } else { self.lines[self.row].clone() };
                if s.is_empty() && !(op == Clip::Cut && self.lines.len() > 1) {
                    self.anchor = None;
                    return false;
                }
                sys.clipboard = s;
                if op == Clip::Cut {
                    self.checkpoint(false);
                    if picked {
                        self.delete_selection();
                    } else if self.lines.len() > 1 {
                        self.lines.remove(self.row);
                        self.row = self.row.min(self.lines.len() - 1);
                        self.col = 0;
                        self.dirty = true;
                    } else {
                        self.lines[0].clear();
                        self.col = 0;
                        self.dirty = true;
                    }
                }
                self.anchor = None;
            }
            Clip::Paste if sys.clipboard.is_empty() => return false,
            Clip::Paste => {
                self.checkpoint(false);
                self.delete_selection();
                let s = sys.clipboard.clone();
                self.paste_text(&s);
            }
        }
        self.typing_on = None;
        self.col = self.col.min(self.line_len());
        self.keep_visible();
        self.update_popup(false);
        true
    }

    pub fn path(&self) -> Option<&str> {
        self.path.as_deref()
    }

    pub fn is_dirty(&self) -> bool {
        self.dirty
    }

    pub fn cursor(&self) -> (usize, usize) {
        (self.row, self.col)
    }

    pub fn message(&self) -> Option<&str> {
        self.message.as_deref()
    }

    /// Open `path` (absolute). Replaces the document without asking.
    pub fn open_path(&mut self, path: &str) {
        let read = self.fs.borrow().read(path);
        match read {
            Ok(data) => {
                self.lines = data.split('\n').map(String::from).collect();
                if self.lines.len() > 1 && self.lines.last().is_some_and(String::is_empty) && data.ends_with('\n') {
                    self.lines.pop();
                }
                self.path = Some(path.into());
                self.anchor = None;
                self.row = 0;
                self.col = 0;
                self.top = 0;
                self.left = 0;
                self.dirty = false;
                self.undo.clear();
                self.redo.clear();
                self.typing_on = None;
            }
            Err(e) => self.message = Some(format!("{path}: {e}")),
        }
    }

    fn save_to(&mut self, path: &str) -> bool {
        let data = format!("{}\n", self.text());
        let written = self.fs.borrow_mut().write(path, &data, false);
        match written {
            Ok(()) => {
                self.path = Some(path.into());
                self.dirty = false;
                self.message =
                    Some(format!("saved {}", path.strip_prefix(HOME).map_or(path, |p| p.trim_start_matches('/'))));
                true
            }
            Err(e) => {
                self.message = Some(format!("{path}: {e}"));
                false
            }
        }
    }

    fn save(&mut self) {
        match self.path.clone() {
            Some(p) => {
                self.save_to(&p);
            }
            None => self.mode = Mode::SaveAs(TextInput::new()),
        }
    }

    fn line_len(&self) -> usize {
        self.lines[self.row].chars().count()
    }

    /// Byte offset of character `col` in the current line.
    fn byte(&self, col: usize) -> usize {
        self.lines[self.row].char_indices().nth(col).map_or(self.lines[self.row].len(), |(i, _)| i)
    }

    fn insert_str(&mut self, s: &str) {
        let at = self.byte(self.col);
        self.lines[self.row].insert_str(at, s);
        // "sin()" and "()" leave the cursor inside the brackets.
        let n = s.chars().count();
        self.col += if s.ends_with("()") { n - 1 } else { n };
        self.dirty = true;
    }

    fn newline(&mut self) {
        let before: String = self.lines[self.row].chars().take(self.col).collect();
        self.newline_plain();
        if self.code {
            // The same indentation, one level more after a ':' (def, if, for...), one less
            // after return, pass, break...
            let n = Editor::indent_after(&before);
            self.insert_str(&" ".repeat(n));
        }
    }

    fn newline_plain(&mut self) {
        let at = self.byte(self.col);
        let rest = self.lines[self.row].split_off(at);
        self.lines.insert(self.row + 1, rest);
        self.row += 1;
        self.col = 0;
        self.dirty = true;
    }

    fn backspace(&mut self, forward: bool) {
        if forward {
            if self.col < self.line_len() {
                let at = self.byte(self.col);
                self.lines[self.row].remove(at);
            } else if self.row + 1 < self.lines.len() {
                let next = self.lines.remove(self.row + 1);
                self.lines[self.row].push_str(&next);
            } else {
                return;
            }
        } else if self.col > 0 {
            self.col -= 1;
            let at = self.byte(self.col);
            self.lines[self.row].remove(at);
        } else if self.row > 0 {
            let cur = self.lines.remove(self.row);
            self.row -= 1;
            self.col = self.line_len();
            self.lines[self.row].push_str(&cur);
        } else {
            return;
        }
        self.dirty = true;
    }

    fn keep_visible(&mut self) {
        if self.row < self.top {
            self.top = self.row;
        }
        if self.row >= self.top + ROWS {
            self.top = self.row + 1 - ROWS;
        }
        let cols = ((WIDTH_I - self.gutter() - 4) / CHAR_W) as usize;
        if self.col < self.left {
            self.left = self.col.saturating_sub(4);
        }
        if self.col >= self.left + cols {
            self.left = self.col + 5 - cols;
        }
    }

    fn gutter(&self) -> i32 {
        let digits = format!("{}", self.lines.len()).len().max(2) as i32;
        digits * CHAR_W + 8
    }

    fn after(&mut self, a: After) -> AppAction {
        match a {
            After::Exit => return AppAction::Exit,
            After::Open => {
                let mut files = Vec::new();
                walk(&*self.fs.borrow(), HOME, "", &mut files);
                files.sort();
                self.mode = Mode::Open { files, sel: 0 };
            }
            After::New => {
                *self = Editor::new(self.fs.clone());
            }
        }
        AppAction::Redraw
    }

    /// Run `a`, asking first when there are unsaved changes.
    fn guarded(&mut self, a: After) -> AppAction {
        if self.dirty {
            self.mode = Mode::Discard(a);
            AppAction::Redraw
        } else {
            self.after(a)
        }
    }

    /// The cursor one step by an arrow: ←→ a character (across lines), ↑↓ a line.
    fn step(&mut self, key: Key) {
        match key {
            Key::Left => {
                if self.col > 0 {
                    self.col -= 1;
                } else if self.row > 0 {
                    self.row -= 1;
                    self.col = self.line_len();
                }
            }
            Key::Right => {
                if self.col < self.line_len() {
                    self.col += 1;
                } else if self.row + 1 < self.lines.len() {
                    self.row += 1;
                    self.col = 0;
                }
            }
            Key::Up => self.row = self.row.saturating_sub(1),
            _ => self.row = (self.row + 1).min(self.lines.len() - 1),
        }
    }

    fn key_edit(&mut self, key: Key) -> AppAction {
        if modifier_key(key, &mut self.alpha, &mut self.shift) {
            return AppAction::Redraw;
        }
        if self.code {
            if let Some(a) = self.popup_key(key) {
                return a;
            }
        }
        let shift = core::mem::replace(&mut self.shift, false);
        let arrow = matches!(key, Key::Left | Key::Right | Key::Up | Key::Down);
        if arrow && (shift || self.anchor.is_some()) {
            // Selecting: Shift and an arrow start it, the arrows go on; Shift+arrow while
            // selecting goes to the line's start or end, or a page.
            let jump = shift && self.anchor.is_some();
            self.anchor.get_or_insert((self.row, self.col));
            match key {
                Key::Left if jump => self.col = 0,
                Key::Right if jump => self.col = self.line_len(),
                Key::Up if jump => self.row = self.row.saturating_sub(ROWS),
                Key::Down if jump => self.row = (self.row + ROWS).min(self.lines.len() - 1),
                _ => self.step(key),
            }
            self.popup.hide();
            self.col = self.col.min(self.line_len());
            self.keep_visible();
            return AppAction::Redraw;
        }
        if self.anchor.is_some() {
            match key {
                Key::Esc => {
                    self.anchor = None;
                    return AppAction::Redraw;
                }
                // Backspace deletes the selection; Enter takes its place.
                Key::Backspace | Key::Enter if self.selection().is_some_and(|(a, b)| a != b) => {
                    self.checkpoint(false);
                    self.delete_selection();
                    if key == Key::Enter {
                        self.newline();
                    }
                    self.typing_on = None;
                    self.keep_visible();
                    self.update_popup(false);
                    return AppAction::Redraw;
                }
                Key::Backspace | Key::Enter => self.anchor = None,
                _ => {}
            }
        }
        match key {
            Key::Enter => {
                self.checkpoint(false);
                self.newline();
            }
            Key::Backspace => {
                self.checkpoint(true);
                if self.code && !shift {
                    self.code_backspace();
                } else {
                    self.backspace(shift);
                }
            }
            Key::Left | Key::Right | Key::Up | Key::Down => self.step(key),
            Key::Esc => return self.guarded(After::Exit),
            Key::Paren if !shift && self.alpha == Alpha::Off && !self.selection().is_some_and(|(a, b)| a != b) => {
                // A bracket left open: the bracket key closes it, or steps over its ")"
                // (prisme_ui::brackets, as in every text entry).
                use prisme_ui::brackets::{self, BracketKey, Syntax};
                let syntax = if self.code { Syntax::Python } else { Syntax::Plain };
                self.anchor = None;
                self.checkpoint(false);
                match brackets::on_lines(&self.lines, self.row, self.col, syntax) {
                    BracketKey::Close => self.insert_str(")"),
                    BracketKey::StepOver => self.col += 1,
                    BracketKey::Pair => self.insert_str("()"),
                }
                self.keep_visible();
                self.update_popup(true);
                return AppAction::Redraw;
            }
            _ => {
                self.shift = shift;
                match typed_text(key, &mut self.alpha, &mut self.shift) {
                    Some(t) => {
                        // A space or a bracket ends the undo step a word makes; so does typing
                        // over a selection (one step: what was selected comes back).
                        let over = self.selection().is_some_and(|(a, b)| a != b);
                        self.checkpoint(!over && t.chars().all(|c| c.is_alphanumeric() || c == '_'));
                        self.delete_selection();
                        if self.code {
                            self.type_code(&t);
                        } else {
                            self.insert_str(&t);
                        }
                        self.col = self.col.min(self.line_len());
                        self.keep_visible();
                        self.update_popup(true);
                        return AppAction::Redraw;
                    }
                    None => return AppAction::None,
                }
            }
        }
        if !matches!(key, Key::Backspace) {
            self.typing_on = None;
        }
        self.col = self.col.min(self.line_len());
        self.keep_visible();
        self.update_popup(matches!(key, Key::Backspace));
        AppAction::Redraw
    }
}

impl App for Editor {
    fn name(&self) -> &str {
        "Editor"
    }

    fn clip(&mut self, op: prisme_ui::clipboard::Clip, sys: &mut System) -> bool {
        match &mut self.mode {
            Mode::Edit => self.clip_edit(op, sys),
            Mode::SaveAs(t) | Mode::Find(t) | Mode::GoTo(t) => t.clip(op, sys),
            _ => false,
        }
    }

    fn alpha(&self) -> Alpha {
        match &self.mode {
            Mode::Edit => self.alpha,
            Mode::SaveAs(t) | Mode::Find(t) | Mode::GoTo(t) => t.alpha,
            _ => Alpha::Off,
        }
    }

    fn shift(&self) -> Option<bool> {
        match &self.mode {
            Mode::Edit => Some(self.shift),
            Mode::SaveAs(t) | Mode::Find(t) | Mode::GoTo(t) => Some(t.shift),
            _ => None,
        }
    }

    fn softkeys(&self, _: &System) -> [&str; 6] {
        match self.mode {
            Mode::Edit => ["open", "save", "save as", "new", "", "close"],
            Mode::Open { .. } => ["", "", "", "", "cancel", "open"],
            Mode::SaveAs(_) => ["", "", "", "", "cancel", "save"],
            Mode::Find(_) | Mode::GoTo(_) => ["", "", "", "", "cancel", "OK"],
            Mode::Discard(_) => ["", "", "", "save", "keep", "discard"],
        }
    }

    fn handle(&mut self, ev: Event, sys: &mut System) -> AppAction {
        if let Event::Key { pressed: true, .. } = ev {
            self.message = None;
            self.marked = None;
            self.found = None;
        }
        match (&mut self.mode, ev) {
            (Mode::Edit, Event::Key { key, pressed: true }) => self.key_edit(key),
            (Mode::Edit, Event::Touch { x, y, phase }) => match phase {
                TouchPhase::Down => {
                    self.drag = Some(y);
                    AppAction::None
                }
                TouchPhase::Move => {
                    let Some(ly) = self.drag else { return AppAction::None };
                    let rows = (ly as i32 - y as i32) / LINE_H;
                    if rows == 0 {
                        return AppAction::None;
                    }
                    let max = self.lines.len().saturating_sub(ROWS);
                    self.top = (self.top as i32 + rows).clamp(0, max as i32) as usize;
                    self.drag = Some((ly as i32 - rows * LINE_H) as u16);
                    // Mark the drag so the lift is not a tap.
                    self.message = None;
                    AppAction::Redraw
                }
                TouchPhase::Up => {
                    if let Some(a) = self.popup_tap(x as i32, y as i32) {
                        self.drag = None;
                        return a;
                    }
                    let was_drag = self.drag.take().is_some_and(|ly| ly != y);
                    let row = (y as i32 - TEXT_TOP) / LINE_H;
                    if was_drag || row < 0 {
                        return AppAction::None;
                    }
                    self.anchor = None;
                    self.row = (self.top + row as usize).min(self.lines.len() - 1);
                    let col = ((x as i32 - self.gutter() - 2 + CHAR_W / 2) / CHAR_W).max(0) as usize;
                    self.col = (self.left + col).min(self.line_len());
                    self.typing_on = None;
                    self.update_popup(false);
                    AppAction::Redraw
                }
            },
            (Mode::Open { files, sel }, Event::Key { key, pressed: true }) => {
                match key {
                    Key::Up if !files.is_empty() => *sel = (*sel + files.len() - 1) % files.len(),
                    Key::Down if !files.is_empty() => *sel = (*sel + 1) % files.len(),
                    Key::Enter => {
                        if let Some(f) = files.get(*sel).cloned() {
                            self.mode = Mode::Edit;
                            self.open_path(&format!("{HOME}/{f}"));
                        }
                    }
                    Key::Esc => self.mode = Mode::Edit,
                    _ => return AppAction::None,
                }
                AppAction::Redraw
            }
            (Mode::Open { files, sel }, Event::Touch { y, phase: TouchPhase::Up, .. }) => {
                let row = (y as i32 - TEXT_TOP) / 14;
                if row >= 0 && (row as usize) < files.len() {
                    if row as usize == *sel {
                        let f = files[*sel].clone();
                        self.mode = Mode::Edit;
                        self.open_path(&format!("{HOME}/{f}"));
                    } else {
                        *sel = row as usize;
                    }
                }
                AppAction::Redraw
            }
            (Mode::SaveAs(inp), Event::Key { key, pressed: true }) => {
                if key == Key::Esc && !inp.selecting() {
                    self.mode = Mode::Edit;
                    return AppAction::Redraw;
                }
                match inp.key(key) {
                    Input::Submit(name) => {
                        let name = name.trim().trim_start_matches('/').to_string();
                        self.mode = Mode::Edit;
                        if name.is_empty() {
                            self.message = Some("give the file a name".into());
                        } else {
                            self.save_to(&format!("{HOME}/{name}"));
                        }
                        AppAction::Redraw
                    }
                    Input::Changed => AppAction::Redraw,
                    Input::Unhandled(_) => AppAction::None,
                }
            }
            (Mode::Find(_) | Mode::GoTo(_), Event::Key { key, pressed: true }) => self.prompt_key(key),
            // On the line being typed: the cursor goes where the tap lands.
            (Mode::Find(inp), Event::Touch { x, y, phase: TouchPhase::Up }) => tap_prompt(inp, "Find:", x, y),
            (Mode::GoTo(inp), Event::Touch { x, y, phase: TouchPhase::Up }) => tap_prompt(inp, "Go to line:", x, y),
            (Mode::SaveAs(inp), Event::Touch { x, y, phase: TouchPhase::Up }) => tap_prompt(inp, "save as ~/", x, y),
            (Mode::Discard(a), Event::Key { key, pressed: true }) => {
                let a = *a;
                match key {
                    Key::Enter => {
                        self.mode = Mode::Edit;
                        self.dirty = false;
                        self.after(a)
                    }
                    Key::Esc => {
                        self.mode = Mode::Edit;
                        AppAction::Redraw
                    }
                    _ => {
                        let _ = sys;
                        AppAction::None
                    }
                }
            }
            _ => AppAction::None,
        }
    }

    fn softkey(&mut self, index: usize, sys: &mut System) -> AppAction {
        self.message = None;
        match (&self.mode, index) {
            (Mode::Edit, 0) => self.guarded(After::Open),
            (Mode::Edit, 1) => {
                self.save();
                AppAction::Redraw
            }
            (Mode::Edit, 2) => {
                let mut inp = TextInput::new();
                if let Some(p) = &self.path {
                    inp.set(p.strip_prefix(HOME).map_or(p.as_str(), |r| r.trim_start_matches('/')));
                }
                self.mode = Mode::SaveAs(inp);
                AppAction::Redraw
            }
            (Mode::Edit, 3) => self.guarded(After::New),
            (Mode::Edit, 5) => self.guarded(After::Exit),
            (Mode::Open { .. } | Mode::SaveAs(_) | Mode::Find(_) | Mode::GoTo(_), 4) => {
                self.mode = Mode::Edit;
                AppAction::Redraw
            }
            (Mode::Open { .. } | Mode::SaveAs(_) | Mode::Find(_) | Mode::GoTo(_), 5) => {
                self.handle(Event::Key { key: Key::Enter, pressed: true }, sys)
            }
            (Mode::Discard(a), 3) => {
                let a = *a;
                self.mode = Mode::Edit;
                self.save();
                if !self.dirty {
                    return self.after(a);
                }
                AppAction::Redraw
            }
            (Mode::Discard(_), 4) => self.handle(Event::Key { key: Key::Esc, pressed: true }, sys),
            (Mode::Discard(_), 5) => self.handle(Event::Key { key: Key::Enter, pressed: true }, sys),
            _ => AppAction::None,
        }
    }

    fn insert(&mut self, text: &str) -> Option<AppAction> {
        if !matches!(self.mode, Mode::Edit) {
            return None;
        }
        if !text.is_empty() {
            self.checkpoint(false);
            self.delete_selection();
        }
        if text.contains('\n') {
            self.insert_block(text);
            self.keep_visible();
        } else if !text.is_empty() {
            if self.code {
                self.type_code(text);
            } else {
                self.insert_str(text);
            }
            self.keep_visible();
        }
        // A name or a dot from the Toolbox may pop the list up too.
        self.update_popup(!text.contains('\n'));
        Some(AppAction::Redraw)
    }

    fn draw(&self, fb: &mut Framebuffer, sys: &System) {
        let t = sys.theme;
        let _ = fb.clear(t.paper);
        let small = MonoTextStyle::new(LABEL, t.muted);
        let hair = PrimitiveStyle::with_stroke(t.hair, 1);

        // Header: file name (* when changed), line:column.
        let name = match &self.path {
            Some(p) => p.strip_prefix(HOME).map_or(p.as_str(), |r| r.trim_start_matches('/')).to_string(),
            None => "untitled".into(),
        };
        let head = format!("{name}{}", if self.dirty { " *" } else { "" });
        text(fb, &head, Point::new(6, TOP + 3), MonoTextStyle::new(LABEL, t.ink));
        let pos = format!("{}:{}  {}", self.row + 1, self.col + 1, mode_label(self.alpha, self.shift));
        text(fb, pos.trim_end(), Point::new(WIDTH_I - 6 - text_width(pos.trim_end(), small), TOP + 3), small);
        let _ =
            Line::new(Point::new(0, TEXT_TOP - 2), Point::new(WIDTH_I - 1, TEXT_TOP - 2)).into_styled(hair).draw(fb);

        if let Mode::Open { files, sel } = &self.mode {
            text(fb, "Open a file from your home folder:", Point::new(6, TEXT_TOP + 1), small);
            if files.is_empty() {
                text(fb, "(no files yet)", Point::new(6, TEXT_TOP + 16), small);
            }
            for (k, f) in files.iter().enumerate().take(12) {
                let y = TEXT_TOP + 14 + k as i32 * 14;
                let on = k == *sel;
                if on {
                    fill_rect(
                        fb,
                        Rectangle::new(
                            Point::new(0, y - 1),
                            Size::new(WIDTH_I as u32, prisme_ui::font::ROW as u32 + 1),
                        ),
                        t.sel,
                    );
                }
                text(fb, f, Point::new(10, y), MonoTextStyle::new(BODY, if on { t.sel_ink } else { t.ink }));
            }
            return;
        }

        let gutter = self.gutter();
        let _ =
            Line::new(Point::new(gutter - 3, TEXT_TOP - 2), Point::new(gutter - 3, TOP + CONTENT.size.height as i32))
                .into_styled(hair)
                .draw(fb);
        let ink = MonoTextStyle::new(prisme_ui::font::CODE, t.ink);
        let cols = ((WIDTH_I - gutter - 4) / CHAR_W) as usize;
        // Where the first line shown starts: inside a triple-quoted string or not.
        let mut state = if self.code { self.state_at(self.top) } else { Default::default() };
        for (k, l) in self.lines.iter().enumerate().skip(self.top).take(ROWS) {
            let y = TEXT_TOP + (k - self.top) as i32 * LINE_H;
            if self.marked == Some(k) {
                let band = Rectangle::new(
                    Point::new(gutter - 2, y - 1),
                    Size::new((WIDTH_I - gutter + 2) as u32, LINE_H as u32),
                );
                fill_rect(fb, band, t.hair);
            }
            let n = format!("{}", k + 1);
            let num = if self.marked == Some(k) { MonoTextStyle::new(LABEL, t.accent) } else { small };
            text(fb, &n, Point::new(gutter - 6 - text_width(&n, small), y), num);
            if let Some((_, fc, n)) = self.found.filter(|f| f.0 == k && f.1 >= self.left) {
                let x = gutter + 2 + (fc - self.left) as i32 * CHAR_W;
                let r = Rectangle::new(Point::new(x, y - 1), Size::new((n as i32 * CHAR_W) as u32, LINE_H as u32));
                fill_rect(fb, r, t.hair);
            }
            if self.code {
                state = self.draw_code_line(fb, l, state, Point::new(gutter + 2, y), cols, sys);
            } else {
                let shown: String = l.chars().skip(self.left).take(cols).collect();
                text(fb, &shown, Point::new(gutter + 2, y), ink);
            }
            if let Some(((r0, c0), (r1, c1))) = self.selection().filter(|_| matches!(self.mode, Mode::Edit)) {
                // The selected characters on the selection colour; a selected line break is
                // one cell after the line.
                if (r0..=r1).contains(&k) {
                    let len = l.chars().count();
                    let from = if k == r0 { c0 } else { 0 };
                    let to = if k == r1 { c1 } else { len + 1 };
                    let (a, b) = (from.max(self.left), to.min(self.left + cols));
                    if a < b {
                        let x = gutter + 2 + (a - self.left) as i32 * CHAR_W;
                        let w = (b - a) as i32 * CHAR_W;
                        fill_rect(fb, Rectangle::new(Point::new(x, y - 1), Size::new(w as u32, LINE_H as u32)), t.sel);
                        let picked: String = l.chars().skip(a).take(b - a).collect();
                        text(fb, &picked, Point::new(x, y), MonoTextStyle::new(prisme_ui::font::CODE, t.sel_ink));
                    }
                }
            }
            if k == self.row && matches!(self.mode, Mode::Edit | Mode::Discard(_) | Mode::Find(_) | Mode::GoTo(_)) {
                let cx = gutter + 2 + (self.col.saturating_sub(self.left)) as i32 * CHAR_W;
                fill_rect(
                    fb,
                    Rectangle::new(Point::new(cx, y - 1), Size::new(1, prisme_ui::font::CH as u32 + 1)),
                    t.accent,
                );
            }
        }

        if self.code && matches!(self.mode, Mode::Edit) {
            self.draw_popup(fb, sys);
        }

        // Bottom: a prompt, a question or a message.
        let y = PROMPT_Y;
        match &self.mode {
            Mode::Find(inp) | Mode::GoTo(inp) => {
                fill_rect(
                    fb,
                    Rectangle::new(Point::new(0, y - 2), Size::new(WIDTH_I as u32, prisme_ui::font::ROW as u32 + 4)),
                    t.paper,
                );
                let _ = Line::new(Point::new(0, y - 3), Point::new(WIDTH_I - 1, y - 3)).into_styled(hair).draw(fb);
                let prefix = if matches!(self.mode, Mode::Find(_)) { "Find:" } else { "Go to line:" };
                draw_line(fb, inp, prefix, y, sys);
            }
            Mode::SaveAs(inp) => {
                fill_rect(
                    fb,
                    Rectangle::new(Point::new(0, y - 2), Size::new(WIDTH_I as u32, prisme_ui::font::ROW as u32 + 4)),
                    t.paper,
                );
                draw_line(fb, inp, "save as ~/", y, sys);
            }
            Mode::Discard(_) => {
                fill_rect(
                    fb,
                    Rectangle::new(Point::new(0, y - 2), Size::new(WIDTH_I as u32, prisme_ui::font::ROW as u32 + 4)),
                    t.paper,
                );
                text(
                    fb,
                    "Unsaved changes. Save, keep editing, or discard?",
                    Point::new(6, y + 2),
                    MonoTextStyle::new(LABEL, t.accent),
                );
            }
            _ => {
                if let Some(m) = &self.message {
                    fill_rect(
                        fb,
                        Rectangle::new(
                            Point::new(0, y - 2),
                            Size::new(WIDTH_I as u32, prisme_ui::font::ROW as u32 + 4),
                        ),
                        t.paper,
                    );
                    text(fb, m, Point::new(6, y + 2), MonoTextStyle::new(LABEL, t.accent));
                }
            }
        }
    }
}

fn mode_label(alpha: Alpha, shift: bool) -> &'static str {
    match (alpha, shift) {
        (Alpha::Off, false) => "",
        (Alpha::Off, true) => "S",
        (Alpha::Upper, _) => "A",
        (Alpha::UpperLock, _) => "A*",
        (Alpha::Lower, _) => "a",
        (Alpha::LowerLock, _) => "a*",
    }
}
