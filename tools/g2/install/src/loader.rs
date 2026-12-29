//! The loader's boot images: the first stage as the boot ROM loads it, built from the loader's
//! ELF file (`platform/g2-loader/firmware`, `p1ld`, `tools/g2/install/build-loader.sh`) and its
//! configuration block; and the boot menu's image (`p1ld-menu`, the second stage), which the
//! first stage loads into DRAM.
//!
//! The first stage:
//!
//! | Offset | Content |
//! |---|---|
//! | `0x000` | zero |
//! | `0x400` | IVT: tag `0xD1`, length 32, version `0x41`; entry (the ELF's, [`ENTRY`] `0x009074c0`); no DCD; boot data at `0x00907420`; self `0x00907400`; no CSF |
//! | `0x420` | boot data: start `0x00907000`, length (the image, whole pages), no plugin |
//! | `0x440` | the configuration block (`prisme_g2_loader::config`) |
//! | `0x4c0` | the ELF's one loadable segment (code, read-only data, data) |
//! | | zero up to a whole number of 2048-byte pages, at most [`MAX_PAGES`] (9: one 18 KiB unit of the ROM's NAND load, install-design §9) |
//!
//! The boot menu's image ([`build_menu`]), at [`prisme_g2_loader::boot::MENU_BASE`] in DRAM:
//!
//! | Offset | Content |
//! |---|---|
//! | `0x000` | zero |
//! | `0x400` | IVT: entry `MENU_BASE + 0x800`, DCD at `MENU_BASE + 0x42c`, boot data at `MENU_BASE + 0x420`, self `MENU_BASE + 0x400`, no CSF |
//! | `0x420` | boot data: start `MENU_BASE`, length (whole pages), no plugin |
//! | `0x42c` | the DCD: Pr1sme's DRAM set-up (`prisme_g2_loader::display::PRISME_DCD`, the RAM-boot kit's) as write commands |
//! | `0x800` | the ELF's one loadable segment |

use prisme_g2_loader::config::{self, Config};

use crate::elf::Elf;

/// Where the ROM puts the image: the start of the on-chip RAM's free area.
pub const BASE: u32 = 0x0090_7000;
/// Where the code starts (the IVT's entry), right after the configuration block.
pub const ENTRY: u32 = BASE + 0x4c0;
/// The first stage's size budget in NAND: 9 pages (18 KiB, IVT included), one unit of the ROM's
/// NAND load, as 4a's image (install-design §9: 4b's 13 pages hung on the device).
pub const MAX_PAGES: usize = 9;
/// Where the first stage's memory (image, .bss, stack) must end: where 4a's did (link.x).
pub const MEM_END: u64 = 0x0090_F760;
/// The boot menu's image: its first page in each of blocks 0..3, and its entry.
pub const MENU_PAGE: u32 = 16;
pub const MENU_ENTRY: u32 = prisme_g2_loader::boot::MENU_BASE + 0x800;
/// Page size.
pub const PAGE: usize = 2048;
/// The marker of a QEMU test build (`firmware/src/qemu.rs`).
pub const TEST_MARKER: &[u8] = b"P1LD-QEMU-TEST!!";
/// The marker of the RAM-test build (feature `ramtest`, `firmware/src/main.rs`): the first stage
/// with the GPMI start-up, for `try-loader.sh` only. Never installed: [`build`] refuses it; only
/// [`build_ramtest`] makes an image of it, the RAM test's, with the RAM-test flag set.
pub const RAMTEST_MARKER: &[u8] = b"P1LD-RAMTEST!!!!";

/// The loader's image and what it is made of.
#[derive(Debug, Clone)]
pub struct LoaderImage {
    /// The bytes, whole pages.
    pub bytes: Vec<u8>,
    /// Pages (N: Firmware1's pages in the new FCB).
    pub pages: u32,
    /// The ELF's code and data bytes.
    pub code: usize,
    /// A QEMU test build.
    pub test_build: bool,
}

fn put(b: &mut [u8], at: usize, v: u32) {
    b[at..at + 4].copy_from_slice(&v.to_le_bytes());
}

fn has(data: &[u8], marker: &[u8]) -> bool {
    data.windows(marker.len()).any(|w| w == marker)
}

/// Builds the image. `cfg.own_pages` is set here (to the image's pages). A test build is
/// refused unless `allow_test`; the RAM-test build always (it is never installed: see
/// [`build_ramtest`]).
pub fn build(elf: &Elf, cfg: Config, allow_test: bool) -> Result<(LoaderImage, Config), String> {
    if elf.segments.iter().any(|s| has(&s.data, RAMTEST_MARKER)) {
        return Err("this is the RAM-TEST build of the loader (feature ramtest): never installed, refused".into());
    }
    build_any(elf, cfg, allow_test)
}

/// The RAM test's image (`try-loader.sh`): the RAM-test build (feature `ramtest`, which must carry
/// its marker) with the install's configuration `cfg` and the RAM-test flag set (word 24). Under
/// the same size and memory limits as the install image. Never written to the NAND: nothing
/// that installs takes this path.
pub fn build_ramtest(elf: &Elf, cfg: Config) -> Result<LoaderImage, String> {
    if !elf.segments.iter().any(|s| has(&s.data, RAMTEST_MARKER)) {
        return Err("--ramtest-loader: not the RAM-test build of the loader (build-loader.sh builds it)".into());
    }
    let (img, _) = build_any(elf, Config { ram_test: true, ..cfg }, false)?;
    Ok(img)
}

fn build_any(elf: &Elf, mut cfg: Config, allow_test: bool) -> Result<(LoaderImage, Config), String> {
    if elf.entry != ENTRY {
        return Err(format!("the loader's entry is {:#x}, expected {ENTRY:#x} (link.x)", elf.entry));
    }
    let segs: Vec<_> = elf.segments.iter().filter(|s| s.filesz > 0).collect();
    if segs.len() != 1 || segs[0].paddr != ENTRY {
        return Err(format!(
            "the loader must have one loadable segment at {ENTRY:#x} (link.x PHDRS), found {:?}",
            segs.iter().map(|s| (s.paddr, s.filesz)).collect::<Vec<_>>()
        ));
    }
    let seg = segs[0];
    let at = (ENTRY - BASE) as usize;
    let end = at + seg.data.len();
    let pages = end.div_ceil(PAGE);
    if pages > MAX_PAGES {
        return Err(format!(
            "the loader is {pages} pages, over its budget of {MAX_PAGES} (one 18 KiB unit of the ROM's NAND load)"
        ));
    }
    // .bss and the stack (link.x: at least 14 KiB) below MEM_END.
    let mem_end = u64::from(seg.paddr) + u64::from(seg.memsz);
    if mem_end + 14 * 1024 > MEM_END {
        return Err(format!("the loader's memory ends at {mem_end:#x}: with 14 KiB of stack, past {MEM_END:#x}"));
    }
    let test_build = seg.data.windows(TEST_MARKER.len()).any(|w| w == TEST_MARKER);
    if test_build && !allow_test {
        return Err("this is a QEMU TEST build of the loader (feature qemu-test): refused for the calculator".into());
    }
    let mut b = vec![0u8; pages * PAGE];
    b[at..end].copy_from_slice(&seg.data);
    b[0x400..0x404].copy_from_slice(&[0xD1, 0x00, 0x20, 0x41]);
    put(&mut b, 0x404, ENTRY);
    put(&mut b, 0x408, 0);
    put(&mut b, 0x40c, 0); // no DCD: the loader needs no DRAM
    put(&mut b, 0x410, BASE + 0x420);
    put(&mut b, 0x414, BASE + 0x400);
    put(&mut b, 0x418, 0); // no CSF
    put(&mut b, 0x41c, 0);
    put(&mut b, 0x420, BASE);
    put(&mut b, 0x424, (pages * PAGE) as u32);
    put(&mut b, 0x428, 0);
    cfg.own_pages = pages as u32;
    cfg.check().map_err(|e| format!("the loader's configuration is refused: {e:?}"))?;
    // _start and p1ld_swap_fix end below image offset 0x700 (link.x): the bytes they write back
    // must lie above them (install-design §9.8).
    if cfg.swap.is_some_and(|(byte, _)| byte < 0x700) {
        return Err("the marker swap's position is inside the loader's start-up code (below offset 0x700)".into());
    }
    b[config::OFFSET..config::OFFSET + config::LEN].copy_from_slice(&cfg.encode());
    // The image's bytes at the marker swap's position, for _start to write back whatever the
    // ROM did there (install-design §9.8).
    config::swap_fix(&mut b);
    Ok((LoaderImage { bytes: b, pages: pages as u32, code: seg.data.len(), test_build }, cfg))
}

/// The boot menu's image and what it is made of.
#[derive(Debug, Clone)]
pub struct MenuImage {
    /// The bytes, whole pages.
    pub bytes: Vec<u8>,
    pub pages: u32,
    /// The ELF's code and data bytes.
    pub code: usize,
    /// [`prisme_g2_loader::boot::fnv1a`] of the bytes (the configuration names it).
    pub hash: u32,
    pub test_build: bool,
}

/// Builds the boot menu's image from its ELF (`p1ld-menu`): IVT, boot data, Pr1sme's DRAM set-up
/// as its DCD, the code; checked as the first stage will (`image::plan`, `dcd::validate`).
pub fn build_menu(elf: &Elf, allow_test: bool) -> Result<MenuImage, String> {
    use prisme_g2_loader::boot::{fnv1a, FNV_INIT, MENU_BASE, MENU_MAX_PAGES};
    if elf.entry != MENU_ENTRY {
        return Err(format!("the menu's entry is {:#x}, expected {MENU_ENTRY:#x} (menu.x)", elf.entry));
    }
    let segs: Vec<_> = elf.segments.iter().filter(|s| s.filesz > 0).collect();
    if segs.len() != 1 || segs[0].paddr != MENU_ENTRY {
        return Err(format!("the menu must have one loadable segment at {MENU_ENTRY:#x} (menu.x)"));
    }
    let seg = segs[0];
    let end = 0x800 + seg.data.len();
    let pages = end.div_ceil(PAGE) as u32;
    if pages > MENU_MAX_PAGES {
        return Err(format!("the menu is {pages} pages, over its budget of {MENU_MAX_PAGES}"));
    }
    if u64::from(seg.paddr) + u64::from(seg.memsz) > u64::from(prisme_g2_loader::display::FB) {
        return Err("the menu's memory runs into the framebuffer".into());
    }
    let test_build = seg.data.windows(TEST_MARKER.len()).any(|w| w == TEST_MARKER);
    if test_build && !allow_test {
        return Err("this is a QEMU TEST build of the menu (feature qemu-test): refused for the calculator".into());
    }
    let mut b = vec![0u8; pages as usize * PAGE];
    b[0x800..end].copy_from_slice(&seg.data);
    b[0x400..0x404].copy_from_slice(&[0xD1, 0x00, 0x20, 0x41]);
    put(&mut b, 0x404, MENU_ENTRY);
    put(&mut b, 0x408, 0);
    put(&mut b, 0x40c, MENU_BASE + 0x42c);
    put(&mut b, 0x410, MENU_BASE + 0x420);
    put(&mut b, 0x414, MENU_BASE + 0x400);
    put(&mut b, 0x418, 0);
    put(&mut b, 0x41c, 0);
    put(&mut b, 0x420, MENU_BASE);
    put(&mut b, 0x424, pages * PAGE as u32);
    put(&mut b, 0x428, 0);
    let dcd = prisme_dcd();
    if 0x42c + dcd.len() > 0x800 {
        return Err("Pr1sme's DCD does not fit before the menu's code".into());
    }
    b[0x42c..0x42c + dcd.len()].copy_from_slice(&dcd);
    let plan = prisme_g2_loader::image::plan(&b[..PAGE], pages).map_err(|e| format!("the menu's headers: {e:?}"))?;
    if plan.start != MENU_BASE || plan.entry != MENU_ENTRY || plan.dcd != Some((0x42c, dcd.len())) {
        return Err(format!("the menu's headers do not read back: {plan:?}"));
    }
    prisme_g2_loader::dcd::validate(&dcd).map_err(|e| format!("Pr1sme's DCD under the loader's rules: {e:?}"))?;
    let hash = fnv1a(FNV_INIT, &b);
    Ok(MenuImage { bytes: b, pages, code: seg.data.len(), hash, test_build })
}

/// Pr1sme's DRAM set-up (`display::PRISME_DCD`) as a DCD: header (tag 0xD2, big-endian length,
/// version 0x41), one write-data command (0xCC, 32-bit, plain writes) with every (address, value).
pub fn prisme_dcd() -> Vec<u8> {
    let pairs = &prisme_g2_loader::display::PRISME_DCD;
    let cmd_len = 4 + 8 * pairs.len();
    let len = 4 + cmd_len;
    let mut d = vec![0xD2, (len >> 8) as u8, len as u8, 0x41];
    d.extend_from_slice(&[0xCC, (cmd_len >> 8) as u8, cmd_len as u8, 0x04]);
    for (a, v) in pairs {
        d.extend_from_slice(&a.to_be_bytes());
        d.extend_from_slice(&v.to_be_bytes());
    }
    d
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::elf::Segment;

    pub fn cfg() -> Config {
        use prisme_g2_loader::config::{FwRef, HpStart};
        Config {
            page_data: 2048,
            page_spare: 64,
            pages_per_block: 64,
            meta: 36,
            data0: 512,
            datan: 512,
            ecc_t: 4,
            nblocks: 3,
            swap: Some((1992, 4)),
            fw: [FwRef { start: 768, pages: 3918 }, FwRef { start: 4736, pages: 175 }],
            dbbt_start: 256,
            dbbt_copies: 4,
            dbbt_stride: 64,
            hp_start: HpStart::Loader,
            own_pages: 1,
            menu_on_reset: None,
            menu: None,
            ram_test: false,
        }
    }

    fn elf(len: usize, entry: u32) -> Elf {
        Elf {
            entry,
            segments: vec![Segment { paddr: ENTRY, filesz: len as u32, memsz: len as u32 + 64, data: vec![0x5a; len] }],
        }
    }

    #[test]
    fn the_ramtest_build_is_never_installed_and_only_its_image_has_the_flag() {
        let mut data = vec![0x5a; 6000];
        data[100..116].copy_from_slice(RAMTEST_MARKER);
        let rt = Elf {
            entry: ENTRY,
            segments: vec![Segment { paddr: ENTRY, filesz: 6000, memsz: 6064, data: data.clone() }],
        };
        assert!(build(&rt, cfg(), false).unwrap_err().contains("RAM-TEST"));
        assert!(build(&rt, cfg(), true).unwrap_err().contains("RAM-TEST"), "not even for tests");
        let img = build_ramtest(&rt, cfg()).unwrap();
        let c = Config::decode(&img.bytes[0x440..0x4c0]).unwrap();
        assert!(c.ram_test);
        assert_eq!(c.own_pages, img.pages);
        // Only the RAM-test build makes a RAM test's image; its limits are the install image's.
        assert!(build_ramtest(&elf(6000, ENTRY), cfg()).unwrap_err().contains("not the RAM-test build"));
        let mut big = data;
        big.resize(9 * 2048, 0x5a);
        let big = Elf {
            entry: ENTRY,
            segments: vec![Segment { paddr: ENTRY, filesz: 9 * 2048, memsz: 9 * 2048, data: big }],
        };
        assert!(build_ramtest(&big, cfg()).unwrap_err().contains("budget"));
    }

    #[test]
    fn builds_the_header_and_checks_the_budget() {
        let (img, c) = build(&elf(4000, ENTRY), cfg(), false).unwrap();
        assert_eq!(ENTRY, 0x0090_74c0);
        assert_eq!(img.pages, 3);
        assert_eq!(c.own_pages, 3);
        let b = &img.bytes;
        assert_eq!(b.len(), 3 * 2048);
        // The headers as the ROM and the layout crate read them.
        let ivt = prisme_g2_layout::structs::Ivt::parse(&b[0x400..]).unwrap();
        assert_eq!(
            (ivt.entry, ivt.self_addr, ivt.boot_data, ivt.dcd, ivt.csf),
            (ENTRY, BASE + 0x400, BASE + 0x420, 0, 0)
        );
        let bd = prisme_g2_layout::structs::BootData::parse(&b[0x420..]).unwrap();
        assert_eq!((bd.start, bd.length, bd.plugin), (BASE, 3 * 2048, 0));
        assert_eq!(Config::decode(&b[0x440..0x4c0]), Ok(c));
        assert!(b[..0x400].iter().all(|x| *x == 0));
        assert!(b[0x4c0..0x4c0 + 4000].iter().all(|x| *x == 0x5a));
        // The first stage: at most 9 pages (one 18 KiB unit of the ROM's NAND load), its memory
        // below 0x0090f760 with 14 KiB of stack.
        assert_eq!(build(&elf(9 * 2048 - 0x4c0, ENTRY), cfg(), false).unwrap().0.pages, 9);
        assert!(build(&elf(9 * 2048 - 0x4c0 + 1, ENTRY), cfg(), false).unwrap_err().contains("budget of 9"));
        let mut big = elf(8 * 2048, ENTRY);
        big.segments[0].memsz += 0x1000;
        assert!(build(&big, cfg(), false).unwrap_err().contains("0x90f760"));
        assert!(build(&elf(100, ENTRY + 4), cfg(), false).is_err());
        let mut t = elf(100, ENTRY);
        t.segments[0].data[10..26].copy_from_slice(TEST_MARKER);
        assert!(build(&t, cfg(), false).unwrap_err().contains("TEST"));
        assert!(build(&t, cfg(), true).unwrap().0.test_build);
    }

    #[test]
    fn builds_the_menu_image_with_prismes_dcd() {
        use prisme_g2_loader::boot::{fnv1a, FNV_INIT, MENU_BASE};
        let e = Elf {
            entry: MENU_ENTRY,
            segments: vec![Segment { paddr: MENU_ENTRY, filesz: 9000, memsz: 9100, data: vec![0x33; 9000] }],
        };
        let m = build_menu(&e, false).unwrap();
        assert_eq!((m.pages, m.bytes.len()), (6, 6 * 2048));
        assert_eq!(m.hash, fnv1a(FNV_INIT, &m.bytes));
        let plan = prisme_g2_loader::image::plan(&m.bytes[..2048], 6).unwrap();
        assert_eq!((plan.start, plan.length, plan.entry), (MENU_BASE, 6 * 2048, MENU_ENTRY));
        let (at, len) = plan.dcd.unwrap();
        let s = prisme_g2_loader::dcd::validate(&m.bytes[at..at + len]).unwrap();
        assert_eq!((s.writes, s.checks, s.nops), (prisme_g2_loader::display::PRISME_DCD.len() as u32, 0, 0));
        assert!(m.bytes[0x800..0x800 + 9000].iter().all(|x| *x == 0x33));
        // Wrong entry, over budget, a test build.
        assert!(build_menu(&Elf { entry: MENU_ENTRY + 4, ..e.clone() }, false).is_err());
        let big = Elf {
            entry: MENU_ENTRY,
            segments: vec![Segment {
                paddr: MENU_ENTRY,
                filesz: 48 * 2048,
                memsz: 48 * 2048,
                data: vec![0; 48 * 2048],
            }],
        };
        assert!(build_menu(&big, false).unwrap_err().contains("budget"));
        let mut t = e.clone();
        t.segments[0].data[10..26].copy_from_slice(TEST_MARKER);
        assert!(build_menu(&t, false).unwrap_err().contains("TEST"));
        assert!(build_menu(&t, true).unwrap().test_build);
    }
}
