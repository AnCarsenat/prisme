//! `prisme-g2-osinstall`, the computer's side of the Pr1sme install (run by
//! `tools/g2/osinstall/install-pr1sme.sh`).
//!
//! ```text
//! prisme-g2-osinstall images  --backup DIR --kit DIR --out DIR [--bad LIST]
//! prisme-g2-osinstall hello   [--port PATH|auto] [--wait SECS]
//! prisme-g2-osinstall install --backup DIR --kit DIR [--default pr1sme|menu] [--storage auto|keep|wipe] [--confirm "INSTALL PR1SME"] [--log FILE] [--port ..] [--wait ..]
//! prisme-g2-osinstall make-test-kit --out DIR [--code FILE] [--rootfs-bytes N]
//! ```
//!
//! `make-test-kit` (tests only): a synthetic G2 kit, U-Boot a stand-in with `--code`'s bytes at
//! its entry (the QEMU test's fake U-Boot), patterns for the rest.
//!
//! `--default`: what a start with no key does once installed (the header's default, read by the
//! boot menu): `pr1sme` (the default: Pr1sme at once) or `menu`. Changing it later: `install` again
//! with the other value (only the two header blocks differ).
//! `--storage`: Pr1sme's storage, blocks 512..4095 (the apps' files after a NAND boot): `auto` (the
//! default) keeps it when it holds UBI blocks, erases it when it holds something else (HP OS's
//! storage after `restore-hp.sh`), refuses a mix; `keep` keeps it whatever it holds; `wipe` erases
//! it (the files are gone).
//! `images` builds the image and checks it with the menu's own code (no device); `--bad`: more
//! blocks to skip (tests). `install` without `--confirm` prints the plan and writes nothing. The
//! backup gives HP's FCB layout (block 0) and the bad blocks it saw; it is also what
//! `tools/g2/restore/restore-hp.sh` needs to bring HP OS back. `--chip-blocks N`: a chip of N
//! blocks (tests). Exit status: 0 all good, 1 refused or failed, 2 bad usage.

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{Duration, Instant};

use prisme_g2_backup::nand::{Geometry, G2};
use prisme_g2_backup::port::{find_acm, Port};
use prisme_g2_backup::sha256::{hex, sha256};
use prisme_g2_install::backup::boot_blocks;
use prisme_g2_install::fcb::decode_hp;
use prisme_g2_install::images::config_from;
use prisme_g2_loader::config::{Config, HpStart};
use prisme_g2_loader::osimage::{REGION_BLOCKS, REGION_FIRST, SKIP_BYTES};
use prisme_g2_osinstall::host::{check_info, run, Session, StorageChoice, CONFIRM_INSTALL};
use prisme_g2_osinstall::image::{build, simulate, Image, Kit, KIT_FILES};
use prisme_g2_restore::backup::parse_blocks_tsv;

#[derive(Default)]
struct Args {
    backup: Option<PathBuf>,
    kit: Option<PathBuf>,
    out: Option<PathBuf>,
    port: Option<String>,
    wait: Option<u64>,
    log: Option<PathBuf>,
    confirm: Option<String>,
    chip_blocks: Option<u32>,
    bad: Vec<u32>,
    code: Option<PathBuf>,
    rootfs_bytes: Option<u64>,
    default: Option<String>,
    storage: Option<String>,
}

fn parse(args: &[String]) -> Result<Args, String> {
    let mut a = Args::default();
    let mut it = args.iter();
    while let Some(k) = it.next() {
        let v = it.next().ok_or_else(|| format!("{k} needs a value"))?;
        let num = |v: &str| v.parse::<u64>().map_err(|_| format!("{k}: {v:?} is not a number"));
        match k.as_str() {
            "--backup" => a.backup = Some(v.into()),
            "--kit" => a.kit = Some(v.into()),
            "--out" => a.out = Some(v.into()),
            "--port" => a.port = Some(v.clone()),
            "--wait" => a.wait = Some(num(v)?),
            "--log" => a.log = Some(v.into()),
            "--confirm" => a.confirm = Some(v.clone()),
            "--chip-blocks" => a.chip_blocks = Some(num(v)? as u32),
            "--code" => a.code = Some(v.into()),
            "--rootfs-bytes" => a.rootfs_bytes = Some(num(v)?),
            "--default" => a.default = Some(v.clone()),
            "--storage" => a.storage = Some(v.clone()),
            "--bad" => {
                a.bad = v
                    .split(',')
                    .filter(|s| !s.is_empty())
                    .map(|s| s.parse().map_err(|_| format!("--bad {v}")))
                    .collect::<Result<_, _>>()?
            }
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

type Layout = (prisme_g2_layout::geometry::Geometry, Config, Vec<u32>);

/// HP's FCB layout from the backup's block 0, and the blocks the backup saw bad in the region.
fn from_backup(dir: &Path, geo: &Geometry) -> Result<Layout, String> {
    let bb = boot_blocks(dir, geo)?;
    let hp = decode_hp(&bb.raw[0][..2112]).map_err(|e| format!("the backup's FCB: {e}"))?;
    let cfg = config_from(&hp.fcb, 4, 64, HpStart::Loader)?;
    let tsv =
        std::fs::read_to_string(dir.join("blocks.tsv")).map_err(|e| format!("{}/blocks.tsv: {e}", dir.display()))?;
    let bad = parse_blocks_tsv(&tsv)?.iter().filter(|r| r.bad && r.block >= REGION_FIRST).map(|r| r.block).collect();
    Ok((hp.fcb.geometry(), cfg, bad))
}

/// The skip map: the given bad blocks, and every region block past the chip (tests' small chips).
fn skip_of(bad: &[u32], geo: &Geometry) -> [u8; SKIP_BYTES] {
    let mut skip = [0u8; SKIP_BYTES];
    for i in 0..REGION_BLOCKS {
        let b = REGION_FIRST + i as u32;
        if bad.contains(&b) || b >= geo.blocks() {
            skip[i / 8] |= 1 << (i % 8);
        }
    }
    skip
}

/// The image, built and read back with the menu's code; the blocks it skips; a text.
fn image(a: &Args, geo: &Geometry, bad: &[u32]) -> Result<(Image, Vec<u32>, String), String> {
    let dir = a.backup.as_ref().ok_or("--backup DIR is required")?;
    let kdir = a.kit.as_ref().ok_or("--kit DIR is required (the G2 kit: tools/image/build.sh g2)")?;
    let (g, cfg, backup_bad) = from_backup(dir, geo)?;
    let mut all: Vec<u32> = backup_bad.iter().chain(bad).chain(&a.bad).copied().collect();
    all.sort_unstable();
    all.dedup();
    let kit = Kit::read(kdir)?;
    let default = match a.default.as_deref() {
        None | Some("pr1sme") => prisme_g2_loader::osimage::SLOT_PR1SME,
        Some("menu") => prisme_g2_loader::osimage::DEFAULT_MENU,
        Some(x) => return Err(format!("--default {x}: pr1sme or menu")),
    };
    let img = build(&kit, &skip_of(&all, geo), &g, &cfg, default)?;
    let entry = simulate(&img, &kit, &cfg)?;
    let h = &img.header;
    let mut t = format!(
        "  ok    the image: header in blocks {:?}, {} pages in blocks {}..{} (bad blocks skipped: {all:?})\n",
        h.header_blocks,
        h.stream_pages,
        img.blocks.keys().next().copied().unwrap_or(0),
        img.blocks.keys().last().copied().unwrap_or(0),
    );
    for (p, f) in h.parts.iter().zip(KIT_FILES) {
        t.push_str(&format!("  ok    {f}: {} bytes at {:#x}, SHA-256 {}\n", p.size, p.addr, hex(&p.sha256)));
    }
    t.push_str(&format!(
        "  ok    with no key at RESET: {}\n",
        if default == prisme_g2_loader::osimage::DEFAULT_MENU { "the boot menu" } else { "Pr1sme at once" }
    ));
    t.push_str(&format!(
        "  ok    the menu's own code over this image (osimage::find_header, load): every part byte for byte, every \
         SHA-256; U-Boot's entry {entry:#x}\n"
    ));
    Ok((img, all.into_iter().filter(|b| *b < geo.blocks()).collect(), t))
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
            return Err("no data port appeared (is the Pr1sme install kit's Linux running?)".into());
        }
        std::thread::sleep(Duration::from_millis(500));
    }
}

fn write_log(path: Option<&Path>, text: &str) {
    if let Some(p) = path {
        match std::fs::write(p, text) {
            Ok(()) => println!("  log: {}", p.display()),
            Err(e) => eprintln!("prisme-g2-osinstall: {}: {e}", p.display()),
        }
    }
}

fn device(a: &Args, install: bool) -> Result<(), String> {
    let geo = geometry(a);
    let choice = match a.storage.as_deref() {
        None => StorageChoice::Auto,
        Some(v) => StorageChoice::parse(v).ok_or_else(|| format!("--storage {v}: auto, keep or wipe"))?,
    };
    let confirmed = match a.confirm.as_deref() {
        Some(c) if c == CONFIRM_INSTALL => true,
        Some(c) => return Err(format!("--confirm {c:?} is not {CONFIRM_INSTALL:?}: nothing sent")),
        None => false,
    };
    let mut log = format!(
        "Pr1sme install ({}) with the backup {:?} and the kit {:?}\n",
        if install { "install" } else { "hello" },
        a.backup,
        a.kit
    );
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
    println!("  the calculator: pr1sme-osinstall, window 12..4095, Linux's bad blocks there: {bad_now:?}");
    if !install {
        write_log(a.log.as_deref(), &log);
        return Ok(());
    }
    let (img, bad, text) = match image(a, &geo, &bad_now) {
        Ok(x) => x,
        Err(e) => {
            log.push_str(&format!("\nREFUSED: {e}\n"));
            write_log(a.log.as_deref(), &log);
            return Err(e);
        }
    };
    print!("{text}");
    log.push_str(&format!("\n== the image\n{text}"));
    let r = match run(&mut s, &geo, &img.blocks, &bad, &bad_now, choice, confirmed) {
        Ok(r) => r,
        Err(e) => {
            println!("  REFUSED: {e}");
            log.push_str(&format!("\nREFUSED: {e}\n"));
            write_log(a.log.as_deref(), &log);
            return Err(e);
        }
    };
    print!("{}", r.text);
    log.push_str(&format!("\n== summary\n{}\n{}", r.text, r.log));
    write_log(a.log.as_deref(), &log);
    if r.ok {
        Ok(())
    } else {
        Err("the install did not complete: see above (nothing after the failed block was touched)".into())
    }
}

fn images(a: &Args) -> Result<(), String> {
    let geo = geometry(a);
    let out = a.out.as_ref().ok_or("--out DIR is required")?;
    let (img, _, text) = image(a, &geo, &[])?;
    print!("{text}");
    std::fs::create_dir_all(out).map_err(|e| format!("{}: {e}", out.display()))?;
    let mut list = String::new();
    for (b, raw) in &img.blocks {
        let f = out.join(format!("block{b}.bin"));
        std::fs::write(&f, raw).map_err(|e| format!("{}: {e}", f.display()))?;
        list.push_str(&format!("{b}\t{}\n", hex(&sha256(raw))));
    }
    std::fs::write(out.join("blocks.txt"), list).map_err(|e| e.to_string())?;
    std::fs::write(out.join("images.txt"), &text).map_err(|e| e.to_string())?;
    println!("  {} blocks in {}", img.blocks.len(), out.display());
    Ok(())
}

fn make_test_kit(a: &Args) -> Result<(), String> {
    let out = a.out.as_ref().ok_or("--out DIR is required")?;
    let code = match &a.code {
        Some(p) => std::fs::read(p).map_err(|e| format!("{}: {e}", p.display()))?,
        None => vec![0xFE, 0xFF, 0xFF, 0xEA], // b .
    };
    let kit = prisme_g2_osinstall::image::test_kit(&code, a.rootfs_bytes.unwrap_or(1_000_000) as usize);
    std::fs::create_dir_all(out).map_err(|e| format!("{}: {e}", out.display()))?;
    for (f, d) in KIT_FILES.iter().zip(&kit.parts) {
        std::fs::write(out.join(f), d).map_err(|e| e.to_string())?;
    }
    std::fs::write(out.join("KIT-INFO"), "TEST KIT, never for a calculator\nsource: test\n")
        .map_err(|e| e.to_string())?;
    Ok(())
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let cmd = args.first().map(String::as_str).unwrap_or("");
    let a = match parse(args.get(1..).unwrap_or(&[])) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("prisme-g2-osinstall: {e}");
            return ExitCode::from(2);
        }
    };
    let r = match cmd {
        "images" => images(&a),
        "hello" => device(&a, false),
        "install" => device(&a, true),
        "make-test-kit" => make_test_kit(&a),
        _ => {
            eprintln!("usage: prisme-g2-osinstall images|hello|install ... (see the source's header)");
            return ExitCode::from(2);
        }
    };
    match r {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("prisme-g2-osinstall: {e}");
            ExitCode::from(1)
        }
    }
}
