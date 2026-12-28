//! `prisme-g2-backup`, the computer's side of the read-only NAND backup (run by
//! `tools/g2/backup/backup.sh`).
//!
//! ```text
//! prisme-g2-backup receive --out DIR [--port PATH|auto] [--wait SECS] [--label NAME]
//!                          [--kit-info FILE] [--first N] [--count N] [--ecc-blocks N]
//!                          [--extra-reads N] [--timeout SECS] [--any-geometry]
//! prisme-g2-backup find-port      print the calculator's data port (/dev/ttyACM*, interface 02)
//! prisme-g2-backup seal DIR       write DIR/SHA256SUMS for every file in DIR
//! ```
//!
//! `receive` exits 0 when the backup is complete and both reads agree, 3 when it is complete
//! with warnings (blocks that read differently, read errors), 1 when it failed, 2 on bad usage.

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{Duration, Instant};

use prisme_g2_backup::port::{find_acm, Port};
use prisme_g2_backup::receive::{run, seal, Options};

const USAGE: &str = "usage: prisme-g2-backup receive --out DIR [--port PATH|auto] [--wait SECS] [--label NAME] \
[--kit-info FILE] [--first N] [--count N] [--ecc-blocks N] [--extra-reads N] [--timeout SECS] [--any-geometry]
       prisme-g2-backup find-port | seal DIR";

fn data_port() -> Option<PathBuf> {
    find_acm(Path::new("/sys/class/tty"), "0525", "a4a7", "02")
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("find-port") => match data_port() {
            Some(p) => {
                println!("{}", p.display());
                ExitCode::SUCCESS
            }
            None => ExitCode::from(1),
        },
        Some("seal") if args.len() == 2 => match seal(Path::new(&args[1])) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("prisme-g2-backup: {e}");
                ExitCode::from(1)
            }
        },
        Some("receive") => receive(&args[1..]),
        _ => {
            eprintln!("{USAGE}");
            ExitCode::from(2)
        }
    }
}

fn receive(args: &[String]) -> ExitCode {
    let mut out = None;
    let mut port = "auto".to_string();
    let mut wait = 300u64;
    let mut o = Options::new(PathBuf::new());
    o.progress = true;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let mut val = || it.next().cloned();
        let num = |v: Option<String>| v.and_then(|s| s.parse::<u64>().ok());
        let ok = match a.as_str() {
            "--out" => val().map(|v| out = Some(PathBuf::from(v))).is_some(),
            "--port" => val().map(|v| port = v).is_some(),
            "--label" => val().map(|v| o.label = v).is_some(),
            "--kit-info" => match val().map(std::fs::read_to_string) {
                Some(Ok(s)) => {
                    o.kit_info = s;
                    true
                }
                _ => false,
            },
            "--wait" => num(val()).map(|v| wait = v).is_some(),
            "--first" => num(val()).map(|v| o.first = v as u32).is_some(),
            "--count" => num(val()).map(|v| o.count = Some(v as u32)).is_some(),
            "--ecc-blocks" => num(val()).map(|v| o.ecc_blocks = v as u32).is_some(),
            "--extra-reads" => num(val()).map(|v| o.extra_reads = v as u32).is_some(),
            "--timeout" => num(val()).map(|v| o.timeout = Duration::from_secs(v)).is_some(),
            "--any-geometry" => {
                o.expect_g2 = false;
                true
            }
            _ => false,
        };
        if !ok {
            eprintln!("prisme-g2-backup: bad argument {a:?}\n{USAGE}");
            return ExitCode::from(2);
        }
    }
    let Some(out) = out else {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    };
    o.out = out;
    let path = if port == "auto" {
        eprintln!("  waiting for the calculator's data port (USB 0525:a4a7, interface 02), up to {wait} s ...");
        let t = Instant::now();
        loop {
            if let Some(p) = data_port() {
                // Let udev set its permissions.
                std::thread::sleep(Duration::from_secs(2));
                break p;
            }
            if t.elapsed() > Duration::from_secs(wait) {
                eprintln!("prisme-g2-backup: no data port appeared (is the backup kit's Linux running?)");
                return ExitCode::from(1);
            }
            std::thread::sleep(Duration::from_millis(500));
        }
    } else {
        PathBuf::from(port)
    };
    eprintln!("  data port: {}", path.display());
    let mut link = match Port::open(&path) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("prisme-g2-backup: {}: {e} (permissions: docs/GUIDE.md, the udev rule)", path.display());
            return ExitCode::from(1);
        }
    };
    match run(&mut link, &o) {
        Ok(r) => {
            println!("{}", r.summary);
            if r.clean {
                ExitCode::SUCCESS
            } else {
                ExitCode::from(3)
            }
        }
        Err(e) => {
            eprintln!("prisme-g2-backup: FAILED: {e}");
            ExitCode::from(1)
        }
    }
}
