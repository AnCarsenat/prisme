//! The Editor's code mode ([`Editor::for_code`], the Program app): Python as an IDE writes it.
//!
//! - **Colours**: keywords and decorators in the accent colour, strings and numbers in
//!   `code_str`, built-ins and the names `def` and `class` define in `code_name`, comments
//!   muted ([`prisme_ui::pysyntax`]). Only the lines on screen are split.
//! - **Completion** ([`prisme_ui::pycomplete`]): from two letters, or just after `module.`, the
//!   matching names pop up under the line (above it near the bottom). ↑↓ choose, → completes
//!   (a function gets its brackets, the cursor inside), Esc hides the list for that word.
//! - **Call hint**: inside a function's brackets, its arguments on a line above, the one being
//!   typed in the accent colour.
//! - **Typing**: `(`, `[`, `{` and quotes close themselves; typing the closing one over it steps
//!   over. Backspace between an empty pair deletes both, and in the indentation a whole level
//!   (4 spaces). Enter keeps the indentation, one level more after `:`, one less after
//!   `return`, `pass`, `break`, `continue`, `raise`.
//! - **Actions** (the Program app's **more** menu): undo, redo, find (and find next), go to line,
//!   comment or uncomment the line, duplicate, move up or down, delete the line.

use alloc::string::{String, ToString};
use alloc::vec::Vec;

use embedded_graphics::mono_font::MonoTextStyle;
use embedded_graphics::pixelcolor::Rgb565;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::{PrimitiveStyle, Rectangle};
use prisme_hal::{Framebuffer, Key};
use prisme_ui::font::{self, CODE, LABEL, LROW, ROW};
use prisme_ui::input::{Alpha, Input, TextInput};
use prisme_ui::pycomplete::{self, Defined, Item};
use prisme_ui::pysyntax::{self, State, Tok};
use prisme_ui::{fill_rect, text, AppAction, System, CONTENT, WIDTH_I};

use super::{Editor, Mode, CHAR_W, LINE_H, TEXT_TOP, TOP};

/// Undo steps kept.
const UNDO_MAX: usize = 100;
/// Completion lines shown at once.
const POP_ROWS: usize = 5;
/// One indentation level.
const INDENT: usize = 4;

/// The text and the cursor, before a change.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Snap {
    lines: Vec<String>,
    row: usize,
    col: usize,
}

#[derive(Clone, Debug, Default)]
pub(super) struct Popup {
    /// The name being completed, and the module it follows (`prisme.` ...).
    word: String,
    module: Option<String>,
    items: Vec<Item>,
    sel: usize,
    /// Esc was pressed on this word: hidden until it changes.
    dismissed: Option<String>,
    /// The call the cursor is in: (name as written, its arguments, the argument typed).
    call: Option<(String, String, usize)>,
}

impl Popup {
    fn visible(&self) -> bool {
        !self.items.is_empty() && self.dismissed.is_none()
    }

    fn key(&self) -> String {
        alloc::format!("{}.{}", self.module.as_deref().unwrap_or(""), self.word)
    }

    pub(super) fn hide(&mut self) {
        self.items.clear();
        self.sel = 0;
    }
}

fn name_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// A line after which Enter goes back one level: the block it ends is done.
fn ends_block(t: &str) -> bool {
    let first = t.split(|c: char| !name_char(c)).next().unwrap_or("");
    matches!(first, "return" | "pass" | "break" | "continue" | "raise") && !t.ends_with(':')
}

impl Editor {
    /// How many spaces the line after `before` (the text left of the cursor) starts with.
    pub(super) fn indent_after(before: &str) -> usize {
        let n = before.chars().take_while(|c| *c == ' ').count();
        let t = before.trim();
        if t.ends_with(':') && !t.starts_with('#') {
            n + INDENT
        } else if ends_block(t) {
            n.saturating_sub(INDENT)
        } else {
            n
        }
    }

    fn snap(&self) -> Snap {
        Snap { lines: self.lines.clone(), row: self.row, col: self.col }
    }

    fn restore(&mut self, s: Snap) {
        self.anchor = None;
        self.lines = s.lines;
        self.row = s.row.min(self.lines.len() - 1);
        self.col = s.col.min(self.line_len());
        self.dirty = true;
        self.typing_on = None;
        self.popup.hide();
        self.keep_visible();
        self.update_popup(false);
    }

    /// Remember the text before a change, for undo. `coalesce`: typing a name, which joins the
    /// step before if that was typing on the same line.
    pub(super) fn checkpoint(&mut self, coalesce: bool) {
        if coalesce && self.typing_on == Some(self.row) {
            return;
        }
        let s = self.snap();
        if self.undo.last() != Some(&s) {
            self.undo.push(s);
            if self.undo.len() > UNDO_MAX {
                self.undo.remove(0);
            }
        }
        self.redo.clear();
        self.typing_on = coalesce.then_some(self.row);
    }

    /// Take the last change back. False: nothing to undo.
    pub fn undo(&mut self) -> bool {
        let Some(s) = self.undo.pop() else { return false };
        self.redo.push(self.snap());
        self.restore(s);
        true
    }

    /// Do again what undo took back. False: nothing to redo.
    pub fn redo(&mut self) -> bool {
        let Some(s) = self.redo.pop() else { return false };
        self.undo.push(self.snap());
        self.restore(s);
        true
    }

    /// Type `t` as code: brackets and quotes close themselves, a closing one is stepped over.
    pub(super) fn type_code(&mut self, t: &str) {
        let chars: Vec<char> = self.lines[self.row].chars().collect();
        let next = chars.get(self.col).copied();
        let prev = self.col.checked_sub(1).and_then(|i| chars.get(i)).copied();
        let wordy = |c: Option<char>| c.is_some_and(name_char);
        let mut one = t.chars();
        let (Some(c), None) = (one.next(), one.next()) else {
            self.insert_str(t);
            return;
        };
        let pair = |ed: &mut Editor, open: char, close: char| {
            let at = ed.col;
            ed.insert_str(&alloc::format!("{open}{close}"));
            ed.col = at + 1;
        };
        match c {
            ')' | ']' | '}' if next == Some(c) => self.col += 1,
            '"' | '\'' if next == Some(c) && self.in_string_before_cursor() => self.col += 1,
            '"' | '\'' => {
                if wordy(prev) || wordy(next) || self.in_string_before_cursor() {
                    self.insert_str(t);
                } else {
                    pair(self, c, c);
                }
            }
            '(' | '[' | '{' if !wordy(next) => {
                let close = match c {
                    '(' => ')',
                    '[' => ']',
                    _ => '}',
                };
                pair(self, c, close);
            }
            _ => self.insert_str(t),
        }
    }

    /// The cursor is inside a string (or a comment) on its line.
    fn in_string_before_cursor(&self) -> bool {
        let st = self.state_at(self.row);
        matches!(pysyntax::kind_at(&self.lines[self.row], st, self.col), Tok::Str | Tok::Comment)
    }

    /// Backspace in code: a whole level in the indentation, both halves of an empty pair.
    pub(super) fn code_backspace(&mut self) {
        let chars: Vec<char> = self.lines[self.row].chars().collect();
        let col = self.col;
        if col > 0 && chars[..col].iter().all(|c| *c == ' ') {
            let n = (col - 1) % INDENT + 1;
            let line: String = chars[..col - n].iter().chain(&chars[col..]).collect();
            self.lines[self.row] = line;
            self.col = col - n;
            self.dirty = true;
            return;
        }
        if col > 0 && col < chars.len() {
            let pairs = ["()", "[]", "{}", "\"\"", "''"];
            let two: String = chars[col - 1..=col].iter().collect();
            if pairs.contains(&two.as_str()) {
                let line: String = chars[..col - 1].iter().chain(&chars[col + 1..]).collect();
                self.lines[self.row] = line;
                self.col = col - 1;
                self.dirty = true;
                return;
            }
        }
        self.backspace(false);
    }

    /// The state line `row` starts in (inside a triple-quoted string or not).
    pub(super) fn state_at(&self, row: usize) -> State {
        self.lines[..row].iter().fold(State::Code, |st, l| pysyntax::end_state(l, st))
    }

    // ---- completion and the call hint ----

    /// Recompute the list and the hint after the cursor moved or the text changed. `typing`:
    /// a name was typed or deleted, so the list may pop up.
    pub(super) fn update_popup(&mut self, typing: bool) {
        if !self.code {
            return;
        }
        let st = self.state_at(self.row);
        let line = &self.lines[self.row];
        let before: String = line.chars().take(self.col).collect();
        let code = pysyntax::code_only(&before, st);
        let defined = Defined::scan(&self.lines);
        self.popup.call = pycomplete::call_at(&code).and_then(|(name, arg)| {
            pycomplete::signature(&name, &defined).map(|i| (name, i.args.unwrap_or_default(), arg))
        });
        let kind = pysyntax::kind_at(line, st, self.col);
        let next_is_name = line.chars().nth(self.col).is_some_and(name_char);
        if !typing || next_is_name || matches!(kind, Tok::Str | Tok::Comment | Tok::Number) {
            self.popup.hide();
            self.popup.word.clear();
            self.popup.module = None;
            return;
        }
        let (module, word) = pycomplete::word_at(&code);
        let changed = word != self.popup.word || module != self.popup.module;
        self.popup.word = word;
        self.popup.module = module;
        if self.popup.dismissed.as_deref() != Some(self.popup.key().as_str()) {
            self.popup.dismissed = None;
        }
        if self.popup.module.is_none() && self.popup.word.chars().count() < 2 {
            self.popup.hide();
            return;
        }
        let mut items = pycomplete::candidates(&self.popup.word, self.popup.module.as_deref(), &defined);
        // Nothing to add: the name is typed in full.
        items.retain(|i| !(i.name == self.popup.word && i.args.is_none()));
        items.truncate(30);
        if changed {
            self.popup.sel = 0;
        }
        self.popup.items = items;
        self.popup.sel = self.popup.sel.min(self.popup.items.len().saturating_sub(1));
    }

    /// ↑↓ → Esc for the list, when it shows. `None`: not the list's key.
    pub(super) fn popup_key(&mut self, key: Key) -> Option<AppAction> {
        if !self.popup.visible() || self.shift {
            return None;
        }
        let n = self.popup.items.len();
        match key {
            Key::Down => self.popup.sel = (self.popup.sel + 1) % n,
            Key::Up => self.popup.sel = (self.popup.sel + n - 1) % n,
            Key::Right => self.accept(self.popup.sel),
            Key::Esc => self.popup.dismissed = Some(self.popup.key()),
            _ => return None,
        }
        Some(AppAction::Redraw)
    }

    /// Complete with item `i` of the list.
    fn accept(&mut self, i: usize) {
        let Some(item) = self.popup.items.get(i).cloned() else { return };
        self.checkpoint(false);
        let rest: String = item.name.chars().skip(self.popup.word.chars().count()).collect();
        self.insert_str(&rest);
        let next = self.lines[self.row].chars().nth(self.col);
        if item.args.is_some() && next != Some('(') {
            let at = self.col;
            self.insert_str("()");
            self.col = at + 1;
        }
        self.popup.hide();
        self.typing_on = None;
        self.keep_visible();
        self.update_popup(false);
    }

    /// A tap on the list completes with that line.
    pub(super) fn popup_tap(&mut self, x: i32, y: i32) -> Option<AppAction> {
        let r = self.popup_rect()?;
        if !r.contains(Point::new(x, y)) {
            return None;
        }
        let i = self.popup_first() + ((y - r.top_left.y - 1) / ROW).max(0) as usize;
        self.accept(i);
        Some(AppAction::Redraw)
    }

    fn popup_first(&self) -> usize {
        self.popup.sel.saturating_sub(POP_ROWS - 1)
    }

    /// The names the list offers now (empty when it is hidden), for tests.
    pub fn completions(&self) -> Vec<&str> {
        if !self.popup.visible() {
            return Vec::new();
        }
        self.popup.items.iter().map(|i| i.name.as_str()).collect()
    }

    /// The call hint: "circle(x, y, r, color='black', fill=False)" and the argument being typed.
    pub fn call_hint(&self) -> Option<(String, usize)> {
        let (name, args, arg) = self.popup.call.as_ref()?;
        Some((alloc::format!("{name}({args})"), *arg))
    }

    /// Esc is for the editor (to hide the list, leave a prompt, end a selection), not to close
    /// it.
    pub fn wants_esc(&self) -> bool {
        self.popup.visible() || self.prompting() || self.anchor.is_some()
    }

    /// Asking what to find or which line to go to.
    pub fn prompting(&self) -> bool {
        matches!(self.mode, Mode::Find(_) | Mode::GoTo(_))
    }

    // ---- line actions ----

    fn changed(&mut self) {
        self.anchor = None;
        self.dirty = true;
        self.col = self.col.min(self.line_len());
        self.keep_visible();
        self.update_popup(false);
    }

    /// `# ` at the start of the line (after its indentation), or taken away.
    pub fn toggle_comment(&mut self) {
        self.checkpoint(false);
        let line = &self.lines[self.row];
        let indent = line.chars().take_while(|c| *c == ' ').count();
        let rest: String = line.chars().skip(indent).collect();
        let pad = " ".repeat(indent);
        let (new, delta): (String, isize) = if let Some(r) = rest.strip_prefix("# ") {
            (alloc::format!("{pad}{r}"), -2)
        } else if let Some(r) = rest.strip_prefix('#') {
            (alloc::format!("{pad}{r}"), -1)
        } else {
            (alloc::format!("{pad}# {rest}"), 2)
        };
        self.lines[self.row] = new;
        if self.col >= indent {
            self.col = (self.col as isize + delta).max(indent as isize) as usize;
        }
        self.changed();
    }

    /// A copy of the line under it; the cursor goes to the copy.
    pub fn duplicate_line(&mut self) {
        self.checkpoint(false);
        let l = self.lines[self.row].clone();
        self.lines.insert(self.row + 1, l);
        self.row += 1;
        self.changed();
    }

    /// Swap the line with the one above (`up`) or below.
    pub fn move_line(&mut self, up: bool) {
        let to = if up { self.row.checked_sub(1) } else { Some(self.row + 1).filter(|r| *r < self.lines.len()) };
        let Some(to) = to else { return };
        self.checkpoint(false);
        self.lines.swap(self.row, to);
        self.row = to;
        self.changed();
    }

    /// Delete the whole line.
    pub fn delete_line(&mut self) {
        self.checkpoint(false);
        if self.lines.len() == 1 {
            self.lines[0].clear();
        } else {
            self.lines.remove(self.row);
            self.row = self.row.min(self.lines.len() - 1);
        }
        self.changed();
    }

    /// Put the cursor on line `row` (0-based), after its indentation.
    pub fn jump(&mut self, row: usize) {
        self.row = row.min(self.lines.len() - 1);
        self.col = self.lines[self.row].chars().take_while(|c| *c == ' ').count();
        self.typing_on = None;
        self.keep_visible();
        self.update_popup(false);
    }

    // ---- find and go to ----

    /// Ask what to find (the last search is typed already: Enter finds it again).
    pub fn start_find(&mut self) {
        let mut inp = TextInput::new();
        inp.set(&self.find);
        inp.alpha = Alpha::LowerLock;
        self.mode = Mode::Find(inp);
    }

    /// Ask for a line number.
    pub fn start_go_to(&mut self) {
        self.mode = Mode::GoTo(TextInput::new());
    }

    /// Find `what` after the cursor, then from the top (case does not count).
    pub fn find(&mut self, what: &str) -> bool {
        self.find = what.into();
        self.find_next()
    }

    /// Find the last search again, after the cursor. False: not found (and said so).
    pub fn find_next(&mut self) -> bool {
        let q = self.find.to_ascii_lowercase();
        if q.is_empty() {
            self.start_find();
            return false;
        }
        let n = self.lines.len();
        // This line after the cursor, the lines below, the lines above, then this line again.
        for k in 0..=n {
            let r = (self.row + k) % n;
            let low = self.lines[r].to_ascii_lowercase();
            let from = if k == 0 { self.col + 1 } else { 0 };
            let start = low.char_indices().nth(from).map_or(low.len(), |(b, _)| b);
            if let Some(b) = low[start..].find(&q) {
                let c = low[..start + b].chars().count();
                self.row = r;
                self.col = c;
                self.found = Some((r, c, q.chars().count()));
                self.typing_on = None;
                self.keep_visible();
                self.update_popup(false);
                return true;
            }
        }
        self.message = Some(alloc::format!("\"{}\" not found", self.find));
        false
    }

    /// A key while asking what to find or the line to go to.
    pub(super) fn prompt_key(&mut self, key: Key) -> AppAction {
        if key == Key::Esc {
            self.mode = Mode::Edit;
            return AppAction::Redraw;
        }
        let (Mode::Find(inp) | Mode::GoTo(inp)) = &mut self.mode else { return AppAction::None };
        match inp.key(key) {
            Input::Submit(t) => {
                let finding = matches!(self.mode, Mode::Find(_));
                self.mode = Mode::Edit;
                if finding {
                    if !t.is_empty() {
                        self.find(&t);
                    }
                } else {
                    match t.trim().parse::<usize>() {
                        Ok(n) if n >= 1 => self.jump(n - 1),
                        _ => self.say("Type a line number."),
                    }
                }
                AppAction::Redraw
            }
            Input::Changed => AppAction::Redraw,
            Input::Unhandled(_) => AppAction::None,
        }
    }

    // ---- drawing ----

    /// Draw `line` coloured, from column `self.left`, `cols` columns, at `at`. Returns the state
    /// the next line starts in.
    pub(super) fn draw_code_line(
        &self,
        fb: &mut Framebuffer,
        line: &str,
        state: State,
        at: Point,
        cols: usize,
        sys: &System,
    ) -> State {
        let t = sys.theme;
        let (spans, end) = pysyntax::tokens(line, state);
        let chars: Vec<char> = line.chars().collect();
        let (left, right) = (self.left, self.left + cols);
        for s in spans {
            let (a, b) = (s.start.max(left), s.end.min(right));
            if a >= b {
                continue;
            }
            let color = match s.kind {
                Tok::Plain => t.ink,
                Tok::Keyword | Tok::Decorator => t.accent,
                Tok::Name => t.code_name,
                Tok::Str | Tok::Number => t.code_str,
                Tok::Comment => t.muted,
            };
            let piece: String = chars[a..b].iter().collect();
            text(fb, &piece, Point::new(at.x + (a - left) as i32 * CHAR_W, at.y), MonoTextStyle::new(CODE, color));
        }
        end
    }

    /// Where the cursor's line is drawn (its top), if it is on screen.
    fn cursor_y(&self) -> Option<i32> {
        (self.row >= self.top && self.row < self.top + super::ROWS)
            .then(|| TEXT_TOP + (self.row - self.top) as i32 * LINE_H)
    }

    fn popup_rect(&self) -> Option<Rectangle> {
        if !self.popup.visible() || !matches!(self.mode, Mode::Edit) {
            return None;
        }
        let cy = self.cursor_y()?;
        let shown = self.popup.items.len().min(POP_ROWS) as i32;
        let w = self.popup.items.iter().map(|i| font::width(&i.label())).max().unwrap_or(20) + 10;
        let w = w.min(WIDTH_I - 8);
        let h = shown * ROW + 2;
        let start = self.col.saturating_sub(self.popup.word.chars().count()).max(self.left);
        let x = (self.gutter() + 2 + (start - self.left) as i32 * CHAR_W - 4).clamp(2, WIDTH_I - w - 2);
        let bottom = TOP + CONTENT.size.height as i32;
        let y = if cy + LINE_H + h < bottom { cy + LINE_H - 1 } else { cy - 1 - h };
        Some(Rectangle::new(Point::new(x, y), Size::new(w as u32, h as u32)))
    }

    /// The completion list, or the call hint.
    pub(super) fn draw_popup(&self, fb: &mut Framebuffer, sys: &System) {
        let t = sys.theme;
        let Some(r) = self.popup_rect() else { return self.draw_hint(fb, sys) };
        fill_rect(fb, r, t.paper);
        let _ = r.into_styled(PrimitiveStyle::with_stroke(t.ink, 1)).draw(fb);
        let first = self.popup_first();
        let typed = self.popup.word.chars().count();
        let room = r.size.width as i32 - 8;
        for (k, item) in self.popup.items.iter().enumerate().skip(first).take(POP_ROWS) {
            let y = r.top_left.y + 1 + (k - first) as i32 * ROW;
            let on = k == self.popup.sel;
            if on {
                let band = Rectangle::new(Point::new(r.top_left.x + 1, y), Size::new(r.size.width - 2, ROW as u32));
                fill_rect(fb, band, t.sel);
            }
            let ink = if on { t.sel_ink } else { t.ink };
            let label = item.label();
            let label: String = label.chars().take(font::fit(&label, room)).collect();
            // The typed part in ink, the rest muted: what → adds.
            let head: String = label.chars().take(typed).collect();
            let tail: String = label.chars().skip(typed).collect();
            let x = text(fb, &head, Point::new(r.top_left.x + 4, y + 1), MonoTextStyle::new(LABEL, ink));
            let x = if head.is_empty() { r.top_left.x + 4 } else { x + 1 };
            text(fb, &tail, Point::new(x, y + 1), MonoTextStyle::new(LABEL, if on { ink } else { t.muted }));
        }
    }

    /// Inside a call: the function's arguments in a slim box over the line above the cursor
    /// (under it on the first line shown), the argument being typed in the accent colour.
    fn draw_hint(&self, fb: &mut Framebuffer, sys: &System) {
        let Some((name, args, arg)) = &self.popup.call else { return };
        let Some(cy) = self.cursor_y() else { return };
        let t = sys.theme;
        let parts: Vec<&str> = if args.is_empty() { Vec::new() } else { args.split(", ").collect() };
        let mut pieces: Vec<(String, Rgb565)> = Vec::new();
        pieces.push((alloc::format!("{name}("), t.muted));
        for (k, a) in parts.iter().enumerate() {
            if k > 0 {
                pieces.push((", ".to_string(), t.muted));
            }
            let on = k == (*arg).min(parts.len() - 1);
            pieces.push(((*a).to_string(), if on { t.accent } else { t.ink }));
        }
        pieces.push((")".to_string(), t.muted));
        let whole: String = pieces.iter().map(|p| p.0.as_str()).collect();
        let w = font::width(&whole);
        let y = if self.row > self.top { cy - LROW - 2 } else { cy + LINE_H + 2 };
        let x = (self.gutter() + 2).min(WIDTH_I - 6 - w).max(4);
        let r = Rectangle::new(Point::new(x - 3, y - 2), Size::new((w + 6) as u32, LROW as u32 + 2));
        fill_rect(fb, r, t.paper);
        let _ = r.into_styled(PrimitiveStyle::with_stroke(t.hair, 1)).draw(fb);
        let mut px = x;
        for (s, c) in &pieces {
            px = text(fb, s, Point::new(px, y), MonoTextStyle::new(LABEL, *c)) + 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use prisme_hal::Event;
    use prisme_ui::App;

    /// An editor for code on `src` (in a file of its own), the cursor at the start.
    fn code(src: &str) -> (Editor, System) {
        let fs = prisme_fs::shared();
        fs.borrow_mut().write("/home/user/t.py", src, false).unwrap();
        let mut e = Editor::for_code(fs);
        e.open_path("/home/user/t.py");
        (e, System::default())
    }

    fn press(e: &mut Editor, s: &mut System, keys: &[Key]) {
        for &k in keys {
            e.handle(Event::Key { key: k, pressed: true }, s);
        }
    }

    /// Type `text` with letter keys (lower case, Alpha lock on), other characters inserted.
    fn type_word(e: &mut Editor, s: &mut System, word: &str) {
        press(e, s, &[Key::Alpha, Key::Alpha]);
        for c in word.chars() {
            match Key::for_alpha(c).filter(|_| c.is_ascii_alphabetic()) {
                Some(k) => press(e, s, &[k]),
                None => {
                    e.insert(&c.to_string());
                }
            }
        }
        press(e, s, &[Key::Alpha]); // lock off
    }

    /// To the end of the line: Shift+→ selects, Shift+→ again goes to the end, Esc ends it.
    fn end(e: &mut Editor, s: &mut System) {
        if e.col < e.line_len() {
            press(e, s, &[Key::Shift, Key::Right, Key::Shift, Key::Right, Key::Esc]);
        }
    }

    #[test]
    fn brackets_and_quotes_close_themselves() {
        let (mut e, mut s) = code("");
        press(&mut e, &mut s, &[Key::Paren]);
        assert_eq!((e.text().as_str(), e.cursor()), ("()", (0, 1)));
        e.insert(")");
        assert_eq!((e.text().as_str(), e.cursor()), ("()", (0, 2)), "typing ) steps over it");
        e.insert("[");
        assert_eq!(e.text(), "()[]");
        e.insert("\"");
        assert_eq!((e.text().as_str(), e.cursor()), ("()[\"\"]", (0, 4)));
        e.insert("a");
        e.insert("\"");
        assert_eq!((e.text().as_str(), e.cursor()), ("()[\"a\"]", (0, 6)), "the closing quote is stepped over");
        e.insert("'");
        assert_eq!(e.text(), "()[\"a\"'']");
        // Backspace between an empty pair deletes both.
        press(&mut e, &mut s, &[Key::Backspace]);
        assert_eq!(e.text(), "()[\"a\"]");
        let (mut e, mut s) = code("it");
        end(&mut e, &mut s);
        e.insert("'");
        assert_eq!(e.text(), "it'", "an apostrophe after a letter stays alone");
        let (mut e, _) = code("");
        e.insert("(");
        assert_eq!(e.text(), "()", "from the Toolbox too");
    }

    #[test]
    fn the_bracket_key_closes_an_open_bracket() {
        // The owner's sequence: (), after it, Backspace, the bracket key.
        let (mut e, mut s) = code("");
        press(&mut e, &mut s, &[Key::Paren, Key::Right, Key::Backspace, Key::Paren]);
        assert_eq!((e.text().as_str(), e.cursor()), ("()", (0, 2)));
        // Nested pairs still nest; after a value the ) typed with the ( is stepped over.
        let (mut e, mut s) = code("");
        press(&mut e, &mut s, &[Key::Paren, Key::Paren, Key::D1, Key::Paren, Key::Paren]);
        assert_eq!((e.text().as_str(), e.cursor()), ("((1))", (0, 5)));
        // A bracket open on the line above (the statement goes on) is closed.
        let (mut e, mut s) = code("x = f(1,\n      2");
        press(&mut e, &mut s, &[Key::Down]);
        end(&mut e, &mut s);
        press(&mut e, &mut s, &[Key::Paren]);
        assert_eq!(e.text(), "x = f(1,\n      2)");
        // Brackets in strings and comments don't count.
        let (mut e, mut s) = code("print(')' # )");
        end(&mut e, &mut s);
        press(&mut e, &mut s, &[Key::Paren]);
        assert_eq!(e.text(), "print(')' # )()", "in a comment: a pair");
        let (mut e, mut s) = code("print(')'");
        end(&mut e, &mut s);
        press(&mut e, &mut s, &[Key::Paren]);
        assert_eq!(e.text(), "print(')')");
        // Shift+bracket is still [].
        let (mut e, mut s) = code("(");
        end(&mut e, &mut s);
        press(&mut e, &mut s, &[Key::Shift, Key::Paren]);
        assert_eq!(e.text(), "([]");
    }

    #[test]
    fn indentation() {
        let (mut e, mut s) = code("def f(x):");
        end(&mut e, &mut s);
        press(&mut e, &mut s, &[Key::Enter]);
        assert_eq!(e.cursor(), (1, 4), "one level in after :");
        type_word(&mut e, &mut s, "return x");
        press(&mut e, &mut s, &[Key::Enter]);
        assert_eq!(e.cursor(), (2, 0), "one level out after return");
        e.insert("        ");
        press(&mut e, &mut s, &[Key::Backspace]);
        assert_eq!(e.cursor(), (2, 4), "Backspace in the indentation: a whole level");
        e.insert("  ");
        assert_eq!((e.text().lines().nth(2), e.cursor()), (Some("      "), (2, 6)));
        press(&mut e, &mut s, &[Key::Backspace]);
        assert_eq!(e.cursor(), (2, 4), "back to the level");
        e.insert("ab");
        press(&mut e, &mut s, &[Key::Backspace]);
        assert_eq!(e.text(), "def f(x):\n    return x\n    a", "after text: one character");
        assert_eq!(Editor::indent_after("    if x:  "), 8);
        assert_eq!(Editor::indent_after("        pass"), 4);
        assert_eq!(Editor::indent_after("    returned = 1"), 4, "a name starting with return");
        assert_eq!(Editor::indent_after("# note:"), 0, "a comment ending with :");
    }

    #[test]
    fn undo_and_redo() {
        let (mut e, mut s) = code("x = 1");
        end(&mut e, &mut s);
        press(&mut e, &mut s, &[Key::Enter]);
        type_word(&mut e, &mut s, "total");
        assert_eq!(e.text(), "x = 1\ntotal");
        assert!(e.undo());
        assert_eq!(e.text(), "x = 1\n", "a word is one step");
        assert!(e.undo());
        assert_eq!((e.text().as_str(), e.cursor()), ("x = 1", (0, 5)));
        assert!(!e.undo(), "nothing more");
        assert!(e.redo() && e.redo());
        assert_eq!(e.text(), "x = 1\ntotal");
        assert!(!e.redo());
        e.undo();
        e.insert("y");
        assert!(!e.redo(), "a change forgets what was undone");
        for _ in 0..150 {
            e.insert(" ");
        }
        let mut n = 0;
        while e.undo() {
            n += 1;
        }
        assert_eq!(n, UNDO_MAX, "the history is bounded");
    }

    #[test]
    fn line_actions() {
        let (mut e, _) = code("a = 1\n    b = 2\nc = 3");
        e.toggle_comment();
        assert_eq!(e.text(), "# a = 1\n    b = 2\nc = 3");
        e.toggle_comment();
        assert_eq!(e.text(), "a = 1\n    b = 2\nc = 3");
        e.jump(1);
        e.toggle_comment();
        assert_eq!(e.text(), "a = 1\n    # b = 2\nc = 3", "after the indentation");
        e.toggle_comment();
        e.duplicate_line();
        assert_eq!((e.text().as_str(), e.cursor().0), ("a = 1\n    b = 2\n    b = 2\nc = 3", 2));
        e.move_line(false);
        assert_eq!((e.text().as_str(), e.cursor().0), ("a = 1\n    b = 2\nc = 3\n    b = 2", 3));
        e.move_line(false);
        assert_eq!(e.cursor().0, 3, "the last line stays");
        e.move_line(true);
        e.move_line(true);
        e.move_line(true);
        assert_eq!(e.text(), "    b = 2\na = 1\n    b = 2\nc = 3");
        e.delete_line();
        assert_eq!(e.text(), "a = 1\n    b = 2\nc = 3");
        assert!(e.is_dirty());
        e.undo();
        assert_eq!(e.text(), "    b = 2\na = 1\n    b = 2\nc = 3");
    }

    #[test]
    fn find_and_go_to() {
        let (mut e, mut s) = code("total = 0\nfor x in range(3):\n    Total += x\nprint(total)");
        assert!(e.find("total"));
        assert_eq!(e.cursor(), (2, 4), "after the cursor, case does not count");
        assert!(e.find_next());
        assert_eq!(e.cursor(), (3, 6));
        assert!(e.find_next());
        assert_eq!(e.cursor(), (0, 0), "then from the top");
        assert!(!e.find("nothing"));
        assert_eq!(e.message(), Some("\"nothing\" not found"));
        assert_eq!(e.cursor(), (0, 0));
        // Through the prompt: Enter finds; go to line.
        e.start_find();
        assert!(e.prompting() && e.wants_esc());
        press(&mut e, &mut s, &[Key::Backspace; 7]);
        press(&mut e, &mut s, &[Key::for_alpha('r').unwrap(), Key::for_alpha('a').unwrap(), Key::Enter]);
        assert_eq!(e.cursor(), (1, 9), "\"range\"");
        e.start_go_to();
        press(&mut e, &mut s, &[Key::D3, Key::Enter]);
        assert_eq!(e.cursor(), (2, 4), "line 3, after its indentation");
        e.start_go_to();
        press(&mut e, &mut s, &[Key::Esc]);
        assert!(!e.prompting());
    }

    #[test]
    fn completion_pops_up_and_completes() {
        let (mut e, mut s) = code("from prisme import *\ndef area(radius):\n    return pi*radius**2");
        e.jump(2);
        end(&mut e, &mut s);
        press(&mut e, &mut s, &[Key::Enter]);
        type_word(&mut e, &mut s, "a");
        assert!(e.completions().is_empty(), "one letter is not enough");
        type_word(&mut e, &mut s, "r");
        assert_eq!(e.completions(), ["area"], "the file's own function");
        press(&mut e, &mut s, &[Key::Right]);
        assert_eq!((e.text().lines().nth(3), e.cursor()), (Some("area()"), (3, 5)), "brackets, the cursor inside");
        assert_eq!(e.call_hint(), Some(("area(radius)".into(), 0)));
        type_word(&mut e, &mut s, "ra");
        assert_eq!(e.completions(), ["raise", "range", "radius", "random", "radians"]);
        press(&mut e, &mut s, &[Key::Down, Key::Down, Key::Right]);
        assert_eq!(e.text().lines().nth(3), Some("area(radius)"));
        assert!(e.completions().is_empty() && e.call_hint().is_some());
        press(&mut e, &mut s, &[Key::Right]);
        assert_eq!(e.call_hint(), None, "out of the brackets");
        // Esc hides the list; a key that changes the word shows it again.
        e.insert(" ");
        type_word(&mut e, &mut s, "ci");
        assert_eq!(e.completions(), ["circle"], "from prisme import *");
        assert!(e.wants_esc());
        press(&mut e, &mut s, &[Key::Esc]);
        assert!(e.completions().is_empty() && !e.wants_esc());
        type_word(&mut e, &mut s, "r");
        assert_eq!(e.completions(), ["circle"]);
        press(&mut e, &mut s, &[Key::Right]);
        assert_eq!(e.call_hint(), Some(("circle(x, y, r, color='black', fill=False)".into(), 0)));
        e.insert("1");
        e.insert(",");
        assert_eq!(e.call_hint().unwrap().1, 1, "the second argument");
    }

    #[test]
    fn module_members_and_strings() {
        let (mut e, mut s) = code("import random as rnd");
        end(&mut e, &mut s);
        press(&mut e, &mut s, &[Key::Enter]);
        type_word(&mut e, &mut s, "rnd.");
        assert_eq!(e.completions().len(), 9, "after the dot: every member");
        type_word(&mut e, &mut s, "ri");
        assert!(e.completions().is_empty(), "nothing starts with ri");
        press(&mut e, &mut s, &[Key::Backspace]);
        assert_eq!(e.completions(), ["random", "randint", "randrange"], "Backspace widens the list again");
        let (mut e, mut s) = code("x = \"pri");
        end(&mut e, &mut s);
        type_word(&mut e, &mut s, "n");
        assert!(e.completions().is_empty(), "not inside a string");
        let (mut e, mut s) = code("# pri");
        end(&mut e, &mut s);
        type_word(&mut e, &mut s, "n");
        assert!(e.completions().is_empty(), "nor in a comment");
        let (mut e, mut s) = code("");
        type_word(&mut e, &mut s, "prisme.wa");
        assert_eq!(e.completions(), ["wait_key"]);
        press(&mut e, &mut s, &[Key::Right]);
        assert_eq!(e.text(), "prisme.wait_key()");
    }

    #[test]
    fn plain_text_stays_plain() {
        let fs = prisme_fs::shared();
        let mut e = Editor::new(fs);
        let mut s = System::default();
        e.insert("(");
        assert_eq!(e.text(), "(", "no pairs in notes");
        type_word(&mut e, &mut s, "pr");
        assert!(e.completions().is_empty() && e.call_hint().is_none());
    }
}
