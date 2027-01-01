//! One-line text entry with the calculator's keyboard rules.
//!
//! Shift and Alpha work as on a NumWorks calculator:
//! - **Alpha**: next key types its small letter. **Alpha twice**: letters lock. Alpha again: off.
//! - **Shift** with Alpha (before or after it): capitals. Shift, Alpha, Alpha: capitals lock.
//!   In a lock, Shift switches between small letters and capitals.
//! - **Shift**: next key types its second function (`asin(`, `sqrt(`, `pi`, `=`, `<`, `>`...).
//!   Shift again: cancelled.
//! - Otherwise keys type what is printed on them: digits, operators, `sin(`, `^2`...
//! - Backspace deletes before the cursor (Shift+Backspace: after). ←→ move.
//! - **Selection** ([`crate::clipboard`]): Shift+←→ select a character, Shift+↑↓ to the start
//!   or end of the line; then the arrows alone go on selecting until the selection is used
//!   (typing replaces it, Backspace deletes it, [`TextInput::clip`] cuts or copies it) or Esc
//!   ends it, the cursor staying where it is (Shift+↑, Esc: the start of the line).
//! - The bracket key types `()`, or `)` when a bracket is left open ([`crate::brackets`]).
//! - Enter submits. Other keys (↑↓, Esc, Menu...) are left to the app.

use alloc::string::String;

use embedded_graphics::mono_font::MonoTextStyle;
use embedded_graphics::pixelcolor::Rgb565;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::Rectangle;
use prisme_hal::{Framebuffer, Key};

use crate::font::{BODY, LABEL};
use crate::{fill, text, text_width, System};

/// Letter mode, as shown next to the cursor.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Alpha {
    #[default]
    Off,
    /// Next key only.
    Upper,
    UpperLock,
    Lower,
    LowerLock,
}

/// What a key did to the line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Input {
    /// The text, the cursor or the mode changed: redraw.
    Changed,
    /// Enter: the line as typed. The line is cleared.
    Submit(String),
    /// Not an editing key: the app decides.
    Unhandled(Key),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TextInput {
    text: String,
    /// Cursor, in characters from the start (text is ASCII).
    cursor: usize,
    pub alpha: Alpha,
    pub shift: bool,
    /// Where the selection started (a byte offset), while selecting; it runs to the cursor.
    anchor: Option<usize>,
    /// How the bracket key tells strings and comments from code ([`crate::brackets`]).
    syntax: crate::brackets::Syntax,
}

/// What a key types in number mode.
fn plain(key: Key) -> Option<&'static str> {
    Some(match key {
        Key::D0 => "0",
        Key::D1 => "1",
        Key::D2 => "2",
        Key::D3 => "3",
        Key::D4 => "4",
        Key::D5 => "5",
        Key::D6 => "6",
        Key::D7 => "7",
        Key::D8 => "8",
        Key::D9 => "9",
        Key::Dot => ".",
        Key::Comma => ",",
        Key::Space => " ",
        Key::Plus => "+",
        Key::Minus => "-",
        Key::Multiply => "*",
        Key::Divide => "/",
        Key::Pow => "^",
        Key::Square => "^2",
        Key::Neg => "-",
        Key::Eex => "E",
        Key::Paren => "()",
        Key::Xttn => "x",
        Key::Sin => "sin()",
        Key::Cos => "cos()",
        Key::Tan => "tan()",
        Key::Ln => "ln()",
        Key::Log => "log()",
        _ => return None,
    })
}

/// What a key types after Shift.
fn shifted(key: Key) -> Option<&'static str> {
    Some(match key {
        Key::Sin => "asin()",
        Key::Cos => "acos()",
        Key::Tan => "atan()",
        Key::Ln => "exp()",
        Key::Log => "10^",
        Key::Square => "sqrt()",
        Key::Neg => "abs()",
        Key::D3 => "pi",
        Key::Dot => "=",
        Key::D4 => "<",
        Key::D5 => ">",
        Key::Multiply => "e",
        // Square brackets, for lists, vectors and matrices.
        Key::Paren => "[]",
        _ => return None,
    })
}

impl TextInput {
    pub fn new() -> Self {
        Self::default()
    }

    /// An entry for Python code: the bracket key skips its strings and `#` comments.
    pub fn for_python() -> Self {
        Self { syntax: crate::brackets::Syntax::Python, ..Self::default() }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn cursor(&self) -> usize {
        self.cursor
    }

    /// Put the cursor at byte `at` (clamped to the line, on a character boundary). Ends a
    /// selection.
    pub fn set_cursor(&mut self, at: usize) {
        self.anchor = None;
        let mut at = at.min(self.text.len());
        while !self.text.is_char_boundary(at) {
            at -= 1;
        }
        self.cursor = at;
    }

    /// Replace the line (history recall), cursor at the end.
    pub fn set(&mut self, s: &str) {
        self.anchor = None;
        self.text = s.into();
        self.cursor = self.text.len();
    }

    /// Type `s` at the cursor, as if keyed in (ends Shift and one-shot Alpha). It takes the
    /// place of the selection.
    pub fn type_text(&mut self, s: &str) {
        self.delete_selection();
        self.insert(s);
        self.shift = false;
        if matches!(self.alpha, Alpha::Upper | Alpha::Lower) {
            self.alpha = Alpha::Off;
        }
    }

    /// Type `s`, then put the cursor `back` characters before its end (templates such as
    /// `for i in range():` with the cursor inside the brackets).
    pub fn type_template(&mut self, s: &str, back: usize) {
        self.delete_selection();
        let start = self.cursor;
        self.type_text(s);
        self.cursor = start + s.len().saturating_sub(back);
    }

    /// The text before the cursor (for the argument hint).
    pub fn before_cursor(&self) -> &str {
        self.text.get(..self.cursor).unwrap_or("")
    }

    /// The name being typed just before the cursor (for autocompletion).
    pub fn word(&self) -> &str {
        crate::complete::word_before(&self.text, self.cursor)
    }

    /// No Shift and no Alpha pending: a key types its plain meaning.
    pub fn plain(&self) -> bool {
        !self.shift && matches!(self.alpha, Alpha::Off)
    }

    pub fn clear(&mut self) {
        self.set("");
    }

    /// Short mode label for display: "" (nothing pending), "S" (Shift), "a" / "A" (one small or
    /// capital letter), "a*" / "A*" (locked).
    pub fn mode(&self) -> &'static str {
        match (self.alpha, self.shift) {
            (Alpha::Off, false) => "",
            (Alpha::Off, true) => "S",
            (Alpha::Upper, _) => "A",
            (Alpha::UpperLock, _) => "A*",
            (Alpha::Lower, _) => "a",
            (Alpha::LowerLock, _) => "a*",
        }
    }

    /// Selecting (Shift and an arrow started it; it may still be empty).
    pub fn selecting(&self) -> bool {
        self.anchor.is_some()
    }

    /// The selection, as a byte range of [`TextInput::text`] (empty while it is just started).
    pub fn selection(&self) -> Option<core::ops::Range<usize>> {
        let a = self.anchor?;
        Some(a.min(self.cursor)..a.max(self.cursor))
    }

    /// The text selected ("" without a selection).
    pub fn selected(&self) -> &str {
        self.selection().map_or("", |r| &self.text[r])
    }

    /// Select `range` (byte offsets), the cursor at its end.
    pub fn select(&mut self, range: core::ops::Range<usize>) {
        self.set_cursor(range.start);
        self.anchor = Some(self.cursor);
        let mut end = range.end.min(self.text.len());
        while !self.text.is_char_boundary(end) {
            end -= 1;
        }
        self.cursor = end.max(self.cursor);
    }

    /// End the selection, keeping the text and the cursor.
    pub fn deselect(&mut self) {
        self.anchor = None;
    }

    /// Delete what is selected, the cursor where it was. False: nothing was selected.
    pub fn delete_selection(&mut self) -> bool {
        let Some(r) = self.selection() else { return false };
        self.anchor = None;
        if r.is_empty() {
            return false;
        }
        self.text.replace_range(r.clone(), "");
        self.cursor = r.start;
        true
    }

    /// Copy: the selection (or the whole line when nothing is selected), which stays; `None`
    /// for an empty line.
    pub fn copy(&mut self) -> Option<String> {
        let s = match self.selected() {
            "" => self.text.clone(),
            s => s.into(),
        };
        self.anchor = None;
        (!s.is_empty()).then_some(s)
    }

    /// Cut: [`TextInput::copy`], and what it took is deleted.
    pub fn cut(&mut self) -> Option<String> {
        if self.selected().is_empty() {
            self.anchor = None;
            let s = core::mem::take(&mut self.text);
            self.cursor = 0;
            return (!s.is_empty()).then_some(s);
        }
        let s = String::from(self.selected());
        self.delete_selection();
        Some(s)
    }

    /// Paste `s` at the cursor, in place of the selection, on one line
    /// ([`crate::clipboard::one_line`]); the cursor goes after it. Shift and Alpha stay as they
    /// are (the host cancels the Shift of Shift+Menu itself).
    pub fn paste(&mut self, s: &str) {
        self.delete_selection();
        let s = crate::clipboard::one_line(s);
        self.text.insert_str(self.cursor, &s);
        self.cursor += s.len();
    }

    /// A clipboard command on this line ([`crate::App::clip`]): cut or copy into
    /// `sys.clipboard`, or paste from it. False when there was nothing to do.
    pub fn clip(&mut self, op: crate::clipboard::Clip, sys: &mut System) -> bool {
        use crate::clipboard::Clip;
        match op {
            Clip::Copy | Clip::Cut => {
                let got = if op == Clip::Cut { self.cut() } else { self.copy() };
                match got {
                    Some(s) => {
                        sys.clipboard = s;
                        true
                    }
                    None => false,
                }
            }
            Clip::Paste if sys.clipboard.is_empty() => false,
            Clip::Paste => {
                let s = sys.clipboard.clone();
                self.paste(&s);
                true
            }
        }
    }

    /// The cursor one character left or right.
    fn step(&mut self, right: bool) {
        if right {
            if let Some(c) = self.text[self.cursor..].chars().next() {
                self.cursor += c.len_utf8();
            }
        } else if let Some(c) = self.text[..self.cursor].chars().next_back() {
            self.cursor -= c.len_utf8();
        }
    }

    /// Insert `s`; a trailing "()" leaves the cursor between the brackets.
    fn insert(&mut self, s: &str) {
        self.text.insert_str(self.cursor, s);
        self.cursor += if s.ends_with("()") || s.ends_with("[]") { s.len() - 1 } else { s.len() };
    }

    pub fn key(&mut self, key: Key) -> Input {
        match key {
            Key::Shift | Key::Alpha => {
                modifier_key(key, &mut self.alpha, &mut self.shift);
                return Input::Changed;
            }
            Key::Enter => {
                let line = core::mem::take(&mut self.text);
                self.cursor = 0;
                self.shift = false;
                self.anchor = None;
                return Input::Submit(line);
            }
            // Selecting: Shift and an arrow start it, the arrows alone go on.
            Key::Left | Key::Right | Key::Up | Key::Down if self.shift || self.anchor.is_some() => {
                self.shift = false;
                self.anchor.get_or_insert(self.cursor);
                match key {
                    Key::Left => self.step(false),
                    Key::Right => self.step(true),
                    Key::Up => self.cursor = 0,
                    _ => self.cursor = self.text.len(),
                }
                return Input::Changed;
            }
            Key::Esc if self.anchor.is_some() => {
                self.anchor = None;
                return Input::Changed;
            }
            Key::Backspace if self.delete_selection() => {
                self.shift = false;
                return Input::Changed;
            }
            Key::Backspace => {
                if self.shift {
                    if self.cursor < self.text.len() {
                        self.text.remove(self.cursor);
                    }
                } else if self.cursor > 0 {
                    self.cursor -= 1;
                    self.text.remove(self.cursor);
                }
                self.shift = false;
                return Input::Changed;
            }
            Key::Left => {
                self.step(false);
                return Input::Changed;
            }
            Key::Right => {
                self.step(true);
                return Input::Changed;
            }
            _ => {}
        }

        if self.anchor.is_some() {
            // Something typed takes the place of the selection (the brackets key opens a pair).
            return match typed_text(key, &mut self.alpha, &mut self.shift) {
                Some(s) => {
                    self.delete_selection();
                    self.insert(&s);
                    Input::Changed
                }
                None => Input::Unhandled(key),
            };
        }
        if key == Key::Paren && !self.shift && self.alpha == Alpha::Off {
            // A bracket is left open: the bracket key closes it, or steps over its ")".
            use crate::brackets::BracketKey;
            match crate::brackets::on_line(&self.text, self.cursor, self.syntax) {
                BracketKey::Close => {
                    self.insert(")");
                    return Input::Changed;
                }
                BracketKey::StepOver => {
                    self.step(true);
                    return Input::Changed;
                }
                BracketKey::Pair => {}
            }
        }
        match typed_text(key, &mut self.alpha, &mut self.shift) {
            Some(s) => {
                self.insert(&s);
                Input::Changed
            }
            None => Input::Unhandled(key),
        }
    }
}

/// True when the text before the cursor (given backwards) ends with a value: a digit, a ".",
/// a closing bracket, or a one-letter variable (`2x`); not a longer name (`sin`, a call), an
/// operator, a comma or an opening bracket.
pub(crate) fn ends_with_value(mut rev: impl Iterator<Item = char>) -> bool {
    match rev.next() {
        Some(c) if c.is_ascii_digit() || matches!(c, '.' | ')' | ']') => true,
        Some(c) if c.is_alphabetic() => !rev.next().is_some_and(|p| p.is_alphabetic() || p == '_'),
        _ => false,
    }
}

/// Shift and Alpha, NumWorks' way. Returns true when `key` was one of them. Shared by every text
/// entry so they all type the same.
///
/// | state                | Shift             | Alpha                  |
/// |----------------------|-------------------|------------------------|
/// | nothing              | Shift             | small letter (one key) |
/// | Shift                | nothing           | capital (one key)      |
/// | small letter         | capital           | small letters lock     |
/// | capital              | small letter      | capitals lock          |
/// | small letters lock   | capitals lock     | nothing                |
/// | capitals lock        | small letters lock| nothing                |
///
/// `shift` is only ever set without Alpha: with Alpha on, Shift chooses the case instead.
pub fn modifier_key(key: Key, alpha: &mut Alpha, shift: &mut bool) -> bool {
    match key {
        Key::Shift => match *alpha {
            Alpha::Off => *shift = !*shift,
            Alpha::Lower => *alpha = Alpha::Upper,
            Alpha::Upper => *alpha = Alpha::Lower,
            Alpha::LowerLock => *alpha = Alpha::UpperLock,
            Alpha::UpperLock => *alpha = Alpha::LowerLock,
        },
        Key::Alpha => {
            *alpha = match *alpha {
                Alpha::Off if core::mem::take(shift) => Alpha::Upper,
                Alpha::Off => Alpha::Lower,
                Alpha::Lower => Alpha::LowerLock,
                Alpha::Upper => Alpha::UpperLock,
                Alpha::LowerLock | Alpha::UpperLock => Alpha::Off,
            };
        }
        _ => return false,
    }
    true
}

/// The G2 keys that type `c` in a text entry whose Shift and Alpha are `alpha` and `shift`,
/// leaving them as they were: what the host sends for a PC keyboard's [`prisme_hal::Event::Char`].
/// From nothing pending it is [`Key::for_char`] (`a`: Alpha, Vars; `A`: Shift, Alpha, Vars). In
/// a lock a letter is its key alone (plus Shift before and after when the case differs), and
/// anything else leaves the lock for one key and locks again. A pending one-shot letter is used
/// by a letter (Shift first for the other case) and cancelled before anything else; a pending
/// Shift is cancelled or used, as the character needs.
pub fn keys_for_char(c: char, alpha: Alpha, shift: bool) -> alloc::vec::Vec<Key> {
    use alloc::vec;
    let plain = Key::for_char(c);
    if plain.is_empty() {
        return plain;
    }
    // A key with an Alpha legend for `c`: its letter (upper or not), or # : " _ ;.
    let letter = Key::for_alpha(c).filter(|_| plain.contains(&Key::Alpha));
    if let Some(k) = letter {
        let upper = c.is_ascii_uppercase();
        // The case the pending Alpha would give, when there is one.
        let pending_upper = match alpha {
            Alpha::Off => None,
            Alpha::Lower | Alpha::LowerLock => Some(false),
            Alpha::Upper | Alpha::UpperLock => Some(true),
        };
        // # : " _ ; have no case.
        let symbol = !c.is_ascii_alphabetic();
        return match (pending_upper, alpha) {
            // Nothing pending: Alpha (Shift for a capital: a pending Shift is that Shift).
            (None, _) => match (upper, shift) {
                (true, true) => vec![Key::Alpha, k],
                (true, false) => vec![Key::Shift, Key::Alpha, k],
                (false, true) => vec![Key::Alpha, Key::Shift, k],
                (false, false) => vec![Key::Alpha, k],
            },
            (Some(u), _) if u == upper || symbol => vec![k],
            // A lock in the other case: switch it for this key, then back.
            (Some(_), Alpha::LowerLock | Alpha::UpperLock) => vec![Key::Shift, k, Key::Shift],
            (Some(_), _) => vec![Key::Shift, k],
        };
    }
    match alpha {
        Alpha::Off if shift => match plain.split_first() {
            // The pending Shift is the one `c` needs, or a second Shift cancels it.
            Some((Key::Shift, rest)) => rest.to_vec(),
            _ => [&[Key::Shift][..], &plain].concat(),
        },
        Alpha::Off => plain,
        // One-shot: Alpha twice ends it (one-shot → lock → off).
        Alpha::Lower | Alpha::Upper => [&[Key::Alpha, Key::Alpha][..], &plain].concat(),
        Alpha::LowerLock => [&[Key::Alpha][..], &plain, &[Key::Alpha, Key::Alpha]].concat(),
        Alpha::UpperLock => [&[Key::Alpha][..], &plain, &[Key::Shift, Key::Alpha, Key::Alpha]].concat(),
    }
}

/// What `key` types with the current modifiers (a letter, a digit, `sin()`, `^2`...), or `None`
/// for keys that type nothing. Ends Shift and one-shot Alpha when something is typed.
pub fn typed_text(key: Key, alpha: &mut Alpha, shift: &mut bool) -> Option<String> {
    let lower = matches!(*alpha, Alpha::Lower | Alpha::LowerLock);
    let typed: Option<String> = if *alpha != Alpha::Off {
        key.alpha().map(|c| String::from(if lower { c.to_ascii_lowercase() } else { c }))
    } else if *shift {
        shifted(key).map(String::from)
    } else {
        plain(key).map(String::from)
    };
    if typed.is_some() {
        *shift = false;
        if matches!(*alpha, Alpha::Upper | Alpha::Lower) {
            *alpha = Alpha::Off;
        }
    }
    typed
}

/// Draw `inp` on one line at `y`: `prefix`, the text (scrolled so the cursor stays visible), a
/// bar cursor, and the letter mode at the right edge.
pub fn draw_line(fb: &mut Framebuffer, inp: &TextInput, prefix: &str, y: i32, sys: &System) {
    draw_line_in(fb, inp, prefix, 6, crate::WIDTH_I - 6, y, sys);
}

/// Room the letter-mode badge takes at the right of a line (0 without a mode).
fn mode_width(inp: &TextInput) -> i32 {
    let mode = inp.mode();
    if mode.is_empty() {
        0
    } else {
        text_width(mode, MonoTextStyle::new(LABEL, Rgb565::BLACK)) + 10
    }
}

/// Where [`draw_code_line`] puts the text: the x of the first cell, the index (in characters)
/// of the first character shown, and how many cells fit. Shared by drawing and tapping.
fn code_view(inp: &TextInput, prefix: &str) -> (i32, usize, usize) {
    let mut x = 6;
    if !prefix.is_empty() {
        x += prefix.chars().count() as i32 * crate::font::MONO_W + 2;
    }
    let cw = crate::font::MONO_W;
    let cols = ((crate::WIDTH_I - 6 - mode_width(inp) - x) / cw).max(1) as usize;
    let cursor = inp.text.get(..inp.cursor).unwrap_or("").chars().count();
    let first = cursor.saturating_sub(cols.saturating_sub(1));
    (x, first, cols)
}

/// [`draw_line`] in fixed-width cells, for code and the terminal (Shell, Python).
pub fn draw_code_line(fb: &mut Framebuffer, inp: &TextInput, prefix: &str, y: i32, sys: &System) {
    let t = sys.theme;
    let code = MonoTextStyle::new(crate::font::CODE, t.ink);
    if !prefix.is_empty() {
        text(fb, prefix, Point::new(6, y), MonoTextStyle::new(crate::font::CODE, t.muted));
    }
    let (x, first, cols) = code_view(inp, prefix);
    let cw = crate::font::MONO_W;
    let mode = inp.mode();
    let cursor = inp.text.get(..inp.cursor).unwrap_or("").chars().count();
    let shown: String = inp.text.chars().skip(first).take(cols).collect();
    text(fb, &shown, Point::new(x, y), code);
    if let Some(r) = inp.selection().filter(|r| !r.is_empty()) {
        // The selected cells on the selection colour.
        let col = |b: usize| inp.text[..b].chars().count();
        let (a, b) = (col(r.start).max(first), col(r.end).min(first + cols));
        if a < b {
            let sx = x + (a - first) as i32 * cw;
            let w = (b - a) as i32 * cw;
            fill(fb, Rectangle::new(Point::new(sx, y - 1), Size::new(w as u32, crate::font::CH as u32 + 1)), t.sel);
            let sel: String = inp.text.chars().skip(a).take(b - a).collect();
            text(fb, &sel, Point::new(sx, y), MonoTextStyle::new(crate::font::CODE, t.sel_ink));
        }
    }
    let cx = x + (cursor - first) as i32 * cw;
    fill(fb, Rectangle::new(Point::new(cx, y - 1), Size::new(1, crate::font::CH as u32 + 1)), t.accent);
    if !mode.is_empty() {
        let st = MonoTextStyle::new(LABEL, t.sel_ink);
        let w = text_width(mode, st) + 6;
        let bx = crate::WIDTH_I - 4 - w;
        fill(fb, Rectangle::new(Point::new(bx, y - 1), Size::new(w as u32, crate::font::LH as u32 + 2)), t.sel);
        text(fb, mode, Point::new(bx + 3, y), st);
    }
}

/// Where [`draw_line_in`] puts the text: the x of the first character shown, the byte offset
/// of that character (the line scrolls so the cursor stays in view), and the room in pixels.
/// Shared by drawing and tapping, so a tap lands where the text is drawn.
fn line_view(inp: &TextInput, prefix: &str, left: i32, right: i32) -> (i32, usize, i32) {
    let mut x = left;
    if !prefix.is_empty() {
        x += crate::font::advance(prefix) + 4;
    }
    // Proportional text: scroll so the cursor stays in view, measuring the real glyphs.
    let room = (right - mode_width(inp) - x - 2).max(4);
    let before = inp.text.get(..inp.cursor).unwrap_or("");
    let mut first = 0;
    while first < before.len() && crate::font::advance(&before[first..]) > room {
        first += before[first..].chars().next().map_or(1, char::len_utf8);
    }
    (x, first, room)
}

/// [`draw_line`] between `left` and `right` (a field of an input form).
pub fn draw_line_in(fb: &mut Framebuffer, inp: &TextInput, prefix: &str, left: i32, right: i32, y: i32, sys: &System) {
    let t = sys.theme;
    let ink = MonoTextStyle::new(BODY, t.ink);
    let muted = MonoTextStyle::new(BODY, t.muted);
    if !prefix.is_empty() {
        text(fb, prefix, Point::new(left, y), muted);
    }
    let (x, first, room) = line_view(inp, prefix, left, right);
    let mode = inp.mode();
    let before = inp.text.get(..inp.cursor).unwrap_or("");
    let rest = &inp.text[first..];
    let shown: String = rest.chars().take(crate::font::fit(rest, room)).collect();
    text(fb, &shown, Point::new(x, y), ink);
    if let Some(r) = inp.selection().filter(|r| !r.is_empty()) {
        // The selected characters on the selection colour, as far as they are shown.
        let end = first + shown.len();
        let (a, b) = (r.start.clamp(first, end), r.end.clamp(first, end));
        if a < b {
            let sx = x + crate::font::advance(&inp.text[first..a]);
            let w = crate::font::advance(&inp.text[a..b]);
            fill(fb, Rectangle::new(Point::new(sx, y - 1), Size::new(w as u32, crate::font::CH as u32 + 1)), t.sel);
            text(fb, &inp.text[a..b], Point::new(sx, y), MonoTextStyle::new(BODY, t.sel_ink));
        }
    }
    let cx = x + crate::font::advance(&before[first..]);
    fill(fb, Rectangle::new(Point::new(cx, y - 1), Size::new(1, crate::font::CH as u32 + 1)), t.accent);
    if !mode.is_empty() {
        let st = MonoTextStyle::new(LABEL, t.sel_ink);
        let w = text_width(mode, st) + 6;
        let bx = right + 2 - w;
        fill(fb, Rectangle::new(Point::new(bx, y - 1), Size::new(w as u32, crate::font::LH as u32 + 2)), t.sel);
        text(fb, mode, Point::new(bx + 3, y), st);
    }
}

/// A tap at `px` on a line drawn by [`draw_line`]: the cursor goes to the nearest character
/// boundary of the text as shown (a tap on the prefix or before the text: the first character
/// shown; past the end: the last one shown).
pub fn tap_line(inp: &mut TextInput, prefix: &str, px: i32) {
    tap_line_in(inp, prefix, 6, crate::WIDTH_I - 6, px);
}

/// A tap at `px` on a line drawn by [`draw_line_in`] with the same `prefix`, `left`, `right`.
pub fn tap_line_in(inp: &mut TextInput, prefix: &str, left: i32, right: i32, px: i32) {
    let (x, first, room) = line_view(inp, prefix, left, right);
    let rest = &inp.text[first..];
    let shown = crate::font::fit(rest, room);
    // Boundaries of the shown characters, as byte offsets, with their x.
    let mut best = (first, (px - x).abs());
    let mut bx = x;
    for (i, c) in rest.char_indices().take(shown) {
        let mut b = [0u8; 4];
        bx += crate::font::advance(c.encode_utf8(&mut b));
        let d = (px - bx).abs();
        if d < best.1 {
            best = (first + i + c.len_utf8(), d);
        }
    }
    inp.anchor = None;
    inp.cursor = best.0;
}

/// A tap at `px` on a line drawn by [`draw_code_line`] with the same `prefix`: the cursor goes
/// to the nearest cell boundary of the text shown.
pub fn tap_code_line(inp: &mut TextInput, prefix: &str, px: i32) {
    let (x, first, cols) = code_view(inp, prefix);
    let cw = crate::font::MONO_W;
    let total = inp.text.chars().count();
    let col = ((px - x + cw / 2).max(0) / cw) as usize;
    let at = (first + col.min(cols)).min(total);
    inp.anchor = None;
    inp.cursor = inp.text.char_indices().nth(at).map_or(inp.text.len(), |(i, _)| i);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn typed(keys: &[Key]) -> TextInput {
        let mut t = TextInput::new();
        for &k in keys {
            t.key(k);
        }
        t
    }

    #[test]
    fn numbers_and_functions_type_like_the_prime() {
        let t = typed(&[Key::Sin, Key::D3, Key::D0]);
        assert_eq!(t.text(), "sin(30)", "sin( puts the cursor inside the brackets");
        assert_eq!(t.cursor(), 6);
        assert_eq!(typed(&[Key::D2, Key::Square, Key::Plus, Key::D1]).text(), "2^2+1");
    }

    /// The badge after `keys`, then what Sin, 8 type (G and R on Alpha, asin( and 8 plain).
    fn after(keys: &[Key]) -> (&'static str, String) {
        let mut t = typed(keys);
        let mode = t.mode();
        t.key(Key::Sin);
        t.key(Key::D8);
        (mode, String::from(t.text()))
    }

    #[test]
    fn shift_and_alpha_work_as_on_numworks() {
        use Key::{Alpha as A, Shift as S};
        let cases: &[(&[Key], &str, &str)] = &[
            (&[], "", "sin(8)"),
            (&[S], "S", "asin(8)"),
            (&[S, S], "", "sin(8)"),
            (&[A], "a", "g8"),
            (&[A, A], "a*", "gr"),
            (&[A, A, A], "", "sin(8)"),
            (&[S, A], "A", "G8"),
            (&[S, A, A], "A*", "GR"),
            (&[S, A, A, A], "", "sin(8)"),
            (&[A, S], "A", "G8"),
            (&[A, S, S], "a", "g8"),
            (&[A, S, A], "A*", "GR"),
            (&[A, A, S], "A*", "GR"),
            (&[A, A, S, S], "a*", "gr"),
            (&[S, A, A, S], "a*", "gr"),
            (&[A, A, S, A], "", "sin(8)"),
        ];
        for &(keys, mode, text) in cases {
            assert_eq!(after(keys), (mode, String::from(text)), "{keys:?}");
        }
        let help = [A, A, Key::Cos, Key::AbC, Key::Square, Key::Eex];
        assert_eq!(typed(&help).text(), "help");
        // In a lock, Shift switches case for good, as NumWorks does: "aBCd".
        let t = typed(&[A, A, Key::Vars, S, Key::Toolbox, Key::Template, S, Key::Xttn]);
        assert_eq!(t.text(), "aBCd");
    }

    /// A PC keyboard's characters type themselves whatever Shift and Alpha are, and leave a lock
    /// on (one-shot Shift or Alpha is used or cancelled).
    #[test]
    fn pc_characters_type_in_every_modifier_state() {
        let states = [
            (Alpha::Off, false),
            (Alpha::Off, true),
            (Alpha::Lower, false),
            (Alpha::Upper, false),
            (Alpha::LowerLock, false),
            (Alpha::UpperLock, false),
        ];
        for (alpha, shift) in states {
            for c in "aAgGzZ#:_;7+-*/=<>. ".chars() {
                let mut t = TextInput { alpha, shift, ..TextInput::new() };
                for k in keys_for_char(c, alpha, shift) {
                    t.key(k);
                }
                let after = if matches!(alpha, Alpha::LowerLock | Alpha::UpperLock) { alpha } else { Alpha::Off };
                let what = alloc::format!("{c:?} from {alpha:?} shift {shift}");
                assert_eq!(t.text(), String::from(c), "{what}");
                assert_eq!((t.alpha, t.shift), (after, false), "{what}");
            }
        }
        // The keys themselves, for the owner's cases.
        assert_eq!(keys_for_char('a', Alpha::Off, false), [Key::Alpha, Key::Vars]);
        assert_eq!(keys_for_char('A', Alpha::Off, false), [Key::Shift, Key::Alpha, Key::Vars]);
        assert_eq!(keys_for_char('a', Alpha::LowerLock, false), [Key::Vars]);
        assert_eq!(keys_for_char('A', Alpha::LowerLock, false), [Key::Shift, Key::Vars, Key::Shift]);
        assert_eq!(keys_for_char('A', Alpha::UpperLock, false), [Key::Vars]);
        assert_eq!(keys_for_char('a', Alpha::UpperLock, false), [Key::Shift, Key::Vars, Key::Shift]);
        assert_eq!(keys_for_char('7', Alpha::LowerLock, false), [Key::Alpha, Key::D7, Key::Alpha, Key::Alpha]);
    }

    #[test]
    fn shift_types_second_functions() {
        assert_eq!(typed(&[Key::Shift, Key::Sin]).text(), "asin()");
        assert_eq!(typed(&[Key::Shift, Key::D3, Key::D2]).text(), "pi2", "shift is one-shot");
        assert_eq!(typed(&[Key::Shift, Key::Dot, Key::Shift, Key::D4, Key::Shift, Key::D5]).text(), "=<>");
    }

    #[test]
    fn editing() {
        let mut t = typed(&[Key::D1, Key::D2, Key::D3]);
        t.key(Key::Left);
        t.key(Key::Backspace);
        assert_eq!(t.text(), "13");
        t.key(Key::Shift);
        t.key(Key::Up);
        t.key(Key::Esc);
        assert_eq!((t.cursor(), t.selecting()), (0, false), "Shift+Up, Esc: the start of the line");
        t.key(Key::Shift);
        t.key(Key::Backspace);
        assert_eq!(t.text(), "3", "shift+backspace deletes after the cursor");
        assert_eq!(t.key(Key::Enter), Input::Submit("3".into()));
        assert_eq!(t.text(), "");
        assert_eq!(t.key(Key::Up), Input::Unhandled(Key::Up));
    }

    #[test]
    fn shift_and_the_arrows_select() {
        let mut t = typed(&[Key::D1, Key::Plus, Key::D2, Key::D3]);
        t.key(Key::Shift);
        assert_eq!(t.key(Key::Left), Input::Changed);
        assert_eq!(t.selected(), "3");
        assert!(!t.shift, "Shift is used");
        t.key(Key::Left);
        assert_eq!(t.selected(), "23", "the arrows alone go on selecting");
        t.key(Key::Right);
        assert_eq!(t.selected(), "3");
        t.key(Key::Up);
        assert_eq!(t.selected(), "1+23", "↑: to the start of the line");
        assert_eq!(t.key(Key::Esc), Input::Changed, "Esc ends the selection");
        assert_eq!((t.selected(), t.cursor(), t.text()), ("", 0, "1+23"));
        assert_eq!(t.key(Key::Esc), Input::Unhandled(Key::Esc), "then Esc is the app's again");
        // Shift+Down: to the end; typing replaces the selection.
        t.key(Key::Right);
        t.key(Key::Shift);
        t.key(Key::Down);
        assert_eq!(t.selected(), "+23");
        t.key(Key::D9);
        assert_eq!((t.text(), t.selecting()), ("19", false));
        // Backspace deletes the selection; Shift+Backspace too.
        let mut t = typed(&[Key::D1, Key::D2, Key::D3]);
        for k in [Key::Shift, Key::Left, Key::Left, Key::Backspace] {
            t.key(k);
        }
        assert_eq!(t.text(), "1");
        // A function key over a selection: the function in its place, the cursor inside.
        let mut t = typed(&[Key::D1, Key::D2]);
        for k in [Key::Shift, Key::Left, Key::Sin] {
            t.key(k);
        }
        assert_eq!((t.text(), t.cursor()), ("1sin()", 5));
        // Enter submits the whole line and ends the selection.
        let mut t = typed(&[Key::D1, Key::D2]);
        t.key(Key::Shift);
        t.key(Key::Left);
        assert_eq!(t.key(Key::Enter), Input::Submit("12".into()));
        assert!(!t.selecting());
    }

    #[test]
    fn cut_copy_paste() {
        use crate::clipboard::Clip;
        let mut sys = System::default();
        let mut t = typed(&[Key::D1, Key::Plus, Key::D2]);
        assert!(!t.clip(Clip::Paste, &mut sys), "nothing to paste");
        assert!(t.clip(Clip::Copy, &mut sys), "nothing selected: the whole line");
        assert_eq!((sys.clipboard.as_str(), t.text()), ("1+2", "1+2"));
        for k in [Key::Shift, Key::Left, Key::Left] {
            t.key(k);
        }
        assert!(t.clip(Clip::Cut, &mut sys));
        assert_eq!((sys.clipboard.as_str(), t.text(), t.cursor()), ("+2", "1", 1));
        assert!(t.clip(Clip::Paste, &mut sys));
        assert!(t.clip(Clip::Paste, &mut sys));
        assert_eq!((t.text(), t.cursor()), ("1+2+2", 5), "pasted at the cursor, which goes after it");
        // Paste replaces the selection, on one line.
        sys.clipboard = "x\ny".into();
        for k in [Key::Shift, Key::Up] {
            t.key(k);
        }
        t.clip(Clip::Paste, &mut sys);
        assert_eq!(t.text(), "x y");
        // Shift and Alpha stay as they are (the host cancels its own Shift).
        t.shift = true;
        t.clip(Clip::Paste, &mut sys);
        assert!(t.shift);
        // An empty line has nothing to cut or copy.
        let mut e = TextInput::new();
        assert!(!e.clip(Clip::Copy, &mut sys) && !e.clip(Clip::Cut, &mut sys));
        assert_eq!(sys.clipboard, "x\ny", "left as it was");
    }

    #[test]
    fn the_selection_is_drawn_highlighted() {
        let sys = System::default();
        let mut t = TextInput::new();
        t.set("12345");
        let lit = |t: &TextInput, code: bool| {
            let mut fb = Framebuffer::new();
            if code {
                draw_code_line(&mut fb, t, "", 100, &sys);
            } else {
                draw_line(&mut fb, t, "", 100, &sys);
            }
            (0..crate::WIDTH_I as u32).filter(|&x| fb.pixel(x, 100) == Some(sys.theme.sel)).count()
        };
        // (The light theme's selection colour is its ink: count, and compare.)
        let none = (lit(&t, false), lit(&t, true));
        t.key(Key::Shift);
        t.key(Key::Left);
        let one = (lit(&t, false), lit(&t, true));
        assert!(one.0 > none.0 && one.1 > none.1, "a highlight");
        t.key(Key::Left);
        assert!(lit(&t, false) > one.0 && lit(&t, true) > one.1, "it grows with the selection");
    }

    #[test]
    fn the_bracket_key_closes_an_open_bracket() {
        let t = typed(&[Key::Paren, Key::D1, Key::Plus, Key::D2]);
        assert_eq!((t.text(), t.cursor()), ("(1+2)", 4), "a pair, cursor inside");
        let t = typed(&[Key::Paren, Key::D1, Key::Paren]);
        assert_eq!((t.text(), t.cursor()), ("(1)", 3), "it steps over the ) typed with the (");
        let t = typed(&[Key::Paren, Key::Paren]);
        assert_eq!((t.text(), t.cursor()), ("(())", 2), "an empty pair: another inside");
        // The owner's sequence: (), then after it, Backspace, then the bracket key again.
        let t = typed(&[Key::Paren, Key::Right, Key::Backspace, Key::Paren]);
        assert_eq!((t.text(), t.cursor()), ("()", 2), "an open ( left alone is closed");
        let mut t = TextInput::new();
        t.set("diff(sin");
        t.key(Key::Paren);
        assert_eq!(t.text(), "diff(sin()", "after a name: a call, not a close");
        let mut t = TextInput::new();
        t.set("2*(3+");
        t.key(Key::Paren);
        assert_eq!(t.text(), "2*(3+()", "after an operator: a group");
        let mut t = TextInput::new();
        t.set("(2x");
        t.key(Key::Paren);
        assert_eq!(t.text(), "(2x)", "after a one-letter variable: closes");
        let mut t = TextInput::new();
        t.set("(x^2+1");
        t.key(Key::Paren);
        assert_eq!((t.text(), t.cursor()), ("(x^2+1)", 7), "an unclosed ( gets its )");
        t.key(Key::Paren);
        assert_eq!(t.text(), "(x^2+1)()", "then balanced: a new pair");
        let t = typed(&[Key::Shift, Key::Paren]);
        assert_eq!(t.text(), "[]", "Shift still gives square brackets");
    }

    /// The column of the caret as drawn by `draw` (accent pixels on row `y`).
    fn caret_x(inp: &TextInput, draw: impl Fn(&mut Framebuffer, &TextInput, &System)) -> i32 {
        let sys = System::default();
        let mut fb = Framebuffer::new();
        draw(&mut fb, inp, &sys);
        (0..crate::WIDTH_I as u32).find(|&x| fb.pixel(x, 101) == Some(sys.theme.accent)).expect("a caret") as i32
    }

    #[test]
    fn tapping_the_caret_finds_its_place() {
        // Short and scrolled lines, with and without a prefix, proportional and fixed cells.
        let long = "1234567890+sin(x)*cos(y)-sqrt(2)/3+ln(42)-abs(-7)+1234567890+exp(1)";
        for text in ["12+sin(30)", long] {
            for prefix in ["", "RPN"] {
                let mut t = TextInput::new();
                t.set(text);
                for at in 0..=text.len() {
                    t.cursor = at;
                    let x = caret_x(&t, |fb, t, sys| draw_line(fb, t, prefix, 100, sys));
                    tap_line(&mut t, prefix, x);
                    assert_eq!(t.cursor(), at, "{text:?} {prefix:?}");
                    let x = caret_x(&t, |fb, t, sys| draw_code_line(fb, t, prefix, 100, sys));
                    tap_code_line(&mut t, prefix, x);
                    assert_eq!(t.cursor(), at, "code line {text:?} {prefix:?}");
                }
            }
        }
    }

    #[test]
    fn taps_on_a_line() {
        let mut t = TextInput::new();
        t.set("12+3");
        tap_line(&mut t, "", 0);
        assert_eq!(t.cursor(), 0, "before the text: the start");
        tap_line(&mut t, "", 300);
        assert_eq!(t.cursor(), 4, "past the end: the end");
        // Halfway into the "2": the nearer side.
        let x2 = 6 + crate::font::advance("1");
        let w2 = crate::font::advance("2");
        tap_line(&mut t, "", x2 + 1);
        assert_eq!(t.cursor(), 1, "left half of the 2: before it");
        tap_line(&mut t, "", x2 + w2 - 1);
        assert_eq!(t.cursor(), 2, "right half: after it");
        t.key(Key::D9);
        assert_eq!(t.text(), "129+3", "typing goes where the tap put the cursor");
        tap_line(&mut t, "RPN", 6);
        assert_eq!(t.cursor(), 0, "on the prefix: the start");
    }

    #[test]
    fn a_tap_on_a_scrolled_line_lands_on_the_text_shown() {
        let mut t = TextInput::new();
        let s: String = core::iter::repeat_n("1234567890", 8).collect();
        t.set(&s); // cursor at the end: the line is scrolled
        let (x, first, _) = line_view(&t, "", 6, crate::WIDTH_I - 6);
        assert!(first > 0, "scrolled");
        tap_line(&mut t, "", x + crate::font::advance(&s[first..first + 3]));
        assert_eq!(t.cursor(), first + 3, "three characters into what is shown");
        // On the left edge: the first character shown (the view then scrolls back to show
        // what is before it, so taps there page backwards).
        t.set(&s);
        tap_line(&mut t, "", 0);
        assert_eq!(t.cursor(), first);
        assert!(line_view(&t, "", 6, crate::WIDTH_I - 6).1 < first, "scrolled back");
        let mut c = TextInput::new();
        c.set(&s);
        let (cx, cfirst, _) = code_view(&c, "> ");
        assert!(cfirst > 0);
        tap_code_line(&mut c, "> ", cx + 2 * crate::font::MONO_W);
        assert_eq!(c.cursor(), cfirst + 2);
    }
}
