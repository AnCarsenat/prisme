//! Completion for Python code (the Editor's code mode, the Program app).
//!
//! What a name may complete to: the keywords and built-ins, the `math` names (Pr1sme runs
//! `from math import *` first), the modules' members after `module.` (`prisme`, `math`,
//! `random`, `time`, under the name the file imports them as), and what the file itself defines:
//! functions with their arguments, classes, variables, loop names, imports. [`call_at`] finds
//! the function whose brackets the cursor is in, and [`signature`] its arguments, for the hint.
//!
//! The tables are static (the interpreter is not asked): they are the names every Pr1sme Python
//! has. They follow `crates/python/src/driver.py` for `prisme`.

use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::pysyntax::{code_only, states, BUILTINS, KEYWORDS};

/// A name and, for a function, its arguments (`Some("")`: no arguments).
type Entry = (&'static str, Option<&'static str>);

/// Built-in functions and their arguments, as Python's help writes them (shortened).
const BUILTIN_ARGS: &[Entry] = &[
    ("abs", Some("x")),
    ("all", Some("iterable")),
    ("any", Some("iterable")),
    ("bin", Some("n")),
    ("bool", Some("x")),
    ("chr", Some("i")),
    ("dict", Some("")),
    ("dir", Some("obj")),
    ("divmod", Some("a, b")),
    ("enumerate", Some("iterable, start=0")),
    ("eval", Some("source")),
    ("exec", Some("source")),
    ("filter", Some("function, iterable")),
    ("float", Some("x")),
    ("format", Some("value, spec")),
    ("getattr", Some("obj, name")),
    ("hasattr", Some("obj, name")),
    ("hex", Some("n")),
    ("id", Some("obj")),
    ("input", Some("prompt")),
    ("int", Some("x")),
    ("isinstance", Some("obj, cls")),
    ("iter", Some("obj")),
    ("len", Some("s")),
    ("list", Some("iterable")),
    ("map", Some("function, iterable")),
    ("max", Some("a, b")),
    ("min", Some("a, b")),
    ("next", Some("iterator")),
    ("oct", Some("n")),
    ("open", Some("file, mode='r'")),
    ("ord", Some("c")),
    ("pow", Some("x, y")),
    ("print", Some("*values, sep=' ', end='\\n'")),
    ("range", Some("[start], stop, [step]")),
    ("repr", Some("obj")),
    ("reversed", Some("seq")),
    ("round", Some("x, ndigits=0")),
    ("set", Some("iterable")),
    ("setattr", Some("obj, name, value")),
    ("sorted", Some("iterable, key=None, reverse=False")),
    ("str", Some("obj")),
    ("sum", Some("iterable, start=0")),
    ("super", Some("")),
    ("tuple", Some("iterable")),
    ("type", Some("obj")),
    ("zip", Some("*iterables")),
    ("Exception", Some("message")),
    ("ValueError", Some("message")),
    ("TypeError", Some("message")),
    ("KeyError", Some("key")),
    ("IndexError", Some("message")),
    ("ZeroDivisionError", Some("message")),
    // Always there in Pr1sme's Python, as HP's EXPORT (no import).
    ("export", None),
    ("self", None),
];

const MATH: &[Entry] = &[
    ("acos", Some("x")),
    ("acosh", Some("x")),
    ("asin", Some("x")),
    ("asinh", Some("x")),
    ("atan", Some("x")),
    ("atan2", Some("y, x")),
    ("atanh", Some("x")),
    ("ceil", Some("x")),
    ("comb", Some("n, k")),
    ("copysign", Some("x, y")),
    ("cos", Some("x")),
    ("cosh", Some("x")),
    ("degrees", Some("x")),
    ("dist", Some("p, q")),
    ("e", None),
    ("erf", Some("x")),
    ("erfc", Some("x")),
    ("exp", Some("x")),
    ("expm1", Some("x")),
    ("fabs", Some("x")),
    ("factorial", Some("n")),
    ("floor", Some("x")),
    ("fmod", Some("x, y")),
    ("frexp", Some("x")),
    ("fsum", Some("iterable")),
    ("gamma", Some("x")),
    ("gcd", Some("a, b")),
    ("hypot", Some("x, y")),
    ("inf", None),
    ("isclose", Some("a, b")),
    ("isfinite", Some("x")),
    ("isinf", Some("x")),
    ("isnan", Some("x")),
    ("isqrt", Some("n")),
    ("lcm", Some("a, b")),
    ("ldexp", Some("x, i")),
    ("lgamma", Some("x")),
    ("log", Some("x, [base]")),
    ("log10", Some("x")),
    ("log1p", Some("x")),
    ("log2", Some("x")),
    ("modf", Some("x")),
    ("nan", None),
    ("perm", Some("n, k")),
    ("pi", None),
    ("prod", Some("iterable")),
    ("radians", Some("x")),
    ("remainder", Some("x, y")),
    ("sin", Some("x")),
    ("sinh", Some("x")),
    ("sqrt", Some("x")),
    ("tan", Some("x")),
    ("tanh", Some("x")),
    ("tau", None),
    ("trunc", Some("x")),
];

/// The `prisme` module (driver.py's `_Prisme.__all__`).
const PRISME: &[Entry] = &[
    ("cas", Some("expr, approx=False")),
    ("calc", Some("expr")),
    ("vars", None),
    ("lists", None),
    ("matrices", None),
    ("angle", Some("")),
    ("WIDTH", None),
    ("HEIGHT", None),
    ("clear", Some("color='white'")),
    ("pixel", Some("x, y, color='black'")),
    ("line", Some("x0, y0, x1, y1, color='black'")),
    ("rect", Some("x, y, w, h, color='black', fill=False")),
    ("circle", Some("x, y, r, color='black', fill=False")),
    ("text", Some("s, x, y, color='black'")),
    ("show", Some("")),
    ("key", Some("")),
    ("wait_key", Some("")),
    ("is_down", Some("name")),
    ("touch", Some("")),
    ("monotonic", Some("")),
    ("sleep", Some("seconds")),
    ("export", None),
    ("graph", Some("*equations")),
    ("menu", Some("title, items")),
    ("form", Some("title, fields")),
    ("message", Some("text")),
];

const RANDOM: &[Entry] = &[
    ("choice", Some("seq")),
    ("gauss", Some("mu, sigma")),
    ("randint", Some("a, b")),
    ("random", Some("")),
    ("randrange", Some("[start], stop, [step]")),
    ("sample", Some("population, k")),
    ("seed", Some("a=None")),
    ("shuffle", Some("x")),
    ("uniform", Some("a, b")),
];

const TIME: &[Entry] = &[
    ("localtime", Some("")),
    ("monotonic", Some("")),
    ("perf_counter", Some("")),
    ("sleep", Some("seconds")),
    ("time", Some("")),
];

/// Modules whose members are known.
const MODULES: &[(&str, &[Entry])] = &[("prisme", PRISME), ("math", MATH), ("random", RANDOM), ("time", TIME)];

/// The members of module `name`, if it is one the tables know.
pub fn members(name: &str) -> Option<&'static [Entry]> {
    MODULES.iter().find(|m| m.0 == name).map(|m| m.1)
}

/// One completion: a name, and its arguments if it is a function.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub name: String,
    pub args: Option<String>,
}

impl Item {
    fn of(e: &Entry) -> Item {
        Item { name: e.0.into(), args: e.1.map(String::from) }
    }

    /// "text(s, x, y, color='black')" or "pi".
    pub fn label(&self) -> String {
        match &self.args {
            Some(a) => alloc::format!("{}({a})", self.name),
            None => self.name.clone(),
        }
    }
}

/// What a file defines and imports, for completion.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Defined {
    /// Its own names: functions (with their arguments), classes, variables.
    pub names: Vec<Item>,
    /// `import random as r`: ("r", "random").
    pub modules: Vec<(String, String)>,
}

fn ident(s: &str) -> bool {
    s.chars().next().is_some_and(|c| c.is_alphabetic() || c == '_')
        && s.chars().all(|c| c.is_alphanumeric() || c == '_')
}

impl Defined {
    fn add(&mut self, name: &str, args: Option<&str>) {
        let name = name.trim();
        if !ident(name) || KEYWORDS.contains(&name) {
            return;
        }
        match self.names.iter_mut().find(|i| i.name == name) {
            // A function wins over a variable of the same name.
            Some(i) if i.args.is_none() && args.is_some() => i.args = args.map(String::from),
            Some(_) => {}
            None => self.names.push(Item { name: name.into(), args: args.map(String::from) }),
        }
    }

    fn add_list(&mut self, list: &str) {
        for n in list.split(',') {
            let n = n.trim().trim_start_matches('(').trim_end_matches(')').trim_start_matches('*');
            self.add(n, None);
        }
    }

    /// Read what `lines` define. Strings and comments are skipped.
    pub fn scan(lines: &[String]) -> Defined {
        let mut d = Defined::default();
        let st = states(lines.iter().map(String::as_str));
        for (l, s) in lines.iter().zip(st) {
            let code = code_only(l, s);
            let t = code.trim();
            if let Some(rest) = t.strip_prefix("def ").or_else(|| t.strip_prefix("async def ")) {
                if let Some((name, args)) = rest.split_once('(') {
                    let args = args.rsplit_once(')').map_or(args, |a| a.0).trim();
                    // Methods: `self` is not passed.
                    let shown = args.strip_prefix("self").map_or(args, |a| a.trim_start_matches(',').trim_start());
                    d.add(name, Some(shown));
                    for a in args.split(',') {
                        let a = a.split(['=', ':']).next().unwrap_or("");
                        d.add(a.trim().trim_start_matches('*'), None);
                    }
                }
            } else if let Some(rest) = t.strip_prefix("class ") {
                let name = rest.split(['(', ':']).next().unwrap_or("");
                d.add(name, Some(""));
            } else if let Some(rest) = t.strip_prefix("import ") {
                for part in rest.split(',') {
                    let mut w = part.split_whitespace();
                    let (Some(m), alias) = (w.next(), w.nth(1)) else { continue };
                    let alias = alias.unwrap_or(m);
                    d.add(alias, None);
                    d.modules.push((alias.into(), m.into()));
                }
            } else if let Some(rest) = t.strip_prefix("from ") {
                let Some((m, names)) = rest.split_once(" import ") else { continue };
                let m = m.trim();
                if names.trim() == "*" {
                    for e in members(m).unwrap_or(&[]) {
                        d.add(e.0, e.1);
                    }
                    continue;
                }
                for part in names.trim().trim_start_matches('(').trim_end_matches(')').split(',') {
                    let mut w = part.split_whitespace();
                    let Some(n) = w.next() else { continue };
                    let alias = w.nth(1).unwrap_or(n);
                    let args = members(m).and_then(|es| es.iter().find(|e| e.0 == n)).and_then(|e| e.1);
                    d.add(alias, args);
                }
            } else if let Some(rest) = t.strip_prefix("for ") {
                if let Some((names, _)) = rest.split_once(" in ") {
                    d.add_list(names);
                }
            } else {
                // `with open(f) as g:`, `except E as e:`.
                if (t.starts_with("with ") || t.starts_with("except ")) && t.contains(" as ") {
                    let n = t.rsplit_once(" as ").map_or("", |p| p.1).trim_end_matches(':');
                    d.add(n, None);
                }
                // `x = ...`, `a, b = ...` (not `==`, `<=`, `x += 1`).
                if let Some(i) = t.find('=') {
                    let before = &t[..i];
                    let after = &t[i + 1..];
                    let op = before.ends_with(|c: char| "!<>=+-*/%&|^@:".contains(c));
                    if !op && !after.starts_with('=') {
                        d.add_list(before);
                    }
                }
            }
        }
        d
    }

    /// The module `alias` names, if the file imports one by it (or it is a module's own name).
    pub fn module(&self, alias: &str) -> Option<&str> {
        self.modules
            .iter()
            .find(|m| m.0 == alias)
            .map(|m| m.1.as_str())
            .or_else(|| MODULES.iter().find(|m| m.0 == alias).map(|m| m.0))
    }
}

/// What `word` completes to: after `module.`, the module's members; otherwise keywords,
/// built-ins, the math names, known module names and what the file defines. The shortest
/// first, then A to Z.
pub fn candidates(word: &str, module: Option<&str>, defined: &Defined) -> Vec<Item> {
    let mut out: Vec<Item> = Vec::new();
    let push = |i: Item, out: &mut Vec<Item>| {
        if i.name.starts_with(word) && !out.iter().any(|o| o.name == i.name) {
            out.push(i);
        }
    };
    match module {
        Some(m) => {
            for e in defined.module(m).and_then(members).unwrap_or(&[]) {
                push(Item::of(e), &mut out);
            }
        }
        None => {
            for i in &defined.names {
                push(i.clone(), &mut out);
            }
            for k in KEYWORDS {
                push(Item { name: (*k).into(), args: None }, &mut out);
            }
            for e in BUILTIN_ARGS.iter().chain(MATH) {
                push(Item::of(e), &mut out);
            }
            for (m, _) in MODULES {
                push(Item { name: (*m).into(), args: None }, &mut out);
            }
        }
    }
    out.sort_by(|a, b| a.name.len().cmp(&b.name.len()).then_with(|| a.name.cmp(&b.name)));
    out
}

/// The arguments of function `name` (`text`, `prisme.text`, `r.randint`), for the hint:
/// the file's own first, then the tables.
pub fn signature(name: &str, defined: &Defined) -> Option<Item> {
    let found = match name.rsplit_once('.') {
        Some((m, f)) => defined.module(m).and_then(members).and_then(|es| es.iter().find(|e| e.0 == f)).map(Item::of),
        None => defined
            .names
            .iter()
            .find(|i| i.name == name)
            .cloned()
            .or_else(|| BUILTIN_ARGS.iter().chain(MATH).find(|e| e.0 == name).map(Item::of)),
    };
    found.filter(|i| i.args.is_some())
}

/// The name being typed before the cursor, with its module if it follows `module.`:
/// `x = prisme.ci` is (Some("prisme"), "ci"). `before` is the line up to the cursor.
pub fn word_at(before: &str) -> (Option<String>, String) {
    let start = before.rfind(|c: char| !(c.is_alphanumeric() || c == '_')).map_or(0, |i| i + 1);
    let word = &before[start..];
    if word.starts_with(|c: char| c.is_ascii_digit()) {
        return (None, String::new());
    }
    let head = &before[..start];
    let module = head.strip_suffix('.').and_then(|h| {
        let s = h.rfind(|c: char| !(c.is_alphanumeric() || c == '_')).map_or(0, |i| i + 1);
        let m = &h[s..];
        // `a.b.c`: only one level is known.
        (ident(m) && !h[..s].ends_with('.')).then(|| m.to_string())
    });
    // A dot after something else (`x[0].`, `1.`): nothing to offer.
    if module.is_none() && head.ends_with('.') {
        return (None, String::new());
    }
    (module, word.into())
}

/// The function whose brackets the cursor is in, and which argument (from 0): for
/// `circle(x, y` it is ("circle", 1), for `prisme.text("a", ` ("prisme.text", 1). `before` is the
/// code up to the cursor with strings blanked (see `pysyntax::code_only`).
pub fn call_at(before: &str) -> Option<(String, usize)> {
    let mut depth = 0i32;
    let mut commas = 0;
    for (i, c) in before.char_indices().rev() {
        match c {
            ')' | ']' | '}' => depth += 1,
            '(' | '[' | '{' if depth > 0 => depth -= 1,
            '[' | '{' => return None,
            '(' => {
                let head = before[..i].trim_end();
                let s = head.rfind(|c: char| !(c.is_alphanumeric() || c == '_' || c == '.')).map_or(0, |i| i + 1);
                let name = head[s..].trim_start_matches('.');
                let ok = name.starts_with(|c: char| c.is_alphabetic() || c == '_') && !KEYWORDS.contains(&name);
                return ok.then(|| (name.to_string(), commas));
            }
            ',' if depth == 0 => commas += 1,
            _ => {}
        }
    }
    None
}

/// True if `name` is coloured as a built-in by the highlighter: kept in step with completion.
pub fn is_builtin(name: &str) -> bool {
    BUILTINS.contains(&name)
}

#[cfg(test)]
mod tests {
    #[test]
    fn prisme_lists_everything_the_module_has() {
        // The Python side's own list, so the two cannot drift apart.
        let driver = include_str!("../../python/src/driver.py");
        let all = driver.split("__all__ = [").nth(1).and_then(|s| s.split(']').next()).unwrap();
        let names: alloc::vec::Vec<&str> =
            all.split(',').map(|n| n.trim().trim_matches('"')).filter(|n| !n.is_empty()).collect();
        assert!(names.len() > 20, "{names:?}");
        for n in &names {
            assert!(super::PRISME.iter().any(|e| e.0 == *n), "{n} is in prisme.__all__ but not in PRISME");
        }
        for e in super::PRISME {
            assert!(names.contains(&e.0), "{} is in PRISME but not in prisme.__all__", e.0);
        }
    }

    use super::*;
    use alloc::vec;

    fn lines(s: &str) -> Vec<String> {
        s.split('\n').map(String::from).collect()
    }

    fn names(items: &[Item]) -> Vec<&str> {
        items.iter().map(|i| i.name.as_str()).collect()
    }

    #[test]
    fn keywords_builtins_math() {
        let d = Defined::default();
        assert_eq!(names(&candidates("whi", None, &d)), ["while"]);
        assert_eq!(names(&candidates("pr", None, &d)), ["prod", "print", "prisme"]);
        assert_eq!(names(&candidates("sq", None, &d)), ["sqrt"], "from math import * is done");
        let r = &candidates("ran", None, &d)[0];
        assert_eq!((r.name.as_str(), r.args.as_deref()), ("range", Some("[start], stop, [step]")));
        assert!(candidates("zzz", None, &d).is_empty());
        for b in BUILTINS {
            assert!(BUILTIN_ARGS.iter().any(|e| e.0 == *b), "{b} has arguments in the table");
            assert!(is_builtin(b));
        }
    }

    #[test]
    fn names_the_file_defines() {
        let src = "import random as rnd\nfrom prisme import circle, text as say\nimport time\n\
                   RADIUS = 10\nx, ymax = 0, 5\n@export\ndef area(r, scale=1):\n    total = 0\n    \
                   for k, v in items:\n        total += v\n    return pi*r**2\nclass Ball(object):\n    \
                   def move(self, dx):\n        pass\ns = \"fake = 1\"  # other = 2\nif x == 3: pass\n";
        let d = Defined::scan(&lines(src));
        let has = |n: &str| d.names.iter().find(|i| i.name == n).cloned();
        assert_eq!(has("area").unwrap().args.as_deref(), Some("r, scale=1"));
        assert_eq!(has("move").unwrap().args.as_deref(), Some("dx"), "self is left out");
        assert_eq!(has("Ball").unwrap().args.as_deref(), Some(""));
        assert_eq!(has("circle").unwrap().args.as_deref(), Some("x, y, r, color='black', fill=False"));
        assert_eq!(has("say").unwrap().args.as_deref(), Some("s, x, y, color='black'"));
        for n in ["RADIUS", "x", "ymax", "total", "k", "v", "r", "scale", "rnd", "time", "s"] {
            assert!(has(n).is_some(), "{n}");
        }
        assert!(has("fake").is_none() && has("other").is_none(), "not in strings or comments");
        assert_eq!(d.module("rnd"), Some("random"));
        assert_eq!(names(&candidates("ar", None, &d)), ["area"]);
        assert_eq!(names(&candidates("RA", None, &d)), ["RADIUS"]);
        assert_eq!(signature("area", &d).unwrap().label(), "area(r, scale=1)");
        let star = Defined::scan(&lines("from prisme import *"));
        assert_eq!(names(&candidates("wait", None, &star)), ["wait_key"]);
        assert!(candidates("wait", None, &Defined::default()).is_empty(), "prisme's names need an import");
    }

    #[test]
    fn module_members() {
        let d = Defined::scan(&lines("import prisme\nimport random as r"));
        assert_eq!(names(&candidates("ci", Some("prisme"), &d)), ["circle"]);
        assert_eq!(names(&candidates("rand", Some("r"), &d)), ["random", "randint", "randrange"]);
        assert_eq!(names(&candidates("sq", Some("math"), &d)), ["sqrt"], "a module by its own name");
        assert!(candidates("x", Some("nothing"), &d).is_empty());
        assert_eq!(candidates("", Some("time"), &d).len(), TIME.len(), "after the dot: everything");
        assert_eq!(word_at("y = prisme.ci"), (Some("prisme".into()), "ci".into()));
        assert_eq!(word_at("    tot"), (None, "tot".into()));
        assert_eq!(word_at("x = 12"), (None, String::new()));
        assert_eq!(word_at("a.b.c"), (None, String::new()));
        assert_eq!(word_at("l[0].ap"), (None, String::new()));
        assert_eq!(signature("r.randint", &d).unwrap().label(), "randint(a, b)");
        assert_eq!(signature("prisme.text", &d).unwrap().args.as_deref(), Some("s, x, y, color='black'"));
        assert!(signature("pi", &d).is_none(), "not a function");
    }

    #[test]
    fn calls() {
        assert_eq!(call_at("circle(x, y"), Some(("circle".into(), 1)));
        assert_eq!(call_at("prisme.text(     , "), Some(("prisme.text".into(), 1)));
        assert_eq!(call_at("print(len(a), max(b, c), "), Some(("print".into(), 2)));
        assert_eq!(call_at("f(x)"), None);
        assert_eq!(call_at("v = [1, 2"), None, "a list");
        assert_eq!(call_at("x = (1 + 2"), None, "a bracket, not a call");
        assert_eq!(call_at("if (a"), None);
        assert_eq!(call_at("rect (1, "), Some(("rect".into(), 1)));
        let _ = vec![0];
    }
}
