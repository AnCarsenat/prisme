//! `prisme-g2-hprestore`, the computer's side of the fast HP restore (run by
//! `tools/g2/restore/restore-hp.sh`).
//!
//! ```text
//! prisme-g2-hprestore hello   --backup DIR [--port PATH|auto] [--wait SECS]
//! prisme-g2-hprestore restore --backup DIR [--confirm "RESTORE HP OS"] [--allow-unknown] [--log FILE] [--port ..] [--wait ..]
//! prisme-g2-hprestore prove   --backup DIR --range FIRST..LAST [--confirm "PROVE RESTORE"] [--log FILE] [--port ..] [--wait ..]
//! prisme-g2-hprestore make-test-backup --out DIR --chip-blocks N --written LIST [--bad LIST] [--seed N]
//! ```
//!
//! `hello` asks the calculator, writes nothing. `restore` and `prove` without `--confirm` print the
//! plan and write nothing. `--chip-blocks N`: a chip of N blocks of the G2's block size (tests).
//! Exit status: 0 all good, 1 refused or failed, 2 bad usage.

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{Duration, Instant};

use prisme_g2_backup::nand::{Geometry, G2};
use prisme_g2_backup::port::{find_acm, Port};
use prisme_g2_hprestore::host::{check_info, run, synth_backup, Backup, Mode, Session, CONFIRM_PROOF, CONFIRM_RESTORE};

#[derive(Default)]
struct Args {
    backup: Option<PathBuf>,
    out: Option<PathBuf>,
    port: Option<String>,
    wait: Option<u64>,
    log: Option<PathBuf>,
    confirm: Option<String>,
    range: Option<(u32, u32)>,
    chip_blocks: Option<u32>,
    written: Vec<u32>,
    bad: Vec<u32>,
    seed: u8,
    allow_unknown: bool,
}

fn list(v: &str) -> Result<Vec<u32>, String> {
    let mut out = Vec::new();
    for part in v.split(',').filter(|s| !s.is_empty()) {
        match part.split_once("..") {
            Some((a, b)) => {
                let (a, b) = (a.parse::<u32>(), b.parse::<u32>());
                match (a, b) {
                    (Ok(a), Ok(b)) if a <= b => out.extend(a..=b),
                    _ => return Err(format!("{part:?} is not FIRST..LAST")),
                }
            }
            None => out.push(part.parse().map_err(|_| format!("{part:?} is not a block"))?),
        }
    }
    Ok(out)
}

fn parse(args: &[String]) -> Result<Args, String> {
    let mut a = Args { seed: 7, ..Default::default() };
    let mut it = args.iter();
    while let Some(k) = it.next() {
        if k == "--allow-unknown" {
            a.allow_unknown = true;
            continue;
        }
        let v = it.next().ok_or_else(|| format!("{k} needs a value"))?;
        let num = |v: &str| v.parse::<u64>().map_err(|_| format!("{k}: {v:?} is not a number"));
        match k.as_str() {
            "--backup" => a.backup = Some(v.into()),
            "--out" => a.out = Some(v.into()),
            "--port" => a.port = Some(v.clone()),
            "--wait" => a.wait = Some(num(v)?),
            "--log" => a.log = Some(v.into()),
            "--confirm" => a.confirm = Some(v.clone()),
            "--range" => {
                let l = list(v)?;
                match (l.first(), l.last()) {
                    (Some(x), Some(y)) if v.contains("..") => a.range = Some((*x, *y)),
                    _ => return Err(format!("--range {v}: FIRST..LAST")),
                }
            }
            "--chip-blocks" => a.chip_blocks = Some(num(v)? as u32),
            "--written" => a.written = list(v)?,
            "--bad" => a.bad = list(v)?,
            "--seed" => a.seed = num(v)? as u8,
            _ => return Err(format!("unknown argument {k:?}")),
        }
    }
    Ok(a)
}

fn geometry(a: &Args) -> Geometry {
    match a.chip_blocks {
        Some(n) => Geometry { size: u64::from(n) * u64::from(G2.erasesize), ..G2 },
        None => G2,
    }
}

fn open_port(port: &str, wait: u64) -> Result<PathBuf, String> {
    if port != "auto" {
        return Ok(PathBuf::from(port));
    }
    eprintln!("  waiting for the calculator's data port (USB 0525:a4a7, interface 02), up to {wait} s ...");
    let t = Instant::now();
    loop {
        if let Some(p) = find_acm(Path::new("/sys/class/tty"), "0525", "a4a7", "02") {
            std::thread::sleep(Duration::from_secs(2));
            eprintln!("  data port: {}", p.display());
            return Ok(p);
        }
        if t.elapsed() > Duration::from_secs(wait) {
            return Err("no data port appeared (is the HP restore kit's Linux running?)".into());
        }
        std::thread::sleep(Duration::from_millis(500));
    }
}

fn write_log(path: Option<&Path>, text: &str) {
    if let Some(p) = path {
        match std::fs::write(p, text) {
            Ok(()) => println!("  log: {}", p.display()),
            Err(e) => eprintln!("prisme-g2-hprestore: {}: {e}", p.display()),
        }
    }
}

fn device(a: &Args, mode: Option<Mode>) -> Result<(), String> {
    let geo = geometry(a);
    let dir = a.backup.as_ref().ok_or("--backup DIR is required")?;
    let b = Backup::open(dir, geo)?;
    let want = match mode {
        Some(Mode::Restore) => Some(CONFIRM_RESTORE),
        Some(Mode::Proof(..)) => Some(CONFIRM_PROOF),
        None => None,
    };
    let confirmed = match (want, a.confirm.as_deref()) {
        (Some(w), Some(c)) if c == w => true,
        (Some(w), Some(c)) => return Err(format!("--confirm {c:?} is not {w:?}: nothing sent")),
        _ => false,
    };
    let mut log = format!("Pr1sme HP restore ({mode:?}) with the backup {}\n", dir.display());
    let path = open_port(a.port.as_deref().unwrap_or("auto"), a.wait.unwrap_or(300))?;
    let mut link = Port::open(&path)
        .map_err(|e| format!("{}: {e} (permissions: docs/GUIDE.md, the udev rule)", path.display()))?;
    let mut s = Session::new(&mut link);
    let info = s.hello()?;
    log.push_str("\n== the calculator (HELLO)\n");
    for (k, v) in &info {
        log.push_str(&format!("{k}={v}\n"));
    }
    let bad_now = match check_info(&info, &geo) {
        Ok(b) => b,
        Err(e) => {
            log.push_str(&format!("\nREFUSED: {e}\n"));
            write_log(a.log.as_deref(), &log);
            return Err(e);
        }
    };
    println!("  the calculator: pr1sme-hprestore, window 4..4095, Linux's bad blocks there: {bad_now:?}");
    let Some(mode) = mode else {
        write_log(a.log.as_deref(), &log);
        return Ok(());
    };
    let r = match run(&mut s, &b, mode, &bad_now, a.allow_unknown, confirmed) {
        Ok(r) => r,
        Err(e) => {
            println!("  REFUSED: {e}");
            log.push_str(&format!("\nREFUSED: {e}\n"));
            write_log(a.log.as_deref(), &log);
            return Err(e);
        }
    };
    print!("{}", r.text);
    log.push_str(&format!("\n== summary\n{}\n== blocks\n{}", r.text, r.log));
    write_log(a.log.as_deref(), &log);
    if r.ok {
        Ok(())
    } else {
        Err("the restore did not complete: see above (nothing after the failed block was touched)".into())
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let cmd = args.first().map(String::as_str).unwrap_or("");
    let a = match parse(args.get(1..).unwrap_or(&[])) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("prisme-g2-hprestore: {e}");
            return ExitCode::from(2);
        }
    };
    let r = match cmd {
        "hello" => device(&a, None),
        "restore" => device(&a, Some(Mode::Restore)),
        "prove" => match a.range {
            Some((x, y)) => device(&a, Some(Mode::Proof(x, y))),
            None => Err("prove needs --range FIRST..LAST".into()),
        },
        "make-test-backup" => match (&a.out, a.chip_blocks) {
            (Some(o), Some(_)) => {
                synth_backup(o, &geometry(&a), &a.written, &a.bad, a.seed).map(|_| ()).map_err(|e| e.to_string())
            }
            _ => Err("make-test-backup needs --out DIR --chip-blocks N".into()),
        },
        _ => {
            eprintln!("usage: prisme-g2-hprestore hello|restore|prove|make-test-backup ... (see the source's header)");
            return ExitCode::from(2);
        }
    };
    match r {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("prisme-g2-hprestore: {e}");
            ExitCode::from(1)
        }
    }
}
