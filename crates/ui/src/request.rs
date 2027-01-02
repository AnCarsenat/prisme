//! Requests one app sends another through the host: the **app commands** Calc and the CAS run
//! when a line is one of them, `graph(x^2)`, `stats(L1)`, `sheet([[1,2],[3,4]])`.
//!
//! The app that runs the command makes a [`Request`] and returns [`crate::AppAction::Request`];
//! the host takes it ([`crate::App::take_request`]), opens the target app (the one kept with
//! its data, else a new one), gives it the request ([`crate::App::receive`]) and tells the first
//! app what came of it ([`crate::App::answered`]): a short line for its history. When the target
//! accepts, the host switches to it; when it refuses, or exam mode blocks it, the first app
//! stays on screen with the error in its history.
//!
//! The commands' names are reserved in Calc and the CAS ([`COMMANDS`]): a whole line that
//! calls one is never given to the maths engine (Giac's graph-theory `graph` is out of reach
//! from the CAS line), nor to a program's function of that name.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

/// What an app asks of another.
#[derive(Clone, Debug, PartialEq)]
pub enum Request {
    /// Equations for Graph's Symb view, as typed there (`x^2`, `y=sin(x)`, `r=2cos(3t)`,
    /// `(cos(t),sin(t))`, `x^2+y^2=16`); Graph then shows its Plot view.
    Graph(Vec<String>),
    /// Data for Stats: one list (1Var, into D1) or two (2Var, x into C1 and y into C2); Stats
    /// then shows its Plot view.
    Stats(Vec<Vec<f64>>),
    /// Numbers for Sheet, as rows (a list is one column); put in the first empty columns.
    Sheet(Vec<Vec<f64>>),
}

impl Request {
    /// The app it goes to, as the Application Library names it.
    pub fn app(&self) -> &'static str {
        match self {
            Request::Graph(_) => "Graph",
            Request::Stats(_) => "Stats",
            Request::Sheet(_) => "Sheet",
        }
    }
}

/// The app commands; the catalog documents them ([`crate::catalog::Where::App`]).
pub const COMMANDS: [&str; 3] = ["graph", "stats", "sheet"];

/// Whether `name` is an app command.
pub fn is_command(name: &str) -> bool {
    COMMANDS.contains(&name)
}

/// The index of the bracket closing the one at `open`.
fn closing(s: &str, open: usize) -> Option<usize> {
    let mut depth = 0i32;
    for (i, c) in s[open..].char_indices() {
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => {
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

/// `s` split at the commas outside brackets, each part trimmed; none when `s` is blank.
pub fn split_top(s: &str) -> Vec<String> {
    if s.trim().is_empty() {
        return Vec::new();
    }
    let (mut out, mut depth, mut from) = (Vec::new(), 0i32, 0);
    for (i, c) in s.char_indices() {
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            ',' if depth == 0 => {
                out.push(s[from..i].trim().to_string());
                from = i + 1;
            }
            _ => {}
        }
    }
    out.push(s[from..].trim().to_string());
    out
}

/// A line that is one call and nothing else, `name(a, b)`: its name and its arguments as
/// written. `2graph(x)` or `graph(x)+1` are not.
pub fn whole_call(line: &str) -> Option<(&str, Vec<String>)> {
    let s = line.trim();
    let end = s.find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))?;
    let name = &s[..end];
    if name.is_empty() || name.as_bytes()[0].is_ascii_digit() {
        return None;
    }
    let open = end + (s[end..].len() - s[end..].trim_start().len());
    if !s[open..].starts_with('(') {
        return None;
    }
    let close = closing(s, open)?;
    (close == s.len() - 1).then(|| (name, split_top(&s[open + 1..close])))
}

/// The app command on this line, if it is one: its name and arguments.
pub fn command(line: &str) -> Option<(&str, Vec<String>)> {
    whole_call(line).filter(|(n, _)| is_command(n))
}

/// Numbers written as a list or a matrix: `{1,2,3}`, `[1,2,3]`, `[[1,2],[3,4]]`, each item
/// worked out by `eval`: the rows (a list is one), and whether it was a matrix.
pub fn numbers(s: &str, eval: &mut dyn FnMut(&str) -> Result<f64, String>) -> Result<(Vec<Vec<f64>>, bool), String> {
    let s = s.trim();
    let inner = s
        .strip_prefix('[')
        .and_then(|r| r.strip_suffix(']'))
        .or_else(|| s.strip_prefix('{').and_then(|r| r.strip_suffix('}')))
        .filter(|_| closing(s, 0) == Some(s.len() - 1))
        .ok_or_else(|| format!("{s} is not a list: [1,2,3], {{1,2,3}} or L1"))?;
    let items = split_top(inner);
    let nested = items.first().is_some_and(|i| i.starts_with('[') || i.starts_with('{'));
    if !nested {
        return Ok((alloc::vec![items.iter().map(|i| eval(i)).collect::<Result<Vec<f64>, String>>()?], false));
    }
    let mut rows = Vec::new();
    for item in &items {
        match numbers(item, eval)? {
            (mut r, false) => rows.push(r.remove(0)),
            (_, true) => return Err(format!("{s}: a matrix has rows of numbers")),
        }
    }
    if rows.iter().any(|r| r.len() != rows[0].len()) {
        return Err(format!("{s}: the rows have different lengths"));
    }
    Ok((rows, true))
}

/// A list or a matrix given to an app command: `L1` or `M2` (the Matrices app's), or written
/// out ([`numbers`]). The rows, and whether it is a matrix.
pub fn data_arg(
    arg: &str,
    sys: &crate::System,
    eval: &mut dyn FnMut(&str) -> Result<f64, String>,
) -> Result<(Vec<Vec<f64>>, bool), String> {
    let arg = arg.trim();
    match crate::data::parse_name(arg) {
        Some((false, k)) if sys.lists[k].is_empty() => Err(format!("{arg} is empty")),
        Some((false, k)) => Ok((alloc::vec![sys.lists[k].clone()], false)),
        Some((true, k)) if sys.matrices[k].is_empty() => Err(format!("{arg} is empty")),
        Some((true, k)) => {
            let m = &sys.matrices[k];
            Ok((m.cells.chunks(m.cols.max(1)).map(<[f64]>::to_vec).collect(), true))
        }
        None => numbers(arg, eval),
    }
}

/// An equation for Graph as typed in a command: quotes around it are dropped (`"x^2"`, as
/// Python gives it).
pub fn unquote(arg: &str) -> &str {
    let a = arg.trim();
    ['"', '\''].into_iter().find_map(|q| a.strip_prefix(q).and_then(|r| r.strip_suffix(q))).map_or(a, str::trim)
}

/// The request an app command asks for: `name` one of [`COMMANDS`], `args` as written.
/// `eval` works out a number (an item of a list), `equation` turns an argument of `graph`
/// into what Graph reads (the CAS works it out first: `graph(diff(x^3))`).
pub fn request(
    name: &str,
    args: &[String],
    sys: &crate::System,
    eval: &mut dyn FnMut(&str) -> Result<f64, String>,
    equation: &mut dyn FnMut(&str) -> Result<String, String>,
) -> Result<Request, String> {
    match name {
        "graph" if args.is_empty() => Err("graph: give an equation, graph(x^2)".into()),
        "graph" => {
            let eqs = args.iter().map(|a| equation(unquote(a))).collect::<Result<Vec<_>, _>>()?;
            Ok(Request::Graph(eqs))
        }
        "stats" => {
            if !(1..=2).contains(&args.len()) {
                return Err("stats: one list (1Var) or two (2Var), stats(L1) or stats(L1, L2)".into());
            }
            let mut cols = Vec::new();
            for a in args {
                match data_arg(a, sys, eval)? {
                    (mut rows, false) => cols.push(rows.remove(0)),
                    (_, true) => return Err(format!("stats: {a} is a matrix; give lists")),
                }
            }
            Ok(Request::Stats(cols))
        }
        "sheet" => match args {
            [a] => Ok(Request::Sheet(data_arg(a, sys, eval)?.0)),
            _ => Err("sheet: one list or matrix, sheet(L1) or sheet([[1,2],[3,4]])".into()),
        },
        _ => Err(format!("{name} is not an app command")),
    }
}

/// A number as the history shows it in a list: at most 6 significant digits.
fn short(v: f64) -> String {
    let s = format!("{v}");
    if s.len() <= 8 {
        return s;
    }
    format!("{v:.6e}").replace('e', "E")
}

/// A list or a matrix as text, `[1, 2.5, 3]` or `[[1, 2], [3, 4]]`, for a history line.
pub fn show_rows(rows: &[Vec<f64>], matrix: bool) -> String {
    let row = |r: &Vec<f64>| format!("[{}]", r.iter().map(|v| short(*v)).collect::<Vec<_>>().join(", "));
    if matrix {
        format!("[{}]", rows.iter().map(row).collect::<Vec<_>>().join(", "))
    } else {
        rows.first().map(row).unwrap_or_else(|| "[]".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whole_calls_only() {
        assert_eq!(whole_call("graph(x^2)"), Some(("graph", alloc::vec!["x^2".to_string()])));
        assert_eq!(
            whole_call(" graph (sin(x), (cos(t),sin(t)) ) "),
            Some(("graph", alloc::vec!["sin(x)".to_string(), "(cos(t),sin(t))".to_string()]))
        );
        assert_eq!(whole_call("graph()"), Some(("graph", Vec::new())));
        assert_eq!(whole_call("graph(x)+1"), None);
        assert_eq!(whole_call("2graph(x)"), None);
        assert_eq!(whole_call("graph(x"), None);
        assert_eq!(whole_call("graph"), None);
        assert!(command("sin(2)").is_none(), "only the app commands");
        assert!(command("stats([1,2])").is_some());
    }

    #[test]
    fn requests_from_arguments() {
        let sys = crate::System::default();
        let mut eval = |s: &str| s.trim().parse::<f64>().map_err(|_| format!("bad {s}"));
        let mut eq = |s: &str| Ok::<String, String>(s.into());
        let args = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<String>>();
        let r = request("graph", &args(&["x^2", "\"y=sin(x)\""]), &sys, &mut eval, &mut eq);
        assert_eq!(r, Ok(Request::Graph(alloc::vec!["x^2".into(), "y=sin(x)".into()])));
        assert!(request("graph", &[], &sys, &mut eval, &mut eq).is_err());
        let r = request("stats", &args(&["{1,2}", "[3,4]"]), &sys, &mut eval, &mut eq);
        assert_eq!(r, Ok(Request::Stats(alloc::vec![alloc::vec![1.0, 2.0], alloc::vec![3.0, 4.0]])));
        assert!(request("stats", &args(&["[[1]]"]), &sys, &mut eval, &mut eq).unwrap_err().contains("matrix"));
        assert!(request("stats", &args(&["[1]", "[2]", "[3]"]), &sys, &mut eval, &mut eq).is_err());
        let r = request("sheet", &args(&["[[1,2],[3,4]]"]), &sys, &mut eval, &mut eq);
        assert_eq!(r.unwrap().app(), "Sheet");
        assert_eq!(unquote(" 'x' "), "x");
    }

    #[test]
    fn the_catalog_documents_every_command() {
        for n in COMMANDS {
            let d = crate::catalog::lookup(n).unwrap();
            assert_eq!(d.at, crate::catalog::Where::App, "{n}");
        }
        let app = crate::catalog::DOCS.iter().filter(|d| d.at == crate::catalog::Where::App).count();
        assert_eq!(app, COMMANDS.len());
        let names: Vec<_> = crate::catalog::complete("gr", false).iter().map(|d| d.name).collect();
        assert_eq!(names, ["graph"], "offered in Calc too");
    }

    #[test]
    fn lists_and_matrices() {
        let mut eval = |s: &str| s.trim().parse::<f64>().map_err(|_| format!("bad {s}"));
        assert_eq!(numbers("{1, 2,3}", &mut eval), Ok((alloc::vec![alloc::vec![1.0, 2.0, 3.0]], false)));
        assert_eq!(
            numbers("[[1,2],[3,4]]", &mut eval),
            Ok((alloc::vec![alloc::vec![1.0, 2.0], alloc::vec![3.0, 4.0]], true))
        );
        assert!(numbers("[[1,2],[3]]", &mut eval).unwrap_err().contains("different lengths"));
        assert!(numbers("x", &mut eval).unwrap_err().contains("not a list"));
        assert!(numbers("[1]+[2]", &mut eval).unwrap_err().contains("not a list"));
        assert_eq!(numbers("[1,z]", &mut eval), Err("bad z".into()));
        assert_eq!(show_rows(&[alloc::vec![1.0, 2.5]], false), "[1, 2.5]");
        let mut sys = crate::System::default();
        sys.lists[1] = alloc::vec![4.0, 5.0];
        sys.matrices[2] = crate::data::Matrix::from_rows(&[&[1.0, 2.0], &[3.0, 4.0]]);
        assert_eq!(data_arg("L1", &sys, &mut eval), Ok((alloc::vec![alloc::vec![4.0, 5.0]], false)));
        assert_eq!(data_arg("M2", &sys, &mut eval).unwrap().0.len(), 2);
        assert_eq!(data_arg("L3", &sys, &mut eval), Err("L3 is empty".into()));
        assert_eq!(show_rows(&[alloc::vec![1.0], alloc::vec![2.0]], true), "[[1], [2]]");
    }
}
