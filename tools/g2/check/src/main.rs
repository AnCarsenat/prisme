//! `prisme-g2-check KIT_DIR`: check the HP Prime G2 RAM-boot kit (see the library docs).
//! Exit status 0 only when every rule passes; the kit must not be used otherwise.

use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [dir] = args.as_slice() else {
        eprintln!("usage: prisme-g2-check KIT_DIR");
        return ExitCode::from(2);
    };
    let report = prisme_g2_check::check_kit(std::path::Path::new(dir));
    for line in &report.passed {
        println!("  ok    {line}");
    }
    for line in &report.failures {
        println!("  FAIL  {line}");
    }
    if report.failures.is_empty() {
        println!("G2 kit check: all {} checks passed.", report.passed.len());
        ExitCode::SUCCESS
    } else {
        println!("G2 kit check: {} FAILED. This kit must not be used.", report.failures.len());
        ExitCode::from(1)
    }
}
