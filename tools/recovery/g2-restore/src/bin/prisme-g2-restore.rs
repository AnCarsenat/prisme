//! `prisme-g2-restore`, the computer's side of phase 3 (run by `tools/g2/restore/restore.sh`).
//!
//! ```text
//! prisme-g2-restore check-backup --backup DIR --block 3 [--chip-blocks N]
//! prisme-g2-restore hello   --backup DIR --block 3 [--port PATH|auto] [--wait SECS] [--chip-blocks N]
//! prisme-g2-restore restore --backup DIR --block 3 --confirm "WRITE BLOCK 3" [--port PATH|auto]
//!                           [--wait SECS] [--log FILE] [--chip-blocks N]
//! prisme-g2-restore find-port
//! ```
//!
//! Only block 3 is accepted (phase 3). `check-backup` reads the backup only; `hello` asks the
//! calculator what blocks 0..3 hold now and compares them with the backup (no write); `restore`
//! does the same, then the one write, then checks the result on this computer. `--chip-blocks`:
//! a chip of N blocks of the G2's block size (tests: the QEMU nandsim chip). Exit status: 0 all
//! good, 1 refused or failed, 2 bad usage.

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{Duration, Instant};

use prisme_g2_backup::nand::{Geometry, G2};
use prisme_g2_backup::port::{find_acm, Port};
use prisme_g2_backup::proto::kv;
use prisme_g2_restore::backup::{extract, Extracted};
use prisme_g2_restore::host::{check_after, check_before, Session, CONFIRMATION};
use prisme_g2_restore::window::{READABLE_BLOCKS, WINDOW_BLOCK};

const USAGE: &str = "usage: prisme-g2-restore check-backup --backup DIR --block 3 [--chip-blocks N]
       prisme-g2-restore hello --backup DIR --block 3 [--port PATH|auto] [--wait SECS] [--chip-blocks N]
       prisme-g2-restore restore --backup DIR --block 3 --confirm \"WRITE BLOCK 3\" [--port PATH|auto] [--wait SECS] [--log FILE] [--chip-blocks N]
       prisme-g2-restore find-port";

fn data_port() -> Option<PathBuf> {
    find_acm(Path::new("/sys/class/tty"), "0525", "a4a7", "02")
}

#[derive(Default)]
struct Args {
    backup: Option<PathBuf>,
    block: Option<u32>,
    port: Option<String>,
    wait: Option<u64>,
    log: Option<PathBuf>,
    confirm: Option<String>,
    chip_blocks: Option<u32>,
}

fn parse(args: &[String]) -> Result<Args, String> {
    let mut a = Args::default();
    let mut it = args.iter();
    while let Some(k) = it.next() {
        let v = it.next().ok_or_else(|| format!("{k} needs a value"))?;
        let num = |v: &str| v.parse::<u64>().map_err(|_| format!("{k}: {v:?} is not a number"));
        match k.as_str() {
            "--backup" => a.backup = Some(v.into()),
            "--block" => a.block = Some(num(v)? as u32),
            "--port" => a.port = Some(v.clone()),
            "--wait" => a.wait = Some(num(v)?),
            "--log" => a.log = Some(v.into()),
            "--confirm" => a.confirm = Some(v.clone()),
            "--chip-blocks" => a.chip_blocks = Some(num(v)? as u32),
            _ => return Err(format!("unknown argument {k:?}")),
        }
    }
    Ok(a)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let cmd = args.first().map(String::as_str).unwrap_or("");
    if cmd == "find-port" {
        return match data_port() {
            Some(p) => {
                println!("{}", p.display());
                ExitCode::SUCCESS
            }
            None => ExitCode::from(1),
        };
    }
    if !matches!(cmd, "check-backup" | "hello" | "restore") {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    }
    let a = match parse(&args[1..]) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("prisme-g2-restore: {e}\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    let (Some(dir), Some(block)) = (a.backup.clone(), a.block) else {
        eprintln!("prisme-g2-restore: --backup and --block are required\n{USAGE}");
        return ExitCode::from(2);
    };
    if block != WINDOW_BLOCK {
        eprintln!(
            "prisme-g2-restore: block {block} refused: phase 3 restores block {WINDOW_BLOCK} only (the fourth FCB copy)"
        );
        return ExitCode::from(1);
    }
    let mut geo = G2;
    if let Some(n) = a.chip_blocks {
        geo = Geometry { size: u64::from(n) * u64::from(G2.erasesize), ..G2 };
    }
    let backup = match extract(&dir, &geo, block) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("prisme-g2-restore: the backup is not usable: {e}");
            return ExitCode::from(1);
        }
    };
    let programmed = backup.image.chunks(geo.raw_page()).filter(|p| !p.iter().all(|b| *b == 0xFF)).count();
    println!(
        "  backup block {block}: SHA-256 {} (both passes of the backup agree, no read error), {programmed} written pages, {} erased",
        backup.sha256,
        geo.pages_per_block() as usize - programmed
    );
    for r in &backup.fcb_records {
        if r.bad {
            println!(
                "  note: the backup's Linux called block {} bad (HP's FCB pages store 0x00 at the marker byte; expected for blocks 0..3)",
                r.block
            );
        }
    }
    if cmd == "check-backup" {
        return ExitCode::SUCCESS;
    }
    if cmd == "restore" && a.confirm.as_deref() != Some(CONFIRMATION) {
        eprintln!("prisme-g2-restore: restore needs --confirm \"{CONFIRMATION}\" (typed by the owner): nothing sent");
        return ExitCode::from(1);
    }
    let path = match open_port(a.port.as_deref().unwrap_or("auto"), a.wait.unwrap_or(300)) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("prisme-g2-restore: {e}");
            return ExitCode::from(1);
        }
    };
    let mut link = match Port::open(&path) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("prisme-g2-restore: {}: {e} (permissions: docs/GUIDE.md, the udev rule)", path.display());
            return ExitCode::from(1);
        }
    };
    let mut s = Session::new(&mut link);
    let info = match s.hello() {
        Ok(i) => i,
        Err(e) => {
            eprintln!("prisme-g2-restore: {e}");
            return ExitCode::from(1);
        }
    };
    let before = check_before(&info, &backup, &geo);
    let mut log = format!(
        "Pr1sme phase 3: restore of block {block} from {}\nbackup block {block} SHA-256 {}\n\n== the calculator (HELLO)\n",
        dir.display(),
        backup.sha256
    );
    for (k, v) in &info {
        log.push_str(&format!("{k}={v}\n"));
    }
    let before = match before {
        Ok(t) => t,
        Err(e) => {
            println!("{e}");
            log.push_str(&format!("\nREFUSED before writing:\n{e}\n"));
            write_log(a.log.as_deref(), &log);
            return ExitCode::from(1);
        }
    };
    println!("  blocks 0..3 on the calculator now, against the backup:\n{before}");
    println!(
        "  the calculator's write window: block {}..{}",
        kv(&info, "window_first").unwrap_or("?"),
        kv(&info, "window_last").unwrap_or("?")
    );
    for (k, v) in info.iter().filter(|(k, v)| k.starts_with("kmsg") && v.contains("write window")) {
        println!("  kernel ({k}): {v}");
    }
    log.push_str(&format!("\n== before\n{before}"));
    if cmd == "hello" {
        write_log(a.log.as_deref(), &log);
        return ExitCode::SUCCESS;
    }
    // The write.
    println!("  sending block {block} ({} bytes) and restoring it ...", backup.image.len());
    let t = Instant::now();
    let report = match s.restore(block, &backup.image) {
        Ok(r) => r,
        Err(e) => {
            println!("prisme-g2-restore: {e}");
            log.push_str(&format!("\nRESTORE FAILED: {e}\n"));
            write_log(a.log.as_deref(), &log);
            return ExitCode::from(1);
        }
    };
    log.push_str(&format!("\n== the calculator's result ({:.1} s)\n", t.elapsed().as_secs_f64()));
    for (k, v) in &report {
        log.push_str(&format!("{k}={v}\n"));
    }
    let (ok, summary) = match after(&mut s, &geo, &report, &backup) {
        Ok(x) => x,
        Err(e) => (false, format!("  FAIL  reading back after the restore: {e}\n")),
    };
    let verdict = if ok {
        format!(
            "RESTORE PROVEN: block {block} was erased, programmed from the backup and reads back byte for byte as the \
             backup; blocks 0..2 unchanged. Since block {block} already held the backup's bytes, the calculator is \
             exactly as before: the visible effect is none."
        )
    } else {
        "RESTORE NOT PROVEN: see the lines marked FAIL. Do not go on to phase 4; send the log.".to_string()
    };
    println!("\n== summary\n{summary}\n{verdict}");
    log.push_str(&format!("\n== summary\n{summary}\n{verdict}\n"));
    write_log(a.log.as_deref(), &log);
    if ok {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    }
}

fn after<L: prisme_g2_backup::link::Link + ?Sized>(
    s: &mut Session<'_, L>,
    geo: &Geometry,
    report: &[(String, String)],
    backup: &Extracted,
) -> Result<(bool, String), String> {
    let hashes = s.hashes(0, READABLE_BLOCKS)?;
    let (raw, status) = s.raw(geo, WINDOW_BLOCK)?;
    Ok(check_after(report, &hashes, &raw, &status, backup))
}

fn write_log(path: Option<&Path>, text: &str) {
    if let Some(p) = path {
        match std::fs::write(p, text) {
            Ok(()) => println!("  log: {}", p.display()),
            Err(e) => eprintln!("prisme-g2-restore: {}: {e}", p.display()),
        }
    }
}

fn open_port(port: &str, wait: u64) -> Result<PathBuf, String> {
    if port != "auto" {
        return Ok(PathBuf::from(port));
    }
    eprintln!("  waiting for the calculator's data port (USB 0525:a4a7, interface 02), up to {wait} s ...");
    let t = Instant::now();
    loop {
        if let Some(p) = data_port() {
            // Let udev set its permissions.
            std::thread::sleep(Duration::from_secs(2));
            eprintln!("  data port: {}", p.display());
            return Ok(p);
        }
        if t.elapsed() > Duration::from_secs(wait) {
            return Err("no data port appeared (is the restore kit's Linux running?)".into());
        }
        std::thread::sleep(Duration::from_millis(500));
    }
}
