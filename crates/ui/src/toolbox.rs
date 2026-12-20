//! The Toolbox key, as on the HP Prime: a menu of functions and commands that inserts the choice
//! at the cursor of the app's text entry. Functions arrive as `name()` with the cursor inside.
//!
//! Tabs: **Math**, **CAS** (only in the CAS app, where the engine understands them) and
//! **Const**; in the Python app, **Python** (syntax without a key), **Math** and **Const**. Keys: ←→ change tab, ↑↓ choose, Enter or a digit 1–9 inserts, Esc or Toolbox
//! closes. Touch: tap a tab, tap an item.

use embedded_graphics::mono_font::MonoTextStyle;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::{Line, PrimitiveStyle, Rectangle};
use prisme_hal::{Event, Framebuffer, Key, TouchPhase, WIDTH};

use crate::font::LABEL;
use crate::{fill, text, text_width, System, BAR_H};

/// (what is typed, what it does)
type Item = (&'static str, &'static str);

const MATH: &[Item] = &[
    ("sin()", "sine"),
    ("cos()", "cosine"),
    ("tan()", "tangent"),
    ("asin()", "inverse sine"),
    ("acos()", "inverse cosine"),
    ("atan()", "inverse tangent"),
    ("sqrt()", "square root"),
    ("ln()", "natural logarithm"),
    ("log()", "logarithm base 10"),
    ("exp()", "e to the power"),
    ("abs()", "absolute value"),
    ("floor()", "round down"),
    ("ceil()", "round up"),
    ("round()", "round to nearest"),
];

const CAS: &[Item] = &[
    ("simplify()", "simplify an expression"),
    ("factor()", "factor"),
    ("expand()", "expand"),
    ("solve()", "solve an equation"),
    ("diff()", "derivative"),
    ("int()", "integral"),
    ("limit()", "limit"),
    ("sum()", "sum of a sequence"),
    ("partfrac()", "partial fractions"),
    ("normal()", "normal form"),
];

/// Python: what has no key on the keyboard.
const PYTHON: &[Item] = &[
    (":", "colon, ends def/for/if"),
    ("\"\"", "string"),
    ("def ", "define a function"),
    ("return ", "return a value"),
    ("for ", "loop over"),
    (" in ", "in"),
    ("range()", "0, 1, ... n-1"),
    ("while ", "loop while true"),
    ("if ", "if"),
    ("elif ", "else if"),
    ("else:", "otherwise"),
    ("print()", "print"),
    ("==", "equal?"),
    ("!=", "not equal?"),
    ("<=", "at most"),
    (">=", "at least"),
    (" and ", "both"),
    (" or ", "either"),
    ("not ", "negation"),
    ("True", "true"),
    ("False", "false"),
    ("[]", "list"),
    ("len()", "length"),
    ("import ", "import a module"),
    ("_", "underscore"),
    ("#", "comment"),
];

/// Python's names for the maths (with `from math import *` done).
const PY_MATH: &[Item] = &[
    ("sin()", "sine"),
    ("cos()", "cosine"),
    ("tan()", "tangent"),
    ("asin()", "inverse sine"),
    ("acos()", "inverse cosine"),
    ("atan()", "inverse tangent"),
    ("sqrt()", "square root"),
    ("ln()", "natural logarithm"),
    ("log10()", "logarithm base 10"),
    ("exp()", "e to the power"),
    ("abs()", "absolute value"),
    ("floor()", "round down"),
    ("ceil()", "round up"),
    ("round()", "round to nearest"),
    ("//", "integer division"),
    ("%", "remainder"),
];

const PY_CONST: &[Item] = &[("pi", "3.14159..."), ("e", "2.71828...")];

const CONST: &[Item] = &[("pi", "3.14159..."), ("e", "2.71828..."), ("ans", "last answer")];

const ROW: i32 = crate::font::LROW + 2;
const TOP: i32 = BAR_H + 3;
const LIST_TOP: i32 = TOP + crate::font::LROW + 6;
/// Items shown at once: the list ends above the soft keys.
const SHOWN: usize = ((prisme_hal::HEIGHT as i32 - crate::SOFT_H - 6 - LIST_TOP) / ROW) as usize;

/// What the Toolbox did with an event.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ToolboxAction {
    None,
    Redraw,
    Close,
    Insert(&'static str),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Toolbox {
    tabs: &'static [(&'static str, &'static [Item])],
    tab: usize,
    sel: usize,
    first: usize,
}

const WITH_CAS: &[(&str, &[Item])] = &[("Math", MATH), ("CAS", CAS), ("Const", CONST)];
const WITHOUT_CAS: &[(&str, &[Item])] = &[("Math", MATH), ("Const", CONST)];
const FOR_PYTHON: &[(&str, &[Item])] = &[("Python", PYTHON), ("Math", PY_MATH), ("Const", PY_CONST)];

impl Toolbox {
    /// `cas`: show the CAS commands (only the CAS app can run them).
    pub fn new(cas: bool) -> Self {
        Toolbox { tabs: if cas { WITH_CAS } else { WITHOUT_CAS }, tab: 0, sel: 0, first: 0 }
    }

    /// For the Python app: Python syntax first, then the maths under Python's names.
    pub fn python() -> Self {
        Toolbox { tabs: FOR_PYTHON, tab: 0, sel: 0, first: 0 }
    }

    /// Names of the tabs, for tests.
    pub fn tab_names(&self) -> impl Iterator<Item = &'static str> + '_ {
        self.tabs.iter().map(|t| t.0)
    }

    fn items(&self) -> &'static [Item] {
        self.tabs[self.tab].1
    }

    fn set_tab(&mut self, t: usize) {
        self.tab = t % self.tabs.len();
        self.sel = 0;
        self.first = 0;
    }

    fn keep_visible(&mut self) {
        if self.sel < self.first {
            self.first = self.sel;
        }
        if self.sel >= self.first + SHOWN {
            self.first = self.sel + 1 - SHOWN;
        }
    }

    pub fn handle(&mut self, ev: Event) -> ToolboxAction {
        let n = self.items().len();
        match ev {
            Event::Key { key, pressed: true } => match key {
                Key::Esc | Key::Toolbox => ToolboxAction::Close,
                Key::Left => {
                    self.set_tab(self.tab + self.tabs.len() - 1);
                    ToolboxAction::Redraw
                }
                Key::Right => {
                    self.set_tab(self.tab + 1);
                    ToolboxAction::Redraw
                }
                Key::Up => {
                    self.sel = (self.sel + n - 1) % n;
                    self.keep_visible();
                    ToolboxAction::Redraw
                }
                Key::Down => {
                    self.sel = (self.sel + 1) % n;
                    self.keep_visible();
                    ToolboxAction::Redraw
                }
                Key::Enter => ToolboxAction::Insert(self.items()[self.sel].0),
                k => match k.digit() {
                    // Digits pick among the items shown.
                    Some(d @ 1..=9) if self.first + (d as usize) <= n => {
                        ToolboxAction::Insert(self.items()[self.first + d as usize - 1].0)
                    }
                    _ => ToolboxAction::None,
                },
            },
            Event::Touch { x, y, phase: TouchPhase::Up } => {
                let (x, y) = (x as i32, y as i32);
                if (TOP..LIST_TOP).contains(&y) {
                    let tw = WIDTH as i32 / self.tabs.len() as i32;
                    self.set_tab((x / tw) as usize);
                    return ToolboxAction::Redraw;
                }
                let row = (y - LIST_TOP) / ROW;
                let i = self.first + row.max(0) as usize;
                if y >= LIST_TOP && row < SHOWN as i32 && i < n {
                    ToolboxAction::Insert(self.items()[i].0)
                } else {
                    ToolboxAction::Close
                }
            }
            _ => ToolboxAction::None,
        }
    }

    /// Draw over the app, below the top bar.
    pub fn draw(&self, fb: &mut Framebuffer, sys: &System) {
        let t = sys.theme;
        let w = WIDTH as i32;
        let h = LIST_TOP - TOP + SHOWN as i32 * ROW + 4;
        fill(fb, Rectangle::new(Point::new(0, TOP - 4), Size::new(w as u32, (h + 4) as u32)), t.paper);
        let hair = PrimitiveStyle::with_stroke(t.hair, 1);
        let tw = w / self.tabs.len() as i32;
        for (i, (name, _)) in self.tabs.iter().enumerate() {
            let on = i == self.tab;
            let st = MonoTextStyle::new(LABEL, if on { t.ink } else { t.muted });
            let x = i as i32 * tw;
            text(fb, name, Point::new(x + (tw - text_width(name, st)) / 2, TOP + 2), st);
            if on {
                fill(
                    fb,
                    Rectangle::new(Point::new(x + 8, TOP + crate::font::LH + 2), Size::new((tw - 16) as u32, 1)),
                    t.accent,
                );
            }
        }
        let _ = Line::new(Point::new(0, LIST_TOP - 3), Point::new(w - 1, LIST_TOP - 3)).into_styled(hair).draw(fb);
        for (k, (name, about)) in self.items().iter().enumerate().skip(self.first).take(SHOWN) {
            let y = LIST_TOP + (k - self.first) as i32 * ROW;
            let on = k == self.sel;
            if on {
                fill(fb, Rectangle::new(Point::new(0, y - 2), Size::new(w as u32, ROW as u32)), t.sel);
            }
            let (ink, muted) = if on { (t.sel_ink, t.sel_ink) } else { (t.ink, t.muted) };
            text(fb, &alloc::format!("{}", k - self.first + 1), Point::new(8, y), MonoTextStyle::new(LABEL, muted));
            text(fb, name, Point::new(8 + 4 * crate::font::LW, y), MonoTextStyle::new(LABEL, ink));
            text(
                fb,
                about,
                Point::new(w - 8 - text_width(about, MonoTextStyle::new(LABEL, muted)), y),
                MonoTextStyle::new(LABEL, muted),
            );
        }
        let bottom = TOP - 4 + h + 3;
        let _ = Line::new(Point::new(0, bottom), Point::new(w - 1, bottom)).into_styled(hair).draw(fb);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(k: Key) -> Event {
        Event::Key { key: k, pressed: true }
    }

    #[test]
    fn cas_commands_only_where_they_run() {
        assert_eq!(Toolbox::new(true).tab_names().collect::<alloc::vec::Vec<_>>(), ["Math", "CAS", "Const"]);
        assert_eq!(Toolbox::new(false).tab_names().collect::<alloc::vec::Vec<_>>(), ["Math", "Const"]);
    }

    #[test]
    fn keys_choose_and_insert() {
        let mut t = Toolbox::new(true);
        assert_eq!(t.handle(key(Key::Enter)), ToolboxAction::Insert("sin()"));
        assert_eq!(t.handle(key(Key::D7)), ToolboxAction::Insert("sqrt()"));
        t.handle(key(Key::Right));
        t.handle(key(Key::Down));
        assert_eq!(t.handle(key(Key::Enter)), ToolboxAction::Insert("factor()"));
        t.handle(key(Key::Right));
        assert_eq!(t.handle(key(Key::D1)), ToolboxAction::Insert("pi"));
        assert_eq!(t.handle(key(Key::D9)), ToolboxAction::None, "only three constants");
        assert_eq!(t.handle(key(Key::Toolbox)), ToolboxAction::Close);
    }

    #[test]
    fn long_lists_scroll() {
        let mut t = Toolbox::python();
        assert!(PYTHON.len() > SHOWN + 2, "the test needs a list longer than the screen");
        let down = SHOWN + 1;
        for _ in 0..down {
            t.handle(key(Key::Down));
        }
        assert_eq!(t.handle(key(Key::Enter)), ToolboxAction::Insert(PYTHON[down].0));
        let first = down + 1 - SHOWN;
        assert_eq!(t.handle(key(Key::D1)), ToolboxAction::Insert(PYTHON[first].0), "digit 1 is the first one shown");
    }

    #[test]
    fn taps() {
        let mut t = Toolbox::new(true);
        let tap = |x, y| Event::Touch { x, y, phase: TouchPhase::Up };
        assert_eq!(t.handle(tap(160, (TOP + 5) as u16)), ToolboxAction::Redraw, "second tab");
        assert_eq!(t.handle(tap(50, (LIST_TOP + 2) as u16)), ToolboxAction::Insert("simplify()"));
        assert_eq!(t.handle(tap(50, 230)), ToolboxAction::Close, "outside the list closes");
    }
}
