//! Python syntax, line by line, for colouring code (the Editor's code mode).
//!
//! [`tokens`] splits one line into [`Span`]s of a [`Tok`] kind. A triple-quoted string may go on
//! over several lines, so each line starts in a [`State`] (the one the line above ended in);
//! [`end_state`] finds it cheaply, without making spans, so only the lines on screen are split.

use alloc::vec::Vec;

/// What a piece of code is, for its colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tok {
    /// Names, operators, spaces: ink.
    Plain,
    /// `def`, `if`, `return`, `True`...
    Keyword,
    /// A built-in function (`print`, `range`...) or the name a `def` or `class` defines.
    Name,
    /// A string, quotes included.
    Str,
    /// A number: `12`, `0x1F`, `1.5e-3`, `2j`.
    Number,
    /// `# ...` to the end of the line.
    Comment,
    /// `@export`.
    Decorator,
}

/// Where a line starts: in plain code, or inside a triple-quoted string (`'''` or `"""`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum State {
    #[default]
    Code,
    /// Inside a triple-quoted string opened with this quote character.
    Triple(char),
}

/// `kind` from character `start` to character `end` (exclusive).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Span {
    pub start: usize,
    pub end: usize,
    pub kind: Tok,
}

pub const KEYWORDS: &[&str] = &[
    "False", "None", "True", "and", "as", "assert", "async", "await", "break", "class", "continue", "def", "del",
    "elif", "else", "except", "finally", "for", "from", "global", "if", "import", "in", "is", "lambda", "nonlocal",
    "not", "or", "pass", "raise", "return", "try", "while", "with", "yield",
];

/// Built-in functions coloured as names (also offered by completion, see `pycomplete`).
pub const BUILTINS: &[&str] = &[
    "abs",
    "all",
    "any",
    "bin",
    "bool",
    "chr",
    "dict",
    "dir",
    "divmod",
    "enumerate",
    "eval",
    "exec",
    "filter",
    "float",
    "format",
    "getattr",
    "hasattr",
    "hex",
    "id",
    "input",
    "int",
    "isinstance",
    "iter",
    "len",
    "list",
    "map",
    "max",
    "min",
    "next",
    "oct",
    "open",
    "ord",
    "pow",
    "print",
    "range",
    "repr",
    "reversed",
    "round",
    "set",
    "setattr",
    "sorted",
    "str",
    "sum",
    "super",
    "tuple",
    "type",
    "zip",
];

fn is_name_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// The spans of `line`, starting in `state`, and the state the next line starts in.
/// Every character is in exactly one span; spans are in order.
pub fn tokens(line: &str, state: State) -> (Vec<Span>, State) {
    let mut out = Vec::new();
    let end = scan(line, state, &mut |s| out.push(s));
    (out, end)
}

/// The state the line after `line` starts in (what [`tokens`] returns, without the spans).
pub fn end_state(line: &str, state: State) -> State {
    scan(line, state, &mut |_| {})
}

/// The state at the start of each of `lines`.
pub fn states<'a>(lines: impl IntoIterator<Item = &'a str>) -> Vec<State> {
    let mut st = State::Code;
    let mut out = Vec::new();
    for l in lines {
        out.push(st);
        st = end_state(l, st);
    }
    out
}

/// Where a string that starts at `i` (after its prefix and opening quote(s)) ends: the index
/// after the closing quote(s), or `None` if it does not close on this line.
fn close(chars: &[char], mut i: usize, quote: char, triple: bool) -> Option<usize> {
    while i < chars.len() {
        let c = chars[i];
        if c == '\\' {
            i += 2;
            continue;
        }
        if c == quote {
            if !triple {
                return Some(i + 1);
            }
            if chars.get(i + 1) == Some(&quote) && chars.get(i + 2) == Some(&quote) {
                return Some(i + 3);
            }
        }
        i += 1;
    }
    None
}

fn scan(line: &str, state: State, emit: &mut dyn FnMut(Span)) -> State {
    let chars: Vec<char> = line.chars().collect();
    let n = chars.len();
    let mut i = 0;
    let mut plain_from = 0;
    // The keyword just seen, for the name after `def` and `class`.
    let mut after_def = false;
    let put = |emit: &mut dyn FnMut(Span), plain_from: &mut usize, start: usize, end: usize, kind: Tok| {
        if *plain_from < start {
            emit(Span { start: *plain_from, end: start, kind: Tok::Plain });
        }
        emit(Span { start, end, kind });
        *plain_from = end;
    };

    if let State::Triple(q) = state {
        match close(&chars, 0, q, true) {
            Some(e) => {
                put(emit, &mut plain_from, 0, e, Tok::Str);
                i = e;
            }
            None => {
                if n > 0 {
                    put(emit, &mut plain_from, 0, n, Tok::Str);
                }
                return state;
            }
        }
    }

    while i < n {
        let c = chars[i];
        if c == '#' {
            put(emit, &mut plain_from, i, n, Tok::Comment);
            return State::Code;
        }
        // Strings, with an optional prefix (r, b, f, rb, ...).
        let mut q = i;
        while q < n && q - i < 2 && matches!(chars[q], 'r' | 'R' | 'b' | 'B' | 'f' | 'F' | 'u' | 'U') {
            q += 1;
        }
        let starts_word = i == 0 || !is_name_char(chars[i - 1]);
        if q < n && (chars[q] == '"' || chars[q] == '\'') && (q == i || starts_word) {
            let quote = chars[q];
            let triple = chars.get(q + 1) == Some(&quote) && chars.get(q + 2) == Some(&quote);
            let body = if triple { q + 3 } else { q + 1 };
            match close(&chars, body, quote, triple) {
                Some(e) => {
                    put(emit, &mut plain_from, i, e, Tok::Str);
                    i = e;
                    after_def = false;
                    continue;
                }
                None => {
                    put(emit, &mut plain_from, i, n, Tok::Str);
                    // An unclosed one-line string ends with the line (an error Python reports).
                    return if triple { State::Triple(quote) } else { State::Code };
                }
            }
        }
        if c == '@' && chars[..i].iter().all(|c| *c == ' ') {
            let mut e = i + 1;
            while e < n && (is_name_char(chars[e]) || chars[e] == '.') {
                e += 1;
            }
            put(emit, &mut plain_from, i, e, Tok::Decorator);
            i = e;
            continue;
        }
        if (c.is_ascii_digit() || (c == '.' && chars.get(i + 1).is_some_and(char::is_ascii_digit))) && starts_word {
            let hex = c == '0' && matches!(chars.get(i + 1), Some('x' | 'X'));
            let mut e = i + 1;
            while e < n {
                let d = chars[e];
                let exp_sign = (d == '+' || d == '-') && matches!(chars[e - 1], 'e' | 'E') && !hex;
                if d.is_ascii_alphanumeric() || d == '_' || d == '.' || exp_sign {
                    e += 1;
                } else {
                    break;
                }
            }
            put(emit, &mut plain_from, i, e, Tok::Number);
            i = e;
            continue;
        }
        if is_name_char(c) && starts_word {
            let mut e = i + 1;
            while e < n && is_name_char(chars[e]) {
                e += 1;
            }
            let word: alloc::string::String = chars[i..e].iter().collect();
            let after_dot = i > 0 && chars[..i].iter().rev().find(|c| **c != ' ') == Some(&'.');
            let kind = if after_def {
                Some(Tok::Name)
            } else if KEYWORDS.contains(&word.as_str()) {
                Some(Tok::Keyword)
            } else if !after_dot && BUILTINS.contains(&word.as_str()) && chars.get(e) == Some(&'(') {
                Some(Tok::Name)
            } else {
                None
            };
            after_def = word == "def" || word == "class";
            if let Some(k) = kind {
                put(emit, &mut plain_from, i, e, k);
            }
            i = e;
            continue;
        }
        if c != ' ' {
            after_def = false;
        }
        i += 1;
    }
    if plain_from < n {
        emit(Span { start: plain_from, end: n, kind: Tok::Plain });
    }
    State::Code
}

/// `line` with what is inside strings and comments replaced by spaces (same length in
/// characters), so brackets and commas there do not count. Starts in `state`.
pub fn code_only(line: &str, state: State) -> alloc::string::String {
    let (spans, _) = tokens(line, state);
    let mut out = alloc::string::String::with_capacity(line.len());
    let chars: Vec<char> = line.chars().collect();
    for s in spans {
        for &c in &chars[s.start..s.end] {
            out.push(if matches!(s.kind, Tok::Str | Tok::Comment) { ' ' } else { c });
        }
    }
    out
}

/// The kind of the character just before character `col` of `line` (for completion: not
/// inside a string or a comment). At the start of the line, the state it starts in decides.
pub fn kind_at(line: &str, state: State, col: usize) -> Tok {
    if col == 0 {
        return if state == State::Code { Tok::Plain } else { Tok::Str };
    }
    let (spans, _) = tokens(line, state);
    let at = col - 1;
    let Some(s) = spans.iter().find(|s| s.start <= at && at < s.end) else { return Tok::Plain };
    if s.kind != Tok::Str || s.end != col {
        return s.kind;
    }
    // Just after a string that closed, the cursor is outside it.
    let chars: Vec<char> = line.chars().collect();
    let closed = match state {
        State::Triple(q) if s.start == 0 => close(&chars, 0, q, true) == Some(s.end),
        _ => {
            let mut q = s.start;
            while q < s.end && chars[q] != '"' && chars[q] != '\'' {
                q += 1;
            }
            let quote = chars.get(q).copied().unwrap_or('"');
            let triple = chars.get(q + 1) == Some(&quote) && chars.get(q + 2) == Some(&quote);
            close(&chars, if triple { q + 3 } else { q + 1 }, quote, triple) == Some(s.end)
        }
    };
    if closed {
        Tok::Plain
    } else {
        Tok::Str
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::string::String;

    /// The line written back with each span's kind: "K(def) N(f)(x):".
    fn show(line: &str, state: State) -> (String, State) {
        let (spans, end) = tokens(line, state);
        let chars: Vec<char> = line.chars().collect();
        let mut out = String::new();
        let mut at = 0;
        for s in &spans {
            assert_eq!(s.start, at, "spans cover the line in order");
            at = s.end;
            let t: String = chars[s.start..s.end].iter().collect();
            let tag = match s.kind {
                Tok::Plain => {
                    out.push_str(&t);
                    continue;
                }
                Tok::Keyword => "K",
                Tok::Name => "N",
                Tok::Str => "S",
                Tok::Number => "D",
                Tok::Comment => "C",
                Tok::Decorator => "@",
            };
            out.push_str(&alloc::format!("{tag}({t})"));
        }
        assert_eq!(at, chars.len());
        (out, end)
    }

    fn one(line: &str) -> String {
        let (s, end) = show(line, State::Code);
        assert_eq!(end, State::Code, "{line}");
        s
    }

    #[test]
    fn keywords_names_numbers() {
        assert_eq!(one("def area(r):"), "K(def) N(area)(r):");
        assert_eq!(one("    return pi*r**2"), "    K(return) pi*r**D(2)");
        assert_eq!(one("for i in range(10):"), "K(for) i K(in) N(range)(D(10)):");
        assert_eq!(one("x = 1.5e-3 + 0x1F - 2j"), "x = D(1.5e-3) + D(0x1F) - D(2j)");
        assert_eq!(one("class Ball:"), "K(class) N(Ball):");
        assert_eq!(one("if x is None and not y:"), "K(if) x K(is) K(None) K(and) K(not) y:");
        assert_eq!(one("v2 = x2"), "v2 = x2", "digits in names are not numbers");
        assert_eq!(one("range = 3"), "range = D(3)", "a builtin only as a call");
        assert_eq!(one("a.print(1)"), "a.print(D(1))", "a method, not the builtin");
        assert_eq!(one("x = .5"), "x = D(.5)");
    }

    #[test]
    fn strings_comments_decorators() {
        assert_eq!(one("print(\"a # b\")  # c"), "N(print)(S(\"a # b\"))  C(# c)");
        assert_eq!(one("s = 'it\\'s' + \"q\\\"\""), "s = S('it\\'s') + S(\"q\\\"\")");
        assert_eq!(one("p = r\"\\d+\" + f'{x}'"), "p = S(r\"\\d+\") + S(f'{x}')");
        assert_eq!(one("@export"), "@(@export)");
        assert_eq!(one("  @prisme.export"), "  @(@prisme.export)");
        assert_eq!(one("x = a @ b"), "x = a @ b", "matrix product, not a decorator");
        assert_eq!(one("# def f(): 'x'"), "C(# def f(): 'x')");
        assert_eq!(one("s = \"open"), "s = S(\"open)", "unclosed: the line ends it");
        assert_eq!(one("brief = 2"), "brief = D(2)", "no string prefix inside a name");
    }

    #[test]
    fn triple_strings_span_lines() {
        let (a, st) = show("doc = \"\"\"Area of", State::Code);
        assert_eq!(a, "doc = S(\"\"\"Area of)");
        assert_eq!(st, State::Triple('"'));
        let (b, st) = show("a circle # not a comment ' \"", st);
        assert_eq!(b, "S(a circle # not a comment ' \")");
        assert_eq!(st, State::Triple('"'));
        let (c, st) = show("r.\"\"\" + 'x'  # done", st);
        assert_eq!(c, "S(r.\"\"\") + S('x')  C(# done)");
        assert_eq!(st, State::Code);
        assert_eq!(one("'''one line''' if x else 2"), "S('''one line''') K(if) x K(else) D(2)");
        let (e, st) = show("", State::Triple('\''));
        assert_eq!((e.as_str(), st), ("", State::Triple('\'')), "empty lines stay inside");
        assert_eq!(
            states(["x = '''", "a", "'''", "y"]),
            [State::Code, State::Triple('\''), State::Triple('\''), State::Code]
        );
        assert_eq!(end_state("s = '''a\\'''", State::Code), State::Triple('\''), "an escaped quote does not close");
    }

    #[test]
    fn code_only_and_kind_at() {
        assert_eq!(code_only("f(\"a,(\", b) # )", State::Code), "f(     , b)    ");
        assert_eq!(kind_at("x = \"ab", State::Code, 7), Tok::Str);
        assert_eq!(kind_at("x = \"ab\"", State::Code, 8), Tok::Plain, "after the closing quote");
        assert_eq!(kind_at("x = 1 # pr", State::Code, 10), Tok::Comment);
        assert_eq!(kind_at("pr", State::Code, 2), Tok::Plain);
        assert_eq!(kind_at("abc", State::Triple('"'), 2), Tok::Str);
    }
}
