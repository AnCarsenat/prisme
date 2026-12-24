//! Autocompletion for function names, from the [`catalog`](crate::catalog).
//!
//! As a name is typed (two letters or more), the matching commands pop up above the entry line,
//! shortest first, the first one highlighted. **Up/Down** choose, **Right** (or a tap) completes
//! the name with its brackets and the cursor inside, **Esc** hides the list until the name
//! changes; Enter still evaluates the line. Keys the list does not use go on to the entry as usual. The highlighted
//! command's help ("factor(expr): factor  e.g. factor(x^2-1)") shows on a line above the list.
//!
//! Besides the catalog, an app may offer names known only at run time ([`Extra`]: the functions
//! of the user's programs) with [`Completion::set_extra`]. They are always functions, and a
//! catalog name keeps its place before them where the order would tie.

use alloc::string::String;
use alloc::vec::Vec;

use embedded_graphics::mono_font::MonoTextStyle;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::{PrimitiveStyle, Rectangle};
use prisme_hal::{Framebuffer, Key};

use crate::catalog::{complete, help_line, Doc};
use crate::font::{BODY, LABEL, ROW};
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

/// A name offered besides the catalog, known only at run time: a program's function.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Extra {
    pub name: String,
    /// What goes in the brackets, as written: "r, h=1" ("" for none; the brackets still come).
    pub args: String,
    /// Where it comes from, for the help line: "from geo.py".
    pub about: String,
}

/// One line of the list: a catalog entry, or one of [`Completion::set_extra`]'s (its index).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Item {
    Doc(&'static Doc),
    Extra(usize),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Completion {
    word: String,
    /// The CAS's names too (as of the last [`Completion::update`]).
    cas: bool,
    matches: Vec<Item>,
    /// Highlighted line.
    sel: usize,
    /// Esc pressed for this word: stay hidden until it changes.
    dismissed: Option<String>,
    /// The function whose brackets the cursor is in, and which argument (0-based).
    call: Option<(Item, usize)>,
    /// The brackets the cursor is in, known or not (see [`Completion::wants_extra`]).
    call_ctx: Option<(String, usize)>,
    /// Names offered besides the catalog.
    extra: Vec<Extra>,
}

impl Completion {
    pub fn new() -> Self {
        Self::default()
    }

    /// The name being typed changed (call after every edit). `cas`: offer CAS commands too.
    pub fn update(&mut self, word: &str, cas: bool) {
        if word == self.word && cas == self.cas {
            return;
        }
        self.word = word.into();
        self.cas = cas;
        self.sel = 0;
        self.find();
        if self.dismissed.as_deref() != Some(word) {
            self.dismissed = None;
        }
    }

    /// The matches for the word: the catalog's, then the extra names (only sorted together when
    /// there are any, so the catalog alone costs what it did).
    fn find(&mut self) {
        if self.word.len() < MIN_PREFIX {
            self.matches.clear();
            return;
        }
        self.matches = complete(&self.word, self.cas).into_iter().map(Item::Doc).collect();
        let n = self.matches.len();
        let (word, cas) = (&self.word, self.cas);
        self.matches.extend(
            self.extra
                .iter()
                .enumerate()
                .filter(|(_, e)| e.name.starts_with(word.as_str()) && builtin(&e.name, cas).is_none())
                .map(|(i, _)| Item::Extra(i)),
        );
        if self.matches.len() > n {
            // As the catalog orders, and a catalog name first where that ties (stable sort).
            let extra = &self.extra;
            let name = |it: &Item| match *it {
                Item::Doc(d) => d.name,
                Item::Extra(i) => extra[i].name.as_str(),
            };
            self.matches.sort_by(|a, b| {
                let key = |it: &Item| {
                    let n = name(it);
                    (n != word.as_str(), n.len(), n)
                };
                key(a).cmp(&key(b)).then_with(|| matches!(a, Item::Extra(_)).cmp(&matches!(b, Item::Extra(_))))
            });
        }
    }

    /// Offer these names besides the catalog (replacing the last ones); `Vec::new()` takes them
    /// away. A name the catalog has where completion runs is not offered twice.
    pub fn set_extra(&mut self, extra: Vec<Extra>) {
        if extra == self.extra {
            return;
        }
        let sel = self.matches.get(self.sel).map(|&it| String::from(self.name(it)));
        self.extra = extra;
        self.find();
        // Keep the highlighted name if it is still there.
        self.sel = sel.and_then(|s| self.matches.iter().position(|&it| self.name(it) == s)).unwrap_or(0);
        self.resolve_call();
    }

    /// The extra names offered (as last given to [`Completion::set_extra`]).
    pub fn extra(&self) -> &[Extra] {
        &self.extra
    }

    /// Whether the app should read its extra names again (with [`Completion::set_extra`]) before
    /// passing `word` and the call context's name to [`Completion::update`] and
    /// [`Completion::set_call`]: a new name starts (the last word was empty), or the cursor went
    /// into the brackets of a name nothing here knows. So at most once a name, never once a key.
    pub fn wants_extra(&self, word: &str, call: Option<&str>) -> bool {
        (self.word.is_empty() && !word.is_empty())
            || call
                .is_some_and(|n| self.call_ctx.as_ref().map(|c| c.0.as_str()) != Some(n) && self.callable(n).is_none())
    }

    /// The function the cursor is inside (see [`call_context`]), for its argument hint.
    pub fn set_call(&mut self, ctx: Option<(String, usize)>, cas: bool) {
        self.cas = cas;
        self.call_ctx = ctx;
        self.resolve_call();
    }

    fn resolve_call(&mut self) {
        self.call = self.call_ctx.as_ref().and_then(|(n, arg)| self.callable(n).map(|it| (it, *arg)));
    }

    /// `name` as a function with arguments to hint: the catalog's where it runs, else an extra.
    fn callable(&self, name: &str) -> Option<Item> {
        match builtin(name, self.cas) {
            Some(d) => (!d.args.is_empty()).then_some(Item::Doc(d)),
            None => self.extra.iter().position(|e| e.name == name && !e.args.is_empty()).map(Item::Extra),
        }
    }

    /// Name, arguments and what it does.
    fn sig(&self, it: Item) -> (&str, &str, &str) {
        match it {
            Item::Doc(d) => (d.name, d.args, d.about),
            Item::Extra(i) => {
                let e = &self.extra[i];
                (&e.name, &e.args, &e.about)
            }
        }
    }

    fn name(&self, it: Item) -> &str {
        match it {
            Item::Doc(d) => d.name,
            Item::Extra(i) => &self.extra[i].name,
        }
    }

    /// "factor(expr)", "pi", or "area(r)".
    fn label(&self, it: Item) -> String {
        match it {
            Item::Doc(d) => label(d),
            Item::Extra(i) => {
                let e = &self.extra[i];
                alloc::format!("{}({})", e.name, e.args)
            }
        }
    }

    /// The help line of a line of the list; `short`: without the catalog's example.
    fn help_of(&self, it: Item, short: bool) -> String {
        match it {
            Item::Doc(d) if short => crate::catalog::help_short(d),
            Item::Doc(d) => help_line(d),
            Item::Extra(i) => alloc::format!("{}  {}", self.label(it), self.extra[i].about),
        }
    }

    fn selected(&self) -> Item {
        self.matches[self.sel.min(self.matches.len() - 1)]
    }

    pub fn visible(&self) -> bool {
        !self.matches.is_empty() && self.dismissed.is_none()
    }

    /// The names offered, for tests.
    pub fn names(&self) -> Vec<&str> {
        self.matches.iter().map(|&it| self.name(it)).collect()
    }

    /// Help for the highlighted command (or the first one).
    pub fn help(&self) -> Option<String> {
        self.visible().then(|| self.help_of(self.selected(), false))
    }

    /// The argument hint shown inside a function's brackets, for tests: "area(r): from geo.py".
    pub fn call_hint(&self) -> Option<String> {
        let (name, args, about) = self.sig(self.call?.0);
        Some(alloc::format!("{name}({args}): {about}"))
    }

    fn accept(&mut self, i: usize) -> Completed {
        let it = self.matches[i];
        let mut rest = String::from(&self.name(it)[self.word.len()..]);
        // A program's function is always a call, even without arguments.
        if !matches!(it, Item::Doc(d) if d.args.is_empty()) {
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
        let w = self.matches.iter().map(|&it| crate::font::width(&self.label(it))).max().unwrap_or(20) + 10;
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
            if let Some((it, arg)) = self.call {
                self.draw_call(fb, it, arg, bottom, sys);
            }
            return;
        }
        let t = sys.theme;
        let r = self.rect(bottom);
        fill(fb, r, t.paper);
        let _ = r.into_styled(PrimitiveStyle::with_stroke(t.ink, 1)).draw(fb);
        let first = self.first();
        for (k, &it) in self.matches.iter().enumerate().skip(first).take(SHOWN) {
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
            let rest = &self.label(it)[self.word.len()..];
            let x2 = x + crate::font::advance(&self.word);
            text(fb, rest, Point::new(x2, y + 1), MonoTextStyle::new(BODY, if on { ink } else { t.muted }));
        }
        // The highlighted command's help, on a line just above the list.
        if let Some(mut h) = self.help() {
            // Without the example if the whole line does not fit.
            if crate::font::width(&h) > WIDTH_I - 12 {
                h = self.help_of(self.selected(), true);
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
            let w = crate::font::width(hint);
            if x + w < WIDTH_I {
                let back = Rectangle::new(Point::new(x - 2, bottom - ROW), Size::new(w as u32 + 4, ROW as u32));
                fill(fb, back, t.paper);
                text(fb, hint, Point::new(x, bottom - ROW + 1), st);
            }
        }
    }
}

impl Completion {
    fn draw_call(&self, fb: &mut Framebuffer, it: Item, arg: usize, bottom: i32, sys: &System) {
        let (name, args, about) = self.sig(it);
        let t = sys.theme;
        let y = bottom - crate::font::LROW - 1;
        let band = Rectangle::new(Point::new(0, y - 2), Size::new(WIDTH_I as u32, crate::font::LROW as u32 + 2));
        fill(fb, band, t.paper);
        let muted = MonoTextStyle::new(LABEL, t.muted);
        let mut x = 6;
        let mut put = |fb: &mut Framebuffer, s: &str, st: MonoTextStyle<'_, embedded_graphics::pixelcolor::Rgb565>| {
            x = text(fb, s, Point::new(x, y), st);
        };
        put(fb, &alloc::format!("{name}("), muted);
        let args: Vec<&str> = args.split(", ").collect();
        for (k, a) in args.iter().enumerate() {
            if k > 0 {
                put(fb, ", ", muted);
            }
            // Optional arguments are written [, a, b]: the brackets are part of the text.
            let st = if k == arg.min(args.len() - 1) { MonoTextStyle::new(LABEL, t.accent) } else { muted };
            put(fb, a, st);
        }
        put(fb, &alloc::format!("): {about}"), muted);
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

/// The catalog's entry for `name` where completion runs (`cas`: the CAS, else Calc's Home view).
fn builtin(name: &str, cas: bool) -> Option<&'static Doc> {
    crate::catalog::lookup(name).filter(|d| cas || d.at == crate::catalog::Where::Home)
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

    fn extra(name: &str, args: &str) -> Extra {
        Extra { name: name.into(), args: args.into(), about: "from geo.py".into() }
    }

    #[test]
    fn run_time_names_join_the_catalog_after_it_where_they_tie() {
        let mut c = Completion::new();
        c.set_extra(alloc::vec![extra("sinc", "x"), extra("sin", "x"), extra("si", ""), extra("sinus", "a, b")]);
        c.update("si", false);
        // "si" as typed first; then shortest: sin (the catalog's, the program's is not offered
        // twice), sinc and sinh tie on length: A to Z; sinus last.
        assert_eq!(c.names(), ["si", "sin", "sinc", "sinh", "sinus"]);
        assert_eq!(c.help().unwrap(), "si()  from geo.py", "the file in the help line");
        assert_eq!(c.key(Key::Right), Completed::Insert("()".into()), "a call even without arguments");
        c.update("sinu", false);
        assert_eq!(c.key(Key::Right), Completed::Insert("s()".into()), "the cursor goes inside");

        let mut tie = Completion::new();
        tie.set_extra(alloc::vec![extra("cosh", "x"), extra("cosx", "x")]);
        tie.update("co", false);
        assert_eq!(tie.names(), ["cos", "cosh", "cosx"], "cosh once: the catalog's");
        tie.update("fa", false);
        assert!(tie.names().is_empty());
        tie.set_extra(alloc::vec![extra("fact", "n")]);
        assert_eq!(tie.names(), ["fact"], "new names count at once");
        tie.update("fa", true);
        assert_eq!(tie.names(), ["fact", "factor", "factorial"]);
        tie.set_extra(Vec::new());
        assert_eq!(tie.names(), ["factor", "factorial"], "taken away (exam mode)");
    }

    #[test]
    fn a_catalog_name_only_where_it_runs() {
        // factor is the CAS's: a program's factor is offered in Calc, not in the CAS.
        let mut c = Completion::new();
        c.set_extra(alloc::vec![extra("factor", "x")]);
        c.update("fac", false);
        assert_eq!(c.names(), ["factor"]);
        assert_eq!(c.help().unwrap(), "factor(x)  from geo.py");
        c.update("fac", true);
        assert!(c.help().unwrap().starts_with("factor(expr): factor"));
    }

    #[test]
    fn the_highlight_stays_on_its_name() {
        let mut c = Completion::new();
        c.update("si", false);
        c.key(Key::Down); // sinh
        c.set_extra(alloc::vec![extra("sia", "x")]);
        assert_eq!(c.names(), ["sia", "sin", "sinh"]);
        assert!(c.help().unwrap().starts_with("sinh"));
    }

    #[test]
    fn argument_hints_for_run_time_names() {
        let mut c = Completion::new();
        c.set_call(call_context("1+area(1, "), false);
        assert_eq!(c.call_hint(), None, "not known yet");
        c.set_extra(alloc::vec![extra("area", "r, h=1"), extra("now", "")]);
        assert_eq!(c.call_hint().unwrap(), "area(r, h=1): from geo.py", "known once given");
        assert_eq!(c.call.unwrap().1, 1, "the second argument");
        c.set_call(call_context("now("), false);
        assert_eq!(c.call_hint(), None, "nothing to hint");
        c.set_call(call_context("sin("), false);
        assert_eq!(c.call_hint().unwrap(), "sin(x): sine");
    }

    #[test]
    fn read_again_once_a_name_not_once_a_key() {
        let mut c = Completion::new();
        assert!(c.wants_extra("a", None), "a name starts");
        c.update("a", false);
        assert!(!c.wants_extra("ar", None), "the same name goes on");
        c.update("ar", false);
        c.update("", false);
        assert!(c.wants_extra("b", None), "the next name");
        assert!(c.wants_extra("", Some("area")), "into brackets nothing knows");
        c.set_call(Some(("area".into(), 0)), false);
        assert!(!c.wants_extra("", Some("area")), "still in them: no new read");
        assert!(!c.wants_extra("", Some("sin")), "the catalog's");
        assert!(!c.wants_extra("", None));
    }
}
