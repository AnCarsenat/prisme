//! The Toolbox key, as on HP OS: pop-up menus of functions and commands, with numbered items and
//! cascading sub-menus, that insert the choice at the cursor of the app's text entry. Functions
//! arrive as `name()` with the cursor inside.
//!
//! Tabs are soft keys along the bottom, as on the Prime: **Math**, **CAS** (only in the CAS app,
//! where the engine understands them), **Const** and **Catlg** (everything, A to Z); in the
//! Python app **Python**, **Math**, **Const**, then what the app adds ([`Toolbox::with_tab`]:
//! the modules to import, and what the imported ones hold).
//!
//! Keys: ↑↓ choose (wrapping), → or Enter opens a sub-menu, ← or Esc closes one, Enter inserts,
//! a digit 1–9 picks that item, Toolbox goes to the next tab, Esc on the first menu closes the
//! Toolbox. Touch: tap an item, tap a tab, tap outside to close. The line above the soft keys
//! shows what the highlighted item inserts.

use alloc::string::String;
use alloc::vec::Vec;

use embedded_graphics::mono_font::MonoTextStyle;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::{PrimitiveStyle, Rectangle};
use prisme_hal::{Event, Framebuffer, Key, TouchPhase, HEIGHT, WIDTH};

use crate::font::{BODY, LABEL, ROW};
use crate::{fill, softkeys, text, System, BAR_H, HELP_H, SOFT_H};

/// A menu line: something to insert, or a sub-menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Entry {
    /// (what is typed, what it is called)
    Item(&'static str, &'static str),
    Sub(&'static str, &'static [Entry]),
}

use Entry::{Item, Sub};

/// A menu line as the Toolbox shows it: from the tables here, or made by an app.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    label: String,
    what: What,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum What {
    /// Text to insert; its help line, if the catalog has none for it.
    Insert(String, Option<String>),
    Open(Vec<Line>),
}

impl Line {
    /// Inserts `code`; `help` shows above the soft keys while the line is highlighted.
    pub fn item(label: &str, code: &str, help: String) -> Self {
        Line { label: label.into(), what: What::Insert(code.into(), Some(help)) }
    }

    /// Opens a sub-menu.
    pub fn menu(label: &str, lines: Vec<Line>) -> Self {
        Line { label: label.into(), what: What::Open(lines) }
    }

    fn opens(&self) -> bool {
        matches!(self.what, What::Open(_))
    }
}

fn lines(entries: &[Entry]) -> Vec<Line> {
    entries
        .iter()
        .map(|e| match *e {
            Item(code, label) => Line { label: label.into(), what: What::Insert(code.into(), None) },
            Sub(label, sub) => Line::menu(label, lines(sub)),
        })
        .collect()
}

const NUMBERS: &[Entry] = &[
    Item("abs()", "Absolute Value"),
    Item("floor()", "Floor"),
    Item("ceil()", "Ceiling"),
    Item("round()", "Round"),
    Item("sqrt()", "Square Root"),
];
const TRIG: &[Entry] = &[
    Item("sin()", "Sine"),
    Item("cos()", "Cosine"),
    Item("tan()", "Tangent"),
    Item("asin()", "Arcsine"),
    Item("acos()", "Arccosine"),
    Item("atan()", "Arctangent"),
];
const HYPER: &[Entry] = &[
    Item("sinh()", "Hyperbolic Sine"),
    Item("cosh()", "Hyperbolic Cosine"),
    Item("tanh()", "Hyperbolic Tangent"),
    Item("asinh()", "Inverse Hyp. Sine"),
    Item("acosh()", "Inverse Hyp. Cosine"),
    Item("atanh()", "Inverse Hyp. Tangent"),
];
const EXPLOG: &[Entry] = &[
    Item("ln()", "Natural Log"),
    Item("log()", "Log Base 10"),
    Item("exp()", "e to the Power"),
    Item("10^", "10 to the Power"),
];
/// The app commands (crate::request), on a line of their own in Calc and the CAS.
const APPS: &[Entry] = &[
    Item("graph()", "Graph: add and plot"),
    Item("stats()", "Stats: data and plot"),
    Item("sheet()", "Sheet: put numbers"),
];
const MATH: &[Entry] =
    &[Sub("Numbers", NUMBERS), Sub("Trigonometry", TRIG), Sub("Hyperbolic", HYPER), Sub("Exp and Log", EXPLOG)];
/// Calc's and the CAS's Math tab: the app commands too.
const HOME_MATH: &[Entry] = &[
    Sub("Numbers", NUMBERS),
    Sub("Trigonometry", TRIG),
    Sub("Hyperbolic", HYPER),
    Sub("Exp and Log", EXPLOG),
    Sub("Apps", APPS),
];

const ALGEBRA: &[Entry] = &[
    Item("simplify()", "Simplify"),
    Item("factor()", "Factor"),
    Item("expand()", "Expand"),
    Item("partfrac()", "Partial Fraction"),
    Item("normal()", "Normal Form"),
    Item("collect()", "Collect"),
    Item("subst()", "Substitute"),
    Item("numer()", "Numerator"),
    Item("denom()", "Denominator"),
    Item("approx()", "Decimal Value"),
    Item("exact()", "Exact Value"),
    Item("cfactor()", "Complex Factor"),
    Item("propfrac()", "Proper Fraction"),
];
const REWRITE: &[Entry] = &[
    Item("texpand()", "Trig Expand"),
    Item("tcollect()", "Trig Collect"),
    Item("tlin()", "Trig Linearize"),
    Item("tsimplify()", "Trig Simplify"),
    Item("trigsin()", "In Terms of sin"),
    Item("trigcos()", "In Terms of cos"),
    Item("trigtan()", "In Terms of tan"),
    Item("halftan()", "Half-Angle tan"),
    Item("lncollect()", "Collect ln"),
    Item("lnexpand()", "Expand ln"),
    Item("exp2trig()", "exp to Trig"),
    Item("trig2exp()", "Trig to exp"),
];
const CALCULUS: &[Entry] = &[
    Item("diff()", "Differentiate"),
    Item("int()", "Integrate"),
    Item("limit()", "Limit"),
    Item("series()", "Series"),
    Item("taylor()", "Taylor"),
    Item("sum()", "Sum"),
    Item("product()", "Product"),
    Item("laplace()", "Laplace"),
    Item("ilaplace()", "Inverse Laplace"),
    Item("grad()", "Gradient"),
    Item("divergence()", "Divergence"),
    Item("curl()", "Curl"),
];
const SOLVE: &[Entry] = &[
    Item("solve()", "Solve"),
    Item("csolve()", "Complex Solve"),
    Item("fsolve()", "Numerical Solve"),
    Item("linsolve()", "Linear System"),
    Item("desolve()", "Differential Eq."),
    Item("rsolve()", "Recurrence"),
];
const INTEGER: &[Entry] = &[
    Item("ifactor()", "Prime Factors"),
    Item("isprime()", "Is Prime?"),
    Item("nextprime()", "Next Prime"),
    Item("prevprime()", "Previous Prime"),
    Item("gcd()", "GCD"),
    Item("lcm()", "LCM"),
    Item("iquo()", "Quotient"),
    Item("irem()", "Remainder"),
    Item("powmod()", "Power Mod"),
    Item("idivis()", "Divisors"),
    Item("euler()", "Euler phi"),
    Item("iabcuv()", "Bezout a*u+b*v=c"),
];
const POLY: &[Entry] = &[
    Item("degree()", "Degree"),
    Item("coeff()", "Coefficient"),
    Item("lcoeff()", "Leading Coefficient"),
    Item("quo()", "Quotient"),
    Item("rem()", "Remainder"),
    Item("proot()", "Numeric Roots"),
    Item("pcoeff()", "From Roots"),
    Item("horner()", "Value (Horner)"),
];
const MATRIX: &[Entry] = &[
    Item("det()", "Determinant"),
    Item("inv()", "Inverse"),
    Item("transpose()", "Transpose"),
    Item("rref()", "Reduced Row Echelon"),
    Item("rank()", "Rank"),
    Item("trace()", "Trace"),
    Item("eigenvals()", "Eigenvalues"),
    Item("eigenvects()", "Eigenvectors"),
    Item("ker()", "Kernel"),
    Item("idn()", "Identity"),
    Item("dot()", "Dot Product"),
    Item("cross()", "Cross Product"),
    Item("norm()", "Length"),
];
const COMPLEX: &[Entry] = &[
    Item("re()", "Real Part"),
    Item("im()", "Imaginary Part"),
    Item("abs()", "Modulus"),
    Item("arg()", "Argument"),
    Item("conj()", "Conjugate"),
    Item("i", "i"),
];
const PROBA: &[Entry] = &[
    Item("comb()", "Combinations"),
    Item("perm()", "Permutations"),
    Item("factorial()", "Factorial"),
    Item("rand()", "Random"),
    Item("mean()", "Mean"),
    Item("median()", "Median"),
    Item("stddev()", "Standard Deviation"),
    Item("variance()", "Variance"),
    Item("binomial()", "Binomial P(X=k)"),
    Item("binomial_cdf()", "Binomial P(X<=k)"),
    Item("normald()", "Normal Density"),
    Item("normald_cdf()", "Normal P(X<=x)"),
    Item("poisson()", "Poisson P(X=k)"),
];
const PLOT: &[Entry] = &[Item("plot()", "Function"), Item("plotfunc()", "Function (plotfunc)")];
const CAS: &[Entry] = &[
    Sub("Algebra", ALGEBRA),
    Sub("Rewrite", REWRITE),
    Sub("Calculus", CALCULUS),
    Sub("Solve", SOLVE),
    Sub("Integer", INTEGER),
    Sub("Polynomial", POLY),
    Sub("Matrix", MATRIX),
    Sub("Complex", COMPLEX),
    Sub("Probability", PROBA),
    Sub("Plot", PLOT),
];

const CONST: &[Entry] = &[Item("pi", "pi  3.14159..."), Item("e", "e  2.71828..."), Item("ans", "Last Answer")];

/// Python: what has no key on the keyboard.
const PY_SYNTAX: &[Entry] = &[
    Item(":", "Colon (ends def/for/if)"),
    Item("\"\"", "String"),
    Item("[]", "List"),
    Item("_", "Underscore"),
    Item("#", "Comment"),
];
const PY_KEYWORDS: &[Entry] = &[
    Item("def ", "def (function)"),
    Item("return ", "return"),
    Item("for ", "for"),
    Item(" in ", "in"),
    Item("range()", "range"),
    Item("while ", "while"),
    Item("if ", "if"),
    Item("elif ", "elif"),
    Item("else:", "else"),
    Item("import ", "import"),
    Item("print()", "print"),
    Item("len()", "len"),
];
const PY_LOGIC: &[Entry] = &[
    Item("==", "Equal"),
    Item("!=", "Not Equal"),
    Item("<=", "At Most"),
    Item(">=", "At Least"),
    Item(" and ", "and"),
    Item(" or ", "or"),
    Item("not ", "not"),
    Item("True", "True"),
    Item("False", "False"),
];
const PYTHON: &[Entry] = &[Sub("Syntax", PY_SYNTAX), Sub("Keywords", PY_KEYWORDS), Sub("Logic", PY_LOGIC)];

/// Python's names for the maths (with `from math import *` done).
const PY_NUMBERS: &[Entry] = &[
    Item("abs()", "Absolute Value"),
    Item("floor()", "Floor"),
    Item("ceil()", "Ceiling"),
    Item("round()", "Round"),
    Item("sqrt()", "Square Root"),
    Item("//", "Integer Division"),
    Item("%", "Remainder"),
];
const PY_EXPLOG: &[Entry] = &[
    Item("ln()", "Natural Log"),
    Item("log10()", "Log Base 10"),
    Item("exp()", "e to the Power"),
    Item("**", "Power"),
];
const PY_MATH: &[Entry] = &[Sub("Numbers", PY_NUMBERS), Sub("Trigonometry", TRIG), Sub("Exp and Log", PY_EXPLOG)];
const PY_CONST: &[Entry] = &[Item("pi", "pi  3.14159..."), Item("e", "e  2.71828...")];

/// What the Toolbox did with an event.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ToolboxAction {
    None,
    Redraw,
    Close,
    Insert(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Toolbox {
    tabs: Vec<(&'static str, Vec<Line>)>,
    tab: usize,
    /// The selected line of each open menu, outermost first.
    path: Vec<usize>,
    keys: crate::menu::MenuKeys,
}

/// Every item under `entries`, flattened.
fn leaves(entries: &[Entry], out: &mut Vec<Entry>) {
    for e in entries {
        match e {
            Item(..) => out.push(*e),
            Sub(_, s) => leaves(s, out),
        }
    }
}

fn code_key(e: &Entry) -> String {
    match e {
        Item(code, _) => code.trim().to_ascii_lowercase(),
        Sub(l, _) => (*l).into(),
    }
}

/// Catlg: every item of the other tabs, A to Z, once.
fn catalog(tabs: &[(&'static str, &[Entry])]) -> Vec<Entry> {
    let mut all = Vec::new();
    for (_, t) in tabs {
        leaves(t, &mut all);
    }
    all.sort_by_key(code_key);
    all.dedup_by_key(|e| code_key(e));
    all
}

/// Lines shown at once in a menu (it scrolls).
const SHOWN: usize = ((HEIGHT as i32 - SOFT_H - HELP_H - BAR_H - 6) / ROW) as usize;
const MENU_TOP: i32 = BAR_H + 2;

fn width(m: &[Line]) -> i32 {
    m.iter().map(|e| crate::font::width(&e.label)).max().unwrap_or(20) + 24
}

impl Toolbox {
    /// `cas`: show the CAS commands (only the CAS app can run them).
    pub fn new(cas: bool) -> Self {
        Self::tables(cas, MATH)
    }

    /// Calc's: the Math tab has the app commands too (**Apps**: `graph()`, `stats()`,
    /// `sheet()`, which Calc and the CAS run on a line of their own).
    pub fn calc() -> Self {
        Self::tables(false, HOME_MATH)
    }

    fn tables(cas: bool, math: &'static [Entry]) -> Self {
        let mut tabs: Vec<(&'static str, &[Entry])> = alloc::vec![("Math", math)];
        if cas {
            tabs.push(("CAS", CAS));
        }
        tabs.push(("Const", CONST));
        let cat = catalog(&tabs);
        tabs.push(("Catlg", &cat));
        Self::from_tables(&tabs)
    }

    fn from_tables(tabs: &[(&'static str, &[Entry])]) -> Self {
        let tabs = tabs.iter().map(|(name, t)| (*name, lines(t))).collect();
        Toolbox { tabs, tab: 0, path: alloc::vec![0], keys: Default::default() }
    }

    /// For the CAS app: opens on the CAS tab, the commands first (Math, Const, Catlg one tap away).
    pub fn cas() -> Self {
        let mut t = Self::tables(true, HOME_MATH);
        t.tab = 1;
        t
    }

    /// For the Python app: Python syntax first, then the maths under Python's names.
    pub fn python() -> Self {
        Self::from_tables(&[("Python", PYTHON), ("Math", PY_MATH), ("Const", PY_CONST)])
    }

    /// A Toolbox of an app's own tabs only (the terminal's keys and commands).
    pub fn custom(tabs: Vec<(&'static str, Vec<Line>)>) -> Self {
        Toolbox { tabs, tab: 0, path: alloc::vec![0], keys: Default::default() }
    }

    /// Add a tab (five at most fit the soft keys), unless it would be empty.
    pub fn with_tab(mut self, name: &'static str, lines: Vec<Line>) -> Self {
        if !lines.is_empty() {
            self.tabs.push((name, lines));
        }
        self
    }

    /// Names of the tabs, for tests.
    pub fn tab_names(&self) -> impl Iterator<Item = &'static str> + '_ {
        self.tabs.iter().map(|t| t.0)
    }

    /// The entries of the menu at `level` (0: the tab's own).
    fn menu(&self, level: usize) -> &[Line] {
        let mut m: &[Line] = &self.tabs[self.tab].1;
        for &i in &self.path[..level] {
            match m.get(i) {
                Some(Line { what: What::Open(s), .. }) => m = s,
                _ => return &[],
            }
        }
        m
    }

    fn depth(&self) -> usize {
        self.path.len() - 1
    }

    fn current(&self) -> Option<&Line> {
        self.menu(self.depth()).get(*self.path.last()?)
    }

    /// The tab shown (0-based), which is also its soft key.
    pub fn tab(&self) -> usize {
        self.tab
    }

    fn set_tab(&mut self, t: usize) {
        self.tab = t % self.tabs.len();
        self.path = alloc::vec![0];
    }

    /// Enter on the highlighted line: open its sub-menu or insert it.
    fn activate(&mut self) -> ToolboxAction {
        match self.current().map(|l| &l.what) {
            Some(What::Insert(code, _)) => ToolboxAction::Insert(code.clone()),
            Some(What::Open(_)) => {
                self.path.push(0);
                ToolboxAction::Redraw
            }
            None => ToolboxAction::None,
        }
    }

    /// The first line shown of the menu at `level` (menus longer than the screen scroll).
    fn first(&self, level: usize) -> usize {
        self.path[level].saturating_sub(SHOWN - 1)
    }

    pub fn handle(&mut self, ev: Event) -> ToolboxAction {
        let n = self.menu(self.depth()).len().max(1);
        let depth = self.depth();
        match ev {
            Event::Key { key, pressed: true } => match key {
                Key::Up => {
                    self.path[depth] = (self.path[depth] + n - 1) % n;
                    ToolboxAction::Redraw
                }
                Key::Down => {
                    self.path[depth] = (self.path[depth] + 1) % n;
                    ToolboxAction::Redraw
                }
                Key::Right if self.current().is_some_and(Line::opens) => self.activate(),
                Key::Enter => self.activate(),
                Key::Left | Key::Esc if depth > 0 => {
                    self.path.pop();
                    ToolboxAction::Redraw
                }
                Key::Esc => ToolboxAction::Close,
                Key::Toolbox => {
                    self.set_tab(self.tab + 1);
                    ToolboxAction::Redraw
                }
                k => match self.keys.key(k) {
                    crate::menu::MenuKey::Pick(i) if i < n => {
                        self.path[depth] = i;
                        self.activate()
                    }
                    _ => ToolboxAction::None,
                },
            },
            Event::Touch { x, y, phase: TouchPhase::Up } => {
                if let Some(i) = softkeys::hit(x, y) {
                    return match i {
                        i if i < self.tabs.len() => {
                            self.set_tab(i);
                            ToolboxAction::Redraw
                        }
                        5 => self.activate(),
                        _ => ToolboxAction::None,
                    };
                }
                // The deepest menu under the finger.
                for level in (0..=depth).rev() {
                    let r = self.rect(level);
                    if r.contains(Point::new(x as i32, y as i32)) {
                        let row = (y as i32 - r.top_left.y - 1) / ROW;
                        let i = self.first(level) + row.max(0) as usize;
                        if i < self.menu(level).len() {
                            self.path.truncate(level + 1);
                            self.path[level] = i;
                            return self.activate();
                        }
                        return ToolboxAction::None;
                    }
                }
                ToolboxAction::Close
            }
            _ => ToolboxAction::None,
        }
    }

    /// Where the menu at `level` is drawn: each sub-menu cascades to the right of its parent,
    /// level with the line that opened it (as far as the screen allows).
    fn rect(&self, level: usize) -> Rectangle {
        let (mut x, mut y) = (0, MENU_TOP);
        for l in 1..=level {
            let pw = width(self.menu(l - 1));
            let row = (self.path[l - 1] - self.first(l - 1)) as i32;
            let m = self.menu(l);
            let h = m.len().min(SHOWN) as i32 * ROW + 2;
            x = (x + pw - 8).min(WIDTH as i32 - width(m));
            y = (y + row * ROW).min(HEIGHT as i32 - SOFT_H - HELP_H - h);
        }
        let m = self.menu(level);
        let h = m.len().min(SHOWN) as i32 * ROW + 2;
        Rectangle::new(Point::new(x, y), Size::new(width(m) as u32, h as u32))
    }

    /// Soft keys: the tabs, and OK.
    pub fn softkeys(&self) -> [&'static str; 6] {
        let mut k = ["", "", "", "", "", "OK"];
        for (i, (name, _)) in self.tabs.iter().enumerate().take(5) {
            k[i] = name;
        }
        k
    }

    /// Draw over the app.
    pub fn draw(&self, fb: &mut Framebuffer, sys: &System) {
        let t = sys.theme;
        for level in 0..=self.depth() {
            let r = self.rect(level);
            fill(fb, r, t.paper);
            let _ = r.into_styled(PrimitiveStyle::with_stroke(t.ink, 1)).draw(fb);
            let first = self.first(level);
            let deepest = level == self.depth();
            for (k, e) in self.menu(level).iter().enumerate().skip(first).take(SHOWN) {
                let y = r.top_left.y + 1 + (k - first) as i32 * ROW;
                let on = k == self.path[level];
                if on {
                    let hl = Rectangle::new(Point::new(r.top_left.x + 1, y), Size::new(r.size.width - 2, ROW as u32));
                    fill(fb, hl, if deepest { t.sel } else { t.hair });
                }
                let ink = if on && deepest { t.sel_ink } else { t.ink };
                if let Some(c) = crate::menu::label(k) {
                    let n = alloc::format!("{c}");
                    text(fb, &n, Point::new(r.top_left.x + 3, y + 2), MonoTextStyle::new(LABEL, ink));
                }
                let st = MonoTextStyle::new(BODY, ink);
                text(fb, &e.label, Point::new(r.top_left.x + 12, y + 1), st);
                if e.opens() {
                    text(fb, ">", Point::new(r.top_left.x + r.size.width as i32 - 9, y + 1), st);
                }
            }
        }
        // What the highlighted item inserts, then the tabs as soft keys.
        let y = HEIGHT as i32 - SOFT_H - HELP_H;
        fill(fb, Rectangle::new(Point::new(0, y), Size::new(WIDTH, HELP_H as u32)), t.paper);
        let hint = match self.current().map(|l| &l.what) {
            Some(What::Insert(_, Some(help))) => help.clone(),
            Some(What::Insert(code, None)) => {
                let name = code.trim().trim_end_matches("()");
                crate::catalog::lookup(name)
                    .map(crate::catalog::help_line)
                    .unwrap_or_else(|| alloc::format!("inserts {}", code.trim()))
            }
            Some(What::Open(_)) => "Enter or > : open".into(),
            None => String::new(),
        };
        text(fb, &hint, Point::new(4, y + 1), MonoTextStyle::new(LABEL, t.muted));
        softkeys::draw(fb, &t, &self.softkeys(), Some(self.tab));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(k: Key) -> Event {
        Event::Key { key: k, pressed: true }
    }

    fn tap(x: u16, y: u16) -> Event {
        Event::Touch { x, y, phase: TouchPhase::Up }
    }

    #[test]
    fn cas_commands_only_where_they_run() {
        assert_eq!(Toolbox::new(true).tab_names().collect::<Vec<_>>(), ["Math", "CAS", "Const", "Catlg"]);
        assert_eq!(Toolbox::new(false).tab_names().collect::<Vec<_>>(), ["Math", "Const", "Catlg"]);
    }

    #[test]
    fn numbered_cascading_menus() {
        let mut t = Toolbox::new(true);
        // Math > 2 Trigonometry > 1 Sine.
        assert_eq!(t.handle(key(Key::D2)), ToolboxAction::Redraw, "opens the sub-menu");
        assert_eq!(t.handle(key(Key::D1)), ToolboxAction::Insert("sin()".into()));
        // Back out with Esc, then Numbers > Square Root with the arrows.
        t.handle(key(Key::Esc));
        t.handle(key(Key::Up));
        t.handle(key(Key::Right));
        for _ in 0..4 {
            t.handle(key(Key::Down));
        }
        assert_eq!(t.handle(key(Key::Enter)), ToolboxAction::Insert("sqrt()".into()));
        // Up at the top wraps to the bottom.
        t.handle(key(Key::Left));
        t.handle(key(Key::Down)); // Trigonometry
        t.handle(key(Key::Enter));
        t.handle(key(Key::Up));
        assert_eq!(t.handle(key(Key::Enter)), ToolboxAction::Insert("atan()".into()));
        // Esc closes one level, then the Toolbox.
        assert_eq!(t.handle(key(Key::Esc)), ToolboxAction::Redraw);
        assert_eq!(t.handle(key(Key::Esc)), ToolboxAction::Close);
    }

    #[test]
    fn tabs_are_soft_keys_and_the_toolbox_key_cycles() {
        let mut t = Toolbox::new(true);
        assert_eq!(t.handle(tap(53 + 10, 232)), ToolboxAction::Redraw, "CAS tab");
        t.handle(key(Key::D3)); // Calculus
        assert_eq!(t.handle(key(Key::D1)), ToolboxAction::Insert("diff()".into()));
        t.handle(key(Key::Toolbox)); // Const
        assert_eq!(t.handle(key(Key::D1)), ToolboxAction::Insert("pi".into()));
        assert_eq!(t.handle(key(Key::D9)), ToolboxAction::None, "only three constants");
    }

    #[test]
    fn catalog_lists_everything_once_a_to_z() {
        let t = Toolbox::new(true);
        let codes: Vec<&str> =
            t.tabs[3].1.iter().map(|l| if let What::Insert(c, _) = &l.what { c.as_str() } else { "" }).collect();
        assert!(codes.contains(&"diff()") && codes.contains(&"sin()") && codes.contains(&"pi"));
        let mut sorted = codes.clone();
        sorted.sort_by_key(|c| c.trim().to_ascii_lowercase());
        assert_eq!(codes, sorted);
        let mut unique = codes.clone();
        unique.dedup();
        assert_eq!(unique.len(), codes.len());
    }

    #[test]
    fn long_menus_scroll_and_taps_pick() {
        let mut t = Toolbox::python();
        t.handle(key(Key::D2)); // Keywords: 12 items
        for _ in 0..11 {
            t.handle(key(Key::Down));
        }
        assert_eq!(t.handle(key(Key::Enter)), ToolboxAction::Insert("len()".into()));
        let mut t = Toolbox::python();
        t.handle(key(Key::D1)); // Syntax
        let r = t.rect(1);
        let y = (r.top_left.y + 1 + ROW / 2) as u16;
        assert_eq!(t.handle(tap((r.top_left.x + 20) as u16, y)), ToolboxAction::Insert(":".into()));
        assert_eq!(t.handle(tap(310, 120)), ToolboxAction::Close, "outside closes");
    }

    #[test]
    fn every_essential_cas_function_is_in_the_cas_menus() {
        assert_eq!(Toolbox::cas().tabs[1].0, "CAS");
        let apps = |t: &Toolbox| t.tabs[0].1.iter().any(|l| l.label == "Apps");
        assert!(apps(&Toolbox::cas()) && apps(&Toolbox::calc()), "the app commands in Calc and the CAS");
        assert!(!apps(&Toolbox::new(false)), "not in other apps (the Shell, Graph's editor)");
        let mut all = Vec::new();
        leaves(CAS, &mut all);
        let names: Vec<&str> = all
            .iter()
            .filter_map(|e| if let Item(c, _) = e { Some(c.trim().trim_end_matches("()")) } else { None })
            .collect();
        for f in crate::catalog::ESSENTIAL_CAS {
            assert!(names.contains(f), "{f} missing from the CAS Toolbox");
            assert!(crate::catalog::lookup(f).is_some(), "{f} missing from the catalog");
        }
        // And every CAS menu item is documented, so its help line is never bare.
        for n in names {
            assert!(crate::catalog::lookup(n).is_some(), "{n} in the menus but not in the catalog");
        }
    }

    #[test]
    fn apps_add_tabs_but_not_empty_ones() {
        let random = Line::menu("random", alloc::vec![Line::item("randint()", "random.randint()", "help".into())]);
        let mut t = Toolbox::python().with_tab("Import", Vec::new()).with_tab("Module", alloc::vec![random]);
        assert_eq!(t.tab_names().collect::<Vec<_>>(), ["Python", "Math", "Const", "Module"]);
        t.set_tab(3);
        t.handle(key(Key::D1));
        assert_eq!(t.handle(key(Key::D1)), ToolboxAction::Insert("random.randint()".into()));
    }
}
