//! The real interpreter. On desktops (CI included) `python3` is there; under qemu-arm there is
//! no ARM interpreter, so these run on the host only.
#![cfg(not(target_arch = "arm"))]

use std::time::Duration;

use prisme_cas::{Cas, Settings};
use prisme_python::process::Process;
use prisme_python::{Host, Live, Python, Services};
use prisme_ui::data::Matrix;
use prisme_ui::{Angle, System};

/// An error in CPython's words: MicroPython, the calculator's interpreter, says "isn't defined"
/// and "divide by zero" where CPython says "is not defined" and "division by zero".
fn cpython_words(e: &str) -> String {
    e.replace("isn't defined", "is not defined").replace("divide by zero", "division by zero")
}

/// For scripts that do not use `prisme`.
struct Nothing;
impl Host for Nothing {
    fn call(&mut self, verb: &str, _: &str) -> Result<String, String> {
        Err(format!("{verb}: not expected"))
    }
}

/// Answers with the command it got, and how it was asked.
struct EchoCas;
impl Cas for EchoCas {
    fn eval(&mut self, input: &str, s: Settings) -> Result<String, String> {
        if input == "bad(" {
            return Err("syntax error\nline 1".into());
        }
        if input == "slow" {
            std::thread::sleep(Duration::from_millis(700));
        }
        Ok(format!("<{input}>{}{}", if s.degrees { " deg" } else { "" }, if s.approx { " approx" } else { "" }))
    }
    fn name(&self) -> String {
        "echo".into()
    }
}

fn with(p: &mut Process, sys: &mut System, code: &str) -> prisme_python::Output {
    p.run(code, &mut Services { cas: &mut EchoCas, sys })
}

fn ok(p: &mut Process, code: &str) -> String {
    let out = p.run(code, &mut Nothing);
    assert_eq!(out.error, None, "{code}");
    out.text
}

#[test]
fn expressions_print_their_value() {
    let mut p = Process::new();
    assert_eq!(ok(&mut p, "1+1"), "2\n");
    assert_eq!(ok(&mut p, "x = 6*7"), "");
    assert_eq!(ok(&mut p, "x"), "42\n");
}

#[test]
fn session_keeps_variables_and_imports_until_restart() {
    let mut p = Process::new();
    ok(&mut p, "import math\nr = 2");
    assert_eq!(ok(&mut p, "print(round(math.pi * r**2, 3))"), "12.566\n");
    p.restart();
    assert!(p.run("r", &mut Nothing).error.unwrap().starts_with("NameError"));
}

#[test]
fn blocks_and_functions() {
    let mut p = Process::new();
    ok(&mut p, "def sq(n):\n    return n*n\n");
    assert_eq!(ok(&mut p, "for i in range(3):\n    print(sq(i))\n"), "0\n1\n4\n");
}

#[test]
fn errors_are_one_line() {
    let mut p = Process::new();
    assert_eq!(
        p.run("1/0", &mut Nothing).error.map(|e| cpython_words(&e)).as_deref(),
        Some("ZeroDivisionError: division by zero")
    );
    let out = p.run("print('before')\nnope", &mut Nothing);
    assert_eq!(out.text, "before\n");
    assert!(out.error.unwrap().starts_with("NameError"));
    assert!(p.run("def (", &mut Nothing).error.unwrap().starts_with("SyntaxError"));
}

#[test]
fn unfinished_last_line_is_kept() {
    let mut p = Process::new();
    assert_eq!(ok(&mut p, "print('a', end='')"), "a");
}

#[test]
fn input_outside_the_python_app_is_refused_not_hanging() {
    let mut p = Process::with_limit(Duration::from_secs(5));
    let mut s = System::default();
    let out = with(&mut p, &mut s, "input('x? ')");
    assert_eq!(out.error.as_deref(), Some("ValueError: the screen, the keys and input() work in the Python app"));
    assert_eq!(with(&mut p, &mut s, "import prisme\nprisme.circle(1, 2, 3)").error, None, "drawing waits for show");
    assert!(with(&mut p, &mut s, "prisme.pixel(0, 0)\nprisme.show()")
        .error
        .unwrap()
        .contains("work in the Python app"));
}

#[test]
fn endless_loop_is_stopped_and_session_restarts() {
    let mut p = Process::with_limit(Duration::from_millis(500));
    ok(&mut p, "k = 1");
    assert!(p.run("while True: pass", &mut Nothing).error.unwrap().starts_with("stopped after"));
    assert!(p.run("k", &mut Nothing).error.unwrap().starts_with("NameError"));
    assert_eq!(ok(&mut p, "2**10"), "1024\n");
}

#[test]
fn math_is_ready_like_on_a_calculator() {
    let mut p = Process::new();
    assert_eq!(ok(&mut p, "sin(pi/2), sqrt(16), round(ln(e), 6)"), "(1.0, 4.0, 1.0)\n");
}

#[test]
fn version() {
    let name = Process::new().name();
    // CPython on a desktop, MicroPython (ADR-0015) as on the calculator.
    assert!(name.starts_with("Python 3.") || name.starts_with("MicroPython 1."), "{name}");
}

#[test]
fn scripts_use_the_cas_and_the_calculator() {
    let mut p = Process::new();
    let mut s = System { angle: Angle::Deg, ..System::default() };
    assert_eq!(
        with(&mut p, &mut s, "from prisme import *\ncas('factor(x^2-1)')\nprint(cas('1/3'))").text,
        "<1/3> deg\n"
    );
    assert_eq!(with(&mut p, &mut s, "print('a', end=''); print(cas('1/3', approx=True))").text, "a<1/3> deg approx\n");
    assert_eq!(with(&mut p, &mut s, "print(round(calc('sin(30)'), 12), angle())").text, "0.5 deg\n");
    // Errors are Python exceptions, on one line, and the session goes on.
    let out = with(&mut p, &mut s, "cas('bad(')");
    assert_eq!(out.error.as_deref(), Some("ValueError: syntax error line 1"));
    assert_eq!(
        with(&mut p, &mut s, "try:\n    calc('1/0')\nexcept ValueError as e:\n    print(e)").text,
        "Division by 0 or overflow\n"
    );
    assert_eq!(with(&mut p, &mut s, "1+1").text, "2\n");
}

#[test]
fn scripts_share_the_home_variables() {
    let mut p = Process::new();
    let mut s = System::default();
    s.vars[0] = Some(0.1);
    let code = "import prisme\nv = prisme.vars\nv['B'] = v['A'] * 3\nprint(v['B'] == 0.1*3, 'A' in v, 'C' in v, len(v), v.keys())";
    assert_eq!(with(&mut p, &mut s, code).text, "True True False 2 ['A', 'B']\n");
    assert_eq!(s.var("B"), Some(0.1 * 3.0), "every digit is kept");
    assert_eq!(with(&mut p, &mut s, "del v['A']\nv['C'] = 1e-300").error, None);
    assert_eq!(s.vars_set(), [("B".to_string(), 0.1 * 3.0), ("C".to_string(), 1e-300)]);
    assert_eq!(with(&mut p, &mut s, "v['A']").error.as_deref(), Some("KeyError: 'A'"));
    for bad in ["v['E'] = 1", "v['A'] = float('nan')", "v['xy'] = 1", "v['A B'] = 1"] {
        assert!(with(&mut p, &mut s, bad).error.unwrap().starts_with("ValueError"), "{bad}");
    }
    assert_eq!(s.var("A"), None);
}

#[test]
fn scripts_share_the_lists_and_matrices() {
    let mut p = Process::new();
    let mut s = System::default();
    s.lists[1] = vec![0.1, 2.0, 3.5];
    s.matrices[1] = Matrix::from_rows(&[&[1.0, 2.0], &[3.0, 4.0]]);
    let code = "from prisme import *\nprint(lists['L1'], matrices['M1'], 'L1' in lists, 'L2' in lists, list(matrices), len(lists))";
    assert_eq!(with(&mut p, &mut s, code).text, "[0.1, 2.0, 3.5] [[1.0, 2.0], [3.0, 4.0]] True False ['M1'] 1\n");
    // Any iterable of numbers; every digit is kept.
    let code = "lists['L2'] = (x / 10 for x in range(3))\nlists['L0'] = [True, 7, 1e-300]\nmatrices['M2'] = [[0.1, 2], (3, -4.5)]\ndel lists['L1']";
    assert_eq!(with(&mut p, &mut s, code).error, None);
    assert_eq!(s.lists[2], [0.0, 0.1, 0.2]);
    assert_eq!(s.lists[0], [1.0, 7.0, 1e-300]);
    assert!(s.lists[1].is_empty());
    assert_eq!(s.matrices[2], Matrix::from_rows(&[&[0.1, 2.0], &[3.0, -4.5]]));
    assert_eq!(
        with(&mut p, &mut s, "print(sorted(lists), matrices)").text,
        "['L0', 'L2'] {'M1': [[1.0, 2.0], [3.0, 4.0]], 'M2': [[0.1, 2.0], [3.0, -4.5]]}\n"
    );
    assert_eq!(with(&mut p, &mut s, "lists['L1']").error.as_deref(), Some("KeyError: 'L1'"));
    assert_eq!(with(&mut p, &mut s, "matrices['M5']").error.as_deref(), Some("KeyError: 'M5'"));
    for bad in [
        "lists['M1'] = [1]",
        "lists['L10'] = [1]",
        "matrices['L1'] = [[1]]",
        "matrices['m1']",
        "lists[1]",
        "lists['L3'] = [1, float('nan')]",
        "lists['L3'] = [float('inf')]",
        "lists['L3'] = [1j]",
        "matrices['M3'] = [[1, 2], [3]]",
        "matrices['M3'] = [[]]",
        "lists['L3'] = [0] * 10001",
    ] {
        let err = with(&mut p, &mut s, bad).error.unwrap();
        assert!(err.starts_with("ValueError"), "{bad}: {err}");
    }
    assert!(with(&mut p, &mut s, "lists['L3'] = ['1']").error.unwrap().starts_with("TypeError"));
    assert!(s.lists[3].is_empty() && s.matrices[3].is_empty(), "nothing was stored");
    // Emptying is deleting.
    assert_eq!(
        with(&mut p, &mut s, "lists['L0'] = []\nmatrices['M1'] = []\nprint(list(lists), list(matrices))").text,
        "['L2'] ['M2']\n"
    );
}

#[test]
fn the_data_example_in_the_guide_runs() {
    let doc = include_str!("../../../docs/PYTHON.md");
    let example = doc
        .split("```python\n")
        .skip(1)
        .map(|b| b.split("```").next().unwrap())
        .find(|b| b.contains("lists["))
        .unwrap();
    let mut p = Process::new();
    let mut s = System::default();
    s.lists[1] = vec![2.0, 4.0, 9.0];
    let out = with(&mut p, &mut s, example);
    assert_eq!(out.error, None);
    assert_eq!(out.text, "mean 5.0\n");
    assert_eq!(s.lists[2], [-3.0, -1.0, 4.0]);
    assert_eq!(s.matrices[1], Matrix::from_rows(&[&[1.0, 2.0, 4.0], &[1.0, 4.0, 16.0], &[1.0, 9.0, 81.0]]));
}

#[test]
fn a_cas_blocked_by_the_exam_is_blocked_from_scripts() {
    let mut p = Process::new();
    let mut s = System { exam: true, ..System::default() };
    assert!(s.exam_cfg.blocks("CAS"));
    let out = with(&mut p, &mut s, "import prisme\nprisme.cas('1+1')");
    assert_eq!(out.error.as_deref(), Some("ValueError: the CAS is not available in exam mode (line 2)"));
}

#[test]
fn a_slow_cas_command_does_not_use_up_the_time_limit() {
    let mut p = Process::with_limit(Duration::from_millis(500));
    let mut s = System::default();
    assert_eq!(with(&mut p, &mut s, "import prisme\nprint(prisme.cas('slow'))").text, "<slow>\n");
    // A script that never stops asking still ends.
    let out = with(&mut p, &mut s, "import prisme\nwhile True:\n    prisme.cas('slow')");
    assert!(out.error.unwrap().starts_with("stopped after"));
}

#[test]
fn names_follow_the_session() {
    let mut p = Process::new();
    let n = p.names();
    for m in ["prisme", "math", "random", "json"] {
        assert!(n.available.iter().any(|a| a == m), "{m}");
    }
    assert!(n.imported.is_empty() && n.defined.is_empty(), "what is there from the start is not listed: {n:?}");

    ok(&mut p, "import random as r, prisme\nfrom json import dumps\nx = 3\ndef area(a): return a*a\n");
    let n = p.names();
    let names: Vec<&str> = n.imported.iter().map(|m| m.0.as_str()).collect();
    assert_eq!(names, ["prisme", "r"], "under the name the session uses");
    for name in ["cas()", "calc()", "circle()", "wait_key()", "monotonic()", "WIDTH", "vars", "lists", "matrices"] {
        assert!(n.imported[0].1.iter().any(|x| x == name), "{name}");
    }
    assert!(n.imported[1].1.iter().any(|f| f == "randint()"));
    assert_eq!(n.defined, ["area()", "dumps()", "x"]);
    // Asking changes nothing in the session.
    assert!(p.run("json", &mut Nothing).error.unwrap().starts_with("NameError"));

    p.restart();
    assert!(p.names().imported.is_empty());
}

#[test]
fn every_offered_module_imports() {
    let mut p = Process::new();
    for m in p.names().available {
        ok(&mut p, &format!("import {m}"));
    }
    let n = p.names();
    for (m, holds) in &n.imported {
        assert!(!holds.is_empty(), "{m} shows nothing");
        for item in holds {
            ok(&mut p, &format!("_ = {m}.{}", item.trim_end_matches("()")));
        }
    }
}

/// Follow a background run to its end, answering requests with `answer`.
fn follow(p: &mut Process, mut answer: impl FnMut(&str, &str) -> Result<String, String>) -> (String, Option<String>) {
    let end = std::time::Instant::now() + Duration::from_secs(10);
    let mut out = String::new();
    loop {
        assert!(std::time::Instant::now() < end, "still running; printed {out:?}");
        match p.next() {
            None => std::thread::sleep(Duration::from_millis(2)),
            Some(Live::Print(t)) => out.push_str(&t),
            Some(Live::Call(v, a)) => {
                let r = answer(&v, &a);
                p.answer(r);
            }
            Some(Live::Done(e)) => return (out, e),
        }
    }
}

#[test]
fn a_background_run_prints_asks_and_ends() {
    let mut p = Process::new();
    assert!(p.start("print('a', end='')\nname = input('who? ')\nprint(name.upper())\n1/0"));
    assert!(!p.start("1"), "one run at a time");
    let mut asked = Vec::new();
    let (out, err) = follow(&mut p, |v, a| {
        asked.push(format!("{v}:{a}"));
        Ok("ada".into())
    });
    assert_eq!(out, "awho? ADA\n", "printed text arrives as it is printed, prompt included");
    assert_eq!(asked, ["input:who? "]);
    assert_eq!(err.map(|e| cpython_words(&e)).as_deref(), Some("ZeroDivisionError: division by zero (line 4)"));
    assert_eq!(ok(&mut p, "name"), "'ada'\n", "the session goes on");
}

#[test]
fn drawing_goes_a_frame_at_a_time() {
    let mut p = Process::new();
    let code = "from prisme import *\nclear()\nrect(1, 2, 30, 40, (255, 0, 0), fill=True)\ntext('a;b%', 5, 6, 'blue')\nk = wait_key()\npixel(0, 0)\nprint(k, WIDTH, HEIGHT)";
    assert!(p.start(code));
    let mut calls = Vec::new();
    let (out, err) = follow(&mut p, |v, a| {
        calls.push(format!("{v}|{a}"));
        Ok(if v == "wait_key" { "enter".into() } else { String::new() })
    });
    assert_eq!(err, None);
    assert_eq!(out, format!("enter {} {}\n", prisme_python::screen::W, prisme_python::screen::H));
    assert_eq!(
        calls,
        ["show|C 16777215;R 1 2 30 40 16711680 1;T 5 6 2117856 a%3Bb%25", "wait_key|", "show|P 0 0 0"],
        "one request per frame; what is left shows when the script ends"
    );
    assert!(with(&mut p, &mut System::default(), "import prisme\nprisme.rect(0,0,1,1,'mauve')")
        .error
        .unwrap()
        .contains("unknown colour"));
}

#[test]
fn stopping_a_run_that_never_ends() {
    let mut p = Process::new();
    ok(&mut p, "x = 1");
    assert!(p.start("while True:\n    pass"));
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(p.next(), None);
    p.stop();
    assert_eq!(p.next(), None);
    assert!(p.run("x", &mut Nothing).error.unwrap().starts_with("NameError"), "a fresh session");
}

#[test]
fn monotonic_and_sleep() {
    let mut p = Process::new();
    let out = ok(
        &mut p,
        "from prisme import monotonic, sleep\nt = monotonic()\nsleep(0.05)\nprint(0.04 < monotonic() - t < 1)",
    );
    assert_eq!(out, "True\n");
}

#[test]
fn the_drawing_example_in_the_guide_runs() {
    let doc = include_str!("../../../docs/PYTHON.md");
    let example = doc
        .split("```python\n")
        .skip(1)
        .map(|b| b.split("```").next().unwrap())
        .find(|b| b.contains("wait_key"))
        .unwrap();
    let mut p = Process::new();
    assert!(p.start(example));
    let mut keys = ["right", "left", "enter"].into_iter();
    let mut frames = 0;
    let (_, err) = follow(&mut p, |verb, _| {
        frames += (verb == "show") as usize;
        Ok(if verb == "wait_key" { keys.next().unwrap().into() } else { String::new() })
    });
    assert_eq!((err, frames), (None, 3));
}

#[test]
fn errors_in_programs_name_their_line() {
    let mut p = Process::new();
    let err = |p: &mut Process, code: &str| cpython_words(&p.run(code, &mut Nothing).error.unwrap());
    assert_eq!(err(&mut p, "x = 1\ny = 2\nprint(z)"), "NameError: name 'z' is not defined (line 3)");
    // Inside a function: the line in the function, where it went wrong.
    assert_eq!(err(&mut p, "def f():\n    return 1/0\n\nf()"), "ZeroDivisionError: division by zero (line 2)");
    let syntax = err(&mut p, "x = 1\nif x\n    pass");
    assert!(syntax.starts_with("SyntaxError: ") && syntax.ends_with("(line 2)"), "{syntax}");
    assert_eq!(err(&mut p, "1/0"), "ZeroDivisionError: division by zero", "one line: no line number");
}

#[test]
fn menus_forms_and_messages_ask_and_answer() {
    let mut p = Process::new();
    let code = "from prisme import *
print(menu('Go', ['a', 'b\\x1fc', 3]))
print(menu('Go', ['x']))
r = form('Setup', [('N', 3), ('Step', 0.5), ('Grid', True), ('Colour', ['red', 'green']), ('Name', 'ada')])
print(sorted(r.items()))
print(form('T', [('N', 1)]))
message('done\\nbye')";
    assert!(p.start(code));
    let mut answers = ["1", "", "=7\x1f2.5\x1f0\x1f1\x1fbob", "", ""].into_iter();
    let mut calls = Vec::new();
    let (out, err) = follow(&mut p, |v, a| {
        calls.push(format!("{v}|{a}"));
        Ok(answers.next().unwrap().into())
    });
    assert_eq!(err, None);
    assert_eq!(
        out, "1\nNone\n[('Colour', 'green'), ('Grid', False), ('N', 7), ('Name', 'bob'), ('Step', 2.5)]\nNone\n",
        "the values come back as the defaults' types"
    );
    assert_eq!(
        calls,
        [
            "menu|Go\x1fa\x1fb c\x1f3",
            "menu|Go\x1fx",
            "form|Setup\x1fiN\x1e3\x1ffStep\x1e0.5\x1fbGrid\x1e1\x1fcColour\x1ered\x1egreen\x1fsName\x1eada",
            "form|T\x1fiN\x1e1",
            "message|done\x1dbye",
        ],
        "one request each; separators in the text are spaces"
    );
}

#[test]
fn bad_menus_and_forms_raise() {
    let mut p = Process::new();
    let err =
        |p: &mut Process, code: &str| p.run(&format!("from prisme import *\n{code}"), &mut Nothing).error.unwrap();
    assert_eq!(err(&mut p, "menu('M', [])"), "ValueError: menu: no items (line 2)");
    assert_eq!(err(&mut p, "form('F', [])"), "ValueError: form: no fields (line 2)");
    assert_eq!(
        err(&mut p, "form('F', [('N', None)])"),
        "TypeError: form: 'N': the default must be a number, a bool, a str or a list of str (line 2)"
    );
    assert!(err(&mut p, "form('F', [('C', [])])").starts_with("TypeError"));
    // Outside the Python app (the Shell), as for the screen and the keys.
    let mut s = System::default();
    for code in ["menu('M', ['a'])", "form('F', [('N', 1)])", "message('hi')"] {
        let out = with(&mut p, &mut s, &format!("import prisme\nprisme.{code}"));
        assert_eq!(
            out.error.as_deref(),
            Some("ValueError: the screen, the keys and input() work in the Python app (line 2)"),
            "{code}"
        );
    }
}

#[test]
fn the_menu_example_in_the_guide_runs() {
    let doc = include_str!("../../../docs/PYTHON.md");
    let example =
        doc.split("```python\n").skip(1).map(|b| b.split("```").next().unwrap()).find(|b| b.contains("form(")).unwrap();
    for (picked, shape) in [("0", "O 160 113 50 2117856 1"), ("1", "R 110 63 100 100 2117856 1")] {
        let mut p = Process::new();
        assert!(p.start(example));
        let mut calls = Vec::new();
        let (_, err) = follow(&mut p, |verb, arg| {
            calls.push(format!("{verb}|{arg}"));
            Ok(match verb {
                "menu" => picked.into(),
                "form" => "=50\x1f1\x1f1".into(),
                _ => String::new(),
            })
        });
        assert_eq!(err, None);
        let shapes = ["circle", "square"][picked.parse::<usize>().unwrap()];
        assert_eq!(
            calls[2..],
            [format!("show|C 16777215;{shape}"), format!("message|{shapes}, size 50")],
            "Esc would have answered None"
        );
    }
}
