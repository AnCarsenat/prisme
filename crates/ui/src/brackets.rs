//! What the bracket key does, the same in every text entry (Calc, CAS, Sheet, Graph, forms,
//! the Python line, the Editor and the Program app).
//!
//! The owner's rule: *when a bracket is left open, the bracket key closes it*. So the key:
//! - **steps over** the `)` right of the cursor, when a bracket is open before the cursor and
//!   what comes before ends a value (`(1|)` → `(1)|`);
//! - **closes** (types `)`) when a `(` before the cursor has no `)` on the line and the cursor
//!   is after a value or right after a `(` (`(x^2+1|` → `(x^2+1)`, `(|` → `()`);
//! - otherwise **opens a pair** `()` with the cursor inside, as it always did: on a balanced
//!   line, and after a longer name (`sin|`: a call), an operator or a comma (a group).
//!
//! "The line" is the logical line: in code, brackets go on over several lines
//! (`f(1,` / `  2|`), so the text from where the statement starts counts. Brackets inside
//! strings (`"..."`) and, for Python, comments (`# ...`) don't count; inside a string or a
//! comment the key just types its pair.

use alloc::vec::Vec;

use crate::pysyntax::{self, State, Tok};

/// What the bracket key should do at the cursor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BracketKey {
    /// Type `()` with the cursor between.
    Pair,
    /// Type `)`.
    Close,
    /// Move the cursor over the `)` right of it.
    StepOver,
}

/// How strings and comments are told apart from code.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Syntax {
    /// Math and commands: `"..."` is a string, no comments.
    #[default]
    Plain,
    /// Python: its strings (`'...'`, `"..."`, triple-quoted over lines) and `#` comments.
    Python,
}

/// The bracket key on a one-line entry: `text`, the cursor at byte `cursor`.
pub fn on_line(text: &str, cursor: usize, syntax: Syntax) -> BracketKey {
    let col = text[..cursor.min(text.len())].chars().count();
    on_lines(&[text], 0, col, syntax)
}

/// The bracket key in multi-line text: the cursor on line `row`, at character `col`.
pub fn on_lines<S: AsRef<str>>(lines: &[S], row: usize, col: usize, syntax: Syntax) -> BracketKey {
    if lines.is_empty() {
        return BracketKey::Pair;
    }
    let row = row.min(lines.len() - 1);
    // Each line as code only: a string's characters become '0' (a string is a value), a
    // comment's spaces. Lines after the cursor's are masked only as needed.
    let mut state = State::Code;
    let mut masked: Vec<Vec<char>> = Vec::with_capacity(row + 1);
    for (i, l) in lines.iter().enumerate().take(row + 1) {
        let l = l.as_ref();
        if i == row && in_string(l, col, state, syntax) {
            return BracketKey::Pair;
        }
        masked.push(mask(l, &mut state, syntax));
    }
    // Where the statement starts: the last line that begins with no bracket open.
    let mut start = 0;
    let mut depth = 0usize;
    for (i, m) in masked.iter().enumerate().take(row) {
        depth = open_after(depth, m.iter().copied());
        if depth == 0 {
            start = i + 1;
        }
    }
    let cur = &masked[row];
    let col = col.min(cur.len());
    let mut before: Vec<char> = Vec::new();
    for m in &masked[start..row] {
        before.extend_from_slice(m);
        before.push(' ');
    }
    before.extend_from_slice(&cur[..col]);
    let open = open_after(0, before.iter().copied());
    if open == 0 {
        return BracketKey::Pair;
    }
    let last = before.iter().rev().copied().find(|c| !c.is_whitespace());
    let value = crate::input::ends_with_value(before.iter().rev().copied().skip_while(|c| c.is_whitespace()));
    if value && cur.get(col) == Some(&')') {
        return BracketKey::StepOver;
    }
    // Are all the brackets open before the cursor closed after it (on this line, or the lines
    // the statement goes on over)?
    let (mut closed, mut inner) = (0usize, 0usize);
    let mut count = |chars: &[char]| {
        for &c in chars {
            match c {
                '(' => inner += 1,
                ')' if inner > 0 => inner -= 1,
                ')' => closed += 1,
                _ => {}
            }
        }
        closed
    };
    let mut done = count(&cur[col..]);
    for l in lines.iter().skip(row + 1) {
        if done >= open {
            break;
        }
        done = count(&mask(l.as_ref(), &mut state, syntax));
    }
    let closed = done;
    if closed < open && (value || last == Some('(')) {
        BracketKey::Close
    } else {
        BracketKey::Pair
    }
}

/// Brackets still open after `chars`, starting with `depth` open (a stray `)` closes nothing).
fn open_after(depth: usize, chars: impl Iterator<Item = char>) -> usize {
    chars.fold(depth, |d, c| match c {
        '(' => d + 1,
        ')' => d.saturating_sub(1),
        _ => d,
    })
}

/// True when character `col` of `line` is inside a string or a comment.
fn in_string(line: &str, col: usize, state: State, syntax: Syntax) -> bool {
    match syntax {
        Syntax::Python => matches!(pysyntax::kind_at(line, state, col), Tok::Str | Tok::Comment),
        Syntax::Plain => line.chars().take(col).filter(|c| *c == '"').count() % 2 == 1,
    }
}

/// `line` with strings as '0's and comments as spaces; `state` goes on to the next line.
fn mask(line: &str, state: &mut State, syntax: Syntax) -> Vec<char> {
    let chars: Vec<char> = line.chars().collect();
    match syntax {
        Syntax::Python => {
            let (spans, next) = pysyntax::tokens(line, *state);
            *state = next;
            let mut out = chars.clone();
            for s in spans {
                let to = match s.kind {
                    Tok::Str => '0',
                    Tok::Comment => ' ',
                    _ => continue,
                };
                out[s.start..s.end].iter_mut().for_each(|c| *c = to);
            }
            out
        }
        Syntax::Plain => {
            let mut quoted = false;
            chars
                .into_iter()
                .map(|c| {
                    if c == '"' {
                        quoted = !quoted;
                        '0'
                    } else if quoted {
                        '0'
                    } else {
                        c
                    }
                })
                .collect()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::string::String;
    use BracketKey::*;

    /// The key at the `|` in `s`.
    fn at(s: &str, syntax: Syntax) -> BracketKey {
        let lines: Vec<&str> = s.split('\n').collect();
        let row = lines.iter().position(|l| l.contains('|')).expect("a cursor");
        let col = lines[row].find('|').unwrap();
        let clean: Vec<String> = lines.iter().map(|l| l.replace('|', "")).collect();
        on_lines(&clean, row, col, syntax)
    }

    fn plain(s: &str) -> BracketKey {
        at(s, Syntax::Plain)
    }

    fn py(s: &str) -> BracketKey {
        at(s, Syntax::Python)
    }

    #[test]
    fn balanced_lines_open_a_pair() {
        assert_eq!(plain("|"), Pair);
        assert_eq!(plain("()|"), Pair);
        assert_eq!(plain("(|)"), Pair, "an empty pair nests another");
        assert_eq!(plain("2*(3+4)|"), Pair);
        assert_eq!(plain("(1|+2)"), Pair, "closed later on the line");
    }

    #[test]
    fn an_open_bracket_is_closed() {
        assert_eq!(plain("(|"), Close, "the owner's case: ()| then Backspace");
        assert_eq!(plain("(x^2+1|"), Close);
        assert_eq!(plain("(2x|"), Close, "a one-letter variable is a value");
        assert_eq!(plain("((1+2)|"), Close, "nested: the outer one");
        assert_eq!(plain("((|)"), Close, "one of two left open");
        assert_eq!(plain("(1 |"), Close, "spaces before the cursor don't matter");
    }

    #[test]
    fn calls_and_groups_still_open() {
        assert_eq!(plain("diff(sin|"), Pair, "after a name: a call");
        assert_eq!(plain("2*(3+|"), Pair, "after an operator: a group");
        assert_eq!(plain("f(1,|"), Pair, "after a comma");
    }

    #[test]
    fn steps_over_a_closing_bracket() {
        assert_eq!(plain("(1|)"), StepOver);
        assert_eq!(plain("f(x|)"), StepOver);
        assert_eq!(plain("(|)"), Pair, "not after an opening bracket");
        assert_eq!(plain("1|)"), Pair, "nothing open");
    }

    #[test]
    fn strings_dont_count() {
        assert_eq!(plain("\"(\"|"), Pair, "a ( in a string");
        assert_eq!(plain("(\"a)\"|"), Close, "a ) in a string closes nothing; a string is a value");
        assert_eq!(plain("(\"a|\""), Pair, "inside a string: a pair");
        assert_eq!(py("print('(' |"), Close);
        assert_eq!(py("s = '(' |"), Pair);
        assert_eq!(py("x = 1 # (|"), Pair, "in a comment");
        assert_eq!(py("f(a # )\n  , b|"), Close, "a ) in a comment closes nothing");
        assert_eq!(py("s = \"\"\"(\n)|"), Pair, "inside a triple-quoted string");
    }

    #[test]
    fn code_over_several_lines() {
        assert_eq!(py("x = f(1,\n      2|"), Close, "the statement goes on");
        assert_eq!(py("x = f(1,\n      2|\n      3)"), Pair, "closed on a later line");
        assert_eq!(py("x = (1)\ny = (2|"), Close);
        assert_eq!(py("x = (1\ny = 2|"), Close, "an unclosed line above: still open (Python agrees)");
        assert_eq!(py("x = (1)\ny = 2|"), Pair, "a statement of its own");
        assert_eq!(py("(|"), Close);
        assert_eq!(py("print(len|"), Pair, "a call");
    }
}
