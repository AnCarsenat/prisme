//! `prisme-g2-check KIT_DIR [--rootfs-cpio FILE]`: check an HP Prime G2 kit, the RAM-boot kit
//! or the read-only NAND backup kit (see the library docs). Exit status 0 only when every rule
//! passes; the kit must not be used otherwise. A backup kit needs `--rootfs-cpio`: its root
//! filesystem, unpacked (check.sh does it).

use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (dir, cpio) = match args.as_slice() {
        [dir] => (dir, None),
        [dir, flag, file] if flag == "--rootfs-cpio" => match std::fs::read(file) {
            Ok(b) => (dir, Some(b)),
            Err(e) => {
                eprintln!("prisme-g2-check: {file}: {e}");
                return ExitCode::from(2);
            }
        },
        _ => {
            eprintln!("usage: prisme-g2-check KIT_DIR [--rootfs-cpio FILE]");
            return ExitCode::from(2);
        }
    };
    let report = prisme_g2_check::check_kit_with(std::path::Path::new(dir), cpio.as_deref());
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
