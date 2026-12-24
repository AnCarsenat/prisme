//! Program functions on the real interpreter (host only: no ARM Python under qemu-arm).
#![cfg(not(target_arch = "arm"))]

use prisme_python::process::Process;
use prisme_python::programs::{Function, Programs, EXAM};
use prisme_ui::System;

fn programs(files: &[(&str, &str)]) -> Programs {
    let fs = prisme_fs::shared();
    for (name, src) in files {
        fs.borrow_mut().write(&format!("/home/user/programs/{name}"), src, false).unwrap();
    }
    Programs::new(Box::new(Process::new()), fs)
}

fn find(p: &Programs, name: &str) -> Function {
    p.functions().into_iter().find(|f| f.name == name).unwrap()
}

#[test]
fn a_program_function_gives_a_number() {
    let src = "@export\ndef area(r):\n    return pi*r**2\n\n@export\ndef fact(n):\n    p = 1\n    for i in range(1, n+1):\n        p *= i\n    return p\n\nif __name__ == '__main__':\n    print(input('r? '))\n";
    let mut p = programs(&[("geo.py", src)]);
    let mut sys = System::default();
    let area = find(&p, "area");
    let a = p.call(&area, &[2.0], &mut sys, None).unwrap();
    assert!((a - 4.0 * std::f64::consts::PI).abs() < 1e-12, "{a}");
    // Whole numbers go as int: range() takes them. The __main__ part (input) does not run.
    assert_eq!(p.call(&find(&p, "fact"), &[5.0], &mut sys, None), Ok(120.0));
}

#[test]
fn what_is_not_a_number_is_an_error() {
    let src = "@export\ndef name():\n    return 'Pr1sme'\n\n@export\ndef nothing(x):\n    pass\n\n@export\ndef bad(x):\n    return 1/x\n";
    let mut p = programs(&[("t.py", src)]);
    let mut sys = System::default();
    assert_eq!(p.call(&find(&p, "name"), &[], &mut sys, None), Err("name returned str, not a number".into()));
    assert_eq!(
        p.call(&find(&p, "nothing"), &[1.0], &mut sys, None),
        Err("nothing returned NoneType, not a number".into())
    );
    let e = p.call(&find(&p, "bad"), &[0.0], &mut sys, None).unwrap_err();
    assert!(e.starts_with("bad: ZeroDivisionError"), "{e}");
    let e = p.call(&find(&p, "bad"), &[1.0, 2.0], &mut sys, None).unwrap_err();
    assert!(e.starts_with("bad: TypeError"), "{e}");
}

#[test]
fn an_error_in_the_program_names_its_file_and_line() {
    let mut p = programs(&[("oops.py", "@export\ndef f(x):\n    return x\n\nprint(undefined)\n")]);
    let e = p.call(&find(&p, "f"), &[1.0], &mut System::default(), None).unwrap_err();
    // MicroPython says "isn't defined".
    assert_eq!(e.replace("isn't", "is not"), "oops.py: NameError: name 'undefined' is not defined (line 5)");
}

#[test]
fn a_program_function_reads_the_lists_and_matrices() {
    let src = "import prisme\n\n@export\ndef total(k):\n    return sum(prisme.lists['L%d' % k]) + prisme.matrices['M1'][1][0]\n";
    let mut p = programs(&[("data.py", src)]);
    let mut sys = System::default();
    sys.lists[2] = vec![1.0, 2.5];
    sys.matrices[1] = prisme_ui::data::Matrix::from_rows(&[&[0.0], &[10.0]]);
    assert_eq!(p.call(&find(&p, "total"), &[2.0], &mut sys, None), Ok(13.5));
}

#[test]
fn exam_mode_runs_nothing() {
    let mut p = programs(&[("geo.py", "@export\ndef two():\n    return 2\n")]);
    let mut sys = System { exam: true, ..System::default() };
    assert_eq!(p.call(&find(&p, "two"), &[], &mut sys, None), Err(EXAM.into()));
}

/// Only functions marked @export are callable; the mark changes nothing when the program runs.
#[cfg(not(target_arch = "arm"))]
#[test]
fn only_exported_functions_are_offered() {
    let src = "@export\ndef area(r):\n    return helper(r) * 2\n\ndef helper(x):\n    return x + 1\n";
    let mut p = programs(&[("geo.py", src)]);
    let names: Vec<String> = p.functions().iter().map(|f| f.name.clone()).collect();
    assert_eq!(names, ["area"], "helper stays private to the program");
    let area = p.functions().remove(0);
    assert_eq!(p.call(&area, &[2.0], &mut System::default(), None), Ok(6.0));
}
