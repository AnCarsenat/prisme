//! Calc: the numeric calculator. Entry follows the system setting (status panel, "Entry").
//!
//! **Textbook** (default) — like algebraic, but the history shows each expression in 2D:
//! fractions stacked, exponents raised, radicals drawn.
//!
//! **Algebraic** — history on the left, results right-aligned (the TI home-screen layout). Type an
//! expression, Enter evaluates; Enter on an empty line repeats the last one. Up browses the history
//! (Up/Down along it, Left/Right input or result, Enter copies to the line). A drag scrolls the
//! history, a tap chooses an entry, Enter puts it at the cursor (in 2D in Textbook entry).
//! Backspace deletes the chosen entry (the next older one is chosen; none left: back to the
//! line); `ans` keeps the last answer computed. Shift+Backspace empties the line, or, when it is
//! empty or an entry is chosen, clears the history.
//!
//! **Clipboard** ([`prisme_ui::clipboard`]): Shift+arrows select on the entry line (Shift+↑↓:
//! to its start or end, instead of browsing), Shift+Help cuts, Shift+View copies, Shift+Menu
//! pastes; with a history entry chosen, Shift+View (or Shift+Help) copies it, its input or its
//! result as chosen.
//!
//! **RPN** — a stack, level 1 at the bottom next to the input line, values right-aligned.
//! Enter pushes (empty line: DUP). Operators and function keys act at once, pushing what is typed
//! first (`3 Enter 4 +`, or `3 Enter 4` then `+`). Backspace on an empty line: DROP.
//! +/− changes the sign of what is typed, or of level 1. Soft keys: SWAP DROP DUP ROT UNDO CLEAR.
//!
//! **RPN+** — the same, except empty levels count as 0 (`55 −` gives −55) and **HIST** opens the
//! timeline: every step with the stack after it. ↑↓ choose, Enter goes back to that state (the
//! jump is a new step, so nothing is lost), Esc closes.
//!
//! **Programs**: a function a program defines (`def area(r): ...` in the Program app) is called
//! by name like a built-in one, `area(2)`, in every entry mode ([`Calc::with_programs`]). Its
//! arguments are evaluated here, Python runs it, the answer must be a number. The Toolbox lists
//! them under **Program**. Exam mode refuses them when it blocks Python. Alone on the line, a
//! function may answer a list, a matrix or a text (shown as they are) or `prisme.graph(...)`.
//!
//! **App commands** ([`prisme_ui::request`]): `graph(x^2)`, `stats(L1)`, `sheet(M1)` alone on
//! the line (Textbook and Algebraic) send a request to Graph, Stats or Sheet through the host,
//! which opens it; the history line says what was done (`→ Graph: x^2 added (F3)`).

#![no_std]

extern crate alloc;

use alloc::string::{String, ToString};
use alloc::vec::Vec;

use embedded_graphics::mono_font::MonoTextStyle;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::Rectangle;
use embedded_graphics::primitives::{Line, PrimitiveStyle};
use prisme_hal::{Event, Framebuffer, Key, TouchPhase};
use prisme_math::{eval, parse, parse_display, Ctx, Node, Op, Rpn};
use prisme_python::programs::{blocked, calc_number, expand, Function, Programs, Value};
use prisme_ui::complete::{Completed, Completion};
use prisme_ui::drag::{Drag, Gesture};
use prisme_ui::font::{BODY, LABEL};
use prisme_ui::input::{draw_line, tap_line, Alpha, Input, TextInput};
use prisme_ui::mathinput::MathInput;
use prisme_ui::picker::{Picked, Picker};
use prisme_ui::request::{self, Request};
use prisme_ui::textbook::layout;
use prisme_ui::{fill_rect, text, text_width, App, AppAction, Entry, System, CONTENT, WIDTH_I};

struct Record {
    expr: String,
    /// Parsed once, for textbook display.
    tree: Option<Node>,
    result: Result<String, String>,
    /// The value, so the Number Format setting applies to past results too.
    value: Option<f64>,
}

#[derive(Default)]
pub struct Calc {
    input: TextInput,
    /// Textbook mode types in 2D (fractions, exponents, roots).
    math: MathInput,
    /// The entry mode was Textbook at the last event (where Toolbox text goes).
    math_active: bool,
    history: Vec<Record>,
    ans: f64,
    rpn: Rpn,
    /// Last RPN error, shown above the input until the next key.
    message: Option<String>,
    /// RPN+ timeline view: the selected step, when open.
    timeline: Option<usize>,
    /// Function names offered while one is typed (Textbook and Algebraic).
    complete: Completion,
    /// The system as of the last event (for Toolbox text, which arrives without it).
    last_sys: System,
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
    /// An app command's request (`graph(x^2)`), until the host takes it.
    request: Option<Request>,
    /// The app the last history entry's request went to, until its answer comes.
    pending: Option<&'static str>,
}

const LINE: i32 = prisme_ui::font::ROW;
const INPUT_Y: i32 = CONTENT.top_left.y + CONTENT.size.height as i32 - prisme_ui::font::ROW - 2;

/// Height of an entry in the history, and of its expression (2D when `textbook`).
fn record_h(r: &Record, textbook: bool) -> (i32, i32) {
    let expr_h = r.tree.as_ref().filter(|_| textbook).map_or(LINE, |t| layout(t).height() + 2);
    (expr_h + LINE + 3, expr_h)
}

fn ctx(sys: &System, ans: f64) -> Ctx {
    Ctx { degrees: sys.angle == prisme_ui::Angle::Deg, ans, ..Ctx::default() }
}

/// `src` with the uses of matrices and lists (`sum(L1)`, `det(M1)`, `L1(2)`) replaced by the
/// numbers they give; `None`: it names none. See [`prisme_ui::data::numeric_text`].
fn data_text(src: &str, sys: &System, ans: f64) -> Result<Option<String>, String> {
    let c = Ctx { vars: sys.vars, ..ctx(sys, ans) };
    let out = prisme_ui::data::numeric_text(src, sys, &|a| eval(a, &c).map_err(|e| e.to_string()))?;
    Ok((out != src).then_some(out))
}

/// The RPN operation for a key, with Shift giving the second function, as printed on the G2.
fn rpn_op(key: Key, shift: bool) -> Option<Op> {
    Some(match (key, shift) {
        (Key::Plus, _) => Op::Add,
        (Key::Minus, _) => Op::Sub,
        (Key::Multiply, false) => Op::Mul,
        (Key::Divide, _) => Op::Div,
        (Key::Pow, _) => Op::Pow,
        (Key::Square, false) => Op::Func("sq"),
        (Key::Square, true) => Op::Func("sqrt"),
        (Key::Sin, false) => Op::Func("sin"),
        (Key::Sin, true) => Op::Func("asin"),
        (Key::Cos, false) => Op::Func("cos"),
        (Key::Cos, true) => Op::Func("acos"),
        (Key::Tan, false) => Op::Func("tan"),
        (Key::Tan, true) => Op::Func("atan"),
        (Key::Ln, false) => Op::Func("ln"),
        (Key::Ln, true) => Op::Func("exp"),
        (Key::Log, false) => Op::Func("log"),
        (Key::Log, true) => Op::Func("alog"),
        (Key::Neg, true) => Op::Func("abs"),
        _ => return None,
    })
}

/// A name Calc knows itself, which no program can take over: functions, constants, variables.
fn builtin(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    prisme_math::FUNCTIONS.contains(&lower.as_str())
        || matches!(lower.as_str(), "round" | "pi" | "e" | "ans" | "x" | "y" | "t")
        || prisme_math::var_index(name).is_some()
        || request::is_command(name)
}

impl Calc {
    pub fn new() -> Self {
        Self::default()
    }

    /// Let expressions call the functions of the programs in the Program app.
    pub fn with_programs(mut self, programs: Programs) -> Self {
        self.programs = Some(programs);
        self
    }

    /// The names offered as one is typed, and the argument hint (for tests).
    pub fn completion(&self) -> &Completion {
        &self.complete
    }

    /// `src` with each call to a program function replaced by its value; `None`: no such call.
    fn run_programs(&mut self, src: &str, sys: &mut System, ans: f64) -> Result<Option<String>, String> {
        let Some(p) = &mut self.programs else { return Ok(None) };
        let used = p.used(src, &builtin);
        if used.is_empty() {
            return Ok(None);
        }
        expand(src, &|n| used.iter().any(|f| f.name == n), &mut |name, args| {
            let f = used.iter().find(|f| f.name == name).ok_or("no such function")?;
            let ctx = Ctx { vars: sys.vars, ..ctx(sys, ans) };
            let args = args
                .iter()
                .map(|a| eval(a, &ctx).map_err(|e| alloc::format!("{name}: {e}")))
                .collect::<Result<Vec<f64>, String>>()?;
            p.call(f, &args, sys, None).map(calc_number)
        })
    }

    /// Values on the RPN stack, bottom to top (level 1 last).
    pub fn stack(&self) -> &[f64] {
        self.rpn.stack()
    }

    /// The expression behind each RPN level, bottom to top.
    pub fn exprs(&self) -> &[String] {
        self.rpn.exprs()
    }

    /// The entries in the history (Textbook and Algebraic).
    pub fn history_len(&self) -> usize {
        self.history.len()
    }

    /// The inputs in the history, oldest first.
    pub fn history_inputs(&self) -> Vec<&str> {
        self.history.iter().map(|r| r.expr.as_str()).collect()
    }

    /// What is typed on the entry line, as one line.
    pub fn line(&self, sys: &System) -> String {
        if sys.entry == Entry::Textbook {
            self.math.to_linear()
        } else {
            self.input.text().into()
        }
    }

    /// The history entry chosen (by ↑↓ or a tap): (index, its result rather than its input).
    pub fn selected(&self) -> Option<(usize, bool)> {
        self.browse
    }

    /// How far the history is scrolled back, in pixels.
    pub fn scrolled(&self) -> i32 {
        self.scroll
    }

    /// The last algebraic result, formatted, or the error message.
    pub fn last_result(&self) -> Option<&Result<String, String>> {
        self.history.last().map(|r| &r.result)
    }

    /// An app command's line: the request goes to the host, the history says where.
    fn app_command(&mut self, expr: String, name: &str, args: &[String], sys: &mut System) {
        // A tool's list or matrix as an argument: `stats(squares(5))`.
        let mut given = Vec::new();
        for a in args {
            let a = match (name, self.run_tool(a, sys)) {
                ("graph", _) | (_, None) => a.clone(),
                (_, Some(Ok(Value::List(l)))) => request::show_rows(&[l], false),
                (_, Some(Ok(Value::Matrix(m)))) => request::show_rows(&m, true),
                (_, Some(Ok(v))) => {
                    return self.send(expr, Err(alloc::format!("{name}: {a} gives a {}, not a list", v.kind())))
                }
                (_, Some(Err(e))) => return self.send(expr, Err(e)),
            };
            given.push(a);
        }
        let args = &given;
        let c = Ctx { vars: sys.vars, ..ctx(sys, self.ans) };
        let mut num = |a: &str| eval(a, &c).map_err(|e| e.to_string());
        let r = request::request(name, args, sys, &mut num, &mut |a| Ok(a.into()));
        self.send(expr, r);
    }

    /// A history entry for a request, `→ Graph` until the host answers ([`App::answered`]).
    fn send(&mut self, expr: String, r: Result<Request, String>) {
        let tree = parse_display(&expr).ok();
        let result = match r {
            Ok(req) => {
                let app = req.app();
                self.pending = Some(app);
                self.request = Some(req);
                Ok(alloc::format!("\u{2192} {app}"))
            }
            Err(e) => Err(e),
        };
        self.history.push(Record { expr, tree, result, value: None });
    }

    /// A program's function alone on the line (`data(3)`): its answer may be more than a
    /// number, a list, a matrix or a text shown as it is, or `prisme.graph(...)` sent to Graph.
    /// `None`: the line is something else.
    fn run_tool(&mut self, expr: &str, sys: &mut System) -> Option<Result<Value, String>> {
        let (name, args) = request::whole_call(expr)?;
        let p = self.programs.as_ref()?;
        let f = p.used(expr, &builtin).into_iter().find(|f| f.name == name)?;
        let mut values = Vec::new();
        for a in &args {
            let v = (|| {
                let a = data_text(a, sys, self.ans)?.unwrap_or_else(|| a.clone());
                let a = self.run_programs(&a, sys, self.ans)?.unwrap_or(a);
                eval(&a, &Ctx { vars: sys.vars, ..ctx(sys, self.ans) }).map_err(|e| alloc::format!("{name}: {e}"))
            })();
            match v {
                Ok(v) => values.push(v),
                Err(e) => return Some(Err(e)),
            }
        }
        let p = self.programs.as_mut()?;
        Some(p.call_value(&f, &values, sys, None))
    }

    fn evaluate(&mut self, expr: String, sys: &mut System) {
        // App commands, on a line of their own: `graph(x^2)` goes to Graph.
        if let Some((name, args)) = request::command(&expr) {
            let name = String::from(name);
            return self.app_command(expr, &name, &args, sys);
        }
        // A program's function alone on the line: any answer it has.
        if let Some(r) = self.run_tool(&expr, sys) {
            let tree = parse_display(&expr).ok();
            let (result, value) = match r {
                Ok(Value::Number(v)) => {
                    self.ans = v;
                    (Ok(sys.number(v)), Some(v))
                }
                Ok(Value::List(l)) => (Ok(request::show_rows(&[l], false)), None),
                Ok(Value::Matrix(m)) => (Ok(request::show_rows(&m, true)), None),
                Ok(Value::Text(t)) => (Ok(t.replace('\n', " ")), None),
                Ok(Value::Graph(eqs)) => return self.send(expr, Ok(Request::Graph(eqs))),
                Err(e) => (Err(e), None),
            };
            self.history.push(Record { expr, tree, result, value });
            return;
        }
        // Matrices and lists first (`det(M1)`, `L2(3)`): they become numbers, and never reach
        // the program lookup.
        let data = match data_text(&expr, sys, self.ans) {
            Ok(d) => d,
            Err(e) => {
                let tree = parse_display(&expr).ok();
                self.history.push(Record { expr, tree, result: Err(e), value: None });
                return;
            }
        };
        // Calls to program functions next: they become numbers.
        let ran = match self.run_programs(data.as_deref().unwrap_or(&expr), sys, self.ans) {
            Ok(r) => r,
            Err(e) => {
                let tree = parse_display(&expr).ok();
                self.history.push(Record { expr, tree, result: Err(e), value: None });
                return;
            }
        };
        let ran = ran.or(data);
        let src = ran.clone().unwrap_or_else(|| expr.clone());
        // Assignments, as on HP OS: A:=expr, or expr=>A (the Sto key).
        let (name, rhs) = match (src.split_once(":="), src.rsplit_once("=>")) {
            (Some((name, rhs)), _) => (Some(name.trim()), rhs),
            (None, Some((lhs, name))) => (Some(name.trim()), lhs),
            _ => (None, ""),
        };
        let target = name.and_then(prisme_math::var_index).map(|i| (i, String::from(rhs)));
        if name.is_some() && target.is_none() {
            // An assignment to something that is not a Home variable: say what is allowed.
            let msg = "Home variables are A to Z (not E, T, X, Y); the CAS takes any name";
            self.history.push(Record { expr, tree: None, result: Err(msg.into()), value: None });
            return;
        }
        if let Some((i, rhs)) = target {
            let r = parse(&rhs).and_then(|t| t.eval(&Ctx { vars: sys.vars, ..ctx(sys, self.ans) }));
            if let Ok(v) = r {
                sys.vars[i] = Some(v);
                self.ans = v;
            }
            let value = r.as_ref().ok().copied();
            let result = r.map(|v| sys.number(v)).map_err(|e| e.to_string());
            self.history.push(Record { expr, tree: None, result, value });
            return;
        }
        let parsed = parse(&src);
        let r =
            parsed.as_ref().map_err(Clone::clone).and_then(|t| t.eval(&Ctx { vars: sys.vars, ..ctx(sys, self.ans) }));
        let value = r.as_ref().ok().copied();
        if let Some(v) = value {
            self.ans = v;
        }
        let result = r.map(|v| sys.number(v)).map_err(|e| e.to_string());
        // Shown as typed: with the program calls, not their values.
        let tree = if ran.is_some() { parse_display(&expr).ok() } else { parsed.ok() };
        self.history.push(Record { expr, tree, result, value });
        if self.history.len() > 200 {
            self.history.remove(0);
        }
    }

    /// RPN: push what is typed. A number is pushed as is; anything else is evaluated as an
    /// expression (`pi`, `2sqrt(2)`). Returns false and shows the error when it doesn't parse.
    fn commit(&mut self, sys: &mut System) -> bool {
        let typed = String::from(self.input.text().trim());
        if typed.is_empty() {
            return true;
        }
        let level1 = self.rpn.level(1).unwrap_or(0.0);
        let data = match data_text(&typed, sys, level1) {
            Ok(d) => d.unwrap_or_else(|| typed.clone()),
            Err(e) => {
                self.message = Some(e);
                return false;
            }
        };
        let src = match self.run_programs(&data, sys, level1) {
            Ok(r) => r.unwrap_or(data),
            Err(e) => {
                self.message = Some(e);
                return false;
            }
        };
        match eval(&src, &Ctx { vars: sys.vars, ..ctx(sys, level1) }) {
            Ok(v) => {
                // Keep what was typed: an expression stays visible on its level.
                self.rpn.push_expr(v, &typed);
                self.input.clear();
                true
            }
            Err(e) => {
                self.message = Some(e.to_string());
                false
            }
        }
    }

    fn rpn_apply(&mut self, op: Op, sys: &mut System) {
        if !self.commit(sys) {
            return;
        }
        if let Err(e) = self.rpn.apply(op, &ctx(sys, 0.0)) {
            self.message = Some(e.to_string());
        }
    }

    fn open_timeline(&mut self) {
        self.timeline = Some(self.rpn.timeline().len() - 1);
    }

    fn handle_timeline(&mut self, key: Key, sel: usize) -> AppAction {
        let last = self.rpn.timeline().len() - 1;
        match key {
            Key::Up => self.timeline = Some(sel.saturating_sub(1)),
            Key::Down => self.timeline = Some((sel + 1).min(last)),
            Key::Enter => {
                self.rpn.revert(sel);
                self.timeline = None;
            }
            Key::Esc => self.timeline = None,
            _ => return AppAction::None,
        }
        AppAction::Redraw
    }

    fn handle_rpn(&mut self, key: Key, sys: &mut System) -> AppAction {
        if let Some(sel) = self.timeline {
            return self.handle_timeline(key, sel);
        }
        let letters = self.input.alpha != Alpha::Off;
        // Inside brackets the line is typed normally: (3+4)*2 Enter pushes the whole expression.
        let text = self.input.text();
        let depth = text[..self.input.cursor().min(text.len())]
            .chars()
            .fold(0i32, |d, c| d + (c == '(') as i32 - (c == ')') as i32);
        if !letters && depth > 0 && key != Key::Enter && key != Key::Esc {
            return match self.input.key(key) {
                Input::Changed => AppAction::Redraw,
                _ => AppAction::None,
            };
        }
        if !letters {
            if let Some(op) = rpn_op(key, self.input.shift) {
                self.input.shift = false;
                self.rpn_apply(op, sys);
                return AppAction::Redraw;
            }
            match key {
                Key::Neg if self.input.text().is_empty() => {
                    self.rpn_apply(Op::Func("neg"), sys);
                    return AppAction::Redraw;
                }
                Key::Neg => {
                    // Change the sign of the number being typed.
                    let t = self.input.text();
                    let flipped = t.strip_prefix('-').map(String::from).unwrap_or_else(|| alloc::format!("-{t}"));
                    self.input.set(&flipped);
                    return AppAction::Redraw;
                }
                Key::Enter if self.input.text().is_empty() => {
                    self.rpn_apply(Op::Dup, sys);
                    return AppAction::Redraw;
                }
                Key::Backspace if self.input.text().is_empty() && !self.input.shift => {
                    self.rpn_apply(Op::Drop, sys);
                    return AppAction::Redraw;
                }
                // Esc ends a selection first.
                Key::Esc if self.input.selecting() => {}
                Key::Esc if self.input.text().is_empty() => return AppAction::Exit,
                Key::Esc => {
                    self.input.clear();
                    return AppAction::Redraw;
                }
                _ => {}
            }
        }
        match self.input.key(key) {
            Input::Submit(line) => {
                self.input.set(&line);
                self.commit(sys);
                AppAction::Redraw
            }
            Input::Changed => AppAction::Redraw,
            Input::Unhandled(_) => AppAction::None,
        }
    }

    /// Where the history ends, just above the entry line (it grows up in Textbook entry).
    pub fn history_bottom(&self, sys: &System) -> i32 {
        if sys.entry == Entry::Textbook {
            let (_, up, _) = self.math.metrics();
            self.math_base() - up - 6
        } else {
            INPUT_Y - 4
        }
    }

    /// Scroll the history back by `want` pixels, as far as it goes (its oldest entry at the
    /// top). Adds up only the entries needed, not the whole history.
    fn scroll_to(&mut self, want: i32, sys: &System) {
        let room = self.history_bottom(sys) - CONTENT.top_left.y;
        let want = want.max(0);
        let mut total = 0;
        for r in self.history.iter().rev() {
            total += record_h(r, sys.textbook).0;
            if total >= want + room {
                self.scroll = want;
                return;
            }
        }
        self.scroll = want.min(total - room).max(0);
    }

    /// Scroll just enough for entry `i` to be on screen.
    fn reveal(&mut self, i: usize, sys: &System) {
        let room = self.history_bottom(sys) - CONTENT.top_left.y;
        let below: i32 = self.history[i + 1..].iter().map(|r| record_h(r, sys.textbook).0).sum();
        let h = record_h(&self.history[i], sys.textbook).0;
        self.scroll = self.scroll.max(below + h - room).min(below).max(0);
    }

    /// The history entry under (x, y): (index, on its result). An error cannot be copied, so
    /// a tap on one chooses the input.
    fn hit(&self, y: i32, sys: &System) -> Option<(usize, bool)> {
        let bottom = self.history_bottom(sys);
        if y < CONTENT.top_left.y || y >= bottom {
            return None;
        }
        let mut top = bottom + self.scroll;
        for (idx, r) in self.history.iter().enumerate().rev() {
            let (h, expr_h) = record_h(r, sys.textbook);
            top -= h;
            if y >= top {
                return Some((idx, y >= top + expr_h && r.value.is_some()));
            }
        }
        None
    }

    /// Shift+Backspace (HP's Clear, in two steps): a line with something typed is emptied;
    /// an empty line, or a chosen history entry, clears the history.
    fn clear_step(&mut self, textbook: bool) {
        if self.browse.is_none() && !self.line_is_empty(textbook) {
            self.set_line(textbook, "");
        } else {
            self.clear_history();
        }
    }

    fn clear_history(&mut self) {
        self.history.clear();
        self.browse = None;
        self.scroll = 0;
    }

    /// Backspace on a chosen entry: that entry (its input and result) goes. The next older one
    /// is chosen, or the newer one when it was the oldest; with none left, the entry line has
    /// the keys again. Ans keeps the last answer computed, as when the history is cleared.
    fn delete_entry(&mut self, i: usize, result: bool, sys: &System) {
        self.history.remove(i);
        if self.history.is_empty() {
            self.browse = None;
            self.scroll = 0;
            return;
        }
        let next = i.saturating_sub(1).min(self.history.len() - 1);
        self.browse = Some((next, result && self.history[next].value.is_some()));
        self.scroll_to(self.scroll, sys);
        self.reveal(next, sys);
    }

    fn line_is_empty(&self, textbook: bool) -> bool {
        if textbook {
            self.math.is_empty()
        } else {
            self.input.text().is_empty()
        }
    }

    fn set_line(&mut self, textbook: bool, s: &str) {
        if textbook {
            self.math.set_linear(s);
        } else {
            self.input.set(s);
        }
    }

    fn handle_algebraic(&mut self, key: Key, sys: &mut System, textbook: bool) -> AppAction {
        // In textbook mode ↑↓ first move between numerator and denominator; only when the
        // editor does not use them do they browse the history.
        if textbook && matches!(key, Key::Up | Key::Down) {
            if let Input::Changed = self.math.key(key) {
                return AppAction::Redraw;
            }
        }
        // Shift+Backspace: empty the line, or clear the history (see `clear_step`).
        let shifted = if textbook { self.math.shift } else { self.input.shift };
        if key == Key::Backspace && shifted {
            self.math.shift = false;
            self.input.shift = false;
            self.clear_step(textbook);
            return AppAction::Redraw;
        }
        // Browsing the history (as on HP OS): Up/Down go through it, Left/Right pick the input
        // or the result, Enter puts it in the entry line at the cursor, Esc (or any other key)
        // leaves. A tap chooses an entry too.
        if let Some((i, result)) = self.browse {
            match key {
                Key::Up => {
                    self.browse = Some((i.saturating_sub(1), result));
                    self.reveal(i.saturating_sub(1), sys);
                }
                Key::Down if i + 1 < self.history.len() => {
                    self.browse = Some((i + 1, result));
                    self.reveal(i + 1, sys);
                }
                Key::Down => {
                    self.browse = None;
                    self.scroll = 0;
                }
                Key::Left => self.browse = Some((i, false)),
                Key::Right if self.history[i].value.is_some() => self.browse = Some((i, true)),
                Key::Right => {}
                // Shift stays with the entry chosen (for Shift+Backspace).
                Key::Shift => {
                    let _ = if textbook { self.math.key(key) } else { self.input.key(key) };
                }
                Key::Enter => {
                    self.browse = None;
                    let r = &self.history[i];
                    let copy = match (result, r.value) {
                        (true, Some(v)) => prisme_math::format(v),
                        (true, None) => return AppAction::Redraw, // an error: nothing to copy
                        (false, _) => r.expr.clone(),
                    };
                    // At the cursor, in 2D in Textbook entry; the cursor goes after it.
                    if textbook {
                        self.math.insert_linear(&copy);
                    } else {
                        let at = self.input.cursor();
                        self.input.type_text(&copy);
                        self.input.set_cursor(at + copy.len());
                    }
                }
                Key::Backspace => self.delete_entry(i, result, sys),
                Key::Esc => self.browse = None,
                _ => {
                    // Typing goes on in the entry line.
                    self.browse = None;
                    return self.handle_algebraic(key, sys, textbook);
                }
            }
            return AppAction::Redraw;
        }
        // Shift+↑↓ (and ↑↓ while selecting) select on the line rather than browse.
        let selects = !textbook && (self.input.shift || self.input.selecting());
        match key {
            Key::Up if !self.history.is_empty() && !selects => {
                let last = self.history.len() - 1;
                self.browse = Some((last, self.history[last].value.is_some()));
                self.reveal(last, sys);
                return AppAction::Redraw;
            }
            Key::Up | Key::Down if !selects => return AppAction::None,
            // Typing shows the newest entries again.
            Key::Shift | Key::Alpha => {}
            _ => self.scroll = 0,
        }
        let selecting = if textbook { self.math.selecting() } else { self.input.selecting() };
        match key {
            Key::Esc if selecting => {} // ends the selection
            Key::Esc if self.line_is_empty(textbook) => return AppAction::Exit,
            Key::Esc => {
                self.set_line(textbook, "");
                return AppAction::Redraw;
            }
            _ => {}
        }
        let r = if textbook { self.math.key(key) } else { self.input.key(key) };
        match r {
            Input::Submit(line) => {
                let expr = if line.trim().is_empty() {
                    match self.history.last() {
                        Some(r) => r.expr.clone(),
                        None => return AppAction::None,
                    }
                } else {
                    line
                };
                self.evaluate(expr, sys);
                AppAction::Redraw
            }
            Input::Changed => AppAction::Redraw,
            Input::Unhandled(_) => AppAction::None,
        }
    }

    fn draw_algebraic(&self, fb: &mut Framebuffer, sys: &System, textbook: bool, bottom: i32) {
        let t = sys.theme;
        let expr_st = MonoTextStyle::new(BODY, t.ink);
        let res_st = MonoTextStyle::new(BODY, t.ink);
        let err_st = MonoTextStyle::new(LABEL, t.accent);
        let hair = PrimitiveStyle::with_stroke(t.hair, 1);
        // Newest entry just above the input, older ones upwards; scrolled back by `scroll`.
        // An entry cut at the top goes under the top bar (drawn after).
        let mut y = bottom + self.scroll;
        for (idx, r) in self.history.iter().enumerate().rev() {
            // Expression: 2D in textbook mode (when it parsed), one line otherwise.
            let tb = r.tree.as_ref().filter(|_| textbook).map(layout);
            let expr_h = tb.as_ref().map_or(LINE, |l| l.height() + 2);
            let h = expr_h + LINE + 3;
            y -= h;
            if y >= bottom {
                continue; // scrolled off below the line
            }
            if y + h <= CONTENT.top_left.y {
                break;
            }
            let chosen = self.browse.filter(|(i, _)| *i == idx).map(|(_, res)| res);
            // The chosen part on a highlight, as HP OS shows the history selection.
            let mark = |fb: &mut Framebuffer, x: i32, top: i32, w: i32, h: i32| {
                fill_rect(fb, Rectangle::new(Point::new(x - 2, top), Size::new((w + 4) as u32, h as u32)), t.sel);
            };
            let expr_ink = if chosen == Some(false) { t.sel_ink } else { t.ink };
            if chosen == Some(false) {
                let w = tb.as_ref().map_or_else(|| text_width(&r.expr, expr_st), |l| l.w);
                mark(fb, 6, y, w, expr_h);
            }
            match &tb {
                Some(l) => l.draw(fb, 6, y + 1 + l.up, expr_ink),
                None => {
                    text(fb, &r.expr, Point::new(6, y + 1), MonoTextStyle::new(BODY, expr_ink));
                }
            }
            let ry = y + expr_h;
            match &r.result {
                Ok(v) => {
                    // In the current Number Format, so changing it updates the history.
                    let v = r.value.map(|x| sys.number(x)).unwrap_or_else(|| v.clone());
                    let w = text_width(&v, res_st);
                    let ink = if chosen == Some(true) {
                        mark(fb, WIDTH_I - 6 - w, ry, w, LINE + 1);
                        t.sel_ink
                    } else {
                        t.ink
                    };
                    text(fb, &v, Point::new(WIDTH_I - 6 - w, ry + 1), MonoTextStyle::new(BODY, ink));
                }
                Err(e) => {
                    text(fb, e, Point::new(WIDTH_I - 6 - text_width(e, err_st), ry + 1), err_st);
                }
            }
            let sep = ry + LINE + 2;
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
    }

    fn draw_timeline(&self, fb: &mut Framebuffer, sys: &System, sel: usize) {
        let t = sys.theme;
        let row = LINE + 2;
        let top = CONTENT.top_left.y + 2;
        let bottom = CONTENT.top_left.y + CONTENT.size.height as i32;
        let rows = ((bottom - top) / row) as usize;
        let states = self.rpn.timeline();
        // Keep the selection visible, newest at the bottom.
        let first = (sel + 1).saturating_sub(rows).min(states.len().saturating_sub(rows));
        for (k, st) in states.iter().enumerate().skip(first).take(rows) {
            let y = top + (k - first) as i32 * row;
            let on = k == sel;
            let (ink, muted) = if on { (t.sel_ink, t.sel_ink) } else { (t.ink, t.muted) };
            if on {
                let _ = Rectangle::new(Point::new(0, y - 1), Size::new(WIDTH_I as u32, row as u32))
                    .into_styled(PrimitiveStyle::with_fill(t.sel))
                    .draw(fb);
            }
            text(fb, &alloc::format!("{}", k + 1), Point::new(6, y + 1), MonoTextStyle::new(LABEL, muted));
            text(fb, &st.label, Point::new(34, y), MonoTextStyle::new(BODY, ink));
            // The top of the stack after this step, level 1 rightmost.
            let tail: Vec<String> = st.stack.iter().rev().take(3).rev().map(|v| sys.number(*v)).collect();
            let summary = if st.stack.is_empty() { "empty".into() } else { tail.join("  ") };
            let st_style = MonoTextStyle::new(BODY, ink);
            text(fb, &summary, Point::new(WIDTH_I - 6 - text_width(&summary, st_style), y), st_style);
        }
    }

    fn draw_rpn(&self, fb: &mut Framebuffer, sys: &System) {
        let t = sys.theme;
        let val = MonoTextStyle::new(BODY, t.ink);
        let lvl = MonoTextStyle::new(BODY, t.muted);
        let hair = PrimitiveStyle::with_stroke(t.hair, 1);
        let mut y = INPUT_Y - 4;
        if let Some(m) = &self.message {
            y -= LINE;
            text(fb, m, Point::new(6, y + 2), MonoTextStyle::new(LABEL, t.accent));
        }
        // Each level: its expression in textbook form on the left (when it is more than the
        // number itself), its value on the right. At least four levels, as many as fit.
        let exprs = self.rpn.exprs();
        let mut row_bottom = y;
        let mut n = 1;
        loop {
            let v = self.rpn.level(n);
            if v.is_none() && n > 4 {
                break;
            }
            let s = v.map(|v| sys.number(v));
            let lay = v.and_then(|_| {
                let e = &exprs[exprs.len() - n];
                (Some(e) != s.as_ref()).then(|| parse(e).ok().map(|t| layout(&t))).flatten()
            });
            let h = lay.as_ref().map_or(LINE, |l| (l.height() + 2).max(LINE));
            let row_y = row_bottom - h - 2;
            if row_y < CONTENT.top_left.y {
                break;
            }
            text(fb, &alloc::format!("{n}:"), Point::new(6, row_y + (h - LINE) / 2 + 1), lvl);
            if let Some(l) = &lay {
                l.draw(fb, 22, row_y + 1 + l.up, t.muted);
            }
            if let Some(s) = &s {
                text(fb, s, Point::new(WIDTH_I - 6 - text_width(s, val), row_y + h - LINE + 1), val);
            }
            let _ = Line::new(Point::new(6, row_bottom - 1), Point::new(WIDTH_I - 6, row_bottom - 1))
                .into_styled(hair)
                .draw(fb);
            row_bottom = row_y;
            n += 1;
        }
    }
}

impl Calc {
    fn update_completion(&mut self) {
        let w = if self.math_active { self.math.word() } else { self.input.word().into() };
        let call = if self.math_active {
            self.math.call_context()
        } else {
            prisme_ui::complete::call_context(self.input.before_cursor())
        };
        // The programs' functions: read again when a name starts or the cursor enters an unknown
        // call, not at every key; none while exam mode blocks Python.
        if let Some(p) = &self.programs {
            if blocked(&self.last_sys) {
                self.complete.set_extra(Vec::new());
            } else if self.complete.wants_extra(&w, call.as_ref().map(|c| c.0.as_str())) {
                self.complete.set_extra(p.completions(&self.last_sys, &builtin));
            }
        }
        self.complete.update(&w, false);
        self.complete.set_call(call, false);
    }

    /// Baseline of the 2D entry: it sits on the bottom edge and grows upwards.
    fn math_base(&self) -> i32 {
        let (_, _, down) = self.math.metrics();
        let ch = prisme_ui::font::CH;
        (INPUT_Y + ch - 3).min(INPUT_Y + ch - down)
    }

    /// Top of the entry line (the completion list sits just above it).
    fn entry_top(&self, sys: &System) -> i32 {
        if sys.entry == Entry::Textbook {
            let (_, up, _) = self.math.metrics();
            self.math_base() - up - 2
        } else {
            INPUT_Y - 2
        }
    }

    /// A tap on the entry line puts the cursor where it lands. False when the tap is elsewhere.
    fn tap_entry(&mut self, x: i32, y: i32, sys: &System) -> bool {
        let bottom = CONTENT.top_left.y + CONTENT.size.height as i32;
        if self.timeline.is_some() || y < self.entry_top(sys) || y >= bottom {
            return false;
        }
        match sys.entry {
            Entry::Textbook => self.math.tap(6, self.math_base(), x, y),
            Entry::Rpn => tap_line(&mut self.input, "RPN", x),
            Entry::RpnPlus => tap_line(&mut self.input, "RPN+", x),
            Entry::Algebraic => tap_line(&mut self.input, "", x),
        }
        true
    }

    fn handle_entry(&mut self, ev: Event, sys: &mut System) -> AppAction {
        let Event::Key { key, pressed: true } = ev else { return AppAction::None };
        self.message = None;
        self.rpn.zero_fill = sys.entry == Entry::RpnPlus;
        if !sys.entry.is_rpn() {
            self.timeline = None;
        }
        match sys.entry {
            Entry::Rpn | Entry::RpnPlus => self.handle_rpn(key, sys),
            Entry::Textbook => self.handle_algebraic(key, sys, true),
            Entry::Algebraic => self.handle_algebraic(key, sys, false),
        }
    }
}

impl App for Calc {
    fn name(&self) -> &str {
        "Calc"
    }

    fn title(&self, _: &System) -> String {
        "Home".into()
    }

    fn clear(&mut self, sys: &mut System) -> bool {
        match sys.entry {
            Entry::Rpn | Entry::RpnPlus => self.rpn_apply(Op::Clear, sys),
            _ => {
                self.clear_history();
                self.input.clear();
                self.math.clear();
            }
        }
        true
    }

    fn clip(&mut self, op: prisme_ui::clipboard::Clip, sys: &mut System) -> bool {
        use prisme_ui::clipboard::Clip;
        if self.vars_menu.is_some() || self.timeline.is_some() {
            return false;
        }
        if sys.entry.is_rpn() {
            return self.input.clip(op, sys);
        }
        // A history entry chosen: cut and copy take it (the history stays as it is).
        if let (Some((i, result)), false) = (self.browse, op == Clip::Paste) {
            let r = &self.history[i];
            let text = match (result, r.value) {
                (true, Some(v)) => prisme_math::format(v),
                (true, None) => return false, // an error: nothing to copy
                (false, _) => r.expr.clone(),
            };
            sys.clipboard = text;
            return true;
        }
        let done = if sys.entry == Entry::Textbook { self.math.clip(op, sys) } else { self.input.clip(op, sys) };
        if done && op == Clip::Paste {
            self.browse = None;
            self.scroll = 0;
        }
        self.update_completion();
        done
    }

    fn alpha(&self) -> Alpha {
        if self.math_active {
            self.math.alpha
        } else {
            self.input.alpha
        }
    }

    fn shift(&self) -> Option<bool> {
        Some(if self.math_active { self.math.shift } else { self.input.shift })
    }

    fn softkeys(&self, sys: &System) -> [&str; 6] {
        match sys.entry {
            Entry::Rpn => ["SWAP", "DROP", "DUP", "ROT", "UNDO", "CLEAR"],
            Entry::RpnPlus if self.timeline.is_some() => ["", "", "", "", "close", "go back"],
            Entry::RpnPlus => ["SWAP", "DROP", "DUP", "ROT", "HIST", "CLEAR"],
            Entry::Textbook | Entry::Algebraic => ["ans", "clear", "Sto>", "", sys.angle.short(), sys.entry.short()],
        }
    }

    fn handle(&mut self, ev: Event, sys: &mut System) -> AppAction {
        self.math_active = sys.entry == Entry::Textbook;
        self.last_sys = sys.clone();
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
                    self.insert(&t);
                    AppAction::Redraw
                }
            };
        }
        // Vars (without Alpha, which types A): the variables set so far.
        let plain =
            if self.math_active { self.math.alpha == Alpha::Off && !self.math.shift } else { self.input.plain() };
        if matches!(ev, Event::Key { key: Key::Vars, pressed: true }) && plain && self.timeline.is_none() {
            let mut items: Vec<(String, String)> =
                sys.vars_set().into_iter().map(|(n, v)| (alloc::format!("{n} = {}", sys.number(v)), n)).collect();
            items.extend(sys.data_set()); // the matrices and lists that hold something
            self.vars_menu = Some(Picker::new("Home variables", items, "None yet: A:=5, or 5 Sto> A"));
            return AppAction::Redraw;
        }
        // The history (Textbook and Algebraic): a drag scrolls it; a tap goes on below.
        if let (Event::Touch { x, y, phase }, false) = (ev, sys.entry.is_rpn()) {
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
        if !sys.entry.is_rpn() {
            // Function names offered as they are typed.
            let done = match ev {
                Event::Key { key, pressed: true } => self.complete.key(key),
                Event::Touch { x, y, phase: TouchPhase::Up } => {
                    self.complete.tap(x as i32, y as i32, self.entry_top(sys))
                }
                _ => Completed::NotMine,
            };
            match done {
                Completed::Redraw => return AppAction::Redraw,
                Completed::Insert(t) => {
                    if self.math_active {
                        self.math.type_text(&t);
                    } else {
                        self.input.type_text(&t);
                    }
                    self.update_completion();
                    return AppAction::Redraw;
                }
                Completed::NotMine => {}
            }
        }
        // A tap on the entry line puts the cursor there (and leaves the history); a tap on the
        // history chooses that entry, for Enter to put it on the line.
        if let Event::Touch { x, y, phase: TouchPhase::Up } = ev {
            if self.tap_entry(x as i32, y as i32, sys) {
                self.browse = None;
                self.update_completion();
                return AppAction::Redraw;
            }
            if !sys.entry.is_rpn() {
                let (was, scroll) = (self.browse, self.scroll);
                self.browse = self.hit(y as i32, sys);
                // An entry cut at an edge comes fully into view.
                if let Some((i, _)) = self.browse {
                    self.reveal(i, sys);
                }
                return if (self.browse, self.scroll) == (was, scroll) { AppAction::None } else { AppAction::Redraw };
            }
        }
        let a = self.handle_entry(ev, sys);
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
        last.result = r.map(|said| alloc::format!("\u{2192} {app}: {said}"));
    }

    fn softkey(&mut self, index: usize, sys: &mut System) -> AppAction {
        self.message = None;
        self.rpn.zero_fill = sys.entry == Entry::RpnPlus;
        match sys.entry {
            Entry::RpnPlus if self.timeline.is_some() => match index {
                4 => self.timeline = None,
                5 => {
                    if let Some(sel) = self.timeline.take() {
                        self.rpn.revert(sel);
                    }
                }
                _ => return AppAction::None,
            },
            Entry::RpnPlus if index == 4 => self.open_timeline(),
            Entry::Rpn | Entry::RpnPlus => {
                if index == 4 {
                    if !self.rpn.undo() {
                        self.message = Some("nothing to undo".into());
                    }
                } else {
                    let op = [Op::Swap, Op::Drop, Op::Dup, Op::Rot, Op::Clear, Op::Clear][index];
                    self.rpn_apply(op, sys);
                }
            }
            Entry::Textbook | Entry::Algebraic => match index {
                0 if sys.entry == Entry::Textbook => self.math.type_text("ans"),
                0 => {
                    self.input.set(&alloc::format!("{}ans", self.input.text()));
                }
                1 => {
                    self.clear_history();
                    self.input.clear();
                    self.math.clear();
                }
                // Sto: store what is typed into a variable (type its letter, then Enter).
                2 if sys.entry == Entry::Textbook => self.math.type_text("=>"),
                2 => self.input.type_text("=>"),
                4 => sys.angle = sys.angle.toggled(),
                5 => sys.entry = sys.entry.toggled(),
                _ => return AppAction::None,
            },
        }
        AppAction::Redraw
    }

    fn insert(&mut self, text: &str) -> Option<AppAction> {
        if self.timeline.is_some() {
            return None;
        }
        // RPN: a function from the Toolbox works on level 1 and a constant is pushed, as the
        // keys do; typing "sin()" on an RPN line would mean nothing.
        if self.last_sys.entry.is_rpn() {
            let mut sys = self.last_sys.clone();
            if let Some(f) = prisme_math::FUNCTIONS.iter().find(|f| text == alloc::format!("{f}()")) {
                self.rpn_apply(Op::Func(f), &mut sys);
                return Some(AppAction::Redraw);
            }
            if !text.ends_with("()") {
                self.input.type_text(text);
                self.commit(&mut sys); // pushes pi, e...
                return Some(AppAction::Redraw);
            }
        }
        // Textbook mode types in 2D; the others on one line.
        if self.math_active {
            self.math.type_text(text);
        } else {
            self.input.type_text(text);
        }
        self.update_completion();
        Some(AppAction::Redraw)
    }

    fn toolbox(&mut self, sys: &System) -> Option<prisme_ui::toolbox::Toolbox> {
        let Some(p) = self.programs.as_ref() else { return Some(prisme_ui::toolbox::Toolbox::calc()) };
        let fns = if blocked(sys) { Vec::new() } else { p.functions() };
        // Read for the tab: autocompletion gets the same list.
        self.complete.set_extra(fns.iter().filter(|f| !builtin(&f.name)).map(Function::completion).collect());
        let lines = fns.iter().map(Function::toolbox_line).collect();
        Some(prisme_ui::toolbox::Toolbox::calc().with_tab("Program", lines))
    }

    fn draw(&self, fb: &mut Framebuffer, sys: &System) {
        self.draw_main(fb, sys);
        if let Some(m) = &self.vars_menu {
            m.draw(fb, sys);
        }
    }
}

impl Calc {
    fn draw_main(&self, fb: &mut Framebuffer, sys: &System) {
        let _ = fb.clear(sys.theme.paper);
        match sys.entry {
            Entry::RpnPlus if self.timeline.is_some() => {
                self.draw_timeline(fb, sys, self.timeline.unwrap_or(0));
                return;
            }
            Entry::Rpn | Entry::RpnPlus => self.draw_rpn(fb, sys),
            Entry::Textbook => {
                // The 2D line sits on the bottom edge and grows upwards; history goes above it.
                let base = self.math_base();
                self.draw_algebraic(fb, sys, sys.textbook, self.history_bottom(sys));
                self.math.draw(fb, 6, base, sys);
                let mode = self.math.mode();
                if !mode.is_empty() {
                    let st = MonoTextStyle::new(LABEL, sys.theme.muted);
                    text(fb, mode, Point::new(WIDTH_I - 6 - text_width(mode, st), INPUT_Y + 1), st);
                }
                self.complete.draw(fb, self.entry_top(sys), sys);
                return;
            }
            Entry::Algebraic => self.draw_algebraic(fb, sys, sys.textbook, self.history_bottom(sys)),
        }
        let prefix = match sys.entry {
            Entry::Rpn => "RPN",
            Entry::RpnPlus => "RPN+",
            _ => "",
        };
        draw_line(fb, &self.input, prefix, INPUT_Y, sys);
        if sys.entry == Entry::Algebraic {
            self.complete.draw(fb, self.entry_top(sys), sys);
        }
    }
}
