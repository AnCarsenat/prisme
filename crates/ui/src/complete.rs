//! Autocompletion for function names, from the [`catalog`](crate::catalog).
//!
//! As a name is typed (two letters or more), the matching commands pop up above the entry line,
//! shortest first, the first one highlighted. **Up/Down** choose, **Right** (or a tap) completes
//! the name with its brackets and the cursor inside, **Esc** hides the list until the name
//! changes; Enter still evaluates the line. Keys the list does not use go on to the entry as usual. The highlighted
//! command's help ("factor(expr): factor  e.g. factor(x^2-1)") shows on a line above the list.

use alloc::string::String;
use alloc::vec::Vec;

use embedded_graphics::mono_font::MonoTextStyle;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::{PrimitiveStyle, Rectangle};
use prisme_hal::{Framebuffer, Key};

use crate::catalog::{complete, help_line, Doc};
use crate::font::{BODY, CW, LABEL, ROW};
use crate::{fill, text, System, WIDTH_I};

/// Lines shown at once.
const SHOWN: usize = 5;
/// Letters typed before the list appears.
const MIN_PREFIX: usize = 2;

/// What a key did to the list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Completed {
    /// Not a key for the list: give it to the entry.
    NotMine,
    Redraw,
    /// Type this at the cursor: the rest of the name, and "()" for a function.
    Insert(String),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Completion {
    word: String,
    matches: Vec<&'static Doc>,
    /// Highlighted line.
    sel: usize,
    /// Esc pressed for this word: stay hidden until it changes.
    dismissed: Option<String>,
    /// The function whose brackets the cursor is in, and which argument (0-based).
    call: Option<(&'static Doc, usize)>,
}

impl Completion {
    pub fn new() -> Self {
        Self::default()
    }

    /// The name being typed changed (call after every edit). `cas`: offer CAS commands too.
    pub fn update(&mut self, word: &str, cas: bool) {
        if word == self.word {
            return;
        }
        self.word = word.into();
        self.sel = 0;
        self.matches = if word.len() >= MIN_PREFIX { complete(word, cas) } else { Vec::new() };
        if self.dismissed.as_deref() != Some(word) {
            self.dismissed = None;
        }
    }

    /// The function the cursor is inside (see [`call_context`]), for its argument hint.
    pub fn set_call(&mut self, ctx: Option<(String, usize)>, cas: bool) {
        self.call = ctx.and_then(|(name, arg)| {
            crate::catalog::lookup(&name)
                .filter(|d| !d.args.is_empty() && (cas || d.at == crate::catalog::Where::Home))
                .map(|d| (d, arg))
        });
    }

    pub fn visible(&self) -> bool {
        !self.matches.is_empty() && self.dismissed.is_none()
    }

    /// The names offered, for tests.
    pub fn names(&self) -> Vec<&'static str> {
        self.matches.iter().map(|d| d.name).collect()
    }

    /// Help for the highlighted command (or the first one).
    pub fn help(&self) -> Option<String> {
        self.visible().then(|| help_line(self.matches[self.sel.min(self.matches.len() - 1)]))
    }

    fn accept(&mut self, i: usize) -> Completed {
        let d = self.matches[i];
        let mut rest = String::from(&d.name[self.word.len()..]);
        if !d.args.is_empty() {
            rest.push_str("()");
        }
        self.matches.clear();
        self.sel = 0;
        Completed::Insert(rest)
    }

    pub fn key(&mut self, key: Key) -> Completed {
        if !self.visible() {
            return Completed::NotMine;
        }
        let n = self.matches.len();
        match key {
            Key::Down => self.sel = (self.sel + 1) % n,
            Key::Up => self.sel = (self.sel + n - 1) % n,
            Key::Right => return self.accept(self.sel.min(n - 1)),
            Key::Esc => {
                self.dismissed = Some(self.word.clone());
                self.sel = 0;
            }
            _ => return Completed::NotMine,
        }
        Completed::Redraw
    }

    fn first(&self) -> usize {
        self.sel.saturating_sub(SHOWN - 1)
    }

    fn rect(&self, bottom: i32) -> Rectangle {
        let w = self.matches.iter().map(|d| label(d).len() as i32).max().unwrap_or(4) * CW + 10;
        let w = w.min(WIDTH_I - 8);
        let h = self.matches.len().min(SHOWN) as i32 * ROW + 2;
        Rectangle::new(Point::new(4, bottom - h), Size::new(w as u32, h as u32))
    }

    /// A tap at (x, y) with the list drawn above `bottom`: complete that line.
    pub fn tap(&mut self, x: i32, y: i32, bottom: i32) -> Completed {
        if !self.visible() {
            return Completed::NotMine;
        }
        let r = self.rect(bottom);
        if !r.contains(Point::new(x, y)) {
            return Completed::NotMine;
        }
        let i = self.first() + ((y - r.top_left.y - 1) / ROW).max(0) as usize;
        if i < self.matches.len() {
            self.accept(i)
        } else {
            Completed::NotMine
        }
    }

    /// Draw the list just above `bottom` (the entry line's top); or, inside a function's
    /// brackets, its arguments with the current one in the accent colour.
    pub fn draw(&self, fb: &mut Framebuffer, bottom: i32, sys: &System) {
        if !self.visible() {
            if let Some((d, arg)) = self.call {
                self.draw_call(fb, d, arg, bottom, sys);
            }
            return;
        }
        let t = sys.theme;
        let r = self.rect(bottom);
        fill(fb, r, t.paper);
        let _ = r.into_styled(PrimitiveStyle::with_stroke(t.ink, 1)).draw(fb);
        let first = self.first();
        for (k, d) in self.matches.iter().enumerate().skip(first).take(SHOWN) {
            let y = r.top_left.y + 1 + (k - first) as i32 * ROW;
            let on = self.sel == k;
            if on {
                fill(
                    fb,
                    Rectangle::new(Point::new(r.top_left.x + 1, y), Size::new(r.size.width - 2, ROW as u32)),
                    t.sel,
                );
            }
            let ink = if on { t.sel_ink } else { t.ink };
            // The typed part in ink, the rest muted: what Enter would add.
            let x = r.top_left.x + 4;
            text(fb, &self.word, Point::new(x, y + 1), MonoTextStyle::new(BODY, ink));
            let rest = &label(d)[self.word.len()..];
            let x2 = x + self.word.len() as i32 * CW;
            text(fb, rest, Point::new(x2, y + 1), MonoTextStyle::new(BODY, if on { ink } else { t.muted }));
        }
        // The highlighted command's help, on a line just above the list.
        if let Some(mut h) = self.help() {
            // Without the example if the whole line does not fit.
            if h.len() as i32 * crate::font::LW > WIDTH_I - 12 {
                h = crate::catalog::help_short(self.matches[self.sel.min(self.matches.len() - 1)]);
            }
            let y = r.top_left.y - crate::font::LROW - 1;
            // A full-width band, so nothing of the history shows through around the text.
            let band = Rectangle::new(Point::new(0, y - 2), Size::new(WIDTH_I as u32, crate::font::LROW as u32 + 2));
            fill(fb, band, t.paper);
            text(fb, &h, Point::new(6, y), MonoTextStyle::new(LABEL, t.muted));
        }
        {
            let st = MonoTextStyle::new(LABEL, t.muted);
            let hint = "> : complete";
            let x = r.top_left.x + r.size.width as i32 + 4;
            let w = hint.len() as i32 * crate::font::LW;
            if x + w < WIDTH_I {
                let back = Rectangle::new(Point::new(x - 2, bottom - ROW), Size::new(w as u32 + 4, ROW as u32));
                fill(fb, back, t.paper);
                text(fb, hint, Point::new(x, bottom - ROW + 1), st);
            }
        }
    }
}

impl Completion {
    fn draw_call(&self, fb: &mut Framebuffer, d: &Doc, arg: usize, bottom: i32, sys: &System) {
        let t = sys.theme;
        let lw = crate::font::LW;
        let y = bottom - crate::font::LROW - 1;
        let band = Rectangle::new(Point::new(0, y - 2), Size::new(WIDTH_I as u32, crate::font::LROW as u32 + 2));
        fill(fb, band, t.paper);
        let muted = MonoTextStyle::new(LABEL, t.muted);
        let mut x = 6;
        let mut put = |fb: &mut Framebuffer, s: &str, st: MonoTextStyle<'_, embedded_graphics::pixelcolor::Rgb565>| {
            text(fb, s, Point::new(x, y), st);
            x += s.len() as i32 * lw;
        };
        put(fb, &alloc::format!("{}(", d.name), muted);
        let args: Vec<&str> = d.args.split(", ").collect();
        for (k, a) in args.iter().enumerate() {
            if k > 0 {
                put(fb, ", ", muted);
            }
            // Optional arguments are written [, a, b]: the brackets are part of the text.
            let st = if k == arg.min(args.len() - 1) { MonoTextStyle::new(LABEL, t.accent) } else { muted };
            put(fb, a, st);
        }
        put(fb, &alloc::format!("): {}", d.about), muted);
    }
}

/// The function whose brackets end `before` (the text up to the cursor), and how many commas
/// precede the cursor inside them: `limit(sin(x)/x, x` is ("limit", 1).
pub fn call_context(before: &str) -> Option<(String, usize)> {
    let mut depth = 0i32;
    let mut commas = 0;
    for (i, c) in before.char_indices().rev() {
        match c {
            ')' | ']' => depth += 1,
            '[' if depth > 0 => depth -= 1,
            '(' if depth > 0 => depth -= 1,
            '[' => return None, // inside a list, not a call
            '(' => {
                let name = word_before(before, i);
                return (!name.is_empty()).then(|| (String::from(name), commas));
            }
            ',' if depth == 0 => commas += 1,
            _ => {}
        }
    }
    None
}

/// "factor(expr)" or "pi".
fn label(d: &Doc) -> String {
    if d.args.is_empty() {
        d.name.into()
    } else {
        alloc::format!("{}({})", d.name, d.args)
    }
}

/// The name being typed: the letters, digits and underscores just before `cursor` in `line`,
/// if they start with a letter and the cursor is at the end of the name (not inside a word).
pub fn word_before(line: &str, cursor: usize) -> &str {
    let cursor = cursor.min(line.len());
    let (Some(head), Some(tail)) = (line.get(..cursor), line.get(cursor..)) else { return "" };
    if tail.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_') {
        return "";
    }
    let start = head.rfind(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).map_or(0, |i| i + 1);
    let w = &head[start..];
    if w.starts_with(|c: char| c.is_ascii_alphabetic()) {
        w
    } else {
        ""
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words() {
        assert_eq!(word_before("2*fac", 5), "fac");
        assert_eq!(word_before("sin(x)+co", 9), "co");
        assert_eq!(word_before("12", 2), "");
        assert_eq!(word_before("normald_c", 9), "normald_c");
        assert_eq!(word_before("factor", 3), "", "inside a word: nothing to complete");
    }

    #[test]
    fn offers_cas_names_only_in_the_cas() {
        let mut c = Completion::new();
        c.update("fa", true);
        assert_eq!(c.names(), ["factor", "factorial"]);
        c.update("int", true);
        assert_eq!(c.names(), ["int", "integrate"], "the name as typed first");
        assert_eq!(c.key(Key::Right), Completed::Insert("()".into()));
        c.update("fa", false);
        assert!(!c.visible() || c.names() == ["factor", "factorial"]);
        let mut home = Completion::new();
        home.update("si", false);
        assert_eq!(home.names(), ["sin", "sinh"], "Home view: its own functions only");
        home.update("s", false);
        assert!(!home.visible(), "one letter is not enough");
    }

    #[test]
    fn right_completes_up_down_choose() {
        let mut c = Completion::new();
        c.update("fa", true);
        assert_eq!(c.key(Key::Enter), Completed::NotMine, "Enter still evaluates");
        assert!(c.help().unwrap().starts_with("factor(expr)"), "the first match is highlighted");
        c.key(Key::Down);
        assert!(c.help().unwrap().starts_with("factorial(n)"));
        c.key(Key::Down);
        assert!(c.help().unwrap().starts_with("factor(expr)"), "wraps");
        c.key(Key::Up);
        assert_eq!(c.key(Key::Right), Completed::Insert("ctorial()".into()));
        assert!(!c.visible());
    }

    #[test]
    fn esc_hides_until_the_word_changes() {
        let mut c = Completion::new();
        c.update("si", false);
        c.key(Key::Esc);
        assert!(!c.visible());
        c.update("si", false);
        assert!(!c.visible());
        c.update("sin", false);
        assert!(c.visible(), "sinh still matches");
    }

    #[test]
    fn constants_complete_without_brackets() {
        let mut c = Completion::new();
        c.update("an", false);
        assert_eq!(c.key(Key::Right), Completed::Insert("s".into()));
    }

    #[test]
    fn inside_a_call() {
        assert_eq!(call_context("limit(sin(x)/x, x"), Some(("limit".into(), 1)));
        assert_eq!(call_context("2+limit("), Some(("limit".into(), 0)));
        assert_eq!(call_context("int(f(x), x, 0, "), Some(("int".into(), 3)));
        assert_eq!(call_context("sin(x)+1"), None, "closed: outside");
        assert_eq!(call_context("det([[1,2],[3,"), None, "inside a matrix");
        assert_eq!(call_context("(1+2"), None, "a bracket, not a call");
        let mut c = Completion::new();
        c.set_call(call_context("limit(x"), true);
        assert!(c.call.is_some());
        c.set_call(call_context("limit(x"), false);
        assert!(c.call.is_none(), "limit is a CAS command: no hint in Calc");
    }
}
