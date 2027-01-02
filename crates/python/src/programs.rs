//! Programs callable by name from Calc and the CAS, as on HP OS: a function defined at the top
//! level of a program in `/home/user/programs` (`def area(r): return pi*r**2` in `area.py`) is
//! used like a built-in one, `area(2)`.
//!
//! The apps evaluate the arguments to numbers, [`Programs::call`] runs the program in a fresh
//! interpreter session (its top-level code too, except what is under
//! `if __name__ == "__main__":`), then the call, and the result must be a number. Each call
//! reads the program again, so an edit in the Program app counts at once; the list of functions
//! is read only when an expression calls a name the app does not know ([`called`]).

use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use prisme_cas::Cas;
use prisme_fs::SharedFs;
use prisme_ui::complete::Extra;
use prisme_ui::toolbox::Line;
use prisme_ui::System;

use crate::{Python, Services};

/// Where the Program app keeps programs.
pub const PROGRAMS: &str = "/home/user/programs";

/// Why a call is refused while the Python app is blocked.
pub const EXAM: &str = "programs are not available in exam mode";

/// Exam mode blocks Python, and programs with it: calling them would get round the lock.
pub fn blocked(sys: &System) -> bool {
    sys.exam && sys.exam_cfg.blocks("Python")
}

/// A function a program defines.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Function {
    pub name: String,
    /// As written: "r, h=1".
    pub params: String,
    /// The program's file, "area.py".
    pub file: String,
    /// The first line of its docstring ("Area of a disc."), "" without one.
    pub doc: String,
}

impl Function {
    /// Where it comes from, with its docstring's first line: "from geo.py", or "Area of a
    /// disc. (geo.py)".
    pub fn about(&self) -> String {
        if self.doc.is_empty() {
            format!("from {}", self.file)
        } else {
            format!("{} ({})", self.doc, self.file)
        }
    }

    /// For autocompletion: `area(r)`, "from geo.py".
    pub fn completion(&self) -> Extra {
        Extra { name: self.name.clone(), args: self.params.clone(), about: self.about() }
    }

    /// Its line in the Toolbox's "Program" tab, which types `name()`.
    pub fn toolbox_line(&self) -> Line {
        let label = format!("{}({})", self.name, self.params);
        Line::item(&label, &format!("{}()", self.name), format!("{label}  {}", self.about()))
    }
}

/// The functions a program exports: `def name(...)` at the start of a line, marked `@export`
/// (or `@prisme.export`) just above it, as HP's EXPORT. The others stay private to the program.
/// A docstring's first line, on the line after the `def`, comes with it.
pub fn defs(file: &str, source: &str) -> Vec<Function> {
    let mut exported = false;
    let lines: Vec<&str> = source.lines().collect();
    lines
        .iter()
        .enumerate()
        .filter_map(|(i, l)| {
            let t = l.trim();
            if t.starts_with('@') {
                // Decorators stack: @export may be anywhere among them.
                exported |= matches!(t, "@export" | "@prisme.export");
                return None;
            }
            if t.is_empty() || t.starts_with('#') {
                return None; // blank lines and comments may sit between
            }
            let marked = core::mem::replace(&mut exported, false);
            let rest = l.strip_prefix("def ")?.trim_start();
            if !marked {
                return None;
            }
            let name_end = rest.find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))?;
            let name = &rest[..name_end];
            let params = rest[name_end..].trim_start().strip_prefix('(')?;
            let params = &params[..params.rfind(')')?];
            (!name.is_empty() && !name.starts_with('_') && !name.as_bytes()[0].is_ascii_digit()).then(|| Function {
                name: name.into(),
                params: params.trim().into(),
                file: file.into(),
                doc: lines.get(i + 1).map_or_else(String::new, |d| docstring(d)),
            })
        })
        .collect()
}

/// The first line of a docstring that starts on `line`: `"""Area of a disc."""` gives
/// "Area of a disc."; anything else "".
fn docstring(line: &str) -> String {
    let t = line.trim();
    let Some(q) = ["\"\"\"", "'''", "\"", "'"].into_iter().find(|q| t.starts_with(q)) else {
        return String::new();
    };
    let body = &t[q.len()..];
    let body = body.find(q).map_or(body, |end| &body[..end]);
    let body = body.trim();
    // Long enough for the help line; the rest is cut.
    match body.char_indices().nth(60) {
        Some((i, _)) => format!("{}...", &body[..i]),
        None => body.into(),
    }
}

/// The names written as calls in `expr` (`name(`), in order, with repeats.
pub fn called(expr: &str) -> Vec<&str> {
    let mut out = Vec::new();
    scan(expr, |name, open| {
        if open.is_some() {
            out.push(name);
        }
    });
    out
}

/// Walk the names of `expr`: each with the index of the `(` that follows it, if one does.
/// Digits before a name are not part of it (`2area(3)` is 2 times `area(3)`).
fn scan<'a>(expr: &'a str, mut f: impl FnMut(&'a str, Option<usize>)) {
    let b = expr.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i].is_ascii_digit() {
            while i < b.len() && (b[i].is_ascii_digit() || b[i] == b'.') {
                i += 1;
            }
        } else if b[i].is_ascii_alphabetic() || b[i] == b'_' {
            let start = i;
            while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_') {
                i += 1;
            }
            let mut j = i;
            while j < b.len() && b[j] == b' ' {
                j += 1;
            }
            f(&expr[start..i], (j < b.len() && b[j] == b'(').then_some(j));
        } else {
            i += 1;
        }
    }
}

/// The `)` closing the bracket opened at `open`.
fn closing(expr: &str, open: usize) -> Option<usize> {
    let mut depth = 0;
    for (i, c) in expr[open..].char_indices() {
        match c {
            '(' | '[' => depth += 1,
            ')' | ']' => {
                depth -= 1;
                if depth == 0 {
                    return Some(open + i);
                }
            }
            _ => {}
        }
    }
    None
}

/// The arguments of a call, split at the commas outside brackets; none for `f()`.
fn arguments(inner: &str) -> Vec<&str> {
    if inner.trim().is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    let (mut depth, mut from) = (0, 0);
    for (i, c) in inner.char_indices() {
        match c {
            '(' | '[' => depth += 1,
            ')' | ']' => depth -= 1,
            ',' if depth == 0 => {
                out.push(inner[from..i].trim());
                from = i + 1;
            }
            _ => {}
        }
    }
    out.push(inner[from..].trim());
    out
}

/// Gives the value of a call: (function name, its arguments as written) to the text put in
/// its place.
pub type Caller<'a> = dyn FnMut(&str, &[&str]) -> Result<String, String> + 'a;

/// `expr` with each call to a name `known` accepts replaced by `(value)`, what `call` gives for
/// it, innermost calls first (`area(area(1))`). `None`: no such call in `expr`.
pub fn expand(expr: &str, known: &dyn Fn(&str) -> bool, call: &mut Caller<'_>) -> Result<Option<String>, String> {
    let mut calls = Vec::new();
    scan(expr, |name, open| {
        if let Some(open) = open.filter(|_| known(name)) {
            calls.push((name, open));
        }
    });
    let mut out = String::new();
    let mut done = 0;
    for (name, open) in calls {
        let start = expr[..open].trim_end().len() - name.len();
        if start < done {
            continue; // inside a call already replaced
        }
        let close = closing(expr, open).ok_or_else(|| format!("{name}(: missing )"))?;
        let inner = &expr[open + 1..close];
        let inner = expand(inner, known, call)?.unwrap_or_else(|| inner.into());
        let value = call(name, &arguments(&inner))?;
        out.push_str(&expr[done..start]);
        out.push('(');
        out.push_str(&value);
        out.push(')');
        done = close + 1;
    }
    if done == 0 {
        return Ok(None);
    }
    out.push_str(&expr[done..]);
    Ok(Some(out))
}

/// A number as Python reads it: integers without a point, so `range(n)` works.
fn python_number(v: f64) -> String {
    if v > -1e15 && v < 1e15 && (v as i64) as f64 == v {
        format!("{}", v as i64)
    } else {
        format!("{v:?}")
    }
}

/// A Python module name for a file ("area.py" is `area`).
fn module_name(file: &str) -> String {
    let stem = file.strip_suffix(".py").unwrap_or(file);
    let ok = !stem.is_empty()
        && !stem.as_bytes()[0].is_ascii_digit()
        && stem.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_');
    if ok { stem } else { "program" }.into()
}

/// What a program's function gave back, as `_prisme_answer` (driver.py) writes it after
/// [`RESULT`]: a number as `repr` writes it; else a letter, then the rest.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Number(f64),
    /// A list (or tuple) of numbers.
    List(Vec<f64>),
    /// A list of lists of numbers, as many in each.
    Matrix(Vec<Vec<f64>>),
    Text(String),
    /// `prisme.graph("x^2", ...)`: equations for the Graph app.
    Graph(Vec<String>),
}

impl Value {
    /// What kind of value it is, for messages: "list", "str".
    pub fn kind(&self) -> &'static str {
        match self {
            Value::Number(_) => "a number",
            Value::List(_) => "list",
            Value::Matrix(_) => "matrix",
            Value::Text(_) => "str",
            Value::Graph(_) => "graph",
        }
    }

    /// Read what `_prisme_answer` wrote for `name`'s answer.
    fn read(name: &str, r: &str) -> Result<Value, String> {
        let nums = |s: &str| -> Result<Vec<f64>, String> {
            if s.is_empty() {
                return Ok(Vec::new());
            }
            s.split(',')
                .map(|x| x.parse::<f64>().ok().filter(|v| v.is_finite()))
                .collect::<Option<Vec<f64>>>()
                .ok_or_else(|| format!("{name} returned a list holding {s}, not finite numbers"))
        };
        let mut chars = r.chars();
        match chars.next() {
            Some('!') => Err(format!("{name} returned {}, not a number", chars.as_str())),
            Some('L') => nums(chars.as_str()).map(Value::List),
            Some('M') => {
                let rows = chars.as_str().split(';').map(nums).collect::<Result<Vec<_>, _>>()?;
                if rows.iter().any(|row| row.len() != rows[0].len() || row.is_empty()) {
                    return Err(format!("{name} returned a matrix with rows of different lengths"));
                }
                Ok(Value::Matrix(rows))
            }
            Some('S') => Ok(Value::Text(unescape(chars.as_str()))),
            Some('G') => Ok(Value::Graph(chars.as_str().split('\u{1f}').map(String::from).collect())),
            _ => r
                .parse::<f64>()
                .ok()
                .filter(|v| v.is_finite())
                .map(Value::Number)
                .ok_or_else(|| format!("{name} returned {r}, not a finite number")),
        }
    }
}

/// A `str` answer back from one line: `\\n` is a new line, `\\\\` a backslash.
fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some(o) => out.push(o),
            None => out.push('\\'),
        }
    }
    out
}

/// Marks the line holding the result in what the call prints.
const RESULT: &str = "\u{1e}=";

/// The programs, and the interpreter that runs their functions.
pub struct Programs {
    engine: Box<dyn Python>,
    fs: SharedFs,
    /// For `prisme.cas` inside a program; the CAS app lends its own.
    cas: Box<dyn Cas>,
}

impl Programs {
    pub fn new(engine: Box<dyn Python>, fs: SharedFs) -> Self {
        Self { engine, fs, cas: Box::new(prisme_cas::Unavailable) }
    }

    /// Let programs use this CAS (`prisme.cas`) when no other is given to [`Self::call`].
    pub fn with_cas(mut self, cas: Box<dyn Cas>) -> Self {
        self.cas = cas;
        self
    }

    /// Every function of every program, files A to Z; a name defined twice is the first one's.
    pub fn functions(&self) -> Vec<Function> {
        let fs = self.fs.borrow();
        let mut files: Vec<String> = match fs.list(PROGRAMS) {
            Ok(l) => l.into_iter().filter(|e| !e.dir && e.name.ends_with(".py")).map(|e| e.name).collect(),
            Err(_) => return Vec::new(),
        };
        files.sort();
        let mut out: Vec<Function> = Vec::new();
        for f in files {
            let Ok(src) = fs.read(&format!("{PROGRAMS}/{f}")) else { continue };
            for d in defs(&f, &src) {
                if !out.iter().any(|o| o.name == d.name) {
                    out.push(d);
                }
            }
        }
        out
    }

    /// The program functions `expr` calls, of those `builtin` does not claim: only these are
    /// run by Python. Reads the programs only if `expr` calls a name that is not built in.
    pub fn used(&self, expr: &str, builtin: &dyn Fn(&str) -> bool) -> Vec<Function> {
        if called(expr).iter().all(|n| builtin(n)) {
            return Vec::new();
        }
        self.functions().into_iter().filter(|f| !builtin(&f.name)).collect()
    }

    /// Run `f(args)`: its program in a fresh session, then the call. The answer must be a
    /// number (an `int`, a `float` or a `bool`). `cas` answers `prisme.cas`; `None`: our own.
    pub fn call(
        &mut self,
        f: &Function,
        args: &[f64],
        sys: &mut System,
        cas: Option<&mut dyn Cas>,
    ) -> Result<f64, String> {
        match self.call_value(f, args, sys, cas)? {
            Value::Number(v) => Ok(v),
            other => Err(format!("{} returned {}, not a number", f.name, other.kind())),
        }
    }

    /// Run `f(args)` as [`Self::call`] does, taking any answer [`Value`] knows: a number, a
    /// list or a matrix of numbers, a `str`, or `prisme.graph(...)`.
    pub fn call_value(
        &mut self,
        f: &Function,
        args: &[f64],
        sys: &mut System,
        cas: Option<&mut dyn Cas>,
    ) -> Result<Value, String> {
        if blocked(sys) {
            return Err(EXAM.into());
        }
        let source =
            self.fs.borrow().read(&format!("{PROGRAMS}/{}", f.file)).map_err(|e| format!("{}: {e}", f.file))?;
        let cas: &mut dyn Cas = match cas {
            Some(c) => c,
            None => &mut *self.cas,
        };
        let mut host = Services { cas, sys };
        self.engine.restart();
        // Like an imported module: code under `if __name__ == "__main__":` does not run.
        let steps = [
            (format!("__name__ = '{}'", module_name(&f.file)), false),
            (source, true),
            (
                format!(
                    "__r = {}({}); print('{RESULT}' + _prisme_answer(__r))",
                    f.name,
                    args.iter().map(|&v| python_number(v)).collect::<Vec<_>>().join(", ")
                ),
                false,
            ),
        ];
        let mut text = String::new();
        for (code, program) in &steps {
            let out = self.engine.run(code, &mut host);
            if let Some(e) = out.error {
                return Err(if *program { format!("{}: {e}", f.file) } else { format!("{}: {e}", f.name) });
            }
            text = out.text;
        }
        let r =
            text.lines().rev().find_map(|l| l.strip_prefix(RESULT)).ok_or_else(|| format!("{}: no answer", f.name))?;
        Value::read(&f.name, r)
    }

    /// The Toolbox's "Program" tab: one line per function, which types `name()`.
    pub fn toolbox(&self, sys: &System) -> Vec<Line> {
        if blocked(sys) {
            return Vec::new();
        }
        self.functions().iter().map(Function::toolbox_line).collect()
    }

    /// The functions autocompletion offers, those `builtin` does not claim; none in exam mode
    /// (as the Toolbox's tab). Reads every program: call it once a name, not once a key.
    pub fn completions(&self, sys: &System, builtin: &dyn Fn(&str) -> bool) -> Vec<Extra> {
        if blocked(sys) {
            return Vec::new();
        }
        self.functions().iter().filter(|f| !builtin(&f.name)).map(Function::completion).collect()
    }
}

/// A number written for the CAS (Giac): `1.5*10^(-7)` rather than an `e` it could misread.
pub fn cas_number(v: f64) -> String {
    // A whole number stays exact: 12, not 12.0, which Giac would treat as approximate.
    if v.fract() == 0.0 && v.abs() < 1e15 {
        return format!("{}", v as i64);
    }
    let s = format!("{v:?}");
    match s.split_once('e') {
        Some((m, e)) => format!("{m}*10^({e})"),
        None => s,
    }
}

/// A number written for Calc's engine (`prisme_math`), which takes capital `E` exponents.
pub fn calc_number(v: f64) -> String {
    format!("{v:?}").replace('e', "E")
}

impl core::fmt::Display for Function {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "{}({})", self.name, self.params)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Host, Output};
    use alloc::rc::Rc;
    use alloc::string::ToString;
    use core::cell::RefCell;

    #[test]
    fn top_level_defs() {
        let src = "from math import *\n@export\ndef area(r):\n    return pi*r**2\n\n@export\n# the volume\n@staticmethod\ndef  vol (r, h=1) :\n    def inner(x): pass\n    return 1\n\ndef helper(x): pass\n@export\ndef _hidden(): pass\n@prisme.export\ndef two(): pass\n@export\nclass C:\n    def m(self): pass\n";
        let d = defs("geo.py", src);
        let names: Vec<String> = d.iter().map(ToString::to_string).collect();
        assert_eq!(names, ["area(r)", "vol(r, h=1)", "two()"], "only top-level defs marked @export, not _private");
        assert_eq!(d[0].file, "geo.py");
    }

    #[test]
    fn docstrings_come_with_the_function() {
        let src = "@export\ndef area(r):\n    \"\"\"Area of a disc.\"\"\"\n    return 1\n@export\ndef vol(r):\n    '''Volume\n    of a ball'''\n@export\ndef bare(): pass\n";
        let d = defs("geo.py", src);
        assert_eq!(d[0].doc, "Area of a disc.");
        assert_eq!(d[1].doc, "Volume", "the first line");
        assert_eq!(d[2].doc, "");
        assert_eq!(d[0].about(), "Area of a disc. (geo.py)");
        assert_eq!(d[2].about(), "from geo.py");
        assert_eq!(docstring(&format!("\"{}\"", "a".repeat(80))), format!("{}...", "a".repeat(60)));
    }

    #[test]
    fn answers_of_every_kind() {
        assert_eq!(Value::read("f", "2.5"), Ok(Value::Number(2.5)));
        assert_eq!(Value::read("f", "L1.0,2.5"), Ok(Value::List(alloc::vec![1.0, 2.5])));
        assert_eq!(Value::read("f", "L"), Ok(Value::List(Vec::new())));
        assert_eq!(
            Value::read("f", "M1.0,2.0;3.0,4.0"),
            Ok(Value::Matrix(alloc::vec![alloc::vec![1.0, 2.0], alloc::vec![3.0, 4.0]]))
        );
        assert!(Value::read("f", "M1.0;3.0,4.0").unwrap_err().contains("different lengths"));
        assert!(Value::read("f", "L1.0,inf").unwrap_err().contains("not finite"));
        assert_eq!(Value::read("f", "Sa\\nb\\\\n"), Ok(Value::Text("a\nb\\n".into())));
        assert_eq!(
            Value::read("f", "Gx^2\u{1f}y=sin(x)"),
            Ok(Value::Graph(alloc::vec!["x^2".into(), "y=sin(x)".into()]))
        );
        assert_eq!(Value::read("f", "!NoneType"), Err("f returned NoneType, not a number".into()));
    }

    #[test]
    fn calls_are_found() {
        assert_eq!(called("2area(3)+sin(x)-B*(2)"), ["area", "sin"]);
        assert_eq!(called("f (1) + x2f(3)"), ["f", "x2f"], "a name may hold digits, not start with them");
    }

    fn expand_with(expr: &str) -> Result<Option<String>, String> {
        expand(expr, &|n| n == "f" || n == "g", &mut |_, args| Ok(format!("{}", args.len() * 10)))
    }

    #[test]
    fn calls_become_values() {
        assert_eq!(expand_with("1+sin(2)"), Ok(None), "nothing to do");
        assert_eq!(expand_with("2f(3)+1").unwrap().unwrap(), "2(10)+1");
        assert_eq!(expand_with("g(1, (2,3), [4,5])").unwrap().unwrap(), "(30)");
        assert_eq!(expand_with("f()*f (1,2)").unwrap().unwrap(), "(0)*(20)");
        assert_eq!(expand_with("f(g(1,2), 3)").unwrap().unwrap(), "(20)", "inner calls first");
        assert!(expand_with("f(1").unwrap_err().contains("missing )"));
    }

    #[test]
    fn inner_values_reach_the_outer_call() {
        let mut seen = Vec::new();
        let r = expand("f(f(2)+1)", &|n| n == "f", &mut |_, args| {
            seen.push(String::from(args[0]));
            Ok(String::from(if args[0] == "2" { "4" } else { "10" }))
        });
        assert_eq!(seen, ["2", "(4)+1"]);
        assert_eq!(r.unwrap().unwrap(), "(10)");
    }

    #[test]
    fn numbers_for_each_engine() {
        assert_eq!(python_number(3.0), "3");
        assert_eq!(python_number(-2.5), "-2.5");
        assert_eq!(python_number(1e300), "1e300");
        assert_eq!(calc_number(1.5e-7), "1.5E-7");
        assert_eq!(cas_number(1.5e-7), "1.5*10^(-7)");
        assert_eq!(cas_number(12.0), "12", "whole numbers stay exact in the CAS");
        assert_eq!(cas_number(-3.0), "-3");
        assert_eq!(cas_number(12.5), "12.5");
        assert_eq!(module_name("area.py"), "area");
        assert_eq!(module_name("my prog.py"), "program");
    }

    /// Records the code it is given; answers the call with `answer`.
    struct Mock {
        runs: Rc<RefCell<Vec<String>>>,
        answer: Output,
    }

    impl Python for Mock {
        fn name(&mut self) -> String {
            "mock".into()
        }
        fn run(&mut self, code: &str, _: &mut dyn Host) -> Output {
            self.runs.borrow_mut().push(code.into());
            if code.starts_with("__r =") {
                self.answer.clone()
            } else {
                Output::default()
            }
        }
        fn restart(&mut self) {
            self.runs.borrow_mut().push("restart".into());
        }
    }

    fn programs(answer: &str) -> (Programs, Rc<RefCell<Vec<String>>>) {
        let fs = prisme_fs::shared();
        fs.borrow_mut()
            .write("/home/user/programs/geo.py", "@export\ndef area(r):\n    return 3*r*r\n", false)
            .unwrap();
        fs.borrow_mut()
            .write(
                "/home/user/programs/b.py",
                "@export\ndef area(x): pass\n@export\ndef two(): return 2\n\ndef private(): return 3\n",
                false,
            )
            .unwrap();
        let runs = Rc::new(RefCell::new(Vec::new()));
        let answer = Output { text: format!("hello\n{answer}\n"), error: None };
        (Programs::new(Box::new(Mock { runs: runs.clone(), answer }), fs), runs)
    }

    #[test]
    fn a_call_runs_the_program_then_the_function() {
        let (mut p, runs) = programs("\u{1e}=12.0");
        let fns = p.functions();
        assert_eq!(fns.iter().map(|f| f.to_string()).collect::<Vec<_>>(), ["area(x)", "two()"], "b.py comes first");
        let area = Function { name: "area".into(), params: "r".into(), file: "geo.py".into(), doc: String::new() };
        let mut sys = System::default();
        assert_eq!(p.call(&area, &[2.0], &mut sys, None), Ok(12.0));
        let runs = runs.borrow();
        assert_eq!(runs[0], "restart", "a fresh session each call");
        assert_eq!(runs[1], "__name__ = 'geo'");
        assert!(runs[2].starts_with("@export\ndef area(r)"));
        assert_eq!(runs[3], "__r = area(2); print('\u{1e}=' + _prisme_answer(__r))");
    }

    #[test]
    fn the_answer_must_be_a_number() {
        let (mut p, _) = programs("\u{1e}=!NoneType");
        let f = &p.functions()[0];
        let e = p.call(&f.clone(), &[], &mut System::default(), None).unwrap_err();
        assert_eq!(e, "area returned NoneType, not a number");
        let (mut p, _) = programs("\u{1e}=inf");
        let f = p.functions()[1].clone();
        assert!(p.call(&f, &[], &mut System::default(), None).unwrap_err().contains("not a finite number"));
    }

    #[test]
    fn exam_mode_refuses_programs() {
        let (mut p, runs) = programs("\u{1e}=1.0");
        let mut sys = System { exam: true, ..System::default() };
        assert!(sys.exam_cfg.blocks("Python"), "Python is blocked by default in an exam");
        let f = p.functions()[1].clone();
        assert_eq!(p.call(&f, &[], &mut sys, None), Err(EXAM.into()));
        assert!(runs.borrow().is_empty(), "nothing ran");
        assert!(p.toolbox(&sys).is_empty(), "and the Toolbox does not offer them");
        assert_eq!(p.toolbox(&System::default()).len(), 2);
    }

    #[test]
    fn only_unknown_names_read_the_programs() {
        let (p, _) = programs("");
        assert!(p.used("sin(2)", &|n| n == "sin").is_empty());
        assert_eq!(p.used("two()+1", &|n| n == "sin").len(), 2);
        assert_eq!(p.used("two()+1", &|n| n == "area").len(), 1, "a built-in name wins");
    }
}
