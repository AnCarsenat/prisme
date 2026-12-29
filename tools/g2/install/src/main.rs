//! `prisme-g2-install`, the computer's side of phase 4a (run by `tools/g2/install/install.sh`
//! and `uninstall.sh`).
//!
//! ```text
//! prisme-g2-install images    --backup DIR --loader ELF [--menu ELF] [--ramtest-loader ELF] --out DIR [--hp-start loader|rom] [--menu-on-reset REG:MASK:VALUE] [--write-chip FILE]
//! prisme-g2-install hello     --backup DIR [--loader ELF] [--port PATH|auto] [--wait SECS]
//! prisme-g2-install install   --backup DIR --loader ELF --confirm "INSTALL LOADER" [--hp-start loader|rom]
//!                             [--port PATH|auto] [--wait SECS] [--log FILE] [--stop-after N]
//! prisme-g2-install uninstall --backup DIR --confirm "UNINSTALL LOADER" [--loader ELF] [--allow-unknown]
//!                             [--port PATH|auto] [--wait SECS] [--log FILE]
//! prisme-g2-install make-test-chip --out DIR [--blocks N] [--fake-hp ELF] [--no-bad-block] [--bad-dcd-fw1]
//!                             [--bad-dcd-fw2] [--fw1-pages N]
//! prisme-g2-install find-port
//! ```
//!
//! `images` builds and checks blocks 0..3 (no device). `hello` asks the calculator what blocks
//! 0..3 hold (no write). `install` / `uninstall` check, write, check again. Common options:
//! `--chip-blocks N` (a chip of N blocks of the G2's block size: tests), `--allow-test-loader`
//! (a QEMU test build of the loader: tests only), `--menu ELF` (with `--loader`: the boot menu's
//! image, `p1ld-menu`, phase 4b; without it 3 held gives the USB loading mode, as in 4a),
//! `--ramtest-loader ELF` (`images` only: the RAM-test build, `p1ld-ramtest`, made into
//! `loader-ramtest.img` for `try-loader.sh`; never installed). `--stop-after N` stops an install after N
//! blocks (a test aid: an interruption). `make-test-chip` writes a synthetic backup folder
//! (tests). Exit status: 0 all good, 1 refused or failed, 2 bad usage.

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{Duration, Instant};

use prisme_g2_backup::nand::{Geometry, G2};
use prisme_g2_backup::port::{find_acm, Port};
use prisme_g2_backup::sha256::{hex, sha256};
use prisme_g2_install::backup::{boot_blocks, BootBlocks};
use prisme_g2_install::fcb::{decode_hp, CHANGED};
use prisme_g2_install::images::{self, Images, BLOCKS};
use prisme_g2_install::session::{
    check_info, postcheck, precheck, write_plan, Mode, Session, CONFIRM_INSTALL, CONFIRM_UNINSTALL,
};
use prisme_g2_install::{elf, loader, synth};
use prisme_g2_layout::analysis::analyse;
use prisme_g2_layout::flash::{Chip, FileFlash};
use prisme_g2_loader::config::{HpStart, ResetRule};

const USAGE: &str = "usage: prisme-g2-install images --backup DIR --loader ELF [--menu ELF] [--ramtest-loader ELF] --out DIR [--hp-start loader|rom] [--write-chip FILE]
       prisme-g2-install hello --backup DIR [--loader ELF] [--port PATH|auto] [--wait SECS]
       prisme-g2-install install --backup DIR --loader ELF --confirm \"INSTALL LOADER\" [--hp-start loader|rom] [--menu-on-reset REG:MASK:VALUE] [--port PATH|auto] [--log FILE]
       prisme-g2-install uninstall --backup DIR --confirm \"UNINSTALL LOADER\" [--loader ELF] [--allow-unknown] [--port PATH|auto] [--log FILE]
       prisme-g2-install make-test-chip --out DIR [--blocks N] [--fake-hp ELF] [--no-bad-block] [--bad-dcd-fw1] [--bad-dcd-fw2] [--fw1-pages N]
       prisme-g2-install find-port
  (all: [--chip-blocks N] [--allow-test-loader] [--menu ELF]; install: [--stop-after N])";

#[derive(Default)]
struct Args {
    backup: Option<PathBuf>,
    loader: Option<PathBuf>,
    ramtest_loader: Option<PathBuf>,
    menu: Option<PathBuf>,
    out: Option<PathBuf>,
    write_chip: Option<PathBuf>,
    hp_start: Option<String>,
    menu_on_reset: Option<String>,
    port: Option<String>,
    wait: Option<u64>,
    log: Option<PathBuf>,
    confirm: Option<String>,
    chip_blocks: Option<u32>,
    stop_after: Option<usize>,
    blocks: Option<u32>,
    fw1_pages: Option<u32>,
    fake_hp: Option<PathBuf>,
    allow_test: bool,
    allow_unknown: bool,
    no_bad_block: bool,
    bad_dcd_fw1: bool,
    bad_dcd_fw2: bool,
}

fn parse(args: &[String]) -> Result<Args, String> {
    let mut a = Args::default();
    let mut it = args.iter();
    while let Some(k) = it.next() {
        match k.as_str() {
            "--allow-test-loader" => {
                a.allow_test = true;
                continue;
            }
            "--allow-unknown" => {
                a.allow_unknown = true;
                continue;
            }
            "--no-bad-block" => {
                a.no_bad_block = true;
                continue;
            }
            "--bad-dcd-fw1" => {
                a.bad_dcd_fw1 = true;
                continue;
            }
            "--bad-dcd-fw2" => {
                a.bad_dcd_fw2 = true;
                continue;
            }
            _ => {}
        }
        let v = it.next().ok_or_else(|| format!("{k} needs a value"))?;
        let num = |v: &str| v.parse::<u64>().map_err(|_| format!("{k}: {v:?} is not a number"));
        match k.as_str() {
            "--backup" => a.backup = Some(v.into()),
            "--loader" => a.loader = Some(v.into()),
            "--ramtest-loader" => a.ramtest_loader = Some(v.into()),
            "--menu" => a.menu = Some(v.into()),
            "--out" => a.out = Some(v.into()),
            "--write-chip" => a.write_chip = Some(v.into()),
            "--hp-start" => a.hp_start = Some(v.clone()),
            "--menu-on-reset" => a.menu_on_reset = Some(v.clone()),
            "--port" => a.port = Some(v.clone()),
            "--wait" => a.wait = Some(num(v)?),
            "--log" => a.log = Some(v.into()),
            "--confirm" => a.confirm = Some(v.clone()),
            "--chip-blocks" => a.chip_blocks = Some(num(v)? as u32),
            "--stop-after" => a.stop_after = Some(num(v)? as usize),
            "--blocks" => a.blocks = Some(num(v)? as u32),
            "--fw1-pages" => a.fw1_pages = Some(num(v)? as u32),
            "--fake-hp" => a.fake_hp = Some(v.into()),
            _ => return Err(format!("unknown argument {k:?}")),
        }
    }
    Ok(a)
}

fn data_port() -> Option<PathBuf> {
    find_acm(Path::new("/sys/class/tty"), "0525", "a4a7", "02")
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
    let a = match parse(args.get(1..).unwrap_or(&[])) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("prisme-g2-install: {e}\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    let r = match cmd {
        "images" => cmd_images(&a),
        "hello" => cmd_device(&a, None),
        "install" => cmd_device(&a, Some(Mode::Install)),
        "uninstall" => cmd_device(&a, Some(Mode::Uninstall { allow_unknown: a.allow_unknown })),
        "make-test-chip" => cmd_make_test_chip(&a),
        _ => {
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        }
    };
    match r {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("prisme-g2-install: {e}");
            ExitCode::from(1)
        }
    }
}

fn geometry(a: &Args) -> Geometry {
    match a.chip_blocks {
        Some(n) => Geometry { size: u64::from(n) * u64::from(G2.erasesize), ..G2 },
        None => G2,
    }
}

fn hp_start(a: &Args) -> Result<HpStart, String> {
    match a.hp_start.as_deref() {
        None | Some("loader") => Ok(HpStart::Loader),
        Some("rom") => Ok(HpStart::Rom),
        Some(x) => Err(format!("--hp-start {x}: loader or rom")),
    }
}

/// `--menu-on-reset REG:MASK:VALUE` (phase 4b, off when absent): a plain RESET opens the boot menu
/// when `(REG & MASK) == VALUE`, REG one of `srsr`, `hpsr`, `lpsr`. Only from the owner's H2
/// readings (`tools/g2/facts`, docs/GUIDE.md): the rule must tell RESET from On.
fn menu_on_reset(a: &Args) -> Result<Option<ResetRule>, String> {
    match a.menu_on_reset.as_deref() {
        None => Ok(None),
        Some(r) => ResetRule::parse(r).map(Some).ok_or_else(|| {
            format!("--menu-on-reset {r}: REG:MASK:VALUE, REG srsr, hpsr or lpsr, MASK not 0, VALUE inside MASK (hex)")
        }),
    }
}

/// Builds the install images from the backup and the loader, and checks them on this computer
/// (no device): the text of the checks, and the images.
fn prepare(a: &Args, backup: &BootBlocks) -> Result<(Images, String), String> {
    let dir = a.backup.as_ref().ok_or("--backup DIR is required")?;
    let elf_path = a.loader.as_ref().ok_or("--loader ELF is required (tools/g2/install/build-loader.sh)")?;
    let bytes = std::fs::read(elf_path).map_err(|e| format!("{}: {e}", elf_path.display()))?;
    let elf = elf::parse(&bytes).map_err(|e| format!("{}: {e}", elf_path.display()))?;
    let menu_elf = match &a.menu {
        Some(p) => {
            let b = std::fs::read(p).map_err(|e| format!("{}: {e}", p.display()))?;
            Some(elf::parse(&b).map_err(|e| format!("{}: {e}", p.display()))?)
        }
        None => None,
    };
    let img = images::build_with(&backup.raw, &elf, menu_elf.as_ref(), hp_start(a)?, menu_on_reset(a)?, a.allow_test)?;
    let mut t = String::new();
    t.push_str(&format!(
        "  loader: {} pages ({} bytes of code and data, budget 9 pages: one 18 KiB unit of the ROM's NAND load), \
         image SHA-256 {}{}\n",
        img.loader.pages,
        img.loader.code,
        hex(&sha256(&img.loader.bytes)),
        if img.loader.test_build { "  (QEMU TEST BUILD)" } else { "" }
    ));
    match &img.menu {
        Some(m) => t.push_str(&format!(
            "  boot menu: {} pages at pages {}..{} of each block ({} bytes of code and data), image SHA-256 {}, hash {:08x}{}\n",
            m.pages,
            loader::MENU_PAGE,
            loader::MENU_PAGE + m.pages - 1,
            m.code,
            hex(&sha256(&m.bytes)),
            m.hash,
            if m.test_build { "  (QEMU TEST BUILD)" } else { "" }
        )),
        None => t.push_str("  boot menu: none (3 held gives the USB loading mode, as in 4a)\n"),
    }
    t.push_str(&format!(
        "  how HP starts: {}\n",
        match img.config.hp_start {
            HpStart::Loader =>
                "the loader reads HP's firmware 1 (else 2) as the ROM would; the ROM's secondary boot if both fail",
            HpStart::Rom =>
                "the ROM's secondary boot (HP's firmware 1 as the new FCB's Firmware 2), after one warm reset",
        }
    ));
    t.push_str(&format!(
        "  a plain RESET: {}\n",
        match img.config.menu_on_reset {
            None => "as On (HP, or the key held); the boot menu with 3 held".to_string(),
            Some(r) => format!(
                "the boot menu when ({} & {:#x}) == {:#x} (--menu-on-reset), else as On; 3 held: the menu",
                r.source.name(),
                r.mask,
                r.value
            ),
        }
    ));
    t.push_str(&format!(
        "  re-encoding HP's FCB with the installer's BCH40 encoder gives HP's stored bytes: {}\n",
        if img.hp.reencodes { "yes" } else { "NO" }
    ));
    for (w, name) in CHANGED {
        let old = u32::from_le_bytes(img.hp.payload[4 * w..4 * w + 4].try_into().expect("4 bytes"));
        let new: Vec<String> = (0..BLOCKS)
            .map(|k| {
                let p = prisme_g2_install::fcb::new_payload(&img.hp, k, img.loader.pages);
                u32::from_le_bytes(p[4 * w..4 * w + 4].try_into().expect("4 bytes")).to_string()
            })
            .collect();
        t.push_str(&format!("  FCB {name}: {old} -> {} (copies 0..3)\n", new.join("/")));
    }
    t.push_str("  FCB: every other field, the reserved words and the metadata unchanged; checksum recomputed; byte 2048 = 0xFF\n");
    for (k, b) in img.blocks.iter().enumerate() {
        let written = b.chunks(images::RAW).filter(|p| p.iter().any(|x| *x != 0xFF)).count();
        t.push_str(&format!(
            "  block {k}: install image SHA-256 {} ({written} pages written, {} erased); backup's {}\n",
            hex(&sha256(b)),
            64 - written,
            backup.sha256[k]
        ));
    }
    // The whole chip after the install, decoded.
    let chip = match a.chip_blocks {
        Some(n) => Chip::g2(n),
        None => Chip::g2(4096),
    };
    let path = dir.join("nand-raw.bin");
    let mut f = FileFlash::open(&path, chip).map_err(|e| format!("{}: {e}", path.display()))?;
    let before = analyse(&mut f, 0).map_err(|e| format!("analysing the backup: {e}"))?;
    let v = images::verify_chip(&mut f, &img, &before).map_err(|e| format!("analysing the installed chip: {e}"))?;
    t.push_str("  the chip after the install, decoded by tools/g2/layout:\n");
    t.push_str(&v.text());
    // The loader's own logic over that chip. Required when the loader starts HP itself (the
    // default): a chip whose HP image it cannot read would always fall back to the ROM.
    let mut same = true;
    match images::simulate(&mut f, &img) {
        Ok((entry, copied, summary)) => {
            let hp_fw1 = img.config.fw[0];
            let by_layout = images::hp_image_by_layout(&mut f, &img.hp.fcb, hp_fw1, &before.dbbt_bad)
                .map_err(|e| e.to_string())?
                .ok_or("HP's firmware 1 does not read with tools/g2/layout")?;
            same = copied == by_layout;
            t.push_str(&format!(
                "  {}  the loader's own logic over that chip: self-test finds its pages, reads HP's firmware 1 ({} bytes, \
                 SHA-256 {}) = tools/g2/layout's reading: {}; entry inside the image: {}\n",
                if same { "ok  " } else { "FAIL" },
                copied.len(),
                hex(&sha256(&copied)),
                if same { "yes" } else { "NO" },
                if entry >= 0x8000_0000 { "yes" } else { "no" },
            ));
            t.push_str(&format!(
                "  ok    HP's firmware 1 DCD under the loader's rules (CCM, CCM analog, IOMUXC, MMDC, DRAM): {} writes, {} \
                 checks, {} NOPs\n",
                summary.writes, summary.checks, summary.nops
            ));
        }
        Err(e) if img.config.hp_start == HpStart::Rom || a.allow_test => {
            t.push_str(&format!(
                "  note  the loader would not start HP's firmware 1 itself ({e}): the ROM's start remains\n"
            ));
        }
        Err(e) => {
            return Err(format!(
                "{t}  FAIL  the loader would not start HP's firmware 1 itself: {e}.\n\
                 Nothing may be written with --hp-start loader; --hp-start rom lets the ROM start HP (review first)."
            ));
        }
    }
    // The boot menu's image, as the first stage would load it from each block.
    let mut menu_ok = true;
    match images::simulate_menu(&mut f, &img) {
        Ok(Some((entry, writes))) => t.push_str(&format!(
            "  ok    the boot menu's image as the first stage loads it, from each of blocks 0..3: headers, Pr1sme's DCD \
             under the loader's rules ({writes} writes), the copy, the hash; entry {entry:#x}\n"
        )),
        Ok(None) => {}
        Err(e) => {
            menu_ok = false;
            t.push_str(&format!("  FAIL  the boot menu's image: {e}\n"));
        }
    }
    // Firmware 2's DCD (the loader's second choice): counts only.
    let mut r = prisme_g2_loader::boot::Reader::new(&img.config).ok_or("reader")?;
    let mut ov = images::Overlay { base: &mut f, blocks: vec![] };
    let mut bad = prisme_g2_loader::boot::BadBlocks::NONE;
    for (i, b) in before.dbbt_bad.iter().take(prisme_g2_loader::boot::MAX_BAD).enumerate() {
        bad.list[i] = *b;
        bad.n = i + 1;
    }
    match prisme_g2_loader::boot::first_page(img.config.fw[1], &mut r, &mut ov, &bad) {
        Ok((_, Some(s))) => t.push_str(&format!(
            "  ok    HP's firmware 2 headers and DCD under the loader's rules: {} writes, {} checks, {} NOPs\n",
            s.writes, s.checks, s.nops
        )),
        Ok((_, None)) => t.push_str("  ok    HP's firmware 2 headers good, no DCD\n"),
        Err(e) => t.push_str(&format!(
            "  note  HP's firmware 2 would be refused by the loader ({e:?}): the ROM's secondary boot remains\n"
        )),
    }
    if !v.ok() || !same || !menu_ok {
        return Err(format!("{t}the install images FAILED their checks (above): nothing may be written"));
    }
    Ok((img, t))
}

fn cmd_images(a: &Args) -> Result<(), String> {
    let geo = geometry(a);
    let dir = a.backup.as_ref().ok_or("--backup DIR is required")?;
    let out = a.out.as_ref().ok_or("--out DIR is required")?;
    let backup = boot_blocks(dir, &geo)?;
    let (img, text) = prepare(a, &backup)?;
    std::fs::create_dir_all(out).map_err(|e| format!("{}: {e}", out.display()))?;
    let mut sums = String::new();
    for (k, b) in img.blocks.iter().enumerate() {
        let name = format!("block{k}.bin");
        std::fs::write(out.join(&name), b).map_err(|e| format!("{name}: {e}"))?;
        sums.push_str(&format!("{}  {name}\n", hex(&sha256(b))));
    }
    std::fs::write(out.join("loader.img"), &img.loader.bytes).map_err(|e| e.to_string())?;
    sums.push_str(&format!("{}  loader.img\n", hex(&sha256(&img.loader.bytes))));
    if let Some(m) = &img.menu {
        std::fs::write(out.join("menu.img"), &m.bytes).map_err(|e| e.to_string())?;
        sums.push_str(&format!("{}  menu.img\n", hex(&sha256(&m.bytes))));
    }
    // The RAM-test image (try-loader.sh), with the configuration's RAM-test flag set (word 24), so
    // that it proves its NAND reader on HP's own image instead of its own pages, which are not in
    // the NAND then: from the RAM-test build (--ramtest-loader: the same sources with the GPMI
    // start-up, since the ROM's serial downloader leaves the NAND controller off; never installed),
    // or, for the QEMU tests, from a QEMU test build given as --loader.
    let ram = match &a.ramtest_loader {
        Some(p) => {
            let e = elf::parse(&std::fs::read(p).map_err(|e| format!("{}: {e}", p.display()))?)?;
            Some(loader::build_ramtest(&e, img.config)?.bytes)
        }
        None if img.loader.test_build => {
            let mut ram = img.loader.bytes.clone();
            let cfg = prisme_g2_loader::config::Config { ram_test: true, ..img.config };
            ram[prisme_g2_loader::config::OFFSET..prisme_g2_loader::config::OFFSET + prisme_g2_loader::config::LEN]
                .copy_from_slice(&cfg.encode());
            prisme_g2_loader::config::swap_fix(&mut ram);
            Some(ram)
        }
        None => None,
    };
    if let Some(ram) = &ram {
        std::fs::write(out.join("loader-ramtest.img"), ram).map_err(|e| e.to_string())?;
        sums.push_str(&format!("{}  loader-ramtest.img\n", hex(&sha256(ram))));
    }
    std::fs::write(out.join("SHA256SUMS"), &sums).map_err(|e| e.to_string())?;
    std::fs::write(out.join("images.txt"), &text).map_err(|e| e.to_string())?;
    if let Some(chip) = &a.write_chip {
        let mut raw = std::fs::read(dir.join("nand-raw.bin")).map_err(|e| e.to_string())?;
        for (k, b) in img.blocks.iter().enumerate() {
            raw[k * b.len()..(k + 1) * b.len()].copy_from_slice(b);
        }
        std::fs::write(chip, raw).map_err(|e| format!("{}: {e}", chip.display()))?;
    }
    println!(
        "{text}  images written to {} (blocks 0..3, loader.img, menu.img{}, SHA256SUMS)",
        out.display(),
        if ram.is_some() { ", loader-ramtest.img" } else { "" }
    );
    Ok(())
}

fn cmd_make_test_chip(a: &Args) -> Result<(), String> {
    let out = a.out.as_ref().ok_or("--out DIR is required")?;
    let code = match &a.fake_hp {
        Some(p) => {
            let e = elf::parse(&std::fs::read(p).map_err(|e| format!("{}: {e}", p.display()))?)?;
            let seg = e.segments.iter().find(|s| s.filesz > 0).ok_or("no loadable segment")?;
            if seg.paddr != 0x8000_2000 || e.entry != 0x8000_2000 {
                return Err("the fake HP must be linked at 0x80002000".into());
            }
            Some(seg.data.clone())
        }
        None => None,
    };
    let o = synth::Opts {
        blocks: a.blocks.unwrap_or(80),
        bad_block_in_fw1: !a.no_bad_block,
        bad_dcd_fw1: a.bad_dcd_fw1,
        bad_dcd_fw2: a.bad_dcd_fw2,
        code,
        fw1_pages: a.fw1_pages.unwrap_or(70),
        ..Default::default()
    };
    if o.blocks < 80 {
        return Err("a test chip needs at least 80 blocks (HP's firmware 2 is at block 74)".into());
    }
    let chip = synth::make(&o);
    synth::write_backup(out, &chip).map_err(|e| e.to_string())?;
    let info = format!(
        "fw1_len={}\nfw1_sum={:08x}\nfw2_len={}\nfw2_sum={:08x}\nbad={:?}\n",
        chip.fw1.len(),
        synth::fake_hp_sum(&chip.fw1),
        chip.fw2.len(),
        synth::fake_hp_sum(&chip.fw2),
        chip.bad
    );
    std::fs::write(out.join("expected.txt"), &info).map_err(|e| e.to_string())?;
    print!("{info}");
    Ok(())
}

fn open_port(port: &str, wait: u64) -> Result<PathBuf, String> {
    if port != "auto" {
        return Ok(PathBuf::from(port));
    }
    eprintln!("  waiting for the calculator's data port (USB 0525:a4a7, interface 02), up to {wait} s ...");
    let t = Instant::now();
    loop {
        if let Some(p) = data_port() {
            std::thread::sleep(Duration::from_secs(2));
            eprintln!("  data port: {}", p.display());
            return Ok(p);
        }
        if t.elapsed() > Duration::from_secs(wait) {
            return Err("no data port appeared (is the install kit's Linux running?)".into());
        }
        std::thread::sleep(Duration::from_millis(500));
    }
}

fn write_log(path: Option<&Path>, text: &str) {
    if let Some(p) = path {
        match std::fs::write(p, text) {
            Ok(()) => println!("  log: {}", p.display()),
            Err(e) => eprintln!("prisme-g2-install: {}: {e}", p.display()),
        }
    }
}

/// `hello` (mode `None`), `install`, `uninstall`.
fn cmd_device(a: &Args, mode: Option<Mode>) -> Result<(), String> {
    let geo = geometry(a);
    let dir = a.backup.as_ref().ok_or("--backup DIR is required")?;
    let backup = boot_blocks(dir, &geo)?;
    let hp = decode_hp(&backup.raw[0][..images::RAW]).map_err(|e| format!("the backup's FCB: {e}"))?;
    let mut log = format!(
        "Pr1sme phase 4a ({}) with the backup {}\n",
        match mode {
            None => "hello",
            Some(Mode::Install) => "install",
            Some(Mode::Uninstall { .. }) => "uninstall",
        },
        dir.display()
    );
    for (k, h) in backup.sha256.iter().enumerate() {
        log.push_str(&format!("backup block {k} SHA-256 {h}\n"));
    }
    // The install images (always for install; for the others when a loader is given).
    let prepared = if mode == Some(Mode::Install) || a.loader.is_some() {
        let (img, text) = match prepare(a, &backup) {
            Ok(x) => x,
            Err(e) => {
                log.push_str(&format!("\n{e}\n"));
                write_log(a.log.as_deref(), &log);
                return Err(e);
            }
        };
        println!("== the install images, checked on this computer\n{text}");
        log.push_str(&format!("\n== the install images\n{text}"));
        Some(img)
    } else {
        None
    };
    match mode {
        Some(Mode::Install) if a.confirm.as_deref() != Some(CONFIRM_INSTALL) => {
            return Err(format!("install needs --confirm \"{CONFIRM_INSTALL}\" (typed by the owner): nothing sent"));
        }
        Some(Mode::Uninstall { .. }) if a.confirm.as_deref() != Some(CONFIRM_UNINSTALL) => {
            return Err(format!(
                "uninstall needs --confirm \"{CONFIRM_UNINSTALL}\" (typed by the owner): nothing sent"
            ));
        }
        _ => {}
    }
    let path = open_port(a.port.as_deref().unwrap_or("auto"), a.wait.unwrap_or(300))?;
    let mut link = Port::open(&path)
        .map_err(|e| format!("{}: {e} (permissions: docs/GUIDE.md, the udev rule)", path.display()))?;
    let mut s = Session::new(&mut link);
    let info = s.hello()?;
    log.push_str("\n== the calculator (HELLO)\n");
    for (k, v) in &info {
        log.push_str(&format!("{k}={v}\n"));
    }
    if let Err(e) = check_info(&info, &geo) {
        log.push_str(&format!("\nREFUSED: {e}\n"));
        write_log(a.log.as_deref(), &log);
        return Err(e);
    }
    for (k, v) in info.iter().filter(|(k, v)| k.starts_with("kmsg") && v.contains("write window")) {
        println!("  kernel ({k}): {v}");
    }
    let mut now = Vec::new();
    for b in 0..BLOCKS {
        let (raw, st) = s.raw(&geo, b)?;
        if st.iter().any(|x| *x != 0) {
            let e = format!("block {b} has pages the calculator cannot read: not writing");
            log.push_str(&format!("\nREFUSED: {e}\n"));
            write_log(a.log.as_deref(), &log);
            return Err(e);
        }
        now.push(raw);
    }
    let image_blocks = prepared.as_ref().map(|i| i.blocks.as_slice());
    let check_mode = mode.unwrap_or(Mode::Uninstall { allow_unknown: true });
    let pre = precheck(check_mode, &now, &backup.raw, image_blocks, &hp);
    let (plan, text) = match pre {
        Ok(x) => x,
        Err(e) => {
            println!("== blocks 0..3 on the calculator now\n{e}");
            log.push_str(&format!("\n== before\nREFUSED:\n{e}\n"));
            write_log(a.log.as_deref(), &log);
            return Err("refused before writing (above)".into());
        }
    };
    println!("== blocks 0..3 on the calculator now\n{text}");
    log.push_str(&format!("\n== before\n{text}"));
    let Some(mode) = mode else {
        write_log(a.log.as_deref(), &log);
        return Ok(());
    };
    if plan.is_empty() {
        let m = "blocks 0..3 already hold exactly the backup's bytes: nothing to write";
        println!("  {m}");
        log.push_str(&format!("{m}\n"));
        write_log(a.log.as_deref(), &log);
        return Ok(());
    }
    let targets: Vec<Vec<u8>> = match mode {
        Mode::Install => prepared.as_ref().expect("images for an install").blocks.clone(),
        Mode::Uninstall { .. } => backup.raw.clone(),
    };
    println!("== writing blocks {plan:?}, in this order, each verified before the next");
    log.push_str(&format!("\n== the writes: blocks {plan:?}\n"));
    let stop = if mode == Mode::Install { a.stop_after } else { None };
    let (ok, written, text, wlog) = write_plan(&mut s, &plan, &targets, stop);
    println!("{text}");
    log.push_str(&text);
    log.push_str(&wlog);
    let (ok2, after) = postcheck(&mut s, &geo, &written, &targets, &now);
    let verdict = match (mode, ok && ok2) {
        (Mode::Install, true) => "INSTALLED: blocks 3, 2, 1 and 0 hold the new FCB and the loader, each read back byte for \
                                   byte. With no key held, the calculator starts HP as before; hold 2 at RESET for USB \
                                   loading mode."
            .to_string(),
        (Mode::Uninstall { .. }, true) => "UNINSTALLED: blocks 0..3 hold exactly the backup's bytes again (read back byte \
                                           for byte): the calculator's NAND is as it was backed up."
            .to_string(),
        (Mode::Install, false) => format!(
            "THE INSTALL DID NOT COMPLETE (lines marked FAIL or stop). Blocks written: {written:?}. Block 0 is {}: {}",
            if written.contains(&0) { "written" } else { "untouched (HP's FCB copy 0)" },
            "the ROM reads it first, HP boots as before. Run tools/g2/install/uninstall.sh to put blocks 0..3 back."
        ),
        (Mode::Uninstall { .. }, false) => format!(
            "THE UNINSTALL DID NOT COMPLETE (lines marked FAIL). Blocks written: {written:?}. Run uninstall.sh again; if it \
             keeps failing, keep the calculator as it is and send the log."
        ),
    };
    println!("== after, checked on this computer\n{after}\n{verdict}");
    log.push_str(&format!("\n== after\n{after}\n{verdict}\n"));
    let hashes = s.hashes(0, BLOCKS).unwrap_or_default();
    for (k, h) in hashes.iter().enumerate() {
        log.push_str(&format!("block {k} now SHA-256 {h}\n"));
    }
    write_log(a.log.as_deref(), &log);
    if ok && ok2 {
        Ok(())
    } else {
        Err("not completed (above)".into())
    }
}
