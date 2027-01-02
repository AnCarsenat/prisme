//! CAS: symbolic algebra, the HP Prime's CAS view on Pr1sme.
//!
//! Type a command and Enter: `factor(x^2-1)`, `expand((x+1)^3)`, `solve(x^2=2)`,
//! `diff(sin(x)^2)`, `int(1/x)`, `simplify(...)`. The soft keys type the five commonest with the
//! cursor inside the brackets; the **CAS** soft key (or the Toolbox key) opens every command, by
//! topic: Algebra, Rewrite, Calculus, Solve, Integer, Polynomial, Matrix, Complex, Probability,
//! Plot. Entries and answers are drawn in textbook notation when they can
//! be, as text otherwise (lists, several arguments). Enter on an empty line repeats the last
//! entry; Up browses the history (Up/Down along it, Left/Right entry or answer, Enter copies to
//! the entry line at the cursor); Esc clears, then leaves. A drag scrolls the history, a tap
//! chooses an entry; Backspace deletes it (the next older one is chosen; none left: back to the
//! line). Shift+Backspace empties the line, or, when it is empty or an entry is chosen, clears
//! the history.
//!
//! **Clipboard** ([`prisme_ui::clipboard`]): Shift+arrows select on the entry line (Shift+↑↓:
//! to its start or end, instead of browsing), Shift+Help cuts, Shift+View copies, Shift+Menu
//! pastes; with a history entry chosen, Shift+View (or Shift+Help) copies its entry or its
//! answer, as chosen.
//!
//! The angle mode and the Exact/Approx setting (top bar, status panel) go to the engine. What
//! the engine warns about (`Warning : using implicit multiplication for (x+1)(x-1)`) is shown
//! in small grey text under the answer, one line; it never goes to the console.
//!
//! **Drawing**: `plot(f)` or `plot(f, x=a..b)` (also `plotfunc`) draws the curve in the history,
//! from the engine's own values of `f`, so anything it can evaluate can be drawn
//! (`plot(diff(x^3-3x))`, `plot(Gamma(x), x=-4..4)`). Default range: −10..10.
//!
//! **Programs**: a function a program defines (`def area(r): ...` in the Program app) can be
//! called with numbers, `area(2)` or `area(a+1)` once `a` has a value ([`CasApp::with_programs`]).
//! Giac evaluates the arguments to numbers, Python runs the function, its value goes into the
//! command in its place: so `area(x)` (symbolic) is an error. Giac commands, documented Home
//! functions and functions defined in the CAS keep their names. The Toolbox lists the programs'
//! functions under **Program**; exam mode refuses them when it blocks Python. A list or a
//! matrix a function answers goes into the command as the CAS writes one; alone on the line a
//! text is shown as it is and `prisme.graph(...)` goes to Graph.
//!
//! **App commands** ([`prisme_ui::request`]): `graph(f)` (each equation worked out by the CAS
//! first), `stats(...)`, `sheet(...)` alone on the line open Graph, Stats or Sheet with it.

#![no_std]

extern crate alloc;

use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use embedded_graphics::mono_font::MonoTextStyle;
use embedded_graphics::pixelcolor::Rgb565;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::{Line, PrimitiveStyle, Rectangle};
use prisme_cas::{Cas, Settings};
use prisme_hal::{Event, Framebuffer, Key, TouchPhase};
use prisme_python::programs::{blocked, cas_number, expand, Function, Programs, Value};
use prisme_ui::complete::{Completed, Completion};
use prisme_ui::drag::{Drag, Gesture};
use prisme_ui::font::{BODY, LABEL, LH};
use prisme_ui::input::Alpha;
use prisme_ui::input::{draw_line, tap_line, Input, TextInput};
use prisme_ui::mathinput::MathInput;
use prisme_ui::picker::{Picked, Picker};
use prisme_ui::request::{self, Request};
use prisme_ui::textbook::Lay;
use prisme_ui::{fill_rect, text, text_width, Angle, App, AppAction, CasMode, Entry, System, CONTENT, WIDTH_I};

/// The commands on the soft keys, typed as `name()`, and their labels (fit a 53 px key).
const COMMANDS: [&str; 5] = ["simplify", "factor", "solve", "diff", "int"];
/// The five commonest commands, then every CAS command in the Toolbox's menus.
const LABELS: [&str; 6] = ["simpl", "factor", "solve", "diff", "int", ">CAS"];

const LINE: i32 = prisme_ui::font::ROW;
const INPUT_Y: i32 = CONTENT.top_left.y + CONTENT.size.height as i32 - prisme_ui::font::ROW - 2;

struct Record {
    input: String,
    result: Result<String, String>,
    plot: Option<Plot>,
    /// What the engine warned about while evaluating it (one line, under the answer).
    note: Option<String>,
}

/// Height of a note line (the small face).
const NOTE_H: i32 = prisme_ui::font::SMALL_CH + 2;

/// The engine's notes as one line: the first one, `Warning : ` dropped.
fn note_line(notes: &str) -> Option<String> {
    let first = notes.lines().map(str::trim).find(|l| !l.is_empty())?;
    let first = first.strip_prefix("Warning :").or_else(|| first.strip_prefix("Warning:")).unwrap_or(first).trim();
    let more = notes.lines().filter(|l| !l.trim().is_empty()).count() > 1;
    Some(if more { format!("{first} (+more)") } else { first.into() })
}

/// `s` cut to `px` wide in the small face, with `...` when cut.
fn fit_small(s: &str, px: i32) -> String {
    let st = MonoTextStyle::new(prisme_ui::font::SMALL, Rgb565::BLACK);
    if text_width(s, st) <= px {
        return s.into();
    }
    let mut out = String::new();
    for c in s.chars() {
        out.push(c);
        if text_width(&format!("{out}..."), st) > px {
            out.pop();
            break;
        }
    }
    out + "..."
}

/// A drawn function: its values at evenly spaced points from `a` to `b`.
struct Plot {
    a: f64,
    b: f64,
    ys: Vec<Option<f64>>,
}

/// Points sampled for a plot (about one per 2 px).
const SAMPLES: usize = 150;
const PLOT_H: i32 = 64;

/// A name the CAS documents (its catalog): the CAS's own, which no program takes over.
fn documented(name: &str) -> bool {
    prisme_ui::catalog::lookup(name).is_some()
}

/// The arguments of a call to a program's function, worked out by the CAS: they must come out
/// as numbers.
fn cas_args(engine: &mut dyn Cas, name: &str, args: &[&str], sys: &System) -> Result<Vec<f64>, String> {
    let approx = Settings { degrees: sys.angle == Angle::Deg, approx: true };
    let mut values = Vec::new();
    for a in args {
        let v = engine.eval(a, approx)?;
        let v = v.trim().parse::<f64>().ok().filter(|v| v.is_finite());
        values.push(v.ok_or_else(|| format!("{name}: arguments must be numbers ({a} is not)"))?);
    }
    Ok(values)
}

/// A program's answer as the CAS reads it: `12`, `[1,2]`, `[[1,2],[3,4]]`, `"text"`.
fn cas_value(v: &Value) -> String {
    let list = |l: &[f64]| format!("[{}]", l.iter().map(|x| cas_number(*x)).collect::<Vec<_>>().join(","));
    match v {
        Value::Number(x) => cas_number(*x),
        Value::List(l) => list(l),
        Value::Matrix(m) => format!("[{}]", m.iter().map(|r| list(r)).collect::<Vec<_>>().join(",")),
        Value::Text(t) => format!("\"{}\"", t.replace('"', "'")),
        Value::Graph(_) => String::new(),
    }
}

/// `plot(f)`, `plot(f, x=a..b)`: (f, variable, a, b as typed).
fn plot_command(input: &str) -> Option<(String, String, String, String)> {
    let s = input.trim();
    let inner = s.strip_prefix("plotfunc(").or_else(|| s.strip_prefix("plot("))?.strip_suffix(')')?;
    // Split at the top-level comma.
    let mut depth = 0;
    let mut cut = None;
    for (i, c) in inner.char_indices() {
        match c {
            '(' | '[' => depth += 1,
            ')' | ']' => depth -= 1,
            ',' if depth == 0 => {
                cut = Some(i);
                break;
            }
            _ => {}
        }
    }
    let (f, range) = match cut {
        Some(i) => (&inner[..i], Some(inner[i + 1..].trim())),
        None => (inner, None),
    };
    let (var, a, b) = match range {
        None => ("x".into(), "-10".into(), "10".into()),
        Some(r) => {
            let (v, r) = r.split_once('=').unwrap_or(("x", r));
            let (a, b) = r.split_once("..")?;
            (v.trim().into(), a.trim().into(), b.trim().into())
        }
    };
    Some((f.trim().into(), var, a, b))
}

pub struct CasApp {
    engine: Box<dyn Cas>,
    input: TextInput,
    history: Vec<Record>,
    /// Names offered while one is typed.
    complete: Completion,
    /// The 2D entry, used when the Entry setting is Textbook.
    math: MathInput,
    /// Entry is Textbook (as of the last event).
    two_d: bool,
    /// The Vars key's menu, when open.
    vars_menu: Option<Picker>,
    /// Browsing the history: (entry, on its result rather than its input).
    browse: Option<(usize, bool)>,
    /// How far the history is scrolled back, in pixels (0: the newest entry just above the line).
    scroll: i32,
    /// The finger on the history: a drag scrolls it, a tap chooses an entry.
    drag: Drag,
    /// Runs the functions programs define, when given.
    programs: Option<Programs>,
    /// Exam mode blocks Python, as of the last event: autocompletion offers no programs then.
    exam_blocked: bool,
    /// An app command's request (`graph(x^2)`), until the host takes it.
    request: Option<Request>,
    /// The app the last history entry's request went to, until its answer comes.
    pending: Option<&'static str>,
}

impl CasApp {
    pub fn new(engine: Box<dyn Cas>) -> Self {
        Self {
            engine,
            input: TextInput::new(),
            history: Vec::new(),
            complete: Completion::new(),
            math: MathInput::new(),
            two_d: false,
            vars_menu: None,
            browse: None,
            scroll: 0,
            drag: Drag::new(),
            programs: None,
            exam_blocked: false,
            request: None,
            pending: None,
        }
    }

    /// Let commands call the functions of the programs in the Program app, with numbers.
    pub fn with_programs(mut self, programs: Programs) -> Self {
        self.programs = Some(programs);
        self
    }

    /// The names offered as one is typed, and the argument hint (for tests).
    pub fn completion(&self) -> &Completion {
        &self.complete
    }

    /// The program functions `input` may call, those the CAS does not claim: not its commands
    /// nor documented names, nor a function it defines (`f(x):=...`) or has defined.
    fn program_functions(&mut self, input: &str) -> Vec<Function> {
        let Some(p) = &self.programs else { return Vec::new() };
        // Being defined here (`f(x):=...`) or documented: the CAS's own.
        let defining = input.split_once(":=").map(|(l, _)| l.split('(').next().unwrap_or("").trim());
        let documented = |n: &str| documented(n) || defining == Some(n);
        let mut used = p.used(input, &documented);
        if !used.is_empty() {
            let cas_vars = self.engine.variables();
            used.retain(|f| !cas_vars.iter().any(|(n, _)| *n == f.name));
        }
        used
    }

    /// `input` with each call to a program function replaced by its value; `None`: no such call.
    /// A list or a matrix goes in as the CAS writes one, a text as a string.
    fn run_programs(&mut self, input: &str, sys: &mut System) -> Result<Option<String>, String> {
        let used = self.program_functions(input);
        if used.is_empty() {
            return Ok(None);
        }
        let Some(p) = &mut self.programs else { return Ok(None) };
        let engine = &mut self.engine;
        expand(input, &|n| used.iter().any(|f| f.name == n), &mut |name, args| {
            let f = used.iter().find(|f| f.name == name).ok_or("no such function")?;
            let values = cas_args(&mut **engine, name, args, sys)?;
            match p.call_value(f, &values, sys, Some(&mut **engine))? {
                Value::Graph(_) => Err(format!("{name} gives a graph: use it alone on the line")),
                v => Ok(cas_value(&v)),
            }
        })
    }

    /// A program's function alone on the line (`data(3)`), called with any answer it has.
    /// `None`: the line is something else.
    fn run_tool(&mut self, input: &str, sys: &mut System) -> Option<Result<Value, String>> {
        let (name, args) = request::whole_call(input)?;
        let f = self.program_functions(input).into_iter().find(|f| f.name == name)?;
        // Calls inside the arguments first: `data(area(2))`.
        let mut values = Vec::new();
        for a in &args {
            let a = match self.run_programs(a, sys) {
                Ok(r) => r.unwrap_or_else(|| a.clone()),
                Err(e) => return Some(Err(e)),
            };
            match cas_args(&mut *self.engine, name, &[a.as_str()], sys) {
                Ok(v) => values.extend(v),
                Err(e) => return Some(Err(e)),
            }
        }
        let p = self.programs.as_mut()?;
        Some(p.call_value(&f, &values, sys, Some(&mut *self.engine)))
    }

    /// An app command's line: the request goes to the host, the history says where. Graph gets
    /// each equation as the CAS works it out (`graph(diff(x^3))` plots `3*x^2`), except
    /// relations (`x^2+y^2=16`, `y<x`) and parametric pairs, which go as typed.
    fn app_command(&mut self, input: String, name: &str, args: &[String], sys: &mut System) {
        let approx = Settings { degrees: sys.angle == Angle::Deg, approx: true };
        // Calls to program functions first (a tool's list becomes a list); then, for stats and
        // sheet, what is not written out as a list the CAS works out: `stats(seq(k^2,k,1,9))`.
        let mut given = Vec::new();
        for a in args {
            let a = match self.run_programs(a, sys) {
                // A call alone comes back in brackets: `([1,4,9])`.
                Ok(Some(r)) => r
                    .strip_prefix("([")
                    .and_then(|r| r.strip_suffix("])"))
                    .filter(|l| !l.contains(['(', ')']))
                    .map_or(r.clone(), |l| format!("[{l}]")),
                Ok(None) => a.clone(),
                Err(e) => return self.push(Record { input, result: Err(e), plot: None, note: None }),
            };
            let literal = a.starts_with(['[', '{']) || prisme_ui::data::parse_name(a.trim()).is_some();
            let a = match (name, literal) {
                ("graph", _) | (_, true) => a,
                _ => match self.engine.eval(&a, approx) {
                    Ok(v) => v.trim().into(),
                    Err(e) => return self.push(Record { input, result: Err(e), plot: None, note: None }),
                },
            };
            given.push(a);
        }
        let args = &given;
        let exact = Settings { degrees: sys.angle == Angle::Deg, approx: sys.cas == CasMode::Approx };
        let engine = core::cell::RefCell::new(&mut self.engine);
        let mut num = |a: &str| -> Result<f64, String> {
            let v = engine.borrow_mut().eval(a, approx)?;
            v.trim().parse::<f64>().ok().filter(|v| v.is_finite()).ok_or_else(|| format!("{a} is not a number"))
        };
        let mut equation = |a: &str| -> Result<String, String> {
            let (lhs, rhs) = match a.split_once('=') {
                Some((l, r)) if l.trim() == "y" && !r.contains(['=', '<', '>']) => ("y=", r),
                _ => ("", a),
            };
            let pair = rhs.trim().starts_with('(') && rhs.contains(',');
            if pair || rhs.contains(['=', '<', '>']) {
                return Ok(a.into());
            }
            // What the CAS cannot work out goes as typed: Graph says if it cannot read it.
            match engine.borrow_mut().eval(rhs, exact) {
                Ok(v) if !v.trim().is_empty() => Ok(format!("{lhs}{}", v.trim())),
                _ => Ok(a.into()),
            }
        };
        let r = request::request(name, args, sys, &mut num, &mut equation);
        let result = match r {
            Ok(req) => {
                let app = req.app();
                self.pending = Some(app);
                self.request = Some(req);
                Ok(format!("\u{2192} {app}"))
            }
            Err(e) => Err(e),
        };
        self.push(Record { input, result, plot: None, note: None });
    }

    fn push(&mut self, r: Record) {
        self.history.push(r);
        if self.history.len() > 100 {
            self.history.remove(0);
        }
    }

    // ---- the entry line: one line, or 2D in Textbook entry ----

    /// Follow the Entry setting; what was typed is carried over when it changes.
    fn sync(&mut self, sys: &System) {
        let two_d = sys.entry == Entry::Textbook;
        if two_d != self.two_d {
            let line = if self.two_d { self.math.to_linear() } else { self.input.text().into() };
            self.two_d = two_d;
            self.clear_line();
            self.set_line(&line);
        }
    }

    fn line_is_empty(&self) -> bool {
        if self.two_d {
            self.math.is_empty()
        } else {
            self.input.text().is_empty()
        }
    }

    fn clear_line(&mut self) {
        self.input.clear();
        self.math.clear();
    }

    fn set_line(&mut self, s: &str) {
        if self.two_d {
            self.math.set_linear(s);
        } else {
            self.input.set(s);
        }
    }

    fn type_in(&mut self, s: &str) {
        if self.two_d {
            self.math.type_text(s);
        } else {
            self.input.type_text(s);
        }
    }

    fn word(&self) -> String {
        if self.two_d {
            self.math.word()
        } else {
            self.input.word().into()
        }
    }

    /// The names offered, and the hint for the function the cursor is in.
    fn update_completion(&mut self) {
        let w = self.word();
        let call = if self.two_d {
            self.math.call_context()
        } else {
            prisme_ui::complete::call_context(self.input.before_cursor())
        };
        // The programs' functions: read again when a name starts or the cursor enters an unknown
        // call, not at every key; none while exam mode blocks Python.
        if let Some(p) = &self.programs {
            if self.exam_blocked {
                self.complete.set_extra(Vec::new());
            } else if self.complete.wants_extra(&w, call.as_ref().map(|c| c.0.as_str())) {
                let fns = p.functions();
                self.complete
                    .set_extra(fns.iter().filter(|f| !documented(&f.name)).map(Function::completion).collect());
            }
        }
        self.complete.update(&w, true);
        self.complete.set_call(call, true);
    }

    /// Baseline of the 2D entry: it sits on the bottom edge and grows upwards.
    fn math_base(&self) -> i32 {
        let (_, _, down) = self.math.metrics();
        let ch = prisme_ui::font::CH;
        (INPUT_Y + ch - 3).min(INPUT_Y + ch - down)
    }

    /// Top of the entry (the 2D line grows upwards from the bottom).
    fn entry_top(&self) -> i32 {
        if self.two_d {
            let (_, up, _) = self.math.metrics();
            self.math_base() - up - 2
        } else {
            INPUT_Y - 2
        }
    }

    /// A tap on the entry line puts the cursor where it lands (and leaves the history).
    /// False when the tap is elsewhere.
    fn tap_entry(&mut self, x: i32, y: i32) -> bool {
        let bottom = CONTENT.top_left.y + CONTENT.size.height as i32;
        if y < self.entry_top() || y >= bottom {
            return false;
        }
        if self.two_d {
            self.math.tap(6, self.math_base(), x, y);
        } else {
            tap_line(&mut self.input, "", x);
        }
        self.browse = None;
        true
    }

    /// The entries in the history.
    pub fn history_len(&self) -> usize {
        self.history.len()
    }

    /// The entries in the history, oldest first.
    pub fn history_inputs(&self) -> Vec<&str> {
        self.history.iter().map(|r| r.input.as_str()).collect()
    }

    /// What is typed on the entry line, as one line.
    pub fn line(&self) -> String {
        if self.two_d {
            self.math.to_linear()
        } else {
            self.input.text().into()
        }
    }

    /// The history entry chosen (by ↑↓ or a tap): (index, its answer rather than its entry).
    pub fn selected(&self) -> Option<(usize, bool)> {
        self.browse
    }

    /// How far the history is scrolled back, in pixels.
    pub fn scrolled(&self) -> i32 {
        self.scroll
    }

    /// Where the history ends, just above the entry (which grows up in 2D).
    pub fn history_bottom(&self) -> i32 {
        self.entry_top() - 2
    }

    /// Scroll the history back by `want` pixels, as far as it goes (its oldest entry at the
    /// top). Adds up only the entries needed, not the whole history.
    fn scroll_to(&mut self, want: i32, sys: &System) {
        let room = self.history_bottom() - CONTENT.top_left.y;
        let want = want.max(0);
        let mut total = 0;
        for r in self.history.iter().rev() {
            total += record_h(r, sys).0;
            if total >= want + room {
                self.scroll = want;
                return;
            }
        }
        self.scroll = want.min(total - room).max(0);
    }

    /// Scroll just enough for entry `i` to be on screen.
    fn reveal(&mut self, i: usize, sys: &System) {
        let room = self.history_bottom() - CONTENT.top_left.y;
        let below: i32 = self.history[i + 1..].iter().map(|r| record_h(r, sys).0).sum();
        let h = record_h(&self.history[i], sys).0;
        self.scroll = self.scroll.max(below + h - room).min(below).max(0);
    }

    /// The history entry under height `y`: (index, on its answer). An error or a plot cannot
    /// be copied, so a tap on one chooses the entry.
    fn hit(&self, y: i32, sys: &System) -> Option<(usize, bool)> {
        let bottom = self.history_bottom();
        if y < CONTENT.top_left.y || y >= bottom {
            return None;
        }
        let mut top = bottom + self.scroll;
        for (idx, r) in self.history.iter().enumerate().rev() {
            let (h, entry_h) = record_h(r, sys);
            top -= h;
            if y >= top {
                return Some((idx, y >= top + entry_h && copyable(r)));
            }
        }
        None
    }

    /// Shift+Backspace (HP's Clear, in two steps): a line with something typed is emptied;
    /// an empty line, or a chosen history entry, clears the history.
    fn clear_step(&mut self) {
        if self.browse.is_none() && !self.line_is_empty() {
            self.clear_line();
        } else {
            self.clear_history();
        }
    }

    fn clear_history(&mut self) {
        self.history.clear();
        self.browse = None;
        self.scroll = 0;
    }

    /// Backspace on a chosen entry: that entry (its input and answer) goes. The next older one
    /// is chosen, or the newer one when it was the oldest; with none left, the entry line has
    /// the keys again. The engine's variables stay as they are.
    fn delete_entry(&mut self, i: usize, answer: bool, sys: &System) {
        self.history.remove(i);
        if self.history.is_empty() {
            self.browse = None;
            self.scroll = 0;
            return;
        }
        let next = i.saturating_sub(1).min(self.history.len() - 1);
        self.browse = Some((next, answer && copyable(&self.history[next])));
        self.scroll_to(self.scroll, sys);
        self.reveal(next, sys);
    }

    /// The last answer (or error).
    pub fn last(&self) -> Option<&Result<String, String>> {
        self.history.last().map(|r| &r.result)
    }

    /// What the engine warned about for the last answer, as shown under it.
    pub fn last_note(&self) -> Option<&str> {
        self.history.last().and_then(|r| r.note.as_deref())
    }

    fn evaluate(&mut self, input: String, sys: &mut System) {
        let settings = Settings { degrees: sys.angle == Angle::Deg, approx: sys.cas == CasMode::Approx };
        // The matrices and lists (M1, L2) become their values first, so they never reach the
        // program lookup; then calls to program functions become numbers.
        let data = prisme_ui::data::cas_text(&input, sys);
        // App commands, on a line of their own: `graph(x^2)` goes to Graph.
        if let Some((name, args)) = request::command(&data) {
            let name = String::from(name);
            return self.app_command(input, &name, &args, sys);
        }
        // A program's function alone on the line: any answer it has; a text as it is, a graph
        // to Graph, the rest worked out by the CAS as if typed.
        let tool = match self.run_tool(&data, sys) {
            None => None,
            Some(Ok(Value::Text(t))) => {
                return self.push(Record { input, result: Ok(t.replace('\n', " ")), plot: None, note: None })
            }
            Some(Ok(Value::Graph(eqs))) => {
                let app = "Graph";
                self.pending = Some(app);
                self.request = Some(Request::Graph(eqs));
                return self.push(Record { input, result: Ok(format!("\u{2192} {app}")), plot: None, note: None });
            }
            Some(Ok(v)) => Some(Ok(Some(cas_value(&v)))),
            Some(Err(e)) => Some(Err(e)),
        };
        let ran = match tool {
            Some(r) => r,
            None => self.run_programs(&data, sys),
        };
        let (result, plot) = match ran {
            Err(e) => (Err(e), None),
            Ok(ran) => {
                let command = ran.as_deref().unwrap_or(&data);
                match plot_command(command) {
                    Some(cmd) => match self.plot(&cmd) {
                        Ok(p) => (Ok(String::new()), Some(p)),
                        Err(e) => (Err(e), None),
                    },
                    None => (self.engine.eval(command, settings), None),
                }
            }
        };
        let note = note_line(&self.engine.take_notes());
        self.push(Record { input, result, plot, note });
    }

    fn plot(&mut self, (f, var, a, b): &(String, String, String, String)) -> Result<Plot, String> {
        let approx = Settings { degrees: false, approx: true };
        let num = |e: &mut Box<dyn Cas>, s: &str| -> Result<f64, String> {
            e.eval(s, approx)?.trim().parse::<f64>().map_err(|_| format!("plot: {s} is not a number"))
        };
        let (a, b) = (num(&mut self.engine, a)?, num(&mut self.engine, b)?);
        if a.partial_cmp(&b) != Some(core::cmp::Ordering::Less) {
            return Err("plot: the range must go from small to large".into());
        }
        let ys = self.engine.sample(f, var, a, b, SAMPLES)?;
        if ys.iter().all(Option::is_none) {
            return Err(format!("plot: no numbers for {f} there (undefined, or unknown function?)"));
        }
        Ok(Plot { a, b, ys })
    }
}

/// A plot in the history: a framed box, axes where they fall inside, the curve, the ranges.
fn draw_plot(fb: &mut Framebuffer, p: &Plot, top: i32, sys: &System) {
    let t = sys.theme;
    let (x0, w) = (6, WIDTH_I - 12);
    let frame = Rectangle::new(Point::new(x0, top), Size::new(w as u32, PLOT_H as u32));
    let _ = frame.into_styled(PrimitiveStyle::with_stroke(t.hair, 1)).draw(fb);
    // y range from the values, ignoring the extreme 3% on each side (poles), with a margin.
    let mut v: Vec<f64> = p.ys.iter().flatten().copied().collect();
    v.sort_by(|a, b| a.partial_cmp(b).unwrap_or(core::cmp::Ordering::Equal));
    let cut = v.len() * 3 / 100;
    let (mut lo, mut hi) = (v[cut], v[v.len() - 1 - cut]);
    if hi - lo < 1e-9 {
        lo -= 1.0;
        hi += 1.0;
    }
    let pad = (hi - lo) * 0.08;
    let (lo, hi) = (lo - pad, hi + pad);
    let inner_h = (PLOT_H - 2) as f64;
    let sx = |x: f64| x0 as f64 + 1.0 + (x - p.a) / (p.b - p.a) * (w - 2) as f64;
    let sy = |y: f64| top as f64 + 1.0 + (hi - y) / (hi - lo) * inner_h;
    let axis = PrimitiveStyle::with_stroke(t.muted, 1);
    if p.a < 0.0 && p.b > 0.0 {
        let x = sx(0.0) as i32;
        let _ = Line::new(Point::new(x, top + 1), Point::new(x, top + PLOT_H - 2)).into_styled(axis).draw(fb);
    }
    if lo < 0.0 && hi > 0.0 {
        let y = sy(0.0) as i32;
        let _ = Line::new(Point::new(x0 + 1, y), Point::new(x0 + w - 2, y)).into_styled(axis).draw(fb);
    }
    let curve = PrimitiveStyle::with_stroke(t.accent, 1);
    let n = p.ys.len() - 1;
    let clip = |y: f64| y.clamp((top + 1) as f64, (top + PLOT_H - 2) as f64) as i32;
    let mut prev: Option<(f64, f64)> = None;
    for (i, y) in p.ys.iter().enumerate() {
        let x = p.a + (p.b - p.a) * i as f64 / n as f64;
        let pt = y.map(|y| (sx(x), sy(y)));
        if let (Some((px, py)), Some((cx, cy))) = (prev, pt) {
            // Do not join across a pole (a jump of more than the box height).
            if (cy - py).abs() < inner_h {
                let _ = Line::new(Point::new(px as i32, clip(py)), Point::new(cx as i32, clip(cy)))
                    .into_styled(curve)
                    .draw(fb);
            }
        }
        prev = pt;
    }
    let st = MonoTextStyle::new(LABEL, t.muted);
    // Range labels on a paper backing, so the curve and axes don't run through them.
    let label = |fb: &mut Framebuffer, s: &str, x: i32, y: i32| {
        let r = Rectangle::new(Point::new(x - 1, y - 1), Size::new(text_width(s, st) as u32 + 2, LH as u32 + 2));
        let _ = r.into_styled(PrimitiveStyle::with_fill(t.paper)).draw(fb);
        text(fb, s, Point::new(x, y), st);
    };
    let range = format!("x: {} .. {}", short(p.a), short(p.b));
    label(fb, &range, x0 + 3, top + PLOT_H - LH - 3);
    let yr = format!("y: {} .. {}", short(lo), short(hi));
    label(fb, &yr, x0 + w - 3 - text_width(&yr, st), top + 3);
}

/// A bound for a plot label: few digits.
fn short(v: f64) -> String {
    let r = libm::round(v * 100.0) / 100.0;
    if r == libm::trunc(r) && r.abs() < 1e9 {
        format!("{}", r as i64)
    } else {
        format!("{r}")
    }
}

/// Textbook layout (expressions, lists, matrices, equations), `None` if it does not read as maths.
fn pretty(s: &str) -> Option<Lay> {
    prisme_ui::textbook::display(s)
}

/// Decimal numbers in a CAS answer, in the Number Format setting (exact parts untouched).
fn reformat(s: &str, sys: &System) -> String {
    if sys.num_format == prisme_math::NumFormat::Standard {
        return s.into();
    }
    let mut out = String::new();
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() {
        let starts_number =
            b[i].is_ascii_digit() && (i == 0 || !(b[i - 1].is_ascii_alphanumeric() || b[i - 1] == b'_'));
        if !starts_number {
            out.push(b[i] as char);
            i += 1;
            continue;
        }
        let mut j = i;
        while j < b.len() && (b[j].is_ascii_digit() || b[j] == b'.') {
            j += 1;
        }
        // An exponent: e-5, E+3.
        if j < b.len() && (b[j] == b'e' || b[j] == b'E') {
            let mut k = j + 1;
            if k < b.len() && (b[k] == b'-' || b[k] == b'+') {
                k += 1;
            }
            if k < b.len() && b[k].is_ascii_digit() {
                while k < b.len() && b[k].is_ascii_digit() {
                    k += 1;
                }
                j = k;
            }
        }
        let tok = &s[i..j];
        // Only decimals: integers and fractions stay exact.
        match tok.parse::<f64>() {
            Ok(v) if tok.contains(['.', 'e', 'E']) => out.push_str(&sys.number(v)),
            _ => out.push_str(tok),
        }
        i = j;
    }
    out
}

/// Draw `s` right-aligned at `right` with its baseline at `base`: textbook if possible.
/// How a history line is shown: in textbook form if it reads as one expression and fits the
/// width, else as text wrapped onto as many lines as it needs (long answers are never cut off).
enum Shown {
    Pretty(Lay),
    Lines(Vec<String>),
}

const WIDTH_AVAIL: i32 = WIDTH_I - 12;

fn shown(s: &str, textbook: bool) -> Shown {
    match pretty(s).filter(|_| textbook) {
        Some(l) if l.w <= WIDTH_AVAIL => Shown::Pretty(l),
        // Wrapped to the width, breaking after an operator or a comma where possible.
        _ => Shown::Lines(wrap_math(s, WIDTH_AVAIL)),
    }
}

/// Lines of `s` no wider than `px`, broken after `+ - * , =` when one is on the line.
fn wrap_math(s: &str, px: i32) -> Vec<String> {
    let mut lines = Vec::new();
    let mut cur = String::new();
    let mut brk: Option<usize> = None; // byte index in cur just after the last break point
    for c in s.chars() {
        cur.push(c);
        if prisme_ui::font::width(&cur) > px && cur.chars().count() > 1 {
            let at = brk.filter(|&b| b < cur.len()).unwrap_or(cur.len() - c.len_utf8());
            let rest = cur.split_off(at);
            lines.push(core::mem::take(&mut cur));
            cur = rest;
            brk = None;
        }
        if matches!(c, '+' | '-' | '*' | ',' | '=') {
            brk = Some(cur.len());
        }
    }
    lines.push(cur);
    lines
}

impl Shown {
    fn width(&self, st: MonoTextStyle<'_, Rgb565>) -> i32 {
        match self {
            Shown::Pretty(l) => l.w,
            Shown::Lines(v) => v.iter().map(|l| text_width(l, st)).max().unwrap_or(0),
        }
    }

    fn height(&self) -> i32 {
        match self {
            Shown::Pretty(l) => l.height() + 2,
            Shown::Lines(v) => v.len().max(1) as i32 * LINE,
        }
    }

    /// Draw from `top`: entries on the left, answers on the right (wrapped text from the left).
    fn draw(&self, fb: &mut Framebuffer, top: i32, right_align: bool, st: MonoTextStyle<'_, Rgb565>, ink: Rgb565) {
        match self {
            Shown::Pretty(l) => {
                let x = if right_align { WIDTH_I - 6 - l.w } else { 6 };
                l.draw(fb, x, top + l.up, ink);
            }
            Shown::Lines(v) => {
                for (k, line) in v.iter().enumerate() {
                    let x = if right_align && v.len() == 1 { WIDTH_I - 6 - text_width(line, st) } else { 6 };
                    text(fb, line, Point::new(x, top + k as i32 * LINE), st);
                }
            }
        }
    }
}

/// An answer that can be put on the line: not an error, not a plot.
fn copyable(r: &Record) -> bool {
    r.result.is_ok() && r.plot.is_none()
}

/// How an answer is shown: textbook when it reads as maths; errors as wrapped text.
fn answer_shown(r: &Record, sys: &System) -> Shown {
    match &r.result {
        Ok(s) => shown(&reformat(s, sys), sys.textbook),
        // Errors: plain text in the small font, wrapped.
        Err(e) => match shown(e, false) {
            Shown::Pretty(_) => Shown::Lines(alloc::vec![e.clone()]),
            lines => lines,
        },
    }
}

/// Height of an entry in the history, and of its input part.
fn record_h(r: &Record, sys: &System) -> (i32, i32) {
    let e = shown(&r.input, sys.textbook).height();
    let a = if r.plot.is_some() { PLOT_H + 4 } else { answer_shown(r, sys).height() };
    (e + a + 3 + if r.note.is_some() { NOTE_H } else { 0 }, e)
}

impl CasApp {
    /// Browsing the history (as on HP OS): Up/Down go through it, Left/Right pick the entry or
    /// the answer, Enter puts it in the entry line at the cursor, Esc (or any other key)
    /// leaves. A tap chooses an entry too.
    fn browse_key(&mut self, key: Key, i: usize, answer: bool, sys: &System) -> Option<AppAction> {
        match key {
            Key::Up => {
                self.browse = Some((i.saturating_sub(1), answer));
                self.reveal(i.saturating_sub(1), sys);
            }
            Key::Down if i + 1 < self.history.len() => {
                self.browse = Some((i + 1, answer));
                self.reveal(i + 1, sys);
            }
            Key::Down => {
                self.browse = None;
                self.scroll = 0;
            }
            Key::Left => self.browse = Some((i, false)),
            Key::Right if copyable(&self.history[i]) => self.browse = Some((i, true)),
            Key::Right => {}
            // Shift stays with the entry chosen (for Shift+Backspace).
            Key::Shift => {
                let _ = if self.two_d { self.math.key(key) } else { self.input.key(key) };
            }
            Key::Enter => {
                self.browse = None;
                let r = &self.history[i];
                let copy = match (answer, &r.result) {
                    (true, Ok(s)) if r.plot.is_none() => s.clone(),
                    (true, _) => return Some(AppAction::Redraw),
                    (false, _) => r.input.clone(),
                };
                // At the cursor, in 2D in Textbook entry; the cursor goes after it.
                if self.two_d {
                    self.math.insert_linear(&copy);
                } else {
                    let at = self.input.cursor();
                    self.input.type_text(&copy);
                    self.input.set_cursor(at + copy.len());
                }
            }
            Key::Backspace => self.delete_entry(i, answer, sys),
            Key::Esc => self.browse = None,
            _ => {
                self.browse = None;
                return None; // the key goes on to the entry
            }
        }
        Some(AppAction::Redraw)
    }

    fn handle_key(&mut self, ev: Event, sys: &mut System) -> AppAction {
        let Event::Key { key, pressed: true } = ev else { return AppAction::None };
        // Shift+Backspace: empty the line, or clear the history (see `clear_step`).
        let shifted = if self.two_d { self.math.shift } else { self.input.shift };
        if key == Key::Backspace && shifted {
            self.math.shift = false;
            self.input.shift = false;
            self.clear_step();
            return AppAction::Redraw;
        }
        if let Some((i, answer)) = self.browse {
            if let Some(a) = self.browse_key(key, i, answer, sys) {
                return a;
            }
        }
        match key {
            // In 2D entry ↑↓ first move between numerator and denominator.
            Key::Up | Key::Down if self.two_d && matches!(self.math.key(key), Input::Changed) => {
                return AppAction::Redraw;
            }
            // Shift+↑↓ (and ↑↓ while selecting) select on the line rather than browse.
            Key::Up | Key::Down if !self.two_d && (self.input.shift || self.input.selecting()) => {}
            Key::Up if !self.history.is_empty() => {
                let last = self.history.len() - 1;
                self.browse = Some((last, copyable(&self.history[last])));
                self.reveal(last, sys);
                return AppAction::Redraw;
            }
            Key::Up | Key::Down => return AppAction::None,
            _ => {}
        }
        // Typing shows the newest entries again.
        if !matches!(key, Key::Shift | Key::Alpha) {
            self.scroll = 0;
        }
        let selecting = if self.two_d { self.math.selecting() } else { self.input.selecting() };
        match key {
            Key::Esc if selecting => {} // ends the selection
            Key::Esc if self.line_is_empty() => return AppAction::Exit,
            Key::Esc => {
                self.clear_line();
                return AppAction::Redraw;
            }
            _ => {}
        }
        let r = if self.two_d { self.math.key(key) } else { self.input.key(key) };
        match r {
            Input::Submit(line) => {
                let entry = if line.trim().is_empty() {
                    match self.history.last() {
                        Some(r) => r.input.clone(),
                        None => return AppAction::None,
                    }
                } else {
                    line
                };
                self.evaluate(entry, sys);
                AppAction::Redraw
            }
            Input::Changed => AppAction::Redraw,
            Input::Unhandled(_) => AppAction::None,
        }
    }
}

impl App for CasApp {
    fn name(&self) -> &str {
        "CAS"
    }

    fn clear(&mut self, _: &mut System) -> bool {
        self.clear_history();
        self.clear_line();
        true
    }

    fn clip(&mut self, op: prisme_ui::clipboard::Clip, sys: &mut System) -> bool {
        use prisme_ui::clipboard::Clip;
        self.sync(sys);
        // A history entry chosen: cut and copy take it (the history stays as it is).
        if let (Some((i, answer)), false) = (self.browse, op == Clip::Paste) {
            let r = &self.history[i];
            sys.clipboard = match (answer, &r.result) {
                (true, Ok(s)) if r.plot.is_none() => s.clone(),
                (true, _) => return false,
                (false, _) => r.input.clone(),
            };
            return true;
        }
        let done = if self.two_d { self.math.clip(op, sys) } else { self.input.clip(op, sys) };
        if done && op == Clip::Paste {
            self.browse = None;
            self.scroll = 0;
        }
        self.update_completion();
        done
    }

    fn alpha(&self) -> Alpha {
        if self.two_d {
            self.math.alpha
        } else {
            self.input.alpha
        }
    }

    fn shift(&self) -> Option<bool> {
        Some(if self.two_d { self.math.shift } else { self.input.shift })
    }

    fn softkeys(&self, _: &System) -> [&str; 6] {
        LABELS
    }

    fn toolbox(&mut self, sys: &System) -> Option<prisme_ui::toolbox::Toolbox> {
        self.exam_blocked = blocked(sys);
        let p = self.programs.as_ref()?;
        let fns = if blocked(sys) { Vec::new() } else { p.functions() };
        // Read for the tab: autocompletion gets the same list.
        self.complete.set_extra(fns.iter().filter(|f| !documented(&f.name)).map(Function::completion).collect());
        let lines = fns.iter().map(Function::toolbox_line).collect();
        Some(prisme_ui::toolbox::Toolbox::cas().with_tab("Program", lines))
    }

    fn handle(&mut self, ev: Event, sys: &mut System) -> AppAction {
        self.exam_blocked = blocked(sys);
        self.sync(sys);
        if let Some(m) = &mut self.vars_menu {
            return match m.handle(ev) {
                Picked::None => AppAction::None,
                Picked::Redraw => AppAction::Redraw,
                Picked::Close => {
                    self.vars_menu = None;
                    AppAction::Redraw
                }
                Picked::Insert(t) => {
                    self.vars_menu = None;
                    self.type_in(&t);
                    AppAction::Redraw
                }
            };
        }
        // Vars (without Alpha, which types A): what was defined with := (or =>).
        let plain = if self.two_d { self.math.alpha == Alpha::Off && !self.math.shift } else { self.input.plain() };
        if matches!(ev, Event::Key { key: Key::Vars, pressed: true }) && plain {
            let mut items: Vec<(String, String)> =
                self.engine.variables().into_iter().map(|(n, v)| (format!("{n} = {v}"), n)).collect();
            items.extend(sys.data_set()); // the matrices and lists that hold something
            self.vars_menu = Some(Picker::new("CAS variables", items, "None yet: a:=5, f(x):=x^2, or 5=>a"));
            return AppAction::Redraw;
        }
        // The history: a drag scrolls it; a tap goes on below.
        if let Event::Touch { x, y, phase } = ev {
            match self.drag.touch(x, y, phase) {
                Gesture::Scroll(dy) => {
                    let was = self.scroll;
                    self.scroll_to(self.scroll + dy, sys);
                    return if self.scroll == was { AppAction::None } else { AppAction::Redraw };
                }
                Gesture::None | Gesture::End => return AppAction::None,
                Gesture::Tap(..) => {}
            }
        }
        let done = match ev {
            Event::Key { key, pressed: true } => self.complete.key(key),
            Event::Touch { x, y, phase: TouchPhase::Up } => self.complete.tap(x as i32, y as i32, self.entry_top()),
            _ => Completed::NotMine,
        };
        match done {
            Completed::Redraw => return AppAction::Redraw,
            Completed::Insert(s) => {
                self.type_in(&s);
                self.update_completion();
                return AppAction::Redraw;
            }
            Completed::NotMine => {}
        }
        // A tap on the entry line puts the cursor there (and leaves the history); a tap on the
        // history chooses that entry, for Enter to put it on the line.
        if let Event::Touch { x, y, phase: TouchPhase::Up } = ev {
            if self.tap_entry(x as i32, y as i32) {
                self.update_completion();
                return AppAction::Redraw;
            }
            let (was, scroll) = (self.browse, self.scroll);
            self.browse = self.hit(y as i32, sys);
            // An entry cut at an edge comes fully into view.
            if let Some((i, _)) = self.browse {
                self.reveal(i, sys);
            }
            return if (self.browse, self.scroll) == (was, scroll) { AppAction::None } else { AppAction::Redraw };
        }
        let a = self.handle_key(ev, sys);
        self.update_completion();
        // An app command was entered: the host takes its request.
        if self.request.is_some() {
            return AppAction::Request;
        }
        a
    }

    fn take_request(&mut self) -> Option<Request> {
        self.request.take()
    }

    /// The target app's answer goes on the command's history line: `→ Graph: x^2 added (F3)`.
    fn answered(&mut self, r: Result<String, String>) {
        let (Some(app), Some(last)) = (self.pending.take(), self.history.last_mut()) else { return };
        last.result = r.map(|said| format!("\u{2192} {app}: {said}"));
    }

    fn softkey(&mut self, index: usize, sys: &mut System) -> AppAction {
        self.exam_blocked = blocked(sys);
        self.sync(sys);
        if index >= COMMANDS.len() {
            return AppAction::Toolbox;
        }
        self.type_in(&alloc::format!("{}()", COMMANDS[index]));
        self.update_completion();
        AppAction::Redraw
    }

    fn insert(&mut self, text: &str) -> Option<AppAction> {
        self.type_in(text);
        self.update_completion();
        Some(AppAction::Redraw)
    }

    fn draw(&self, fb: &mut Framebuffer, sys: &System) {
        let t = sys.theme;
        let _ = fb.clear(t.paper);
        let hair = PrimitiveStyle::with_stroke(t.hair, 1);
        // Newest entry just above the entry line, older ones upwards; scrolled back by
        // `scroll`. An entry cut at the top goes under the top bar (drawn after).
        let bottom = self.history_bottom();
        let mut y = bottom + self.scroll;
        for (idx, r) in self.history.iter().enumerate().rev() {
            let body = MonoTextStyle::new(BODY, t.ink);
            let err = MonoTextStyle::new(LABEL, t.accent);
            let entry = shown(&r.input, sys.textbook);
            let entry_h = entry.height();
            let answer = answer_shown(r, sys);
            let answer_h = if r.plot.is_some() { PLOT_H + 4 } else { answer.height() };
            let note_h = if r.note.is_some() { NOTE_H } else { 0 };
            let h = entry_h + answer_h + note_h + 3;
            y -= h;
            if y >= bottom {
                continue; // scrolled off below the line
            }
            if y + h <= CONTENT.top_left.y {
                break;
            }
            // The chosen part on a highlight, as HP OS shows the history selection.
            let chosen = self.browse.filter(|(i, _)| *i == idx).map(|(_, a)| a);
            let mark = |fb: &mut Framebuffer, x: i32, top: i32, w: i32, h: i32| {
                let r = Rectangle::new(Point::new(x - 2, top), Size::new((w + 4) as u32, h as u32));
                let _ = r.into_styled(PrimitiveStyle::with_fill(t.sel)).draw(fb);
            };
            if chosen == Some(false) {
                mark(fb, 6, y, entry.width(body), entry_h);
                entry.draw(fb, y + 1, false, MonoTextStyle::new(BODY, t.sel_ink), t.sel_ink);
            } else {
                entry.draw(fb, y + 1, false, body, t.ink);
            }
            let ay = y + entry_h;
            match (&r.plot, &r.result) {
                (Some(p), _) => draw_plot(fb, p, ay + 2, sys),
                (None, Ok(_)) if chosen == Some(true) => {
                    let w = answer.width(body);
                    let x = if matches!(answer, Shown::Lines(ref v) if v.len() > 1) { 6 } else { WIDTH_I - 6 - w };
                    mark(fb, x, ay, w, answer_h);
                    answer.draw(fb, ay + 1, true, MonoTextStyle::new(BODY, t.sel_ink), t.sel_ink);
                }
                (None, Ok(_)) => answer.draw(fb, ay + 1, true, body, t.ink),
                (None, Err(_)) => answer.draw(fb, ay + 1, true, err, t.accent),
            }
            if let Some(n) = &r.note {
                let st = MonoTextStyle::new(prisme_ui::font::SMALL, t.muted);
                text(fb, &fit_small(n, WIDTH_AVAIL), Point::new(6, ay + answer_h + 1), st);
            }
            let sep = ay + answer_h + note_h + 1;
            let _ = Line::new(Point::new(6, sep), Point::new(WIDTH_I - 6, sep)).into_styled(hair).draw(fb);
        }
        // An entry cut at the bottom stops above the entry line.
        if self.scroll > 0 {
            let end = CONTENT.top_left.y + CONTENT.size.height as i32;
            fill_rect(
                fb,
                Rectangle::new(Point::new(0, bottom), Size::new(WIDTH_I as u32, (end - bottom) as u32)),
                t.paper,
            );
        }
        if self.two_d {
            self.math.draw(fb, 6, self.math_base(), sys);
        } else {
            draw_line(fb, &self.input, "", INPUT_Y, sys);
        }
        self.complete.draw(fb, self.entry_top(), sys);
        if let Some(m) = &self.vars_menu {
            m.draw(fb, sys);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cmd(s: &str) -> Option<(String, String, String, String)> {
        plot_command(s)
    }

    #[test]
    fn notes_are_one_short_line() {
        assert_eq!(note_line(""), None);
        assert_eq!(note_line("\n  \n"), None);
        assert_eq!(
            note_line("Warning : using implicit multiplication for (x+1)(x-1)\n").as_deref(),
            Some("using implicit multiplication for (x+1)(x-1)")
        );
        assert_eq!(note_line("a\nb").as_deref(), Some("a (+more)"));
        let long = fit_small(&"x".repeat(500), 100);
        assert!(
            long.ends_with("...")
                && text_width(&long, MonoTextStyle::new(prisme_ui::font::SMALL, Rgb565::BLACK)) <= 100
        );
        assert_eq!(fit_small("short", 100), "short");
    }

    #[test]
    fn plot_commands() {
        let t = |f: &str, v: &str, a: &str, b: &str| Some((f.into(), v.into(), a.into(), b.into()));
        assert_eq!(cmd("plot(sin(x))"), t("sin(x)", "x", "-10", "10"));
        assert_eq!(cmd("plot(sin(x), x=-pi..pi)"), t("sin(x)", "x", "-pi", "pi"));
        assert_eq!(cmd("plotfunc(t^2,t=0..3)"), t("t^2", "t", "0", "3"));
        assert_eq!(cmd("plot(max(x,1),x=0..2)"), t("max(x,1)", "x", "0", "2"), "comma inside brackets");
        assert_eq!(cmd("plot(f,0..1)"), t("f", "x", "0", "1"));
        assert_eq!(cmd("factor(x)"), None);
        assert_eq!(cmd("plot(x,1)"), None, "a second argument must be a range");
    }
}
