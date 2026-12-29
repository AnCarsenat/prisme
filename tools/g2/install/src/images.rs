//! The install images: what blocks 0..3 will hold, built from the owner's backup and the
//! loader, and checked by decoding them again before anything is sent to the calculator.
//!
//! Block k (install-design §2):
//!
//! | Page | Content |
//! |---|---|
//! | 0 | the new FCB, copy k ([`crate::fcb::new_fcb_page`]) |
//! | 1 .. N | the loader's first stage, page by page, written with the FCB's layout (BCH4, 36 metadata bytes 0xFF, the bad-block-marker swap): what the ROM reads as Firmware 1 (N ≤ 9) |
//! | N+1 .. 15 | erased |
//! | 16 .. 16+M-1 | the boot menu's image (phase 4b, the second stage; when given), the same layout: only the first stage reads it |
//! | the rest | erased (all 0xFF: never programmed) |
//!
//! [`verify_chip`] then decodes the whole chip as it would be after the install (the backup with
//! blocks 0..3 replaced) with `tools/g2/layout`'s analysis: four FCB copies, each pointing at the
//! loader in its own block and at HP's firmware 1 as Firmware 2; the loader's IVT where the ROM
//! looks; HP's firmware 1 read exactly as before. [`simulate`] runs the loader's own reader and
//! image logic (`prisme_g2_loader::boot`) over that chip on this computer and compares the image
//! it would copy with HP's image read by the layout crate: proof that the loader's software
//! reads this chip as the ROM does (the GPMI itself is proven on the device by its self-test).

use std::io;

use prisme_g2_layout::analysis::{analyse, Analysis};
use prisme_g2_layout::flash::{Chip, Flash};
use prisme_g2_layout::geometry::{decode_page, encode_page, Geometry};
use prisme_g2_layout::structs::Fcb;
use prisme_g2_loader::config::{Config, FwRef, HpStart, ResetRule};
use prisme_g2_loader::dcd;

use crate::fcb::{decode_hp, new_fcb_page, HpFcb};
use crate::loader::{self, LoaderImage, MenuImage, MENU_PAGE};

/// Pages per block, page sizes (the G2's chip).
pub const PPB: usize = 64;
pub const DATA: usize = 2048;
pub const RAW: usize = 2112;
/// The four FCB blocks.
pub const BLOCKS: u32 = 4;

/// The loader's configuration from HP's FCB (the copies' count and spacing as found).
pub fn config_from(fcb: &Fcb, copies: u32, stride: u32, hp_start: HpStart) -> Result<Config, String> {
    if fcb.page_size != DATA as u32 || fcb.total_page_size != RAW as u32 || fcb.sectors_per_block != PPB as u32 {
        return Err("HP's FCB does not describe 2048 + 64-byte pages, 64 per block".into());
    }
    if fcb.ecc_block0_type != fcb.ecc_block_n_type {
        return Err("HP's FCB uses two BCH strengths: the loader supports one".into());
    }
    if fcb.bch_type != 0 {
        return Err("HP's FCB uses GF(2^14): the loader supports GF(2^13)".into());
    }
    let cfg = Config {
        page_data: fcb.page_size,
        page_spare: fcb.total_page_size - fcb.page_size,
        pages_per_block: fcb.sectors_per_block,
        meta: fcb.metadata_bytes,
        data0: fcb.ecc_block0_size,
        datan: fcb.ecc_block_n_size,
        ecc_t: fcb.ecc_block0_type * 2,
        nblocks: fcb.num_ecc_blocks,
        swap: (fcb.disbbm == 0).then_some((fcb.bad_block_marker_byte, fcb.bad_block_marker_start_bit)),
        fw: [
            FwRef { start: fcb.firmware1_starting_page, pages: fcb.pages_in_firmware1 },
            FwRef { start: fcb.firmware2_starting_page, pages: fcb.pages_in_firmware2 },
        ],
        dbbt_start: fcb.dbbt_search_area_start,
        dbbt_copies: copies,
        dbbt_stride: stride,
        hp_start,
        own_pages: 1,
        menu_on_reset: None,
        menu: None,
        ram_test: false,
    };
    cfg.check().map_err(|e| format!("the loader cannot read this chip's layout: {e:?}"))?;
    Ok(cfg)
}

/// The four block images.
#[derive(Debug, Clone)]
pub struct Images {
    /// Blocks 0..3, raw (64 pages of 2112 bytes each).
    pub blocks: Vec<Vec<u8>>,
    pub loader: LoaderImage,
    /// The boot menu's image, when given.
    pub menu: Option<MenuImage>,
    pub config: Config,
    pub hp: HpFcb,
}

/// The FCB's page layout as a layout-crate geometry.
pub fn fw_geometry(fcb: &Fcb) -> Geometry {
    fcb.geometry()
}

/// Builds blocks 0..3 from the backup's blocks 0..3 (raw) and the loader's ELF.
pub fn build(
    backup_blocks: &[Vec<u8>],
    elf: &crate::elf::Elf,
    hp_start: HpStart,
    allow_test: bool,
) -> Result<Images, String> {
    build_with(backup_blocks, elf, None, hp_start, None, allow_test)
}

/// [`build`], with the boot menu's image (phase 4b's second stage, `p1ld-menu`; `None`: 3 held
/// gives the USB loading mode, as in 4a) and `--menu-on-reset`'s rule (`None`: a plain RESET
/// starts HP as in 4a).
pub fn build_with(
    backup_blocks: &[Vec<u8>],
    elf: &crate::elf::Elf,
    menu_elf: Option<&crate::elf::Elf>,
    hp_start: HpStart,
    menu_on_reset: Option<ResetRule>,
    allow_test: bool,
) -> Result<Images, String> {
    if backup_blocks.len() != BLOCKS as usize || backup_blocks.iter().any(|b| b.len() != PPB * RAW) {
        return Err("four raw blocks of the backup are needed".into());
    }
    // HP's FCB: the four copies must be identical and clean.
    let mut hp: Option<HpFcb> = None;
    for (k, b) in backup_blocks.iter().enumerate() {
        let h = decode_hp(&b[..RAW]).map_err(|e| format!("block {k}: {e}"))?;
        if let Some(first) = &hp {
            if first.payload != h.payload || first.meta != h.meta {
                return Err(format!("block {k}'s FCB differs from block 0's: refusing (all four copies must agree)"));
            }
        }
        if b[RAW..].iter().any(|x| *x != 0xFF) {
            return Err(format!(
                "block {k} holds more than its FCB page (pages 1..63 are not erased): not HP's stock layout"
            ));
        }
        hp = Some(h);
    }
    let hp = hp.expect("four blocks");
    let menu = menu_elf.map(|e| loader::build_menu(e, allow_test)).transpose()?;
    let menu_ref =
        menu.as_ref().map(|m| prisme_g2_loader::config::MenuRef { page: MENU_PAGE, pages: m.pages, hash: m.hash });
    let cfg = Config { menu_on_reset, menu: menu_ref, ..config_from(&hp.fcb, BLOCKS, PPB as u32, hp_start)? };
    let (img, cfg) = loader::build(elf, cfg, allow_test)?;
    let g = fw_geometry(&hp.fcb);
    let codes = g.codes().map_err(|e| e.0)?;
    let loader_pages = encode_pages(&g, &codes, &cfg, &img.bytes, "loader")?;
    let menu_pages = match &menu {
        Some(m) => encode_pages(&g, &codes, &cfg, &m.bytes, "menu")?,
        None => vec![],
    };
    let mut blocks = Vec::new();
    for k in 0..BLOCKS {
        let mut b = vec![0xFFu8; PPB * RAW];
        b[..RAW].copy_from_slice(&new_fcb_page(&hp, k, img.pages, RAW)?);
        for (i, p) in loader_pages.iter().enumerate() {
            b[(1 + i) * RAW..(2 + i) * RAW].copy_from_slice(p);
        }
        for (i, p) in menu_pages.iter().enumerate() {
            let at = MENU_PAGE as usize + i;
            b[at * RAW..(at + 1) * RAW].copy_from_slice(p);
        }
        blocks.push(b);
    }
    Ok(Images { blocks, loader: img, menu, config: cfg, hp })
}

/// An image's pages, raw, with the FCB's layout; each decoded back by the layout crate and by the
/// loader's own decoder.
fn encode_pages(
    g: &Geometry,
    codes: &prisme_g2_layout::geometry::Codes,
    cfg: &Config,
    bytes: &[u8],
    what: &str,
) -> Result<Vec<Vec<u8>>, String> {
    let meta = vec![0xFFu8; g.meta];
    let mut pages = Vec::new();
    for (i, page) in bytes.chunks(DATA).enumerate() {
        let raw = encode_page(g, codes, &meta, page, RAW);
        let d = decode_page(g, codes, &raw);
        if !d.good() || d.corrected() != 0 || d.payload != page {
            return Err(format!("the {what}'s page {i} does not decode back to itself"));
        }
        // The loader's own decoder agrees (what it will compare in its self-test).
        let mut r: [u8; RAW] = raw.clone().try_into().expect("a raw page");
        let mut out = [0u8; DATA];
        let mut m = [0u8; prisme_g2_loader::page::META_MAX];
        let bch = prisme_g2_loader::bch::Bch::new(cfg.ecc_t).ok_or("BCH")?;
        let st = prisme_g2_loader::page::decode(&cfg.layout(), &bch, &mut r, &mut out, &mut m);
        if st != prisme_g2_loader::page::Status::Clean || out[..] != *page {
            return Err(format!("the loader's own decoder does not read the {what}'s page {i} back"));
        }
        if raw[DATA] != 0xFF {
            return Err(format!("the {what}'s page {i} has a marker byte other than 0xFF"));
        }
        pages.push(raw);
    }
    Ok(pages)
}

/// A chip read from an image with blocks replaced in memory (the chip after the install).
pub struct Overlay<'a> {
    pub base: &'a mut dyn Flash,
    /// (block, raw bytes).
    pub blocks: Vec<(u32, Vec<u8>)>,
}

impl Flash for Overlay<'_> {
    fn chip(&self) -> Chip {
        self.base.chip()
    }
    fn read_page(&mut self, page: u32, buf: &mut [u8]) -> io::Result<()> {
        let ppb = self.base.chip().pages_per_block;
        if let Some((_, b)) = self.blocks.iter().find(|(k, _)| *k == page / ppb) {
            let at = (page % ppb) as usize * buf.len();
            buf.copy_from_slice(&b[at..at + buf.len()]);
            return Ok(());
        }
        self.base.read_page(page, buf)
    }
}

impl prisme_g2_loader::boot::Nand for Overlay<'_> {
    fn read_raw(&mut self, page: u32, raw: &mut [u8; prisme_g2_loader::page::RAW]) -> bool {
        self.read_page(page, raw).is_ok()
    }
}

/// What [`verify_chip`] found (every line `ok`, or the reason).
#[derive(Debug, Clone, Default)]
pub struct Verdict {
    pub lines: Vec<(bool, String)>,
}

impl Verdict {
    fn line(&mut self, ok: bool, s: String) {
        self.lines.push((ok, s));
    }
    pub fn ok(&self) -> bool {
        self.lines.iter().all(|(o, _)| *o)
    }
    pub fn text(&self) -> String {
        self.lines.iter().map(|(o, s)| format!("  {}  {s}\n", if *o { "ok  " } else { "FAIL" })).collect()
    }
}

/// Decodes the chip after the install (`base` with blocks 0..3 from `img`) with the layout
/// crate and checks it against the chip before (`before`, the backup's analysis).
pub fn verify_chip(base: &mut dyn Flash, img: &Images, before: &Analysis) -> io::Result<Verdict> {
    let mut v = Verdict::default();
    let mut ov = Overlay { base, blocks: (0..BLOCKS).map(|k| (k, img.blocks[k as usize].clone())).collect() };
    let a = analyse(&mut ov, 0)?;
    let pages: Vec<u32> = a.fcb_copies.iter().map(|c| c.page).collect();
    v.line(
        pages == [0, 64, 128, 192] && a.fcb_copies.iter().all(|c| c.checksum_ok && c.corrected == 0),
        format!("FCB copies at pages {pages:?}, checksums good, no bit corrected"),
    );
    for c in &a.fcb_copies {
        let k = c.page / 64;
        let f = &c.fcb;
        v.line(
            f.firmware1_starting_page == 64 * k + 1
                && f.pages_in_firmware1 == img.loader.pages
                && f.firmware2_starting_page == img.hp.fcb.firmware1_starting_page
                && f.pages_in_firmware2 == img.hp.fcb.pages_in_firmware1,
            format!(
                "FCB copy {k}: Firmware 1 = page {} ({} pages, the loader in block {k}), Firmware 2 = page {} ({} pages, HP's firmware 1)",
                f.firmware1_starting_page, f.pages_in_firmware1, f.firmware2_starting_page, f.pages_in_firmware2
            ),
        );
    }
    let fw1 = a.firmware.first();
    let ivt_ok = fw1.and_then(|f| f.ivt.as_ref()).is_some_and(|(off, ivt)| {
        *off == 0x400 && ivt.entry == loader::ENTRY && ivt.self_addr == loader::BASE + 0x400 && ivt.csf == 0
    });
    let bd_ok = fw1
        .and_then(|f| f.boot_data.as_ref())
        .is_some_and(|b| b.start == loader::BASE && b.length == img.loader.pages * DATA as u32 && b.plugin == 0);
    v.line(
        ivt_ok && bd_ok && fw1.is_some_and(|f| f.ecc.uncorrectable == 0 && f.ecc.corrected_bits == 0),
        format!(
            "Firmware 1 (the loader): IVT at 0x400, entry {:#x}, loads {} bytes at {:#x}, no DCD, no CSF, ECC clean",
            loader::ENTRY,
            img.loader.pages * DATA as u32,
            loader::BASE
        ),
    );
    // install-design §9.8: the loader as the ROM loads it, whether it swaps the marker byte back
    // (the FCB's DISBBM = 0, Linux's rule) or not (the spare area's first byte read as data), once
    // _start has written the recorded bytes back (config::start_write_back = p1ld_swap_fix):
    // byte for byte the image, from every copy.
    let mut both = true;
    for k in 0..BLOCKS {
        for swap in [true, false] {
            let mut g = img.hp.fcb.geometry();
            if !swap {
                g.bbm_swap = None;
            }
            let codes = g.codes().map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e.0))?;
            let mut mem = Vec::new();
            for p in 0..img.loader.pages {
                mem.extend_from_slice(&decode_page(&g, &codes, &ov.page(k * PPB as u32 + 1 + p)?).payload);
            }
            prisme_g2_loader::config::start_write_back(&mut mem);
            both &= mem == img.loader.bytes;
        }
    }
    v.line(
        both,
        "the loader as the ROM loads it, with or without the marker swap, after _start's write-back: the image, \
         from every copy"
            .to_string(),
    );
    let fw2 = a.firmware.get(1);
    let hp_before = before.firmware.first();
    let same = match (fw2, hp_before) {
        (Some(x), Some(y)) => x.ivt == y.ivt && x.boot_data == y.boot_data && x.dcd == y.dcd && x.blocks == y.blocks,
        _ => false,
    };
    v.line(
        same && fw2.is_some_and(|f| f.ecc.uncorrectable == 0),
        "Firmware 2 = HP's firmware 1 exactly as before (IVT, boot data, DCD header, blocks), ECC good".to_string(),
    );
    v.line(a.dbbt_bad == before.dbbt_bad, format!("DBBT unchanged: bad blocks {:?}", a.dbbt_bad));
    let marked: Vec<u32> = a.marked.iter().filter(|m| m.block < BLOCKS).map(|m| m.block).collect();
    v.line(
        marked.is_empty(),
        format!("marker bytes of blocks 0..3 are 0xFF (generic tools no longer call them bad): {marked:?}"),
    );
    Ok(v)
}

/// The loader's own logic over the installed chip, on this computer: its self-test finds its
/// pages, its DBBT, and HP's firmware 1's headers, DCD rules and copy (DCD validated, not run).
/// Returns the image the loader would copy and its entry; compared by the caller with HP's.
pub fn simulate(base: &mut dyn Flash, img: &Images) -> Result<(u32, Vec<u8>, dcd::Summary), String> {
    use prisme_g2_loader::boot::{self, Reader};
    let mut ov = Overlay { base, blocks: (0..BLOCKS).map(|k| (k, img.blocks[k as usize].clone())).collect() };
    let cfg = img.config;
    let mut r = Reader::new(&cfg).ok_or("the loader's reader")?;
    let own: [u8; DATA] = img.loader.bytes[..DATA].try_into().expect("a page");
    if boot::self_test(&cfg, &mut r, &mut ov, &own).is_err() {
        return Err("the loader's self-test would fail on this chip".into());
    }
    let bad = boot::load_dbbt(&cfg, &mut r, &mut ov).map_err(|e| format!("DBBT: {e:?}"))?;
    let (plan, summary) =
        boot::first_page(cfg.fw[0], &mut r, &mut ov, &bad).map_err(|e| format!("HP's firmware 1: {e:?}"))?;
    let summary = summary.ok_or("HP's firmware 1 has no DCD")?;
    let mut mem = Mem { start: plan.start, bytes: vec![0; plan.length as usize] };
    let entry =
        boot::copy(cfg.fw[0], &plan, &mut r, &mut ov, &mut mem, &bad).map_err(|e| format!("HP's firmware 1: {e:?}"))?;
    Ok((entry, mem.bytes, summary))
}

/// The boot menu's image as the first stage loads it, on this computer, from each of blocks
/// 0..3 of the installed chip: headers, Pr1sme's DCD under the ROM's rules (recorded, not run),
/// the copy, the hash. Returns its entry and the DCD's writes; every block must give the same.
pub fn simulate_menu(base: &mut dyn Flash, img: &Images) -> Result<Option<(u32, usize)>, String> {
    use prisme_g2_loader::boot::{self, Reader, MENU_BASE};
    let Some(menu) = &img.menu else { return Ok(None) };
    let mut ov = Overlay { base, blocks: (0..BLOCKS).map(|k| (k, img.blocks[k as usize].clone())).collect() };
    let cfg = img.config;
    let mut r = Reader::new(&cfg).ok_or("the loader's reader")?;
    let mut out = None;
    for k in 0..BLOCKS {
        let mut bus = SimBus { mem: Mem { start: MENU_BASE, bytes: vec![0; menu.bytes.len()] }, writes: 0 };
        let entry = boot::load_menu(&cfg, k, &mut r, &mut ov, &mut bus, 10)
            .map_err(|e| format!("the menu image in block {k}: {e:?}"))?;
        if bus.mem.bytes != menu.bytes {
            return Err(format!("the menu image in block {k} does not copy back to itself"));
        }
        out = Some((entry, bus.writes));
    }
    Ok(out)
}

/// A bus that records the DCD's writes (count) and a memory for the copy.
struct SimBus {
    mem: Mem,
    writes: usize,
}

impl prisme_g2_loader::dcd::Bus for SimBus {
    fn read(&mut self, _: u32, _: u8) -> u32 {
        0
    }
    fn write(&mut self, addr: u32, width: u8, _: u32) {
        assert!(prisme_g2_loader::dcd::allowed(addr, width));
        self.writes += 1;
    }
}

impl prisme_g2_loader::boot::Memory for SimBus {
    fn copy_to(&mut self, addr: u32, data: &[u8]) {
        self.mem.copy_to(addr, data)
    }
}

struct Mem {
    start: u32,
    bytes: Vec<u8>,
}

impl prisme_g2_loader::boot::Memory for Mem {
    fn copy_to(&mut self, addr: u32, data: &[u8]) {
        let at = (addr - self.start) as usize;
        self.bytes[at..at + data.len()].copy_from_slice(data);
    }
}

/// HP's image as the layout crate reads it (independently of the loader): `length` bytes of the
/// firmware at `fw`, bad blocks skipped.
pub fn hp_image_by_layout(flash: &mut dyn Flash, fcb: &Fcb, fw: FwRef, bad: &[u32]) -> io::Result<Option<Vec<u8>>> {
    let g = fcb.geometry();
    let codes = g.codes().map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e.0))?;
    let mut out = Vec::new();
    let mut p = fw.start;
    let mut length: Option<usize> = None;
    loop {
        if let Some(l) = length {
            if out.len() >= l {
                break;
            }
        }
        while bad.contains(&(p / PPB as u32)) {
            p = (p / PPB as u32 + 1) * PPB as u32;
        }
        let d = decode_page(&g, &codes, &flash.page(p)?);
        if d.uncorrectable() {
            return Ok(None);
        }
        out.extend_from_slice(&d.payload);
        if length.is_none() {
            let Some(ivt) = prisme_g2_layout::structs::Ivt::parse(&out[0x400..]) else { return Ok(None) };
            let bd = ivt
                .offset_of(ivt.boot_data, DATA - 0x400)
                .and_then(|o| prisme_g2_layout::structs::BootData::parse(&out[0x400 + o..]))
                .map(|b| b.length as usize);
            match bd {
                Some(l) if l > 0 && l <= fw.pages as usize * DATA => length = Some(l),
                _ => return Ok(None),
            }
        }
        p += 1;
    }
    out.truncate(length.unwrap_or(0));
    Ok(Some(out))
}
