//! The Toolbox of a Python session: the language and the maths, the modules this interpreter
//! can import, and what the imported ones hold.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use prisme_ui::toolbox::{Line, Toolbox};

use crate::Python;

/// What a module is for, for the help line.
fn about(module: &str) -> &'static str {
    match module {
        "prisme" => "the calculator: CAS, Calc, Home variables",
        "math" => "real functions and constants",
        "cmath" => "complex functions",
        "random" => "random numbers",
        "time" => "clock, sleep",
        "datetime" => "dates and durations",
        "statistics" => "mean, median, deviation",
        "fractions" => "exact fractions",
        "decimal" => "exact decimals",
        "itertools" => "combinations, products, chains",
        "functools" => "reduce, partial",
        "collections" => "deque, namedtuple, OrderedDict",
        "heapq" => "priority queue",
        "bisect" => "search in a sorted list",
        "array" => "compact arrays of numbers",
        "struct" => "numbers to and from bytes",
        "json" => "read and write JSON",
        "re" => "text patterns",
        "string" => "letters, digits, templates",
        "os" => "files and folders",
        "sys" => "the interpreter",
        _ => "module",
    }
}

fn items(prefix: &str, names: &[String]) -> Vec<Line> {
    names
        .iter()
        .map(|n| {
            let code = format!("{prefix}{n}");
            Line::item(n, &code, format!("inserts {code}"))
        })
        .collect()
}

/// The Toolbox for this session as it is now.
pub fn toolbox(python: &mut dyn Python) -> Toolbox {
    let n = python.names();
    let import = n
        .available
        .iter()
        .map(|m| Line::item(m, &format!("import {m}"), format!("import {m}: {}", about(m))))
        .collect();
    let mut modules: Vec<Line> =
        n.imported.iter().map(|(name, holds)| Line::menu(name, items(&format!("{name}."), holds))).collect();
    if !n.defined.is_empty() {
        modules.push(Line::menu("Defined here", items("", &n.defined)));
    }
    Toolbox::python().with_tab("Import", import).with_tab("Module", modules)
}
