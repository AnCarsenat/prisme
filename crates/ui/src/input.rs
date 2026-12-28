//! One-line text entry with the HP Prime's keyboard rules.
//!
//! - **Alpha**: next key types its capital letter. **Alpha twice**: capitals lock. Alpha again: off.
//! - **Shift, Alpha**: next key types a small letter. Twice: small letters lock.
//! - **Shift**: next key types its second function (`asin(`, `sqrt(`, `pi`, `=`, `<`, `>`...).
//! - Otherwise keys type what is printed on them: digits, operators, `sin(`, `^2`...
//! - Backspace deletes before the cursor (Shift+Backspace: after). ←→ move (Shift: line ends).
//! - Enter submits. Other keys (↑↓, Esc, Menu...) are left to the app.

use alloc::string::String;

use embedded_graphics::mono_font::MonoTextStyle;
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

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn cursor(&self) -> usize {
        self.cursor
    }

    /// Replace the line (history recall), cursor at the end.
    pub fn set(&mut self, s: &str) {
        self.text = s.into();
        self.cursor = self.text.len();
    }

    /// Type `s` at the cursor, as if keyed in (ends Shift and one-shot Alpha).
    pub fn type_text(&mut self, s: &str) {
        self.insert(s);
        self.shift = false;
        if matches!(self.alpha, Alpha::Upper | Alpha::Lower) {
            self.alpha = Alpha::Off;
        }
    }

    /// Type `s`, then put the cursor `back` characters before its end (templates such as
    /// `for i in range():` with the cursor inside the brackets).
    pub fn type_template(&mut self, s: &str, back: usize) {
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

    /// Short mode label for display: "", "A", "A·", "a", "a·", with a trailing "S" for Shift.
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
                return Input::Submit(line);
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
                self.cursor = if self.shift { 0 } else { self.cursor.saturating_sub(1) };
                self.shift = false;
                return Input::Changed;
            }
            Key::Right => {
                self.cursor = if self.shift { self.text.len() } else { (self.cursor + 1).min(self.text.len()) };
                self.shift = false;
                return Input::Changed;
            }
            _ => {}
        }

        if key == Key::Paren && !self.shift && self.alpha == Alpha::Off && self.closes_paren() {
            // A bracket is left open: the bracket key closes it.
            self.insert(")");
            return Input::Changed;
        }
        match typed_text(key, &mut self.alpha, &mut self.shift) {
            Some(s) => {
                self.insert(&s);
                Input::Changed
            }
            None => Input::Unhandled(key),
        }
    }

    /// True when the line has a "(" without its ")", open before the cursor, and the key can't
    /// be starting a call or a group (after a name, an operator, a comma or another "(", it
    /// opens a pair as usual).
    fn closes_paren(&self) -> bool {
        let depth = |s: &str| {
            s.chars().fold(0i32, |d, c| match c {
                '(' => d + 1,
                ')' => d - 1,
                _ => d,
            })
        };
        let before = &self.text[..self.cursor];
        depth(&self.text) > 0 && depth(before) > 0 && ends_with_value(before.chars().rev())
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

/// Shift and Alpha, the Prime's way: Shift toggles; Alpha gives one capital, twice caps lock,
/// again off; Shift then Alpha gives one small letter, twice small-letter lock. Returns true
/// when `key` was one of them. Shared by every text entry so they all type the same.
pub fn modifier_key(key: Key, alpha: &mut Alpha, shift: &mut bool) -> bool {
    match key {
        Key::Shift => *shift = !*shift,
        Key::Alpha => {
            *alpha = if *shift {
                *shift = false;
                if *alpha == Alpha::Lower {
                    Alpha::LowerLock
                } else {
                    Alpha::Lower
                }
            } else {
                match *alpha {
                    Alpha::Off => Alpha::Upper,
                    Alpha::Upper => Alpha::UpperLock,
                    _ => Alpha::Off,
                }
            };
        }
        _ => return false,
    }
    true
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

/// [`draw_line`] in fixed-width cells, for code and the terminal (Shell, Python).
pub fn draw_code_line(fb: &mut Framebuffer, inp: &TextInput, prefix: &str, y: i32, sys: &System) {
    let t = sys.theme;
    let code = MonoTextStyle::new(crate::font::CODE, t.ink);
    let mut x = 6;
    if !prefix.is_empty() {
        x = text(fb, prefix, Point::new(x, y), MonoTextStyle::new(crate::font::CODE, t.muted)) + 2;
    }
    let cw = crate::font::MONO_W;
    let mode = inp.mode();
    let mode_w = if mode.is_empty() { 0 } else { text_width(mode, MonoTextStyle::new(LABEL, t.ink)) + 10 };
    let cols = ((crate::WIDTH_I - 6 - mode_w - x) / cw).max(1) as usize;
    let cursor = inp.text.get(..inp.cursor).unwrap_or("").chars().count();
    let first = cursor.saturating_sub(cols.saturating_sub(1));
    let shown: String = inp.text.chars().skip(first).take(cols).collect();
    text(fb, &shown, Point::new(x, y), code);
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

/// [`draw_line`] between `left` and `right` (a field of an input form).
pub fn draw_line_in(fb: &mut Framebuffer, inp: &TextInput, prefix: &str, left: i32, right: i32, y: i32, sys: &System) {
    let t = sys.theme;
    let ink = MonoTextStyle::new(BODY, t.ink);
    let muted = MonoTextStyle::new(BODY, t.muted);
    let mut x = left;
    if !prefix.is_empty() {
        x = text(fb, prefix, Point::new(x, y), muted) + 4;
    }
    let mode = inp.mode();
    let mode_w = if mode.is_empty() { 0 } else { text_width(mode, MonoTextStyle::new(LABEL, t.ink)) + 10 };
    // Proportional text: scroll so the cursor stays in view, measuring the real glyphs.
    let room = (right - mode_w - x - 2).max(4);
    let before = inp.text.get(..inp.cursor).unwrap_or("");
    let mut first = 0;
    while first < before.len() && crate::font::advance(&before[first..]) > room {
        first += before[first..].chars().next().map_or(1, char::len_utf8);
    }
    let rest = &inp.text[first..];
    let shown: String = rest.chars().take(crate::font::fit(rest, room)).collect();
    text(fb, &shown, Point::new(x, y), ink);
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

    #[test]
    fn alpha_one_shot_lock_and_lowercase() {
        // Alpha G = "G", then back to numbers: 7.
        assert_eq!(typed(&[Key::Alpha, Key::Sin, Key::D7]).text(), "G7");
        // Alpha Alpha locks capitals.
        assert_eq!(typed(&[Key::Alpha, Key::Alpha, Key::Sin, Key::D8]).text(), "GR");
        // Shift Alpha: one small letter. Twice: lock.
        assert_eq!(typed(&[Key::Shift, Key::Alpha, Key::Cos, Key::D9]).text(), "h9");
        let help = [Key::Shift, Key::Alpha, Key::Shift, Key::Alpha, Key::Cos, Key::AbC, Key::Square, Key::Eex];
        assert_eq!(typed(&help).text(), "help");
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
        t.key(Key::Left);
        assert_eq!(t.cursor(), 0);
        t.key(Key::Shift);
        t.key(Key::Backspace);
        assert_eq!(t.text(), "3", "shift+backspace deletes after the cursor");
        assert_eq!(t.key(Key::Enter), Input::Submit("3".into()));
        assert_eq!(t.text(), "");
        assert_eq!(t.key(Key::Up), Input::Unhandled(Key::Up));
    }

    #[test]
    fn the_bracket_key_closes_an_open_bracket() {
        let t = typed(&[Key::Paren, Key::D1, Key::Plus, Key::D2]);
        assert_eq!((t.text(), t.cursor()), ("(1+2)", 4), "a pair, cursor inside");
        let t = typed(&[Key::Paren, Key::D1, Key::Paren]);
        assert_eq!(t.text(), "(1())", "balanced line: a new pair (Right steps over the ))");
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
}
